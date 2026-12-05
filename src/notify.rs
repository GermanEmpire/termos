//! Notification popups: small boxes in a corner of the screen that say
//! what just happened (battery low, charger plugged in or out, network
//! connected or lost, config reloaded, volume changed) and go away on
//! their own.
//!
//! The battery and network are read from the same `/sys` and `/proc`
//! files as the top bar's modules (see `bar.rs`), once a second, whether
//! or not those modules are on the bar. The first reading only learns
//! how things are, so termos does not greet you with "connected"; a
//! battery that is already low does get its popup.
//!
//! One popup of each kind shows at a time: a new one replaces the old
//! (pressing volume up five times leaves one volume popup), and up to
//! `MAX_TOASTS` kinds stack up from the corner. Warnings (battery low, a
//! config error) stay until the next key, so they are not missed.

use std::time::{Duration, Instant};

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Widget};
use serde::Deserialize;

use crate::bar::{self, Charge};
use crate::config::Theme;
use crate::render::Borders;

/// At most this many popups show at once; the oldest goes first.
const MAX_TOASTS: usize = 4;
/// Popups are at least this wide, so a short one does not look lost.
const MIN_WIDTH: u16 = 26;
/// ... and at most this wide; longer text wraps.
const MAX_WIDTH: u16 = 48;
/// A wrapped message shows at most this many lines.
const MAX_LINES: usize = 4;

/// Where the popups show, inside the space the windows have.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Position {
    TopLeft,
    #[default]
    TopRight,
    BottomLeft,
    BottomRight,
    /// Top, in the middle.
    #[serde(alias = "top-center", alias = "top-middle")]
    Top,
    /// Bottom, in the middle.
    #[serde(alias = "bottom-center", alias = "bottom-middle")]
    Bottom,
    /// The middle of the screen.
    #[serde(alias = "centre", alias = "middle")]
    Center,
}

impl Position {
    fn stacks_up(self) -> bool {
        matches!(
            self,
            Position::BottomLeft | Position::BottomRight | Position::Bottom
        )
    }
}

/// `[notifications]`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct NotifyConfig {
    /// Show popups at all.
    pub enable: bool,
    pub position: Position,
    /// Seconds a popup stays.
    pub timeout: u64,
    /// A popup when the battery runs down to this percent while not
    /// charging; 0 never.
    pub battery_low: u8,
    /// A second one at this percent; 0 never.
    pub battery_critical: u8,
    /// Charger plugged in or out, battery taken out or put in.
    pub charger: bool,
    /// Network connected or lost.
    pub network: bool,
    /// Config reloaded, or why not.
    pub config: bool,
    /// Volume up, down, muted.
    pub volume: bool,
    /// Screen brighter or darker.
    pub brightness: bool,
}

impl Default for NotifyConfig {
    fn default() -> Self {
        Self {
            enable: true,
            position: Position::TopRight,
            timeout: 3,
            battery_low: 15,
            battery_critical: 5,
            charger: true,
            network: true,
            config: true,
            volume: true,
            brightness: true,
        }
    }
}

impl NotifyConfig {
    pub fn check(&self) -> anyhow::Result<()> {
        if !(1..=60).contains(&self.timeout) {
            anyhow::bail!(
                "[notifications] timeout: {} must be 1 to 60 (seconds)",
                self.timeout
            );
        }
        for (name, value) in [
            ("battery_low", self.battery_low),
            ("battery_critical", self.battery_critical),
        ] {
            if value > 100 {
                anyhow::bail!("[notifications] {name}: {value} is over 100 (percent)");
            }
        }
        Ok(())
    }

    /// Whether popups for the config file are on.
    pub fn config_on(&self) -> bool {
        self.enable && self.config
    }

    /// Whether popups for the volume keys are on.
    pub fn volume_on(&self) -> bool {
        self.enable && self.volume
    }

    /// Whether popups for the brightness keys are on.
    pub fn brightness_on(&self) -> bool {
        self.enable && self.brightness
    }

    /// Whether the battery or the network needs reading every second.
    pub fn watches(&self) -> bool {
        self.enable
            && (self.battery_low > 0 || self.battery_critical > 0 || self.charger || self.network)
    }

    fn timeout(&self) -> Duration {
        Duration::from_secs(self.timeout)
    }
}

/// What a popup is about. A new popup replaces one of the same kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Battery,
    Charger,
    Network,
    Config,
    Volume,
    Brightness,
    /// Suspending soon, when idle.
    Idle,
}

