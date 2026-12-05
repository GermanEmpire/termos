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
use super::size::Dim;
use super::{Menu, MenuAction, MenuItem, MenuSize};
use crate::bar::Module;
use crate::config::{BUILTIN_SCHEMES, Config, Corners, DEFAULT_SCHEME};
use crate::layout::{Arrange, MasterSide};
use crate::notify::Position;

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
    fn set(table: &'static str, key: &'static str, value: Value) -> Self {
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
}

impl Category {
    pub const ALL: [Category; 7] = [
        Category::Appearance,
        Category::Bars,
        Category::Layout,
        Category::Mouse,
        Category::Idle,
        Category::Notifications,
        Category::Console,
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
            Category::Console => "font size",
        }
    }
}

/// A page of the settings menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    /// The categories.
    Main,
    /// The settings in one category.
    Category(Category),
    /// The choices for one setting.
    Choose(Setting),
    /// The top bar's modules, each with where it sits.
    Modules,
    /// Where one module sits: left, center, right or off.
    Module(Module),
}

impl Page {
    /// The page Esc goes back to.
    pub fn back(self) -> Option<Page> {
        match self {
            Page::Main => None,
            Page::Category(_) => Some(Page::Main),
            Page::Choose(s) => Some(Page::Category(s.category())),
            Page::Modules => Some(Page::Category(Category::Bars)),
            Page::Module(_) => Some(Page::Modules),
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
    /// Read the config file again (after editing it by hand).
    Reload,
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
        }
    }
}

const SAME: &str = "as when plugged in";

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
    vec![
        (C::Appearance, Row::Choose(Setting::Scheme)),
        (C::Appearance, Row::Choose(Setting::Corners)),
        (C::Bars, toggle("Top bar", c.bar.show, "bar", "show")),
        (C::Bars, Row::Modules),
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
    ]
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
    let (title, items) = match page {
        Page::Main => ("Settings".to_string(), main_items(cx)),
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
            let (table, key) = setting.place();
            let items = setting
                .choices(cx)
                .into_iter()
                .map(|(label, value)| {
                    let detail = if label == now { "in use" } else { "" };
                    let edit = Edit { table, key, value };
                    MenuItem::new(
                        label,
                        detail,
                        settings(Action::Set {
                            edits: vec![edit],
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
                .collect();
            (format!("Settings: {} module", module_label(m)), items)
        }
    };
    let pick = match (page, pick) {
        (_, Some(p)) => Some(p.to_string()),
        (Page::Choose(s), None) => Some(s.current(cx)),
        _ => None,
    };
    let mut menu = Menu::new(title, items)
        .with_size(MenuSize {
            width: cx.look.width,
            height: cx.look.height,
        })
        .with_colors(cx.look.colors);
    if let Some(back) = page.back() {
        let label = match page {
            Page::Choose(s) => Some(s.label().to_string()),
            Page::Modules => Some(MODULES_LABEL.to_string()),
            Page::Module(m) => Some(module_label(m)),
            Page::Category(c) => Some(c.label().to_string()),
            Page::Main => None,
        };
        menu = menu.with_back(settings(Action::Open(back, label)));
    }
    if let Some(pick) = pick {
        menu.select_label(&pick);
    }
    menu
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
    for (c, row) in rows(cx) {
        let mut item = row_item(cx, c, row);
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
        Value::Str(s) => s.as_str().into(),
        Value::List(list) => {
            let mut a = Array::new();
            for s in list {
                a.push(s.as_str());
            }
            TomlValue::Array(a)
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
        for part in edit.table.split('.') {
            let item = table.entry(part).or_insert_with(toml_edit::table);
            table = item
                .as_table_like_mut()
                .ok_or_else(|| format!("`{}` in the config file is not a table", edit.table))?;
        }
        match &edit.value {
            None => {
                table.remove(edit.key);
            }
            Some(value) => {
                let mut new = to_toml(value);
                match table.get_mut(edit.key) {
                    Some(item) => {
                        if let Some(old) = item.as_value() {
                            *new.decor_mut() = old.decor().clone();
                        }
                        *item = Item::Value(new);
                    }
                    None => {
                        table.insert(edit.key, Item::Value(new));
                    }
                }
            }
        }
    }
    Ok(doc.to_string())
}

/// Write `edits` into the config file at `path` (made from the defaults
/// when there is none). The result must load, or nothing is written.
/// A symlinked file is written where the link points.
pub fn write(path: &Path, edits: &[Edit]) -> Result<(), String> {
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => crate::config::EXAMPLE.into(),
        Err(err) => return Err(format!("cannot read {}: {err}", path.display())),
    };
    let new = edit_text(&text, edits)?;
    let dir = path.parent();
    Config::check_text(&new, dir).map_err(|err| crate::config::one_line(&err))?;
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
    use super::*;
    use ratatui::crossterm::event::{KeyCode, KeyEvent};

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
        assert_eq!(row(&m, "Colour scheme").detail, "default");
        assert_eq!(m.shown().count(), 2);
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
        for cat in Category::ALL {
            assert!(all.iter().any(|(c, _)| *c == cat), "{cat:?} is empty");
        }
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
            super::super::Outcome::Run(MenuAction::Settings(Action::Open(
                Page::Category(Category::Idle),
                Some("Suspend after".into())
            )))
        );
        let mut m = menu(&c, Page::Main, None);
        assert_eq!(
            m.key(&KeyEvent::from(KeyCode::Esc)),
            super::super::Outcome::Close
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
        std::fs::write(dir.join("colors/green.toml"), "").unwrap();
        let list = schemes(Some(&dir));
        assert_eq!(list.first().map(String::as_str), Some("default"));
        assert_eq!(list.last().map(String::as_str), Some("mine"));
        assert_eq!(list.iter().filter(|n| *n == "green").count(), 1);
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
            &[Edit::set("colors", "scheme", Value::Str("green".into()))],
        )
        .unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "# mine\n[colors]\nscheme = \"green\"\n"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}
