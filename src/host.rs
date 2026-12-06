//! The host terminal termos draws on: raw mode, the alternate screen, and
//! putting everything back on exit, on a signal or on a panic.

use std::io::{self, IsTerminal, Write};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use ratatui::crossterm::cursor::{MoveTo, SetCursorStyle, Show};
use ratatui::crossterm::event::{
    DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
};
use ratatui::crossterm::style::ResetColor;
use ratatui::crossterm::terminal::{
    Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::crossterm::{execute, queue};

static ACTIVE: AtomicBool = AtomicBool::new(false);
/// Whether the host terminal reports the mouse to termos.
static MOUSE: AtomicBool = AtomicBool::new(false);
/// termos loaded colours into the console (1) or the terminal emulator
/// (2): [`restore`] puts its own back.
static PALETTE: AtomicU8 = AtomicU8::new(0);

/// Say which colours termos has loaded, by the codes that undo it
/// (`CONSOLE_RESET` or `OSC_RESET`), or `None`.
pub fn set_palette_reset(reset: Option<&[u8]>) {
    let n = match reset {
        None => 0,
        Some(r) if r == crate::color::CONSOLE_RESET => 1,
        Some(_) => 2,
    };
    PALETTE.store(n, Ordering::SeqCst);
}

/// Have the host terminal report mouse clicks, drags, motion and the
/// wheel (SGR encoding), or stop it, leaving the mouse to the terminal's
/// own text selection.
pub fn set_mouse_capture(on: bool) {
    if !ACTIVE.load(Ordering::SeqCst) || MOUSE.swap(on, Ordering::SeqCst) == on {
        return;
    }
    let mut out = io::stdout();
    let _ = if on {
        execute!(out, EnableMouseCapture)
    } else {
        execute!(out, DisableMouseCapture)
    };
}

/// What kind of host terminal this is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HostInfo {
    /// The Linux virtual console (`TERM=linux`): 8 or 16 colours, no cursor
    /// shapes, no Super key.
    pub console: bool,
    /// Whether to draw window frames with Unicode box-drawing characters
    /// rather than ASCII `+-|`.
    pub unicode: bool,
    /// Whether rounded corners (`╭╮╰╯`) can be shown: not on the Linux
    /// console, whose fonts don't have them.
    pub rounded: bool,
}

impl HostInfo {
    pub fn from_env() -> Self {
        let var = |name| std::env::var(name).ok();
        let locale = ["LC_ALL", "LC_CTYPE", "LANG"]
            .into_iter()
            .find_map(|name| var(name).filter(|v| !v.is_empty()));
        let forced = var("TERMOS_BORDERS");
        let console = var("TERM").is_some_and(|t| t == "linux");
        Self {
            console,
            unicode: unicode_borders(forced.as_deref(), locale.as_deref()),
            rounded: rounded_corners(
                forced.as_deref(),
                console || crate::console::is_virtual_console(),
            ),
        }
    }
}

/// Unicode frames need a UTF-8 locale (the Linux console draws box
/// characters only then). `TERMOS_BORDERS=ascii` or `unicode` overrides.
fn unicode_borders(forced: Option<&str>, locale: Option<&str>) -> bool {
    match forced {
        Some("ascii") => false,
        Some("unicode" | "rounded") => true,
        _ => locale.is_some_and(|l| {
            let l = l.to_ascii_lowercase();
            l.contains("utf-8") || l.contains("utf8")
        }),
    }
}

/// Rounded corners need a terminal emulator: console fonts have only the
/// square box characters. `TERMOS_BORDERS=rounded` allows them anyway
/// (for a console font that has them).
fn rounded_corners(forced: Option<&str>, console: bool) -> bool {
    forced == Some("rounded") || !console
}

/// Takes over the host terminal. Dropping it, or calling [`restore`], puts
/// the terminal back the way it was.
pub struct HostGuard {
    info: HostInfo,
}

impl HostGuard {
    pub fn enter(info: HostInfo) -> anyhow::Result<Self> {
        if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
            anyhow::bail!("termos must run in a terminal or on a TTY");
        }
        install_panic_hook(info);
        enable_raw_mode()?;
        ACTIVE.store(true, Ordering::SeqCst);
        execute!(io::stdout(), EnterAlternateScreen, EnableBracketedPaste)?;
        Ok(Self { info })
    }
}

impl Drop for HostGuard {
    fn drop(&mut self) {
        restore(self.info);
    }
}

/// Leave raw mode and the alternate screen and show the cursor again. Safe
/// to call more than once; only the first call does anything.
pub fn restore(info: HostInfo) {
    if !ACTIVE.swap(false, Ordering::SeqCst) {
        return;
    }
    let mut out = io::stdout();
    if MOUSE.swap(false, Ordering::SeqCst) {
        let _ = queue!(out, DisableMouseCapture);
    }
    let _ = queue!(out, ResetColor, DisableBracketedPaste);
    match PALETTE.swap(0, Ordering::SeqCst) {
        1 => drop(out.write_all(crate::color::CONSOLE_RESET)),
        2 => drop(out.write_all(crate::color::OSC_RESET)),
        _ => {}
    }
    if info.console {
        // The Linux console has no alternate screen, so wipe what termos
        // drew instead of leaving it behind the login prompt.
        let _ = queue!(out, Clear(ClearType::All), MoveTo(0, 0));
    } else {
        let _ = queue!(out, SetCursorStyle::DefaultUserShape);
    }
    let _ = queue!(out, LeaveAlternateScreen, Show);
    let _ = out.flush();
    let _ = disable_raw_mode();
}

/// On a panic, give the terminal back before the message is printed, or
/// the message is lost on the alternate screen and the TTY stays raw.
fn install_panic_hook(info: HostInfo) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        restore(info);
        previous(panic);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn border_style_follows_locale_and_override() {
        assert!(unicode_borders(None, Some("de_DE.UTF-8")));
        assert!(unicode_borders(None, Some("C.utf8")));
        assert!(!unicode_borders(None, Some("C")));
        assert!(!unicode_borders(None, None));
        assert!(!unicode_borders(Some("ascii"), Some("en_US.UTF-8")));
        assert!(unicode_borders(Some("unicode"), Some("C")));
        assert!(unicode_borders(Some("rounded"), Some("C")));
    }

    #[test]
    fn rounded_corners_need_an_emulator() {
        assert!(rounded_corners(None, false));
        assert!(!rounded_corners(None, true));
        assert!(!rounded_corners(Some("unicode"), true));
        assert!(rounded_corners(Some("rounded"), true));
    }
}
