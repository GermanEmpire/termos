//! The mouse: `[mouse]` in the config, where on a window frame a click
//! lands, and turning mouse events back into the bytes an app that asked
//! for the mouse (`ESC [ ? 1000 h` and friends) expects on its PTY.
//!
//! Mouse events come from the host terminal's own mouse reporting in a
//! terminal emulator, or from gpm on a bare Linux TTY (see `gpm`). Either
//! way they arrive as crossterm `MouseEvent`s, and this module does no
//! I/O, so all of it is tested without a terminal.

use alacritty_terminal::term::TermMode;
use ratatui::crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Rect;
use serde::Deserialize;

/// `[mouse]`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MouseConfig {
    /// Use the mouse at all. Off, termos leaves the mouse to the terminal
    /// emulator (its own text selection) and to gpm on a TTY.
    pub enable: bool,
    /// Lines one wheel step scrolls a window's history.
    pub scroll_lines: u16,
    /// On a bare Linux TTY, read the mouse from gpm.
    pub gpm: bool,
    /// How fast the pointer moves on a bare TTY: gpm's speed times this.
    /// In a terminal emulator the desktop's mouse settings decide.
    pub sensitivity: f32,
}

impl Default for MouseConfig {
    fn default() -> Self {
        Self {
            enable: true,
            scroll_lines: 3,
            gpm: true,
            sensitivity: 1.0,
        }
    }
}

impl MouseConfig {
    pub fn check(&self) -> anyhow::Result<()> {
        if !(1..=100).contains(&self.scroll_lines) {
            anyhow::bail!("[mouse] scroll_lines must be 1 to 100");
        }
        if !(0.1..=10.0).contains(&self.sensitivity) {
            anyhow::bail!("[mouse] sensitivity must be 0.1 to 10");
        }
        Ok(())
    }
}

/// Where on a window (frame included) a point is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// The app's own area, inside the frame.
    Inside,
    /// The top line of the frame, with the title: drag it to move.
    Title,
    /// The other frame lines and corners: drag them to resize.
    Edge(Edges),
}

/// Which sides of a window a frame cell is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Edges {
    pub left: bool,
    pub right: bool,
    pub bottom: bool,
}

/// Where in `rect` (a window, frame included) the cell `x, y` is, or
/// `None` when it is outside.
pub fn part(rect: Rect, x: u16, y: u16) -> Option<Part> {
    if x < rect.x || y < rect.y || x >= rect.right() || y >= rect.bottom() {
        return None;
    }
    let left = x == rect.x;
    let right = x + 1 == rect.right();
    let bottom = y + 1 == rect.bottom() && rect.height > 1;
    if y == rect.y {
        return Some(Part::Title);
    }
    if left || right || bottom {
        return Some(Part::Edge(Edges {
            left,
            right,
            bottom,
        }));
    }
    Some(Part::Inside)
}

/// The bytes for `event` at cell `col, row` (0-based, inside the window)
/// that an app in `mode` asked for, or `None` when it did not ask for
/// this kind of event. `held` is the button down, for motion.
pub fn encode(
    event: &MouseEvent,
    col: u16,
    row: u16,
    mode: TermMode,
    held: Option<MouseButton>,
) -> Option<Vec<u8>> {
    if !mode.intersects(TermMode::MOUSE_MODE) {
        return None;
    }
    let button_code = |b: MouseButton| match b {
        MouseButton::Left => 0u8,
        MouseButton::Middle => 1,
        MouseButton::Right => 2,
    };
    let (code, release) = match event.kind {
        MouseEventKind::Down(b) => (button_code(b), false),
        MouseEventKind::Up(b) => (button_code(b), true),
        MouseEventKind::Drag(b) => {
            if !mode.intersects(TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION) {
                return None;
            }
            (button_code(b) + 32, false)
        }
        MouseEventKind::Moved => {
            if let Some(b) = held {
                if !mode.intersects(TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION) {
                    return None;
                }
                (button_code(b) + 32, false)
            } else {
                if !mode.contains(TermMode::MOUSE_MOTION) {
                    return None;
                }
                // No button: 3, plus the motion flag.
                (3 + 32, false)
            }
        }
        MouseEventKind::ScrollUp => (64, false),
        MouseEventKind::ScrollDown => (65, false),
        MouseEventKind::ScrollLeft => (66, false),
        MouseEventKind::ScrollRight => (67, false),
    };
    let mut code = code;
    if event.modifiers.contains(KeyModifiers::SHIFT) {
        code += 4;
    }
    if event.modifiers.contains(KeyModifiers::ALT) {
        code += 8;
    }
    if event.modifiers.contains(KeyModifiers::CONTROL) {
        code += 16;
    }
    let (x, y) = (u32::from(col) + 1, u32::from(row) + 1);
    if mode.contains(TermMode::SGR_MOUSE) {
        let end = if release { 'm' } else { 'M' };
        return Some(format!("\x1b[<{code};{x};{y}{end}").into_bytes());
    }
    // The old encoding has no button for a release, and wheel events
    // have no release at all.
    if release {
        code = (code & !3) | 3;
    }
    let mut out = b"\x1b[M".to_vec();
    out.push(32 + code);
    if mode.contains(TermMode::UTF8_MOUSE) {
        for v in [x, y] {
            let c = char::from_u32((32 + v).min(2047))?;
            let mut buf = [0; 4];
            out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
        }
    } else {
        // One byte each: positions past 223 can't be told.
        for v in [x, y] {
            out.push((32 + v).min(255) as u8);
        }
    }
    Some(out)
}

