//! The settings menu: the settings people change most, each with the
//! value in force on the right. Enter on an on/off setting flips it; on
//! any other it opens a list of choices. A change is written into the
//! config file, keeping its comments and layout, and put in force at
//! once, as `reload_config` would. Esc goes back a page, then closes.
//!
//! Everything else stays in the file: "Edit the config file" opens it in
//! an editor.

use std::path::{Path, PathBuf};

use serde::Deserialize;
use toml_edit::{Array, DocumentMut, Item, Value as TomlValue};

use super::common::MenuColors;
use super::launcher::App;
use super::size::Dim;
use super::{Menu, MenuAction, MenuItem, MenuSize};
use crate::bar::{Button, ClickAction, Icons, Module};
use crate::config::{
    BUILTIN_SCHEMES, CONSOLE_ENTRIES, Config, Corners, CustomAction, CustomKey, DEFAULT_SCHEME, Key,
};
use crate::layout::{Arrange, MasterSide};
use crate::notify::Position;
use ratatui::crossterm::event::KeyEvent;

/// The `[settings]` table: only the menu's look.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SettingsMenu {
    pub width: Dim,
    pub height: Dim,
    pub colors: MenuColors,
}

impl Default for SettingsMenu {
    fn default() -> Self {
        Self {
            width: Dim::Auto,
            height: Dim::Auto,
            colors: MenuColors::default(),
        }
    }
}

/// What the settings menu is built from: the config in force and where
/// its file is.
#[derive(Debug, Clone, Default)]
pub struct Context {
    pub look: SettingsMenu,
    pub config: Config,
    /// The config file the changes go to.
    pub file: Option<PathBuf>,
    /// Its directory, for the colour scheme files.
    pub dir: Option<PathBuf>,
}

/// A value to write into the config file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Bool(bool),
    Int(i64),
    /// A float in hundredths (1.5 is 150), so actions stay `Eq`.
    Hundredths(i64),
    Str(String),
    List(Vec<String>),
    /// A colour entry: `{ fg = .., bg = .., bold = true, reverse = true }`
    /// with only what is set.
    Style(Spec),
    /// A change to a list of tables (`[launcher] apps`, `[keys] custom`).
    /// `base` is the list in force, written out first when the file has
    /// none.
    Apps {
        base: Vec<Entry>,
        op: AppsOp,
    },
    /// A bar click that opens or runs a program:
    /// `{ command = "htop", action = "float" }`.
    Exec(Vec<String>, CustomAction),
}

/// A colour entry in a scheme file, as written.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Spec {
    pub fg: Option<String>,
    pub bg: Option<String>,
    pub bold: bool,
    pub reverse: bool,
}

impl Spec {
    /// Read an entry: a colour (the text colour) or a table.
    fn read(item: &Item) -> Self {
        let text = |v: &TomlValue| match v {
            TomlValue::String(s) => Some(s.value().clone()),
            TomlValue::Integer(n) => Some(n.value().to_string()),
            _ => None,
        };
        let mut spec = Spec::default();
        if let Some(t) = item.as_table_like() {
            spec.fg = t.get("fg").and_then(Item::as_value).and_then(text);
            spec.bg = t.get("bg").and_then(Item::as_value).and_then(text);
            spec.bold = t.get("bold").and_then(Item::as_bool).unwrap_or(false);
            spec.reverse = t.get("reverse").and_then(Item::as_bool).unwrap_or(false);
        } else if let Some(v) = item.as_value() {
            spec.fg = text(v);
        }
        spec
    }

    /// In words: "cyan on blue, bold".
    fn words(&self) -> String {
        let mut out = match (&self.fg, &self.bg) {
            (Some(fg), Some(bg)) => format!("{fg} on {bg}"),
            (Some(fg), None) => fg.clone(),
            (None, Some(bg)) => format!("on {bg}"),
            (None, None) => String::new(),
        };
        for (on, word) in [(self.bold, "bold"), (self.reverse, "reversed")] {
            if on {
                if !out.is_empty() {
                    out.push_str(", ");
                }
                out.push_str(word);
            }
        }
        if out.is_empty() {
            "not set".into()
        } else {
            out
        }
    }

    fn to_toml(&self) -> TomlValue {
        let mut t = toml_edit::InlineTable::new();
        if let Some(fg) = &self.fg {
            t.insert("fg", fg.as_str().into());
        }
        if let Some(bg) = &self.bg {
            t.insert("bg", bg.as_str().into());
        }
        if self.bold {
            t.insert("bold", true.into());
        }
        if self.reverse {
            t.insert("reverse", true.into());
        }
        t.fmt();
        TomlValue::InlineTable(t)
    }
}

/// One table in a list the settings menu edits: a launcher app, or a
/// custom shortcut.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    App(App),
    Custom(crate::config::CustomKey),
}

impl Entry {
    fn table(&self) -> toml_edit::InlineTable {
        match self {
            Entry::App(app) => app_table(app),
            Entry::Custom(c) => custom_table(c),
        }
    }
}

fn apps_base(cx: &Context) -> Vec<Entry> {
    apps(cx).iter().cloned().map(Entry::App).collect()
}

/// A command as written: one string, or a list when an argument has
/// spaces in it.
fn command_value(command: &[String]) -> TomlValue {
    if command.iter().any(|a| a.contains(char::is_whitespace)) {
        let mut a = Array::new();
        for arg in command {
            a.push(arg.as_str());
        }
        TomlValue::Array(a)
    } else {
        command.join(" ").into()
    }
}

/// A custom shortcut as written: `{ key = "b", command = "btop" }`, with
/// `action` and `name` only when set.
fn custom_table(c: &crate::config::CustomKey) -> toml_edit::InlineTable {
    let mut t = toml_edit::InlineTable::new();
    t.insert("key", c.key.to_string().into());
    t.insert("command", command_value(&c.command));
    if c.action != crate::config::CustomAction::Window {
        t.insert("action", c.action.name().into());
    }
    if !c.name.is_empty() {
        t.insert("name", c.name.as_str().into());
    }
    t.fmt();
    t
}

/// A change to a list of tables (launcher apps, custom shortcuts), by
/// index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppsOp {
    Push(Entry),
    Remove(usize),
    /// Set one field of one app (`None`: take it out).
    Set(usize, &'static str, Option<Box<Value>>),
    Swap(usize, usize),
}

/// One change to the config file: `key` in `[table]` (dotted for a
/// sub-table) set to `value`, or taken out when `None`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    pub table: &'static str,
    pub key: &'static str,
    pub value: Option<Value>,
}

impl Edit {
    pub fn set(table: &'static str, key: &'static str, value: Value) -> Self {
        Self {
            table,
            key,
            value: Some(value),
        }
    }
}

/// A group of settings, with a page of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Appearance,
    Bars,
    Layout,
    Mouse,
    Idle,
    Notifications,
    Console,
    Graphical,
    Keys,
    Menus,
    Apps,
}

impl Category {
    pub const ALL: [Category; 11] = [
        Category::Appearance,
        Category::Bars,
        Category::Layout,
        Category::Mouse,
        Category::Idle,
        Category::Notifications,
        Category::Console,
        Category::Graphical,
        Category::Keys,
        Category::Menus,
        Category::Apps,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Category::Appearance => "Appearance",
            Category::Bars => "Bars",
            Category::Layout => "Layout",
            Category::Mouse => "Mouse",
            Category::Idle => "Idle and suspend",
            Category::Notifications => "Notifications",
            Category::Console => "Console (bare TTY)",
            Category::Graphical => "Login screen session",
            Category::Menus => "Menus",
            Category::Keys => "Shortcuts",
            Category::Apps => "Launcher apps",
        }
    }

    /// What is in it, for the main page.
    fn about(self) -> &'static str {
        match self {
            Category::Appearance => "colour scheme, corners",
            Category::Bars => "top bar, modules, shortcut bar",
            Category::Layout => "layout, master area",
            Category::Mouse => "mouse, wheel, speed",
            Category::Idle => "display off, suspend",
            Category::Notifications => "popups, position",
            Category::Console => "font size, base colours; also for termos (TTY)",
            Category::Graphical => "terminal, font, resolution in the termos session",
            Category::Menus => "width and height of each menu",
            Category::Keys => "the prefix and every key after it",
            Category::Apps => "add, change, remove programs",
        }
    }
}

/// A field of a launcher app, edited as text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Name,
    Command,
    Description,
}

impl Field {
    fn label(self) -> &'static str {
        match self {
            Field::Name => "Name",
            Field::Command => "Command",
            Field::Description => "Description",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Field::Name => "name",
            Field::Command => "command",
            Field::Description => "description",
        }
    }
}

/// A page of the settings menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Page {
    /// One custom shortcut: its key, command, how it opens, remove.
    Custom(usize),
    /// Type the command of custom shortcut `n`, or of a new one.
    CustomCommand(Option<usize>),
    /// How custom shortcut `n` opens its command.
    CustomHow(usize),
    /// Waiting for the new key of custom shortcut `n`.
    PressCustom(usize),
    /// How a new custom shortcut with this command opens it.
    /// (The command, and the name of the launcher app it came from.)
    AddCustomHow(String, String),
    /// Waiting for the key of a new custom shortcut.
    AddCustomKey(String, CustomAction, String),
    /// The colour schemes, to edit one or make a new one.
    Schemes,
    /// One colour scheme's entries.
    Scheme(String),
    /// One entry of a colour scheme.
    Entry(String, String),
    /// The text colour (`false`) or background (`true`) of an entry.
    Color(String, String, bool),
    /// A colour scheme's console colours.
    Palette(String),
    /// One of a scheme's console colours.
    PaletteColor(String, &'static str),
    /// Type the name of a new colour scheme.
    NewScheme,
    /// Type a new name for a colour scheme.
    RenameScheme(String),
    /// One shortcut (`[keys]` entry by name): set, add, remove keys.
    Key(&'static str),
    /// Waiting for a key press for this shortcut; `true` adds it to the
    /// keys it has, `false` replaces them.
    PressKey(&'static str, bool),
    /// One launcher app: its fields, move, remove.
    App(usize),
    /// Type one field of a launcher app.
    Field(usize, Field),
    /// Type a new app's name.
    AddName,
    /// Type the command of the new app with this name.
    AddCommand(String),
    /// The categories.
    Main,
    /// The settings in one category.
    Category(Category),
    /// The choices for one setting.
    Choose(Setting),
    /// The top bar's modules, each with where it sits.
    Modules,
    /// Where one module sits: left, center, right or off; and what
    /// clicking it does.
    Module(Module),
    /// What one button or wheel turn on a module does.
    Click(Module, Button),
    /// Type a module's Nerd Font icon (`false`) or text label (`true`).
    ModuleIcon(Module, bool),
    /// Pick an app or type a command for a module's click.
    ClickCommand(Module, Button),
    /// How a module's click opens this command.
    ClickHow(Module, Button, String),
}

impl Page {
    /// The page Esc goes back to.
    pub fn back(&self) -> Option<Page> {
        match self {
            Page::Main => None,
            Page::App(_) | Page::AddName => Some(Page::Category(Category::Apps)),
            Page::AddCommand(_) => Some(Page::AddName),
            Page::Field(i, _) => Some(Page::App(*i)),
            Page::Key(_) | Page::Custom(_) | Page::CustomCommand(None) => {
                Some(Page::Category(Category::Keys))
            }
            Page::CustomCommand(Some(i)) | Page::CustomHow(i) | Page::PressCustom(i) => {
                Some(Page::Custom(*i))
            }
            Page::AddCustomHow(..) => Some(Page::CustomCommand(None)),
            Page::AddCustomKey(cmd, _, name) => Some(Page::AddCustomHow(cmd.clone(), name.clone())),
            Page::Schemes => Some(Page::Category(Category::Appearance)),
            Page::Scheme(_) | Page::NewScheme => Some(Page::Schemes),
            Page::RenameScheme(s) => Some(Page::Scheme(s.clone())),
            Page::Entry(s, _) => Some(Page::Scheme(s.clone())),
            Page::Color(s, e, _) => Some(Page::Entry(s.clone(), e.clone())),
            Page::Palette(s) => Some(Page::Scheme(s.clone())),
            Page::PaletteColor(s, _) => Some(Page::Palette(s.clone())),
            Page::PressKey(name, _) => Some(Page::Key(name)),
            Page::Category(_) => Some(Page::Main),
            Page::Choose(s) => Some(Page::Category(s.category())),
            Page::Modules => Some(Page::Category(Category::Bars)),
            Page::Module(_) => Some(Page::Modules),
            Page::Click(m, _) | Page::ModuleIcon(m, _) => Some(Page::Module(*m)),
            Page::ClickCommand(m, b) => Some(Page::Click(*m, *b)),
            Page::ClickHow(m, b, _) => Some(Page::ClickCommand(*m, *b)),
        }
    }
}

/// What picking an item in the settings menu does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Show another page, picking the item with this label there.
    Open(Page, Option<String>),
    /// Write these changes, put them in force, and show `then`, picking
    /// the item labelled `pick`.
    Set {
        edits: Vec<Edit>,
        then: Page,
        pick: String,
    },
    /// Write these changes into colour scheme `scheme`'s file (made from
    /// the built-in scheme of that name when there is none), put them in
    /// force, and show `then`.
    SetScheme {
        scheme: String,
        edits: Vec<Edit>,
        then: Page,
        pick: String,
    },
    /// Make colour scheme `to` as a copy of `from`, use it, and show it.
    CopyScheme { from: String, to: String },
    /// Delete a scheme's file (a built-in one goes back to termos's copy).
    RemoveScheme(String),
    /// Give a scheme's file another name.
    RenameScheme { from: String, to: String },
    /// Read the config file again (after editing it by hand).
    Reload,
    /// Show this message in the menu (a key that can't be a shortcut).
    Fail(String),
}

/// A setting with a list of choices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Setting {
    Scheme,
    Corners,
    Layout,
    MasterRatio,
    Masters,
    MasterSide,
    ScrollLines,
    Sensitivity,
    DisplayOff,
    Suspend,
    SuspendOnBattery,
    PopupPosition,
    FontSize,
    /// `[bar] icons`.
    BarIcons,
    /// `[graphical]`: the terminal, its font and size.
    Terminal,
    TerminalFont,
    TerminalFontSize,
    Renderer,
    /// `[graphical]`: the screen resolution, scale and which screen.
    Resolution,
    Scale,
    Screen,
    /// A menu's width (`false`) or height (`true`).
    Size(MenuName, bool),
}

/// A menu whose size the settings menu sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuName {
    /// Every menu at once.
    All,
    Launcher,
    Windows,
    Power,
    Help,
    Settings,
}

impl MenuName {
    const ALL: [MenuName; 5] = [
        MenuName::Launcher,
        MenuName::Windows,
        MenuName::Power,
        MenuName::Help,
        MenuName::Settings,
    ];

    fn table(self) -> &'static str {
        match self {
            MenuName::All | MenuName::Launcher => "launcher",
            MenuName::Windows => "windows",
            MenuName::Power => "power",
            MenuName::Help => "help",
            MenuName::Settings => "settings",
        }
    }

    fn size(self, c: &Config) -> (Dim, Dim) {
        match self {
            MenuName::All => (c.launcher.width, c.launcher.height),
            MenuName::Launcher => (c.launcher.width, c.launcher.height),
            MenuName::Windows => (c.windows.width, c.windows.height),
            MenuName::Power => (c.power.width, c.power.height),
            MenuName::Help => (c.help.width, c.help.height),
            MenuName::Settings => (c.settings.width, c.settings.height),
        }
    }
}

/// A size as the choices word it.
fn dim_word(d: Dim) -> String {
    match d {
        Dim::Auto => "auto (fit)".into(),
        Dim::Percent(p) => format!("{p}% of the screen"),
        Dim::Cells(n) => format!("{n} cells"),
    }
}

/// A size as written in the file.
fn dim_value(d: Dim) -> Value {
    match d {
        Dim::Auto => Value::Str("auto".into()),
        Dim::Percent(p) => Value::Str(format!("{p}%")),
        Dim::Cells(n) => Value::Int(n.into()),
    }
}

/// One line on the main page.
enum Row {
    /// Flips on Enter.
    Toggle {
        label: &'static str,
        on: bool,
        table: &'static str,
        key: &'static str,
    },
    /// Opens the choices.
    Choose(Setting),
    /// Opens the bar modules page.
    Modules,
    /// Opens the colour scheme editor.
    Schemes,
    /// Opens the console colours of the scheme in use.
    Palette,
}

/// A choice: its label, and the value it writes (`None`: take the key
/// out, back to the default).
type Choice = (String, Option<Value>);

const LAYOUTS: [Arrange; 4] = [
    Arrange::Split,
    Arrange::Master,
    Arrange::Grid,
    Arrange::Monocle,
];

const SIDES: [(MasterSide, &str); 4] = [
    (MasterSide::Left, "left"),
    (MasterSide::Right, "right"),
    (MasterSide::Top, "top"),
    (MasterSide::Bottom, "bottom"),
];

const POSITIONS: [(Position, &str); 7] = [
    (Position::TopRight, "top-right"),
    (Position::TopLeft, "top-left"),
    (Position::BottomRight, "bottom-right"),
    (Position::BottomLeft, "bottom-left"),
    (Position::Top, "top"),
    (Position::Bottom, "bottom"),
    (Position::Center, "center"),
];

/// The modules in the order the default bar has them, which is where a
/// module goes back in when it is put on a side.
const MODULE_ORDER: [Module; 12] = [
    Module::Workspaces,
    Module::Layout,
    Module::Mode,
    Module::Cpu,
    Module::Temp,
    Module::Ram,
    Module::Storage,
    Module::Network,
    Module::Battery,
    Module::Volume,
    Module::Brightness,
    Module::Clock,
];

const SIDE_NAMES: [&str; 3] = ["left", "center", "right"];

