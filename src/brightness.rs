//! The screen's brightness: read from `/sys/class/backlight`, and set
//! with `brightnessctl` when it is installed, else by writing that file
//! (needs the `video` group or a udev rule), else through systemd-logind,
//! which lets the user of the session on screen set it without either.
//!
//! On a bare TTY nothing turns the laptop's own brightness keys into a
//! change on most machines (a desktop does that elsewhere), so termos can
//! watch for them itself in `/dev/input` (see `spawn_keys`).

use std::path::{Path, PathBuf};

/// Where the kernel lists the backlights.
pub const SYS_BACKLIGHT: &str = "/sys/class/backlight";

/// One backlight, such as `intel_backlight` or `amdgpu_bl0`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Backlight {
    /// What `[bar.brightness] device` asked for when it was found, so a
    /// config reload looks again.
    pub wanted: String,
    pub name: String,
    path: PathBuf,
    /// The value for full brightness.
    pub max: u32,
}

/// Why the brightness did not change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SetError {
    /// No backlight, such as on a desktop PC or in a VM.
    NoBacklight,
    /// Nothing that may write it: no brightnessctl, not in the `video`
    /// group, no logind session.
    NoPermission,
}

impl SetError {
    /// What a popup says.
    pub fn message(&self) -> &'static str {
        match self {
            SetError::NoBacklight => "no backlight found in /sys/class/backlight",
            SetError::NoPermission => {
                "not allowed to change it: install brightnessctl, or join the video group"
            }
        }
    }
}

/// The backlight called `wanted` in `dir`, or with `wanted` empty the
/// first firmware one, then platform, then raw (the order the kernel
/// docs advise: firmware ones know the panel best).
pub fn find(dir: &Path, wanted: &str) -> Option<Backlight> {
    let read = |path: &Path| -> Option<Backlight> {
        let max = read_number(&path.join("max_brightness")).filter(|m| *m > 0)?;
        Some(Backlight {
            wanted: wanted.to_string(),
            name: path.file_name()?.to_string_lossy().into_owned(),
            path: path.to_path_buf(),
            max,
        })
    };
    if !wanted.is_empty() {
        return read(&dir.join(wanted));
    }
    let mut all: Vec<(u8, String, PathBuf)> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|entry| {
            let path = entry.path();
            let rank = match std::fs::read_to_string(path.join("type"))
                .unwrap_or_default()
                .trim()
            {
                "firmware" => 0,
                "platform" => 1,
                "raw" => 2,
                _ => 3,
            };
            (rank, entry.file_name().to_string_lossy().into_owned(), path)
        })
        .collect();
    all.sort();
    all.iter().find_map(|(_, _, path)| read(path))
}

fn read_number(path: &Path) -> Option<u32> {
    std::fs::read_to_string(path).ok()?.trim().parse().ok()
}

impl Backlight {
    /// Whether it is still there (a reload, a driver change).
    pub fn exists(&self) -> bool {
        self.path.join("brightness").exists()
    }

    /// The brightness as the driver counts it, 0 to `max`.
    pub fn raw(&self) -> Option<u32> {
        read_number(&self.path.join("brightness")).map(|r| r.min(self.max))
    }

    /// `raw` in percent of `max`.
    pub fn percent(&self, raw: u32) -> u8 {
        percent(raw, self.max)
    }

    /// Set the brightness to `raw`: brightnessctl, then the sysfs file,
    /// then logind.
    pub fn set(&self, raw: u32) -> Result<(), SetError> {
        let value = raw.to_string();
        if crate::bar::run("brightnessctl", &["-q", "-d", &self.name, "set", &value]).is_some() {
            return Ok(());
        }
        if std::fs::write(self.path.join("brightness"), &value).is_ok() {
            return Ok(());
        }
        // systemd 243 and later: the user of the active session may set
        // the backlight of its seat without any group.
        let logind = crate::bar::run(
            "busctl",
            &[
                "call",
                "org.freedesktop.login1",
                "/org/freedesktop/login1/session/auto",
                "org.freedesktop.login1.Session",
                "SetBrightness",
                "ssu",
                "backlight",
                &self.name,
                &value,
            ],
        );
        logind.map(|_| ()).ok_or(SetError::NoPermission)
    }
}

fn percent(raw: u32, max: u32) -> u8 {
    if max == 0 {
        return 0;
    }
    ((u64::from(raw) * 100 + u64::from(max) / 2) / u64::from(max)).min(100) as u8
}

