//! The top bar's modules: what `[bar]` in the config says goes where, and
//! the readings behind the system modules (CPU, CPU temperature, RAM,
//! storage, network, battery), taken from `/proc`, `/sys` and `statvfs` on Linux, and the
//! sound volume, from whichever of `wpctl` (PipeWire), `pactl`
//! (PulseAudio) and `amixer` (ALSA) works, and the screen brightness,
//! from `/sys/class/backlight` (see `brightness`).
//!
//! `[bar]` lists modules under `left`, `center` and `right`; each list is
//! drawn left to right in the order written, and a module in no list is
//! off. Each module has its own table (`[bar.clock]`, `[bar.cpu]` ...)
//! for its options, such as its text with `{placeholders}`.
//!
//! `{icon}` in a module's text is its icon: a Nerd Font glyph where the
//! terminal can show one, else a short text label (`CPU`, `RAM` ...), so
//! the bar never shows boxes on the Linux console (see [`Icons`]).

use std::fmt;

use serde::Deserialize;
use serde::de::{self, Deserializer};

/// One thing the top bar can show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Module {
    /// Workspaces 1 to 9, coloured by what is on them.
    Workspaces,
    /// TOGGLE MODE, RESIZE ... while termos takes your keys.
    #[serde(alias = "mode_indicator", alias = "indicator")]
    Mode,
    /// The workspace's layout: split, master, grid or monocle.
    #[serde(alias = "layouts", alias = "arrange")]
    Layout,
    Clock,
    Cpu,
    /// The CPU's temperature.
    #[serde(alias = "cputemp", alias = "cpu_temp", alias = "temperature")]
    Temp,
    #[serde(alias = "memory", alias = "mem")]
    Ram,
    #[serde(alias = "disk")]
    Storage,
    #[serde(alias = "internet", alias = "net")]
    Network,
    #[serde(alias = "bat")]
    Battery,
    #[serde(alias = "audio", alias = "sound", alias = "vol")]
    Volume,
    /// The screen's backlight.
    #[serde(alias = "backlight", alias = "light", alias = "bri")]
    Brightness,
}

impl Module {
    pub const ALL: [Module; 12] = [
        Module::Workspaces,
        Module::Mode,
        Module::Layout,
        Module::Clock,
        Module::Cpu,
        Module::Temp,
        Module::Ram,
        Module::Storage,
        Module::Network,
        Module::Battery,
        Module::Volume,
        Module::Brightness,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Module::Workspaces => "workspaces",
            Module::Mode => "mode",
            Module::Layout => "layout",
            Module::Clock => "clock",
            Module::Cpu => "cpu",
            Module::Temp => "temp",
            Module::Ram => "ram",
            Module::Storage => "storage",
            Module::Network => "network",
            Module::Battery => "battery",
            Module::Volume => "volume",
            Module::Brightness => "brightness",
        }
    }

    /// Its click table in the config file (`bar.<name>.click`).
    pub fn click_table(self) -> &'static str {
        match self {
            Module::Workspaces => "bar.workspaces.click",
            Module::Mode => "bar.mode.click",
            Module::Layout => "bar.layout.click",
            Module::Clock => "bar.clock.click",
            Module::Cpu => "bar.cpu.click",
            Module::Temp => "bar.temp.click",
            Module::Ram => "bar.ram.click",
            Module::Storage => "bar.storage.click",
            Module::Network => "bar.network.click",
            Module::Battery => "bar.battery.click",
            Module::Volume => "bar.volume.click",
            Module::Brightness => "bar.brightness.click",
        }
    }

    /// Its table in the config file (`bar.<name>`).
    pub fn table(self) -> &'static str {
        match self {
            Module::Workspaces => "bar.workspaces",
            Module::Mode => "bar.mode",
            Module::Layout => "bar.layout",
            Module::Clock => "bar.clock",
            Module::Cpu => "bar.cpu",
            Module::Temp => "bar.temp",
            Module::Ram => "bar.ram",
            Module::Storage => "bar.storage",
            Module::Network => "bar.network",
            Module::Battery => "bar.battery",
            Module::Volume => "bar.volume",
            Module::Brightness => "bar.brightness",
        }
    }

    /// The text `{icon}` shows without Nerd Font icons when the config
    /// sets no `label`. `None`: the module has no icon.
    pub fn text_label(self) -> Option<&'static str> {
        match self {
            Module::Workspaces | Module::Mode => None,
            Module::Layout | Module::Clock => Some(""),
            Module::Cpu => Some("CPU"),
            Module::Temp => Some("TEMP"),
            Module::Ram => Some("RAM"),
            Module::Storage => Some("DISK"),
            Module::Network => Some("NET"),
            Module::Battery => Some("BAT"),
            Module::Volume => Some("VOL"),
            Module::Brightness => Some("BRI"),
        }
    }

    /// Whether the module reads the system, every `interval` seconds.
    pub fn is_system(self) -> bool {
        matches!(
            self,
            Module::Cpu
                | Module::Temp
                | Module::Ram
                | Module::Storage
                | Module::Network
                | Module::Battery
                | Module::Volume
                | Module::Brightness
        )
    }
}

impl fmt::Display for Module {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// The `[bar]` table.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BarConfig {
    /// Show the bar along the top of the screen.
    pub show: bool,
    pub left: Vec<Module>,
    pub center: Vec<Module>,
    pub right: Vec<Module>,
    /// Drawn between two modules on the same side.
    pub separator: String,
    /// Seconds between two readings of the system modules.
    pub interval: u64,
    /// What `{icon}` shows: Nerd Font icons, text labels, or `auto`.
    pub icons: Icons,
    /// `[bar.workspaces]`, `[bar.mode]`: only `click`.
    pub workspaces: ModuleOptions,
    pub mode: ModuleOptions,
    pub layout: LayoutOptions,
    pub clock: ClockOptions,
    pub cpu: CpuOptions,
    pub temp: TempOptions,
    pub ram: RamOptions,
    pub storage: StorageOptions,
    pub network: NetworkOptions,
    pub battery: BatteryOptions,
    pub volume: VolumeOptions,
    pub brightness: BrightnessOptions,
}

impl Default for BarConfig {
    fn default() -> Self {
        Self {
            show: true,
            left: vec![Module::Workspaces, Module::Layout],
            center: vec![Module::Mode],
            right: vec![
                Module::Cpu,
                Module::Temp,
                Module::Ram,
                Module::Storage,
                Module::Network,
                Module::Battery,
                Module::Volume,
                Module::Brightness,
                Module::Clock,
            ],
            separator: String::new(),
            interval: 2,
            icons: Icons::Auto,
            workspaces: ModuleOptions::default(),
            mode: ModuleOptions::default(),
            layout: LayoutOptions::default(),
            clock: ClockOptions::default(),
            cpu: CpuOptions::default(),
            temp: TempOptions::default(),
            ram: RamOptions::default(),
            storage: StorageOptions::default(),
            network: NetworkOptions::default(),
            battery: BatteryOptions::default(),
            volume: VolumeOptions::default(),
            brightness: BrightnessOptions::default(),
        }
    }
}

/// A mouse button or wheel turn on a top bar module.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Button {
    Left,
    Middle,
    Right,
    WheelUp,
    WheelDown,
}

impl Button {
    pub const ALL: [Button; 5] = [
        Button::Left,
        Button::Middle,
        Button::Right,
        Button::WheelUp,
        Button::WheelDown,
    ];

    /// Its key in a module's `click` table.
    pub fn key(self) -> &'static str {
        match self {
            Button::Left => "left",
            Button::Middle => "middle",
            Button::Right => "right",
            Button::WheelUp => "wheel_up",
            Button::WheelDown => "wheel_down",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Button::Left => "Left click",
            Button::Middle => "Middle click",
            Button::Right => "Right click",
            Button::WheelUp => "Wheel up",
            Button::WheelDown => "Wheel down",
        }
    }
}

/// What a click on a module does, when the config says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClickAction {
    /// `"none"`: nothing, not even the module's own default.
    Nothing,
    /// A termos command by its `[keys]` name, such as `"launcher"` or
    /// `"next_layout"` (see `config::click_commands`).
    Command(String),
    /// `{ command = "htop", action = "float" }`: open a program in a new
    /// window or floating window, or run it in the background, as a
    /// custom shortcut does.
    Exec {
        command: Vec<String>,
        action: crate::config::CustomAction,
    },
}

impl ClickAction {
    /// In words, for the settings menu.
    pub fn about(&self) -> String {
        use crate::config::CustomAction;
        match self {
            ClickAction::Nothing => "nothing".into(),
            ClickAction::Command(name) => {
                let what = crate::menu::help::describe(name);
                if what.is_empty() {
                    name.clone()
                } else {
                    what.into()
                }
            }
            ClickAction::Exec { command, action } => {
                let what = if command.is_empty() {
                    "a shell".to_string()
                } else {
                    command.join(" ")
                };
                match action {
                    CustomAction::Window => format!("open {what}"),
                    CustomAction::Float => format!("open {what} floating"),
                    CustomAction::Run => format!("run {what}"),
                }
            }
        }
    }
}

/// The table form of a click: a program to open or run.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExecSpec {
    #[serde(default, deserialize_with = "crate::menu::common::argv")]
    command: Vec<String>,
    #[serde(default)]
    action: crate::config::CustomAction,
}

impl<'de> Deserialize<'de> for ClickAction {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> de::Visitor<'de> for V {
            type Value = ClickAction;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str(
                    "a termos command such as \"launcher\", \"none\", or a table \
                     like { command = \"htop\", action = \"float\" }",
                )
            }

            fn visit_str<E: de::Error>(self, v: &str) -> Result<ClickAction, E> {
                let name = v.trim();
                if name == "none" || name == "nothing" {
                    return Ok(ClickAction::Nothing);
                }
                if crate::config::click_command(name).is_some() {
                    return Ok(ClickAction::Command(name.to_string()));
                }
                let names: Vec<&str> = crate::config::click_commands()
                    .iter()
                    .map(|(n, _)| *n)
                    .collect();
                Err(E::custom(format!(
                    "`{name}` is not a termos command; use \"none\", one of {}, \
                     or {{ command = \"...\" }} to run a program",
                    names.join(", ")
                )))
            }

            fn visit_map<A: de::MapAccess<'de>>(self, map: A) -> Result<ClickAction, A::Error> {
                let spec = ExecSpec::deserialize(de::value::MapAccessDeserializer::new(map))?;
                if spec.action == crate::config::CustomAction::Run && spec.command.is_empty() {
                    return Err(de::Error::custom(
                        "action = \"run\" runs nothing: give it a command",
                    ));
                }
                Ok(ClickAction::Exec {
                    command: spec.command,
                    action: spec.action,
                })
            }
        }
        d.deserialize_any(V)
    }
}

/// A module's `click` table: what each button and wheel turn does. One
/// left out keeps the module's own default.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Clicks {
    pub left: Option<ClickAction>,
    pub middle: Option<ClickAction>,
    pub right: Option<ClickAction>,
    pub wheel_up: Option<ClickAction>,
    pub wheel_down: Option<ClickAction>,
}