fn on_off(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

fn minutes(n: u32) -> String {
    match n {
        0 => "never".into(),
        1 => "1 minute".into(),
        n if n % 60 == 0 && n >= 120 => format!("{} hours", n / 60),
        60 => "1 hour".into(),
        n => format!("{n} minutes"),
    }
}

fn speed(hundredths: i64) -> String {
    let whole = hundredths / 100;
    match hundredths % 100 {
        0 => format!("{whole}x"),
        n if n % 10 == 0 => format!("{whole}.{}x", n / 10),
        n => format!("{whole}.{n:02}x"),
    }
}

impl Setting {
    pub fn category(self) -> Category {
        match self {
            Setting::Scheme | Setting::Corners => Category::Appearance,
            Setting::Layout | Setting::MasterRatio | Setting::Masters | Setting::MasterSide => {
                Category::Layout
            }
            Setting::ScrollLines | Setting::Sensitivity => Category::Mouse,
            Setting::DisplayOff | Setting::Suspend | Setting::SuspendOnBattery => Category::Idle,
            Setting::PopupPosition => Category::Notifications,
            Setting::FontSize => Category::Console,
            Setting::BarIcons => Category::Bars,
            Setting::Terminal
            | Setting::TerminalFont
            | Setting::TerminalFontSize
            | Setting::Renderer
            | Setting::Resolution
            | Setting::Scale
            | Setting::Screen => Category::Graphical,
            Setting::Size(..) => Category::Menus,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Setting::Scheme => "Colour scheme",
            Setting::Corners => "Window corners",
            Setting::Layout => "Layout of new workspaces",
            Setting::MasterRatio => "Master area share",
            Setting::Masters => "Windows in the master area",
            Setting::MasterSide => "Master area side",
            Setting::ScrollLines => "Mouse wheel scrolls",
            Setting::Sensitivity => "Mouse speed on a bare TTY",
            Setting::DisplayOff => "Display off after (TTY)",
            Setting::Suspend => "Suspend after",
            Setting::SuspendOnBattery => "Suspend on battery after",
            Setting::PopupPosition => "Popup position",
            Setting::FontSize => "Console font size (TTY)",
            Setting::BarIcons => "Top bar icons",
            Setting::Terminal => "Terminal",
            Setting::TerminalFont => "Font",
            Setting::TerminalFontSize => "Font size",
            Setting::Renderer => "Renderer",
            Setting::Resolution => "Screen resolution",
            Setting::Scale => "Screen scale",
            Setting::Screen => "Screen to set",
            Setting::Size(m, h) => match (m, h) {
                (MenuName::All, false) => "All menus: width",
                (MenuName::All, true) => "All menus: height",
                (MenuName::Launcher, false) => "Launcher width",
                (MenuName::Launcher, true) => "Launcher height",
                (MenuName::Windows, false) => "Windows menu width",
                (MenuName::Windows, true) => "Windows menu height",
                (MenuName::Power, false) => "Power menu width",
                (MenuName::Power, true) => "Power menu height",
                (MenuName::Help, false) => "Help menu width",
                (MenuName::Help, true) => "Help menu height",
                (MenuName::Settings, false) => "Settings menu width",
                (MenuName::Settings, true) => "Settings menu height",
            },
        }
    }

    fn place(self) -> (&'static str, &'static str) {
        match self {
            Setting::Scheme => ("colors", "scheme"),
            Setting::Corners => ("desktop", "corners"),
            Setting::Layout => ("layout", "default"),
            Setting::MasterRatio => ("layout", "master_ratio"),
            Setting::Masters => ("layout", "masters"),
            Setting::MasterSide => ("layout", "master_side"),
            Setting::ScrollLines => ("mouse", "scroll_lines"),
            Setting::Sensitivity => ("mouse", "sensitivity"),
            Setting::DisplayOff => ("idle", "display_off"),
            Setting::Suspend => ("idle", "suspend"),
            Setting::SuspendOnBattery => ("idle", "suspend_on_battery"),
            Setting::PopupPosition => ("notifications", "position"),
            Setting::FontSize => ("console", "size"),
            Setting::BarIcons => ("bar", "icons"),
            Setting::Terminal => ("graphical", "terminal"),
            Setting::TerminalFont => ("graphical", "font"),
            Setting::TerminalFontSize => ("graphical", "font_size"),
            Setting::Renderer => ("graphical", "renderer"),
            Setting::Resolution => ("graphical", "resolution"),
            Setting::Scale => ("graphical", "scale"),
            Setting::Screen => ("graphical", "output"),
            Setting::Size(m, h) => (m.table(), if h { "height" } else { "width" }),
        }
    }

    /// The edits that set this setting to `value`: one, or one per menu
    /// for every menu's size.
    fn edits(self, value: Option<Value>) -> Vec<Edit> {
        match self {
            Setting::Size(MenuName::All, h) => MenuName::ALL
                .iter()
                .map(|m| {
                    let (table, key) = Setting::Size(*m, h).place();
                    Edit {
                        table,
                        key,
                        value: value.clone(),
                    }
                })
                .collect(),
            _ => {
                let (table, key) = self.place();
                vec![Edit { table, key, value }]
            }
        }
    }

    /// The value in force, as the choices word it.
    fn current(self, cx: &Context) -> String {
        let c = &cx.config;
        match self {
            Setting::Scheme => c
                .color_settings
                .scheme
                .clone()
                .unwrap_or_else(|| DEFAULT_SCHEME.into()),
            Setting::Corners => match c.desktop.corners {
                Corners::Rounded => "rounded".into(),
                Corners::Square => "square".into(),
            },
            Setting::Layout => c.layout.default.name().into(),
            Setting::MasterRatio => format!("{} %", c.layout.master_ratio),
            Setting::Masters => c.layout.masters.to_string(),
            Setting::MasterSide => SIDES
                .iter()
                .find(|(s, _)| *s == c.layout.master_side)
                .map_or("left", |(_, n)| n)
                .into(),
            Setting::ScrollLines => lines(c.mouse.scroll_lines.into()),
            Setting::Sensitivity => speed((c.mouse.sensitivity * 100.0).round() as i64),
            Setting::DisplayOff => minutes(c.idle.display_off),
            Setting::Suspend => minutes(c.idle.suspend),
            Setting::SuspendOnBattery => match c.idle.suspend_on_battery {
                None => SAME.into(),
                Some(n) => minutes(n),
            },
            Setting::PopupPosition => POSITIONS
                .iter()
                .find(|(p, _)| *p == c.notifications.position)
                .map_or("top-right", |(_, n)| n)
                .into(),
            Setting::FontSize => font_size(c.console.size),
            Setting::BarIcons => c.bar.icons.name().into(),
            Setting::Terminal => c.graphical.terminal.clone(),
            Setting::TerminalFont => match c.graphical.font.as_str() {
                "" => TERMINAL_DEFAULT.into(),
                f => f.into(),
            },
            Setting::TerminalFontSize => points(c.graphical.font_size.into()),
            Setting::Renderer => c.graphical.renderer.name().into(),
            Setting::Resolution => resolution_word(c.graphical.resolution),
            Setting::Scale => scale_word((c.graphical.scale * 100.0).round() as i64),
            Setting::Screen => match c.graphical.output.as_str() {
                "" => ALL_SCREENS.into(),
                o => o.into(),
            },
            Setting::Size(MenuName::All, h) => {
                let words: Vec<String> = MenuName::ALL
                    .iter()
                    .map(|m| Setting::Size(*m, h).current(cx))
                    .collect();
                if words.iter().all(|w| *w == words[0]) {
                    words[0].clone()
                } else {
                    "not all the same".into()
                }
            }
            Setting::Size(m, h) => {
                let (w, ht) = m.size(c);
                dim_word(if h { ht } else { w })
            }
        }
    }

    fn choices(self, cx: &Context) -> Vec<Choice> {
        let s = |t: &str| (t.to_string(), Some(Value::Str(t.to_string())));
        let ints = |list: &[i64], word: fn(i64) -> String| -> Vec<Choice> {
            list.iter()
                .map(|&n| (word(n), Some(Value::Int(n))))
                .collect()
        };
        match self {
            Setting::Scheme => schemes(cx.dir.as_deref()).iter().map(|n| s(n)).collect(),
            Setting::Corners => vec![s("rounded"), s("square")],
            Setting::Layout => LAYOUTS.iter().map(|a| s(a.name())).collect(),
            Setting::MasterRatio => ints(&[30, 40, 50, 55, 60, 65, 70, 75], |n| format!("{n} %")),
            Setting::Masters => ints(&[0, 1, 2, 3, 4], |n| n.to_string()),
            Setting::MasterSide => SIDES.iter().map(|(_, n)| s(n)).collect(),
            Setting::ScrollLines => ints(&[1, 2, 3, 5, 10], lines),
            Setting::Sensitivity => [25, 50, 75, 100, 150, 200, 300]
                .iter()
                .map(|&n| (speed(n), Some(Value::Hundredths(n))))
                .collect(),
            Setting::DisplayOff => ints(&[0, 1, 2, 5, 10, 15, 30, 60], |n| minutes(n as u32)),
            Setting::Suspend => ints(&[0, 5, 10, 15, 20, 30, 45, 60, 120], |n| minutes(n as u32)),
            Setting::SuspendOnBattery => ints(&[0, 5, 10, 15, 20, 30, 60], |n| minutes(n as u32)),
            Setting::PopupPosition => POSITIONS.iter().map(|(_, n)| s(n)).collect(),
            Setting::FontSize => ints(&[0, 16, 20, 24, 28, 32], |n| font_size(n as u8)),
            Setting::BarIcons => Icons::ALL.iter().map(|i| s(i.name())).collect(),
            Setting::Terminal => std::iter::once("auto")
                .chain(crate::graphical::TERMINALS)
                .map(s)
                .collect(),
            Setting::TerminalFont => std::iter::once((TERMINAL_DEFAULT.to_string(), None))
                .chain(mono_fonts().into_iter().map(|f| s(&f)))
                .collect(),
            Setting::TerminalFontSize => {
                ints(&[0, 9, 10, 11, 12, 13, 14, 16, 18, 20, 24, 28, 32], points)
            }
            Setting::Renderer => crate::graphical::Renderer::ALL
                .iter()
                .map(|r| s(r.name()))
                .collect(),
            Setting::Resolution => resolutions(&cx.config.graphical.output)
                .into_iter()
                .map(|r| (resolution_word(r), Some(Value::Str(r.to_string()))))
                .collect(),
            Setting::Scale => [100, 125, 150, 175, 200, 250, 300]
                .iter()
                .map(|&n| (scale_word(n), Some(Value::Hundredths(n))))
                .collect(),
            Setting::Screen => {
                std::iter::once((ALL_SCREENS.to_string(), Some(Value::Str(String::new()))))
                    .chain(screens().into_iter().map(|n| s(&n)))
                    .collect()
            }
            Setting::Size(_, h) => {
                let cells: &[u16] = if h {
                    &[10, 15, 20, 25, 30, 40]
                } else {
                    &[40, 50, 60, 80, 100, 120]
                };
                std::iter::once(Dim::Auto)
                    .chain([30, 40, 50, 60, 70, 80, 90, 100].map(Dim::Percent))
                    .chain(cells.iter().map(|&n| Dim::Cells(n)))
                    .map(|d| (dim_word(d), Some(dim_value(d))))
                    .collect()
            }
        }
    }
}

const SAME: &str = "as when plugged in";

const ALL_SCREENS: &str = "every screen";

fn resolution_word(r: crate::display::Resolution) -> String {
    use crate::display::{Resolution, hz};
    match r {
        Resolution::Auto => "auto (the screen's own)".into(),
        Resolution::Size {
            width,
            height,
            refresh: None,
        } => format!("{width}x{height}"),
        Resolution::Size {
            width,
            height,
            refresh: Some(mhz),
        } => format!("{width}x{height} at {} Hz", hz(mhz)),
    }
}

fn scale_word(hundredths: i64) -> String {
    match hundredths {
        100 => "1x (normal)".into(),
        n => speed(n),
    }
}

/// The resolutions to offer: `auto`, then the modes of the screen (the
/// first one on, or `output`) in the login-screen session, else common
/// sizes.
fn resolutions(output: &str) -> Vec<crate::display::Resolution> {
    use crate::display::Resolution;
    let mut list = vec![Resolution::Auto];
    let modes: Vec<Resolution> = if crate::graphical::active() {
        crate::display::outputs()
            .and_then(Result::ok)
            .and_then(|outs| {
                outs.into_iter()
                    .find(|o| o.enabled && (output.is_empty() || o.name == output))
            })
            .map(|o| o.modes.iter().map(|m| m.resolution()).collect())
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    if modes.is_empty() {
        list.extend(
            [
                (3840, 2160),
                (2560, 1440),
                (1920, 1200),
                (1920, 1080),
                (1680, 1050),
                (1600, 900),
                (1440, 900),
                (1366, 768),
                (1280, 1024),
                (1280, 800),
                (1280, 720),
                (1024, 768),
            ]
            .map(|(width, height)| Resolution::Size {
                width,
                height,
                refresh: None,
            }),
        );
    } else {
        for m in modes {
            if !list.contains(&m) {
                list.push(m);
            }
        }
    }
    list
}

/// The screens' names in the login-screen session.
fn screens() -> Vec<String> {
    if !crate::graphical::active() {
        return Vec::new();
    }
    crate::display::outputs()
        .and_then(Result::ok)
        .map(|outs| outs.into_iter().map(|o| o.name).collect())
        .unwrap_or_default()
}

/// The resolution page also takes one typed in, such as 1600x900 or
/// 1920x1080@75.
fn resolution_input(cx: &Context) -> Input {
    let words: Vec<String> = Setting::Resolution
        .choices(cx)
        .into_iter()
        .map(|(w, _)| w)
        .collect();
    let typed = move |text: &str| {
        let r = crate::display::Resolution::parse(text)
            .ok()
            .filter(|_| !text.trim().is_empty())?;
        let word = resolution_word(r);
        if words.contains(&word) {
            return None;
        }
        Some(MenuItem::new(
            format!("Use {word}"),
            "Enter",
            settings(Action::Set {
                edits: Setting::Resolution.edits(Some(Value::Str(r.to_string()))),
                then: Page::Category(Category::Graphical),
                pick: Setting::Resolution.label().into(),
            }),
        ))
    };
    ("Type one (e.g. 1600x900):", String::new(), Box::new(typed))
}

const TERMINAL_DEFAULT: &str = "a Nerd Font if installed, else the terminal's default";

fn points(n: i64) -> String {
    if n == 0 {
        TERMINAL_DEFAULT.into()
    } else {
        format!("{n} pt")
    }
}

/// The monospace font families installed, from fontconfig.
fn mono_fonts() -> Vec<String> {
    let Ok(out) = std::process::Command::new("fc-list")
        .args([":spacing=mono", "family"])
        .stderr(std::process::Stdio::null())
        .output()
    else {
        return Vec::new();
    };
    let mut fonts: Vec<String> = String::from_utf8_lossy(&out.stdout)
        .lines()
        // "DejaVu Sans Mono,DejaVu Sans Mono Book": the first name.
        .filter_map(|l| l.split(',').next())
        .map(|f| f.trim().replace("\\-", "-"))
        .filter(|f| !f.is_empty())
        .collect();
    fonts.sort_by_key(|f| f.to_lowercase());
    fonts.dedup();
    fonts
}

fn lines(n: i64) -> String {
    if n == 1 {
        "1 line".into()
    } else {
        format!("{n} lines")
    }
}

fn font_size(n: u8) -> String {
    if n == 0 {
        "as set in the file".into()
    } else {
        format!("{n} pixels")
    }
}

/// The colour schemes there are: the built-in ones, then any other file
/// in `colors/` next to the config.
pub fn schemes(dir: Option<&Path>) -> Vec<String> {
    let mut out: Vec<String> = BUILTIN_SCHEMES.iter().map(|(n, _)| n.to_string()).collect();
    let mut own = Vec::new();
    if let Some(dir) = dir
        && let Ok(entries) = std::fs::read_dir(crate::config::schemes_dir(dir))
    {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|e| e == "toml")
                && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
                && !out.iter().any(|n| n == stem)
            {
                own.push(stem.to_string());
            }
        }
    }
    own.sort();
    out.extend(own);
    out
}

/// Every line of every category, in order.
fn rows(cx: &Context) -> Vec<(Category, Row)> {
    use Category as C;
    let c = &cx.config;
    let toggle = |label, on, table, key| Row::Toggle {
        label,
        on,
        table,
        key,
    };
    let mut out = vec![
        (C::Appearance, Row::Choose(Setting::Scheme)),
        (C::Appearance, Row::Schemes),
        (C::Appearance, Row::Choose(Setting::Corners)),
        (C::Bars, toggle("Top bar", c.bar.show, "bar", "show")),
        (C::Bars, Row::Modules),
        (C::Bars, Row::Choose(Setting::BarIcons)),
        (
            C::Bars,
            toggle(
                "Shortcut bar",
                c.desktop.bottom_bar,
                "desktop",
                "bottom_bar",
            ),
        ),
        (C::Layout, Row::Choose(Setting::Layout)),
        (C::Layout, Row::Choose(Setting::MasterRatio)),
        (C::Layout, Row::Choose(Setting::Masters)),
        (C::Layout, Row::Choose(Setting::MasterSide)),
        (
            C::Mouse,
            toggle("Use the mouse", c.mouse.enable, "mouse", "enable"),
        ),
        (C::Mouse, Row::Choose(Setting::ScrollLines)),
        (C::Mouse, Row::Choose(Setting::Sensitivity)),
        (C::Idle, Row::Choose(Setting::DisplayOff)),
        (C::Idle, Row::Choose(Setting::Suspend)),
        (C::Idle, Row::Choose(Setting::SuspendOnBattery)),
        (
            C::Notifications,
            toggle("Popups", c.notifications.enable, "notifications", "enable"),
        ),
        (C::Notifications, Row::Choose(Setting::PopupPosition)),
        (C::Console, Row::Choose(Setting::FontSize)),
        (
            C::Console,
            toggle(
                PALETTE_TOGGLE,
                c.colors.console.enable,
                "colors.console",
                "enable",
            ),
        ),
        (C::Console, Row::Palette),
        (C::Graphical, Row::Choose(Setting::Terminal)),
        (C::Graphical, Row::Choose(Setting::TerminalFont)),
        (C::Graphical, Row::Choose(Setting::TerminalFontSize)),
        (C::Graphical, Row::Choose(Setting::Renderer)),
        (C::Graphical, Row::Choose(Setting::Resolution)),
        (C::Graphical, Row::Choose(Setting::Scale)),
        (C::Graphical, Row::Choose(Setting::Screen)),
    ];
    for m in std::iter::once(MenuName::All).chain(MenuName::ALL) {
        for h in [false, true] {
            out.push((C::Menus, Row::Choose(Setting::Size(m, h))));
        }
    }
    out
}

const MODULES_LABEL: &str = "Top bar modules";
const EDIT_LABEL: &str = "Edit the config file";
const RELOAD_LABEL: &str = "Read the config file again";

/// Where a module sits: 0 left, 1 center, 2 right; `None` off.
fn side_of(cx: &Context, m: Module) -> Option<usize> {
    let b = &cx.config.bar;
    [&b.left, &b.center, &b.right]
        .iter()
        .position(|side| side.contains(&m))
}

