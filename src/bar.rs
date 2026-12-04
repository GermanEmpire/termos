//! The top bar's modules: what `[bar]` in the config says goes where, and
//! the readings behind the system modules (CPU, RAM, storage, network,
//! battery), taken from `/proc`, `/sys` and `statvfs` on Linux, and the
//! sound volume, from whichever of `wpctl` (PipeWire), `pactl`
//! (PulseAudio) and `amixer` (ALSA) works.
//!
//! `[bar]` lists modules under `left`, `center` and `right`; each list is
//! drawn left to right in the order written, and a module in no list is
//! off. Each module has its own table (`[bar.clock]`, `[bar.cpu]` ...)
//! for its options, such as its text with `{placeholders}`.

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
    Clock,
    Cpu,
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
}

impl Module {
    pub const ALL: [Module; 9] = [
        Module::Workspaces,
        Module::Mode,
        Module::Clock,
        Module::Cpu,
        Module::Ram,
        Module::Storage,
        Module::Network,
        Module::Battery,
        Module::Volume,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Module::Workspaces => "workspaces",
            Module::Mode => "mode",
            Module::Clock => "clock",
            Module::Cpu => "cpu",
            Module::Ram => "ram",
            Module::Storage => "storage",
            Module::Network => "network",
            Module::Battery => "battery",
            Module::Volume => "volume",
        }
    }

    /// Whether the module reads the system, every `interval` seconds.
    pub fn is_system(self) -> bool {
        matches!(
            self,
            Module::Cpu
                | Module::Ram
                | Module::Storage
                | Module::Network
                | Module::Battery
                | Module::Volume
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
    pub clock: ClockOptions,
    pub cpu: CpuOptions,
    pub ram: RamOptions,
    pub storage: StorageOptions,
    pub network: NetworkOptions,
    pub battery: BatteryOptions,
    pub volume: VolumeOptions,
}

impl Default for BarConfig {
    fn default() -> Self {
        Self {
            show: true,
            left: vec![Module::Workspaces],
            center: vec![Module::Mode],
            right: vec![
                Module::Cpu,
                Module::Ram,
                Module::Storage,
                Module::Network,
                Module::Battery,
                Module::Volume,
                Module::Clock,
            ],
            separator: String::new(),
            interval: 2,
            clock: ClockOptions::default(),
            cpu: CpuOptions::default(),
            ram: RamOptions::default(),
            storage: StorageOptions::default(),
            network: NetworkOptions::default(),
            battery: BatteryOptions::default(),
            volume: VolumeOptions::default(),
        }
    }
}

/// `[bar.clock]`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ClockOptions {
    /// How the clock reads, in strftime style (`%H:%M`).
    #[serde(deserialize_with = "clock_format")]
    pub format: String,
}

/// The clock's format when the config does not set one.
pub const DEFAULT_CLOCK_FORMAT: &str = "%a %d %b  %H:%M";

impl Default for ClockOptions {
    fn default() -> Self {
        Self {
            format: DEFAULT_CLOCK_FORMAT.into(),
        }
    }
}

impl ClockOptions {
    /// The clock's text for `now`, in the configured format.
    pub fn text<Tz: chrono::TimeZone>(&self, now: &chrono::DateTime<Tz>) -> String
    where
        Tz::Offset: fmt::Display,
    {
        use fmt::Write;
        let mut out = String::new();
        // The format was checked when the config was read; an error here
        // just leaves the clock blank.
        let _ = write!(out, "{}", now.format(&self.format));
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
            check_template(&text, &[$($name),+]).map_err(de::Error::custom)?;
            Ok(text)
        }
    };
}

format_field!(cpu_format, "percent");
format_field!(size_format, "used", "free", "total", "percent");
format_field!(storage_format, "used", "free", "total", "percent", "path");
format_field!(network_format, "interface", "ip", "kind");
format_field!(battery_format, "percent", "status");
format_field!(volume_format, "percent");

/// `[bar.cpu]`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CpuOptions {
    /// `{percent}`: how busy all cores are together.
    #[serde(deserialize_with = "cpu_format")]
    pub format: String,
    /// From this percent up the module takes the `bar_warning` colour; 0
    /// never.
    pub warn: u8,
}