/// One popup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toast {
    pub kind: Kind,
    pub title: String,
    pub body: String,
    /// Drawn in the `notification_warning` colour, and kept until the
    /// next key.
    pub warn: bool,
    /// For the volume and brightness: the level in percent and whether it is muted, drawn
    /// as a bar instead of the body.
    pub level: Option<(u8, bool)>,
    /// When it goes away; `None` for a warning, which waits for a key.
    until: Option<Instant>,
}

impl Toast {
    pub fn new(kind: Kind, title: impl Into<String>, body: impl Into<String>) -> Self {
        Self {
            kind,
            title: title.into(),
            body: body.into(),
            warn: false,
            level: None,
            until: None,
        }
    }

    pub fn warning(mut self) -> Self {
        self.warn = true;
        self
    }

    /// A volume popup with its bar.
    pub fn volume(percent: u8, muted: bool) -> Self {
        let body = if muted {
            "muted".to_string()
        } else {
            format!("{percent}%")
        };
        Self {
            level: Some((percent, muted)),
            ..Self::new(Kind::Volume, "Volume", body)
        }
    }
}

impl Toast {
    /// A brightness popup with its bar.
    pub fn brightness(percent: u8) -> Self {
        Self {
            level: Some((percent, false)),
            ..Self::new(Kind::Brightness, "Brightness", format!("{percent}%"))
        }
    }
}

/// The battery and charger as last read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Power {
    /// Percent and charge state; `None` with no battery.
    battery: Option<(u8, Charge)>,
    /// Charger plugged in; `None` when the machine lists no charger.
    ac: Option<bool>,
}

impl Power {
    /// Whether the machine runs on its battery, by the charger when it
    /// lists one, else by the battery's own state.
    fn on_battery(&self) -> Option<bool> {
        match (self.ac, self.battery) {
            (Some(ac), _) => Some(!ac),
            (None, Some((_, charge))) => Some(charge == Charge::Discharging),
            (None, None) => None,
        }
    }
}

/// The popups on screen and what the watched things last read.
#[derive(Debug, Default)]
pub struct Notifications {
    pub config: NotifyConfig,
    toasts: Vec<Toast>,
    power: Option<Power>,
    /// The connection last read: `Some(None)` offline, `None` not read
    /// yet.
    net: Option<Option<(String, String, &'static str)>>,
    /// 0: no battery popup yet; 1: the low one shown; 2: the critical one.
    battery_level: u8,
}

impl Notifications {
    pub fn new(config: NotifyConfig) -> Self {
        Self {
            config,
            ..Self::default()
        }
    }

    /// New settings, from a config reload. What shows stays; popups that
    /// are now off go.
    pub fn set_config(&mut self, config: NotifyConfig) {
        self.config = config;
        if !self.config.enable {
            self.toasts.clear();
        }
    }

    #[cfg(test)]
    pub fn toasts(&self) -> &[Toast] {
        &self.toasts
    }

    /// Show `toast`, replacing one of its kind. Returns when it goes away,
    /// for a timer, or `None` when it waits for a key or popups are off.
    pub fn push(&mut self, mut toast: Toast) -> Option<Instant> {
        if !self.config.enable {
            return None;
        }
        toast.until = (!toast.warn).then(|| Instant::now() + self.config.timeout());
        let until = toast.until;
        self.toasts.retain(|t| t.kind != toast.kind);
        self.toasts.push(toast);
        if self.toasts.len() > MAX_TOASTS {
            self.toasts.remove(0);
        }
        until
    }

    /// Drop the popups whose time is up. True when any went.
    pub fn expire(&mut self, now: Instant) -> bool {
        let before = self.toasts.len();
        self.toasts
            .retain(|t| t.until.is_none_or(|until| now < until));
        self.toasts.len() != before
    }

    /// Take down the popup `k`th from the newest, as `draw` lists them
    /// (a click on it). True when there was one.
    pub fn dismiss(&mut self, k: usize) -> bool {
        let Some(i) = self.toasts.len().checked_sub(k + 1) else {
            return false;
        };
        self.toasts.remove(i);
        true
    }

    /// Take down the popup of this kind, if one shows. True when it went.
    pub fn dismiss_kind(&mut self, kind: Kind) -> bool {
        let before = self.toasts.len();
        self.toasts.retain(|t| t.kind != kind);
        self.toasts.len() != before
    }