impl Clicks {
    pub fn get(&self, button: Button) -> Option<&ClickAction> {
        match button {
            Button::Left => self.left.as_ref(),
            Button::Middle => self.middle.as_ref(),
            Button::Right => self.right.as_ref(),
            Button::WheelUp => self.wheel_up.as_ref(),
            Button::WheelDown => self.wheel_down.as_ref(),
        }
    }
}

/// `[bar.workspaces]` and `[bar.mode]`: modules with no options but
/// their clicks.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ModuleOptions {
    pub click: Clicks,
}

/// `[bar.layout]`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LayoutOptions {
    /// `{layout}`: the layout's name (`split`, `master 2`, `monocle 1/3`
    /// ...); `{icon}`: its icon.
    #[serde(deserialize_with = "layout_format")]
    pub format: String,
    /// The Nerd Font icon instead of termos's (one per layout). Empty:
    /// termos's.
    pub icon: String,
    /// The text `{icon}` shows without Nerd Font icons. Empty: none.
    pub label: String,
    /// What clicking or turning the wheel on the module does.
    pub click: Clicks,
}

impl Default for LayoutOptions {
    fn default() -> Self {
        Self {
            format: "{icon} {layout}".into(),
            icon: String::new(),
            label: String::new(),
            click: Clicks::default(),
        }
    }
}

impl LayoutOptions {
    /// The module's text for a workspace with layout `arrange`, which the
    /// bar calls `name`.
    pub fn text(&self, arrange: crate::layout::Arrange, name: &str, nerd: bool) -> String {
        use crate::layout::Arrange;
        let glyph = match arrange {
            Arrange::Split => glyph::SPLIT,
            Arrange::Master => glyph::MASTER,
            Arrange::Grid => glyph::GRID,
            Arrange::Monocle => glyph::MONOCLE,
        };
        let icon = pick_icon(nerd, &self.icon, &self.label, glyph, "");
        fill_icon(&self.format, &icon, |_| name.to_string())
    }
}

/// What `{icon}` in the bar's modules shows (`[bar] icons`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Icons {
    /// Nerd Font icons where they can show: not on the Linux console, not
    /// over SSH, and only with a Nerd Font installed. Else `Text`.
    #[default]
    Auto,
    /// Nerd Font icons, always (a box where the font has none).
    Nerd,
    /// The text labels: `CPU`, `RAM`, `VOL` ...
    Text,
}

impl Icons {
    pub const ALL: [Icons; 3] = [Icons::Auto, Icons::Nerd, Icons::Text];

    pub fn name(self) -> &'static str {
        match self {
            Icons::Auto => "auto",
            Icons::Nerd => "nerd",
            Icons::Text => "text",
        }
    }

    /// Whether the bar draws Nerd Font icons. `TERMOS_ICONS=nerd` or
    /// `text` wins over the config, as `TERMOS_BORDERS` does for frames.
    pub fn nerd(self, console: bool) -> bool {
        let forced = std::env::var("TERMOS_ICONS").ok();
        let ssh = ["SSH_CONNECTION", "SSH_TTY"]
            .iter()
            .any(|v| std::env::var_os(v).is_some());
        resolve_icons(self, forced.as_deref(), console, ssh, nerd_font_installed)
    }
}

/// Whether Nerd Font icons are drawn. `auto` asks for a Nerd Font (last,
/// as it runs `fc-list`) only where one could be on screen: a terminal
/// emulator on this machine. The Linux console's fonts hold 512 glyphs
/// at most, and over SSH the fonts are on the other end.
fn resolve_icons(
    icons: Icons,
    forced: Option<&str>,
    console: bool,
    ssh: bool,
    installed: impl FnOnce() -> bool,
) -> bool {
    match forced {
        Some("nerd") => return true,
        Some("text") => return false,
        _ => {}
    }
    match icons {
        Icons::Nerd => true,
        Icons::Text => false,
        Icons::Auto => !console && !ssh && installed(),
    }
}

/// Whether fontconfig knows a Nerd Font (`fc-list`), asked once. Terminals
/// such as foot, kitty or GNOME Terminal take a glyph their own font lacks
/// from any installed font, so one installed Nerd Font is enough.
pub fn nerd_font_installed() -> bool {
    static FOUND: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FOUND.get_or_init(|| run("fc-list", &[":", "family"]).is_some_and(|list| has_nerd_font(&list)))
}

fn has_nerd_font(fc_list: &str) -> bool {
    fc_list.lines().any(|l| {
        let l = l.to_ascii_lowercase();
        l.contains("nerd font") || l.contains("nerdfont")
    })
}

/// The Nerd Font (v3) glyphs termos uses, by their Nerd Fonts names.
pub mod glyph {
    /// md-clock_outline
    pub const CLOCK: &str = "\u{f0150}";
    /// oct-cpu
    pub const CPU: &str = "\u{f4bc}";
    /// md-thermometer_low, md-thermometer, md-thermometer_high
    pub const TEMP_LOW: &str = "\u{f10c3}";
    pub const TEMP: &str = "\u{f050f}";
    pub const TEMP_HIGH: &str = "\u{f10c2}";
    /// fa-memory (a RAM stick; md-memory looks like the CPU chip)
    pub const RAM: &str = "\u{efc5}";
    /// md-harddisk
    pub const STORAGE: &str = "\u{f02ca}";
    /// md-wifi, md-ethernet, md-wifi_off
    pub const WIFI: &str = "\u{f05a9}";
    pub const WIRED: &str = "\u{f0200}";
    pub const OFFLINE: &str = "\u{f05aa}";
    /// md-battery_outline, md-battery_10 ... md-battery_90, md-battery
    pub const BATTERY: [&str; 11] = [
        "\u{f008e}",
        "\u{f007a}",
        "\u{f007b}",
        "\u{f007c}",
        "\u{f007d}",
        "\u{f007e}",
        "\u{f007f}",
        "\u{f0080}",
        "\u{f0081}",
        "\u{f0082}",
        "\u{f0079}",
    ];
    /// md-battery_charging_outline, md-battery_charging_10 ... _100
    pub const CHARGING: [&str; 11] = [
        "\u{f089f}",
        "\u{f089c}",
        "\u{f0086}",
        "\u{f0087}",
        "\u{f0088}",
        "\u{f089d}",
        "\u{f0089}",
        "\u{f089e}",
        "\u{f008a}",
        "\u{f008b}",
        "\u{f0085}",
    ];
    /// md-volume_off, md-volume_low, md-volume_medium, md-volume_high
    pub const MUTED: &str = "\u{f0581}";
    pub const VOLUME: [&str; 3] = ["\u{f057f}", "\u{f0580}", "\u{f057e}"];
    /// md-brightness_5, md-brightness_6, md-brightness_7
    pub const BRIGHTNESS: [&str; 3] = ["\u{f00de}", "\u{f00df}", "\u{f00e0}"];
    /// md-view_split_vertical, md-view_quilt, md-view_grid, md-fullscreen
    pub const SPLIT: &str = "\u{f0bcc}";
    pub const MASTER: &str = "\u{f0574}";
    pub const GRID: &str = "\u{f0570}";
    pub const MONOCLE: &str = "\u{f0293}";

