//! The host terminal termos draws on: raw mode, the alternate screen, and
//! putting everything back on exit, on a signal or on a panic.

use std::io::{self, IsTerminal, Write};
use std::sync::atomic::{AtomicBool, Ordering};

use ratatui::crossterm::cursor::{MoveTo, SetCursorStyle, Show};
use ratatui::crossterm::event::{DisableBracketedPaste, EnableBracketedPaste};
use ratatui::crossterm::style::ResetColor;
use ratatui::crossterm::terminal::{
    Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::crossterm::{execute, queue};

static ACTIVE: AtomicBool = AtomicBool::new(false);

/// What kind of host terminal this is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HostInfo {
    /// The Linux virtual console (`TERM=linux`): 8 or 16 colours, no cursor
    /// shapes, no Super key.
    pub console: bool,
}

impl HostInfo {
    pub fn from_env() -> Self {
        Self {
            console: std::env::var("TERM").is_ok_and(|t| t == "linux"),
        }
    }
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
    let _ = queue!(out, ResetColor, DisableBracketedPaste);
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
