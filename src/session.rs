//! termos as a session: the login shell, or the program a systemd unit runs
//! on a TTY in place of the login prompt. A few things have to be right
//! before the first window opens.

use std::path::Path;

use crate::config::Session;

/// Get the environment ready for the windows. Call it before any thread
/// starts, as it sets environment variables.
pub fn prepare(config: &Session, session: bool) {
    let current = std::env::var("SHELL").ok();
    if let Some(shell) = choose_shell(&config.shell, current.as_deref(), is_termos, |p| {
        Path::new(p).exists()
    }) {
        // SAFETY: called from main before the runtime or any other thread
        // starts, so nothing else reads the environment at the same time.
        unsafe { std::env::set_var("SHELL", shell) };
    }

    // systemd and some login setups start in `/`; windows should open at
    // home, as a shell at the login prompt does.
    if session
        && std::env::current_dir().is_ok_and(|d| d == Path::new("/"))
        && let Some(home) = std::env::var_os("HOME").filter(|h| !h.is_empty())
    {
        let _ = std::env::set_current_dir(home);
    }
}

/// The shell windows should run, when `$SHELL` has to change: the one in
/// the config, or a real shell when `$SHELL` is missing or is termos itself
/// (termos as the login shell would otherwise open termos in every
/// window). `None` keeps `$SHELL` as it is.
fn choose_shell(
    configured: &str,
    current: Option<&str>,
    is_self: impl Fn(&str) -> bool,
    exists: impl Fn(&str) -> bool,
) -> Option<String> {
    let configured = configured.trim();
    if !configured.is_empty() {
        return Some(configured.to_string());
    }
    match current {
        Some(shell) if !shell.trim().is_empty() && !is_self(shell) => None,
        _ => Some(
            if exists("/bin/bash") {
                "/bin/bash"
            } else {
                "/bin/sh"
            }
            .to_string(),
        ),
    }
}

/// Whether `shell` is this termos: its name is `termos`, or it is the
/// same file as the running program.
fn is_termos(shell: &str) -> bool {
    let path = Path::new(shell);
    if path.file_name().is_some_and(|n| n == "termos") {
        return true;
    }
    match (std::fs::canonicalize(path), std::env::current_exe()) {
        (Ok(a), Ok(b)) => std::fs::canonicalize(b).is_ok_and(|b| a == b),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pick(configured: &str, current: Option<&str>, bash: bool) -> Option<String> {
        choose_shell(
            configured,
            current,
            |s| s.ends_with("/termos"),
            |p| bash || p != "/bin/bash",
        )
    }

    #[test]
    fn keeps_a_normal_shell() {
        assert_eq!(pick("", Some("/usr/bin/zsh"), true), None);
    }

    #[test]
    fn the_config_wins() {
        assert_eq!(
            pick("/usr/bin/fish", Some("/bin/bash"), true).as_deref(),
            Some("/usr/bin/fish")
        );
    }

    #[test]
    fn never_runs_termos_in_a_window() {
        assert_eq!(
            pick("", Some("/usr/bin/termos"), true).as_deref(),
            Some("/bin/bash")
        );
        assert_eq!(
            pick("", Some("/usr/bin/termos"), false).as_deref(),
            Some("/bin/sh")
        );
        assert_eq!(pick("", None, true).as_deref(), Some("/bin/bash"));
        assert_eq!(pick("", Some(""), true).as_deref(), Some("/bin/bash"));
    }

    #[test]
    fn knows_itself_by_name() {
        assert!(is_termos("/usr/bin/termos"));
        assert!(is_termos("termos"));
        assert!(!is_termos("/bin/sh"));
    }
}
