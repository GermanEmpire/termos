//! The "termos (TTY)" entry on the graphical login screen (GDM, SDDM):
//! termos straight on the session's virtual console, without cage or a
//! terminal emulator, the same as after a TTY login.
//!
//! `/usr/share/wayland-sessions/termos-tty.desktop` runs
//! `termos --tty-session`. The display manager gives the session its own
//! VT, makes it the session's controlling terminal and switches to it,
//! but leaves it ready for a Wayland compositor: in graphics mode (the
//! console draws nothing), switched by the display manager, cursor
//! hidden, and stdin, stdout and stderr not on it (GDM hands the session
//! /dev/null and the journal). [`prepare`] takes the VT back for text:
//! it opens it, puts it on stdin, stdout and stderr, turns text mode and
//! the keyboard back on, and lets the kernel switch VTs again. termos
//! then runs as a normal `--session`; quitting it ends the session and
//! the login screen comes back.

use std::ffi::OsStr;
use std::os::fd::{AsRawFd, IntoRawFd};

// <linux/kd.h> and <linux/vt.h>.
const KDSETMODE: libc::c_ulong = 0x4B3A;
const KDGETMODE: libc::c_ulong = 0x4B3B;
const KD_TEXT: libc::c_int = 0;
const KDGKBMODE: libc::c_ulong = 0x4B44;
const KDSKBMODE: libc::c_ulong = 0x4B45;
const K_UNICODE: libc::c_int = 3;
const VT_GETMODE: libc::c_ulong = 0x5601;
const VT_SETMODE: libc::c_ulong = 0x5602;
const VT_GETSTATE: libc::c_ulong = 0x5603;
const VT_ACTIVATE: libc::c_ulong = 0x5606;
const VT_AUTO: libc::c_char = 0;

#[repr(C)]
#[derive(Default)]
struct VtMode {
    mode: libc::c_char,
    waitv: libc::c_char,
    relsig: libc::c_short,
    acqsig: libc::c_short,
    frsig: libc::c_short,
}

#[repr(C)]
#[derive(Default)]
struct VtStat {
    v_active: libc::c_ushort,
    v_signal: libc::c_ushort,
    v_state: libc::c_ushort,
}

/// Get the session's VT ready for termos. Called from main before any
/// thread starts. On an error termos can't run here: the caller says so
/// (in the journal) and exits, and the login screen comes back.
pub fn prepare() -> anyhow::Result<()> {
    let vtnr = std::env::var("XDG_VTNR").ok();
    let tty = open_vt(vtnr.as_deref())?;
    let fd = tty.as_raw_fd();
    let number = vt_number(fd);
    let name = match number {
        Some(n) => format!("/dev/tty{n}"),
        None => "a terminal that is not a VT (such as kmscon)".into(),
    };
    eprintln!("termos: TTY session on {name}");

    // SAFETY: plain ioctls on a file descriptor we own, with arguments of
    // the types <linux/kd.h> and <linux/vt.h> give them.
    unsafe {
        // Text mode, so the console draws again (the display manager
        // left it in graphics mode for a compositor).
        let mut mode: libc::c_int = KD_TEXT;
        if libc::ioctl(fd, KDGETMODE as _, &mut mode) == 0 && mode != KD_TEXT {
            warn(
                libc::ioctl(fd, KDSETMODE as _, KD_TEXT),
                "turn on text mode",
            );
        }
        // The keyboard in normal mode, in case something turned it off.
        let mut kb: libc::c_int = K_UNICODE;
        if libc::ioctl(fd, KDGKBMODE as _, &mut kb) == 0 && keyboard_needs_reset(kb) {
            warn(
                libc::ioctl(fd, KDSKBMODE as _, K_UNICODE as libc::c_ulong),
                "turn on the keyboard",
            );
        }
        // Ctrl-Alt-F1..F12 switch VTs on their own again (the display
        // manager switched them itself, by signals, for a compositor).
        let mut vt_mode = VtMode::default();
        if libc::ioctl(fd, VT_GETMODE as _, &mut vt_mode) == 0 && vt_mode.mode != VT_AUTO {
            let auto = VtMode::default();
            warn(
                libc::ioctl(fd, VT_SETMODE as _, &auto),
                "let the kernel switch VTs",
            );
        }
        // Show this VT, if the display manager hasn't yet.
        let mut state = VtStat::default();
        if let Some(n) = number
            && libc::ioctl(fd, VT_GETSTATE as _, &mut state) == 0
            && state.v_active != n
        {
            warn(
                libc::ioctl(fd, VT_ACTIVATE as _, n as libc::c_ulong),
                "switch to the VT",
            );
        }
    }

    // stdin, stdout and stderr on the VT: termos draws there, and the
    // console code (font, mouse, blanking) finds the VT on stdin.
    let raw = tty.into_raw_fd();
    // SAFETY: dup2 onto the standard descriptors, then close our copy
    // unless it already is one of them.
    unsafe {
        for target in 0..3 {
            if raw != target && libc::dup2(raw, target) < 0 {
                anyhow::bail!(
                    "could not put {name} on fd {target}: {}",
                    std::io::Error::last_os_error()
                );
            }
        }
        if raw > 2 {
            libc::close(raw);
        }
    }

    // SAFETY: called from main before any thread starts.
    unsafe {
        for (var, value) in environment(number.is_some()) {
            match value {
                Some(v) => std::env::set_var(var, v),
                None => std::env::remove_var(var),
            }
        }
    }
    Ok(())
}