fn module_label(m: Module) -> String {
    let name = m.name();
    let mut chars = name.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// The edits that put `m` on `side` (0 to 2), or take it off the bar.
fn place_module(cx: &Context, m: Module, side: Option<usize>) -> Vec<Edit> {
    let b = &cx.config.bar;
    let old = [&b.left, &b.center, &b.right];
    let mut new: Vec<Vec<Module>> = old
        .iter()
        .map(|list| list.iter().copied().filter(|x| *x != m).collect())
        .collect();
    if let Some(side) = side {
        let rank = |x: &Module| MODULE_ORDER.iter().position(|o| o == x).unwrap_or(0);
        let list = &mut new[side];
        let at = list
            .iter()
            .position(|x| rank(x) > rank(&m))
            .unwrap_or(list.len());
        list.insert(at, m);
    }
    let keys = ["left", "center", "right"];
    (0..3)
        .filter(|&i| new[i] != *old[i])
        .map(|i| {
            Edit::set(
                "bar",
                keys[i],
                Value::List(new[i].iter().map(|x| x.name().to_string()).collect()),
            )
        })
        .collect()
}

/// The editor that opens the config file: `$VISUAL`, `$EDITOR`, else the
/// first of nano, vim, vi that is installed.
fn editor() -> Vec<String> {
    for var in ["VISUAL", "EDITOR"] {
        if let Ok(v) = std::env::var(var) {
            let argv = super::common::split(&v);
            if !argv.is_empty() {
                return argv;
            }
        }
    }
    let dirs = super::launcher::path_dirs();
    for name in ["nano", "vim", "vi"] {
        if super::launcher::installed(name, &dirs) {
            return vec![name.into()];
        }
    }
    vec!["vi".into()]
}

fn settings(action: Action) -> MenuAction {
    MenuAction::Settings(action)
}

/// Build a page of the settings menu, with the item labelled `pick`
/// picked.
pub fn menu(cx: &Context, page: Page, pick: Option<&str>) -> Menu {
    let (title, items, input) = match &page {
        Page::Field(i, field) => input_page(cx, *i, *field),
        Page::AddName => add_name_page(),
        Page::AddCommand(name) => add_command_page(cx, name),
        Page::NewScheme => new_scheme_page(cx),
        Page::RenameScheme(name) => rename_scheme_page(cx, name),
        Page::Color(scheme, entry, bg) => {
            let (title, items) = list_page(cx, &page);
            (title, items, Some(color_input(cx, scheme, entry, *bg)))
        }
        Page::PaletteColor(scheme, key) => {
            let (title, items) = list_page(cx, &page);
            (title, items, Some(palette_input(cx, scheme, key)))
        }
        Page::CustomCommand(n) => custom_command_page(cx, *n),
        Page::ClickCommand(m, b) => click_command_page(cx, *m, *b),
        Page::ModuleIcon(m, label) => module_icon_page(cx, *m, *label),
        Page::PressCustom(i) => {
            return base_menu(cx, "Settings: key for a custom shortcut".into(), Vec::new())
                .with_capture(
                    "Press the new key (Esc cancels)",
                    press_custom(cx, Some(*i), None),
                )
                .with_back(settings(Action::Open(Page::Custom(*i), None)));
        }
        Page::AddCustomKey(cmd, how, name) => {
            return base_menu(cx, "Settings: key for the new shortcut".into(), Vec::new())
                .with_capture(
                    "Press its key (Esc cancels)",
                    press_custom(cx, None, Some((cmd.clone(), *how, name.clone()))),
                )
                .with_back(settings(Action::Open(
                    Page::AddCustomHow(cmd.clone(), name.clone()),
                    None,
                )));
        }
        Page::PressKey(name, add) => {
            return base_menu(cx, press_key_title(name), Vec::new())
                .with_capture("Press the new key (Esc cancels)", press_key(cx, name, *add))
                .with_back(settings(Action::Open(Page::Key(name), None)));
        }
        Page::Choose(Setting::Resolution) => {
            let (title, items) = list_page(cx, &page);
            (title, items, Some(resolution_input(cx)))
        }
        Page::Choose(setting @ Setting::Size(..)) => {
            let (title, items) = list_page(cx, &page);
            (title, items, Some(size_input(cx, *setting)))
        }
        _ => {
            let (title, items) = list_page(cx, &page);
            (title, items, None)
        }
    };
    let pick = match (&page, pick) {
        (_, Some(p)) => Some(p.to_string()),
        (Page::Choose(s), None) => Some(s.current(cx)),
        (Page::Color(scheme, entry, bg), None) => {
            let spec = scheme_spec(cx, scheme, entry);
            let now = if *bg { spec.bg } else { spec.fg };
            Some(now.unwrap_or_else(|| "not set".into()))
        }
        (Page::PaletteColor(scheme, key), None) => {
            Some(palette_value(cx, scheme, key).unwrap_or_else(|| "not set".into()))
        }
        _ => None,
    };
    let mut menu = base_menu(cx, title, items);
    if let Some((prompt, text, typed)) = input {
        menu = menu.with_typed(typed).with_input(prompt, text);
    }
    if let Some(back) = page.back() {
        let label = match &page {
            Page::Choose(s) => Some(s.label().to_string()),
            Page::Modules => Some(MODULES_LABEL.to_string()),
            Page::Module(m) => Some(module_label(*m)),
            Page::Click(_, b) => Some(b.label().to_string()),
            Page::ModuleIcon(_, label) => Some(icon_row_label(*label).to_string()),
            Page::ClickCommand(..) => Some(CLICK_EXEC_LABEL.to_string()),
            Page::ClickHow(..) => None,
            Page::Category(c) => Some(c.label().to_string()),
            Page::App(i) => app_name(cx, *i),
            Page::Field(_, f) => Some(f.label().to_string()),
            Page::AddName => Some(ADD_LABEL.to_string()),
            Page::Key(name) => Some(describe_key(name)),
            Page::Custom(i) => cx.config.keys.custom.get(*i).map(custom_label),
            Page::CustomCommand(None) => Some(ADD_CUSTOM_LABEL.to_string()),
            Page::CustomCommand(Some(_)) => Some("Command".to_string()),
            Page::CustomHow(_) => Some("Opens".to_string()),
            Page::AddCustomHow(..) => None,
            Page::PressCustom(_) | Page::AddCustomKey(..) => None,
            Page::Schemes => Some(SCHEMES_LABEL.to_string()),
            Page::Scheme(s) => Some(s.clone()),
            Page::Entry(_, e) => Some(e.clone()),
            Page::Color(_, _, bg) => Some(color_label(*bg).to_string()),
            Page::Palette(_) => Some(PALETTE_LABEL.to_string()),
            Page::PaletteColor(_, key) => Some(key.to_string()),
            Page::NewScheme => Some(NEW_SCHEME_LABEL.to_string()),
            Page::RenameScheme(_) => Some("Rename".to_string()),
            Page::AddCommand(_) | Page::PressKey(..) | Page::Main => None,
        };
        menu = menu.with_back(settings(Action::Open(back, label)));
    }
    if let Some(pick) = pick {
        menu.select_label(&pick);
    }
    menu
}

/// A menu with the settings menu's size and colours.
fn base_menu(cx: &Context, title: String, items: Vec<MenuItem>) -> Menu {
    Menu::new(title, items)
        .with_size(MenuSize {
            width: cx.look.width,
            height: cx.look.height,
        })
        .with_colors(cx.look.colors)
}

/// What a text page asks for: the prompt, the text it starts with, and
/// what makes the item to pick from what is typed.
type Input = (&'static str, String, Box<dyn Fn(&str) -> Option<MenuItem>>);

/// A page that is a list to pick from.
fn list_page(cx: &Context, page: &Page) -> (String, Vec<MenuItem>) {
    match *page {
        Page::Main => ("Settings".to_string(), main_items(cx)),
        Page::Category(Category::Apps) => (
            format!("Settings: {}", Category::Apps.label()),
            apps_items(cx),
        ),
        Page::App(i) => app_page(cx, i),
        Page::Category(Category::Keys) => (
            format!("Settings: {}", Category::Keys.label()),
            keys_items(cx),
        ),
        Page::Key(name) => key_page(cx, name),
        Page::Custom(i) => custom_page(cx, i),
        Page::CustomHow(i) => custom_how_page(cx, Some(i), String::new(), String::new()),
        Page::AddCustomHow(ref cmd, ref name) => {
            custom_how_page(cx, None, cmd.clone(), name.clone())
        }
        Page::Click(m, b) => click_page(cx, m, b),
        Page::ClickHow(m, b, ref cmd) => click_how_page(m, b, cmd),
        Page::CustomCommand(_)
        | Page::PressCustom(_)
        | Page::AddCustomKey(..)
        | Page::ClickCommand(..)
        | Page::ModuleIcon(..) => (String::new(), Vec::new()),
        Page::Schemes => schemes_page(cx),
        Page::Scheme(ref name) => scheme_page(cx, name),
        Page::Entry(ref scheme, ref entry) => entry_page(cx, scheme, entry),
        Page::Color(ref scheme, ref entry, bg) => color_page(cx, scheme, entry, bg),
        Page::Palette(ref scheme) => palette_page(cx, scheme),
        Page::PaletteColor(ref scheme, key) => palette_color_page(cx, scheme, key),
        Page::NewScheme | Page::RenameScheme(_) => (String::new(), Vec::new()),
        Page::PressKey(..) => (String::new(), Vec::new()),
        Page::Field(..) | Page::AddName | Page::AddCommand(_) => (String::new(), Vec::new()),
        Page::Category(cat) => (
            format!("Settings: {}", cat.label()),
            rows(cx)
                .into_iter()
                .filter(|(c, _)| *c == cat)
                .map(|(c, row)| row_item(cx, c, row))
                .collect(),
        ),
        Page::Choose(setting) => {
            let now = setting.current(cx);
            let items = setting
                .choices(cx)
                .into_iter()
                .map(|(label, value)| {
                    let detail = if label == now { "in use" } else { "" };
                    MenuItem::new(
                        label,
                        detail,
                        settings(Action::Set {
                            edits: setting.edits(value),
                            then: Page::Category(setting.category()),
                            pick: setting.label().into(),
                        }),
                    )
                })
                .collect();
            (format!("Settings: {}", setting.label()), items)
        }
        Page::Modules => {
            let items = MODULE_ORDER
                .iter()
                .map(|&m| {
                    let at = side_of(cx, m).map_or("off", |i| SIDE_NAMES[i]);
                    MenuItem::new(
                        module_label(m),
                        at,
                        settings(Action::Open(Page::Module(m), Some(at.into()))),
                    )
                })
                .collect();
            (format!("Settings: {MODULES_LABEL}"), items)
        }
        Page::Module(m) => {
            let now = side_of(cx, m);
            let items = (0..3)
                .map(Some)
                .chain([None])
                .map(|side| {
                    let label = side.map_or("off", |i| SIDE_NAMES[i]);
                    let detail = if side == now { "in use" } else { "" };
                    MenuItem::new(
                        label,
                        detail,
                        settings(Action::Set {
                            edits: place_module(cx, m, side),
                            then: Page::Modules,
                            pick: module_label(m),
                        }),
                    )
                })
                .chain(icon_rows(cx, m))
                .chain(Button::ALL.iter().map(|&b| {
                    MenuItem::new(
                        b.label(),
                        click_about(cx, m, b),
                        settings(Action::Open(Page::Click(m, b), None)),
                    )
                }))
                .collect();
            (format!("Settings: {} module", module_label(m)), items)
        }
    }
}

fn icon_row_label(label: bool) -> &'static str {
    if label {
        "Text label"
    } else {
        "Nerd Font icon"
    }
}

/// A module's icon and text label rows; none for a module without an
/// icon.
fn icon_rows(cx: &Context, m: Module) -> Vec<MenuItem> {
    let (Some((icon, label)), Some(text)) = (cx.config.bar.icon_label(m), m.text_label()) else {
        return Vec::new();
    };
    let icon = if icon.is_empty() {
        "termos's".to_string()
    } else {
        icon.to_string()
    };
    let label = match (label.is_empty(), text.is_empty()) {
        (false, _) => label.to_string(),
        (true, true) => "none".to_string(),
        (true, false) => text.to_string(),
    };
    [(false, icon), (true, label)]
        .into_iter()
        .map(|(is_label, now)| {
            MenuItem::new(
                icon_row_label(is_label),
                now,
                settings(Action::Open(Page::ModuleIcon(m, is_label), None)),
            )
        })
        .collect()
}

/// Type a module's Nerd Font icon or its text label. Empty goes back to
/// termos's own.
fn module_icon_page(
    cx: &Context,
    m: Module,
    label: bool,
) -> (String, Vec<MenuItem>, Option<Input>) {
    let Some((icon, text)) = cx.config.bar.icon_label(m) else {
        return ("Settings: this module has no icon".into(), Vec::new(), None);
    };
    let now = if label { text } else { icon }.to_string();
    let key = if label { "label" } else { "icon" };
    let table = m.table();
    let typed = move |typed: &str| {
        let (shown, value) = if typed.is_empty() {
            ("Save: termos's own".to_string(), None)
        } else {
            (
                format!("Save: {typed}"),
                Some(Value::Str(typed.to_string())),
            )
        };
        Some(MenuItem::new(
            shown,
            "Enter",
            settings(Action::Set {
                edits: vec![Edit { table, key, value }],
                then: Page::Module(m),
                pick: icon_row_label(label).into(),
            }),
        ))
    };
    let (title, prompt) = if label {
        (
            format!(
                "Settings: {} label without Nerd Font icons",
                module_label(m)
            ),
            "Label:",
        )
    } else {
        (
            format!("Settings: {} Nerd Font icon (paste one)", module_label(m)),
            "Icon:",
        )
    };
    (title, Vec::new(), Some((prompt, now, Box::new(typed))))
}

const SCHEMES_LABEL: &str = "Edit colour schemes";
const NEW_SCHEME_LABEL: &str = "New colour scheme";
const USE_LABEL: &str = "Use this scheme";

/// The colour entries a scheme has, with what each colours, in the order
/// of the default scheme's file (its comments say what each is).
fn entries() -> &'static [(String, String)] {
    static ENTRIES: std::sync::OnceLock<Vec<(String, String)>> = std::sync::OnceLock::new();
    ENTRIES.get_or_init(|| {
        let doc: DocumentMut = BUILTIN_SCHEMES[0]
            .1
            .parse()
            .expect("the default scheme parses");
        doc.iter()
            .map(|(key, item)| {
                let about = item
                    .as_value()
                    .and_then(|v| v.decor().suffix())
                    .and_then(|s| s.as_str())
                    .map(|s| s.trim().trim_start_matches('#').trim().to_string())
                    .unwrap_or_default();
                (key.to_string(), about)
            })
            .collect()
    })
}

fn entry_about(entry: &str) -> String {
    entries()
        .iter()
        .find(|(n, _)| n == entry)
        .map(|(_, a)| a.clone())
        .unwrap_or_default()
}

/// A colour scheme's file, where termos looks for it.
fn scheme_path(cx: &Context, name: &str) -> Option<PathBuf> {
    let dir = cx.dir.as_deref()?;
    Some(crate::config::schemes_dir(dir).join(format!("{name}.toml")))
}

fn builtin_scheme(name: &str) -> Option<&'static str> {
    BUILTIN_SCHEMES
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, t)| *t)
}

/// A colour scheme's text: its file, else the built-in one.
fn scheme_text(cx: &Context, name: &str) -> Option<String> {
    scheme_path(cx, name)
        .and_then(|p| std::fs::read_to_string(p).ok())
        .or_else(|| builtin_scheme(name).map(str::to_string))
}

/// Every entry of a scheme as written (an entry the file leaves out has
/// the default scheme's).
fn scheme_specs(cx: &Context, name: &str) -> Vec<(String, Spec)> {
    let doc: Option<DocumentMut> = scheme_text(cx, name).and_then(|t| t.parse().ok());
    let default: DocumentMut = BUILTIN_SCHEMES[0]
        .1
        .parse()
        .expect("the default scheme parses");
    entries()
        .iter()
        .map(|(entry, _)| {
            let item = doc
                .as_ref()
                .and_then(|d| d.get(entry))
                .or_else(|| default.get(entry));
            (entry.clone(), item.map(Spec::read).unwrap_or_default())
        })
        .collect()
}

fn scheme_spec(cx: &Context, scheme: &str, entry: &str) -> Spec {
    scheme_specs(cx, scheme)
        .into_iter()
        .find(|(e, _)| e == entry)
        .map(|(_, s)| s)
        .unwrap_or_default()
}

fn in_use(cx: &Context) -> String {
    Setting::Scheme.current(cx)
}

/// The schemes: make a new one, or pick one to edit.
fn schemes_page(cx: &Context) -> (String, Vec<MenuItem>) {
    let now = in_use(cx);
    let mut items = vec![MenuItem::new(
        NEW_SCHEME_LABEL,
        format!("a copy of {now}"),
        settings(Action::Open(Page::NewScheme, None)),
    )];
    if cx.dir.is_none() {
        items.clear();
    }
    for name in schemes(cx.dir.as_deref()) {
        let mut detail = String::new();
        if name == now {
            detail.push_str("in use");
        }
        let own = scheme_path(cx, &name).is_some_and(|p| p.exists());
        if !own {
            if !detail.is_empty() {
                detail.push_str(", ");
            }
            detail.push_str("built in: saved to colors/ when changed");
        }
        items.push(MenuItem::new(
            name.clone(),
            detail,
            settings(Action::Open(Page::Scheme(name), None)),
        ));
    }
    (format!("Settings: {SCHEMES_LABEL}"), items)
}

/// One scheme: use it, then every colour entry.
fn scheme_page(cx: &Context, name: &str) -> (String, Vec<MenuItem>) {
    let mut items = Vec::new();
    if in_use(cx) != name {
        items.push(MenuItem::new(
            USE_LABEL,
            "changes show at once while it is in use",
            settings(Action::Set {
                edits: vec![Edit::set("colors", "scheme", Value::Str(name.into()))],
                then: Page::Scheme(name.into()),
                pick: USE_LABEL.into(),
            }),
        ));
    }
    let own = scheme_path(cx, name).is_some_and(|p| p.exists());
    if own && builtin_scheme(name).is_none() {
        items.push(MenuItem::new(
            "Rename",
            "",
            settings(Action::Open(Page::RenameScheme(name.into()), None)),
        ));
        let mut remove = MenuItem::new(
            "Remove",
            if in_use(cx) == name {
                "the default scheme is used then"
            } else {
                ""
            },
            settings(Action::RemoveScheme(name.into())),
        );
        remove.confirm = Some(format!("Remove the colour scheme {name}?"));
        items.push(remove);
    } else if own {
        let mut reset = MenuItem::new(
            "Reset to the built-in colours",
            "undoes your changes",
            settings(Action::RemoveScheme(name.into())),
        );
        reset.confirm = Some(format!("Undo every change to {name}?"));
        items.push(reset);
    }
    if cx.dir.is_some() {
        let set = palette_values(cx, name)
            .iter()
            .filter(|(_, v)| v.is_some())
            .count();
        items.push(MenuItem::new(
            PALETTE_LABEL,
            match set {
                0 => "none: the console's own colours".to_string(),
                n => format!("{n} of {} colours set", CONSOLE_ENTRIES.len()),
            },
            settings(Action::Open(Page::Palette(name.into()), None)),
        ));
        for (entry, spec) in scheme_specs(cx, name) {
            items.push(MenuItem::new(
                entry.clone(),
                spec.words(),
                settings(Action::Open(Page::Entry(name.into(), entry), None)),
            ));
        }
    }
    (format!("Settings: colour scheme {name}"), items)
}

