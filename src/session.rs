//! termos as a session: the login shell, or the program a systemd unit runs
//! on a TTY in place of the login prompt. A few things have to be right
//! before the first window opens.

use std::path::Path;

use crate::config::Session;

/// Get the environment ready for the windows. Call it before any thread
/// starts, as it sets environment variables.
pub fn prepare(config: &Session, session: bool) {
    let current = std::env::var("SHELL").ok();
    let account = account_shell();
    if let Some(shell) = choose_shell(
        &config.shell,
        current.as_deref(),
        account.as_deref(),
        is_termos,
        |p| Path::new(p).exists(),
    ) {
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

/// The login shell of the user termos runs as, from the user database
/// (what `chsh` sets).
fn account_shell() -> Option<String> {
    // SAFETY: getpwuid returns a pointer into static storage or NULL;
    // main is still single-threaded, so nothing else calls it now.
    unsafe {
        let pw = libc::getpwuid(libc::getuid());
        if pw.is_null() || (*pw).pw_shell.is_null() {
            return None;
        }
        let shell = std::ffi::CStr::from_ptr((*pw).pw_shell);
        shell.to_str().ok().map(str::to_string)
    }
}

/// The shell windows should run, when `$SHELL` has to change: the one in
/// the config; else the account's login shell (what `chsh` set), so
/// windows get your shell whatever started termos; else `$SHELL`; else
/// bash or sh. termos itself never counts (termos as the login shell
/// would open termos in every window). `None` keeps `$SHELL` as it is.
fn choose_shell(
    configured: &str,
    current: Option<&str>,
    account: Option<&str>,
    is_self: impl Fn(&str) -> bool,
    exists: impl Fn(&str) -> bool,
) -> Option<String> {
    let configured = configured.trim();
    if !configured.is_empty() {
        return Some(configured.to_string());
    }
    let usable = |s: &str| !s.trim().is_empty() && !is_self(s);
    let current = current.filter(|s| usable(s));
    let chosen = match account.filter(|s| usable(s) && exists(s)) {
        Some(shell) => shell.to_string(),
        None if current.is_some() => return None,
        None => if exists("/bin/bash") {
            "/bin/bash"
        } else {
            "/bin/sh"
        }
        .to_string(),
    };
    (current != Some(chosen.as_str())).then_some(chosen)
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
        pick_with(configured, current, None, bash)
    }

    fn pick_with(
        configured: &str,
        current: Option<&str>,
        account: Option<&str>,
        bash: bool,
    ) -> Option<String> {
        choose_shell(
            configured,
            current,
            account,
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
    fn the_account_shell_wins_over_shell() {
        let zsh = Some("/usr/bin/zsh");
        assert_eq!(
            pick_with("", Some("/bin/bash"), zsh, true).as_deref(),
            Some("/usr/bin/zsh")
        );
        assert_eq!(
            pick_with("", None, zsh, true).as_deref(),
            Some("/usr/bin/zsh")
        );
        assert_eq!(pick_with("", Some("/usr/bin/zsh"), zsh, true), None);
        // The config still wins.
        assert_eq!(
            pick_with("/usr/bin/fish", Some("/bin/bash"), zsh, true).as_deref(),
            Some("/usr/bin/fish")
        );
        // termos as the login shell: $SHELL, else bash.
        let termos = Some("/usr/bin/termos");
        assert_eq!(pick_with("", Some("/usr/bin/zsh"), termos, true), None);
        assert_eq!(
            pick_with("", Some("/usr/bin/termos"), termos, true).as_deref(),
            Some("/bin/bash")
        );
    }

    #[test]
    fn knows_itself_by_name() {
        assert!(is_termos("/usr/bin/termos"));
        assert!(is_termos("termos"));
        assert!(!is_termos("/bin/sh"));
    }
}