/// The VT: the controlling terminal the display manager gave the session
/// (GDM, SDDM, ly), else `/dev/ttyN` from `XDG_VTNR`, made the controlling
/// terminal (as much as the permissions allow).
fn open_vt(vtnr: Option<&str>) -> anyhow::Result<std::fs::File> {
    let rw = || {
        let mut o = std::fs::OpenOptions::new();
        o.read(true).write(true);
        o
    };
    // The controlling terminal: the VT, or (ly on kmscon) the terminal ly
    // runs on, which is not a VT but works as well.
    if let Ok(tty) = rw().open("/dev/tty") {
        return Ok(tty);
    }
    let Some(path) = vt_path(vtnr) else {
        anyhow::bail!(
            "the login screen gave this session no virtual console \
             (no controlling terminal and no XDG_VTNR)"
        );
    };
    use std::os::unix::fs::OpenOptionsExt;
    let tty = rw()
        .custom_flags(libc::O_NOCTTY)
        .open(&path)
        .map_err(|err| anyhow::anyhow!("could not open {path}: {err}"))?;
    if !is_vt(tty.as_raw_fd()) {
        anyhow::bail!("{path} is not a virtual console");
    }
    // SAFETY: setsid and TIOCSCTTY take no pointers. Either may fail (we
    // already lead a process group, or the VT belongs to another session);
    // termos still runs, only without job-control signals from the VT.
    unsafe {
        libc::setsid();
        if libc::ioctl(tty.as_raw_fd(), libc::TIOCSCTTY as _, 0) < 0 {
            eprintln!(
                "termos: {path} is not this session's terminal: {}",
                std::io::Error::last_os_error()
            );
        }
    }
    Ok(tty)
}

/// `/dev/ttyN` for `XDG_VTNR=N`.
fn vt_path(vtnr: Option<&str>) -> Option<String> {
    let n: u16 = vtnr?.trim().parse().ok()?;
    (n > 0).then(|| format!("/dev/tty{n}"))
}

fn is_vt(fd: libc::c_int) -> bool {
    const KDGKBTYPE: libc::c_ulong = 0x4B33;
    let mut kind: libc::c_char = 0;
    // SAFETY: KDGKBTYPE writes one char to the pointer it is given.
    unsafe { libc::ioctl(fd, KDGKBTYPE as _, &mut kind) == 0 }
}