fn color_label(bg: bool) -> &'static str {
    if bg { "Background" } else { "Text colour" }
}

/// Write `spec` as `entry` of `scheme`, then show `then`.
fn set_spec(scheme: &str, entry: &str, spec: Spec, then: Page, pick: &str) -> MenuAction {
    // Entry names come from the default scheme, so they live as long as
    // termos does.
    let key = entries()
        .iter()
        .find(|(n, _)| n == entry)
        .map_or("", |(n, _)| n.as_str());
    settings(Action::SetScheme {
        scheme: scheme.into(),
        edits: vec![Edit::set("", key, Value::Style(spec))],
        then,
        pick: pick.into(),
    })
}

/// One colour entry: its text colour, background, bold, reversed.
fn entry_page(cx: &Context, scheme: &str, entry: &str) -> (String, Vec<MenuItem>) {
    let spec = scheme_spec(cx, scheme, entry);
    let here = Page::Entry(scheme.into(), entry.into());
    let color = |bg: bool, now: &Option<String>| {
        MenuItem::new(
            color_label(bg),
            now.clone().unwrap_or_else(|| "not set".into()),
            settings(Action::Open(
                Page::Color(scheme.into(), entry.into(), bg),
                None,
            )),
        )
    };
    let toggle = |label: &str, on: bool, flip: fn(&mut Spec)| {
        let mut new = spec.clone();
        flip(&mut new);
        MenuItem::new(
            label,
            on_off(on),
            set_spec(scheme, entry, new, here.clone(), label),
        )
    };
    let items = vec![
        color(false, &spec.fg),
        color(true, &spec.bg),
        toggle("Bold", spec.bold, |s| s.bold = !s.bold),
        toggle("Reversed", spec.reverse, |s| s.reverse = !s.reverse),
    ];
    let about = entry_about(entry);
    let title = if about.is_empty() {
        format!("Settings: {scheme}: {entry}")
    } else {
        format!("Settings: {scheme}: {entry} ({about})")
    };
    (title, items)
}

/// The base colours, as the scheme files name them.
const BASE_COLORS: [&str; 17] = [
    "default",
    "black",
    "red",
    "green",
    "yellow",
    "blue",
    "magenta",
    "cyan",
    "gray",
    "dark-gray",
    "light-red",
    "light-green",
    "light-yellow",
    "light-blue",
    "light-magenta",
    "light-cyan",
    "white",
];

/// Pick a text colour or background: not set, a base colour, or (typed)
/// any other.
fn color_page(cx: &Context, scheme: &str, entry: &str, bg: bool) -> (String, Vec<MenuItem>) {
    let spec = scheme_spec(cx, scheme, entry);
    let now = if bg { &spec.bg } else { &spec.fg };
    let back = Page::Entry(scheme.into(), entry.into());
    let label = color_label(bg);
    let with = |c: Option<String>| {
        let mut new = spec.clone();
        if bg {
            new.bg = c;
        } else {
            new.fg = c;
        }
        set_spec(scheme, entry, new, back.clone(), label)
    };
    let mut items = vec![MenuItem::new(
        "not set",
        if now.is_none() {
            "in use".to_string()
        } else {
            "the colour underneath shows".to_string()
        },
        with(None),
    )];
    for c in BASE_COLORS {
        let detail = match (now.as_deref() == Some(c), c) {
            (true, _) => "in use",
            (false, "default") => "the terminal's own colour",
            _ => "",
        };
        items.push(MenuItem::new(c, detail, with(Some(c.into()))));
    }
    if let Some(c) = now
        && !BASE_COLORS.contains(&c.as_str())
    {
        items.push(MenuItem::new(c.clone(), "in use", with(Some(c.clone()))));
    }
    (format!("Settings: {scheme}: {entry}: {label}"), items)
}

/// A colour typed in: `#rrggbb` or a palette number.
fn color_input(cx: &Context, scheme: &str, entry: &str, bg: bool) -> Input {
    let spec = scheme_spec(cx, scheme, entry);
    let (scheme, entry) = (scheme.to_string(), entry.to_string());
    let typed = move |text: &str| {
        let custom = text.starts_with('#') || text.parse::<u8>().is_ok();
        if !custom || crate::config::parse_color(text).is_err() {
            return None;
        }
        let mut new = spec.clone();
        if bg {
            new.bg = Some(text.to_lowercase());
        } else {
            new.fg = Some(text.to_lowercase());
        }
        Some(MenuItem::new(
            format!("Use {}", text.to_lowercase()),
            "Enter",
            set_spec(
                &scheme,
                &entry,
                new,
                Page::Entry(scheme.clone(), entry.clone()),
                color_label(bg),
            ),
        ))
    };
    (
        "Search, or type #rrggbb or 0-255:",
        String::new(),
        Box::new(typed),
    )
}

const PALETTE_LABEL: &str = "Console colours (TTY)";
const PALETTE_TOGGLE: &str = "Load the scheme's console colours";
const EDIT_PALETTE_LABEL: &str = "Edit the console colours";
const CLEAR_PALETTE_LABEL: &str = "Remove the console colours";

/// What a base colour is, in the scheme files' words.
fn palette_about(key: &str) -> String {
    let i = CONSOLE_ENTRIES.iter().position(|k| *k == key).unwrap_or(0);
    let name = BASE_COLORS.get(i + 1).copied().unwrap_or("");
    format!("colour {i}, \"{name}\"")
}

/// The console colours a scheme has: each entry's colour as written, if
/// set. A file without `[console]` has the built-in scheme's of that
/// name, as termos uses those for it.
fn palette_values(cx: &Context, name: &str) -> Vec<(&'static str, Option<String>)> {
    let doc: Option<DocumentMut> = scheme_text(cx, name).and_then(|t| t.parse().ok());
    let builtin: Option<DocumentMut> = builtin_scheme(name).and_then(|t| t.parse().ok());
    let table = doc
        .as_ref()
        .and_then(|d| d.get("console"))
        .or_else(|| builtin.as_ref().and_then(|d| d.get("console")))
        .and_then(Item::as_table_like);
    CONSOLE_ENTRIES
        .iter()
        .map(|&key| {
            let value = table
                .and_then(|t| t.get(key))
                .and_then(|item| match item.as_value()? {
                    TomlValue::String(s) => Some(s.value().clone()),
                    TomlValue::Integer(n) => Some(n.value().to_string()),
                    _ => None,
                });
            (key, value)
        })
        .collect()
}

fn palette_value(cx: &Context, scheme: &str, key: &str) -> Option<String> {
    palette_values(cx, scheme)
        .into_iter()
        .find(|(k, _)| *k == key)
        .and_then(|(_, v)| v)
}