    /// One of `steps`, by `percent` (0 to 100) spread evenly over them.
    pub fn level(steps: &[&'static str], percent: u8) -> &'static str {
        let last = steps.len() - 1;
        let i = (usize::from(percent.min(100)) * last + 50) / 100;
        steps[i.min(last)]
    }
}

/// What a module's `{icon}` reads: with Nerd Font icons the config's
/// `icon`, else termos's `glyph`; without, the config's `label`, else
/// termos's `text`.
fn pick_icon(nerd: bool, icon: &str, label: &str, glyph: &str, text: &str) -> String {
    let chosen = match (nerd, icon.is_empty(), label.is_empty()) {
        (true, false, _) => icon,
        (true, true, _) => glyph,
        (false, _, false) => label,
        (false, _, true) => text,
    };
    chosen.to_string()
}

/// Fill in a template with `{icon}` as `icon` and the other placeholders
/// from `value`. An empty icon takes one space beside it along, so
/// `"{icon} 12:00"` is `"12:00"` and not `" 12:00"`.
pub fn fill_icon(text: &str, icon: &str, value: impl Fn(&str) -> String) -> String {
    let text = if icon.is_empty() {
        text.replace("{icon} ", "")
            .replace(" {icon}", "")
            .replace("{icon}", "")
    } else {
        text.to_string()
    };
    fill(&text, |name| match name {
        "icon" => icon.to_string(),
        _ => value(name),
    })
}

/// A program a default click opens in a floating window, with a word
/// for what it shows, from the first of `choices` that is installed.
fn float_first(choices: &[(&str, &[&str])], about: &str) -> Option<(ClickAction, String)> {
    let dirs = crate::menu::launcher::path_dirs();
    choices
        .iter()
        .find(|(program, _)| crate::menu::launcher::installed(program, &dirs))
        .map(|(program, argv)| {
            (
                ClickAction::Exec {
                    command: argv.iter().map(|a| a.to_string()).collect(),
                    action: crate::config::CustomAction::Float,
                },
                format!("{about} ({program})"),
            )
        })
}

/// A program and the command line that opens it (lets command lines of
/// different lengths share one list).
const fn shown(
    program: &'static str,
    script: &'static [&'static str],
) -> (&'static str, &'static [&'static str]) {
    (program, script)
}

/// What a button does on a module the config says nothing about, and
/// that in words. Left on a workspace number shows that workspace (not
/// an action here, so `None`); every other `None` does nothing. A
/// program is only a default where it is installed.
pub fn default_click(module: Module, button: Button) -> Option<(ClickAction, String)> {
    use Button::*;
    let named = |name: &str| {
        let action = ClickAction::Command(name.into());
        let about = action.about();
        Some((action, about))
    };
    let monitor: &[(&str, &[&str])] =
        &[("btop", &["btop"]), ("htop", &["htop"]), ("top", &["top"])];
    match (module, button) {
        (Module::Workspaces, WheelUp) => named("prev_workspace"),
        (Module::Workspaces, WheelDown) => named("next_workspace"),
        (Module::Workspaces, Right) => named("windows"),
        (Module::Workspaces, Middle) => named("new_window"),
        (Module::Mode, Left) => named("help"),
        (Module::Mode, Right) => named("settings"),
        (Module::Layout, Left | WheelDown) => named("next_layout"),
        (Module::Layout, Right | WheelUp) => named("prev_layout"),
        (Module::Clock, Left) => float_first(
            &[
                ("calcurse", &["calcurse"]),
                shown(
                    "cal",
                    &["sh", "-c", "cal -3; printf '\\npress Enter '; read -r _"],
                ),
            ],
            "calendar",
        ),
        (Module::Clock, Right) => named("settings"),
        (Module::Cpu | Module::Ram, Left) => float_first(monitor, "process monitor"),
        (Module::Temp, Left) => float_first(
            &[
                shown("sensors", &["watch", "-n", "2", "sensors"]),
                ("btop", &["btop"]),
                ("htop", &["htop"]),
            ],
            "sensors",
        ),
        (Module::Storage, Left) => float_first(
            &[
                shown("gdu", &["sh", "-c", "exec gdu \"$HOME\""]),
                shown("ncdu", &["sh", "-c", "exec ncdu \"$HOME\""]),
                shown(
                    "df",
                    &[
                        "sh",
                        "-c",
                        "df -h -x tmpfs -x devtmpfs -x squashfs -x overlay; printf '\\npress Enter '; read -r _",
                    ],
                ),
            ],
            "disk usage",
        ),
        (Module::Network, Left) => float_first(
            &[
                ("nmtui", &["nmtui"]),
                shown(
                    "ip",
                    &[
                        "sh",
                        "-c",
                        "ip -br address; printf '\\npress Enter '; read -r _",
                    ],
                ),
            ],
            "network settings",
        ),
        (Module::Battery, Left) => named("power"),
        (Module::Volume, Left) => named("volume_mute"),
        (Module::Volume, Right) => float_first(
            &[
                ("pulsemixer", &["pulsemixer"]),
                ("wiremix", &["wiremix"]),
                ("alsamixer", &["alsamixer"]),
            ],
            "sound mixer",
        ),
        (Module::Volume, WheelUp) => named("volume_up"),
        (Module::Volume, WheelDown) => named("volume_down"),
        (Module::Brightness, WheelUp) => named("brightness_up"),
        (Module::Brightness, WheelDown) => named("brightness_down"),
        _ => None,
    }
}

/// The default in words, for the settings menu.
pub fn default_about(module: Module, button: Button) -> String {
    if module == Module::Workspaces && button == Button::Left {
        return "show the clicked workspace".into();
    }
    match default_click(module, button) {
        Some((_, about)) => about,
        None => "nothing".into(),
    }
}

/// `[bar.clock]`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ClockOptions {
    /// How the clock reads, in strftime style (`%H:%M`), and `{icon}`.
    #[serde(deserialize_with = "clock_format")]
    pub format: String,
    /// The Nerd Font icon instead of termos's. Empty: termos's.
    pub icon: String,
    /// The text `{icon}` shows without Nerd Font icons. Empty: none.
    pub label: String,
    /// What clicking or turning the wheel on the module does.
    pub click: Clicks,
}

/// The clock's format when the config does not set one.
pub const DEFAULT_CLOCK_FORMAT: &str = "{icon} %a %d %b  %H:%M";

impl Default for ClockOptions {
    fn default() -> Self {
        Self {
            format: DEFAULT_CLOCK_FORMAT.into(),
            icon: String::new(),
            label: String::new(),
            click: Clicks::default(),
        }
    }
}

impl ClockOptions {
    /// The clock's text for `now`, in the configured format, with
    /// Nerd Font icons or not.
    pub fn text<Tz: chrono::TimeZone>(&self, now: &chrono::DateTime<Tz>, nerd: bool) -> String
    where
        Tz::Offset: fmt::Display,
    {
        use fmt::Write;
        let icon = pick_icon(nerd, &self.icon, &self.label, glyph::CLOCK, "");
        // `{icon}` goes in before strftime reads the format, with any `%`
        // in a label doubled so it stays a `%`.
        let format = fill_icon(&self.format, &icon.replace('%', "%%"), |name| {
            format!("{{{name}}}")
        });
        let mut out = String::new();
        // The format was checked when the config was read; an error here
        // just leaves the clock blank.
        let _ = write!(out, "{}", now.format(&format));
        out
    }
}

/// A clock format that chrono can read, so a typo is a config error with
/// its line rather than a crash on the first frame.
fn clock_format<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    let text = String::deserialize(d)?;
    chrono::format::StrftimeItems::new(&text)
        .parse()
        .map_err(|_| {
            de::Error::custom(format!(
                "`{text}` is not a clock format (see `man strftime`)"
            ))
        })?;
    Ok(text)
}

/// Reads a module's `format` and checks its placeholders against the ones
/// that module fills in, so a typo is an error with its line.
macro_rules! format_field {
    ($fn:ident, $($name:literal),+) => {
        fn $fn<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
            let text = String::deserialize(d)?;
            check_template(&text, &["icon", $($name),+]).map_err(de::Error::custom)?;
            Ok(text)
        }
    };
}

format_field!(cpu_format, "percent");
format_field!(temp_format, "temp", "sensor");
format_field!(size_format, "used", "free", "total", "percent");
format_field!(storage_format, "used", "free", "total", "percent", "path");
format_field!(network_format, "interface", "ip", "kind");
format_field!(battery_format, "percent", "status");
format_field!(volume_format, "percent");
format_field!(brightness_format, "percent", "device");
format_field!(offline_format, "icon");
format_field!(layout_format, "layout");

/// `[bar.cpu]`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CpuOptions {
    /// `{percent}`: how busy all cores are together.
    #[serde(deserialize_with = "cpu_format")]
    pub format: String,
    /// The Nerd Font icon instead of termos's. Empty: termos's.
    pub icon: String,
    /// The text `{icon}` shows without Nerd Font icons. Empty: `CPU`.
    pub label: String,
    /// From this percent up the module takes the `bar_warning` colour; 0
    /// never.
    pub warn: u8,
    /// What clicking or turning the wheel on the module does.
    pub click: Clicks,
}

impl Default for CpuOptions {
    fn default() -> Self {
        Self {
            format: "{icon} {percent}%".into(),
            icon: String::new(),
            label: String::new(),
            warn: 90,
            click: Clicks::default(),
        }
    }
}

/// `[bar.temp]`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TempOptions {
    /// Which sensor: a hwmon chip's name (`coretemp`, `k10temp`,
    /// `thinkpad` ...), a thermal zone's type (`x86_pkg_temp`, `acpitz`
    /// ...), or the path of a `temp*_input` / `temp` file. Empty: the
    /// CPU's own sensor, found by itself.
    pub sensor: String,
    /// `{temp}`: degrees, Celsius unless `fahrenheit`; `{sensor}`: the
    /// sensor's name.
    #[serde(deserialize_with = "temp_format")]
    pub format: String,
    /// The Nerd Font icon instead of termos's. Empty: termos's.
    pub icon: String,
    /// The text `{icon}` shows without Nerd Font icons. Empty: `TEMP`.
    pub label: String,
    /// Show degrees Fahrenheit. `warn` stays in Celsius.
    pub fahrenheit: bool,
    /// From this many degrees Celsius up the module takes the
    /// `bar_warning` colour; 0 never.
    pub warn: u8,
    /// What clicking or turning the wheel on the module does.
    pub click: Clicks,
}

impl Default for TempOptions {
    fn default() -> Self {
        Self {
            sensor: String::new(),
            format: "{icon} {temp}°C".into(),
            icon: String::new(),
            label: String::new(),
            fahrenheit: false,
            warn: 85,
            click: Clicks::default(),
        }
    }
}

/// `[bar.ram]`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RamOptions {
    /// `{used}`, `{free}`, `{total}`, `{percent}` (used).
    #[serde(deserialize_with = "size_format")]
    pub format: String,
    /// The Nerd Font icon instead of termos's. Empty: termos's.
    pub icon: String,
    /// The text `{icon}` shows without Nerd Font icons. Empty: `RAM`.
    pub label: String,
    pub warn: u8,
    /// What clicking or turning the wheel on the module does.
    pub click: Clicks,
}

impl Default for RamOptions {
    fn default() -> Self {
        Self {
            format: "{icon} {used}/{total}".into(),
            icon: String::new(),
            label: String::new(),
            warn: 90,
            click: Clicks::default(),
        }
    }
}

/// `[bar.storage]`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct StorageOptions {
    /// The file system holding this path.
    pub path: String,
    /// `{used}`, `{free}`, `{total}`, `{percent}` (used), `{path}`.
    #[serde(deserialize_with = "storage_format")]
    pub format: String,
    /// The Nerd Font icon instead of termos's. Empty: termos's.
    pub icon: String,
    /// The text `{icon}` shows without Nerd Font icons. Empty: `DISK`.
    pub label: String,
    pub warn: u8,
    /// What clicking or turning the wheel on the module does.
    pub click: Clicks,
}

impl Default for StorageOptions {
    fn default() -> Self {
        Self {
            path: "/".into(),
            format: "{icon} {used}/{total}".into(),
            icon: String::new(),
            label: String::new(),
            warn: 90,
            click: Clicks::default(),
        }
    }
}

/// `[bar.network]`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct NetworkOptions {
    /// The interface to watch, such as "wlan0". Empty: the one the
    /// default route goes through.
    pub interface: String,
    /// `{interface}`, `{ip}` (its IPv4 address), `{kind}` (wifi or wired).
    #[serde(deserialize_with = "network_format")]
    pub format: String,
    /// The Nerd Font icon instead of termos's. Empty: termos's.
    pub icon: String,
    /// The text `{icon}` shows without Nerd Font icons. Empty: `NET`.
    pub label: String,
    /// What the module says with no connection, in the `bar_warning`
    /// colour; `{icon}` works here too. Empty hides the module then.
    #[serde(deserialize_with = "offline_format")]
    pub offline: String,
    /// What clicking or turning the wheel on the module does.
    pub click: Clicks,
}

impl Default for NetworkOptions {
    fn default() -> Self {
        Self {
            interface: String::new(),
            format: "{icon} {ip}".into(),
            icon: String::new(),
            label: String::new(),
            offline: "{icon} offline".into(),
            click: Clicks::default(),
        }
    }
}

/// `[bar.battery]`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BatteryOptions {
    /// One battery, such as "BAT0". Empty: all of them together.
    pub name: String,
    /// `{percent}` and `{status}`: `+` charging, `-` discharging, empty
    /// when full or not charging.
    #[serde(deserialize_with = "battery_format")]
    pub format: String,
    /// The Nerd Font icon instead of termos's. Empty: termos's.
    pub icon: String,
    /// The text `{icon}` shows without Nerd Font icons. Empty: `BAT`.
    pub label: String,
    /// At or below this percent, while not charging, the module takes the
    /// `bar_warning` colour; 0 never.
    pub warn: u8,
    /// What clicking or turning the wheel on the module does.
    pub click: Clicks,
}

impl Default for BatteryOptions {
    fn default() -> Self {
        Self {
            name: String::new(),
            format: "{icon} {percent}%{status}".into(),
            icon: String::new(),
            label: String::new(),
            warn: 15,
            click: Clicks::default(),
        }
    }
}

