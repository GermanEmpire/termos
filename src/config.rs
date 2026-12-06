//! The config file: `$XDG_CONFIG_HOME/termos/config.toml`, else
//! `~/.config/termos/config.toml`. It sets the colours of termos's own
//! chrome (frames, titles, the shortcut bar) and every key binding,
//! including the prefix key.
//!
//! Every setting is optional: a missing table or key keeps the default.
//! When the file is missing, termos writes the commented defaults there
//! and uses them. A file that does not parse, an unknown setting, a key or
//! colour termos cannot read, or one key bound to two things is an error
//! that names the file, the line and what is wrong, before termos touches
//! the screen.

use std::fmt;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::style::{Color, Modifier, Style};
use serde::Deserialize;
use serde::de::{self, Deserializer, MapAccess, SeqAccess, Visitor};

use crate::bar::{BarConfig, VolumeChange};
use crate::color::{self, ColorDepth};
use crate::input::Command;
use crate::layout::Dir;
use crate::menu::MenuKind;
use crate::menu::help::Help;
use crate::menu::launcher::Launcher;
use crate::menu::power::Power;
use crate::menu::settings::SettingsMenu;
use crate::menu::windows::Windows;

/// The example config, which is also exactly the defaults.
pub const EXAMPLE: &str = include_str!("../config.example.toml");

#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub session: Session,
    pub desktop: Desktop,
    /// `[layout]`: how workspaces lay out their tiled windows.
    pub layout: crate::layout::LayoutConfig,
    /// `[console]`: the font on a bare Linux TTY.
    pub console: crate::console::ConsoleConfig,
    /// `[graphical]`: the session on the graphical login screen.
    pub graphical: crate::graphical::GraphicalConfig,
    /// The bar along the top and its modules.
    pub bar: BarConfig,
    /// `[notifications]`: popups for battery, network, volume, config.
    pub notifications: crate::notify::NotifyConfig,
    /// `[mouse]`: clicks, drags and the wheel.
    pub mouse: crate::mouse::MouseConfig,
    /// `[idle]`: the display off and suspend when nobody uses termos.
    pub idle: crate::idle::IdleConfig,
    /// `[scrollback]`: history length and the Shift-PageUp keys.
    pub scrollback: crate::copy::ScrollbackConfig,
    /// `[clipboard]`: copy and paste.
    pub clipboard: crate::copy::ClipboardConfig,
    pub keys: Keymap,
    /// `[colors]` as written: a scheme name and the entries set on top.
    #[serde(rename = "colors")]
    pub color_settings: ThemePatch,
    /// The colours in force: defaults, scheme, then `[colors]`. Filled in
    /// by `parse` and `load`.
    #[serde(skip)]
    pub colors: Theme,
    pub launcher: Launcher,
    pub power: Power,
    pub windows: Windows,
    pub help: Help,
    /// `[settings]`: the settings menu's size and colours.
    pub settings: SettingsMenu,
}

/// How termos runs as your session (the login shell or the TTY service).
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Session {
    /// The shell new windows run. Empty: `$SHELL`, unless that is termos
    /// itself (termos as the login shell), then bash or sh.
    pub shell: String,
}

/// The empty desktop and the shortcut bar.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Desktop {
    /// A text file whose contents are drawn centred on the empty desktop.
    /// Relative to the config file's directory; `~/` means the home
    /// directory.
    pub wallpaper: String,
    /// Show the shortcut bar along the bottom of the screen.
    pub bottom_bar: bool,
    /// The corners of window frames, menus and popups.
    pub corners: Corners,
}

/// Rounded or square frame corners. Rounded falls back to square where
/// the host can't show them (the Linux console's fonts lack `╭╮╰╯`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Corners {
    #[default]
    Rounded,
    Square,
}

impl Default for Desktop {
    fn default() -> Self {
        Self {
            wallpaper: "wallpaper.txt".into(),
            bottom_bar: true,
            corners: Corners::Rounded,
        }
    }
}

/// A path from the config: `~/` is the home directory, and a relative path
/// starts at the config file's directory. `None` for an empty path.
pub fn resolve_path(name: &str, config_dir: Option<&Path>) -> Option<PathBuf> {
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    if let Some(rest) = name.strip_prefix("~/") {
        let home = std::env::var_os("HOME").filter(|h| !h.is_empty())?;
        return Some(PathBuf::from(home).join(rest));
    }
    let path = Path::new(name);
    if path.is_absolute() {
        Some(path.to_path_buf())
    } else {
        Some(config_dir?.join(path))
    }
}

/// The built-in wallpaper: the termos logo, shown without a wallpaper
/// file when the screen is big enough for it.
pub const DEFAULT_WALLPAPER: &str = include_str!("../assets/wallpaper.txt");

/// The built-in wallpaper on a screen too small for the logo.
pub const DEFAULT_WALLPAPER_SMALL: &str = "termos";

/// What the empty desktop shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wallpaper {
    /// The built-in logo (or plain `termos` when it does not fit), with
    /// the version under it.
    Builtin,
    /// The lines of the user's wallpaper file, drawn as they are.
    Custom(Vec<String>),
}

impl Desktop {
    /// Where the wallpaper file is. `config_dir` is the config file's
    /// directory, for a relative path.
    pub fn wallpaper_path(&self, config_dir: Option<&Path>) -> Option<PathBuf> {
        resolve_path(&self.wallpaper, config_dir)
    }

    /// The wallpaper: the file's lines, or the built-in one when there is
    /// no file. A file that is there but cannot be read is an error.
    pub fn load_wallpaper(&self, config_dir: Option<&Path>) -> Result<Wallpaper> {
        let Some(path) = self.wallpaper_path(config_dir) else {
            return Ok(Wallpaper::Builtin);
        };
        match std::fs::read(&path) {
            Ok(bytes) => Ok(Wallpaper::Custom(wallpaper_lines(
                &String::from_utf8_lossy(&bytes),
            ))),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Wallpaper::Builtin),
            Err(err) => {
                Err(err).with_context(|| format!("reading the wallpaper {}", path.display()))
            }
        }
    }
}

/// Split wallpaper text into lines: tabs become spaces (to the next
/// multiple of 8), control characters go, and blank lines at the top and
/// bottom are dropped so the picture itself is centred.
pub fn wallpaper_lines(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = text
        .lines()
        .map(|line| {
            let mut out = String::new();
            let mut col = 0;
            for c in line.chars() {
                if c == '\t' {
                    let n = 8 - col % 8;
                    out.extend(std::iter::repeat_n(' ', n));
                    col += n;
                } else if !c.is_control() {
                    out.push(c);
                    col += 1;
                }
            }
            out.trim_end().to_string()
        })
        .collect();
    while lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    let first = lines
        .iter()
        .position(|l| !l.is_empty())
        .unwrap_or(lines.len());
    lines.drain(..first);
    lines
}

impl Config {
    /// Where the config file lives: `$XDG_CONFIG_HOME/termos/config.toml`,
    /// else `$HOME/.config/termos/config.toml`. `None` without either.
    pub fn default_path() -> Option<PathBuf> {
        let var = |name| std::env::var_os(name).filter(|v| !v.is_empty());
        let base = var("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            // The spec says to ignore a relative XDG_CONFIG_HOME.
            .filter(|p| p.is_absolute())
            .or_else(|| var("HOME").map(|home| PathBuf::from(home).join(".config")))?;
        Some(base.join("termos").join("config.toml"))
    }

    /// The settings with no config file: like `default()`, with the
    /// colours of the default scheme.
    pub fn defaults() -> Self {
        let mut config = Self::default();
        if let Ok(theme) = resolve_theme(&config.color_settings, None) {
            config.colors = theme;
        }
        config
    }

    /// Load the config from `path`, or from the default path when `None`.
    /// A missing file at the default path gives the defaults; a missing
    /// file that was asked for by name is an error.
    pub fn load(path: Option<&Path>) -> Result<Self> {
        let (path, required) = match path {
            Some(p) => (p.to_path_buf(), true),
            None => match Self::default_path() {
                Some(p) => (p, false),
                None => return Ok(Self::defaults()),
            },
        };
        let dir = path.parent().map(Path::to_path_buf);
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound && !required => {
                // First run: write the commented defaults there, so there is
                // a file to edit. A read-only home just means no file.
                let _ = write_default(&path);
                if let Some(dir) = &dir {
                    let _ = write_default_schemes(dir);
                }
                return Ok(Self::defaults());
            }
            Err(err) => {
                return Err(err).with_context(|| format!("reading {}", path.display()));
            }
        };
        if let (false, Some(dir)) = (required, &dir) {
            // Configs from before colour schemes get the scheme files too.
            let _ = write_default_schemes(dir);
        }
        let mut config = Self::parse_settings(&text)
            .with_context(|| format!("in the config file {}", path.display()))?;
        config.colors = resolve_theme(&config.color_settings, dir.as_deref())
            .with_context(|| format!("in the config file {}", path.display()))?;
        Ok(config)
    }

    /// Read a config's text, with the built-in colour schemes only.
    #[cfg(test)]
    pub fn parse(text: &str) -> Result<Self> {
        let mut config = Self::parse_settings(text)?;
        config.colors = resolve_theme(&config.color_settings, None)?;
        Ok(config)
    }

    /// Check that a config's text loads, colour scheme included, as it
    /// would from a file in `dir`.
    pub fn check_text(text: &str, dir: Option<&Path>) -> Result<()> {
        let config = Self::parse_settings(text)?;
        resolve_theme(&config.color_settings, dir)?;
        Ok(())
    }