/// Write console colour `key` of `scheme` (`None` takes it out). Every
/// other colour is written as `base` has it, so a file that had none of
/// its own keeps the built-in ones.
fn set_palette(
    base: &[(&'static str, Option<String>)],
    scheme: &str,
    key: &'static str,
    value: Option<String>,
) -> MenuAction {
    let edits = base
        .iter()
        .map(|(k, v)| Edit {
            table: "console",
            key: k,
            value: if *k == key { value.clone() } else { v.clone() }.map(Value::Str),
        })
        .collect();
    settings(Action::SetScheme {
        scheme: scheme.into(),
        edits,
        then: Page::Palette(scheme.into()),
        pick: key.into(),
    })
}

/// A scheme's console colours: each base colour, and remove them all.
fn palette_page(cx: &Context, scheme: &str) -> (String, Vec<MenuItem>) {
    let values = palette_values(cx, scheme);
    let mut items = Vec::new();
    if !cx.config.colors.console.enable {
        items.push(MenuItem::new(
            "Turn the console colours on",
            "they are off: the console keeps its own",
            settings(Action::Set {
                edits: vec![Edit::set("colors.console", "enable", Value::Bool(true))],
                then: Page::Palette(scheme.into()),
                pick: CONSOLE_ENTRIES[0].into(),
            }),
        ));
    }
    for (key, value) in &values {
        let detail = match value {
            Some(v) => format!("{v}  ({})", palette_about(key)),
            None => format!("the console's own ({})", palette_about(key)),
        };
        items.push(MenuItem::new(
            *key,
            detail,
            settings(Action::Open(Page::PaletteColor(scheme.into(), key), None)),
        ));
    }
    // A built-in scheme's file without them gets the built-in ones, so
    // there removing only resets: the toggle turns them off instead.
    if builtin_scheme(scheme).is_none() && values.iter().any(|(_, v)| v.is_some()) {
        let mut clear = MenuItem::new(
            CLEAR_PALETTE_LABEL,
            "the console's own colours show",
            settings(Action::SetScheme {
                scheme: scheme.into(),
                edits: vec![Edit {
                    table: "",
                    key: "console",
                    value: None,
                }],
                then: Page::Palette(scheme.into()),
                pick: CONSOLE_ENTRIES[0].into(),
            }),
        );
        clear.confirm = Some(format!("Remove every console colour of {scheme}?"));
        items.push(clear);
    }
    (format!("Settings: {scheme}: {PALETTE_LABEL}"), items)
}

/// Pick one console colour: not set, or (typed) `#rrggbb` / 0-255.
fn palette_color_page(cx: &Context, scheme: &str, key: &'static str) -> (String, Vec<MenuItem>) {
    let now = palette_value(cx, scheme, key);
    let base = palette_values(cx, scheme);
    let mut items = vec![MenuItem::new(
        "not set",
        if now.is_none() {
            "in use"
        } else {
            "the console's own colour"
        },
        set_palette(&base, scheme, key, None),
    )];
    if let Some(c) = now {
        items.push(MenuItem::new(
            c.clone(),
            "in use",
            set_palette(&base, scheme, key, Some(c)),
        ));
    }
    (
        format!("Settings: {scheme}: {key} ({})", palette_about(key)),
        items,
    )
}

/// A console colour typed in: `#rrggbb` or a palette number.
fn palette_input(cx: &Context, scheme: &str, key: &'static str) -> Input {
    let base = palette_values(cx, scheme);
    let scheme = scheme.to_string();
    let typed = move |text: &str| {
        let custom = text.starts_with('#') || text.parse::<u8>().is_ok();
        if !custom || crate::config::parse_color(text).is_err() {
            return None;
        }
        let c = text.to_lowercase();
        Some(MenuItem::new(
            format!("Use {c}"),
            "Enter",
            set_palette(&base, &scheme, key, Some(c)),
        ))
    };
    ("Type #rrggbb or 0-255:", String::new(), Box::new(typed))
}

/// Type a name for a new scheme, a copy of the one in use.
fn new_scheme_page(cx: &Context) -> (String, Vec<MenuItem>, Option<Input>) {
    let from = in_use(cx);
    let taken = schemes(cx.dir.as_deref());
    let typed = move |text: &str| {
        let name = text.trim();
        if name.is_empty() {
            return None;
        }
        if name.contains(['/', '\\']) || name.starts_with('.') {
            return Some(MenuItem::new(
                "A name without / or a leading dot",
                "",
                settings(Action::Fail(format!("`{name}` can't be a scheme name"))),
            ));
        }
        if taken.iter().any(|n| n == name) {
            return Some(MenuItem::new(
                format!("{name} is taken"),
                "pick another name",
                settings(Action::Fail(format!(
                    "there is a scheme called {name} already"
                ))),
            ));
        }
        Some(MenuItem::new(
            format!("Create {name} from {from}, and use it"),
            "Enter",
            settings(Action::CopyScheme {
                from: from.clone(),
                to: name.into(),
            }),
        ))
    };
    (
        format!("Settings: {NEW_SCHEME_LABEL}"),
        Vec::new(),
        Some(("Name:", String::new(), Box::new(typed))),
    )
}

/// A new name for scheme `from`.
fn rename_scheme_page(cx: &Context, from: &str) -> (String, Vec<MenuItem>, Option<Input>) {
    let taken = schemes(cx.dir.as_deref());
    let from = from.to_string();
    let title = format!("Settings: rename {from}");
    let now = from.clone();
    let typed = move |text: &str| {
        let name = text.trim();
        if name.is_empty() || name == from {
            return None;
        }
        if let Some(why) = bad_scheme_name(name, &taken) {
            return Some(MenuItem::new(why.clone(), "", settings(Action::Fail(why))));
        }
        Some(MenuItem::new(
            format!("Rename {from} to {name}"),
            "Enter",
            settings(Action::RenameScheme {
                from: from.clone(),
                to: name.into(),
            }),
        ))
    };
    (title, Vec::new(), Some(("New name:", now, Box::new(typed))))
}

/// Why `name` can't be a new scheme's name, if it can't.
fn bad_scheme_name(name: &str, taken: &[String]) -> Option<String> {
    if name.contains(['/', '\\']) || name.starts_with('.') {
        return Some(format!(
            "`{name}` can't be a scheme name (no / or leading dot)"
        ));
    }
    if taken.iter().any(|n| n == name) {
        return Some(format!("there is a scheme called {name} already"));
    }
    None
}

/// Remove or rename a scheme's file. The config edit to make when it was
/// the scheme in use, and the page to show after.
pub fn scheme_file_action(
    cx: &Context,
    action: &Action,
) -> Result<(Option<Edit>, Page, Option<String>), String> {
    let active = in_use(cx);
    let set = |name: &str| Some(Edit::set("colors", "scheme", Value::Str(name.into())));
    match action {
        Action::RemoveScheme(name) => {
            let path = scheme_path(cx, name).ok_or("no config directory for colour schemes")?;
            std::fs::remove_file(&path)
                .map_err(|e| format!("cannot remove {}: {e}", path.display()))?;
            if builtin_scheme(name).is_some() {
                // Back to termos's own copy; the name still works.
                return Ok((None, Page::Scheme(name.clone()), None));
            }
            let edit = if active == *name {
                set(DEFAULT_SCHEME)
            } else {
                None
            };
            Ok((edit, Page::Schemes, Some(NEW_SCHEME_LABEL.into())))
        }
        Action::RenameScheme { from, to } => {
            if builtin_scheme(from).is_some() {
                return Err(format!(
                    "{from} is built in: make a new scheme from it instead"
                ));
            }
            if let Some(why) = bad_scheme_name(to, &schemes(cx.dir.as_deref())) {
                return Err(why);
            }
            let old = scheme_path(cx, from).ok_or("no config directory for colour schemes")?;
            let new = scheme_path(cx, to).ok_or("no config directory for colour schemes")?;
            std::fs::rename(&old, &new)
                .map_err(|e| format!("cannot rename {}: {e}", old.display()))?;
            let edit = if active == *from { set(to) } else { None };
            Ok((edit, Page::Scheme(to.clone()), None))
        }
        _ => Err("not a scheme file change".into()),
    }
}

/// Write `edits` into scheme `name`'s file, made from the built-in scheme
/// of that name when there is none. The result must load.
pub fn write_scheme(cx: &Context, name: &str, edits: &[Edit]) -> Result<(), String> {
    let path = scheme_path(cx, name).ok_or("no config directory for colour schemes")?;
    let fallback = builtin_scheme(name).map(str::to_string);
    write_with(&path, fallback, edits, |text, _| {
        crate::config::parse_scheme(text).map(|_| ())
    })
}

/// Make scheme `to` as a copy of `from`'s text.
pub fn copy_scheme(cx: &Context, from: &str, to: &str) -> Result<(), String> {
    let text = scheme_text(cx, from).ok_or_else(|| format!("no colour scheme {from}"))?;
    let path = scheme_path(cx, to).ok_or("no config directory for colour schemes")?;
    if path.exists() {
        return Err(format!("there is a scheme called {to} already"));
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("cannot make {}: {e}", dir.display()))?;
    }
    let text = text.replacen(
        &format!("colour scheme \"{from}\""),
        &format!("colour scheme \"{to}\" (made from \"{from}\")"),
        1,
    );
    std::fs::write(&path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

const PREFIX: &str = "prefix";
const TOGGLES_LABEL: &str = "Prefix turns toggle mode on/off";

/// What a shortcut does, as the help menu says it.
fn describe_key(name: &str) -> String {
    if name == PREFIX {
        return "prefix: the key before every command".into();
    }
    let what = super::help::describe(name);
    if what.is_empty() {
        name.into()
    } else {
        what.into()
    }
}

fn press_key_title(name: &str) -> String {
    format!("Settings: key for {}", describe_key(name))
}

/// The keys of one shortcut, as written in the file.
fn keys_of(cx: &Context, name: &str) -> Vec<String> {
    let keys = &cx.config.keys;
    if name == PREFIX {
        return vec![keys.prefix.to_string()];
    }
    keys.bindings()
        .into_iter()
        .find(|(n, _, _)| *n == name)
        .map(|(_, _, k)| k.iter().map(ToString::to_string).collect())
        .unwrap_or_default()
}

/// The shortcuts: the prefix, how it works, then every command (but the
/// workspace keys, a list of nine that stays in the file).
fn keys_items(cx: &Context) -> Vec<MenuItem> {
    let toggles = cx.config.keys.prefix_toggles;
    let mut items = vec![
        MenuItem::new(
            describe_key(PREFIX),
            cx.config.keys.prefix.to_string(),
            settings(Action::Open(Page::Key(PREFIX), None)),
        ),
        MenuItem::new(
            TOGGLES_LABEL,
            on_off(toggles),
            settings(Action::Set {
                edits: vec![Edit::set("keys", "prefix_toggles", Value::Bool(!toggles))],
                then: Page::Category(Category::Keys),
                pick: TOGGLES_LABEL.into(),
            }),
        ),
    ];
    for (name, _, keys) in cx.config.keys.bindings() {
        if name == "workspaces" || name == "custom" {
            continue;
        }
        let detail = if keys.is_empty() {
            "none".to_string()
        } else {
            keys.iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        };
        items.push(MenuItem::new(
            describe_key(name),
            detail,
            settings(Action::Open(Page::Key(name), None)),
        ));
    }
    items.push(MenuItem::new(
        ADD_CUSTOM_LABEL,
        "open an app or run a command",
        settings(Action::Open(Page::CustomCommand(None), None)),
    ));
    for (i, custom) in cx.config.keys.custom.iter().enumerate() {
        items.push(MenuItem::new(
            custom_label(custom),
            custom.key.to_string(),
            settings(Action::Open(Page::Custom(i), None)),
        ));
    }
    items
}

const ADD_CUSTOM_LABEL: &str = "Add a custom shortcut";

const CLICK_EXEC_LABEL: &str = "Open an app or run a command";
const CLICK_NOTHING: &str = "Nothing";

/// What `b` on module `m` does now, in words.
fn click_about(cx: &Context, m: Module, b: Button) -> String {
    match cx.config.bar.clicks(m).get(b) {
        Some(action) => action.about(),
        None => format!("default: {}", crate::bar::default_about(m, b)),
    }
}

/// Write what `b` on `m` does; `None` puts back the default.
fn set_click(m: Module, b: Button, value: Option<Value>) -> MenuAction {
    settings(Action::Set {
        edits: vec![Edit {
            table: m.click_table(),
            key: b.key(),
            value,
        }],
        then: Page::Module(m),
        pick: b.label().into(),
    })
}

/// The choices for one button on one module: the default, nothing, a
/// program, or any termos command.
fn click_page(cx: &Context, m: Module, b: Button) -> (String, Vec<MenuItem>) {
    let now = cx.config.bar.clicks(m).get(b);
    let in_use = |yes: bool| if yes { "in use" } else { "" };
    let mut items = vec![
        MenuItem::new(
            format!("Default: {}", crate::bar::default_about(m, b)),
            in_use(now.is_none()),
            set_click(m, b, None),
        ),
        MenuItem::new(
            CLICK_NOTHING,
            in_use(now == Some(&ClickAction::Nothing)),
            set_click(m, b, Some(Value::Str("none".into()))),
        ),
        MenuItem::new(
            CLICK_EXEC_LABEL,
            match now {
                Some(exec @ ClickAction::Exec { .. }) => exec.about(),
                _ => "in a window, floating, or in the background".into(),
            },
            settings(Action::Open(Page::ClickCommand(m, b), None)),
        ),
    ];
    for (name, _) in crate::config::click_commands() {
        let using = matches!(now, Some(ClickAction::Command(n)) if n == name);
        let label = ClickAction::Command(name.into()).about();
        items.push(MenuItem::new(
            label,
            if using { "in use" } else { name },
            set_click(m, b, Some(Value::Str(name.into()))),
        ));
    }
    (
        format!("Settings: {} on the {} module", b.label(), m.name()),
        items,
    )
}

/// Pick a launcher app, or type a command, for `b` on `m`.
fn click_command_page(
    cx: &Context,
    m: Module,
    b: Button,
) -> (String, Vec<MenuItem>, Option<Input>) {
    let now = match cx.config.bar.clicks(m).get(b) {
        Some(ClickAction::Exec { command, .. }) => command.join(" "),
        _ => String::new(),
    };
    let typed = move |text: &str| {
        let argv = super::common::split(text);
        let what = if argv.is_empty() {
            "a new shell".to_string()
        } else {
            text.to_string()
        };
        let mut item = MenuItem::new(
            format!("Next: how to open {what}"),
            "Enter",
            settings(Action::Open(Page::ClickHow(m, b, text.to_string()), None)),
        );
        if !is_installed(&argv) {
            item.detail = "not installed".into();
        }
        Some(item)
    };
    let hide = cx.config.launcher.hide_missing;
    let items = apps(cx)
        .iter()
        .filter(|app| !hide || is_installed(&app.command))
        .map(|app| {
            let cmd = command_line(app);
            MenuItem::new(
                app.name.clone(),
                if cmd.is_empty() {
                    "your shell".to_string()
                } else {
                    cmd.clone()
                },
                settings(Action::Open(Page::ClickHow(m, b, cmd), None)),
            )
        })
        .collect();
    (
        format!("Settings: {} on the {} module", b.label(), m.name()),
        items,
        Some(("Search apps, or type a command:", now, Box::new(typed))),
    )
}

/// How the click opens `cmd`: in a window, floating, or in the
/// background.
fn click_how_page(m: Module, b: Button, cmd: &str) -> (String, Vec<MenuItem>) {
    let argv = super::common::split(cmd);
    let items = CustomAction::ALL
        .iter()
        .filter(|how| !(argv.is_empty() && **how == CustomAction::Run))
        .map(|&how| {
            MenuItem::new(
                how.about(),
                "",
                set_click(m, b, Some(Value::Exec(argv.clone(), how))),
            )
        })
        .collect();
    let what = if argv.is_empty() { "a shell" } else { cmd };
    (format!("Settings: open {what} how?"), items)
}

fn custom_label(c: &CustomKey) -> String {
    format!("Custom: {}", c.label())
}

fn custom_base(cx: &Context) -> Vec<Entry> {
    cx.config
        .keys
        .custom
        .iter()
        .cloned()
        .map(Entry::Custom)
        .collect()
}

fn custom_edit(base: Vec<Entry>, op: AppsOp) -> Edit {
    Edit::set("keys", "custom", Value::Apps { base, op })
}

/// One custom shortcut: its key, command, how it opens; remove it.
fn custom_page(cx: &Context, i: usize) -> (String, Vec<MenuItem>) {
    let Some(c) = cx.config.keys.custom.get(i) else {
        return ("Settings: that shortcut is gone".into(), Vec::new());
    };
    let command = if c.command.is_empty() {
        "your shell".to_string()
    } else {
        c.command.join(" ")
    };
    let mut remove = MenuItem::new(
        "Remove",
        "",
        settings(Action::Set {
            edits: vec![custom_edit(custom_base(cx), AppsOp::Remove(i))],
            then: Page::Category(Category::Keys),
            pick: ADD_CUSTOM_LABEL.into(),
        }),
    );
    remove.confirm = Some(format!("Remove the shortcut {}?", c.key));
    let items = vec![
        MenuItem::new(
            "Press a new key",
            c.key.to_string(),
            settings(Action::Open(Page::PressCustom(i), None)),
        ),
        MenuItem::new(
            "Command",
            command,
            settings(Action::Open(Page::CustomCommand(Some(i)), None)),
        ),
        MenuItem::new(
            "Opens",
            c.action.about(),
            settings(Action::Open(Page::CustomHow(i), None)),
        ),
        remove,
    ];
    (format!("Settings: {} ({})", custom_label(c), c.key), items)
}

/// How a custom shortcut opens its command: change shortcut `i`'s, or
/// (with `None`) pick it for a new one running `cmd`.
fn custom_how_page(
    cx: &Context,
    i: Option<usize>,
    cmd: String,
    name: String,
) -> (String, Vec<MenuItem>) {
    let now = i
        .and_then(|i| cx.config.keys.custom.get(i))
        .map(|c| c.action);
    let items = CustomAction::ALL
        .iter()
        .filter(|how| !(cmd.is_empty() && i.is_none() && **how == CustomAction::Run))
        .map(|&how| {
            let action = match i {
                Some(i) => settings(Action::Set {
                    edits: vec![custom_edit(
                        custom_base(cx),
                        AppsOp::Set(i, "action", Some(Box::new(Value::Str(how.name().into())))),
                    )],
                    then: Page::Custom(i),
                    pick: "Opens".into(),
                }),
                None => settings(Action::Open(
                    Page::AddCustomKey(cmd.clone(), how, name.clone()),
                    None,
                )),
            };
            MenuItem::new(
                how.about(),
                if Some(how) == now { "in use" } else { "" },
                action,
            )
        })
        .collect();
    let title = match i {
        Some(_) => "Settings: how the shortcut opens it".to_string(),
        None => format!(
            "Settings: open {} how?",
            if cmd.is_empty() { "a shell" } else { &cmd }
        ),
    };
    (title, items)
}

/// Type the command of custom shortcut `i`, or of a new one.
fn custom_command_page(cx: &Context, i: Option<usize>) -> (String, Vec<MenuItem>, Option<Input>) {
    let now = i
        .and_then(|i| cx.config.keys.custom.get(i))
        .map(|c| c.command.join(" "))
        .unwrap_or_default();
    let base = custom_base(cx);
    let run = i
        .and_then(|i| cx.config.keys.custom.get(i))
        .is_some_and(|c| c.action == CustomAction::Run);
    let typed = move |text: &str| {
        let argv = super::common::split(text);
        if argv.is_empty() && run {
            return None;
        }
        let what = if argv.is_empty() {
            "a new shell".to_string()
        } else {
            text.to_string()
        };
        let mut item = match i {
            Some(i) => MenuItem::new(
                format!("Save: {what}"),
                "Enter",
                settings(Action::Set {
                    edits: vec![custom_edit(
                        base.clone(),
                        AppsOp::Set(i, "command", Some(Box::new(Value::Str(text.into())))),
                    )],
                    then: Page::Custom(i),
                    pick: "Command".into(),
                }),
            ),
            None => MenuItem::new(
                format!("Next: how to open {what}"),
                "Enter",
                settings(Action::Open(
                    Page::AddCustomHow(text.to_string(), String::new()),
                    None,
                )),
            ),
        };
        if !is_installed(&argv) {
            item.detail = "not installed".into();
        }
        Some(item)
    };
    let title = match i {
        Some(_) => "Settings: the shortcut's command".to_string(),
        None => format!("Settings: {ADD_CUSTOM_LABEL}"),
    };
    if i.is_some() {
        return (title, Vec::new(), Some(("Command:", now, Box::new(typed))));
    }
    // A new shortcut: pick one of the launcher's apps, or type a command.
    let hide = cx.config.launcher.hide_missing;
    let items = apps(cx)
        .iter()
        .filter(|app| !hide || is_installed(&app.command))
        .map(|app| {
            let cmd = command_line(app);
            MenuItem::new(
                app.name.clone(),
                if cmd.is_empty() {
                    "your shell".to_string()
                } else {
                    cmd.clone()
                },
                settings(Action::Open(
                    Page::AddCustomHow(cmd, app.name.clone()),
                    None,
                )),
            )
        })
        .collect();
    (
        title,
        items,
        Some(("Search apps, or type a command:", now, Box::new(typed))),
    )
}

/// What a key pressed for a custom shortcut does: give shortcut `i` that
/// key, or add a new shortcut running `new`.
fn press_custom(
    cx: &Context,
    i: Option<usize>,
    new: Option<(String, CustomAction, String)>,
) -> impl Fn(&KeyEvent) -> MenuAction + use<> {
    let base = custom_base(cx);
    move |event: &KeyEvent| {
        let text = Key::new(event.code, event.modifiers).to_string();
        let Ok(key) = Key::parse(&text) else {
            return settings(Action::Fail(format!("{text} can't be a shortcut")));
        };
        match (i, &new) {
            (Some(i), _) => settings(Action::Set {
                edits: vec![custom_edit(
                    base.clone(),
                    AppsOp::Set(i, "key", Some(Box::new(Value::Str(text)))),
                )],
                then: Page::Custom(i),
                pick: "Press a new key".into(),
            }),
            (None, Some((cmd, how, name))) => {
                let custom = CustomKey {
                    key,
                    command: super::common::split(cmd),
                    action: *how,
                    // An app called what its command is needs no name.
                    name: if name == cmd {
                        String::new()
                    } else {
                        name.clone()
                    },
                };
                let pick = custom_label(&custom);
                settings(Action::Set {
                    edits: vec![custom_edit(
                        base.clone(),
                        AppsOp::Push(Entry::Custom(custom)),
                    )],
                    then: Page::Category(Category::Keys),
                    pick,
                })
            }
            (None, None) => settings(Action::Fail("nothing to set".into())),
        }
    }
}

/// Write the keys of shortcut `name`; `None` puts back the default.
fn set_keys(name: &'static str, keys: Option<Vec<String>>, pick: &str) -> MenuAction {
    let value = keys.map(|k| {
        if name == PREFIX {
            Value::Str(k.into_iter().next().unwrap_or_default())
        } else {
            Value::List(k)
        }
    });
    settings(Action::Set {
        edits: vec![Edit {
            table: "keys",
            key: name,
            value,
        }],
        then: Page::Key(name),
        pick: pick.into(),
    })
}

/// One shortcut: press a new key, add one, remove one, or the default.
fn key_page(cx: &Context, name: &'static str) -> (String, Vec<MenuItem>) {
    let keys = keys_of(cx, name);
    let mut items = vec![MenuItem::new(
        "Press a new key",
        if name == PREFIX {
            "instead of this one"
        } else {
            "instead of these"
        },
        settings(Action::Open(Page::PressKey(name, false), None)),
    )];
    if name != PREFIX {
        items.push(MenuItem::new(
            "Add another key",
            "",
            settings(Action::Open(Page::PressKey(name, true), None)),
        ));
        for key in &keys {
            let rest: Vec<String> = keys.iter().filter(|k| *k != key).cloned().collect();
            items.push(MenuItem::new(
                format!("Remove {key}"),
                if rest.is_empty() {
                    "then no key does it"
                } else {
                    ""
                },
                set_keys(name, Some(rest), "Press a new key"),
            ));
        }
    }
    let default = {
        let d = Config::default();
        let cx = Context {
            config: d,
            ..Context::default()
        };
        keys_of(&cx, name).join(", ")
    };
    items.push(MenuItem::new(
        "Back to the default",
        if default.is_empty() {
            "none".into()
        } else {
            default
        },
        set_keys(name, None, "Press a new key"),
    ));
    let now = if keys.is_empty() {
        "none".into()
    } else {
        keys.join(", ")
    };
    (format!("Settings: {} ({now})", describe_key(name)), items)
}

/// What a key pressed for shortcut `name` does: replace its keys, or add
/// to them. A key termos can't write down says so.
fn press_key(
    cx: &Context,
    name: &'static str,
    add: bool,
) -> impl Fn(&KeyEvent) -> MenuAction + use<> {
    let keys = keys_of(cx, name);
    move |event: &KeyEvent| {
        let text = Key::new(event.code, event.modifiers).to_string();
        if Key::parse(&text).is_err() {
            return settings(Action::Fail(format!("{text} can't be a shortcut")));
        }
        let mut new = if add { keys.clone() } else { Vec::new() };
        if !new.contains(&text) {
            new.push(text);
        }
        set_keys(name, Some(new), "Press a new key")
    }
}

const ADD_LABEL: &str = "Add a program";
const HIDE_LABEL: &str = "Hide programs not installed";

fn apps(cx: &Context) -> &[App] {
    &cx.config.launcher.apps
}

fn app_name(cx: &Context, i: usize) -> Option<String> {
    apps(cx).get(i).map(|a| a.name.clone())
}

/// An app's command as one line ("" for the shell).
fn command_line(app: &App) -> String {
    app.command.join(" ")
}

/// Whether the program of a command is installed (the shell always is).
fn is_installed(command: &[String]) -> bool {
    command
        .first()
        .is_none_or(|program| super::launcher::installed(program, &super::launcher::path_dirs()))
}

fn apps_edit(cx: &Context, op: AppsOp) -> Edit {
    Edit::set(
        "launcher",
        "apps",
        Value::Apps {
            base: apps_base(cx),
            op,
        },
    )
}

/// The launcher apps page: add one, hide missing ones, then every app.
fn apps_items(cx: &Context) -> Vec<MenuItem> {
    let hide = cx.config.launcher.hide_missing;
    let mut items = vec![
        MenuItem::new(
            ADD_LABEL,
            "name, then command",
            settings(Action::Open(Page::AddName, None)),
        ),
        MenuItem::new(
            HIDE_LABEL,
            on_off(hide),
            settings(Action::Set {
                edits: vec![Edit::set("launcher", "hide_missing", Value::Bool(!hide))],
                then: Page::Category(Category::Apps),
                pick: HIDE_LABEL.into(),
            }),
        ),
    ];
    for (i, app) in apps(cx).iter().enumerate() {
        let mut detail = if app.command.is_empty() {
            "your shell".to_string()
        } else {
            command_line(app)
        };
        if !is_installed(&app.command) {
            detail.push_str(" (not installed)");
        }
        items.push(MenuItem::new(
            app.name.clone(),
            detail,
            settings(Action::Open(Page::App(i), None)),
        ));
    }
    items
}

/// One app: its fields, floating, move up and down, remove.
fn app_page(cx: &Context, i: usize) -> (String, Vec<MenuItem>) {
    let list = apps(cx);
    let Some(app) = list.get(i) else {
        return ("Settings: that app is gone".into(), Vec::new());
    };
    let open = |field: Field, detail: String| {
        MenuItem::new(
            field.label(),
            detail,
            settings(Action::Open(Page::Field(i, field), None)),
        )
    };
    let set = |op: AppsOp, then: Page, pick: &str| {
        settings(Action::Set {
            edits: vec![apps_edit(cx, op)],
            then,
            pick: pick.into(),
        })
    };
    let mut items = vec![
        open(Field::Name, app.name.clone()),
        open(
            Field::Command,
            if app.command.is_empty() {
                "your shell".into()
            } else {
                command_line(app)
            },
        ),
        open(
            Field::Description,
            if app.description.is_empty() {
                "(shows the command)".into()
            } else {
                app.description.clone()
            },
        ),
        MenuItem::new(
            "Open floating",
            on_off(app.float),
            set(
                AppsOp::Set(i, "float", Some(Box::new(Value::Bool(!app.float)))),
                Page::App(i),
                "Open floating",
            ),
        ),
    ];
    if i > 0 {
        items.push(MenuItem::new(
            "Move up",
            format!("{} of {}", i, list.len()),
            set(AppsOp::Swap(i, i - 1), Page::App(i - 1), "Move up"),
        ));
    }
    if i + 1 < list.len() {
        items.push(MenuItem::new(
            "Move down",
            format!("{} of {}", i + 2, list.len()),
            set(AppsOp::Swap(i, i + 1), Page::App(i + 1), "Move down"),
        ));
    }
    // After removing, the next app (or the one before) is picked.
    let next = list
        .get(i + 1)
        .or_else(|| i.checked_sub(1).and_then(|j| list.get(j)))
        .map_or(ADD_LABEL.to_string(), |a| a.name.clone());
    let mut remove = MenuItem::new(
        "Remove",
        "from the launcher",
        set(AppsOp::Remove(i), Page::Category(Category::Apps), &next),
    );
    remove.confirm = Some(format!("Remove {}?", app.name));
    items.push(remove);
    (format!("Settings: {}", app.name), items)
}

/// A menu size page also takes a size typed in, such as 72 or 45%.
fn size_input(cx: &Context, setting: Setting) -> Input {
    let words: Vec<String> = setting.choices(cx).into_iter().map(|(w, _)| w).collect();
    let typed = move |text: &str| {
        let dim = Dim::parse(text).ok().filter(|_| !text.is_empty())?;
        let word = dim_word(dim);
        if words.contains(&word) {
            // It is listed already.
            return None;
        }
        Some(MenuItem::new(
            format!("Use {word}"),
            "Enter",
            settings(Action::Set {
                edits: setting.edits(Some(dim_value(dim))),
                then: Page::Category(Category::Menus),
                pick: setting.label().into(),
            }),
        ))
    };
    ("Size (e.g. 72 or 45%):", String::new(), Box::new(typed))
}

/// Type a new value for one field of app `i`.
fn input_page(cx: &Context, i: usize, field: Field) -> (String, Vec<MenuItem>, Option<Input>) {
    let Some(app) = apps(cx).get(i) else {
        return ("Settings: that app is gone".into(), Vec::new(), None);
    };
    let now = match field {
        Field::Name => app.name.clone(),
        Field::Command => command_line(app),
        Field::Description => app.description.clone(),
    };
    let base = apps_base(cx);
    let typed = move |text: &str| {
        let (label, value) = match (field, text.is_empty()) {
            (Field::Name, true) => return None,
            (Field::Command, true) => (
                "Save: your shell".to_string(),
                Some(Value::Str(String::new())),
            ),
            (Field::Description, true) => {
                ("Save: no description (shows the command)".to_string(), None)
            }
            (_, false) => (format!("Save: {text}"), Some(Value::Str(text.to_string()))),
        };
        let mut item = MenuItem::new(
            label,
            "Enter",
            settings(Action::Set {
                edits: vec![Edit::set(
                    "launcher",
                    "apps",
                    Value::Apps {
                        base: base.clone(),
                        op: AppsOp::Set(i, field.key(), value.map(Box::new)),
                    },
                )],
                then: Page::App(i),
                pick: field.label().into(),
            }),
        );
        if field == Field::Command && !is_installed(&super::common::split(text)) {
            item.detail = "not installed".into();
        }
        Some(item)
    };
    let prompt = match field {
        Field::Name => "Name:",
        Field::Command => "Command:",
        Field::Description => "Description:",
    };
    (
        format!("Settings: {} of {}", field.label(), app.name),
        Vec::new(),
        Some((prompt, now, Box::new(typed))),
    )
}

/// Type the name of a new app.
fn add_name_page() -> (String, Vec<MenuItem>, Option<Input>) {
    let typed = |text: &str| {
        if text.is_empty() {
            return None;
        }
        Some(MenuItem::new(
            format!("Next: the command for {text}"),
            "Enter",
            settings(Action::Open(Page::AddCommand(text.to_string()), None)),
        ))
    };
    (
        format!("Settings: {ADD_LABEL}"),
        Vec::new(),
        Some(("Name:", String::new(), Box::new(typed))),
    )
}

/// Type the command of a new app called `name`, and add it.
fn add_command_page(cx: &Context, name: &str) -> (String, Vec<MenuItem>, Option<Input>) {
    let base = apps_base(cx);
    let hide = cx.config.launcher.hide_missing;
    let name = name.to_string();
    let title = format!("Settings: add {name}");
    let typed = move |text: &str| {
        let command = super::common::split(text);
        let mut item = MenuItem::new(
            if command.is_empty() {
                format!("Add {name}: a new shell")
            } else {
                format!("Add {name}: {text}")
            },
            "Enter",
            settings(Action::Set {
                edits: vec![Edit::set(
                    "launcher",
                    "apps",
                    Value::Apps {
                        base: base.clone(),
                        op: AppsOp::Push(Entry::App(App {
                            name: name.clone(),
                            command: command.clone(),
                            description: String::new(),
                            float: false,
                        })),
                    },
                )],
                then: Page::Category(Category::Apps),
                pick: name.clone(),
            }),
        );
        if !is_installed(&command) {
            item.detail = if hide {
                "not installed: hidden in the launcher".into()
            } else {
                "not installed".into()
            };
        }
        Some(item)
    };
    (
        title,
        Vec::new(),
        Some(("Command:", String::new(), Box::new(typed))),
    )
}

/// One setting's line, which comes back to its category's page.
fn row_item(cx: &Context, cat: Category, row: Row) -> MenuItem {
    match row {
        Row::Toggle {
            label,
            on,
            table,
            key,
        } => MenuItem::new(
            label,
            on_off(on),
            settings(Action::Set {
                edits: vec![Edit::set(table, key, Value::Bool(!on))],
                then: Page::Category(cat),
                pick: label.into(),
            }),
        ),
        Row::Choose(setting) => MenuItem::new(
            setting.label(),
            setting.current(cx),
            settings(Action::Open(Page::Choose(setting), None)),
        ),
        Row::Schemes => MenuItem::new(
            SCHEMES_LABEL,
            "change colours, make a new scheme",
            settings(Action::Open(Page::Schemes, None)),
        ),
        Row::Palette => MenuItem::new(
            EDIT_PALETTE_LABEL,
            format!("of {}", in_use(cx)),
            settings(Action::Open(Page::Palette(in_use(cx)), None)),
        ),
        Row::Modules => {
            let b = &cx.config.bar;
            let n = b.left.len() + b.center.len() + b.right.len();
            MenuItem::new(
                MODULES_LABEL,
                format!("{n} on"),
                settings(Action::Open(Page::Modules, None)),
            )
        }
    }
}

/// The main page: the categories, then the file. Every setting is there
/// too, hidden until something is typed, so typing finds it directly.
fn main_items(cx: &Context) -> Vec<MenuItem> {
    let mut items: Vec<MenuItem> = Category::ALL
        .iter()
        .map(|&c| {
            MenuItem::new(
                c.label(),
                c.about(),
                settings(Action::Open(Page::Category(c), None)),
            )
        })
        .collect();
    if let Some(file) = &cx.file {
        let mut argv = editor();
        argv.push(file.display().to_string());
        items.push(MenuItem::new(
            EDIT_LABEL,
            "everything else",
            MenuAction::Open { argv, float: false },
        ));
    }
    items.push(MenuItem::new(RELOAD_LABEL, "", settings(Action::Reload)));
    let mut hidden: Vec<MenuItem> = rows(cx)
        .into_iter()
        .map(|(c, row)| row_item(cx, c, row))
        .collect();
    hidden.push(MenuItem::new(
        ADD_LABEL,
        "to the launcher",
        settings(Action::Open(Page::AddName, None)),
    ));
    hidden.push(MenuItem::new(
        ADD_CUSTOM_LABEL,
        "open an app or run a command",
        settings(Action::Open(Page::CustomCommand(None), None)),
    ));
    for mut item in hidden {
        item.hidden = true;
        items.push(item);
    }
    items
}

fn to_toml(value: &Value) -> TomlValue {
    match value {
        Value::Bool(b) => (*b).into(),
        Value::Int(n) => (*n).into(),
        Value::Hundredths(n) => (*n as f64 / 100.0).into(),
        Value::Style(spec) => spec.to_toml(),
        Value::Str(s) => s.as_str().into(),
        Value::List(list) => {
            let mut a = Array::new();
            for s in list {
                a.push(s.as_str());
            }
            TomlValue::Array(a)
        }
        Value::Exec(command, action) => {
            let mut t = toml_edit::InlineTable::new();
            t.insert("command", command_value(command));
            if *action != CustomAction::Window {
                t.insert("action", action.name().into());
            }
            t.fmt();
            TomlValue::InlineTable(t)
        }
        Value::Apps { base, .. } => {
            // The whole list, one app per line, as the example file has it.
            let mut a = Array::new();
            for entry in base {
                let mut v = TomlValue::InlineTable(entry.table());
                v.decor_mut().set_prefix("\n  ");
                a.push_formatted(v);
            }
            a.set_trailing_comma(true);
            a.set_trailing("\n");
            TomlValue::Array(a)
        }
    }
}

/// An app as written in the file: `{ name = "x", command = "y" }`, with
/// `description` and `float` only when set.
fn app_table(app: &App) -> toml_edit::InlineTable {
    let mut t = toml_edit::InlineTable::new();
    t.insert("name", app.name.as_str().into());
    t.insert("command", command_value(&app.command));
    if !app.description.is_empty() {
        t.insert("description", app.description.as_str().into());
    }
    if app.float {
        t.insert("float", true.into());
    }
    t.fmt();
    t
}

/// Do `op` to the apps list in the file, an inline array or `[[...]]`
/// tables.
fn apply_apps(item: &mut Item, op: &AppsOp) -> Result<(), String> {
    let bad = |i: usize| format!("the launcher has no app number {}", i + 1);
    if let Some(list) = item.as_array_of_tables_mut() {
        match op {
            AppsOp::Push(entry) => {
                let mut t = toml_edit::Table::new();
                for (k, v) in entry.table().iter() {
                    t.insert(k, Item::Value(v.clone()));
                }
                list.push(t);
            }
            AppsOp::Remove(i) => {
                if *i >= list.len() {
                    return Err(bad(*i));
                }
                list.remove(*i);
            }
            AppsOp::Set(i, key, value) => {
                let t = list.get_mut(*i).ok_or_else(|| bad(*i))?;
                set_key(t, key, value.as_deref());
            }
            AppsOp::Swap(i, j) => {
                let a = list.get(*i).ok_or_else(|| bad(*i))?.clone();
                let b = list.get(*j).ok_or_else(|| bad(*j))?.clone();
                let (pa, pb) = (a.position(), b.position());
                let mut a2 = b;
                let mut b2 = a;
                // Tables are written by position: keep each place's.
                a2.set_position(pa);
                b2.set_position(pb);
                *list.get_mut(*i).expect("checked") = a2;
                *list.get_mut(*j).expect("checked") = b2;
            }
        }
        return Ok(());
    }
    let list = item
        .as_array_mut()
        .ok_or("[launcher] apps in the config file is not a list")?;
    match op {
        AppsOp::Push(entry) => {
            let mut v = TomlValue::InlineTable(entry.table());
            match list.iter().last() {
                Some(last) => *v.decor_mut() = last.decor().clone(),
                None => v.decor_mut().set_prefix("\n  "),
            }
            if list.is_empty() {
                list.set_trailing_comma(true);
                list.set_trailing("\n");
            }
            list.push_formatted(v);
        }
        AppsOp::Remove(i) => {
            if *i >= list.len() {
                return Err(bad(*i));
            }
            list.remove(*i);
        }
        AppsOp::Set(i, key, value) => {
            let v = list.get_mut(*i).ok_or_else(|| bad(*i))?;
            let t = v
                .as_inline_table_mut()
                .ok_or_else(|| format!("app number {} is not a table", i + 1))?;
            set_key(t, key, value.as_deref());
            // One line `{ a = 1, b = 2 }`: space it evenly again.
            t.fmt();
        }
        AppsOp::Swap(i, j) => {
            let a = list.get(*i).ok_or_else(|| bad(*i))?.clone();
            let b = list.get(*j).ok_or_else(|| bad(*j))?.clone();
            // The values change places; each place keeps its spacing.
            let (da, db) = (a.decor().clone(), b.decor().clone());
            let (mut a2, mut b2) = (b, a);
            *a2.decor_mut() = da;
            *b2.decor_mut() = db;
            list.replace_formatted(*i, a2);
            list.replace_formatted(*j, b2);
        }
    }
    Ok(())
}

/// Set or take out `key` in a table, keeping its value's spacing.
fn set_key(table: &mut dyn toml_edit::TableLike, key: &str, value: Option<&Value>) {
    match value {
        None => {
            table.remove(key);
        }
        Some(value) => {
            let mut new = to_toml(value);
            match table.get_mut(key) {
                Some(item) => {
                    if let Some(old) = item.as_value() {
                        *new.decor_mut() = old.decor().clone();
                    }
                    *item = Item::Value(new);
                }
                None => {
                    table.insert(key, Item::Value(new));
                }
            }
        }
    }
}

/// Apply `edits` to a config file's text, keeping its comments and
/// layout: a value keeps the comment after it on its line.
pub fn edit_text(text: &str, edits: &[Edit]) -> Result<String, String> {
    let mut doc: DocumentMut = text
        .parse()
        .map_err(|err: toml_edit::TomlError| err.message().to_string())?;
    for edit in edits {
        let mut table: &mut dyn toml_edit::TableLike = doc.as_table_mut();
        for part in edit.table.split('.').filter(|p| !p.is_empty()) {
            let item = table.entry(part).or_insert_with(toml_edit::table);
            table = item
                .as_table_like_mut()
                .ok_or_else(|| format!("`{}` in the config file is not a table", edit.table))?;
        }
        match &edit.value {
            Some(apps @ Value::Apps { op, .. }) => {
                if table.get(edit.key).is_none() {
                    // The defaults are in force: write them out first.
                    table.insert(edit.key, Item::Value(to_toml(apps)));
                }
                apply_apps(table.get_mut(edit.key).expect("just made"), op)?;
            }
            value => set_key(table, edit.key, value.as_ref()),
        }
    }
    Ok(doc.to_string())
}

/// Write `edits` into the config file at `path` (made from the defaults
/// when there is none). The result must load, or nothing is written.
/// A symlinked file is written where the link points.
pub fn write(path: &Path, edits: &[Edit]) -> Result<(), String> {
    write_with(
        path,
        Some(crate::config::EXAMPLE.into()),
        edits,
        Config::check_text,
    )
}

/// Write `edits` into the file at `path`, starting from `fallback` when
/// there is none; `check` must pass on the result or nothing is written.
fn write_with(
    path: &Path,
    fallback: Option<String>,
    edits: &[Edit],
    check: impl Fn(&str, Option<&Path>) -> anyhow::Result<()>,
) -> Result<(), String> {
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound && fallback.is_some() => {
            fallback.expect("checked")
        }
        Err(err) => return Err(format!("cannot read {}: {err}", path.display())),
    };
    let new = edit_text(&text, edits)?;
    let dir = path.parent();
    check(&new, dir).map_err(|err| crate::config::one_line(&err))?;
    if let Some(dir) = dir {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = path.with_extension("toml.termos-new");
    let mode = std::fs::metadata(&path).ok().map(|m| m.permissions());
    std::fs::write(&tmp, new).map_err(|err| format!("cannot write {}: {err}", tmp.display()))?;
    if let Some(mode) = mode {
        let _ = std::fs::set_permissions(&tmp, mode);
    }
    std::fs::rename(&tmp, &path).map_err(|err| {
        let _ = std::fs::remove_file(&tmp);
        format!("cannot write {}: {err}", path.display())
    })
}

#[cfg(test)]
mod tests {
    use super::super::Outcome;
    use super::*;
    use ratatui::crossterm::event::KeyCode;

    fn cx(text: &str) -> Context {
        Context {
            config: Config::parse(text).unwrap(),
            file: Some("/tmp/config.toml".into()),
            ..Context::default()
        }
    }

    fn row<'a>(m: &'a Menu, label: &str) -> &'a MenuItem {
        m.shown()
            .find(|i| i.label == label)
            .unwrap_or_else(|| panic!("no {label}"))
    }

    #[test]
    fn edits_keep_comments_and_layout() {
        let text = "# top\n[desktop]\n# corners!\ncorners = \"rounded\"   # after\nbottom_bar = true\n\n[idle]\nsuspend = 30\nsuspend_on_battery = 15\n";
        let out = edit_text(
            text,
            &[
                Edit::set("desktop", "corners", Value::Str("square".into())),
                Edit::set("mouse", "sensitivity", Value::Hundredths(150)),
                Edit {
                    table: "idle",
                    key: "suspend_on_battery",
                    value: None,
                },
            ],
        )
        .unwrap();
        assert!(out.starts_with(
            "# top\n[desktop]\n# corners!\ncorners = \"square\"   # after\nbottom_bar = true\n"
        ));
        assert!(!out.contains("suspend_on_battery"));
        assert!(out.contains("suspend = 30"));
        assert!(out.contains("[mouse]\nsensitivity = 1.5\n"));
        let config = Config::parse(&out).unwrap();
        assert_eq!(config.desktop.corners, Corners::Square);
        // Taken out: back to the default.
        assert_eq!(config.idle.suspend_on_battery, Some(15));
    }

    #[test]
    fn edits_the_example_config_and_it_still_loads() {
        let c = cx("");
        let mut all = Vec::new();
        for setting in [
            Setting::Scheme,
            Setting::Layout,
            Setting::MasterRatio,
            Setting::Masters,
            Setting::MasterSide,
            Setting::ScrollLines,
            Setting::Sensitivity,
            Setting::DisplayOff,
            Setting::Suspend,
            Setting::SuspendOnBattery,
            Setting::PopupPosition,
            Setting::FontSize,
            Setting::Corners,
            Setting::Terminal,
            Setting::TerminalFont,
            Setting::TerminalFontSize,
            Setting::Renderer,
            Setting::Resolution,
            Setting::Scale,
            Setting::Screen,
        ] {
            let (table, key) = setting.place();
            for (_, value) in setting.choices(&c) {
                let edit = Edit { table, key, value };
                let out = edit_text(crate::config::EXAMPLE, std::slice::from_ref(&edit)).unwrap();
                Config::parse(&out).unwrap_or_else(|e| panic!("{edit:?}: {e:#}"));
                all.push(edit);
            }
        }
        // The example file only changes where it was edited.
        let out = edit_text(
            crate::config::EXAMPLE,
            &[Edit::set("layout", "master_ratio", Value::Int(60))],
        )
        .unwrap();
        assert_eq!(
            out,
            crate::config::EXAMPLE.replace("master_ratio = 55", "master_ratio = 60")
        );
    }

    #[test]
    fn main_page_lists_categories_and_finds_settings() {
        let c = cx("");
        let mut m = menu(&c, Page::Main, None);
        let labels: Vec<_> = m.shown().map(|i| i.label.as_str()).collect();
        assert_eq!(
            labels,
            [
                "Appearance",
                "Bars",
                "Layout",
                "Mouse",
                "Idle and suspend",
                "Notifications",
                "Console (bare TTY)",
                "Login screen session",
                "Shortcuts",
                "Menus",
                "Launcher apps",
                EDIT_LABEL,
                RELOAD_LABEL,
            ]
        );
        assert_eq!(
            row(&m, "Layout").action,
            MenuAction::Settings(Action::Open(Page::Category(Category::Layout), None))
        );
        // Typing finds a setting inside a category.
        for ch in "suspend on".chars() {
            m.key(&KeyEvent::from(KeyCode::Char(ch)));
        }
        assert_eq!(m.selected().unwrap().label, "Suspend on battery after");
    }

    #[test]
    fn category_pages_show_values_and_toggles() {
        let c = cx(
            "[desktop]\ncorners = \"square\"\n[mouse]\nenable = false\nsensitivity = 1.5\n[idle]\nsuspend = 120\n",
        );
        let m = menu(&c, Page::Category(Category::Appearance), None);
        assert_eq!(row(&m, "Window corners").detail, "square");
        assert_eq!(row(&m, "Colour scheme").detail, "blue");
        assert_eq!(m.shown().count(), 3);
        assert!(m.shown().any(|i| i.label == SCHEMES_LABEL));
        let m = menu(&c, Page::Category(Category::Mouse), None);
        assert_eq!(row(&m, "Use the mouse").detail, "off");
        assert_eq!(row(&m, "Mouse speed on a bare TTY").detail, "1.5x");
        assert_eq!(
            row(&m, "Use the mouse").action,
            MenuAction::Settings(Action::Set {
                edits: vec![Edit::set("mouse", "enable", Value::Bool(true))],
                then: Page::Category(Category::Mouse),
                pick: "Use the mouse".into(),
            })
        );
        let m = menu(&c, Page::Category(Category::Idle), None);
        assert_eq!(row(&m, "Suspend after").detail, "2 hours");
        assert_eq!(row(&m, "Suspend on battery after").detail, "15 minutes");
        // Every setting is in exactly one category, and each has some.
        let all = rows(&c);
        for cat in Category::ALL
            .into_iter()
            .filter(|c| !matches!(c, Category::Apps | Category::Keys))
        {
            assert!(all.iter().any(|(c, _)| *c == cat), "{cat:?} is empty");
        }
    }

    #[test]
    fn bar_clicks_are_set_from_the_module_page() {
        let c = cx("[bar.volume.click]\nright = \"settings\"\n");
        let m = menu(&c, Page::Module(Module::Volume), None);
        assert_eq!(
            row(&m, "Left click").detail,
            "default: mute or unmute the sound"
        );
        assert_eq!(row(&m, "Right click").detail, "settings menu");
        assert_eq!(row(&m, "Middle click").detail, "default: nothing");
        let m = menu(&c, Page::Click(Module::Volume, Button::Right), None);
        assert_eq!(row(&m, "settings menu").detail, "in use");
        let nothing = row(&m, CLICK_NOTHING).action.clone();
        let MenuAction::Settings(Action::Set { edits, .. }) = nothing else {
            panic!("{nothing:?}");
        };
        let out = edit_text(crate::config::EXAMPLE, &edits).unwrap();
        let config = Config::parse(&out).unwrap();
        assert_eq!(
            config.bar.clicks(Module::Volume).right,
            Some(ClickAction::Nothing)
        );
        // A program, floating, on a module with no options of its own.
        let m = menu(
            &c,
            Page::ClickHow(Module::Mode, Button::Left, "htop -d 5".into()),
            None,
        );
        let MenuAction::Settings(Action::Set { edits, then, .. }) =
            row(&m, CustomAction::Float.about()).action.clone()
        else {
            panic!();
        };
        assert_eq!(then, Page::Module(Module::Mode));
        let out = edit_text(crate::config::EXAMPLE, &edits).unwrap();
        assert!(
            out.contains(
                "[bar.mode.click]\nleft = { command = \"htop -d 5\", action = \"float\" }"
            ),
            "{out}"
        );
        let config = Config::parse(&out).unwrap();
        assert_eq!(
            config.bar.click(Module::Mode, Button::Left),
            Some(ClickAction::Exec {
                command: vec!["htop".into(), "-d".into(), "5".into()],
                action: CustomAction::Float,
            })
        );
        // Default takes the key out again.
        let c = cx(&out);
        let m = menu(&c, Page::Click(Module::Mode, Button::Left), None);
        let MenuAction::Settings(Action::Set { edits, .. }) =
            m.shown().next().unwrap().action.clone()
        else {
            panic!();
        };
        let out = edit_text(&out, &edits).unwrap();
        assert_eq!(
            Config::parse(&out)
                .unwrap()
                .bar
                .click(Module::Mode, Button::Left),
            Some(ClickAction::Command("help".into()))
        );
        assert_eq!(
            Page::ClickHow(Module::Mode, Button::Left, String::new()).back(),
            Some(Page::ClickCommand(Module::Mode, Button::Left))
        );
    }

    #[test]
    fn esc_goes_back_through_the_pages() {
        let c = cx("");
        assert_eq!(
            Page::Choose(Setting::Suspend).back(),
            Some(Page::Category(Category::Idle))
        );
        assert_eq!(Page::Modules.back(), Some(Page::Category(Category::Bars)));
        assert_eq!(Page::Module(Module::Clock).back(), Some(Page::Modules));
        assert_eq!(Page::Category(Category::Bars).back(), Some(Page::Main));
        let mut m = menu(&c, Page::Choose(Setting::Suspend), None);
        assert_eq!(
            m.key(&KeyEvent::from(KeyCode::Esc)),
            Outcome::Run(MenuAction::Settings(Action::Open(
                Page::Category(Category::Idle),
                Some("Suspend after".into())
            )))
        );
        let mut m = menu(&c, Page::Main, None);
        assert_eq!(m.key(&KeyEvent::from(KeyCode::Esc)), Outcome::Close);
    }

    fn apps_op(base: &[App], op: AppsOp) -> Edit {
        Edit::set(
            "launcher",
            "apps",
            Value::Apps {
                base: base.iter().cloned().map(Entry::App).collect(),
                op,
            },
        )
    }

    fn app(name: &str, command: &str) -> App {
        App {
            name: name.into(),
            command: super::super::common::split(command),
            description: String::new(),
            float: false,
        }
    }

    #[test]
    fn apps_are_added_changed_moved_and_removed_in_place() {
        let example = crate::config::EXAMPLE;
        let base = Config::parse(example).unwrap().launcher.apps;
        let n = base.len();
        // Added at the end, on a line of its own like the others.
        let out = edit_text(
            example,
            &[apps_op(
                &base,
                AppsOp::Push(Entry::App(app("Spotify", "spotify_player"))),
            )],
        )
        .unwrap();
        assert!(out.contains(
            "  { name = \"bc\", command = \"bc -l\", description = \"calculator\" },\n  { name = \"Spotify\", command = \"spotify_player\" },\n]"
        ), "{out}");
        let apps = Config::parse(&out).unwrap().launcher.apps;
        assert_eq!(apps.len(), n + 1);
        assert_eq!(apps[n], app("Spotify", "spotify_player"));
        // Only that line is new.
        assert_eq!(out.lines().count(), example.lines().count() + 1);

        let out = edit_text(
            example,
            &[apps_op(
                &base,
                AppsOp::Set(1, "float", Some(Box::new(Value::Bool(true)))),
            )],
        )
        .unwrap();
        assert!(out.contains("{ name = \"htop\", command = \"htop\", description = \"processes\", float = true },"), "{out}");
        let out = edit_text(
            example,
            &[apps_op(&base, AppsOp::Set(1, "description", None))],
        )
        .unwrap();
        assert!(
            out.contains("  { name = \"htop\", command = \"htop\" },\n"),
            "{out}"
        );

        let out = edit_text(example, &[apps_op(&base, AppsOp::Swap(1, 2))]).unwrap();
        let apps = Config::parse(&out).unwrap().launcher.apps;
        assert_eq!(
            (apps[1].name.as_str(), apps[2].name.as_str()),
            ("btop", "htop")
        );
        assert_eq!(out.lines().count(), example.lines().count());

        let out = edit_text(example, &[apps_op(&base, AppsOp::Remove(0))]).unwrap();
        let apps = Config::parse(&out).unwrap().launcher.apps;
        assert_eq!(apps.len(), n - 1);
        assert_eq!(apps[0].name, "htop");
        assert_eq!(out.lines().count(), example.lines().count() - 1);
        assert!(edit_text(example, &[apps_op(&base, AppsOp::Remove(n))]).is_err());
    }

    #[test]
    fn apps_without_a_list_in_the_file_start_from_the_defaults() {
        let base = Config::parse("").unwrap().launcher.apps;
        let out = edit_text(
            "[launcher]\nhide_missing = false\n",
            &[apps_op(&base, AppsOp::Push(Entry::App(app("x", "x -y"))))],
        )
        .unwrap();
        let apps = Config::parse(&out).unwrap().launcher.apps;
        assert_eq!(apps.len(), base.len() + 1);
        assert_eq!(apps[0], base[0]);
        assert!(out.starts_with("[launcher]\nhide_missing = false\napps = [\n  { name = \"Shell\", command = \"\", description = \"a new shell\" },\n"), "{out}");
    }

    #[test]
    fn apps_as_array_of_tables() {
        let text = "[[launcher.apps]]\nname = \"a\"\ncommand = \"a\"\n\n[[launcher.apps]]\nname = \"b\"\ncommand = \"b\"\n";
        let base = Config::parse(text).unwrap().launcher.apps;
        let out = edit_text(text, &[apps_op(&base, AppsOp::Swap(0, 1))]).unwrap();
        let names: Vec<_> = Config::parse(&out)
            .unwrap()
            .launcher
            .apps
            .into_iter()
            .map(|a| a.name)
            .collect();
        assert_eq!(names, ["b", "a"]);
        let out = edit_text(
            text,
            &[apps_op(&base, AppsOp::Push(Entry::App(app("c", "c"))))],
        )
        .unwrap();
        assert_eq!(Config::parse(&out).unwrap().launcher.apps.len(), 3);
    }

    #[test]
    fn add_a_program_pages() {
        let c = cx(
            "[launcher]\napps = [{ name = \"a\", command = \"sh\" }, { name = \"b\", command = \"sh\" }]\n",
        );
        let m = menu(&c, Page::Category(Category::Apps), None);
        let labels: Vec<_> = m.shown().map(|i| i.label.as_str()).collect();
        assert_eq!(labels, [ADD_LABEL, HIDE_LABEL, "a", "b"]);
        // Name, then command, then it is added.
        let mut m = menu(&c, Page::AddName, None);
        assert!(m.selected().is_none());
        for ch in "My app".chars() {
            m.key(&KeyEvent::from(KeyCode::Char(ch)));
        }
        let next = m.selected().unwrap().action.clone();
        assert_eq!(
            next,
            MenuAction::Settings(Action::Open(Page::AddCommand("My app".into()), None))
        );
        let mut m = menu(&c, Page::AddCommand("My app".into()), None);
        for ch in "nosuchprogram --x".chars() {
            m.key(&KeyEvent::from(KeyCode::Char(ch)));
        }
        let item = m.selected().unwrap();
        assert_eq!(item.label, "Add My app: nosuchprogram --x");
        assert_eq!(item.detail, "not installed: hidden in the launcher");
        let MenuAction::Settings(Action::Set { edits, then, pick }) = &item.action else {
            panic!("{:?}", item.action);
        };
        assert_eq!(
            (then, pick.as_str()),
            (&Page::Category(Category::Apps), "My app")
        );
        let out = edit_text("", edits).unwrap();
        let apps = Config::parse(&out).unwrap().launcher.apps;
        assert_eq!(apps.len(), 3);
        assert_eq!(apps[2], app("My app", "nosuchprogram --x"));
        // An app's page; editing a field starts from its value.
        let m = menu(&c, Page::App(1), None);
        let labels: Vec<_> = m.shown().map(|i| i.label.as_str()).collect();
        assert_eq!(
            labels,
            [
                "Name",
                "Command",
                "Description",
                "Open floating",
                "Move up",
                "Remove"
            ]
        );
        assert!(m.shown().last().unwrap().confirm.is_some());
        let m = menu(&c, Page::Field(0, Field::Command), None);
        assert_eq!(m.filter(), "sh");
        assert_eq!(m.selected().unwrap().label, "Save: sh");
    }

    #[test]
    fn menu_sizes() {
        let c = cx("[launcher]\nwidth = \"60%\"\n[help]\nheight = 20\n");
        let m = menu(&c, Page::Category(Category::Menus), None);
        assert_eq!(m.shown().count(), 12);
        assert_eq!(row(&m, "All menus: width").detail, "not all the same");
        assert_eq!(row(&m, "All menus: height").detail, "not all the same");
        // All menus at once.
        let all = menu(&c, Page::Choose(Setting::Size(MenuName::All, false)), None);
        let MenuAction::Settings(Action::Set { edits, .. }) =
            &row(&all, "50% of the screen").action
        else {
            panic!()
        };
        assert_eq!(edits.len(), 5);
        let out = edit_text(crate::config::EXAMPLE, edits).unwrap();
        let after = Context {
            config: Config::parse(&out).unwrap(),
            ..Context::default()
        };
        let m2 = menu(&after, Page::Category(Category::Menus), None);
        assert_eq!(row(&m2, "All menus: width").detail, "50% of the screen");
        assert_eq!(row(&m2, "Help menu width").detail, "50% of the screen");
        assert_eq!(row(&m2, "All menus: height").detail, "auto (fit)");
        assert_eq!(row(&m, "Launcher width").detail, "60% of the screen");
        assert_eq!(row(&m, "Help menu height").detail, "20 cells");
        assert_eq!(row(&m, "Settings menu width").detail, "auto (fit)");
        // Every choice writes a size that loads.
        for m in MenuName::ALL {
            for h in [false, true] {
                let setting = Setting::Size(m, h);
                let (table, key) = setting.place();
                for (word, value) in setting.choices(&c) {
                    let out =
                        edit_text(crate::config::EXAMPLE, &[Edit { table, key, value }]).unwrap();
                    let config = Config::parse(&out).unwrap();
                    let (w, ht) = m.size(&config);
                    assert_eq!(dim_word(if h { ht } else { w }), word);
                }
            }
        }
        // A size typed in.
        let mut m = menu(
            &c,
            Page::Choose(Setting::Size(MenuName::Power, false)),
            None,
        );
        assert_eq!(m.selected().unwrap().label, "auto (fit)");
        for ch in "72".chars() {
            m.key(&KeyEvent::from(KeyCode::Char(ch)));
        }
        let item = m.shown().last().unwrap();
        assert_eq!(item.label, "Use 72 cells");
        assert_eq!(
            item.action,
            MenuAction::Settings(Action::Set {
                edits: vec![Edit::set("power", "width", Value::Int(72))],
                then: Page::Category(Category::Menus),
                pick: "Power menu width".into(),
            })
        );
    }

    #[test]
    fn shortcuts() {
        use ratatui::crossterm::event::KeyModifiers;
        let c = cx("[keys]\nclose = [\"q\", \"X\"]\nzoom = []\n");
        let m = menu(&c, Page::Category(Category::Keys), None);
        assert_eq!(
            row(&m, "prefix: the key before every command").detail,
            "Ctrl-a"
        );
        assert_eq!(row(&m, "close the focused window").detail, "q, X");
        assert_eq!(row(&m, "zoom the focused window, or stop").detail, "none");
        assert_eq!(row(&m, "settings menu").detail, "s");
        assert!(!m.shown().any(|i| i.detail.contains("1, 2")));

        let m = menu(&c, Page::Key("close"), None);
        let labels: Vec<_> = m.shown().map(|i| i.label.as_str()).collect();
        assert_eq!(
            labels,
            [
                "Press a new key",
                "Add another key",
                "Remove q",
                "Remove X",
                "Back to the default"
            ]
        );
        assert_eq!(row(&m, "Back to the default").detail, "q");

        // Pressing a key: Alt-x replaces, F5 is added.
        let mut m = menu(&c, Page::PressKey("close", false), None);
        let Outcome::Run(MenuAction::Settings(Action::Set { edits, .. })) =
            m.key(&KeyEvent::new(KeyCode::Char('x'), KeyModifiers::ALT))
        else {
            panic!()
        };
        assert_eq!(
            edits,
            [Edit::set(
                "keys",
                "close",
                Value::List(vec!["Alt-x".into()])
            )]
        );
        let out = edit_text(crate::config::EXAMPLE, &edits).unwrap();
        Config::parse(&out).unwrap();
        let mut m = menu(&c, Page::PressKey("close", true), None);
        let Outcome::Run(MenuAction::Settings(Action::Set { edits, .. })) =
            m.key(&KeyEvent::from(KeyCode::F(5)))
        else {
            panic!()
        };
        assert_eq!(
            edits,
            [Edit::set(
                "keys",
                "close",
                Value::List(vec!["q".into(), "X".into(), "F5".into()])
            )]
        );
        // Esc cancels.
        assert_eq!(
            m.key(&KeyEvent::from(KeyCode::Esc)),
            Outcome::Run(MenuAction::Settings(Action::Open(Page::Key("close"), None)))
        );
        // A key another command has is refused when written.
        let mut m = menu(&c, Page::PressKey("close", false), None);
        let Outcome::Run(MenuAction::Settings(Action::Set { edits, .. })) =
            m.key(&KeyEvent::from(KeyCode::Char('z')))
        else {
            panic!()
        };
        let out = edit_text(crate::config::EXAMPLE, &edits).unwrap();
        let err = Config::check_text(&out, None).unwrap_err().to_string();
        assert!(err.contains("bound to both"), "{err}");
        // The prefix is one key, written as a string.
        let mut m = menu(&c, Page::PressKey(PREFIX, false), None);
        let Outcome::Run(MenuAction::Settings(Action::Set { edits, .. })) =
            m.key(&KeyEvent::new(KeyCode::Char('b'), KeyModifiers::CONTROL))
        else {
            panic!()
        };
        assert_eq!(
            edits,
            [Edit::set("keys", "prefix", Value::Str("Ctrl-b".into()))]
        );
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("termos-settings-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn scheme_entries_come_from_the_default_scheme() {
        let all = entries();
        assert_eq!(all[0].0, "border");
        assert_eq!(all[0].1, "unfocused window frames");
        assert!(all.iter().any(|(n, _)| n == "brightness"));
        let default: DocumentMut = BUILTIN_SCHEMES[0].1.parse().unwrap();
        assert_eq!(all.len(), default.len());
    }

    #[test]
    fn edit_console_colours() {
        let dir = temp_dir("console-colours");
        let c = Context {
            config: Config::parse("[colors]\nscheme = \"blue\"\n").unwrap(),
            file: Some(dir.join("config.toml")),
            dir: Some(dir.clone()),
            ..Context::default()
        };
        let m = menu(&c, Page::Category(Category::Console), None);
        assert_eq!(row(&m, PALETTE_TOGGLE).detail, "on");
        assert_eq!(row(&m, EDIT_PALETTE_LABEL).detail, "of blue");

        // magenta sets 10, classic none.
        let m = menu(&c, Page::Scheme("magenta".into()), None);
        assert_eq!(row(&m, PALETTE_LABEL).detail, "10 of 16 colours set");
        let m = menu(&c, Page::Scheme("classic".into()), None);
        assert!(row(&m, PALETTE_LABEL).detail.starts_with("none"));
        let m = menu(&c, Page::Palette("classic".into()), None);
        assert!(m.shown().all(|i| i.label != CLEAR_PALETTE_LABEL));
        assert_eq!(
            row(&m, "bright_blue").detail,
            "the console's own (colour 12, \"light-blue\")"
        );

        // Type a colour for classic's blue: the scheme gets a [console] table.
        let mut m = menu(&c, Page::PaletteColor("classic".into(), "blue"), None);
        assert_eq!(m.selected().unwrap().label, "not set");
        for ch in "#5F87FF".chars() {
            m.key(&KeyEvent::from(KeyCode::Char(ch)));
        }
        let item = m.selected().unwrap();
        assert_eq!(item.label, "Use #5f87ff");
        let MenuAction::Settings(Action::SetScheme { scheme, edits, .. }) = item.action.clone()
        else {
            panic!()
        };
        write_scheme(&c, &scheme, &edits).unwrap();
        let text = std::fs::read_to_string(dir.join("colors/classic.toml")).unwrap();
        let patch = crate::config::parse_scheme(&text).unwrap();
        assert_eq!(
            patch.console.blue,
            Some(ratatui::style::Color::Rgb(0x5f, 0x87, 0xff))
        );
        let m = menu(&c, Page::Palette("classic".into()), None);
        assert_eq!(row(&m, "blue").detail, "#5f87ff  (colour 4, \"blue\")");

        // Built-in: no remove (the toggle turns them off). Your own
        // scheme can drop them all.
        assert!(m.shown().all(|i| i.label != CLEAR_PALETTE_LABEL));
        std::fs::write(
            dir.join("colors/mine.toml"),
            "border = \"red\"\n[console]\nblue = \"#000000\"\n",
        )
        .unwrap();
        let m = menu(&c, Page::Palette("mine".into()), None);
        let MenuAction::Settings(Action::SetScheme { scheme, edits, .. }) =
            row(&m, CLEAR_PALETTE_LABEL).action.clone()
        else {
            panic!()
        };
        write_scheme(&c, &scheme, &edits).unwrap();
        assert!(palette_values(&c, "mine").iter().all(|(_, v)| v.is_none()));

        // An old copy of magenta without [console] shows magenta's, and
        // setting one colour writes them all.
        std::fs::write(dir.join("colors/magenta.toml"), "border = \"red\"\n").unwrap();
        assert_eq!(
            palette_values(&c, "magenta")
                .iter()
                .filter(|(_, v)| v.is_some())
                .count(),
            10
        );
        let m = menu(&c, Page::PaletteColor("magenta".into(), "red"), None);
        let mut m2 = m;
        for ch in "#123456".chars() {
            m2.key(&KeyEvent::from(KeyCode::Char(ch)));
        }
        let MenuAction::Settings(Action::SetScheme { scheme, edits, .. }) =
            m2.selected().unwrap().action.clone()
        else {
            panic!()
        };
        write_scheme(&c, &scheme, &edits).unwrap();
        let text = std::fs::read_to_string(dir.join("colors/magenta.toml")).unwrap();
        let patch = crate::config::parse_scheme(&text).unwrap();
        assert!(patch.console.red.is_some() && patch.console.blue.is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn console_colours_toggle_writes_colors_console() {
        let text = edit_text(
            "[colors]\nscheme = \"magenta\"\n",
            &[Edit::set("colors.console", "enable", Value::Bool(false))],
        )
        .unwrap();
        let config = Config::parse(&text).unwrap();
        assert!(!config.colors.console.enable);
        assert_eq!(config.color_settings.scheme.as_deref(), Some("magenta"));
    }

    #[test]
    fn edit_a_built_in_scheme_and_make_a_new_one() {
        let dir = temp_dir("schemes");
        let c = Context {
            config: Config::parse("[colors]\nscheme = \"blue\"\n").unwrap(),
            file: Some(dir.join("config.toml")),
            dir: Some(dir.clone()),
            ..Context::default()
        };
        let m = menu(&c, Page::Schemes, None);
        assert_eq!(m.shown().next().unwrap().label, NEW_SCHEME_LABEL);
        assert!(row(&m, "blue").detail.starts_with("in use, built in"));

        // The default scheme's border, as its file has it.
        let m = menu(&c, Page::Scheme("classic".into()), None);
        assert_eq!(
            row(&m, USE_LABEL).detail,
            "changes show at once while it is in use"
        );
        assert_eq!(row(&m, "border").detail, "dark-gray");
        assert_eq!(row(&m, "border_focused").detail, "cyan, bold");
        let m = menu(
            &c,
            Page::Entry("classic".into(), "border_focused".into()),
            None,
        );
        assert_eq!(row(&m, "Text colour").detail, "cyan");
        assert_eq!(row(&m, "Bold").detail, "on");
        assert_eq!(row(&m, "Background").detail, "not set");

        // Pick a base colour: the built-in scheme is saved to colors/.
        let m = menu(
            &c,
            Page::Color("classic".into(), "border".into(), false),
            None,
        );
        assert_eq!(m.selected().unwrap().label, "dark-gray");
        assert_eq!(row(&m, "dark-gray").detail, "in use");
        let MenuAction::Settings(Action::SetScheme { scheme, edits, .. }) =
            row(&m, "red").action.clone()
        else {
            panic!()
        };
        write_scheme(&c, &scheme, &edits).unwrap();
        let text = std::fs::read_to_string(dir.join("colors/classic.toml")).unwrap();
        assert!(text.contains("border = { fg = \"red\" }"), "{text}");
        assert!(text.contains("# unfocused window frames"));
        assert!(text.starts_with("# termos colour scheme \"classic\""));
        assert_eq!(text.lines().count(), BUILTIN_SCHEMES[0].1.lines().count());

        // A custom colour typed in.
        let mut m = menu(&c, Page::Color("classic".into(), "bar".into(), true), None);
        for ch in "#FF8800".chars() {
            m.key(&KeyEvent::from(KeyCode::Char(ch)));
        }
        let item = m.selected().unwrap();
        assert_eq!(item.label, "Use #ff8800");
        let MenuAction::Settings(Action::SetScheme { scheme, edits, .. }) = item.action.clone()
        else {
            panic!()
        };
        write_scheme(&c, &scheme, &edits).unwrap();
        let patch = crate::config::parse_scheme(
            &std::fs::read_to_string(dir.join("colors/classic.toml")).unwrap(),
        )
        .unwrap();
        assert!(patch.bar.is_some());
        let mut m = menu(&c, Page::Color("classic".into(), "bar".into(), true), None);
        for ch in "#12".chars() {
            m.key(&KeyEvent::from(KeyCode::Char(ch)));
        }
        assert!(m.shown().all(|i| !i.label.starts_with("Use")));

        // A new scheme from the one in use.
        let mut m = menu(&c, Page::NewScheme, None);
        for ch in "mine".chars() {
            m.key(&KeyEvent::from(KeyCode::Char(ch)));
        }
        assert_eq!(
            m.selected().unwrap().action,
            MenuAction::Settings(Action::CopyScheme {
                from: "blue".into(),
                to: "mine".into()
            })
        );
        copy_scheme(&c, "blue", "mine").unwrap();
        let text = std::fs::read_to_string(dir.join("colors/mine.toml")).unwrap();
        assert!(
            text.contains("\"mine\" (made from \"blue\")"),
            "{}",
            &text[..100]
        );
        assert!(copy_scheme(&c, "blue", "mine").is_err());
        let mut m = menu(&c, Page::NewScheme, None);
        for ch in "mine".chars() {
            m.key(&KeyEvent::from(KeyCode::Char(ch)));
        }
        assert_eq!(m.selected().unwrap().label, "mine is taken");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn custom_shortcuts() {
        use ratatui::crossterm::event::KeyModifiers;
        let c = cx("[keys]\ncustom = [{ key = \"b\", command = \"btop\" }]\n");
        let m = menu(&c, Page::Category(Category::Keys), None);
        assert_eq!(row(&m, "Custom: btop").detail, "b");
        assert!(m.shown().any(|i| i.label == ADD_CUSTOM_LABEL));
        assert!(!m.shown().any(|i| i.label.is_empty()));

        // Add one: command, how, key.
        let mut m = menu(&c, Page::CustomCommand(None), None);
        for ch in "firefox --new".chars() {
            m.key(&KeyEvent::from(KeyCode::Char(ch)));
        }
        assert_eq!(
            m.selected().unwrap().action,
            MenuAction::Settings(Action::Open(
                Page::AddCustomHow("firefox --new".into(), String::new()),
                None
            ))
        );
        let m = menu(
            &c,
            Page::AddCustomHow("firefox --new".into(), String::new()),
            None,
        );
        assert_eq!(
            row(&m, "in the background, no window").action,
            MenuAction::Settings(Action::Open(
                Page::AddCustomKey("firefox --new".into(), CustomAction::Run, String::new()),
                None
            ))
        );
        let mut m = menu(
            &c,
            Page::AddCustomKey("firefox --new".into(), CustomAction::Run, String::new()),
            None,
        );
        let Outcome::Run(MenuAction::Settings(Action::Set { edits, pick, .. })) =
            m.key(&KeyEvent::new(KeyCode::Char('f'), KeyModifiers::ALT))
        else {
            panic!()
        };
        assert_eq!(pick, "Custom: firefox --new");
        let out = edit_text(crate::config::EXAMPLE, &edits).unwrap();
        assert!(
            out.contains("custom = [\n  { key = \"Alt-f\", command = \"firefox --new\", action = \"run\" },\n]"),
            "{out}"
        );
        let config = Config::parse(&out).unwrap();
        assert_eq!(config.keys.custom.len(), 1);
        assert_eq!(config.keys.custom[0].action, CustomAction::Run);

        // A key another command has is refused; its own new key works.
        let mut m = menu(&c, Page::PressCustom(0), None);
        let Outcome::Run(MenuAction::Settings(Action::Set { edits, .. })) =
            m.key(&KeyEvent::from(KeyCode::Char('q')))
        else {
            panic!()
        };
        let text = "[keys]\ncustom = [{ key = \"b\", command = \"btop\" }]\n";
        let out = edit_text(text, &edits).unwrap();
        assert!(
            Config::check_text(&out, None)
                .unwrap_err()
                .to_string()
                .contains("bound to both")
        );
        let mut m = menu(&c, Page::PressCustom(0), None);
        let Outcome::Run(MenuAction::Settings(Action::Set { edits, .. })) =
            m.key(&KeyEvent::from(KeyCode::F(9)))
        else {
            panic!()
        };
        let out = edit_text(text, &edits).unwrap();
        assert_eq!(
            out,
            "[keys]\ncustom = [{ key = \"F9\", command = \"btop\" }]\n"
        );

        // Its page, and how it opens.
        let m = menu(&c, Page::Custom(0), None);
        assert_eq!(row(&m, "Opens").detail, "in a new window");
        let m = menu(&c, Page::CustomHow(0), None);
        assert_eq!(row(&m, "in a new window").detail, "in use");
        let MenuAction::Settings(Action::Set { edits, .. }) =
            &row(&m, "in a new floating window").action
        else {
            panic!()
        };
        let out = edit_text(text, edits).unwrap();
        assert_eq!(
            Config::parse(&out).unwrap().keys.custom[0].action,
            CustomAction::Float
        );

        // run with no command is an error.
        assert!(Config::parse("[keys]\ncustom = [{ key = \"b\", action = \"run\" }]\n").is_err());
        // The help menu lists it.
        let help = super::super::help::menu(&Default::default(), &c.config.keys);
        assert!(
            help.shown()
                .any(|i| i.label == "btop (in a new window)" && i.detail == "b")
        );
    }

    #[test]
    fn remove_rename_and_reset_schemes() {
        let dir = temp_dir("scheme-files");
        let c = |scheme: &str| {
            let mut config = Config::parse("").unwrap();
            config.color_settings.scheme = Some(scheme.into());
            Context {
                config,
                file: Some(dir.join("config.toml")),
                dir: Some(dir.clone()),
                ..Context::default()
            }
        };
        let now = c("classic");
        copy_scheme(&now, "classic", "mine").unwrap();
        let mine = c("mine");
        let m = menu(&mine, Page::Scheme("mine".into()), None);
        assert!(row(&m, "Remove").confirm.is_some());
        assert_eq!(row(&m, "Remove").detail, "the default scheme is used then");
        // A built-in one without a file has neither.
        let m = menu(&mine, Page::Scheme("blue".into()), None);
        assert!(
            !m.shown()
                .any(|i| i.label == "Remove" || i.label == "Rename")
        );

        // Rename the scheme in use: the config follows.
        let mut m = menu(&mine, Page::RenameScheme("mine".into()), None);
        assert_eq!(m.filter(), "mine");
        m.key(&KeyEvent::from(KeyCode::Char('2')));
        let action = m.selected().unwrap().action.clone();
        let MenuAction::Settings(action) = action else {
            panic!()
        };
        assert_eq!(
            action,
            Action::RenameScheme {
                from: "mine".into(),
                to: "mine2".into()
            }
        );
        let (edit, page, _) = scheme_file_action(&mine, &action).unwrap();
        assert_eq!(
            edit,
            Some(Edit::set("colors", "scheme", Value::Str("mine2".into())))
        );
        assert_eq!(page, Page::Scheme("mine2".into()));
        assert!(dir.join("colors/mine2.toml").exists() && !dir.join("colors/mine.toml").exists());
        // Taken names and built-ins are refused.
        let mut m = menu(&mine, Page::RenameScheme("mine2".into()), None);
        for _ in 0..5 {
            m.key(&KeyEvent::from(KeyCode::Backspace));
        }
        for ch in "blue".chars() {
            m.key(&KeyEvent::from(KeyCode::Char(ch)));
        }
        assert_eq!(
            m.selected().unwrap().label,
            "there is a scheme called blue already"
        );
        assert!(
            scheme_file_action(
                &mine,
                &Action::RenameScheme {
                    from: "classic".into(),
                    to: "x".into()
                }
            )
            .is_err()
        );

        // Remove the scheme in use: back to default.
        let mine2 = c("mine2");
        let (edit, page, _) =
            scheme_file_action(&mine2, &Action::RemoveScheme("mine2".into())).unwrap();
        assert_eq!(
            edit,
            Some(Edit::set("colors", "scheme", Value::Str("blue".into())))
        );
        assert_eq!(page, Page::Schemes);
        assert!(!dir.join("colors/mine2.toml").exists());

        // A changed built-in scheme can be reset.
        write_scheme(
            &now,
            "gray",
            &[Edit::set("", "border", Value::Style(Spec::default()))],
        )
        .unwrap();
        let m = menu(&now, Page::Scheme("gray".into()), None);
        assert!(row(&m, "Reset to the built-in colours").confirm.is_some());
        let (edit, _, _) = scheme_file_action(&now, &Action::RemoveScheme("gray".into())).unwrap();
        assert_eq!(edit, None);
        assert!(!dir.join("colors/gray.toml").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn new_shortcuts_list_the_launcher_apps() {
        let c = cx(
            "[launcher]\nhide_missing = false\napps = [{ name = \"Files\", command = \"mc\" }, { name = \"Shell\", command = \"\" }]\n",
        );
        let mut m = menu(&c, Page::CustomCommand(None), None);
        let labels: Vec<_> = m.shown().map(|i| i.label.as_str()).collect();
        assert_eq!(labels[..2], ["Files", "Shell"]);
        assert_eq!(
            row(&m, "Files").action,
            MenuAction::Settings(Action::Open(
                Page::AddCustomHow("mc".into(), "Files".into()),
                None
            ))
        );
        // Typing filters the apps and offers the typed command last.
        for ch in "htop".chars() {
            m.key(&KeyEvent::from(KeyCode::Char(ch)));
        }
        assert_eq!(m.shown().last().unwrap().label, "Next: how to open htop");
        // The app's name goes with the new shortcut.
        let mut m = menu(
            &c,
            Page::AddCustomKey("mc".into(), CustomAction::Float, "Files".into()),
            None,
        );
        let Outcome::Run(MenuAction::Settings(Action::Set { edits, pick, .. })) =
            m.key(&KeyEvent::from(KeyCode::Char('m')))
        else {
            panic!()
        };
        assert_eq!(pick, "Custom: Files");
        let out = edit_text("", &edits).unwrap();
        assert!(
            out.contains("{ key = \"m\", command = \"mc\", action = \"float\", name = \"Files\" }"),
            "{out}"
        );
    }

    #[test]
    fn choices_pick_the_one_in_use() {
        let c = cx("[layout]\ndefault = \"grid\"\n");
        let m = menu(&c, Page::Choose(Setting::Layout), None);
        let picked = m.selected().unwrap();
        assert_eq!(picked.label, "grid");
        assert_eq!(picked.detail, "in use");
        let labels: Vec<_> = m.shown().map(|i| i.label.as_str()).collect();
        assert_eq!(labels, ["split", "master", "grid", "monocle"]);
    }

    #[test]
    fn modules_go_back_in_their_usual_place() {
        let c = cx("[bar]\nleft = [\"workspaces\"]\ncenter = []\nright = [\"cpu\", \"clock\"]\n");
        let edits = place_module(&c, Module::Battery, Some(2));
        assert_eq!(
            edits,
            [Edit::set(
                "bar",
                "right",
                Value::List(vec!["cpu".into(), "battery".into(), "clock".into()])
            )]
        );
        let edits = place_module(&c, Module::Cpu, Some(0));
        assert_eq!(edits.len(), 2);
        assert!(edits.contains(&Edit::set(
            "bar",
            "left",
            Value::List(vec!["workspaces".into(), "cpu".into()])
        )));
        assert!(edits.contains(&Edit::set(
            "bar",
            "right",
            Value::List(vec!["clock".into()])
        )));
        let m = menu(&c, Page::Modules, None);
        assert_eq!(row(&m, "Clock").detail, "right");
        assert_eq!(row(&m, "Mode").detail, "off");
        assert!(place_module(&c, Module::Mode, None).is_empty());
    }

    #[test]
    fn scheme_list_has_own_files() {
        let dir = std::env::temp_dir().join(format!("termos-settings-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("colors")).unwrap();
        std::fs::write(dir.join("colors/mine.toml"), "").unwrap();
        std::fs::write(dir.join("colors/gray.toml"), "").unwrap();
        let list = schemes(Some(&dir));
        assert_eq!(list.first().map(String::as_str), Some("classic"));
        assert_eq!(list.last().map(String::as_str), Some("mine"));
        assert_eq!(list.iter().filter(|n| *n == "gray").count(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn write_refuses_a_broken_result_and_keeps_the_file() {
        let dir = std::env::temp_dir().join(format!("termos-settings-w-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        std::fs::write(&path, "# mine\n[colors]\nscheme = \"default\"\n").unwrap();
        let err = write(
            &path,
            &[Edit::set("colors", "scheme", Value::Str("nope".into()))],
        );
        assert!(err.is_err());
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "# mine\n[colors]\nscheme = \"default\"\n"
        );
        write(
            &path,
            &[Edit::set("colors", "scheme", Value::Str("gray".into()))],
        )
        .unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "# mine\n[colors]\nscheme = \"gray\"\n"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}