/// `[bar.volume]`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct VolumeOptions {
    /// `{percent}`: the default output's volume.
    #[serde(deserialize_with = "volume_format")]
    pub format: String,
    /// The Nerd Font icon instead of termos's. Empty: termos's.
    pub icon: String,
    /// The text `{icon}` shows without Nerd Font icons. Empty: `VOL`.
    pub label: String,
    /// The text while the output is muted, in the `volume_muted` colour;
    /// `{percent}` and `{icon}` work here too.
    #[serde(deserialize_with = "volume_format")]
    pub muted: String,
    /// Percent per press of `volume_up` / `volume_down`.
    pub step: u8,
    /// `volume_up` stops here, in percent (over 100 amplifies).
    pub max: u8,
    /// What clicking or turning the wheel on the module does.
    pub click: Clicks,
}

impl Default for VolumeOptions {
    fn default() -> Self {
        Self {
            format: "{icon} {percent}%".into(),
            icon: String::new(),
            label: String::new(),
            muted: "{icon} muted".into(),
            step: 5,
            max: 100,
            click: Clicks::default(),
        }
    }
}

/// `[bar.brightness]`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BrightnessOptions {
    /// `{percent}`: the screen's brightness; `{device}`: the backlight's
    /// name, such as `intel_backlight`.
    #[serde(deserialize_with = "brightness_format")]
    pub format: String,
    /// The Nerd Font icon instead of termos's. Empty: termos's.
    pub icon: String,
    /// The text `{icon}` shows without Nerd Font icons. Empty: `BRI`.
    pub label: String,
    /// One backlight in `/sys/class/backlight`. Empty: the first of the
    /// firmware, platform and raw ones.
    pub device: String,
    /// Percent per press of `brightness_up` / `brightness_down`.
    pub step: u8,
    /// `brightness_down` stops here, in percent, so the screen never goes
    /// black by accident. 0 lets it go all the way.
    pub min: u8,
    /// On a bare TTY, act on the laptop's own brightness keys too (needs
    /// read access to `/dev/input`, the `input` group).
    pub hardware_keys: bool,
    /// What clicking or turning the wheel on the module does.
    pub click: Clicks,
}

impl Default for BrightnessOptions {
    fn default() -> Self {
        Self {
            format: "{icon} {percent}%".into(),
            icon: String::new(),
            label: String::new(),
            device: String::new(),
            step: 5,
            min: 1,
            hardware_keys: true,
            click: Clicks::default(),
        }
    }
}

impl BarConfig {
    /// A module's `click` table.
    pub fn clicks(&self, module: Module) -> &Clicks {
        match module {
            Module::Workspaces => &self.workspaces.click,
            Module::Mode => &self.mode.click,
            Module::Layout => &self.layout.click,
            Module::Clock => &self.clock.click,
            Module::Cpu => &self.cpu.click,
            Module::Temp => &self.temp.click,
            Module::Ram => &self.ram.click,
            Module::Storage => &self.storage.click,
            Module::Network => &self.network.click,
            Module::Battery => &self.battery.click,
            Module::Volume => &self.volume.click,
            Module::Brightness => &self.brightness.click,
        }
    }

    /// A module's `icon` and `label` from the config. `None`: the module
    /// has no icon.
    pub fn icon_label<'a>(&'a self, module: Module) -> Option<(&'a str, &'a str)> {
        let pair = |icon: &'a String, label: &'a String| Some((icon.as_str(), label.as_str()));
        match module {
            Module::Workspaces | Module::Mode => None,
            Module::Layout => pair(&self.layout.icon, &self.layout.label),
            Module::Clock => pair(&self.clock.icon, &self.clock.label),
            Module::Cpu => pair(&self.cpu.icon, &self.cpu.label),
            Module::Temp => pair(&self.temp.icon, &self.temp.label),
            Module::Ram => pair(&self.ram.icon, &self.ram.label),
            Module::Storage => pair(&self.storage.icon, &self.storage.label),
            Module::Network => pair(&self.network.icon, &self.network.label),
            Module::Battery => pair(&self.battery.icon, &self.battery.label),
            Module::Volume => pair(&self.volume.icon, &self.volume.label),
            Module::Brightness => pair(&self.brightness.icon, &self.brightness.label),
        }
    }

    /// What `button` on `module` does: the config's action, else the
    /// module's default command. `None`: the built-in default (only left
    /// on a workspace number), or nothing.
    pub fn click(&self, module: Module, button: Button) -> Option<ClickAction> {
        self.clicks(module)
            .get(button)
            .cloned()
            .or_else(|| default_click(module, button).map(|(action, _)| action))
    }

    /// The three sides, left to right.
    pub fn sides(&self) -> [&[Module]; 3] {
        [&self.left, &self.center, &self.right]
    }

    /// Whether `module` is in one of the lists.
    pub fn has(&self, module: Module) -> bool {
        self.sides().iter().any(|side| side.contains(&module))
    }

    /// Whether the bar shows anything that changes with time, so it needs
    /// the once-a-second tick.
    pub fn ticks(&self) -> bool {
        self.show
            && Module::ALL
                .iter()
                .any(|m| (*m == Module::Clock || m.is_system()) && self.has(*m))
    }

    /// Before 0.3.8 the config file termos writes on first run held each
    /// module's `format` with its text label (`"CPU {percent}%"`), so
    /// every existing config pins it and the icons never show. A format
    /// that is exactly an old default becomes the new one: the same text
    /// with text labels, an icon with Nerd Font icons.
    pub fn upgrade_old_formats(&mut self) {
        fn up(field: &mut String, old: &str, new: &str) {
            if field == old {
                *field = new.to_string();
            }
        }
        up(
            &mut self.clock.format,
            "%a %d %b  %H:%M",
            DEFAULT_CLOCK_FORMAT,
        );
        up(&mut self.cpu.format, "CPU {percent}%", "{icon} {percent}%");
        up(&mut self.temp.format, "TEMP {temp}°C", "{icon} {temp}°C");
        up(
            &mut self.ram.format,
            "RAM {used}/{total}",
            "{icon} {used}/{total}",
        );
        up(
            &mut self.storage.format,
            "DISK {used}/{total}",
            "{icon} {used}/{total}",
        );
        up(&mut self.network.format, "NET {ip}", "{icon} {ip}");
        up(&mut self.network.offline, "NET offline", "{icon} offline");
        up(
            &mut self.battery.format,
            "BAT {percent}%{status}",
            "{icon} {percent}%{status}",
        );
        up(
            &mut self.volume.format,
            "VOL {percent}%",
            "{icon} {percent}%",
        );
        up(&mut self.volume.muted, "VOL muted", "{icon} muted");
        up(
            &mut self.brightness.format,
            "BRI {percent}%",
            "{icon} {percent}%",
        );
    }

    /// Settings serde cannot check: a module listed twice, a zero
    /// interval, a warning level over 100.
    pub fn check(&self) -> anyhow::Result<()> {
        let mut seen = Vec::new();
        for (side, list) in ["left", "center", "right"].iter().zip(self.sides()) {
            for module in list {
                if let Some((first, _)) = seen.iter().find(|(_, m)| m == module) {
                    anyhow::bail!(
                        "[bar]: `{module}` is listed twice (in `{first}` and `{side}`); \
                         a module shows once"
                    );
                }
                seen.push((*side, *module));
            }
        }
        if self.interval == 0 {
            anyhow::bail!("[bar] interval: must be at least 1 (second)");
        }
        for (name, warn) in [
            ("cpu", self.cpu.warn),
            ("ram", self.ram.warn),
            ("storage", self.storage.warn),
            ("battery", self.battery.warn),
        ] {
            if warn > 100 {
                anyhow::bail!("[bar.{name}] warn: {warn} is over 100 (percent)");
            }
        }
        if self.temp.warn > 150 {
            anyhow::bail!(
                "[bar.temp] warn: {} is over 150 (degrees Celsius)",
                self.temp.warn
            );
        }
        if !(1..=100).contains(&self.volume.step) {
            anyhow::bail!(
                "[bar.volume] step: {} must be 1 to 100 (percent)",
                self.volume.step
            );
        }
        if !(1..=150).contains(&self.volume.max) {
            anyhow::bail!(
                "[bar.volume] max: {} must be 1 to 150 (percent)",
                self.volume.max
            );
        }
        if !(1..=100).contains(&self.brightness.step) {
            anyhow::bail!(
                "[bar.brightness] step: {} must be 1 to 100 (percent)",
                self.brightness.step
            );
        }
        if self.brightness.min > 100 {
            anyhow::bail!(
                "[bar.brightness] min: {} is over 100 (percent)",
                self.brightness.min
            );
        }
        if self.brightness.device.contains('/') || self.brightness.device.starts_with('.') {
            anyhow::bail!(
                "[bar.brightness] device: `{}` is not a name in /sys/class/backlight",
                self.brightness.device
            );
        }
        Ok(())
    }
}

/// Check that `text` only uses the placeholders in `known`. `{{` and `}}`
/// are a literal brace.
pub fn check_template(text: &str, known: &[&str]) -> Result<(), String> {
    let mut rest = text;
    while let Some(i) = rest.find(['{', '}']) {
        let after = &rest[i + 1..];
        if rest[i..].starts_with("{{") || rest[i..].starts_with("}}") {
            rest = &after[1..];
            continue;
        }
        if rest.as_bytes()[i] == b'}' {
            return Err(format!("`{text}`: a lone `}}` (write `}}}}` for a brace)"));
        }
        let Some(end) = after.find('}') else {
            return Err(format!("`{text}`: `{{` is not closed"));
        };
        let name = &after[..end];
        if !known.contains(&name) {
            let list: Vec<String> = known.iter().map(|k| format!("{{{k}}}")).collect();
            return Err(format!(
                "`{text}`: no placeholder {{{name}}} here (this one has {})",
                list.join(", ")
            ));
        }
        rest = &after[end + 1..];
    }
    Ok(())
}

