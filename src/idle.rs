//! Doing something when nobody uses termos: `[idle]` in the config. After
//! `display_off` minutes without a key or the mouse the screen goes dark
//! (on a bare Linux TTY, by blanking the console), and after `suspend`
//! minutes the machine suspends, where it can. Any key or mouse movement
//! wakes the display again; the key that does is not passed on.
//!
//! [`Idle`] only decides; the event loop does the work (the console ioctl,
//! the suspend command) and tells it what input came, so the timing is
//! tested without a console.

use std::time::{Duration, Instant};

use serde::Deserialize;

/// `[idle]`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct IdleConfig {
    /// Minutes without input before the display goes off; 0 never. Only
    /// on a bare Linux TTY: in a terminal emulator the desktop owns the
    /// screen.
    pub display_off: u32,
    /// Minutes without input before the machine suspends; 0 never.
    pub suspend: u32,
    /// The same on battery; unset: as `suspend`.
    pub suspend_on_battery: Option<u32>,
    /// Seconds a "suspending in N s" popup shows first; 0 none.
    pub warning: u32,
    /// What suspends the machine.
    #[serde(deserialize_with = "crate::menu::common::argv")]
    pub command: Vec<String>,
    /// Suspend only on a bare TTY. In a terminal emulator you may be busy
    /// in other windows termos cannot see, and the desktop suspends on
    /// its own.
    pub only_tty: bool,
}

impl Default for IdleConfig {
    fn default() -> Self {
        Self {
            display_off: 5,
            suspend: 30,
            suspend_on_battery: Some(15),
            warning: 30,
            command: vec!["systemctl".into(), "suspend".into()],
            only_tty: true,
        }
    }
}

/// The longest time `[idle]` takes, in minutes: a week.
const MAX_MINUTES: u32 = 7 * 24 * 60;

impl IdleConfig {
    pub fn check(&self) -> anyhow::Result<()> {
        for (name, minutes) in [
            ("display_off", Some(self.display_off)),
            ("suspend", Some(self.suspend)),
            ("suspend_on_battery", self.suspend_on_battery),
        ] {
            if minutes.is_some_and(|m| m > MAX_MINUTES) {
                anyhow::bail!("[idle] {name} must be 0 to {MAX_MINUTES} minutes");
            }
        }
        if self.warning > 600 {
            anyhow::bail!("[idle] warning must be 0 to 600 seconds");
        }
        if self.command.is_empty() && (self.suspend > 0 || self.suspend_on_battery.unwrap_or(0) > 0)
        {
            anyhow::bail!("[idle] command is empty: set it, or suspend = 0");
        }
        Ok(())
    }

    /// Whether anything here needs the once-a-second tick.
    pub fn wanted(&self) -> bool {
        self.display_off > 0 || self.suspend > 0 || self.suspend_on_battery.unwrap_or(0) > 0
    }

    fn suspend_after(&self, on_battery: bool) -> Option<Duration> {
        let minutes = if on_battery {
            self.suspend_on_battery.unwrap_or(self.suspend)
        } else {
            self.suspend
        };
        (minutes > 0).then(|| Duration::from_secs(u64::from(minutes) * 60))
    }

    fn display_after(&self) -> Option<Duration> {
        (self.display_off > 0).then(|| Duration::from_secs(u64::from(self.display_off) * 60))
    }
}

/// What can and cannot happen here, read by the event loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Host {
    /// The display can be turned off (a Linux console).
    pub can_blank: bool,
    /// The machine can suspend and termos may do it.
    pub can_suspend: bool,
    /// Running on battery right now.
    pub on_battery: bool,
}

/// What the event loop should do now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Nothing,
    /// Ask whether something blocks this (systemd inhibitors), then call
    /// [`Idle::blanked`] or [`Idle::inhibited`].
    Blank,
    /// Show or update the popup: suspending in this many seconds.
    Warn(u64),
    /// Ask about inhibitors, then run the command and call
    /// [`Idle::suspended`], or [`Idle::inhibited`].
    Suspend,
}

/// How long to wait before asking again after an inhibitor said no.
const RETRY: Duration = Duration::from_secs(30);

