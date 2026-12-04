//! The mouse on a bare Linux TTY, from gpm (the console mouse daemon).
//!
//! The Linux console itself only passes on clicks (no drags, no wheel), and
//! only while gpm runs anyway. So termos connects to gpm's socket
//! `/dev/gpmctl` as a gpm client, the way `libgpm` does, and gets every
//! move, click, drag and wheel step on its own TTY. gpm then leaves out its
//! own text selection while termos runs, and termos draws the pointer.
//! Without gpm (`sudo apt install gpm`) there is no mouse on the TTY.
//!
//! The protocol is two C structs, written as they lie in memory: the
//! client sends a `Gpm_Connect` once, and gpm sends a `Gpm_Event` for
//! each event.

use std::io::Read;
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::thread;
use std::time::Duration;

use ratatui::crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

const SOCKET: &str = "/dev/gpmctl";

/// `Gpm_Event`: 28 bytes.
const EVENT_SIZE: usize = 28;

// Gpm_Etype bits.
const GPM_MOVE: i32 = 1;
const GPM_DRAG: i32 = 2;
const GPM_DOWN: i32 = 4;
const GPM_UP: i32 = 8;

// Button bits.
const GPM_B_DOWN: u8 = 32;
const GPM_B_UP: u8 = 16;
const GPM_B_LEFT: u8 = 4;
const GPM_B_MIDDLE: u8 = 2;
const GPM_B_RIGHT: u8 = 1;

// Modifier bits: the console's shift state (KG_SHIFT, KG_CTRL, KG_ALT).
const MOD_SHIFT: u8 = 1 << 0;
const MOD_CTRL: u8 = 1 << 2;
const MOD_ALT: u8 = 1 << 3;

/// The number of the virtual console termos runs on (`/dev/ttyN`), or
/// `None` when it is not on one.
pub fn console_number() -> Option<i32> {
    // SAFETY: ttyname returns a pointer to a static buffer or null.
    let name = unsafe { libc::ttyname(0) };
    if name.is_null() {
        return None;
    }
    // SAFETY: a non-null result is a NUL-terminated string.
    let name = unsafe { std::ffi::CStr::from_ptr(name) }.to_str().ok()?;
    let n: i32 = name.strip_prefix("/dev/tty")?.parse().ok()?;
    (n > 0).then_some(n)
}

/// The `Gpm_Connect` asking for every event on console `vc`, none of them
/// passed on to gpm's own selection.
fn connect_request(vc: i32) -> [u8; 16] {
    let mut out = [0u8; 16];
    out[0..2].copy_from_slice(&0xffffu16.to_ne_bytes()); // eventMask
    out[2..4].copy_from_slice(&0u16.to_ne_bytes()); // defaultMask
    out[4..6].copy_from_slice(&0u16.to_ne_bytes()); // minMod
    out[6..8].copy_from_slice(&0xffffu16.to_ne_bytes()); // maxMod
    out[8..12].copy_from_slice(&(std::process::id() as i32).to_ne_bytes());
    out[12..16].copy_from_slice(&vc.to_ne_bytes());
    out
}

/// Turn a `Gpm_Event` into crossterm's mouse events (0-based cells). A
/// wheel step with a move in it gives two.
pub fn decode(raw: &[u8; EVENT_SIZE]) -> Vec<MouseEvent> {
    let i16_at = |i: usize| i16::from_ne_bytes([raw[i], raw[i + 1]]);
    let i32_at = |i: usize| i32::from_ne_bytes([raw[i], raw[i + 1], raw[i + 2], raw[i + 3]]);
    let buttons = raw[0];
    let mods = raw[1];
    let x = i16_at(8);
    let y = i16_at(10);
    let kind = i32_at(12);
    let wdy = i16_at(26);
    let wdx = i16_at(24);

    let mut modifiers = KeyModifiers::NONE;
    if mods & MOD_SHIFT != 0 {
        modifiers |= KeyModifiers::SHIFT;
    }
    if mods & MOD_CTRL != 0 {
        modifiers |= KeyModifiers::CONTROL;
    }
    if mods & MOD_ALT != 0 {
        modifiers |= KeyModifiers::ALT;
    }
    let column = (x.max(1) - 1) as u16;
    let row = (y.max(1) - 1) as u16;
    let event = |kind| MouseEvent {
        kind,
        column,
        row,
        modifiers,
    };
    let button = if buttons & GPM_B_LEFT != 0 {
        Some(MouseButton::Left)
    } else if buttons & GPM_B_RIGHT != 0 {
        Some(MouseButton::Right)
    } else if buttons & GPM_B_MIDDLE != 0 {
        Some(MouseButton::Middle)
    } else {
        None
    };

    let mut out = Vec::new();
    if kind & GPM_DOWN != 0 {
        // Some mice send the wheel as buttons 4 and 5.
        if buttons & GPM_B_UP != 0 {
            out.push(event(MouseEventKind::ScrollUp));
        } else if buttons & GPM_B_DOWN != 0 {
            out.push(event(MouseEventKind::ScrollDown));
        } else if let Some(b) = button {
            out.push(event(MouseEventKind::Down(b)));
        }
    } else if kind & GPM_UP != 0 {
        if let Some(b) = button {
            out.push(event(MouseEventKind::Up(b)));
        }
    } else if kind & GPM_DRAG != 0 {
        match button {
            Some(b) => out.push(event(MouseEventKind::Drag(b))),
            None => out.push(event(MouseEventKind::Moved)),
        }
    } else if kind & GPM_MOVE != 0 {
        out.push(event(MouseEventKind::Moved));
    }
    if wdy > 0 {
        out.push(event(MouseEventKind::ScrollUp));
    } else if wdy < 0 {
        out.push(event(MouseEventKind::ScrollDown));
    }
    if wdx > 0 {
        out.push(event(MouseEventKind::ScrollRight));
    } else if wdx < 0 {
        out.push(event(MouseEventKind::ScrollLeft));
    }
    out
}