/// Fill in a template's placeholders.
pub fn fill(text: &str, value: impl Fn(&str) -> String) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find(['{', '}']) {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        if rest[i..].starts_with("{{") || rest[i..].starts_with("}}") {
            out.push_str(&rest[i..i + 1]);
            rest = &after[1..];
            continue;
        }
        match after.find('}') {
            Some(end) if rest.as_bytes()[i] == b'{' => {
                out.push_str(&value(&after[..end]));
                rest = &after[end + 1..];
            }
            _ => {
                out.push_str(&rest[i..i + 1]);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// A size in bytes, short: `512M`, `3.1G`, `15G`, `1.8T`.
pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["B", "K", "M", "G", "T", "P"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit > 0 && value < 9.95 {
        format!("{value:.1}{}", UNITS[unit])
    } else {
        format!("{}{}", value.round() as u64, UNITS[unit])
    }
}

fn percent(part: u64, whole: u64) -> u8 {
    if whole == 0 {
        0
    } else {
        ((part as f64 * 100.0 / whole as f64).round() as u64).min(100) as u8
    }
}

// ---------------------------------------------------------------------------
// Readings

/// A module's text as it is drawn, and whether it is in the warning colour.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Reading {
    pub text: String,
    pub warn: bool,
}

/// What the time-dependent modules last read. A module with no reading
/// (no battery, a system that is not Linux) is left off the bar.
#[derive(Debug, Default)]
pub struct Status {
    pub clock: Option<Reading>,
    pub cpu: Option<Reading>,
    pub temp: Option<Reading>,
    pub ram: Option<Reading>,
    pub storage: Option<Reading>,
    pub network: Option<Reading>,
    pub battery: Option<Reading>,
    pub volume: Option<Reading>,
    pub brightness: Option<Reading>,
    /// Draw Nerd Font icons for `{icon}`, else text labels: `[bar] icons`
    /// as worked out for this terminal (see [`Icons::nerd`]).
    pub nerd: bool,
    /// The backlight found last, so it is not looked for again on every
    /// reading.
    backlight: Option<crate::brightness::Backlight>,
    /// The sound tool that answered last; tried first next time.
    mixer: Option<Mixer>,
    /// The CPU counters at the last reading: (busy, total).
    cpu_last: Option<(u64, u64)>,
    /// The temperature sensor found last, so it is not looked for again
    /// on every reading.
    temp_sensor: Option<Sensor>,
    /// Seconds since the system modules were last read.
    since: u64,
}

impl Status {
    /// The reading for a time-dependent module.
    pub fn get(&self, module: Module) -> Option<&Reading> {
        match module {
            Module::Clock => self.clock.as_ref(),
            Module::Cpu => self.cpu.as_ref(),
            Module::Temp => self.temp.as_ref(),
            Module::Ram => self.ram.as_ref(),
            Module::Storage => self.storage.as_ref(),
            Module::Network => self.network.as_ref(),
            Module::Battery => self.battery.as_ref(),
            Module::Volume => self.volume.as_ref(),
            Module::Brightness => self.brightness.as_ref(),
            Module::Workspaces | Module::Mode | Module::Layout => None,
        }
    }

    /// Forget every reading and read everything the bar shows now, such
    /// as after a config reload.
    pub fn reset(&mut self, config: &BarConfig) {
        let cpu_last = self.cpu_last;
        let mixer = self.mixer;
        let nerd = self.nerd;
        *self = Status {
            cpu_last,
            mixer,
            nerd,
            ..Status::default()
        };
        self.read(config, true);
    }

    /// One second passed. Reads the clock, and the system modules every
    /// `interval` seconds. True when any text changed.
    pub fn tick(&mut self, config: &BarConfig) -> bool {
        self.since += 1;
        let due = self.since >= config.interval;
        self.read(config, due)
    }

    fn read(&mut self, config: &BarConfig, system: bool) -> bool {
        let on = |m| config.show && config.has(m);
        let mut changed = set(
            &mut self.clock,
            on(Module::Clock).then(|| Reading {
                text: config.clock.text(&chrono::Local::now(), self.nerd),
                warn: false,
            }),
        );
        if !system {
            return changed;
        }
        self.since = 0;
        let nerd = self.nerd;
        let cpu = if on(Module::Cpu) {
            let now = read_cpu();
            let reading = now.map(|(busy, total)| {
                let (b0, t0) = self.cpu_last.unwrap_or((0, 0));
                let p = if total > t0 {
                    percent(busy.saturating_sub(b0), total - t0)
                } else {
                    percent(busy, total)
                };
                let c = &config.cpu;
                let icon = pick_icon(nerd, &c.icon, &c.label, glyph::CPU, "CPU");
                Reading {
                    text: fill_icon(&c.format, &icon, |_| p.to_string()),
                    warn: config.cpu.warn > 0 && p >= config.cpu.warn,
                }
            });
            self.cpu_last = now;
            reading
        } else {
            None
        };
        changed |= set(&mut self.cpu, cpu);
        let temp = if on(Module::Temp) {
            self.read_temp(&config.temp, nerd)
        } else {
            None
        };
        changed |= set(&mut self.temp, temp);
        let ram = on(Module::Ram)
            .then(read_memory)
            .flatten()
            .map(|(used, total)| {
                let r = &config.ram;
                let icon = pick_icon(nerd, &r.icon, &r.label, glyph::RAM, "RAM");
                size_reading(&r.format, &icon, r.warn, used, total, "")
            });
        changed |= set(&mut self.ram, ram);
        let storage = on(Module::Storage)
            .then(|| read_storage(&config.storage.path))
            .flatten()
            .map(|(used, total)| {
                let s = &config.storage;
                let icon = pick_icon(nerd, &s.icon, &s.label, glyph::STORAGE, "DISK");
                size_reading(&s.format, &icon, s.warn, used, total, &config.storage.path)
            });
        changed |= set(&mut self.storage, storage);
        let network = on(Module::Network)
            .then(|| network_reading(&config.network, nerd))
            .flatten();
        changed |= set(&mut self.network, network);
        let battery = on(Module::Battery)
            .then(|| read_battery(&config.battery.name))
            .flatten()
            .map(|(p, status)| battery_reading(&config.battery, p, status, nerd));
        changed |= set(&mut self.battery, battery);
        changed |= self.read_volume(config);
        changed |= self.read_brightness(config);
        changed
    }

    /// The CPU temperature, from the sensor found last when it still
    /// answers, else from a fresh search. `None` when there is none, such
    /// as in a VM.
    fn read_temp(&mut self, options: &TempOptions, nerd: bool) -> Option<Reading> {
        let cached = self
            .temp_sensor
            .take()
            .filter(|s| s.wanted == options.sensor);
        let (sensor, millis) = match cached.and_then(|s| Some((s.read()?, s))) {
            Some((m, s)) => (s, m),
            None => {
                let s = find_sensor(&options.sensor, SYS_HWMON, SYS_THERMAL)?;
                (s.clone(), s.read()?)
            }
        };
        let celsius = (millis as f64 / 1000.0).round() as i64;
        let shown = if options.fahrenheit {
            (millis as f64 / 1000.0 * 9.0 / 5.0 + 32.0).round() as i64
        } else {
            celsius
        };
        let warn = options.warn > 0 && celsius >= i64::from(options.warn);
        let glyph = if warn {
            glyph::TEMP_HIGH
        } else if celsius < 50 {
            glyph::TEMP_LOW
        } else {
            glyph::TEMP
        };
        let icon = pick_icon(nerd, &options.icon, &options.label, glyph, "TEMP");
        let reading = Reading {
            text: fill_icon(&options.format, &icon, |name| match name {
                "temp" => shown.to_string(),
                _ => sensor.name.clone(),
            }),
            warn,
        };
        self.temp_sensor = Some(sensor);
        Some(reading)
    }

    /// Read the volume now, such as right after a volume key. True when
    /// its text changed.
    pub fn read_volume(&mut self, config: &BarConfig) -> bool {
        let volume = if config.show && config.has(Module::Volume) {
            let nerd = self.nerd;
            self.volume_now()
                .map(|v| volume_reading(&config.volume, v, nerd))
        } else {
            None
        };
        set(&mut self.volume, volume)
    }

    /// The default output's volume in percent and whether it is muted, for
    /// a popup. `None` when no sound tool answers.
    pub fn volume_level(&mut self) -> Option<(u8, bool)> {
        self.volume_now().map(|v| (v.percent, v.muted))
    }

    /// The default output's volume, from the tool that answered last, or
    /// else the first of wpctl, pactl and amixer that answers. `None`
    /// when none does: no sound tool, or no sound server running yet.
    fn volume_now(&mut self) -> Option<Volume> {
        let order = self
            .mixer
            .into_iter()
            .chain(Mixer::ALL.into_iter().filter(|m| Some(*m) != self.mixer));
        for mixer in order {
            if let Some(v) = mixer.read() {
                self.mixer = Some(mixer);
                return Some(v);
            }
        }
        self.mixer = None;
        None
    }

    /// Turn the volume up or down a step, or mute / unmute, with the tool
    /// that answers. False when there is none.
    pub fn change_volume(&mut self, change: VolumeChange, options: &VolumeOptions) -> bool {
        let Some(now) = self.volume_now() else {
            return false;
        };
        let Some(mixer) = self.mixer else {
            return false;
        };
        let step = options.step;
        match change {
            VolumeChange::Up => {
                // Never down: a volume already over max stays as it is.
                let target = now
                    .percent
                    .saturating_add(step)
                    .min(options.max.max(now.percent));
                mixer.set(target)
            }
            VolumeChange::Down => mixer.set(now.percent.saturating_sub(step)),
            VolumeChange::Mute => mixer.toggle_mute(),
        }
    }
}

impl Status {
    /// The backlight `options` names, from the last search when it is
    /// still there. `None` without one, such as on a desktop PC.
    fn backlight(&mut self, options: &BrightnessOptions) -> Option<crate::brightness::Backlight> {
        let cached = self
            .backlight
            .take()
            .filter(|b| b.wanted == options.device && b.exists());
        let found = cached.or_else(|| {
            crate::brightness::find(
                std::path::Path::new(crate::brightness::SYS_BACKLIGHT),
                &options.device,
            )
        });
        self.backlight = found.clone();
        found
    }

    /// Read the brightness now, such as right after a brightness key.
    /// True when its text changed.
    pub fn read_brightness(&mut self, config: &BarConfig) -> bool {
        let nerd = self.nerd;
        let reading = if config.show && config.has(Module::Brightness) {
            let b = &config.brightness;
            self.brightness_level(b).map(|(percent, device)| {
                let glyph = glyph::level(&glyph::BRIGHTNESS, percent);
                let icon = pick_icon(nerd, &b.icon, &b.label, glyph, "BRI");
                Reading {
                    text: fill_icon(&b.format, &icon, |name| match name {
                        "percent" => percent.to_string(),
                        _ => device.clone(),
                    }),
                    warn: false,
                }
            })
        } else {
            None
        };
        set(&mut self.brightness, reading)
    }

    /// The screen's brightness in percent and the backlight's name, for
    /// a popup. `None` without a backlight.
    pub fn brightness_level(&mut self, options: &BrightnessOptions) -> Option<(u8, String)> {
        let light = self.backlight(options)?;
        let raw = light.raw()?;
        Some((light.percent(raw), light.name.clone()))
    }

    /// Turn the brightness up or down a step.
    pub fn change_brightness(
        &mut self,
        up: bool,
        options: &BrightnessOptions,
    ) -> Result<(), crate::brightness::SetError> {
        use crate::brightness::SetError;
        let light = self.backlight(options).ok_or(SetError::NoBacklight)?;
        let raw = light.raw().ok_or(SetError::NoBacklight)?;
        let target = crate::brightness::target(raw, light.max, up, options.step, options.min);
        if target == raw {
            return Ok(());
        }
        light.set(target)
    }
}

/// What a volume key does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VolumeChange {
    Up,
    Down,
    /// Mute, or unmute.
    Mute,
}

/// The default output's volume in percent, and whether it is muted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Volume {
    percent: u8,
    muted: bool,
}