    /// Read a config's text, leaving `colors` at the defaults.
    fn parse_settings(text: &str) -> Result<Self> {
        let mut config: Self = toml::from_str(text).map_err(|err| {
            let mut msg = err.to_string().trim_end().to_string();
            // Configs from before 0.1.0 set the top bar under [desktop].
            let moved = [
                "top_bar",
                "workspaces",
                "mode_indicator",
                "clock",
                "clock_format",
            ];
            if moved
                .iter()
                .any(|key| msg.contains(&format!("unknown field `{key}`, expected")))
                && msg.contains("`wallpaper`")
            {
                msg.push_str(
                    " (the top bar has its own [bar] table since termos 0.1.0: \
                     see `termos --default-config`)",
                );
            }
            anyhow::anyhow!("{msg}")
        })?;
        config.keys.check()?;
        config.console.check()?;
        config.layout.check()?;
        config.bar.check()?;
        config.bar.upgrade_old_formats();
        config.notifications.check()?;
        config.mouse.check()?;
        config.idle.check()?;
        config.scrollback.check()?;
        config.launcher.check()?;
        config.power.check()?;
        Ok(config)
    }
}

/// An error in one line, for the shortcut bar: the TOML message with
/// its line, without the file excerpt.
pub fn one_line(err: &anyhow::Error) -> String {
    let text = err.root_cause().to_string();
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let what = lines.last().map_or("", |l| l.trim());
    match lines.first().and_then(|l| l.split(" at ").nth(1)) {
        Some(at) if lines.len() > 1 && at.starts_with("line") => format!("{at}: {what}"),
        _ => what.to_string(),
    }
}

/// Write the example config to `path`, creating its directory. Never
/// replaces a file that is already there.
pub fn write_default(path: &Path) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    file.write_all(EXAMPLE.as_bytes())
}

// ---------------------------------------------------------------------------
// Keys

/// One key, maybe with modifiers, as written in the config: `x`, `Enter`,
/// `Ctrl-a`, `Alt-Left`, `Shift-Tab`, `F5`, `Space`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Key {
    code: KeyCode,
    mods: KeyModifiers,
}

impl Key {
    pub const fn new(code: KeyCode, mods: KeyModifiers) -> Self {
        Self { code, mods }
    }

    const fn plain(c: char) -> Self {
        Self::new(KeyCode::Char(c), KeyModifiers::NONE)
    }

    const fn named(code: KeyCode) -> Self {
        Self::new(code, KeyModifiers::NONE)
    }

    /// The key as a key event, to encode it for an app.
    pub fn event(&self) -> KeyEvent {
        KeyEvent::new(self.code, self.mods)
    }

    /// Whether a key press is this key. A character's case already says
    /// whether Shift was held, so Shift is ignored for characters (and for
    /// Shift-Tab); with Ctrl, case does not matter, as on a real terminal.
    pub fn matches(&self, event: &KeyEvent) -> bool {
        normalize(self.code, self.mods) == normalize(event.code, event.modifiers)
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let mut rest = text.trim();
        if rest.is_empty() {
            return Err("an empty key name".into());
        }
        let mut mods = KeyModifiers::NONE;
        // Modifiers come first, each followed by `-` or `+`. What is left
        // is the key, which may itself be `-` or `+`.
        loop {
            let last = rest.char_indices().last().map_or(0, |(i, _)| i);
            let Some(sep) = rest[..last].find(['-', '+']) else {
                break;
            };
            let m = match rest[..sep].to_ascii_lowercase().as_str() {
                "ctrl" | "control" | "c" => KeyModifiers::CONTROL,
                "alt" | "meta" | "m" => KeyModifiers::ALT,
                "shift" | "s" => KeyModifiers::SHIFT,
                other => {
                    return Err(format!(
                        "unknown modifier `{other}` in `{text}` (use Ctrl, Alt or Shift)"
                    ));
                }
            };
            mods |= m;
            rest = &rest[sep + 1..];
        }

        let mut chars = rest.chars();
        let code = match (chars.next(), chars.next()) {
            (Some(c), None) => {
                let c = if mods.contains(KeyModifiers::SHIFT) {
                    c.to_uppercase().next().unwrap_or(c)
                } else {
                    c
                };
                KeyCode::Char(c)
            }
            _ => match rest.to_ascii_lowercase().as_str() {
                "enter" | "return" | "ret" | "cr" => KeyCode::Enter,
                "tab" if mods.contains(KeyModifiers::SHIFT) => KeyCode::BackTab,
                "tab" => KeyCode::Tab,
                "backtab" => {
                    mods |= KeyModifiers::SHIFT;
                    KeyCode::BackTab
                }
                "esc" | "escape" => KeyCode::Esc,
                "space" | "spc" => KeyCode::Char(' '),
                "backspace" | "bs" => KeyCode::Backspace,
                "delete" | "del" => KeyCode::Delete,
                "insert" | "ins" => KeyCode::Insert,
                "home" => KeyCode::Home,
                "end" => KeyCode::End,
                "pageup" | "pgup" => KeyCode::PageUp,
                "pagedown" | "pgdn" | "pgdown" => KeyCode::PageDown,
                "up" => KeyCode::Up,
                "down" => KeyCode::Down,
                "left" => KeyCode::Left,
                "right" => KeyCode::Right,
                "minus" => KeyCode::Char('-'),
                "plus" => KeyCode::Char('+'),
                name => match name.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()) {
                    Some(n @ 1..=12) => KeyCode::F(n),
                    _ => {
                        return Err(format!(
                            "unknown key `{rest}` in `{text}` (try a single character, \
                             Enter, Tab, Esc, Space, Backspace, Up/Down/Left/Right, \
                             Home, End, PageUp, PageDown, Insert, Delete or F1-F12)"
                        ));
                    }
                },
            },
        };
        let key = Self::new(code, mods);
        // Ctrl only goes with the characters a terminal has a control code for.
        if mods.contains(KeyModifiers::CONTROL)
            && let KeyCode::Char(c) = code
            && !matches!(c.to_ascii_lowercase(), 'a'..='z' | '@' | ' ' | '[' | '\\' | ']' | '^' | '_' | '/' | '?' | '2'..='8')
        {
            return Err(format!("`{text}`: terminals cannot send Ctrl with `{c}`"));
        }
        Ok(key)
    }
}

fn normalize(code: KeyCode, mods: KeyModifiers) -> (KeyCode, KeyModifiers) {
    match code {
        KeyCode::Char(c) if mods.contains(KeyModifiers::CONTROL) => (
            KeyCode::Char(c.to_ascii_lowercase()),
            mods - KeyModifiers::SHIFT,
        ),
        KeyCode::Char(_) | KeyCode::BackTab => (code, mods - KeyModifiers::SHIFT),
        _ => (code, mods),
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.mods.contains(KeyModifiers::CONTROL) {
            f.write_str("Ctrl-")?;
        }
        if self.mods.contains(KeyModifiers::ALT) {
            f.write_str("Alt-")?;
        }
        let shift_shown = !matches!(self.code, KeyCode::Char(_));
        if shift_shown && self.mods.contains(KeyModifiers::SHIFT) {
            f.write_str("Shift-")?;
        }
        match self.code {
            KeyCode::Char(' ') => f.write_str("Space"),
            KeyCode::Char(c) => write!(f, "{c}"),
            KeyCode::BackTab => f.write_str("Tab"),
            KeyCode::F(n) => write!(f, "F{n}"),
            KeyCode::PageUp => f.write_str("PageUp"),
            KeyCode::PageDown => f.write_str("PageDown"),
            other => write!(f, "{other:?}"),
        }
    }
}

impl<'de> Deserialize<'de> for Key {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let text = String::deserialize(d)?;
        Key::parse(&text).map_err(de::Error::custom)
    }
}

/// Deserialize one key or a list of keys.
fn one_or_many<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Key>, D::Error> {
    struct Keys;
    impl<'de> Visitor<'de> for Keys {
        type Value = Vec<Key>;
        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
            f.write_str(r#"a key such as "x" or "Ctrl-a", or a list of keys such as ["h", "Left"]"#)
        }
        fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
            Ok(vec![Key::parse(v).map_err(E::custom)?])
        }
        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
            let mut keys = Vec::new();
            while let Some(key) = seq.next_element::<Key>()? {
                keys.push(key);
            }
            Ok(keys)
        }
    }
    d.deserialize_any(Keys)
}

/// The prefix key and the keys that follow it. Each command takes one key
/// or a list; an empty list unbinds it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Keymap {
    pub prefix: Key,
    /// The prefix turns toggle mode on and off, instead of taking one key.
    pub prefix_toggles: bool,
    #[serde(deserialize_with = "one_or_many")]
    pub send_prefix: Vec<Key>,
    #[serde(deserialize_with = "one_or_many")]
    pub new_window: Vec<Key>,
    #[serde(deserialize_with = "one_or_many")]
    pub close: Vec<Key>,
    #[serde(deserialize_with = "one_or_many")]
    pub focus_left: Vec<Key>,
    #[serde(deserialize_with = "one_or_many")]
    pub focus_down: Vec<Key>,
    #[serde(deserialize_with = "one_or_many")]
    pub focus_up: Vec<Key>,
    #[serde(deserialize_with = "one_or_many")]
    pub focus_right: Vec<Key>,
    #[serde(deserialize_with = "one_or_many")]
    pub focus_next: Vec<Key>,
    #[serde(deserialize_with = "one_or_many")]
    pub focus_prev: Vec<Key>,
    #[serde(deserialize_with = "one_or_many")]
    pub toggle_split: Vec<Key>,
    #[serde(deserialize_with = "one_or_many")]
    pub next_layout: Vec<Key>,
    #[serde(deserialize_with = "one_or_many")]
    pub prev_layout: Vec<Key>,
    #[serde(deserialize_with = "one_or_many")]
    pub more_masters: Vec<Key>,
    #[serde(deserialize_with = "one_or_many")]
    pub fewer_masters: Vec<Key>,
    #[serde(deserialize_with = "one_or_many")]
    pub move_left: Vec<Key>,
    #[serde(deserialize_with = "one_or_many")]
    pub move_down: Vec<Key>,
    #[serde(deserialize_with = "one_or_many")]
    pub move_up: Vec<Key>,
    #[serde(deserialize_with = "one_or_many")]
    pub move_right: Vec<Key>,
    #[serde(deserialize_with = "one_or_many")]
    pub resize: Vec<Key>,
    #[serde(deserialize_with = "one_or_many")]
    pub zoom: Vec<Key>,
    #[serde(deserialize_with = "one_or_many")]
    pub toggle_floating: Vec<Key>,
    /// One key per workspace: the first switches to workspace 1, and so on.
    #[serde(deserialize_with = "one_or_many")]
    pub workspaces: Vec<Key>,
    #[serde(deserialize_with = "one_or_many")]
    pub send_to_workspace: Vec<Key>,
    #[serde(deserialize_with = "one_or_many")]
    pub command_mode: Vec<Key>,
    #[serde(deserialize_with = "one_or_many")]
    pub launcher: Vec<Key>,
    #[serde(deserialize_with = "one_or_many")]
    pub power: Vec<Key>,
    #[serde(deserialize_with = "one_or_many")]
    pub windows: Vec<Key>,
    #[serde(deserialize_with = "one_or_many")]
    pub help: Vec<Key>,
    #[serde(deserialize_with = "one_or_many")]
    pub settings: Vec<Key>,
    /// Your own shortcuts: a key that opens an app or runs a command.
    pub custom: Vec<CustomKey>,
    #[serde(deserialize_with = "one_or_many")]
    pub copy_mode: Vec<Key>,
    #[serde(deserialize_with = "one_or_many")]
    pub paste: Vec<Key>,
    #[serde(deserialize_with = "one_or_many")]
    pub redraw: Vec<Key>,
    #[serde(deserialize_with = "one_or_many")]
    pub reload_config: Vec<Key>,
    #[serde(deserialize_with = "one_or_many")]
    pub volume_up: Vec<Key>,
    #[serde(deserialize_with = "one_or_many")]
    pub volume_down: Vec<Key>,
    #[serde(deserialize_with = "one_or_many")]
    pub volume_mute: Vec<Key>,
    #[serde(deserialize_with = "one_or_many")]
    pub brightness_up: Vec<Key>,
    #[serde(deserialize_with = "one_or_many")]
    pub brightness_down: Vec<Key>,
    #[serde(deserialize_with = "one_or_many")]
    pub quit: Vec<Key>,
}