/// gpm's movement since its last event, in cells (before gpm keeps
/// its own pointer on the screen).
fn deltas(raw: &[u8; EVENT_SIZE]) -> (i16, i16) {
    (
        i16::from_ne_bytes([raw[4], raw[5]]),
        i16::from_ne_bytes([raw[6], raw[7]]),
    )
}

/// termos's own pointer on the TTY, for `[mouse] sensitivity`: gpm's
/// movement times the sensitivity, kept on the screen. At 1 it is just
/// gpm's pointer.
#[derive(Debug, Default)]
pub struct Pointer {
    at: Option<(f32, f32)>,
}

impl Pointer {
    /// Where the pointer is after gpm reports it at `gpm` having moved
    /// by `delta`, on a screen of `size` cells.
    pub fn step(
        &mut self,
        gpm: (u16, u16),
        delta: (i16, i16),
        speed: f32,
        size: (u16, u16),
    ) -> (u16, u16) {
        let max = (f32::from(size.0.max(1) - 1), f32::from(size.1.max(1) - 1));
        let (x, y) = match self.at {
            Some((x, y)) if (speed - 1.0).abs() > f32::EPSILON => (
                x + f32::from(delta.0) * speed,
                y + f32::from(delta.1) * speed,
            ),
            // At normal speed, or before the first move: where gpm says.
            _ => (f32::from(gpm.0), f32::from(gpm.1)),
        };
        let (x, y) = (x.clamp(0.0, max.0), y.clamp(0.0, max.1));
        self.at = Some((x, y));
        (x as u16, y as u16)
    }
}

/// How long to wait before connecting to gpm again: it may start after
/// termos at boot, or be restarted.
const RETRY: Duration = Duration::from_secs(3);

/// Read the mouse from gpm on console `vc`, on a thread, for as long as
/// `wanted` is set; while it is not, stay disconnected so gpm's own
/// selection works. Calls `send` for each event, and stops when `send`
/// returns false (termos is quitting).
pub fn spawn(
    vc: i32,
    wanted: Arc<AtomicBool>,
    sensitivity: Arc<AtomicU32>,
    send: impl Fn(MouseEvent) -> bool + Send + 'static,
) {
    let _ = thread::Builder::new().name("gpm".into()).spawn(move || {
        let mut pointer = Pointer::default();
        loop {
            if !wanted.load(Ordering::SeqCst) {
                thread::sleep(Duration::from_millis(500));
                continue;
            }
            let Ok(mut stream) = connect(vc) else {
                thread::sleep(RETRY);
                continue;
            };
            let mut pending: Vec<u8> = Vec::new();
            let mut chunk = [0u8; EVENT_SIZE * 16];
            loop {
                match stream.read(&mut chunk) {
                    // gpm went away: try again later.
                    Ok(0) => {
                        thread::sleep(RETRY);
                        break;
                    }
                    Ok(n) => {
                        pending.extend_from_slice(&chunk[..n]);
                        while pending.len() >= EVENT_SIZE {
                            let mut raw = [0u8; EVENT_SIZE];
                            raw.copy_from_slice(&pending[..EVENT_SIZE]);
                            pending.drain(..EVENT_SIZE);
                            let (dx, dy) = deltas(&raw);
                            let mut events = decode(&raw);
                            let speed = f32::from_bits(sensitivity.load(Ordering::SeqCst));
                            if let Some(first) = events.first() {
                                let size = ratatui::crossterm::terminal::size()
                                    .unwrap_or((u16::MAX, u16::MAX));
                                let at =
                                    pointer.step((first.column, first.row), (dx, dy), speed, size);
                                for event in &mut events {
                                    (event.column, event.row) = at;
                                }
                            }
                            for event in events {
                                if !send(event) {
                                    return;
                                }
                            }
                        }
                    }
                    Err(err)
                        if matches!(
                            err.kind(),
                            std::io::ErrorKind::WouldBlock
                                | std::io::ErrorKind::TimedOut
                                | std::io::ErrorKind::Interrupted
                        ) =>
                    {
                        // Dropping the stream disconnects from gpm.
                        if !wanted.load(Ordering::SeqCst) {
                            break;
                        }
                    }
                    Err(_) => {
                        thread::sleep(RETRY);
                        break;
                    }
                }
            }
        }
    });
}