/// The VT's number, from its device number (major 4, minor 1 to 63).
/// Opened as `/dev/tty`, neither its name nor fstat says, so ask the
/// terminal itself (TIOCGDEV).
fn vt_number(fd: libc::c_int) -> Option<u16> {
    let mut dev: libc::c_uint = 0;
    // SAFETY: TIOCGDEV writes the device number to the pointer.
    if unsafe { libc::ioctl(fd, libc::TIOCGDEV as _, &mut dev) } == 0 {
        let dev = libc::dev_t::from(dev);
        return vt_from_rdev(libc::major(dev), libc::minor(dev));
    }
    // SAFETY: fstat fills the struct it is given.
    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    if unsafe { libc::fstat(fd, &mut st) } != 0 {
        return None;
    }
    vt_from_rdev(libc::major(st.st_rdev), libc::minor(st.st_rdev))
}

fn vt_from_rdev(major: u32, minor: u32) -> Option<u16> {
    (major == 4 && (1..64).contains(&minor)).then_some(minor as u16)
}

/// Whether the keyboard mode is one where typing doesn't reach the
/// console as text: K_RAW (0), K_MEDIUMRAW (2) or K_OFF (4).
fn keyboard_needs_reset(mode: libc::c_int) -> bool {
    matches!(mode, 0 | 2 | 4)
}

fn warn(ret: libc::c_int, what: &str) {
    if ret < 0 {
        eprintln!(
            "termos: could not {what}: {}",
            std::io::Error::last_os_error()
        );
    }
}

/// The environment changes for a console session: the Linux console's
/// terminal type, and nothing that points at a display server.
/// On another terminal (kmscon) its own `TERM` stays.
fn environment(vt: bool) -> Vec<(&'static str, Option<&'static OsStr>)> {
    let mut env = vec![
        ("WAYLAND_DISPLAY", None),
        ("WAYLAND_SOCKET", None),
        ("DISPLAY", None),
        ("XAUTHORITY", None),
        ("TERMOS_GRAPHICAL", None),
        ("XDG_CURRENT_DESKTOP", Some(OsStr::new("termos"))),
    ];
    if vt {
        env.push(("TERM", Some(OsStr::new("linux"))));
        env.push(("COLORTERM", None));
    }
    env
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vt_path_from_xdg_vtnr() {
        assert_eq!(vt_path(Some("2")).as_deref(), Some("/dev/tty2"));
        assert_eq!(vt_path(Some(" 7\n")).as_deref(), Some("/dev/tty7"));
        assert_eq!(vt_path(Some("0")), None);
        assert_eq!(vt_path(Some("auto")), None);
        assert_eq!(vt_path(None), None);
    }

    #[test]
    fn vt_number_from_device() {
        assert_eq!(vt_from_rdev(4, 2), Some(2));
        assert_eq!(vt_from_rdev(4, 63), Some(63));
        assert_eq!(vt_from_rdev(4, 0), None); // tty0, the current VT
        assert_eq!(vt_from_rdev(4, 64), None); // ttyS0
        assert_eq!(vt_from_rdev(136, 2), None); // a pty
    }

    #[test]
    fn keyboard_reset_only_when_typing_is_off() {
        assert!(keyboard_needs_reset(4)); // K_OFF
        assert!(keyboard_needs_reset(0)); // K_RAW
        assert!(keyboard_needs_reset(2)); // K_MEDIUMRAW
        assert!(!keyboard_needs_reset(1)); // K_XLATE
        assert!(!keyboard_needs_reset(3)); // K_UNICODE
    }

    #[test]
    fn environment_is_the_linux_console() {
        let env = environment(true);
        assert!(env.contains(&("TERM", Some(OsStr::new("linux")))));
        assert!(!environment(false).iter().any(|(var, _)| *var == "TERM"));
        for gone in ["WAYLAND_DISPLAY", "DISPLAY", "TERMOS_GRAPHICAL"] {
            assert!(env.contains(&(gone, None)), "{gone} stays set");
        }
    }
}