/// The idle timers.
#[derive(Debug)]
pub struct Idle {
    pub config: IdleConfig,
    last_input: Instant,
    /// The display is off, by termos.
    blank: bool,
    /// The warning popup is up.
    warned: bool,
    /// An inhibitor said no; not before this again.
    retry_at: Option<Instant>,
}

impl Idle {
    pub fn new(config: IdleConfig, now: Instant) -> Self {
        Self {
            config,
            last_input: now,
            blank: false,
            warned: false,
            retry_at: None,
        }
    }

    /// New settings: the clock starts over.
    pub fn set_config(&mut self, config: IdleConfig, now: Instant) {
        self.config = config;
        self.input(now);
    }

    pub fn is_blank(&self) -> bool {
        self.blank
    }

    pub fn is_warning(&self) -> bool {
        self.warned
    }

    /// A key, the mouse, or the machine waking up: start over. True when
    /// the display should come back on.
    pub fn input(&mut self, now: Instant) -> bool {
        self.last_input = now;
        self.warned = false;
        self.retry_at = None;
        std::mem::take(&mut self.blank)
    }

    /// The display went off.
    pub fn blanked(&mut self) {
        self.blank = true;
    }

    /// Something blocks what was asked: ask again in a while.
    pub fn inhibited(&mut self, now: Instant) {
        self.retry_at = Some(now + RETRY);
        self.warned = false;
    }

    /// The suspend command ran: start over, so a failed one does not run
    /// again every second, but keep the display as it is.
    pub fn suspended(&mut self, now: Instant) {
        self.last_input = now;
        self.warned = false;
        self.retry_at = None;
    }

    /// Once a second: what to do now.
    pub fn tick(&mut self, now: Instant, host: Host) -> Step {
        if self.retry_at.is_some_and(|at| now < at) {
            return Step::Nothing;
        }
        let idle = now.saturating_duration_since(self.last_input);
        if host.can_suspend
            && let Some(after) = self.config.suspend_after(host.on_battery)
        {
            if idle >= after {
                return Step::Suspend;
            }
            let warning = Duration::from_secs(u64::from(self.config.warning));
            // No popup on a dark screen: nobody would see it.
            if !warning.is_zero() && !self.blank && idle + warning >= after {
                self.warned = true;
                return Step::Warn((after - idle).as_secs_f64().ceil() as u64);
            }
        }
        if host.can_blank
            && !self.blank
            && self
                .config
                .display_after()
                .is_some_and(|after| idle >= after)
        {
            return Step::Blank;
        }
        Step::Nothing
    }
}

/// Whether the machine can suspend at all: the kernel offers a sleep
/// state and the command is installed.
pub fn suspend_available(command: &[String]) -> bool {
    let Some(program) = command.first() else {
        return false;
    };
    let states = std::fs::read_to_string("/sys/power/state").unwrap_or_default();
    kernel_can_sleep(&states)
        && crate::menu::launcher::installed(program, &crate::menu::launcher::path_dirs())
}

/// `/sys/power/state` lists "mem" (suspend to RAM) or "freeze" (idle).
fn kernel_can_sleep(states: &str) -> bool {
    states
        .split_whitespace()
        .any(|s| s == "mem" || s == "freeze")
}

/// What a systemd inhibitor can block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum What {
    /// Idle actions: the display going off, and suspending when idle.
    Idle,
    /// Suspend.
    Sleep,
}

/// Whether a systemd inhibitor in block mode holds off `what` (a video
/// player holding "idle", a download or an update holding "sleep").
/// Without logind nothing is blocked.
pub fn inhibited(what: What) -> bool {
    let out = std::process::Command::new("busctl")
        .args([
            "--system",
            "--timeout=2",
            "call",
            "org.freedesktop.login1",
            "/org/freedesktop/login1",
            "org.freedesktop.login1.Manager",
            "ListInhibitors",
        ])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output();
    match out {
        Ok(out) if out.status.success() => blocks(&String::from_utf8_lossy(&out.stdout), what),
        _ => false,
    }
}

/// Read busctl's answer to ListInhibitors, `a(ssssuu) N "what" "who"
/// "why" "mode" uid pid ...`, for a block on `what`. Suspending when idle
/// is an idle action, so an "idle" block holds it off too.
fn blocks(answer: &str, what: What) -> bool {
    let words = busctl_words(answer);
    let Some(records) = words.get(2..) else {
        return false;
    };
    let (records, _) = records.as_chunks::<6>();
    records.iter().any(|r| {
        let kinds: Vec<&str> = r[0].split(':').collect();
        let hit = kinds.contains(&"idle") || (what == What::Sleep && kinds.contains(&"sleep"));
        hit && r[3] == "block"
    })
}