/// How a custom shortcut runs its command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CustomAction {
    /// In a new tiled window.
    #[default]
    Window,
    /// In a new floating window.
    Float,
    /// In the background, with no window.
    Run,
}

impl CustomAction {
    pub const ALL: [CustomAction; 3] =
        [CustomAction::Window, CustomAction::Float, CustomAction::Run];

    pub fn name(self) -> &'static str {
        match self {
            CustomAction::Window => "window",
            CustomAction::Float => "float",
            CustomAction::Run => "run",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            CustomAction::Window => "in a new window",
            CustomAction::Float => "in a new floating window",
            CustomAction::Run => "in the background, no window",
        }
    }
}

/// One custom shortcut under `[keys] custom`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CustomKey {
    pub key: Key,
    /// The program and its arguments; empty opens the shell (not with
    /// `run`).
    #[serde(default, deserialize_with = "crate::menu::common::argv")]
    pub command: Vec<String>,
    #[serde(default)]
    pub action: CustomAction,
    /// What the help menu calls it; the command when empty.
    #[serde(default)]
    pub name: String,
}

impl CustomKey {
    /// What it is called in menus.
    pub fn label(&self) -> String {
        if !self.name.trim().is_empty() {
            self.name.clone()
        } else if self.command.is_empty() {
            "a new shell".into()
        } else {
            self.command.join(" ")
        }
    }
}

/// The most workspaces there are.
pub const MAX_WORKSPACES: usize = 9;

impl Default for Keymap {
    fn default() -> Self {
        use KeyCode::*;
        let c = Key::plain;
        let k = Key::named;
        Self {
            prefix: Key::new(Char('a'), KeyModifiers::CONTROL),
            prefix_toggles: true,
            send_prefix: vec![c('a')],
            new_window: vec![k(Enter), c('c')],
            close: vec![c('q')],
            focus_left: vec![c('h'), k(Left)],
            focus_down: vec![c('j'), k(Down)],
            focus_up: vec![c('k'), k(Up)],
            focus_right: vec![c('l'), k(Right)],
            focus_next: vec![c('o'), k(Tab)],
            focus_prev: vec![Key::new(BackTab, KeyModifiers::SHIFT)],
            toggle_split: vec![c('v')],
            next_layout: vec![c('e')],
            prev_layout: vec![c('E')],
            more_masters: vec![c('.')],
            fewer_masters: vec![c(',')],
            move_left: vec![c('H'), Key::new(Left, KeyModifiers::SHIFT)],
            move_down: vec![c('J'), Key::new(Down, KeyModifiers::SHIFT)],
            move_up: vec![c('K'), Key::new(Up, KeyModifiers::SHIFT)],
            move_right: vec![c('L'), Key::new(Right, KeyModifiers::SHIFT)],
            resize: vec![c('r')],
            zoom: vec![c('z')],
            toggle_floating: vec![c('f')],
            workspaces: ('1'..='9').map(c).collect(),
            send_to_workspace: vec![c('m')],
            command_mode: vec![c('t')],
            launcher: vec![c(' '), c('d')],
            power: vec![c('p')],
            windows: vec![c('w')],
            help: vec![c('?')],
            settings: vec![c('s')],
            custom: Vec::new(),
            copy_mode: vec![c('['), k(PageUp)],
            paste: vec![c(']')],
            redraw: vec![Key::new(Char('l'), KeyModifiers::CONTROL)],
            reload_config: vec![Key::plain('R')],
            volume_up: vec![c('+'), c('=')],
            volume_down: vec![c('-')],
            volume_mute: vec![c('M')],
            brightness_up: vec![c('>')],
            brightness_down: vec![c('<')],
            quit: vec![c('Q')],
        }
    }
}

/// What a key after the prefix can be bound to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Binding {
    Command(Command),
    SendPrefix,
    /// Start resize mode: direction keys resize until another key.
    ResizeMode,
    /// Wait for a workspace key, and send the focused window there.
    SendToWorkspace,
    /// Turn command (toggle) mode on, or off.
    CommandMode,
}