fn connect(vc: i32) -> std::io::Result<UnixStream> {
    use std::io::Write;
    let mut stream = UnixStream::connect(SOCKET)?;
    stream.write_all(&connect_request(vc))?;
    // Wake now and then to see whether the mouse was turned off.
    stream.set_read_timeout(Some(Duration::from_secs(1)))?;
    Ok(stream)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(buttons: u8, mods: u8, x: i16, y: i16, kind: i32, wdy: i16) -> [u8; EVENT_SIZE] {
        let mut r = [0u8; EVENT_SIZE];
        r[0] = buttons;
        r[1] = mods;
        r[8..10].copy_from_slice(&x.to_ne_bytes());
        r[10..12].copy_from_slice(&y.to_ne_bytes());
        r[12..16].copy_from_slice(&kind.to_ne_bytes());
        r[26..28].copy_from_slice(&wdy.to_ne_bytes());
        r
    }

    #[test]
    fn decodes_clicks_drags_and_wheel() {
        let down = decode(&raw(GPM_B_LEFT, 0, 5, 3, GPM_DOWN | 16, 0));
        assert_eq!(down.len(), 1);
        assert_eq!(down[0].kind, MouseEventKind::Down(MouseButton::Left));
        assert_eq!((down[0].column, down[0].row), (4, 2));

        let drag = decode(&raw(GPM_B_LEFT, MOD_CTRL, 6, 3, GPM_DRAG, 0));
        assert_eq!(drag[0].kind, MouseEventKind::Drag(MouseButton::Left));
        assert_eq!(drag[0].modifiers, KeyModifiers::CONTROL);

        let up = decode(&raw(GPM_B_RIGHT, 0, 6, 3, GPM_UP | 16, 0));
        assert_eq!(up[0].kind, MouseEventKind::Up(MouseButton::Right));

        let wheel = decode(&raw(0, 0, 6, 3, GPM_MOVE, -1));
        assert_eq!(wheel.len(), 2);
        assert_eq!(wheel[1].kind, MouseEventKind::ScrollDown);
        let buttons = decode(&raw(GPM_B_UP, 0, 6, 3, GPM_DOWN, 0));
        assert_eq!(buttons[0].kind, MouseEventKind::ScrollUp);
    }

    #[test]
    fn sensitivity_scales_the_pointer() {
        let mut p = Pointer::default();
        let size = (80, 25);
        // The first event places it where gpm has it.
        assert_eq!(p.step((10, 10), (0, 0), 0.5, size), (10, 10));
        // Half speed: two one-cell moves make one cell.
        assert_eq!(p.step((11, 10), (1, 0), 0.5, size), (10, 10));
        assert_eq!(p.step((12, 10), (1, 0), 0.5, size), (11, 10));
        // Double speed.
        assert_eq!(p.step((13, 11), (1, 1), 2.0, size), (13, 12));
        // It stays on the screen, and comes back from the edge at once.
        assert_eq!(p.step((79, 12), (100, 0), 2.0, size), (79, 12));
        assert_eq!(p.step((78, 12), (-1, 0), 2.0, size), (77, 12));
        // Back at 1, gpm's own place.
        assert_eq!(p.step((5, 5), (0, 0), 1.0, size), (5, 5));
    }

    #[test]
    fn connect_asks_for_everything_on_our_console() {
        let req = connect_request(3);
        assert_eq!(&req[0..2], &0xffffu16.to_ne_bytes());
        assert_eq!(&req[2..4], &[0, 0]);
        assert_eq!(&req[12..16], &3i32.to_ne_bytes());
    }
}