fn volume_reading(options: &VolumeOptions, v: Volume, nerd: bool) -> Reading {
    let (format, glyph) = if v.muted {
        (&options.muted, glyph::MUTED)
    } else {
        (&options.format, glyph::level(&glyph::VOLUME, v.percent))
    };
    let icon = pick_icon(nerd, &options.icon, &options.label, glyph, "VOL");
    Reading {
        text: fill_icon(format, &icon, |_| v.percent.to_string()),
        // Drawn in the `volume_muted` colour.
        warn: v.muted,
    }
}

/// A command line tool that reads and sets the volume of the default
/// output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mixer {
    /// PipeWire (Ubuntu 22.10 and later).
    Wpctl,
    /// PulseAudio, or PipeWire's pulse server.
    Pactl,
    /// ALSA's Master control.
    Amixer,
}

impl Mixer {
    const ALL: [Mixer; 3] = [Mixer::Wpctl, Mixer::Pactl, Mixer::Amixer];

    fn read(self) -> Option<Volume> {
        match self {
            Mixer::Wpctl => parse_wpctl(&run("wpctl", &["get-volume", "@DEFAULT_AUDIO_SINK@"])?),
            Mixer::Pactl => {
                let percent =
                    parse_pactl_volume(&run("pactl", &["get-sink-volume", "@DEFAULT_SINK@"])?)?;
                let muted = parse_pactl_mute(&run("pactl", &["get-sink-mute", "@DEFAULT_SINK@"])?)?;
                Some(Volume { percent, muted })
            }
            Mixer::Amixer => parse_amixer(&run("amixer", &["-M", "get", "Master"])?),
        }
    }

    fn set(self, percent: u8) -> bool {
        match self {
            Mixer::Wpctl => {
                let level = format!("{:.2}", f64::from(percent) / 100.0);
                run("wpctl", &["set-volume", "@DEFAULT_AUDIO_SINK@", &level])
            }
            Mixer::Pactl => run(
                "pactl",
                &["set-sink-volume", "@DEFAULT_SINK@", &format!("{percent}%")],
            ),
            Mixer::Amixer => run(
                "amixer",
                &["-q", "-M", "set", "Master", &format!("{percent}%")],
            ),
        }
        .is_some()
    }

    fn toggle_mute(self) -> bool {
        match self {
            Mixer::Wpctl => run("wpctl", &["set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"]),
            Mixer::Pactl => run("pactl", &["set-sink-mute", "@DEFAULT_SINK@", "toggle"]),
            Mixer::Amixer => run("amixer", &["-q", "set", "Master", "toggle"]),
        }
        .is_some()
    }
}

/// Run a short command and return what it printed, or `None` when it is
/// not installed, fails, or takes over half a second (a sound server that
/// hangs must not freeze the screen).
pub(crate) fn run(program: &str, args: &[&str]) -> Option<String> {
    use std::io::Read;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let deadline = Instant::now() + Duration::from_millis(500);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(2)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    };
    if !status.success() {
        return None;
    }
    let mut out = String::new();
    child.stdout.take()?.read_to_string(&mut out).ok()?;
    Some(out)
}

/// `Volume: 0.40` or `Volume: 0.40 [MUTED]`.
fn parse_wpctl(text: &str) -> Option<Volume> {
    let rest = text.trim().strip_prefix("Volume:")?;
    let level: f64 = rest.split_whitespace().next()?.parse().ok()?;
    Some(Volume {
        percent: (level * 100.0).round().clamp(0.0, 255.0) as u8,
        muted: rest.contains("[MUTED]"),
    })
}

/// `Volume: front-left: 26214 /  40% / -23.88 dB,   front-right: ...`:
/// the first channel's percent.
fn parse_pactl_volume(text: &str) -> Option<u8> {
    text.split('/')
        .find_map(|part| part.trim().strip_suffix('%')?.trim().parse::<u16>().ok())
        .map(|p| p.min(255) as u8)
}

/// `Mute: yes` or `Mute: no`.
fn parse_pactl_mute(text: &str) -> Option<bool> {
    match text.trim().strip_prefix("Mute:")?.trim() {
        "yes" => Some(true),
        "no" => Some(false),
        _ => None,
    }
}

/// amixer's `Front Left: Playback 26 [40%] [-30.00dB] [on]`: the first
/// channel's percent; `[off]` is muted.
fn parse_amixer(text: &str) -> Option<Volume> {
    let line = text
        .lines()
        .find(|l| l.contains("Playback") && l.contains("%]"))?;
    let start = line.find('[')? + 1;
    let percent: u16 = line[start..].split('%').next()?.parse().ok()?;
    Some(Volume {
        percent: percent.min(255) as u8,
        muted: line.contains("[off]"),
    })
}

fn set(slot: &mut Option<Reading>, value: Option<Reading>) -> bool {
    let changed = *slot != value;
    *slot = value;
    changed
}

fn size_reading(format: &str, icon: &str, warn: u8, used: u64, total: u64, path: &str) -> Reading {
    let p = percent(used, total);
    Reading {
        text: fill_icon(format, icon, |name| match name {
            "used" => human_size(used),
            "free" => human_size(total.saturating_sub(used)),
            "total" => human_size(total),
            "percent" => p.to_string(),
            _ => path.to_string(),
        }),
        warn: warn > 0 && p >= warn,
    }
}

fn network_reading(options: &NetworkOptions, nerd: bool) -> Option<Reading> {
    let icon = |glyph| pick_icon(nerd, &options.icon, &options.label, glyph, "NET");
    match read_network(&options.interface) {
        Some(net) => {
            let glyph = if net.kind == "wifi" {
                glyph::WIFI
            } else {
                glyph::WIRED
            };
            Some(Reading {
                text: fill_icon(&options.format, &icon(glyph), |name| match name {
                    "interface" => net.interface.clone(),
                    "ip" => net.ip.clone(),
                    _ => net.kind.into(),
                }),
                warn: false,
            })
        }
        None if options.offline.is_empty() => None,
        None => Some(Reading {
            text: fill_icon(&options.offline, &icon(glyph::OFFLINE), |_| String::new()),
            warn: true,
        }),
    }
}

/// The battery module's text. With termos's own Nerd Font icon the icon
/// shows the charge and charging, so `{status}` is left empty.
fn battery_reading(options: &BatteryOptions, p: u8, status: Charge, nerd: bool) -> Reading {
    let steps = if status == Charge::Charging {
        &glyph::CHARGING
    } else {
        &glyph::BATTERY
    };
    let icon = pick_icon(
        nerd,
        &options.icon,
        &options.label,
        glyph::level(steps, p),
        "BAT",
    );
    let own_glyph = nerd && options.icon.is_empty();
    Reading {
        text: fill_icon(&options.format, &icon, |name| match name {
            "percent" => p.to_string(),
            _ if own_glyph => String::new(),
            _ => status.symbol().into(),
        }),
        warn: options.warn > 0 && p <= options.warn && status == Charge::Discharging,
    }
}

/// The CPU counters from `/proc/stat`: (busy, total) jiffies.
fn read_cpu() -> Option<(u64, u64)> {
    parse_cpu(&std::fs::read_to_string("/proc/stat").ok()?)
}

fn parse_cpu(stat: &str) -> Option<(u64, u64)> {
    let line = stat.lines().find(|l| l.starts_with("cpu "))?;
    // user nice system idle iowait irq softirq steal (guest is in user).
    let fields: Vec<u64> = line
        .split_whitespace()
        .skip(1)
        .take(8)
        .filter_map(|f| f.parse().ok())
        .collect();
    if fields.len() < 4 {
        return None;
    }
    let total: u64 = fields.iter().sum();
    let idle = fields[3] + fields.get(4).copied().unwrap_or(0);
    Some((total - idle, total))
}

const SYS_HWMON: &str = "/sys/class/hwmon";
const SYS_THERMAL: &str = "/sys/class/thermal";

/// A temperature file and what the bar calls it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Sensor {
    /// The `[bar.temp] sensor` it was found for.
    wanted: String,
    /// Its chip or zone name, for `{sensor}`.
    name: String,
    /// The file holding millidegrees Celsius.
    path: std::path::PathBuf,
}

impl Sensor {
    /// Millidegrees Celsius, or `None` when the file no longer answers.
    fn read(&self) -> Option<i64> {
        read_millis(&self.path)
    }
}

fn read_millis(path: &std::path::Path) -> Option<i64> {
    let v: i64 = std::fs::read_to_string(path).ok()?.trim().parse().ok()?;
    // Below -50 or over 200 degrees is a broken sensor, not a reading.
    (-50_000..=200_000).contains(&v).then_some(v)
}

/// hwmon chips that are the CPU itself, best first: Intel, AMD (two
/// drivers), ARM boards, then the ThinkPad's own (its first input is the
/// CPU), then the ACPI zone most laptops have.
const CPU_CHIPS: [&str; 6] = [
    "coretemp",
    "k10temp",
    "zenpower",
    "cpu_thermal",
    "thinkpad",
    "acpitz",
];

/// Thermal zone types for the CPU, best first.
const CPU_ZONES: [&str; 4] = ["x86_pkg_temp", "cpu-thermal", "cpu_thermal", "acpitz"];

/// The CPU's temperature sensor: `wanted` as `[bar.temp] sensor` names
/// it, or with it empty the best of `CPU_CHIPS` under `hwmon`, else of
/// `CPU_ZONES` under `thermal`. Only a sensor that reads is taken.
fn find_sensor(wanted: &str, hwmon: &str, thermal: &str) -> Option<Sensor> {
    use std::path::{Path, PathBuf};
    let text = |p: &Path| {
        std::fs::read_to_string(p)
            .ok()
            .map(|s| s.trim().to_string())
    };
    let dirs = |base: &str| -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = std::fs::read_dir(base)
            .map(|r| r.filter_map(|e| Some(e.ok()?.path())).collect())
            .unwrap_or_default();
        v.sort();
        v
    };
    let sensor = |name: &str, path: PathBuf| {
        read_millis(&path).map(|_| Sensor {
            wanted: wanted.to_string(),
            name: name.to_string(),
            path,
        })
    };
    if wanted.starts_with('/') {
        let path = PathBuf::from(wanted);
        let name = path
            .parent()
            .and_then(|d| text(&d.join("name")).or_else(|| text(&d.join("type"))))
            .unwrap_or_else(|| "temp".into());
        return sensor(&name, path);
    }
    // A chip's inputs, the whole package first: Intel's "Package id 0",
    // AMD's "Tctl" / "Tdie", else the lowest-numbered input.
    let chip_input = |dir: &Path| -> Option<PathBuf> {
        let mut inputs: Vec<(u32, PathBuf)> = std::fs::read_dir(dir)
            .ok()?
            .filter_map(|e| {
                let name = e.ok()?.file_name().into_string().ok()?;
                let n = name.strip_prefix("temp")?.strip_suffix("_input")?;
                Some((n.parse().ok()?, dir.join(&name)))
            })
            .collect();
        inputs.sort();
        let label = |n: u32| text(&dir.join(format!("temp{n}_label"))).unwrap_or_default();
        inputs
            .iter()
            .find(|(n, _)| {
                let l = label(*n);
                l.starts_with("Package id") || l == "Tdie" || l == "Tctl"
            })
            .or_else(|| inputs.iter().find(|(_, p)| read_millis(p).is_some()))
            .map(|(_, p)| p.clone())
    };
    let chips: Vec<(String, PathBuf)> = dirs(hwmon)
        .into_iter()
        .filter_map(|d| Some((text(&d.join("name"))?, d)))
        .collect();
    let zones: Vec<(String, PathBuf)> = dirs(thermal)
        .into_iter()
        .filter(|d| {
            d.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("thermal_zone"))
        })
        .filter_map(|d| Some((text(&d.join("type"))?, d)))
        .collect();
    let from_chip = |name: &str| {
        chips
            .iter()
            .filter(|(n, _)| n == name)
            .find_map(|(n, d)| sensor(n, chip_input(d)?))
    };
    let from_zone = |name: &str| {
        zones
            .iter()
            .filter(|(n, _)| n == name)
            .find_map(|(n, d)| sensor(n, d.join("temp")))
    };
    if !wanted.is_empty() {
        return from_chip(wanted).or_else(|| from_zone(wanted));
    }
    CPU_CHIPS
        .iter()
        .find_map(|c| from_chip(c))
        .or_else(|| CPU_ZONES.iter().find_map(|z| from_zone(z)))
}