/// The raw value one `step` (percent) up or down from `raw`, never below
/// `min` percent (but at least 1 when `min` is above 0) and never past
/// `max`. Always moves at least one unit when it can, so a panel with
/// few levels still answers every press.
pub fn target(raw: u32, max: u32, up: bool, step: u8, min: u8) -> u32 {
    let unit = |p: u32| ((u64::from(p) * u64::from(max) + 50) / 100) as u32;
    let now = u32::from(percent(raw, max));
    let floor = if min == 0 {
        0
    } else {
        unit(u32::from(min)).max(1)
    };
    let next = if up {
        unit((now + u32::from(step)).min(100)).max(raw + 1).min(max)
    } else {
        unit(now.saturating_sub(u32::from(step)))
            .min(raw.saturating_sub(1))
            .max(floor)
    };
    // Already below the floor (set by something else): do not jump up.
    if !up && next > raw { raw } else { next }
}

/// What the brightness key watcher saw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyEvent {
    /// A brightness key, and nothing else changed the brightness: termos
    /// should.
    Press { up: bool },
    /// A brightness key, and the firmware or kernel already changed it:
    /// only show the new level.
    Changed,
}

/// Linux key codes.
const KEY_BRIGHTNESSDOWN: u16 = 224;
const KEY_BRIGHTNESSUP: u16 = 225;
const EV_KEY: u16 = 1;

/// Watch every input device that has brightness keys, on a thread, and
/// call `send` for each press (and its auto-repeat) while `wanted` says
/// so and termos's console is on screen. `device` is the backlight to
/// compare before and after. Returns false when no such device can be
/// read (not in the `input` group): then nothing is started.
#[cfg(target_os = "linux")]
pub fn spawn_keys(
    wanted: std::sync::Arc<std::sync::atomic::AtomicBool>,
    device: std::sync::Arc<std::sync::Mutex<String>>,
    send: impl Fn(KeyEvent) -> bool + Send + 'static,
) -> bool {
    use std::os::fd::AsRawFd;
    use std::sync::atomic::Ordering;
    use std::time::Duration;

    let Ok(dir) = std::fs::read_dir("/dev/input") else {
        return false;
    };
    let files: Vec<std::fs::File> = dir
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("event"))
        .filter_map(|e| std::fs::File::open(e.path()).ok())
        .filter(|f| has_brightness_keys(f.as_raw_fd()))
        .collect();
    if files.is_empty() {
        return false;
    }
    let started = std::thread::Builder::new()
        .name("brightness-keys".into())
        .spawn(move || {
            let size = std::mem::size_of::<libc::input_event>();
            let mut fds: Vec<libc::pollfd> = files
                .iter()
                .map(|f| libc::pollfd {
                    fd: f.as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                })
                .collect();
            let mut buf = vec![0u8; size * 64];
            loop {
                // SAFETY: fds is a valid array of pollfd for its length.
                let n = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as _, -1) };
                if n < 0 {
                    if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                        continue;
                    }
                    return;
                }
                let mut pressed: Option<bool> = None;
                for pfd in &mut fds {
                    if pfd.revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0 {
                        // Unplugged: stop polling it.
                        pfd.fd = -1;
                        continue;
                    }
                    if pfd.revents & libc::POLLIN == 0 {
                        continue;
                    }
                    // SAFETY: buf is writable for its length.
                    let got = unsafe { libc::read(pfd.fd, buf.as_mut_ptr().cast(), buf.len()) };
                    if got <= 0 {
                        continue;
                    }
                    for chunk in buf[..got as usize].chunks_exact(size) {
                        // SAFETY: input_event is plain data, and chunk is
                        // exactly its size.
                        let ev: libc::input_event =
                            unsafe { std::ptr::read_unaligned(chunk.as_ptr().cast()) };
                        // 1 is a press, 2 the key held down.
                        if ev.type_ == EV_KEY && (ev.value == 1 || ev.value == 2) {
                            match ev.code {
                                KEY_BRIGHTNESSUP => pressed = Some(true),
                                KEY_BRIGHTNESSDOWN => pressed = Some(false),
                                _ => {}
                            }
                        }
                    }
                }
                if fds.iter().all(|p| p.fd < 0) {
                    return;
                }
                let Some(up) = pressed else { continue };
                if !wanted.load(Ordering::SeqCst) || !crate::idle::console_in_front() {
                    continue;
                }
                // Many ThinkPads change the backlight in firmware or in
                // the kernel's ACPI video driver: then termos only shows
                // the level, instead of moving it a second time.
                let name = device.lock().map(|d| d.clone()).unwrap_or_default();
                let light = find(Path::new(SYS_BACKLIGHT), &name);
                let before = light.as_ref().and_then(Backlight::raw);
                std::thread::sleep(Duration::from_millis(120));
                let after = light.as_ref().and_then(Backlight::raw);
                let event = if before.is_some() && before != after {
                    KeyEvent::Changed
                } else {
                    KeyEvent::Press { up }
                };
                if !send(event) {
                    return;
                }
            }
        });
    started.is_ok()
}