/// busctl's words: plain ones, and "quoted" ones with `\` escapes.
fn busctl_words(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
        } else if c == '"' {
            chars.next();
            let mut word = String::new();
            while let Some(c) = chars.next() {
                match c {
                    '"' => break,
                    '\\' => word.extend(chars.next()),
                    c => word.push(c),
                }
            }
            words.push(word);
        } else {
            let mut word = String::new();
            while let Some(&c) = chars.peek() {
                if c.is_whitespace() {
                    break;
                }
                word.push(c);
                chars.next();
            }
            words.push(word);
        }
    }
    words
}

/// Turn the Linux console's display off (`TIOCL_BLANKSCREEN`, as `setterm
/// --blank force`) or back on (`TIOCL_UNBLANKSCREEN`). With a graphics
/// driver that also turns the panel and its backlight off. Needs nothing
/// but termos's own TTY.
#[cfg(target_os = "linux")]
pub fn set_display(on: bool) -> std::io::Result<()> {
    const TIOCLINUX: libc::c_ulong = 0x541C;
    const TIOCL_UNBLANKSCREEN: u8 = 4;
    const TIOCL_BLANKSCREEN: u8 = 14;
    let mut arg = [if on {
        TIOCL_UNBLANKSCREEN
    } else {
        TIOCL_BLANKSCREEN
    }];
    // SAFETY: TIOCLINUX reads the subcode from the first byte of `arg`;
    // these two subcodes read nothing more and write nothing.
    if unsafe { libc::ioctl(0, TIOCLINUX as _, arg.as_mut_ptr()) } == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

#[cfg(not(target_os = "linux"))]
pub fn set_display(_on: bool) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}