/// Memory in use and in total, in bytes, from `/proc/meminfo`.
fn read_memory() -> Option<(u64, u64)> {
    parse_meminfo(&std::fs::read_to_string("/proc/meminfo").ok()?)
}

fn parse_meminfo(text: &str) -> Option<(u64, u64)> {
    let field = |name: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(name)?.strip_prefix(':'))
            .and_then(|v| v.split_whitespace().next()?.parse::<u64>().ok())
            .map(|kb| kb * 1024)
    };
    let total = field("MemTotal")?;
    let available = field("MemAvailable").or_else(|| {
        Some(field("MemFree")? + field("Buffers").unwrap_or(0) + field("Cached").unwrap_or(0))
    })?;
    Some((total.saturating_sub(available), total))
}

/// Space in use and in total on the file system holding `path`, as `df`
/// counts it: blocks only root may use count as neither.
fn read_storage(path: &str) -> Option<(u64, u64)> {
    use std::ffi::CString;
    let path = crate::config::resolve_path(path, None).unwrap_or_else(|| "/".into());
    let c_path = CString::new(path.as_os_str().as_encoded_bytes()).ok()?;
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: a valid C string and a struct of the right type to fill.
    if unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) } != 0 {
        return None;
    }
    let unit = stat.f_frsize as u64;
    let used = (stat.f_blocks as u64).saturating_sub(stat.f_bfree as u64) * unit;
    let avail = stat.f_bavail as u64 * unit;
    Some((used, used + avail))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Net {
    pub interface: String,
    pub ip: String,
    pub kind: &'static str,
}

/// The connection: the interface named, or the one the default route
/// goes through, when it is up. `None` when offline.
pub fn read_network(interface: &str) -> Option<Net> {
    let interface = if interface.is_empty() {
        default_route(&std::fs::read_to_string("/proc/net/route").ok()?)?
    } else {
        let state =
            std::fs::read_to_string(format!("/sys/class/net/{interface}/operstate")).ok()?;
        if state.trim() == "down" {
            return None;
        }
        interface.to_string()
    };
    let ip = ipv4_of(&interface);
    let wireless = std::path::Path::new(&format!("/sys/class/net/{interface}/wireless")).exists();
    Some(Net {
        ip: ip.unwrap_or_else(|| "no address".into()),
        kind: if wireless { "wifi" } else { "wired" },
        interface,
    })
}

/// The interface of the default route in `/proc/net/route`, if one is up.
fn default_route(table: &str) -> Option<String> {
    table.lines().skip(1).find_map(|line| {
        let f: Vec<&str> = line.split_whitespace().collect();
        let up = f
            .get(3)
            .and_then(|flags| u32::from_str_radix(flags, 16).ok())
            .is_some_and(|flags| flags & 1 != 0);
        (f.len() > 3 && f[1] == "00000000" && up).then(|| f[0].to_string())
    })
}

/// The first IPv4 address of an interface.
fn ipv4_of(interface: &str) -> Option<String> {
    let mut addrs: *mut libc::ifaddrs = std::ptr::null_mut();
    // SAFETY: getifaddrs fills in a list that freeifaddrs frees below; it
    // is only read in between.
    if unsafe { libc::getifaddrs(&mut addrs) } != 0 {
        return None;
    }
    let mut found = None;
    let mut cur = addrs;
    while !cur.is_null() {
        let ifa = unsafe { &*cur };
        cur = ifa.ifa_next;
        if ifa.ifa_addr.is_null() || ifa.ifa_name.is_null() {
            continue;
        }
        let name = unsafe { std::ffi::CStr::from_ptr(ifa.ifa_name) };
        if name.to_bytes() != interface.as_bytes()
            || i32::from(unsafe { (*ifa.ifa_addr).sa_family }) != libc::AF_INET
        {
            continue;
        }
        let sin = unsafe { &*(ifa.ifa_addr as *const libc::sockaddr_in) };
        let ip = std::net::Ipv4Addr::from(u32::from_be(sin.sin_addr.s_addr));
        found = Some(ip.to_string());
        break;
    }
    unsafe { libc::freeifaddrs(addrs) };
    found
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Charge {
    Charging,
    Discharging,
    /// Full, or plugged in and not charging.
    Idle,
}

impl Charge {
    fn symbol(self) -> &'static str {
        match self {
            Charge::Charging => "+",
            Charge::Discharging => "-",
            Charge::Idle => "",
        }
    }
}

/// The battery's charge in percent and whether it charges: the one named,
/// else all the system's batteries together (a ThinkPad may have two).
/// `None` without a battery.
pub fn read_battery(name: &str) -> Option<(u8, Charge)> {
    let base = std::path::Path::new("/sys/class/power_supply");
    let read = |dir: &std::path::Path, file: &str| {
        std::fs::read_to_string(dir.join(file))
            .ok()
            .map(|s| s.trim().to_string())
    };
    let dirs: Vec<_> = if name.is_empty() {
        let mut dirs: Vec<_> = std::fs::read_dir(base)
            .ok()?
            .filter_map(|e| Some(e.ok()?.path()))
            .filter(|d| {
                read(d, "type").as_deref() == Some("Battery")
                    // A wireless mouse's battery is "Device"; leave it out.
                    && read(d, "scope").as_deref() != Some("Device")
            })
            .collect();
        dirs.sort();
        dirs
    } else {
        vec![base.join(name)]
    };
    let mut now = 0u64;
    let mut full = 0u64;
    let mut capacities = Vec::new();
    let mut charge = Charge::Idle;
    for dir in &dirs {
        let num = |file: &str| read(dir, file).and_then(|s| s.parse::<u64>().ok());
        let Some(capacity) = num("capacity") else {
            continue;
        };
        capacities.push(capacity);
        match (
            num("energy_now").or(num("charge_now")),
            num("energy_full").or(num("charge_full")),
        ) {
            (Some(n), Some(f)) if f > 0 => {
                now += n;
                full += f;
            }
            _ => {}
        }
        match read(dir, "status").as_deref() {
            Some("Charging") => charge = Charge::Charging,
            Some("Discharging") if charge != Charge::Charging => charge = Charge::Discharging,
            _ => {}
        }
    }
    if capacities.is_empty() {
        return None;
    }
    let p = if full > 0 && capacities.len() > 1 {
        percent(now, full)
    } else {
        (capacities.iter().sum::<u64>() / capacities.len() as u64).min(100) as u8
    };
    Some((p, charge))
}