/// Arrow keys for a wheel step on an app's alternate screen that did not
/// ask for the mouse (`less`, `man`, older editors), as terminals do.
pub fn wheel_keys(up: bool, lines: u16, mode: TermMode) -> Vec<u8> {
    let key: &[u8] = match (up, mode.contains(TermMode::APP_CURSOR)) {
        (true, true) => b"\x1bOA",
        (true, false) => b"\x1b[A",
        (false, true) => b"\x1bOB",
        (false, false) => b"\x1b[B",
    };
    key.repeat(usize::from(lines))
}

/// A floating window's new rectangle while its `edges` are dragged by
/// `dx, dy` cells from `start`, kept inside `area` and no smaller than
/// `min`.
pub fn resized(start: Rect, edges: Edges, dx: i32, dy: i32, area: Rect, min: (u16, u16)) -> Rect {
    let (min_w, min_h) = (i32::from(min.0), i32::from(min.1));
    let mut left = i32::from(start.x);
    let mut right = i32::from(start.right());
    let top = i32::from(start.y);
    let mut bottom = i32::from(start.bottom());
    if edges.left {
        left = (left + dx).clamp(i32::from(area.x), right - min_w);
    }
    if edges.right {
        right = (right + dx).clamp(left + min_w, i32::from(area.right()));
    }
    if edges.bottom {
        bottom = (bottom + dy).clamp(top + min_h, i32::from(area.bottom()));
    }
    Rect::new(
        left as u16,
        top as u16,
        (right - left).max(0) as u16,
        (bottom - top).max(0) as u16,
    )
}