    /// A key was pressed: warnings have been seen. True when any went.
    pub fn dismiss_warnings(&mut self) -> bool {
        let before = self.toasts.len();
        self.toasts.retain(|t| !t.warn);
        self.toasts.len() != before
    }

    /// Read the battery, charger and network, and push a popup for what
    /// changed. `battery` and `interface` are the bar's `[bar.battery]
    /// name` and `[bar.network] interface`. Returns when the new popups go
    /// away, for timers.
    pub fn poll(&mut self, battery: &str, interface: &str) -> Vec<Instant> {
        if !self.config.watches() {
            // Read afresh when they are turned on again.
            self.power = None;
            self.net = None;
            return Vec::new();
        }
        let power = Power {
            battery: bar::read_battery(battery),
            ac: bar::read_ac(),
        };
        let net = bar::read_network(interface).map(|n| (n.interface, n.ip, n.kind));
        let toasts = self.changes(power, net);
        toasts.into_iter().filter_map(|t| self.push(t)).collect()
    }

    /// The popups for going from the last reading to this one.
    fn changes(&mut self, power: Power, net: Option<(String, String, &'static str)>) -> Vec<Toast> {
        let cfg = self.config.clone();
        let mut out = Vec::new();

        // Battery low: once at `battery_low`, once more at
        // `battery_critical`, again only after charging.
        match power.battery {
            Some((p, Charge::Discharging)) => {
                if cfg.battery_critical > 0 && p <= cfg.battery_critical && self.battery_level < 2 {
                    self.battery_level = 2;
                    out.push(
                        Toast::new(
                            Kind::Battery,
                            "Battery critical",
                            format!("{p}% left: plug in the charger now"),
                        )
                        .warning(),
                    );
                } else if cfg.battery_low > 0 && p <= cfg.battery_low && self.battery_level < 1 {
                    self.battery_level = 1;
                    out.push(
                        Toast::new(
                            Kind::Battery,
                            "Battery low",
                            format!("{p}% left: plug in the charger"),
                        )
                        .warning(),
                    );
                }
            }
            Some((p, _)) if p > cfg.battery_low.max(cfg.battery_critical) => self.battery_level = 0,
            Some(_) => {
                // Charging, but still low: a new popup only after it
                // gets above the level, so a flaky charger does not
                // repeat it.
                self.battery_level = self.battery_level.min(1);
            }
            None => self.battery_level = 0,
        }

        if let Some(last) = self.power
            && cfg.charger
        {
            let percent = |b: Option<(u8, Charge)>| {
                b.map(|(p, _)| format!(", battery at {p}%"))
                    .unwrap_or_default()
            };
            match (last.battery.is_some(), power.battery.is_some()) {
                (true, false) => {
                    out.push(Toast::new(Kind::Charger, "Battery", "battery removed").warning())
                }
                (false, true) => out.push(Toast::new(
                    Kind::Charger,
                    "Battery",
                    format!("battery in{}", percent(power.battery)),
                )),
                _ => {}
            }
            match (last.on_battery(), power.on_battery()) {
                (Some(true), Some(false)) => out.push(Toast::new(
                    Kind::Charger,
                    "Power",
                    format!("charger connected{}", percent(power.battery)),
                )),
                (Some(false), Some(true)) => out.push(Toast::new(
                    Kind::Charger,
                    "Power",
                    format!("charger disconnected{}", percent(power.battery)),
                )),
                _ => {}
            }
        }
        self.power = Some(power);

        if let Some(last) = &self.net
            && cfg.network
            && *last != net
        {
            match &net {
                Some((interface, ip, kind)) => out.push(Toast::new(
                    Kind::Network,
                    "Network",
                    format!("connected: {interface} ({kind}), {ip}"),
                )),
                None => out.push(Toast::new(Kind::Network, "Network", "disconnected").warning()),
            }
        }
        self.net = Some(net);
        out
    }
}

/// Cut `text` into lines of at most `width` cells, at spaces where it
/// can, and at most `MAX_LINES` of them.
fn wrap(text: &str, width: u16) -> Vec<String> {
    let width = usize::from(width.max(1));
    let cells = |s: &str| Line::from(s).width();
    let mut lines: Vec<String> = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let mut word = word.to_string();
        loop {
            let sep = usize::from(!line.is_empty());
            if cells(&line) + sep + cells(&word) <= width {
                if sep == 1 {
                    line.push(' ');
                }
                line.push_str(&word);
                break;
            }
            if !line.is_empty() {
                lines.push(std::mem::take(&mut line));
                continue;
            }
            // A word longer than the line: cut it.
            let mut head = String::new();
            let mut rest = word.chars();
            for c in rest.by_ref() {
                if cells(&head) + cells(&c.to_string()) > width {
                    let mut tail = c.to_string();
                    tail.extend(rest.by_ref());
                    lines.push(head);
                    head = String::new();
                    word = tail;
                    break;
                }
                head.push(c);
            }
            if !head.is_empty() {
                line = head;
                break;
            }
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    if lines.len() > MAX_LINES {
        lines.truncate(MAX_LINES);
        if let Some(last) = lines.last_mut() {
            while cells(last) + 3 > width && last.pop().is_some() {}
            last.push_str("...");
        }
    }
    lines
}

/// The volume bar: filled for the level, with the percent after it.
fn volume_line(percent: u8, muted: bool, width: u16, unicode: bool) -> (String, String, String) {
    let label = if muted {
        " muted".to_string()
    } else {
        format!(" {percent:>3}%")
    };
    let cells = usize::from(width).saturating_sub(label.len()).max(1);
    let filled = (usize::from(percent.min(100)) * cells + 50) / 100;
    let (full, empty) = if unicode { ("█", "░") } else { ("#", "-") };
    (full.repeat(filled), empty.repeat(cells - filled), label)
}

/// Draw the popups in `area` at the configured place, the newest nearest
/// the corner. Returns the boxes drawn, so the caller can hide a cursor
/// under them.
pub fn draw(
    notes: &Notifications,
    theme: &Theme,
    borders: Borders,
    area: Rect,
    buf: &mut Buffer,
) -> Vec<Rect> {
    let position = notes.config.position;
    if area.width < 8 || area.height < 3 {
        return Vec::new();
    }
    // One column from the side edges where there is room.
    let margin = u16::from(area.width >= MIN_WIDTH + 2);
    let max_width = MAX_WIDTH.min(area.width - 2 * margin);
    let min_width = MIN_WIDTH.min(max_width);
    let cells = |s: &str| Line::from(s).width() as u16;

    // Lay each one out first: its size and lines.
    let boxes: Vec<(&Toast, u16, Vec<String>)> = notes
        .toasts
        .iter()
        .rev()
        .map(|t| {
            let want = (cells(&t.title) + 4).max(cells(&t.body) + 4).max(min_width);
            let width = want.min(max_width);
            let lines = if t.level.is_some() {
                vec![String::new()]
            } else {
                wrap(&t.body, width - 4)
            };
            (t, width, lines)
        })
        .collect();
    let total: u16 = boxes.iter().map(|(_, _, l)| l.len() as u16 + 2).sum();

    let mut drawn = Vec::new();
    let mut y = match position {
        Position::Center => area.y + area.height.saturating_sub(total) / 2,
        p if p.stacks_up() => area.bottom(),
        _ => area.y,
    };
    for (toast, width, lines) in boxes {
        let height = lines.len() as u16 + 2;
        let top = if position.stacks_up() {
            if y < area.y + height {
                break;
            }
            y - height
        } else {
            if y + height > area.bottom() {
                break;
            }
            y
        };
        let x = match position {
            Position::TopLeft | Position::BottomLeft => area.x + margin,
            Position::TopRight | Position::BottomRight => area.right() - margin - width,
            _ => area.x + (area.width - width) / 2,
        };
        let rect = Rect::new(x, top, width, height);
        draw_one(toast, &lines, theme, borders, rect, buf);
        drawn.push(rect);
        y = if position.stacks_up() {
            top
        } else {
            top + height
        };
    }
    drawn
}

fn draw_one(
    toast: &Toast,
    lines: &[String],
    theme: &Theme,
    borders: Borders,
    rect: Rect,
    buf: &mut Buffer,
) {
    let base = theme.notification;
    let title_style = if toast.warn {
        base.patch(theme.notification_warning)
    } else {
        base.patch(theme.notification_title)
    };
    Clear.render(rect, buf);
    buf.set_style(rect, base);
    Block::bordered()
        .border_set(borders.set())
        .border_style(base.patch(theme.notification_border))
        .title(Line::from(Span::styled(
            format!(" {} ", toast.title),
            title_style,
        )))
        .render(rect, buf);
    let inner_x = rect.x + 2;
    let inner_w = rect.width.saturating_sub(4);
    if let Some((percent, muted)) = toast.level {
        let (full, empty, label) = volume_line(percent, muted, inner_w, borders.unicode());
        let bar_style = if muted {
            base.patch(theme.volume_muted)
        } else {
            base.patch(theme.notification_bar)
        };
        let line = Line::from(vec![
            Span::styled(full, bar_style),
            Span::styled(empty, base.patch(theme.notification_border)),
            Span::styled(label, base),
        ]);
        buf.set_line(inner_x, rect.y + 1, &line, inner_w);
        return;
    }
    for (i, text) in lines.iter().enumerate() {
        buf.set_line(
            inner_x,
            rect.y + 1 + i as u16,
            &Line::from(Span::styled(text.as_str(), Style::default())),
            inner_w,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notes() -> Notifications {
        Notifications::new(NotifyConfig::default())
    }

    fn power(p: u8, charge: Charge, ac: Option<bool>) -> Power {
        Power {
            battery: Some((p, charge)),
            ac,
        }
    }

    fn net(ip: &str) -> Option<(String, String, &'static str)> {
        Some(("wlan0".into(), ip.into(), "wifi"))
    }

    fn titles(toasts: &[Toast]) -> Vec<(&str, &str)> {
        toasts
            .iter()
            .map(|t| (t.title.as_str(), t.body.as_str()))
            .collect()
    }

    #[test]
    fn first_reading_only_learns() {
        let mut n = notes();
        assert!(
            n.changes(power(80, Charge::Discharging, Some(false)), net("10.0.0.2"))
                .is_empty()
        );
        // But a battery already low says so.
        let mut n = notes();
        let t = n.changes(power(10, Charge::Discharging, Some(false)), None);
        assert_eq!(
            titles(&t),
            [("Battery low", "10% left: plug in the charger")]
        );
        assert!(t[0].warn);
    }

    #[test]
    fn battery_low_once_then_critical_then_rearms() {
        let mut n = notes();
        let d = |p| power(p, Charge::Discharging, Some(false));
        assert!(n.changes(d(20), None).is_empty());
        assert_eq!(n.changes(d(15), None).len(), 1);
        assert!(n.changes(d(14), None).is_empty());
        assert!(n.changes(d(10), None).is_empty());
        let t = n.changes(d(5), None);
        assert_eq!(t[0].title, "Battery critical");
        assert!(n.changes(d(4), None).is_empty());
        // Charging above the level re-arms it.
        n.changes(power(30, Charge::Charging, Some(true)), None);
        let t = n.changes(d(15), None);
        assert!(titles(&t).contains(&("Battery low", "15% left: plug in the charger")));
    }

    #[test]
    fn charger_in_and_out() {
        let mut n = notes();
        n.changes(power(50, Charge::Discharging, Some(false)), None);
        let t = n.changes(power(50, Charge::Charging, Some(true)), None);
        assert_eq!(titles(&t), [("Power", "charger connected, battery at 50%")]);
        let t = n.changes(power(50, Charge::Discharging, Some(false)), None);
        assert_eq!(
            titles(&t),
            [("Power", "charger disconnected, battery at 50%")]
        );
        // Full and plugged in, as the battery says: no change.
        assert!(
            n.changes(power(50, Charge::Idle, Some(false)), None)
                .is_empty()
        );
    }

    #[test]
    fn charger_from_the_battery_without_an_ac_supply() {
        let mut n = notes();
        n.changes(power(100, Charge::Idle, None), None);
        let t = n.changes(power(100, Charge::Discharging, None), None);
        assert_eq!(
            titles(&t),
            [("Power", "charger disconnected, battery at 100%")]
        );
    }

    #[test]
    fn battery_removed() {
        let mut n = notes();
        n.changes(power(50, Charge::Charging, Some(true)), None);
        let t = n.changes(
            Power {
                battery: None,
                ac: Some(true),
            },
            None,
        );
        assert_eq!(titles(&t), [("Battery", "battery removed")]);
    }

    #[test]
    fn network_up_and_down() {
        let mut n = notes();
        let p = power(80, Charge::Idle, Some(true));
        n.changes(p, None);
        let t = n.changes(p, net("192.168.1.5"));
        assert_eq!(
            titles(&t),
            [("Network", "connected: wlan0 (wifi), 192.168.1.5")]
        );
        assert!(n.changes(p, net("192.168.1.5")).is_empty());
        let t = n.changes(p, None);
        assert_eq!(titles(&t), [("Network", "disconnected")]);
    }

    #[test]
    fn toggles_turn_events_off() {
        let mut n = Notifications::new(NotifyConfig {
            network: false,
            charger: false,
            battery_low: 0,
            battery_critical: 0,
            ..NotifyConfig::default()
        });
        n.changes(power(3, Charge::Discharging, Some(false)), None);
        assert!(
            n.changes(power(3, Charge::Charging, Some(true)), net("1.2.3.4"))
                .is_empty()
        );
        assert!(!n.config.watches());
    }

    #[test]
    fn same_kind_replaces_and_warnings_wait_for_a_key() {
        let mut n = notes();
        assert!(n.push(Toast::volume(40, false)).is_some());
        n.push(Toast::volume(45, false));
        n.push(Toast::new(Kind::Config, "Config", "reloaded"));
        assert_eq!(n.toasts().len(), 2);
        assert_eq!(n.toasts()[0].level, Some((45, false)));
        assert!(
            n.push(Toast::new(Kind::Battery, "Battery low", "x").warning())
                .is_none()
        );
        let later = Instant::now() + Duration::from_secs(10);
        assert!(n.expire(later));
        assert_eq!(n.toasts().len(), 1);
        assert!(n.dismiss_warnings());
        assert!(n.toasts().is_empty());
        // Off: nothing shows.
        let mut n = Notifications::new(NotifyConfig {
            enable: false,
            ..NotifyConfig::default()
        });
        n.push(Toast::volume(40, false));
        assert!(n.toasts().is_empty());
    }

    #[test]
    fn wraps_long_text() {
        assert_eq!(wrap("one two three", 7), ["one two", "three"]);
        assert_eq!(wrap("abcdefghij", 4), ["abcd", "efgh", "ij"]);
        let long = wrap(&"word ".repeat(40), 10);
        assert_eq!(long.len(), MAX_LINES);
        assert!(long[3].ends_with("..."));
    }

    fn screen(n: &Notifications, w: u16, h: u16, unicode: bool) -> (Vec<Rect>, Vec<String>) {
        let area = Rect::new(0, 0, w, h);
        let mut buf = Buffer::empty(area);
        let rects = draw(n, &Theme::default(), unicode.into(), area, &mut buf);
        let rows = (0..h)
            .map(|y| (0..w).map(|x| buf[(x, y)].symbol()).collect::<String>())
            .collect();
        (rects, rows)
    }

    #[test]
    fn draws_in_the_corner_newest_first() {
        let mut n = notes();
        n.push(Toast::new(Kind::Network, "Network", "disconnected"));
        n.push(Toast::volume(50, false));
        let (rects, rows) = screen(&n, 60, 12, false);
        assert_eq!(rects.len(), 2);
        // Newest at the top right, one column in.
        assert_eq!(rects[0], Rect::new(60 - 1 - MIN_WIDTH, 0, MIN_WIDTH, 3));
        assert_eq!(rects[1].y, 3);
        assert!(rows[0].contains(" Volume "), "{:?}", rows[0]);
        assert!(rows[1].contains("#########--------  50%"), "{:?}", rows[1]);
        assert!(rows[4].contains("disconnected"), "{:?}", rows[4]);

        n.config.position = Position::BottomLeft;
        let (rects, _) = screen(&n, 60, 12, true);
        assert_eq!(rects[0], Rect::new(1, 9, MIN_WIDTH, 3));
        assert_eq!(rects[1].y, 6);

        n.config.position = Position::Center;
        let (rects, _) = screen(&n, 60, 12, true);
        assert_eq!(rects[0].y, 3);
        assert_eq!(rects[0].x, (60 - MIN_WIDTH) / 2);
    }

    #[test]
    fn what_does_not_fit_is_left_out() {
        let mut n = notes();
        n.push(Toast::new(Kind::Network, "Network", "disconnected"));
        n.push(Toast::volume(50, true));
        let (rects, rows) = screen(&n, 20, 4, true);
        assert_eq!(rects.len(), 1);
        assert_eq!(rects[0].width, 20);
        assert!(rows[1].contains("muted"));
    }

    #[test]
    fn config_checks() {
        assert!(NotifyConfig::default().check().is_ok());
        let bad = NotifyConfig {
            timeout: 0,
            ..NotifyConfig::default()
        };
        assert!(bad.check().is_err());
        let bad = NotifyConfig {
            battery_low: 101,
            ..NotifyConfig::default()
        };
        assert!(bad.check().is_err());
    }
}