/// The termos commands a top bar click can run, by their `[keys]` name,
/// plus `next_workspace` and `prev_workspace`.
pub fn click_commands() -> Vec<(&'static str, Command)> {
    let mut out: Vec<(&'static str, Command)> = Keymap::default()
        .bindings()
        .into_iter()
        .filter_map(|(name, binding, _)| match binding {
            Binding::Command(cmd) if name != "workspaces" && name != "custom" => Some((name, cmd)),
            _ => None,
        })
        .collect();
    out.push(("next_workspace", Command::WorkspaceStep { next: true }));
    out.push(("prev_workspace", Command::WorkspaceStep { next: false }));
    out
}

/// The termos command a click names.
pub fn click_command(name: &str) -> Option<Command> {
    click_commands()
        .into_iter()
        .find(|(n, _)| *n == name)
        .map(|(_, cmd)| cmd)
}

impl Keymap {
    /// Every binding after the prefix, with its name in the config file.
    pub fn bindings(&self) -> Vec<(&'static str, Binding, &[Key])> {
        use Command as C;
        let cmd = Binding::Command;
        let mut out: Vec<(&'static str, Binding, &[Key])> = vec![
            ("new_window", cmd(C::NewWindow), &self.new_window),
            ("close", cmd(C::Close), &self.close),
            ("focus_left", cmd(C::Focus(Dir::Left)), &self.focus_left),
            ("focus_down", cmd(C::Focus(Dir::Down)), &self.focus_down),
            ("focus_up", cmd(C::Focus(Dir::Up)), &self.focus_up),
            ("focus_right", cmd(C::Focus(Dir::Right)), &self.focus_right),
            (
                "focus_next",
                cmd(C::FocusCycle { forward: true }),
                &self.focus_next,
            ),
            (
                "focus_prev",
                cmd(C::FocusCycle { forward: false }),
                &self.focus_prev,
            ),
            ("toggle_split", cmd(C::ToggleSplit), &self.toggle_split),
            (
                "next_layout",
                cmd(C::Layout { forward: true }),
                &self.next_layout,
            ),
            (
                "prev_layout",
                cmd(C::Layout { forward: false }),
                &self.prev_layout,
            ),
            (
                "more_masters",
                cmd(C::Masters { more: true }),
                &self.more_masters,
            ),
            (
                "fewer_masters",
                cmd(C::Masters { more: false }),
                &self.fewer_masters,
            ),
            ("move_left", cmd(C::Move(Dir::Left)), &self.move_left),
            ("move_down", cmd(C::Move(Dir::Down)), &self.move_down),
            ("move_up", cmd(C::Move(Dir::Up)), &self.move_up),
            ("move_right", cmd(C::Move(Dir::Right)), &self.move_right),
            ("resize", Binding::ResizeMode, &self.resize),
            ("zoom", cmd(C::Zoom), &self.zoom),
            (
                "toggle_floating",
                cmd(C::ToggleFloating),
                &self.toggle_floating,
            ),
            (
                "send_to_workspace",
                Binding::SendToWorkspace,
                &self.send_to_workspace,
            ),
            ("command_mode", Binding::CommandMode, &self.command_mode),
            (
                "launcher",
                cmd(C::OpenMenu(MenuKind::Launcher)),
                &self.launcher,
            ),
            ("power", cmd(C::OpenMenu(MenuKind::Power)), &self.power),
            (
                "windows",
                cmd(C::OpenMenu(MenuKind::Windows)),
                &self.windows,
            ),
            ("help", cmd(C::OpenMenu(MenuKind::Help)), &self.help),
            (
                "settings",
                cmd(C::OpenMenu(MenuKind::Settings)),
                &self.settings,
            ),
            ("copy_mode", cmd(C::CopyMode), &self.copy_mode),
            ("paste", cmd(C::Paste), &self.paste),
            ("redraw", cmd(C::Redraw), &self.redraw),
            ("reload_config", cmd(C::ReloadConfig), &self.reload_config),
            (
                "volume_up",
                cmd(C::Volume(VolumeChange::Up)),
                &self.volume_up,
            ),
            (
                "volume_down",
                cmd(C::Volume(VolumeChange::Down)),
                &self.volume_down,
            ),
            (
                "volume_mute",
                cmd(C::Volume(VolumeChange::Mute)),
                &self.volume_mute,
            ),
            (
                "brightness_up",
                cmd(C::Brightness { up: true }),
                &self.brightness_up,
            ),
            (
                "brightness_down",
                cmd(C::Brightness { up: false }),
                &self.brightness_down,
            ),
            ("quit", cmd(C::Quit), &self.quit),
            ("send_prefix", Binding::SendPrefix, &self.send_prefix),
        ];
        for (i, key) in self.workspaces.iter().enumerate() {
            out.push((
                "workspaces",
                cmd(C::Workspace(i as u8 + 1)),
                std::slice::from_ref(key),
            ));
        }
        for (i, custom) in self.custom.iter().enumerate() {
            out.push((
                "custom",
                cmd(C::Custom(i as u16)),
                std::slice::from_ref(&custom.key),
            ));
        }
        out
    }

    /// Which workspace (1 to 9) a key picks, if it is a workspace key.
    pub fn workspace(&self, event: &KeyEvent) -> Option<u8> {
        self.workspaces
            .iter()
            .position(|k| k.matches(event))
            .map(|i| i as u8 + 1)
    }

    /// Which direction a key names, by the focus keys (used in resize mode).
    pub fn direction(&self, event: &KeyEvent) -> Option<Dir> {
        [
            (Dir::Left, &self.focus_left),
            (Dir::Down, &self.focus_down),
            (Dir::Up, &self.focus_up),
            (Dir::Right, &self.focus_right),
        ]
        .into_iter()
        .find(|(_, keys)| keys.iter().any(|k| k.matches(event)))
        .map(|(dir, _)| dir)
    }

    /// What a key pressed after the prefix is bound to.
    pub fn lookup(&self, event: &KeyEvent) -> Option<Binding> {
        self.bindings()
            .into_iter()
            .find(|(_, _, keys)| keys.iter().any(|k| k.matches(event)))
            .map(|(_, binding, _)| binding)
    }

    /// No key may do two things. The prefix pressed twice always sends the
    /// prefix, so it cannot be a command key.
    fn check(&self) -> Result<()> {
        for (i, custom) in self.custom.iter().enumerate() {
            if custom.action == CustomAction::Run && custom.command.is_empty() {
                bail!(
                    "[keys] custom: shortcut {} (`{}`) runs nothing: give it a command",
                    i + 1,
                    custom.key
                );
            }
        }
        if self.workspaces.len() > MAX_WORKSPACES {
            bail!(
                "[keys] workspaces: {} keys, but there are only {MAX_WORKSPACES} workspaces",
                self.workspaces.len()
            );
        }
        let mut seen: Vec<(&Key, &str, Binding)> = Vec::new();
        for (name, binding, keys) in self.bindings() {
            for key in keys {
                let event = key.event();
                if self.prefix.matches(&event) {
                    bail!(
                        "[keys] {name}: `{key}` is the prefix key; pressing the prefix \
                         twice already sends it to the app"
                    );
                }
                if let Some((_, other, b)) = seen.iter().find(|(k, _, _)| k.matches(&event)) {
                    if *b == binding {
                        continue;
                    }
                    if *other == name {
                        bail!("[keys] {name}: `{key}` is listed twice");
                    }
                    bail!("[keys]: `{key}` is bound to both {other} and {name}");
                }
                seen.push((key, name, binding));
            }
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Colours

/// Lists every colour entry once, and builds from that list the theme
/// (every entry set), the patch read from a scheme file or `[colors]`
/// (each entry optional), and the code that walks over them.
macro_rules! theme_entries {
    ($($name:ident),* $(,)?) => {
        /// Colours and text styles for termos's own chrome. Each entry is a
        /// colour name (the text colour) or a table with `fg`, `bg`, `bold`,
        /// `reverse`. What an entry leaves out is not set, so the colour
        /// underneath shows (the terminal's default, or the bar's colour for
        /// the bar's keys).
        #[derive(Debug, Clone, PartialEq)]
        pub struct Theme {
            $(pub $name: Style,)*
            /// `[console]`: what the 16 base colours look like on a
            /// bare Linux console.
            pub console: color::ConsoleColors,
        }

        /// Colour entries as a colour scheme file or `[colors]` writes
        /// them: each one optional, so a file sets only what it names.
        #[derive(Debug, Clone, PartialEq, Default, Deserialize)]
        #[serde(default, deny_unknown_fields)]
        pub struct ThemePatch {
            /// Only under `[colors]`: the colour scheme to start from.
            pub scheme: Option<String>,
            $(
                #[serde(deserialize_with = "opt_style")]
                pub $name: Option<Style>,
            )*
            /// `[console]` in a scheme file, `[colors.console]` in the
            /// config.
            pub console: ConsolePatch,
        }

        impl ThemePatch {
            /// Put every entry this sets into `theme`.
            pub fn apply_to(&self, theme: &mut Theme) {
                $(
                    if let Some(style) = self.$name {
                        theme.$name = style;
                    }
                )*
                self.console.apply_to(&mut theme.console);
            }
        }

        impl Theme {
            fn styles_mut(&mut self) -> Vec<&mut Style> {
                vec![$(&mut self.$name),*]
            }
        }
    };
}

theme_entries!(
    border,
    border_focused,
    title,
    title_focused,
    badge,
    bar,
    bar_key,
    bar_armed,
    top_bar,
    workspace_empty,
    workspace_occupied,
    workspace_active,
    mode,
    layout,
    clock,
    cpu,
    temp,
    ram,
    storage,
    network,
    battery,
    volume,
    volume_muted,
    brightness,
    bar_warning,
    wallpaper,
    menu,
    menu_border,
    menu_title,
    menu_selected,
    menu_detail,
    menu_error,
    menu_icon,
    notification,
    notification_border,
    notification_title,
    notification_warning,
    notification_bar,
    selection,
    search_match,
);

fn opt_style<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Style>, D::Error> {
    style(d).map(Some)
}

impl Default for Theme {
    fn default() -> Self {
        let bold = Modifier::BOLD;
        Self {
            border: Style::new().fg(Color::DarkGray),
            border_focused: Style::new().fg(Color::Cyan).add_modifier(bold),
            title: Style::new(),
            title_focused: Style::new().add_modifier(Modifier::REVERSED | bold),
            badge: Style::new().fg(Color::Yellow).add_modifier(bold),
            bar: Style::new().fg(Color::White).bg(Color::Blue),
            bar_key: Style::new().fg(Color::Yellow).add_modifier(bold),
            bar_armed: Style::new()
                .fg(Color::Black)
                .bg(Color::Yellow)
                .add_modifier(bold),
            top_bar: Style::new().fg(Color::White).bg(Color::Blue),
            workspace_empty: Style::new().fg(Color::Black),
            workspace_occupied: Style::new().fg(Color::Yellow).add_modifier(bold),
            workspace_active: Style::new()
                .fg(Color::Black)
                .bg(Color::Cyan)
                .add_modifier(bold),
            mode: Style::new()
                .fg(Color::Black)
                .bg(Color::Yellow)
                .add_modifier(bold),
            layout: Style::new().add_modifier(bold),
            clock: Style::new().add_modifier(bold),
            cpu: Style::new(),
            temp: Style::new(),
            ram: Style::new(),
            storage: Style::new(),
            network: Style::new(),
            battery: Style::new(),
            volume: Style::new(),
            volume_muted: Style::new().fg(Color::Black),
            brightness: Style::new(),
            bar_warning: Style::new()
                .fg(Color::White)
                .bg(Color::Red)
                .add_modifier(bold),
            wallpaper: Style::new().fg(Color::Reset),
            menu: Style::new(),
            menu_border: Style::new().fg(Color::Cyan).add_modifier(bold),
            menu_title: Style::new()
                .fg(Color::Black)
                .bg(Color::Cyan)
                .add_modifier(bold),
            menu_selected: Style::new()
                .fg(Color::Black)
                .bg(Color::Cyan)
                .add_modifier(bold),
            menu_detail: Style::new().fg(Color::DarkGray),
            menu_error: Style::new().fg(Color::Red).add_modifier(bold),
            menu_icon: Style::new(),
            notification: Style::new(),
            notification_border: Style::new().fg(Color::Cyan).add_modifier(bold),
            notification_title: Style::new()
                .fg(Color::Black)
                .bg(Color::Cyan)
                .add_modifier(bold),
            notification_warning: Style::new()
                .fg(Color::White)
                .bg(Color::Red)
                .add_modifier(bold),
            notification_bar: Style::new().fg(Color::Cyan),
            selection: Style::new().add_modifier(Modifier::REVERSED),
            search_match: Style::new().fg(Color::Black).bg(Color::Yellow),
            console: color::ConsoleColors::default(),
        }
    }
}

/// The console colours as a scheme file's `[console]` or the config's
/// `[colors.console]` writes them: each entry optional.
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ConsolePatch {
    /// `false`: leave the console's colours alone.
    pub enable: Option<bool>,
    #[serde(deserialize_with = "opt_color")]
    pub black: Option<Color>,
    #[serde(deserialize_with = "opt_color")]
    pub red: Option<Color>,
    #[serde(deserialize_with = "opt_color")]
    pub green: Option<Color>,
    #[serde(deserialize_with = "opt_color")]
    pub yellow: Option<Color>,
    #[serde(deserialize_with = "opt_color")]
    pub blue: Option<Color>,
    #[serde(deserialize_with = "opt_color")]
    pub magenta: Option<Color>,
    #[serde(deserialize_with = "opt_color")]
    pub cyan: Option<Color>,
    #[serde(deserialize_with = "opt_color")]
    pub white: Option<Color>,
    #[serde(deserialize_with = "opt_color")]
    pub bright_black: Option<Color>,
    #[serde(deserialize_with = "opt_color")]
    pub bright_red: Option<Color>,
    #[serde(deserialize_with = "opt_color")]
    pub bright_green: Option<Color>,
    #[serde(deserialize_with = "opt_color")]
    pub bright_yellow: Option<Color>,
    #[serde(deserialize_with = "opt_color")]
    pub bright_blue: Option<Color>,
    #[serde(deserialize_with = "opt_color")]
    pub bright_magenta: Option<Color>,
    #[serde(deserialize_with = "opt_color")]
    pub bright_cyan: Option<Color>,
    #[serde(deserialize_with = "opt_color")]
    pub bright_white: Option<Color>,
}

/// The base colours' names, in palette order (0-15), as `[console]`
/// writes them.
pub const CONSOLE_ENTRIES: [&str; 16] = [
    "black",
    "red",
    "green",
    "yellow",
    "blue",
    "magenta",
    "cyan",
    "white",
    "bright_black",
    "bright_red",
    "bright_green",
    "bright_yellow",
    "bright_blue",
    "bright_magenta",
    "bright_cyan",
    "bright_white",
];

impl ConsolePatch {
    /// The 16 colours, in order.
    fn ansi(&self) -> [Option<Color>; 16] {
        [
            self.black,
            self.red,
            self.green,
            self.yellow,
            self.blue,
            self.magenta,
            self.cyan,
            self.white,
            self.bright_black,
            self.bright_red,
            self.bright_green,
            self.bright_yellow,
            self.bright_blue,
            self.bright_magenta,
            self.bright_cyan,
            self.bright_white,
        ]
    }

    /// Put every entry this sets into `colors`.
    pub fn apply_to(&self, colors: &mut color::ConsoleColors) {
        if let Some(on) = self.enable {
            colors.enable = on;
        }
        for (to, from) in colors.ansi.iter_mut().zip(self.ansi()) {
            if from.is_some() {
                *to = from;
            }
        }
    }
}

fn opt_color<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Color>, D::Error> {
    ColorValue::deserialize(d).map(|ColorValue(c)| Some(c))
}

impl Theme {
    /// Fit every colour to what the host terminal can show.
    /// On the Linux console bold is no heavier font: it draws the text
    /// in the bright colour slot instead (black turns dark gray, gray turns
    /// white). With a scheme's own console colours that puts grey text on
    /// a light bar, so termos's chrome drops bold there. Apps keep theirs.
    pub fn for_console(mut self, on_vt: bool) -> Self {
        if on_vt {
            for style in self.styles_mut() {
                style.add_modifier.remove(Modifier::BOLD);
            }
        }
        self
    }

    /// The console colours stay as written: the console takes RGB.
    pub fn fit(mut self, depth: ColorDepth) -> Self {
        for style in self.styles_mut() {
            style.fg = style.fg.map(|c| color::fit(c, depth));
            style.bg = style.bg.map(|c| color::fit(c, depth));
        }
        self
    }
}

// ---------------------------------------------------------------------------
// Colour schemes

/// The colour schemes that come with termos, as `(name, file)`. termos
/// writes them to `colors/` next to the config on first run, and uses
/// these copies when there is no file of that name.
pub const BUILTIN_SCHEMES: &[(&str, &str)] = &[
    ("classic", include_str!("../colors/classic.toml")),
    ("magenta", include_str!("../colors/magenta.toml")),
    ("blue", include_str!("../colors/blue.toml")),
    ("gray", include_str!("../colors/gray.toml")),
    ("onedark", include_str!("../colors/onedark.toml")),
    ("nord", include_str!("../colors/nord.toml")),
    ("gruvbox", include_str!("../colors/gruvbox.toml")),
    ("dracula", include_str!("../colors/dracula.toml")),
    ("catppuccin", include_str!("../colors/catppuccin.toml")),
    ("tokyonight", include_str!("../colors/tokyonight.toml")),
];

/// Schemes older termos versions came with, as `(name, start of the
/// file's first line, scheme to use instead)`. termos moves its own
/// copies of them out of `colors/` (to `colors/old/`), so the names
/// red, green ... get the current schemes, and a config that still
/// names one gets the scheme it was replaced by.
const RETIRED_SCHEMES: &[(&str, &str, &str)] = &[
    (
        "default",
        "# termos colour scheme \"default\": cyan and yellow",
        DEFAULT_SCHEME,
    ),
    (
        "black-white",
        "# termos colour scheme \"black-white\": no colour",
        "classic",
    ),
    (
        "purple",
        "# termos colour scheme \"purple\": violet bars",
        "magenta",
    ),
    (
        "green",
        "# termos colour scheme \"green\": green bars",
        DEFAULT_SCHEME,
    ),
    (
        "blue",
        "# termos colour scheme \"blue\": deep blue bars",
        "blue",
    ),
    (
        "red",
        "# termos colour scheme \"red\": dark red bars",
        DEFAULT_SCHEME,
    ),
    (
        "orange",
        "# termos colour scheme \"orange\": rust bars",
        DEFAULT_SCHEME,
    ),
    (
        "yellow",
        "# termos colour scheme \"yellow\": gold bars",
        DEFAULT_SCHEME,
    ),
    ("cyan", "# termos colour scheme \"cyan\": teal bars", "nord"),
    // The single-colour schemes of 0.3.3 to 0.3.4.
    (
        "red",
        "# termos colour scheme \"red\": red frames",
        DEFAULT_SCHEME,
    ),
    (
        "green",
        "# termos colour scheme \"green\": green frames",
        DEFAULT_SCHEME,
    ),
    (
        "yellow",
        "# termos colour scheme \"yellow\": yellow frames",
        DEFAULT_SCHEME,
    ),
    (
        "cyan",
        "# termos colour scheme \"cyan\": cyan frames",
        "nord",
    ),
];

/// The scheme `[colors]` starts from when it names none.
pub const DEFAULT_SCHEME: &str = "blue";

/// Where the scheme files live: `colors/` in the config's directory.
pub fn schemes_dir(config_dir: &Path) -> PathBuf {
    config_dir.join("colors")
}

/// Read one scheme file's text into its colour entries.
pub fn parse_scheme(text: &str) -> Result<ThemePatch> {
    let patch: ThemePatch =
        toml::from_str(text).map_err(|err| anyhow::anyhow!("{}", err.to_string().trim_end()))?;
    if patch.scheme.is_some() {
        bail!("`scheme` goes under [colors] in config.toml, not in a scheme file");
    }
    Ok(patch)
}

/// The theme for `[colors]`: the defaults, then the scheme it names
/// (`colors/<name>.toml` next to the config, else a built-in scheme of
/// that name), then the entries `[colors]` sets itself.
pub fn resolve_theme(colors: &ThemePatch, config_dir: Option<&Path>) -> Result<Theme> {
    let name = colors
        .scheme
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .unwrap_or(DEFAULT_SCHEME);
    if name.contains(['/', '\\']) || name.starts_with('.') {
        bail!("[colors] scheme: `{name}` is not a scheme name (use the file name without .toml)");
    }
    let file = config_dir.map(|dir| schemes_dir(dir).join(format!("{name}.toml")));
    let text = match file.as_deref().map(std::fs::read_to_string) {
        Some(Ok(text)) => Some(text),
        Some(Err(err)) if err.kind() != std::io::ErrorKind::NotFound => {
            let path = file.as_deref().unwrap_or(Path::new(""));
            return Err(err).with_context(|| format!("reading {}", path.display()));
        }
        _ => None,
    };
    let scheme = match text {
        Some(text) => {
            let path = file.as_deref().unwrap_or(Path::new(""));
            let mut patch = parse_scheme(&text)
                .with_context(|| format!("in the colour scheme file {}", path.display()))?;
            // Copies written by termos before 0.3.5 have no console
            // colours: they get those of the built-in scheme of that name.
            if patch.console == ConsolePatch::default()
                && let Some((_, builtin)) = BUILTIN_SCHEMES.iter().find(|(n, _)| *n == name)
                && let Ok(builtin) = parse_scheme(builtin)
            {
                patch.console = builtin.console;
            }
            patch
        }
        None => {
            let name = RETIRED_SCHEMES
                .iter()
                .find(|(old, _, _)| *old == name)
                .map_or(name, |(_, _, new)| *new);
            let Some((_, text)) = BUILTIN_SCHEMES.iter().find(|(n, _)| *n == name) else {
                let known: Vec<_> = BUILTIN_SCHEMES.iter().map(|(n, _)| *n).collect();
                match &file {
                    Some(path) => bail!(
                        "[colors] scheme: no colour scheme `{name}`: there is no {} and \
                         termos has none of that name (it has {})",
                        path.display(),
                        known.join(", ")
                    ),
                    None => bail!(
                        "[colors] scheme: no colour scheme `{name}` (termos has {})",
                        known.join(", ")
                    ),
                }
            };
            parse_scheme(text).with_context(|| format!("in termos's own `{name}` scheme"))?
        }
    };
    let mut theme = Theme::default();
    scheme.apply_to(&mut theme);
    colors.apply_to(&mut theme);
    Ok(theme)
}

/// Write the built-in schemes to `colors/` in the config's directory, if
/// that directory is not there yet. Never replaces a file.
pub fn write_default_schemes(config_dir: &Path) -> std::io::Result<()> {
    use std::io::Write;
    let dir = schemes_dir(config_dir);
    if dir.exists() {
        retire_old_schemes(&dir);
        return Ok(());
    }
    std::fs::create_dir_all(&dir)?;
    for (name, text) in BUILTIN_SCHEMES {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(dir.join(format!("{name}.toml")))?;
        file.write_all(text.as_bytes())?;
    }
    Ok(())
}

/// Move the copies of retired schemes that older termos versions wrote
/// to `colors/` into `colors/old/`. Only files whose first line is still
/// termos's own; a file of the same name that the user wrote stays.
fn retire_old_schemes(dir: &Path) {
    for (name, first_line, _) in RETIRED_SCHEMES {
        let path = dir.join(format!("{name}.toml"));
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        if !text
            .lines()
            .next()
            .is_some_and(|l| l.starts_with(first_line))
        {
            continue;
        }
        let old = dir.join("old");
        let to = old.join(format!("{name}.toml"));
        if std::fs::create_dir_all(&old).is_ok() && !to.exists() {
            let _ = std::fs::rename(&path, &to);
        }
    }
}

/// A colour: a name (`red`, `light-blue`, `dark-gray`, `default`), a
/// palette number 0-255, or `#rrggbb`.
pub fn parse_color(text: &str) -> Result<Color, String> {
    let t = text.trim();
    if let Some(hex) = t.strip_prefix('#') {
        let ok = hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit());
        if !ok {
            return Err(format!("`{text}` is not a #rrggbb colour"));
        }
        let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).unwrap_or(0);
        return Ok(Color::Rgb(byte(0), byte(2), byte(4)));
    }
    if let Ok(n) = t.parse::<u8>() {
        return Ok(Color::Indexed(n));
    }
    let name: String = t
        .chars()
        .filter(|c| !matches!(c, '-' | '_' | ' '))
        .collect::<String>()
        .to_ascii_lowercase()
        .replace("grey", "gray")
        .replace("bright", "light");
    Ok(match name.as_str() {
        "default" | "reset" | "none" => Color::Reset,
        "black" => Color::Black,
        "red" => Color::Red,
        "green" => Color::Green,
        "yellow" => Color::Yellow,
        "blue" => Color::Blue,
        "magenta" => Color::Magenta,
        "cyan" => Color::Cyan,
        "gray" => Color::Gray,
        "darkgray" | "lightblack" => Color::DarkGray,
        "lightred" => Color::LightRed,
        "lightgreen" => Color::LightGreen,
        "lightyellow" => Color::LightYellow,
        "lightblue" => Color::LightBlue,
        "lightmagenta" => Color::LightMagenta,
        "lightcyan" => Color::LightCyan,
        "white" | "lightwhite" | "lightgray" => Color::White,
        _ => {
            return Err(format!(
                "unknown colour `{text}` (use a name such as red, light-blue or \
                 dark-gray, a number 0-255, #rrggbb, or default)"
            ));
        }
    })
}

/// A colour as a TOML string or integer.
struct ColorValue(Color);

impl<'de> Deserialize<'de> for ColorValue {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = ColorValue;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str(r##"a colour such as "cyan", "#ff8800" or 208"##)
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
                parse_color(v).map(ColorValue).map_err(E::custom)
            }
            fn visit_i64<E: de::Error>(self, v: i64) -> Result<Self::Value, E> {
                u8::try_from(v)
                    .map(|n| ColorValue(Color::Indexed(n)))
                    .map_err(|_| E::custom(format!("colour {v} is not in 0-255")))
            }
        }
        d.deserialize_any(V)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StyleTable {
    fg: Option<ColorValue>,
    bg: Option<ColorValue>,
    #[serde(default)]
    bold: bool,
    #[serde(default)]
    reverse: bool,
}

/// Deserialize a style: a colour name for the text, or a table.
pub(crate) fn style<'de, D: Deserializer<'de>>(d: D) -> Result<Style, D::Error> {
    struct V;
    impl<'de> Visitor<'de> for V {
        type Value = Style;
        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
            f.write_str(r#"a colour such as "cyan", or a table such as { fg = "black", bg = "cyan", bold = true }"#)
        }
        fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
            Ok(Style::new().fg(parse_color(v).map_err(E::custom)?))
        }
        fn visit_i64<E: de::Error>(self, v: i64) -> Result<Self::Value, E> {
            let n =
                u8::try_from(v).map_err(|_| E::custom(format!("colour {v} is not in 0-255")))?;
            Ok(Style::new().fg(Color::Indexed(n)))
        }
        fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
            let t = StyleTable::deserialize(de::value::MapAccessDeserializer::new(map))?;
            let mut style = Style::new();
            if let Some(ColorValue(c)) = t.fg {
                style = style.fg(c);
            }
            if let Some(ColorValue(c)) = t.bg {
                style = style.bg(c);
            }
            if t.bold {
                style = style.add_modifier(Modifier::BOLD);
            }
            if t.reverse {
                style = style.add_modifier(Modifier::REVERSED);
            }
            Ok(style)
        }
    }
    d.deserialize_any(V)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(s: &str) -> Key {
        Key::parse(s).unwrap()
    }

    #[test]
    fn example_config_is_the_defaults() {
        let mut config = Config::parse(EXAMPLE).unwrap();
        assert_eq!(
            config.color_settings.scheme.as_deref(),
            Some(DEFAULT_SCHEME)
        );
        config.color_settings.scheme = None;
        config.color_settings.console = ConsolePatch::default();
        assert_eq!(config, Config::defaults());
    }

    #[test]
    fn config_files_from_before_icons_get_them() {
        // The file termos wrote on first run before 0.3.8 pins each
        // format with its text label; those read as today's defaults.
        let old = std::process::Command::new("git")
            .args(["show", "cee052d:config.example.toml"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8(o.stdout).unwrap());
        let text = old.unwrap_or_else(|| {
            "[bar.clock]\nformat = \"%a %d %b  %H:%M\"\n[bar.cpu]\nformat = \"CPU {percent}%\"\n\
             [bar.temp]\nformat = \"TEMP {temp}°C\"\n[bar.ram]\nformat = \"RAM {used}/{total}\"\n\
             [bar.storage]\nformat = \"DISK {used}/{total}\"\n\
             [bar.network]\nformat = \"NET {ip}\"\noffline = \"NET offline\"\n\
             [bar.battery]\nformat = \"BAT {percent}%{status}\"\n\
             [bar.volume]\nformat = \"VOL {percent}%\"\nmuted = \"VOL muted\"\n\
             [bar.brightness]\nformat = \"BRI {percent}%\"\n"
                .to_string()
        });
        let config = Config::parse(&text).unwrap();
        assert_eq!(config.bar, crate::bar::BarConfig::default());
        // A format of your own stays as written.
        let config = Config::parse("[bar.cpu]\nformat = \"CPU: {percent}%\"\n").unwrap();
        assert_eq!(config.bar.cpu.format, "CPU: {percent}%");
    }

    #[test]
    fn builtin_default_scheme_is_the_default_theme() {
        let mut theme = Theme::default();
        parse_scheme(BUILTIN_SCHEMES[0].1)
            .unwrap()
            .apply_to(&mut theme);
        assert_eq!(theme, Theme::default());
        // Every entry is in the file, so it shows them all.
        let patch = parse_scheme(BUILTIN_SCHEMES[0].1).unwrap();
        let mut empty = Theme::default();
        for style in empty.styles_mut() {
            *style = Style::new().fg(Color::Indexed(99));
        }
        patch.apply_to(&mut empty);
        assert_eq!(empty, Theme::default());
    }

    #[test]
    fn retired_schemes_use_their_replacement() {
        for (old, _, new) in RETIRED_SCHEMES {
            let a = Config::parse(&format!("[colors]\nscheme = \"{old}\"\n")).unwrap();
            let b = Config::parse(&format!("[colors]\nscheme = \"{new}\"\n")).unwrap();
            assert_eq!(a.colors, b.colors, "{old}");
        }
    }

    #[test]
    fn old_scheme_copies_move_to_old() {
        let dir = std::env::temp_dir().join(format!("termos-retire-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let colors = dir.join("colors");
        std::fs::create_dir_all(&colors).unwrap();
        let old_red =
            "# termos colour scheme \"red\": dark red bars, bright red focus\nborder = \"red\"\n";
        std::fs::write(colors.join("red.toml"), old_red).unwrap();
        std::fs::write(colors.join("purple.toml"), "border = \"red\"\n").unwrap();
        write_default_schemes(&dir).unwrap();
        // termos's own copy moves away; the user's own purple.toml stays.
        assert!(!colors.join("red.toml").exists());
        assert_eq!(
            std::fs::read_to_string(colors.join("old/red.toml")).unwrap(),
            old_red
        );
        assert!(colors.join("purple.toml").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_builtin_scheme_sets_every_entry() {
        for (name, text) in BUILTIN_SCHEMES {
            let patch = parse_scheme(text).unwrap_or_else(|e| panic!("{name}: {e:#}"));
            // Entries the file leaves out would keep this marker.
            let mut theme = Theme::default();
            for style in theme.styles_mut() {
                *style = Style::new().fg(Color::Indexed(99));
            }
            patch.apply_to(&mut theme);
            for style in theme.styles_mut() {
                assert_ne!(
                    style.fg,
                    Some(Color::Indexed(99)),
                    "{name} leaves an entry out"
                );
            }
            let config = Config::parse(&format!("[colors]\nscheme = \"{name}\"\n")).unwrap();
            let t = &config.colors;
            assert_ne!(t.workspace_active, t.workspace_occupied, "{name}");
            assert_ne!(t.workspace_occupied, t.workspace_empty, "{name}");
            assert_ne!(t.border_focused, t.border, "{name}");
            assert_ne!(t.menu_selected, t.menu, "{name}");
        }
    }

    #[test]
    fn console_colours_from_the_scheme_and_colors() {
        for (name, _) in BUILTIN_SCHEMES
            .iter()
            .filter(|(n, _)| matches!(*n, "blue" | "magenta" | "gray"))
        {
            let config = Config::parse(&format!("[colors]\nscheme = \"{name}\"\n")).unwrap();
            let c = &config.colors.console;
            // Black, red, gray, white and their light versions stay.
            for i in [0, 1, 7, 8, 9, 15] {
                assert_eq!(c.ansi[i], None, "{name} sets {i}");
            }
            for i in [2, 3, 4, 5, 6, 10, 11, 12, 13, 14] {
                assert!(c.ansi[i].is_some(), "{name} leaves {i} out");
            }
            assert_eq!(c.ansi[2], c.ansi[4], "{name}");
        }
        for name in [
            "onedark",
            "nord",
            "gruvbox",
            "dracula",
            "catppuccin",
            "tokyonight",
        ] {
            let config = Config::parse(&format!("[colors]\nscheme = \"{name}\"\n")).unwrap();
            assert!(
                config.colors.console.ansi.iter().all(Option::is_some),
                "{name}"
            );
        }
        let config = Config::parse("[colors]\nscheme = \"classic\"\n").unwrap();
        assert!(config.colors.console.ansi.iter().all(Option::is_none));
        let config = Config::parse(
            "[colors]\nscheme = \"magenta\"\n[colors.console]\nenable = false\nred = \"#ff0000\"\nbright_white = 231\n",
        )
        .unwrap();
        let c = &config.colors.console;
        assert!(!c.enable);
        assert_eq!(c.ansi[1], Some(Color::Rgb(255, 0, 0)));
        assert_eq!(c.ansi[15], Some(Color::Indexed(231)));
        assert!(Config::parse("[colors.console]\nmauve = \"#ff0000\"\n").is_err());
        assert!(Config::parse("[colors.console]\nred = \"#ff00\"\n").is_err());
    }

    #[test]
    fn old_scheme_copies_get_the_builtin_console_colours() {
        let dir = std::env::temp_dir().join(format!("termos-console-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("colors")).unwrap();
        std::fs::write(dir.join("colors/blue.toml"), "border = \"red\"\n").unwrap();
        let patch = ThemePatch {
            scheme: Some("blue".into()),
            ..ThemePatch::default()
        };
        let theme = resolve_theme(&patch, Some(&dir)).unwrap();
        assert_eq!(theme.border, Style::new().fg(Color::Red));
        assert!(theme.console.ansi[4].is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn no_bold_on_the_console() {
        let theme = Config::parse("[colors]\nscheme = \"gruvbox\"\n")
            .unwrap()
            .colors;
        assert!(theme.menu_selected.add_modifier.contains(Modifier::BOLD));
        let tty = theme.clone().for_console(true);
        assert!(!tty.menu_selected.add_modifier.contains(Modifier::BOLD));
        assert_eq!(tty.menu_selected.fg, theme.menu_selected.fg);
        assert_eq!(theme.clone().for_console(false), theme);
    }

    #[test]
    fn colors_entries_win_over_the_scheme() {
        let config = Config::parse("[colors]\nscheme = \"gray\"\nborder = \"red\"\n").unwrap();
        assert_eq!(config.colors.border, Style::new().fg(Color::Red));
        assert_eq!(
            config.colors.menu_selected,
            Style::new()
                .fg(Color::Black)
                .bg(Color::Gray)
                .add_modifier(Modifier::BOLD)
        );
    }

    #[test]
    fn scheme_files_next_to_the_config() {
        let dir = std::env::temp_dir().join(format!("termos-schemes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        std::fs::write(&path, "[colors]\nscheme = \"mine\"\n").unwrap();
        // No such scheme yet: an error that names the file it looked for.
        let msg = format!("{:#}", Config::load(Some(&path)).unwrap_err());
        assert!(msg.contains("mine.toml"), "{msg}");

        write_default_schemes(&dir).unwrap();
        assert!(dir.join("colors/gray.toml").exists());
        std::fs::write(dir.join("colors/mine.toml"), "bar = \"green\"\n").unwrap();
        let config = Config::load(Some(&path)).unwrap();
        assert_eq!(config.colors.bar, Style::new().fg(Color::Green));
        assert_eq!(config.colors.border, Theme::default().border);

        // A file wins over the built-in scheme of the same name.
        std::fs::write(dir.join("colors/blue.toml"), "border = \"red\"\n").unwrap();
        std::fs::write(&path, "").unwrap();
        let config = Config::load(Some(&path)).unwrap();
        assert_eq!(config.colors.border, Style::new().fg(Color::Red));
        // ... and is never written over.
        write_default_schemes(&dir).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join("colors/blue.toml")).unwrap(),
            "border = \"red\"\n"
        );

        std::fs::write(dir.join("colors/bad.toml"), "border = \"purple\"\n").unwrap();
        std::fs::write(&path, "[colors]\nscheme = \"bad\"\n").unwrap();
        let msg = format!("{:#}", Config::load(Some(&path)).unwrap_err());
        assert!(msg.contains("bad.toml") && msg.contains("purple"), "{msg}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn scheme_names_are_not_paths() {
        assert!(Config::parse("[colors]\nscheme = \"../x\"\n").is_err());
        assert!(Config::parse("[colors]\nscheme = \"nope\"\n").is_err());
    }

    #[test]
    fn empty_file_is_the_defaults() {
        assert_eq!(Config::parse("").unwrap(), Config::defaults());
    }

    #[test]
    fn parses_keys() {
        let ctrl = KeyModifiers::CONTROL;
        assert_eq!(key("Ctrl-a"), Key::new(KeyCode::Char('a'), ctrl));
        assert_eq!(key("C-b"), Key::new(KeyCode::Char('b'), ctrl));
        assert_eq!(key("ctrl+space"), Key::new(KeyCode::Char(' '), ctrl));
        assert_eq!(key("Alt-Left"), Key::new(KeyCode::Left, KeyModifiers::ALT));
        assert_eq!(key("Shift-Tab").code, KeyCode::BackTab);
        assert_eq!(key("enter"), Key::named(KeyCode::Enter));
        assert_eq!(key("F5"), Key::named(KeyCode::F(5)));
        assert_eq!(key("-"), Key::plain('-'));
        assert_eq!(
            key("Alt--"),
            Key::new(KeyCode::Char('-'), KeyModifiers::ALT)
        );
        assert_eq!(
            key("Shift-x"),
            Key::new(KeyCode::Char('X'), KeyModifiers::SHIFT)
        );
        assert!(Key::parse("Hyper-x").is_err());
        assert!(Key::parse("Enterr").is_err());
        assert!(Key::parse("F13").is_err());
        assert!(Key::parse("Ctrl-1").is_err());
        assert!(Key::parse("").is_err());
    }

    #[test]
    fn keys_print_as_written() {
        for s in [
            "Ctrl-a",
            "Enter",
            "x",
            "Shift-Tab",
            "Alt-Left",
            "F5",
            "Ctrl-Space",
            "PageUp",
        ] {
            assert_eq!(key(s).to_string(), s);
        }
    }

    #[test]
    fn matching_ignores_shift_on_characters() {
        let ev = |code, mods| KeyEvent::new(code, mods);
        assert!(key("Ctrl-a").matches(&ev(
            KeyCode::Char('A'),
            KeyModifiers::CONTROL | KeyModifiers::SHIFT
        )));
        assert!(key("Q").matches(&ev(KeyCode::Char('Q'), KeyModifiers::SHIFT)));
        assert!(!key("q").matches(&ev(KeyCode::Char('Q'), KeyModifiers::SHIFT)));
        assert!(key("Shift-Tab").matches(&ev(KeyCode::BackTab, KeyModifiers::SHIFT)));
        assert!(key("Shift-Tab").matches(&ev(KeyCode::BackTab, KeyModifiers::NONE)));
        assert!(!key("Left").matches(&ev(KeyCode::Left, KeyModifiers::ALT)));
    }

    #[test]
    fn overrides_some_keys() {
        let config = Config::parse(
            r#"
            [keys]
            prefix = "Ctrl-b"
            quit = ["Q", "F10"]
            close = []
            "#,
        )
        .unwrap();
        assert_eq!(config.keys.prefix, key("Ctrl-b"));
        assert_eq!(config.keys.quit, vec![key("Q"), key("F10")]);
        assert!(config.keys.close.is_empty());
        assert_eq!(config.keys.new_window, Keymap::default().new_window);
        assert_eq!(config.colors, Config::defaults().colors);
    }

    #[test]
    fn lookup() {
        let keys = Keymap::default();
        let ev = |code| KeyEvent::new(code, KeyModifiers::NONE);
        assert_eq!(
            keys.lookup(&ev(KeyCode::Char('q'))),
            Some(Binding::Command(Command::Close))
        );
        assert_eq!(
            keys.lookup(&KeyEvent::new(KeyCode::Char('Q'), KeyModifiers::SHIFT)),
            Some(Binding::Command(Command::Quit))
        );
        assert_eq!(
            keys.lookup(&ev(KeyCode::Char('a'))),
            Some(Binding::SendPrefix)
        );
        assert_eq!(keys.lookup(&ev(KeyCode::Char('y'))), None);
    }

    #[test]
    fn rejects_a_key_bound_twice() {
        let err = Config::parse("[keys]\nquit = \"q\"\n").unwrap_err();
        assert_eq!(
            err.to_string(),
            "[keys]: `q` is bound to both close and quit"
        );
        let err = Config::parse("[keys]\nprefix = \"Ctrl-b\"\nclose = \"Ctrl-b\"\n").unwrap_err();
        assert!(err.to_string().contains("is the prefix key"), "{err}");
        // The same key twice in one list is fine.
        Config::parse("[keys]\nquit = [\"Q\", \"Q\"]\n").unwrap();
        // But not for two workspaces.
        let err = Config::parse("[keys]\nworkspaces = [\"1\", \"1\"]\n").unwrap_err();
        assert!(err.to_string().contains("listed twice"), "{err}");
        let err = Config::parse("[keys]\nmove_left = \"h\"\n").unwrap_err();
        assert_eq!(
            err.to_string(),
            "[keys]: `h` is bound to both focus_left and move_left"
        );
    }

    #[test]
    fn workspace_keys() {
        let keys = Keymap::default();
        let ev = |c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE);
        assert_eq!(
            keys.lookup(&ev('3')),
            Some(Binding::Command(Command::Workspace(3)))
        );
        assert_eq!(keys.workspace(&ev('9')), Some(9));
        assert_eq!(keys.workspace(&ev('0')), None);
        let config = Config::parse("[keys]\nworkspaces = [\"F1\", \"F2\"]\n").unwrap();
        assert_eq!(
            config.keys.workspace(&KeyEvent::from(KeyCode::F(2))),
            Some(2)
        );
        assert_eq!(config.keys.lookup(&ev('3')), None);
        let too_many = format!("[keys]\nworkspaces = [{}]\n", "\"x\",".repeat(10));
        assert!(Config::parse(&too_many).is_err());
    }

    #[test]
    fn move_keys_need_shift() {
        let keys = Keymap::default();
        let ev = |c, m| KeyEvent::new(KeyCode::Char(c), m);
        assert_eq!(
            keys.lookup(&ev('H', KeyModifiers::SHIFT)),
            Some(Binding::Command(Command::Move(Dir::Left)))
        );
        assert_eq!(
            keys.lookup(&ev('h', KeyModifiers::NONE)),
            Some(Binding::Command(Command::Focus(Dir::Left)))
        );
        assert_eq!(
            keys.lookup(&KeyEvent::new(KeyCode::Right, KeyModifiers::SHIFT)),
            Some(Binding::Command(Command::Move(Dir::Right)))
        );
        assert_eq!(
            keys.direction(&ev('j', KeyModifiers::NONE)),
            Some(Dir::Down)
        );
    }

    #[test]
    fn errors_name_the_line() {
        let err = Config::parse("[keys]\nprefix = \"Ctrl-a\"\nquit = \"Hyper-q\"\n").unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("line 3"), "{msg}");
        assert!(msg.contains("unknown modifier `hyper`"), "{msg}");

        let msg = Config::parse("[keys]\nquitt = \"q\"\n")
            .unwrap_err()
            .to_string();
        assert!(
            msg.contains("line 2") && msg.contains("unknown field `quitt`"),
            "{msg}"
        );

        let msg = Config::parse("[colors]\nborder = \"purple\"\n")
            .unwrap_err()
            .to_string();
        assert!(msg.contains("unknown colour `purple`"), "{msg}");

        let msg = Config::parse("[colors\n").unwrap_err().to_string();
        assert!(msg.contains("line 1"), "{msg}");
    }

    #[test]
    fn parses_colours() {
        let config = Config::parse(
            r##"
            [colors]
            border = "light-blue"
            border_focused = { fg = "#ff8800", bold = true }
            bar = { fg = "black", bg = 208 }
            title_focused = { fg = "black", bg = "cyan" }
            "##,
        )
        .unwrap();
        let c = config.colors;
        assert_eq!(c.border, Style::new().fg(Color::LightBlue));
        assert_eq!(
            c.border_focused,
            Style::new()
                .fg(Color::Rgb(0xff, 0x88, 0))
                .add_modifier(Modifier::BOLD)
        );
        assert_eq!(c.bar, Style::new().fg(Color::Black).bg(Color::Indexed(208)));
        assert_eq!(
            c.title_focused,
            Style::new().fg(Color::Black).bg(Color::Cyan)
        );
        assert_eq!(c.badge, Config::defaults().colors.badge);
        // On a 16-colour console the orange fits to the nearest basic colour.
        let fitted = c.fit(ColorDepth::Ansi16);
        assert!(matches!(
            fitted.border_focused.fg,
            Some(Color::LightRed | Color::Yellow | Color::LightYellow | Color::Red)
        ));
        assert!(!matches!(fitted.bar.bg, Some(Color::Indexed(_))));
    }

    #[test]
    fn colour_names() {
        assert_eq!(parse_color("Dark Grey"), Ok(Color::DarkGray));
        assert_eq!(parse_color("bright_red"), Ok(Color::LightRed));
        assert_eq!(parse_color("default"), Ok(Color::Reset));
        assert_eq!(parse_color("12"), Ok(Color::Indexed(12)));
        assert!(parse_color("#12345").is_err());
    }

    #[test]
    fn writes_the_default_file_once() {
        let dir = std::env::temp_dir().join(format!("termos-test-{}", std::process::id()));
        let path = dir.join("termos").join("config.toml");
        let _ = std::fs::remove_dir_all(&dir);
        write_default(&path).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), EXAMPLE);
        // An existing file is never replaced.
        std::fs::write(&path, "[keys]\nprefix = \"Ctrl-b\"\n").unwrap();
        assert!(write_default(&path).is_err());
        assert!(std::fs::read_to_string(&path).unwrap().contains("Ctrl-b"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn top_bar_modules() {
        use crate::bar::Module::*;
        let config = Config::parse(
            "[bar]\nleft = [\"workspaces\"]\ncenter = []\nright = [\"memory\", \"clock\"]\n\
             [bar.clock]\nformat = \"%H:%M:%S\"\n",
        )
        .unwrap();
        assert_eq!(config.bar.left, vec![Workspaces]);
        assert!(config.bar.center.is_empty());
        assert_eq!(config.bar.right, vec![Ram, Clock]);
        assert!(!config.bar.has(Cpu));
        let when = chrono::NaiveDate::from_ymd_opt(2026, 12, 3)
            .unwrap()
            .and_hms_opt(9, 5, 7)
            .unwrap()
            .and_utc();
        assert_eq!(config.bar.clock.text(&when, false), "09:05:07");
        assert_eq!(config.bar.clock.text(&when, true), "09:05:07");
        let clock = crate::bar::ClockOptions::default();
        assert_eq!(clock.text(&when, false), "Thu 03 Dec  09:05");
        assert_eq!(clock.text(&when, true), "\u{f0150} Thu 03 Dec  09:05");
        let clock = crate::bar::ClockOptions {
            label: "100%".into(),
            ..clock
        };
        assert_eq!(clock.text(&when, false), "100% Thu 03 Dec  09:05");

        use crate::bar::{Button, ClickAction};
        let config = Config::parse(
            "[bar.workspaces.click]\nleft = \"none\"\n[bar.clock.click]\nright = \"launcher\"\n\
             wheel_up = { command = [\"sh\", \"-c\", \"echo hi\"], action = \"run\" }\n",
        )
        .unwrap();
        assert_eq!(
            config.bar.click(Workspaces, Button::Left),
            Some(ClickAction::Nothing)
        );
        assert_eq!(
            config.bar.click(Workspaces, Button::WheelDown),
            Some(ClickAction::Command("next_workspace".into()))
        );
        assert_eq!(
            config.bar.click(Clock, Button::Right),
            Some(ClickAction::Command("launcher".into()))
        );
        assert_eq!(
            config.bar.click(Clock, Button::WheelUp),
            Some(ClickAction::Exec {
                command: vec!["sh".into(), "-c".into(), "echo hi".into()],
                action: CustomAction::Run,
            })
        );
        // Unset: the default, which depends on whether calcurse or cal is
        // installed on the machine running the tests.
        assert_eq!(
            config.bar.click(Clock, Button::Left),
            crate::bar::default_click(Clock, Button::Left).map(|(action, _)| action)
        );
        assert_eq!(
            Config::default().bar.click(Volume, Button::Left),
            Some(ClickAction::Command("volume_mute".into()))
        );
        let err = Config::parse("[bar.cpu.click]\nleft = \"htop\"\n").unwrap_err();
        let msg = format!("{err:#}");
        assert!(msg.contains("`htop` is not a termos command"), "{msg}");
        assert!(Config::parse("[bar.cpu.click]\nleft = { action = \"run\" }\n").is_err());
        assert!(Config::parse("[bar.cpu.click]\ndouble = \"help\"\n").is_err());
        // Every default names a real command.
        for m in crate::bar::Module::ALL {
            for b in Button::ALL {
                if let Some((ClickAction::Command(name), about)) = crate::bar::default_click(m, b) {
                    assert!(click_command(&name).is_some(), "{m} {b:?}: {name}");
                    assert!(!about.is_empty());
                }
            }
        }
        assert_eq!(
            Config::default().bar.click(Workspaces, Button::Right),
            Some(ClickAction::Command("windows".into()))
        );
        for (name, _) in click_commands() {
            assert!(!crate::menu::help::describe(name).is_empty(), "{name}");
        }
        let err = Config::parse("[bar.clock]\nformat = \"%H:%Q\"\n").unwrap_err();
        let msg = format!("{err:#}");
        assert!(
            msg.contains("line 2") && msg.contains("not a clock format"),
            "{msg}"
        );
        let err = Config::parse("[bar]\nleft = [\"weather\"]\n").unwrap_err();
        assert!(format!("{err:#}").contains("line 2"));
        let err = Config::parse("[bar.cpu]\nformat = \"{load}\"\n").unwrap_err();
        let msg = format!("{err:#}");
        assert!(msg.contains("line 2") && msg.contains("{load}"), "{msg}");
        let err = Config::parse("[bar]\nleft = [\"clock\"]\n").unwrap_err();
        assert!(format!("{err:#}").contains("listed twice"));
        // The old position keys are gone, and the error says where to.
        let err = Config::parse("[desktop]\nclock = \"right\"\n").unwrap_err();
        let msg = one_line(&err);
        assert!(msg.starts_with("line 2") && msg.contains("[bar]"), "{msg}");
    }

    #[test]
    fn wallpaper_text() {
        assert_eq!(
            wallpaper_lines("\n\n  /\\  \r\n\t|\n\n"),
            vec!["  /\\".to_string(), "        |".to_string()]
        );
        assert!(wallpaper_lines("\n \n").is_empty());
    }

    #[test]
    fn wallpaper_file() {
        let dir = std::env::temp_dir().join(format!("termos-wall-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let desktop = Desktop::default();
        // No file: the built-in one.
        assert_eq!(
            desktop.load_wallpaper(Some(&dir)).unwrap(),
            Wallpaper::Builtin
        );
        std::fs::write(dir.join("wallpaper.txt"), " _\n|_|\n").unwrap();
        assert_eq!(
            desktop.load_wallpaper(Some(&dir)).unwrap(),
            Wallpaper::Custom(vec![" _".into(), "|_|".into()])
        );
        let config = Config::parse(&format!(
            "[desktop]\nwallpaper = \"{}\"\n",
            dir.join("other.txt").display()
        ))
        .unwrap();
        assert_eq!(
            config.desktop.wallpaper_path(None),
            Some(dir.join("other.txt"))
        );
        // A directory where the file should be is an error.
        std::fs::create_dir(dir.join("other.txt")).unwrap();
        assert!(config.desktop.load_wallpaper(None).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn missing_default_file_gives_defaults_but_named_file_must_exist() {
        let missing = Path::new("/nonexistent/termos/config.toml");
        assert!(Config::load(Some(missing)).is_err());
    }
}