/// A floating window's new place after its title is dragged by `dx, dy`
/// cells from `start`, kept inside `area`.
pub fn moved(start: Rect, dx: i32, dy: i32, area: Rect) -> Rect {
    let max_x = i32::from(area.right().saturating_sub(start.width)).max(i32::from(area.x));
    let max_y = i32::from(area.bottom().saturating_sub(start.height)).max(i32::from(area.y));
    let x = (i32::from(start.x) + dx).clamp(i32::from(area.x), max_x);
    let y = (i32::from(start.y) + dy).clamp(i32::from(area.y), max_y);
    Rect::new(x as u16, y as u16, start.width, start.height)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(kind: MouseEventKind) -> MouseEvent {
        MouseEvent {
            kind,
            column: 0,
            row: 0,
            modifiers: KeyModifiers::NONE,
        }
    }

    #[test]
    fn nothing_for_apps_that_did_not_ask() {
        let down = ev(MouseEventKind::Down(MouseButton::Left));
        assert_eq!(encode(&down, 0, 0, TermMode::NONE, None), None);
    }

    #[test]
    fn sgr_press_release_and_wheel() {
        let mode = TermMode::MOUSE_REPORT_CLICK | TermMode::SGR_MOUSE;
        let down = ev(MouseEventKind::Down(MouseButton::Left));
        assert_eq!(encode(&down, 4, 9, mode, None).unwrap(), b"\x1b[<0;5;10M");
        let up = ev(MouseEventKind::Up(MouseButton::Right));
        assert_eq!(encode(&up, 0, 0, mode, None).unwrap(), b"\x1b[<2;1;1m");
        let wheel = ev(MouseEventKind::ScrollDown);
        assert_eq!(encode(&wheel, 1, 1, mode, None).unwrap(), b"\x1b[<65;2;2M");
        // Drags only when asked for.
        let drag = ev(MouseEventKind::Drag(MouseButton::Left));
        assert_eq!(encode(&drag, 1, 1, mode, None), None);
        let mode = mode | TermMode::MOUSE_DRAG;
        assert_eq!(encode(&drag, 1, 1, mode, None).unwrap(), b"\x1b[<32;2;2M");
    }

    #[test]
    fn modifiers_add_up() {
        let mode = TermMode::MOUSE_REPORT_CLICK | TermMode::SGR_MOUSE;
        let mut down = ev(MouseEventKind::Down(MouseButton::Middle));
        down.modifiers = KeyModifiers::SHIFT | KeyModifiers::CONTROL;
        assert_eq!(encode(&down, 0, 0, mode, None).unwrap(), b"\x1b[<21;1;1M");
    }

    #[test]
    fn x10_encoding() {
        let mode = TermMode::MOUSE_REPORT_CLICK;
        let down = ev(MouseEventKind::Down(MouseButton::Left));
        assert_eq!(encode(&down, 0, 0, mode, None).unwrap(), b"\x1b[M !!");
        let up = ev(MouseEventKind::Up(MouseButton::Left));
        assert_eq!(encode(&up, 2, 3, mode, None).unwrap(), b"\x1b[M##$");
        // Past 223 it sticks at the last byte.
        assert_eq!(encode(&down, 300, 0, mode, None).unwrap()[4], 255);
        let utf8 = mode | TermMode::UTF8_MOUSE;
        let out = encode(&down, 300, 0, utf8, None).unwrap();
        assert_eq!(&out[4..], "\u{14d}!".as_bytes());
    }

    #[test]
    fn motion_needs_any_event_mode() {
        let moved = ev(MouseEventKind::Moved);
        let click = TermMode::MOUSE_REPORT_CLICK | TermMode::SGR_MOUSE;
        assert_eq!(encode(&moved, 0, 0, click, None), None);
        let any = click | TermMode::MOUSE_MOTION;
        assert_eq!(encode(&moved, 0, 0, any, None).unwrap(), b"\x1b[<35;1;1M");
        // A move with a button held (gpm) is a drag.
        let drag = click | TermMode::MOUSE_DRAG;
        assert_eq!(
            encode(&moved, 0, 0, drag, Some(MouseButton::Left)).unwrap(),
            b"\x1b[<32;1;1M"
        );
    }

    #[test]
    fn frame_parts() {
        let r = Rect::new(10, 5, 20, 10);
        assert_eq!(part(r, 9, 5), None);
        assert_eq!(part(r, 15, 5), Some(Part::Title));
        assert_eq!(part(r, 10, 5), Some(Part::Title));
        assert_eq!(part(r, 15, 8), Some(Part::Inside));
        let edge = |left, right, bottom| {
            Some(Part::Edge(Edges {
                left,
                right,
                bottom,
            }))
        };
        assert_eq!(part(r, 10, 8), edge(true, false, false));
        assert_eq!(part(r, 29, 8), edge(false, true, false));
        assert_eq!(part(r, 15, 14), edge(false, false, true));
        assert_eq!(part(r, 29, 14), edge(false, true, true));
    }

    #[test]
    fn resize_and_move_stay_in_bounds() {
        let area = Rect::new(0, 1, 80, 22);
        let start = Rect::new(10, 5, 30, 10);
        let right = Edges {
            right: true,
            bottom: true,
            ..Edges::default()
        };
        assert_eq!(
            resized(start, right, 5, 2, area, (8, 3)),
            Rect::new(10, 5, 35, 12)
        );
        assert_eq!(
            resized(start, right, -100, -100, area, (8, 3)),
            Rect::new(10, 5, 8, 3)
        );
        assert_eq!(
            resized(start, right, 100, 100, area, (8, 3)),
            Rect::new(10, 5, 70, 18)
        );
        let left = Edges {
            left: true,
            ..Edges::default()
        };
        assert_eq!(
            resized(start, left, -4, 0, area, (8, 3)),
            Rect::new(6, 5, 34, 10)
        );
        assert_eq!(
            resized(start, left, 100, 0, area, (8, 3)),
            Rect::new(32, 5, 8, 10)
        );
        assert_eq!(moved(start, -50, -50, area), Rect::new(0, 1, 30, 10));
        assert_eq!(moved(start, 100, 100, area), Rect::new(50, 13, 30, 10));
    }

    #[test]
    fn wheel_on_the_alternate_screen_sends_arrows() {
        assert_eq!(wheel_keys(true, 2, TermMode::NONE), b"\x1b[A\x1b[A");
        assert_eq!(wheel_keys(false, 1, TermMode::APP_CURSOR), b"\x1bOB");
    }

    #[test]
    fn config_checks_scroll_lines() {
        assert!(MouseConfig::default().check().is_ok());
        let bad = MouseConfig {
            scroll_lines: 0,
            ..MouseConfig::default()
        };
        assert!(bad.check().is_err());
        let slow = MouseConfig {
            sensitivity: 0.05,
            ..MouseConfig::default()
        };
        assert!(slow.check().is_err());
    }
}