/// Whether termos's own console is the one on screen. On another TTY
/// (Ctrl-Alt-F2) someone may be busy where termos cannot see. True where
/// it cannot tell.
pub fn console_in_front() -> bool {
    let Ok(active) = std::fs::read_to_string("/sys/class/tty/tty0/active") else {
        return true;
    };
    let Ok(own) = std::fs::read_link("/proc/self/fd/0") else {
        return true;
    };
    own.file_name()
        .is_none_or(|own| own.to_string_lossy() == active.trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: Duration = Duration::from_secs(60);

    fn tty() -> Host {
        Host {
            can_blank: true,
            can_suspend: true,
            on_battery: false,
        }
    }

    fn config(display_off: u32, suspend: u32, battery: Option<u32>, warning: u32) -> IdleConfig {
        IdleConfig {
            display_off,
            suspend,
            suspend_on_battery: battery,
            warning,
            ..IdleConfig::default()
        }
    }

    #[test]
    fn display_then_warning_only_when_lit_then_suspend() {
        let t0 = Instant::now();
        let mut idle = Idle::new(config(5, 30, None, 30), t0);
        assert_eq!(idle.tick(t0 + 4 * MIN, tty()), Step::Nothing);
        assert_eq!(idle.tick(t0 + 5 * MIN, tty()), Step::Blank);
        idle.blanked();
        assert_eq!(idle.tick(t0 + 6 * MIN, tty()), Step::Nothing);
        // Dark: no popup, straight to suspend.
        assert_eq!(
            idle.tick(t0 + 29 * MIN + 45 * Duration::from_secs(1), tty()),
            Step::Nothing
        );
        assert_eq!(idle.tick(t0 + 30 * MIN, tty()), Step::Suspend);
        idle.suspended(t0 + 30 * MIN);
        assert!(idle.is_blank());
        // Waking up turns the display on and starts over.
        assert!(idle.input(t0 + 31 * MIN));
        assert!(!idle.is_blank());
        assert_eq!(idle.tick(t0 + 35 * MIN, tty()), Step::Nothing);
    }

    #[test]
    fn warning_counts_down_and_a_key_cancels() {
        let t0 = Instant::now();
        let mut idle = Idle::new(config(0, 10, None, 30), t0);
        let s = Duration::from_secs(1);
        assert_eq!(idle.tick(t0 + 10 * MIN - 31 * s, tty()), Step::Nothing);
        assert_eq!(idle.tick(t0 + 10 * MIN - 30 * s, tty()), Step::Warn(30));
        assert!(idle.is_warning());
        assert_eq!(idle.tick(t0 + 10 * MIN - 5 * s, tty()), Step::Warn(5));
        assert!(!idle.input(t0 + 10 * MIN - 4 * s));
        assert!(!idle.is_warning());
        assert_eq!(idle.tick(t0 + 10 * MIN, tty()), Step::Nothing);
    }

    #[test]
    fn battery_has_its_own_time() {
        let t0 = Instant::now();
        let mut idle = Idle::new(config(0, 30, Some(10), 0), t0);
        let battery = Host {
            on_battery: true,
            ..tty()
        };
        assert_eq!(idle.tick(t0 + 10 * MIN, tty()), Step::Nothing);
        assert_eq!(idle.tick(t0 + 10 * MIN, battery), Step::Suspend);
        // Unset: as on mains; 0: never on battery.
        let mut idle = Idle::new(config(0, 30, None, 0), t0);
        assert_eq!(idle.tick(t0 + 10 * MIN, battery), Step::Nothing);
        assert_eq!(idle.tick(t0 + 30 * MIN, battery), Step::Suspend);
        let mut idle = Idle::new(config(0, 30, Some(0), 0), t0);
        assert_eq!(idle.tick(t0 + 90 * MIN, battery), Step::Nothing);
    }

    #[test]
    fn nothing_where_it_cannot() {
        let t0 = Instant::now();
        let mut idle = Idle::new(config(5, 30, None, 30), t0);
        assert_eq!(idle.tick(t0 + 99 * MIN, Host::default()), Step::Nothing);
        let mut idle = Idle::new(config(0, 0, Some(0), 30), t0);
        assert!(!idle.config.wanted());
        assert_eq!(idle.tick(t0 + 99 * MIN, tty()), Step::Nothing);
    }

    #[test]
    fn an_inhibitor_holds_off_then_asks_again() {
        let t0 = Instant::now();
        let mut idle = Idle::new(config(5, 0, Some(0), 0), t0);
        assert_eq!(idle.tick(t0 + 5 * MIN, tty()), Step::Blank);
        idle.inhibited(t0 + 5 * MIN);
        assert_eq!(idle.tick(t0 + 5 * MIN + RETRY / 2, tty()), Step::Nothing);
        assert_eq!(idle.tick(t0 + 5 * MIN + RETRY, tty()), Step::Blank);
    }

    #[test]
    fn reads_inhibitors() {
        let none = "a(ssssuu) 0";
        let video = r#"a(ssssuu) 1 "idle" "mpv" "Playing \"a film\"" "block" 1000 4242"#;
        let delay = r#"a(ssssuu) 2 "sleep" "NetworkManager" "NM needs to turn off networks" "delay" 0 812 "handle-power-key:handle-lid-switch" "systemd-logind" "Wait" "block" 0 1"#;
        let update =
            r#"a(ssssuu) 1 "shutdown:sleep" "Unattended Upgrades" "upgrading" "block" 0 9"#;
        assert!(!blocks(none, What::Idle));
        assert!(blocks(video, What::Idle) && blocks(video, What::Sleep));
        assert!(!blocks(delay, What::Idle) && !blocks(delay, What::Sleep));
        assert!(!blocks(update, What::Idle) && blocks(update, What::Sleep));
        assert_eq!(busctl_words(video)[4], "Playing \"a film\"");
    }

    #[test]
    fn sleep_states() {
        assert!(kernel_can_sleep("freeze mem disk\n"));
        assert!(kernel_can_sleep("freeze\n"));
        assert!(!kernel_can_sleep("disk\n"));
        assert!(!kernel_can_sleep(""));
    }

    #[test]
    fn config_checks() {
        assert!(IdleConfig::default().check().is_ok());
        assert!(config(0, MAX_MINUTES + 1, None, 0).check().is_err());
        assert!(config(0, 1, None, 601).check().is_err());
        let mut c = config(5, 0, Some(0), 0);
        c.command.clear();
        assert!(c.check().is_ok());
        c.suspend = 1;
        assert!(c.check().is_err());
    }
}
