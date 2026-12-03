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

use crate::color::{self, ColorDepth};
use crate::input::Command;
use crate::layout::Dir;

/// The example config, which is also exactly the defaults.
pub const EXAMPLE: &str = include_str!("../config.example.toml");

#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub keys: Keymap,
    pub colors: Theme,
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

    /// Load the config from `path`, or from the default path when `None`.
    /// A missing file at the default path gives the defaults; a missing
    /// file that was asked for by name is an error.
    pub fn load(path: Option<&Path>) -> Result<Self> {
        let (path, required) = match path {
            Some(p) => (p.to_path_buf(), true),
            None => match Self::default_path() {
                Some(p) => (p, false),
                None => return Ok(Self::default()),
            },
        };
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound && !required => {
                // First run: write the commented defaults there, so there is
                // a file to edit. A read-only home just means no file.
                let _ = write_default(&path);
                return Ok(Self::default());
            }
            Err(err) => {
                return Err(err).with_context(|| format!("reading {}", path.display()));
            }
        };
        Self::parse(&text).with_context(|| format!("in the config file {}", path.display()))
    }

    pub fn parse(text: &str) -> Result<Self> {
        let config: Self = toml::from_str(text)
            .map_err(|err| anyhow::anyhow!("{}", err.to_string().trim_end()))?;
        config.keys.check()?;
        Ok(config)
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
    pub quit: Vec<Key>,
}

impl Default for Keymap {
    fn default() -> Self {
        use KeyCode::*;
        let c = Key::plain;
        let k = Key::named;
        Self {
            prefix: Key::new(Char('a'), KeyModifiers::CONTROL),
            send_prefix: vec![c('a')],
            new_window: vec![k(Enter), c('c')],
            close: vec![c('x')],
            focus_left: vec![c('h'), k(Left)],
            focus_down: vec![c('j'), k(Down)],
            focus_up: vec![c('k'), k(Up)],
            focus_right: vec![c('l'), k(Right)],
            focus_next: vec![c('o'), k(Tab)],
            focus_prev: vec![Key::new(BackTab, KeyModifiers::SHIFT)],
            toggle_split: vec![c('v')],
            quit: vec![c('q')],
        }
    }
}

/// What a key after the prefix can be bound to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Binding {
    Command(Command),
    SendPrefix,
}

impl Keymap {
    /// Every binding after the prefix, with its name in the config file.
    pub fn bindings(&self) -> [(&'static str, Binding, &[Key]); 11] {
        use Command as C;
        let cmd = Binding::Command;
        [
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
            ("quit", cmd(C::Quit), &self.quit),
            ("send_prefix", Binding::SendPrefix, &self.send_prefix),
        ]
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
        let mut seen: Vec<(&Key, &str)> = Vec::new();
        for (name, _, keys) in self.bindings() {
            for key in keys {
                let event = key.event();
                if self.prefix.matches(&event) {
                    bail!(
                        "[keys] {name}: `{key}` is the prefix key; pressing the prefix \
                         twice already sends it to the app"
                    );
                }
                if let Some((_, other)) = seen.iter().find(|(k, _)| k.matches(&event)) {
                    if *other == name {
                        continue;
                    }
                    bail!("[keys]: `{key}` is bound to both {other} and {name}");
                }
                seen.push((key, name));
            }
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Colours

/// Colours and text styles for termos's own chrome. Each entry is a colour
/// name (the text colour) or a table with `fg`, `bg`, `bold`, `reverse`.
/// What an entry leaves out is not set, so the colour underneath shows
/// (the terminal's default, or the bar's colour for the bar's keys).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Theme {
    #[serde(deserialize_with = "style")]
    pub border: Style,
    #[serde(deserialize_with = "style")]
    pub border_focused: Style,
    #[serde(deserialize_with = "style")]
    pub title: Style,
    #[serde(deserialize_with = "style")]
    pub title_focused: Style,
    #[serde(deserialize_with = "style")]
    pub badge: Style,
    #[serde(deserialize_with = "style")]
    pub bar: Style,
    #[serde(deserialize_with = "style")]
    pub bar_key: Style,
    #[serde(deserialize_with = "style")]
    pub bar_armed: Style,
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
        }
    }
}

impl Theme {
    /// Fit every colour to what the host terminal can show.
    pub fn fit(mut self, depth: ColorDepth) -> Self {
        for style in [
            &mut self.border,
            &mut self.border_focused,
            &mut self.title,
            &mut self.title_focused,
            &mut self.badge,
            &mut self.bar,
            &mut self.bar_key,
            &mut self.bar_armed,
        ] {
            style.fg = style.fg.map(|c| color::fit(c, depth));
            style.bg = style.bg.map(|c| color::fit(c, depth));
        }
        self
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
fn style<'de, D: Deserializer<'de>>(d: D) -> Result<Style, D::Error> {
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
        assert_eq!(Config::parse(EXAMPLE).unwrap(), Config::default());
    }

    #[test]
    fn empty_file_is_the_defaults() {
        assert_eq!(Config::parse("").unwrap(), Config::default());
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
        assert_eq!(config.colors, Theme::default());
    }

    #[test]
    fn lookup() {
        let keys = Keymap::default();
        let ev = |code| KeyEvent::new(code, KeyModifiers::NONE);
        assert_eq!(
            keys.lookup(&ev(KeyCode::Char('q'))),
            Some(Binding::Command(Command::Quit))
        );
        assert_eq!(
            keys.lookup(&ev(KeyCode::Char('a'))),
            Some(Binding::SendPrefix)
        );
        assert_eq!(keys.lookup(&ev(KeyCode::Char('z'))), None);
    }

    #[test]
    fn rejects_a_key_bound_twice() {
        let err = Config::parse("[keys]\nquit = \"x\"\n").unwrap_err();
        assert_eq!(
            err.to_string(),
            "[keys]: `x` is bound to both close and quit"
        );
        let err = Config::parse("[keys]\nprefix = \"Ctrl-b\"\nclose = \"Ctrl-b\"\n").unwrap_err();
        assert!(err.to_string().contains("is the prefix key"), "{err}");
        // The same key twice in one list is fine.
        Config::parse("[keys]\nquit = [\"q\", \"q\"]\n").unwrap();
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
        assert_eq!(c.badge, Theme::default().badge);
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
    fn missing_default_file_gives_defaults_but_named_file_must_exist() {
        let missing = Path::new("/nonexistent/termos/config.toml");
        assert!(Config::load(Some(missing)).is_err());
    }
}