/// Whether a charger is plugged in: the `Mains` supplies in
/// `/sys/class/power_supply` (`AC`, `ADP1` ...), online when any one is.
/// `None` on a machine that lists none, such as a desktop or a VM.
pub fn read_ac() -> Option<bool> {
    let base = std::path::Path::new("/sys/class/power_supply");
    let mut found = None;
    for dir in std::fs::read_dir(base)
        .ok()?
        .filter_map(|e| Some(e.ok()?.path()))
    {
        let read = |file: &str| {
            std::fs::read_to_string(dir.join(file))
                .ok()
                .map(|s| s.trim().to_string())
        };
        if read("type").as_deref() != Some("Mains") {
            continue;
        }
        let online = read("online").as_deref() == Some("1");
        found = Some(found.unwrap_or(false) || online);
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn templates() {
        assert!(check_template("CPU {percent}%", &["percent"]).is_ok());
        assert!(check_template("{{x}} {percent}", &["percent"]).is_ok());
        let err = check_template("CPU {pct}", &["percent"]).unwrap_err();
        assert!(err.contains("{pct}") && err.contains("{percent}"), "{err}");
        assert!(check_template("CPU {percent", &["percent"]).is_err());
        assert!(check_template("CPU }", &["percent"]).is_err());
        assert_eq!(fill("{{{a}}} {b}!", |n| n.to_uppercase()), "{A} B!");
    }

    #[test]
    fn sizes() {
        assert_eq!(human_size(512), "512B");
        assert_eq!(human_size(512 * 1024 * 1024), "512M");
        assert_eq!(human_size(3_328_599_654), "3.1G");
        assert_eq!(human_size(16 * 1024 * 1024 * 1024), "16G");
        assert_eq!(human_size(2_000_000_000_000), "1.8T");
    }

    #[test]
    fn proc_files() {
        let stat = "cpu  100 0 50 800 50 0 0 0 0 0\ncpu0 1 2 3 4\n";
        assert_eq!(parse_cpu(stat), Some((150, 1000)));
        let mem = "MemTotal:       16000 kB\nMemFree:  1000 kB\nMemAvailable:   12000 kB\n";
        assert_eq!(parse_meminfo(mem), Some((4000 * 1024, 16000 * 1024)));
        let route = "Iface\tDestination\tGateway\tFlags\n\
                     wlp3s0\t0000A8C0\t00000000\t0001\n\
                     wlp3s0\t00000000\t0100A8C0\t0003\n";
        assert_eq!(default_route(route).as_deref(), Some("wlp3s0"));
        assert_eq!(default_route("Iface\tDestination\tGateway\tFlags\n"), None);
    }

    #[test]
    fn temperature_sensors() {
        use std::fs;
        let root = std::env::temp_dir().join(format!("termos-temp-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let hwmon = root.join("hwmon");
        let thermal = root.join("thermal");
        let write = |p: std::path::PathBuf, s: &str| {
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, s).unwrap();
        };
        let (h, t) = (hwmon.to_str().unwrap(), thermal.to_str().unwrap());
        // Nothing there: no sensor.
        assert_eq!(find_sensor("", h, t), None);
        // Only an ACPI zone.
        write(thermal.join("thermal_zone0/type"), "acpitz\n");
        write(thermal.join("thermal_zone0/temp"), "48000\n");
        write(thermal.join("cooling_device0/type"), "Processor\n");
        let s = find_sensor("", h, t).unwrap();
        assert_eq!((s.name.as_str(), s.read()), ("acpitz", Some(48000)));
        // The ThinkPad chip beats the zone, coretemp beats both, and its
        // package input beats the first core.
        write(hwmon.join("hwmon0/name"), "thinkpad\n");
        write(hwmon.join("hwmon0/temp1_input"), "50000\n");
        write(hwmon.join("hwmon3/name"), "coretemp\n");
        write(hwmon.join("hwmon3/temp2_input"), "51000\n");
        write(hwmon.join("hwmon3/temp2_label"), "Core 0\n");
        write(hwmon.join("hwmon3/temp1_input"), "-");
        write(hwmon.join("hwmon3/temp10_input"), "55000\n");
        write(hwmon.join("hwmon3/temp10_label"), "Package id 0\n");
        let s = find_sensor("", h, t).unwrap();
        assert_eq!((s.name.as_str(), s.read()), ("coretemp", Some(55000)));
        // Named ones, a chip, a zone and a path.
        assert_eq!(find_sensor("thinkpad", h, t).unwrap().read(), Some(50000));
        assert_eq!(find_sensor("acpitz", h, t).unwrap().read(), Some(48000));
        let path = hwmon.join("hwmon3/temp2_input");
        let s = find_sensor(path.to_str().unwrap(), h, t).unwrap();
        assert_eq!((s.name.as_str(), s.read()), ("coretemp", Some(51000)));
        assert_eq!(find_sensor("nvme", h, t), None);
        // The reading and its warning.
        let mut status = Status {
            temp_sensor: Some(s),
            ..Status::default()
        };
        let mut options = TempOptions {
            sensor: path.to_str().unwrap().into(),
            ..TempOptions::default()
        };
        let r = status.read_temp(&options, false).unwrap();
        assert_eq!((r.text.as_str(), r.warn), ("TEMP 51°C", false));
        options.warn = 51;
        options.fahrenheit = true;
        options.format = "{sensor} {temp}F".into();
        let r = status.read_temp(&options, false).unwrap();
        assert_eq!((r.text.as_str(), r.warn), ("coretemp 124F", true));
        // A sensor that goes away takes the module off the bar.
        fs::remove_file(&path).unwrap();
        assert_eq!(status.read_temp(&options, false), None);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn volume_outputs() {
        let v = |percent, muted| Some(Volume { percent, muted });
        assert_eq!(parse_wpctl("Volume: 0.40\n"), v(40, false));
        assert_eq!(parse_wpctl("Volume: 1.25 [MUTED]\n"), v(125, true));
        assert_eq!(parse_wpctl("Could not connect\n"), None);
        let pactl = "Volume: front-left: 26214 /  40% / -23.88 dB,   \
                     front-right: 26214 /  40% / -23.88 dB\n        balance 0.00\n";
        assert_eq!(parse_pactl_volume(pactl), Some(40));
        assert_eq!(parse_pactl_mute("Mute: yes\n"), Some(true));
        assert_eq!(parse_pactl_mute("Mute: no\n"), Some(false));
        let amixer = "Simple mixer control 'Master',0\n  Capabilities: pvolume pswitch\n  \
                      Playback channels: Front Left - Front Right\n  Limits: Playback 0 - 65536\n  \
                      Mono:\n  Front Left: Playback 26214 [40%] [on]\n  \
                      Front Right: Playback 26214 [40%] [on]\n";
        assert_eq!(parse_amixer(amixer), v(40, false));
        assert_eq!(
            parse_amixer("  Mono: Playback 10 [7%] [-30.00dB] [off]\n"),
            v(7, true)
        );
        let options = VolumeOptions::default();
        assert_eq!(
            volume_reading(
                &options,
                Volume {
                    percent: 40,
                    muted: false
                },
                false
            )
            .text,
            "VOL 40%"
        );
        let muted = volume_reading(
            &options,
            Volume {
                percent: 40,
                muted: true,
            },
            false,
        );
        assert_eq!((muted.text.as_str(), muted.warn), ("VOL muted", true));
    }

    #[test]
    fn icons_or_text_labels() {
        // Text labels read as before icons came.
        let v = |percent, muted| Volume { percent, muted };
        let options = VolumeOptions::default();
        assert_eq!(
            volume_reading(&options, v(40, false), false).text,
            "VOL 40%"
        );
        assert_eq!(
            volume_reading(&options, v(40, false), true).text,
            "\u{f0580} 40%"
        );
        assert_eq!(
            volume_reading(&options, v(90, false), true).text,
            "\u{f057e} 90%"
        );
        assert_eq!(
            volume_reading(&options, v(40, true), true).text,
            "\u{f0581} muted"
        );
        // The config's own icon and label win.
        let options = VolumeOptions {
            icon: "♪".into(),
            label: "Sound".into(),
            ..VolumeOptions::default()
        };
        assert_eq!(volume_reading(&options, v(5, false), true).text, "♪ 5%");
        assert_eq!(
            volume_reading(&options, v(5, false), false).text,
            "Sound 5%"
        );
        // termos's battery icon shows charging, so {status} goes.
        let b = BatteryOptions::default();
        assert_eq!(
            battery_reading(&b, 55, Charge::Charging, false).text,
            "BAT 55%+"
        );
        assert_eq!(
            battery_reading(&b, 50, Charge::Charging, true).text,
            "\u{f089d} 50%"
        );
        assert_eq!(
            battery_reading(&b, 100, Charge::Idle, true).text,
            "\u{f0079} 100%"
        );
        assert_eq!(
            battery_reading(&b, 2, Charge::Discharging, true).text,
            "\u{f008e} 2%"
        );
        let b = BatteryOptions {
            icon: "B".into(),
            ..b
        };
        assert_eq!(
            battery_reading(&b, 55, Charge::Charging, true).text,
            "B 55%+"
        );
        // An empty icon takes its space along.
        assert_eq!(fill_icon("{icon} {x}", "", |_| "1".into()), "1");
        assert_eq!(fill_icon("{x} {icon}", "", |_| "1".into()), "1");
        assert_eq!(fill_icon("{icon}{x}", "", |_| "1".into()), "1");
        assert_eq!(fill_icon("{icon} {x}", "A", |_| "1".into()), "A 1");
        // The layout module: no text label, an icon per layout.
        use crate::layout::Arrange;
        let l = LayoutOptions::default();
        assert_eq!(l.text(Arrange::Grid, "grid", false), "grid");
        assert_eq!(l.text(Arrange::Grid, "grid", true), "\u{f0570} grid");
        assert_eq!(glyph::level(&glyph::BATTERY, 0), glyph::BATTERY[0]);
        assert_eq!(glyph::level(&glyph::BATTERY, 100), glyph::BATTERY[10]);
        assert_eq!(glyph::level(&glyph::BATTERY, 200), glyph::BATTERY[10]);
        assert_eq!(glyph::level(&glyph::VOLUME, 0), glyph::VOLUME[0]);
    }

    #[test]
    fn icons_are_worked_out_per_terminal() {
        let yes = || true;
        let no = || false;
        // auto: a terminal on this machine with a Nerd Font installed.
        assert!(resolve_icons(Icons::Auto, None, false, false, yes));
        assert!(!resolve_icons(Icons::Auto, None, false, false, no));
        assert!(!resolve_icons(Icons::Auto, None, true, false, yes));
        assert!(!resolve_icons(Icons::Auto, None, false, true, yes));
        // The config's choice, and TERMOS_ICONS over it.
        assert!(resolve_icons(Icons::Nerd, None, true, true, no));
        assert!(!resolve_icons(Icons::Text, None, false, false, yes));
        assert!(!resolve_icons(Icons::Nerd, Some("text"), false, false, yes));
        assert!(resolve_icons(Icons::Text, Some("nerd"), true, false, no));
        assert!(has_nerd_font(
            "DejaVu Sans\nJetBrainsMono Nerd Font,JetBrainsMono NF\n"
        ));
        assert!(has_nerd_font("Symbols Nerd Font Mono\n"));
        assert!(!has_nerd_font("DejaVu Sans Mono\nNoto Color Emoji\n"));
    }

    #[test]
    fn commands_time_out() {
        assert_eq!(run("sh", &["-c", "echo hi"]).as_deref(), Some("hi\n"));
        assert_eq!(run("sh", &["-c", "exit 1"]), None);
        assert_eq!(run("termos-no-such-program", &[]), None);
        let start = std::time::Instant::now();
        assert_eq!(run("sleep", &["5"]), None);
        assert!(start.elapsed() < std::time::Duration::from_secs(2));
    }

    #[test]
    fn config_checks() {
        let mut bar = BarConfig::default();
        assert!(bar.check().is_ok());
        bar.left.push(Module::Clock);
        let err = bar.check().unwrap_err().to_string();
        assert!(err.contains("`clock` is listed twice"), "{err}");
        let mut bar = BarConfig {
            interval: 0,
            ..BarConfig::default()
        };
        assert!(bar.check().is_err());
        bar.interval = 1;
        bar.battery.warn = 101;
        assert!(bar.check().is_err());
        bar.battery.warn = 15;
        bar.temp.warn = 151;
        assert!(bar.check().is_err());
        bar.temp.warn = 85;
        bar.volume.step = 0;
        assert!(bar.check().is_err());
        bar.volume.step = 5;
        bar.brightness.step = 0;
        assert!(bar.check().is_err());
        bar.brightness.step = 5;
        bar.brightness.min = 101;
        assert!(bar.check().is_err());
        bar.brightness.min = 1;
        bar.brightness.device = "../etc".into();
        assert!(bar.check().is_err());
        bar.brightness.device = "intel_backlight".into();
        assert!(bar.check().is_ok());
    }

    #[test]
    fn brightness_config() {
        let bar: BarConfig = toml::from_str("right = [\"backlight\"]\n").unwrap();
        assert_eq!(bar.right, vec![Module::Brightness]);
        let bad: Result<BarConfig, _> = toml::from_str("[brightness]\nformat = \"{level}\"\n");
        assert!(bad.is_err());
        let ok: BarConfig =
            toml::from_str("[brightness]\nformat = \"{device} {percent}%\"\n").unwrap();
        assert_eq!(ok.brightness.format, "{device} {percent}%");
    }

    #[test]
    fn readings_follow_the_lists() {
        let mut bar = BarConfig {
            left: vec![Module::Workspaces],
            center: vec![],
            right: vec![Module::Clock],
            ..BarConfig::default()
        };
        bar.clock.format = "x".into();
        let mut status = Status::default();
        status.reset(&bar);
        assert_eq!(status.get(Module::Clock).unwrap().text, "x");
        assert!(status.get(Module::Ram).is_none());
        assert!(!status.tick(&bar));
        bar.show = false;
        assert!(status.tick(&bar));
        assert!(status.get(Module::Clock).is_none());
    }
}