impl Default for CpuOptions {
    fn default() -> Self {
        Self {
            format: "CPU {percent}%".into(),
            warn: 90,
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
    pub warn: u8,
}

impl Default for RamOptions {
    fn default() -> Self {
        Self {
            format: "RAM {used}/{total}".into(),
            warn: 90,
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
    pub warn: u8,
}

impl Default for StorageOptions {
    fn default() -> Self {
        Self {
            path: "/".into(),
            format: "DISK {used}/{total}".into(),
            warn: 90,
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
    /// What the module says with no connection, in the `bar_warning`
    /// colour. Empty hides the module then.
    pub offline: String,
}

impl Default for NetworkOptions {
    fn default() -> Self {
        Self {
            interface: String::new(),
            format: "NET {ip}".into(),
            offline: "NET offline".into(),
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
    /// At or below this percent, while not charging, the module takes the
    /// `bar_warning` colour; 0 never.
    pub warn: u8,
}

impl Default for BatteryOptions {
    fn default() -> Self {
        Self {
            name: String::new(),
            format: "BAT {percent}%{status}".into(),
            warn: 15,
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
    /// The text while the output is muted, in the `volume_muted` colour;
    /// `{percent}` works here too.
    #[serde(deserialize_with = "volume_format")]
    pub muted: String,
    /// Percent per press of `volume_up` / `volume_down`.
    pub step: u8,
    /// `volume_up` stops here, in percent (over 100 amplifies).
    pub max: u8,
}

impl Default for VolumeOptions {
    fn default() -> Self {
        Self {
            format: "VOL {percent}%".into(),
            muted: "VOL muted".into(),
            step: 5,
            max: 100,
        }
    }
}

impl BarConfig {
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
    pub ram: Option<Reading>,
    pub storage: Option<Reading>,
    pub network: Option<Reading>,
    pub battery: Option<Reading>,
    pub volume: Option<Reading>,
    /// The sound tool that answered last; tried first next time.
    mixer: Option<Mixer>,
    /// The CPU counters at the last reading: (busy, total).
    cpu_last: Option<(u64, u64)>,
    /// Seconds since the system modules were last read.
    since: u64,
}

impl Status {
    /// The reading for a time-dependent module.
    pub fn get(&self, module: Module) -> Option<&Reading> {
        match module {
            Module::Clock => self.clock.as_ref(),
            Module::Cpu => self.cpu.as_ref(),
            Module::Ram => self.ram.as_ref(),
            Module::Storage => self.storage.as_ref(),
            Module::Network => self.network.as_ref(),
            Module::Battery => self.battery.as_ref(),
            Module::Volume => self.volume.as_ref(),
            Module::Workspaces | Module::Mode => None,
        }
    }

    /// Forget every reading and read everything the bar shows now, such
    /// as after a config reload.
    pub fn reset(&mut self, config: &BarConfig) {
        let cpu_last = self.cpu_last;
        let mixer = self.mixer;
        *self = Status {
            cpu_last,
            mixer,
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
                text: config.clock.text(&chrono::Local::now()),
                warn: false,
            }),
        );
        if !system {
            return changed;
        }
        self.since = 0;
        let cpu = if on(Module::Cpu) {
            let now = read_cpu();
            let reading = now.map(|(busy, total)| {
                let (b0, t0) = self.cpu_last.unwrap_or((0, 0));
                let p = if total > t0 {
                    percent(busy.saturating_sub(b0), total - t0)
                } else {
                    percent(busy, total)
                };
                Reading {
                    text: fill(&config.cpu.format, |_| p.to_string()),
                    warn: config.cpu.warn > 0 && p >= config.cpu.warn,
                }
            });
            self.cpu_last = now;
            reading
        } else {
            None
        };
        changed |= set(&mut self.cpu, cpu);
        let ram = on(Module::Ram)
            .then(read_memory)
            .flatten()
            .map(|(used, total)| {
                size_reading(&config.ram.format, config.ram.warn, used, total, "")
            });
        changed |= set(&mut self.ram, ram);
        let storage = on(Module::Storage)
            .then(|| read_storage(&config.storage.path))
            .flatten()
            .map(|(used, total)| {
                size_reading(
                    &config.storage.format,
                    config.storage.warn,
                    used,
                    total,
                    &config.storage.path,
                )
            });
        changed |= set(&mut self.storage, storage);
        let network = on(Module::Network)
            .then(|| network_reading(&config.network))
            .flatten();
        changed |= set(&mut self.network, network);
        let battery = on(Module::Battery)
            .then(|| read_battery(&config.battery.name))
            .flatten()
            .map(|(p, status)| Reading {
                text: fill(&config.battery.format, |name| match name {
                    "percent" => p.to_string(),
                    _ => status.symbol().into(),
                }),
                warn: config.battery.warn > 0
                    && p <= config.battery.warn
                    && status == Charge::Discharging,
            });
        changed |= set(&mut self.battery, battery);
        changed |= self.read_volume(config);
        changed
    }

    /// Read the volume now, such as right after a volume key. True when
    /// its text changed.
    pub fn read_volume(&mut self, config: &BarConfig) -> bool {
        let volume = if config.show && config.has(Module::Volume) {
            self.volume_now().map(|v| volume_reading(&config.volume, v))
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

fn volume_reading(options: &VolumeOptions, v: Volume) -> Reading {
    let format = if v.muted {
        &options.muted
    } else {
        &options.format
    };
    Reading {
        text: fill(format, |_| v.percent.to_string()),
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
fn run(program: &str, args: &[&str]) -> Option<String> {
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

fn size_reading(format: &str, warn: u8, used: u64, total: u64, path: &str) -> Reading {
    let p = percent(used, total);
    Reading {
        text: fill(format, |name| match name {
            "used" => human_size(used),
            "free" => human_size(total.saturating_sub(used)),
            "total" => human_size(total),
            "percent" => p.to_string(),
            _ => path.to_string(),
        }),
        warn: warn > 0 && p >= warn,
    }
}

fn network_reading(options: &NetworkOptions) -> Option<Reading> {
    match read_network(&options.interface) {
        Some(net) => Some(Reading {
            text: fill(&options.format, |name| match name {
                "interface" => net.interface.clone(),
                "ip" => net.ip.clone(),
                _ => net.kind.into(),
            }),
            warn: false,
        }),
        None if options.offline.is_empty() => None,
        None => Some(Reading {
            text: options.offline.clone(),
            warn: true,
        }),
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
                }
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
        );
        assert_eq!((muted.text.as_str(), muted.warn), ("VOL muted", true));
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
        bar.volume.step = 0;
        assert!(bar.check().is_err());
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