#[cfg(not(target_os = "linux"))]
pub fn spawn_keys(
    _wanted: std::sync::Arc<std::sync::atomic::AtomicBool>,
    _device: std::sync::Arc<std::sync::Mutex<String>>,
    _send: impl Fn(KeyEvent) -> bool + Send + 'static,
) -> bool {
    false
}

/// Whether the input device on `fd` has the brightness keys
/// (EVIOCGBIT(EV_KEY)).
#[cfg(target_os = "linux")]
fn has_brightness_keys(fd: std::os::fd::RawFd) -> bool {
    const KEY_MAX: usize = 0x2ff;
    let mut bits = [0u8; KEY_MAX / 8 + 1];
    // _IOC(_IOC_READ, 'E', 0x20 + EV_KEY, len)
    let request: libc::c_ulong = (2 << 30)
        | ((bits.len() as libc::c_ulong) << 16)
        | ((b'E' as libc::c_ulong) << 8)
        | (0x20 + libc::c_ulong::from(EV_KEY));
    // SAFETY: EVIOCGBIT writes at most `bits.len()` bytes into bits.
    if unsafe { libc::ioctl(fd, request as _, bits.as_mut_ptr()) } < 0 {
        return false;
    }
    let has = |code: u16| bits[usize::from(code) / 8] & (1 << (code % 8)) != 0;
    has(KEY_BRIGHTNESSUP) || has(KEY_BRIGHTNESSDOWN)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn light(dir: &Path, name: &str, kind: &str, max: u32, now: u32) {
        let d = dir.join(name);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("type"), format!("{kind}\n")).unwrap();
        std::fs::write(d.join("max_brightness"), format!("{max}\n")).unwrap();
        std::fs::write(d.join("brightness"), format!("{now}\n")).unwrap();
    }

    #[test]
    fn finds_firmware_before_raw() {
        let dir = std::env::temp_dir().join(format!("termos-bl-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        light(&dir, "intel_backlight", "raw", 19393, 9696);
        light(&dir, "acpi_video0", "firmware", 15, 7);
        let found = find(&dir, "").unwrap();
        assert_eq!(found.name, "acpi_video0");
        assert_eq!(found.max, 15);
        let named = find(&dir, "intel_backlight").unwrap();
        assert_eq!(named.percent(named.raw().unwrap()), 50);
        assert!(find(&dir, "nope").is_none());
        assert!(find(&dir.join("missing"), "").is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn steps() {
        // Fine-grained panel: 5% steps.
        assert_eq!(target(500, 1000, true, 5, 1), 550);
        assert_eq!(target(500, 1000, false, 5, 1), 450);
        assert_eq!(target(980, 1000, true, 5, 1), 1000);
        assert_eq!(target(1000, 1000, true, 5, 1), 1000);
        // The floor: min 1% is 10, never 0.
        assert_eq!(target(30, 1000, false, 5, 1), 10);
        assert_eq!(target(10, 1000, false, 5, 1), 10);
        assert_eq!(target(30, 1000, false, 5, 0), 0);
        // Below the floor already: down leaves it.
        assert_eq!(target(3, 1000, false, 5, 1), 3);
        // 15 levels: every press still moves one.
        assert_eq!(target(7, 15, true, 5, 1), 8);
        assert_eq!(target(7, 15, false, 5, 1), 6);
        assert_eq!(target(1, 15, false, 5, 1), 1);
        assert_eq!(target(15, 15, true, 5, 1), 15);
    }

    #[test]
    fn percents() {
        assert_eq!(percent(0, 100), 0);
        assert_eq!(percent(7, 15), 47);
        assert_eq!(percent(19393, 19393), 100);
        assert_eq!(percent(5, 0), 0);
    }
}
