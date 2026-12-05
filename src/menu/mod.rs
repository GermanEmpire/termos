//! Menus: a box drawn over the desktop with a filter line on top and a
//! list of items under it. Typing filters the list, the arrow keys pick an
//! item, Enter runs it and Esc closes the menu.
//!
//! This module is the base every termos menu is built on. A menu is a
//! title and a list of [`MenuItem`]s, each with a [`MenuAction`]; the
//! menu itself knows nothing about what the actions do. To add a menu:
//!
//! 1. write a module next to `launcher.rs` with a function that builds a
//!    [`Menu`] from its part of the config,
//! 2. add a [`MenuKind`] for it and build it in [`MenuKind::build`],
//! 3. bind a key to `Command::OpenMenu(MenuKind::...)` in the keymap,
//! 4. add any new [`MenuAction`] it needs and handle it in the app.
//!
//! Every menu shares the same keys, look and colours, takes a `width` and
//! `height` in its config table ([`MenuSize`]), and can show an icon for
//! the picked item ([`icons`]). Everything is plain ASCII unless the host
//! can show Unicode, so menus read the same on a bare Linux console.

pub mod common;
pub mod help;
pub mod icons;
pub mod launcher;
pub mod power;
pub mod settings;
pub mod size;
pub mod windows;

use std::cell::Cell;
use std::path::PathBuf;

use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::{Position, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Widget};

use crate::color::ColorDepth;
use crate::config::{Config, Theme};
use crate::layout::WindowId;
use crate::render::{self, Borders};
pub use common::MenuColors;
pub use icons::{Icon, Icons};
pub use size::MenuSize;

/// Which menu to open. Each kind builds its menu from the config.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuKind {
    /// The application launcher.
    Launcher,
    /// Log out, suspend, reboot, shut down.
    Power,
    /// Every open window, to jump to one.
    Windows,
    /// Every key binding.
    Help,
    /// The settings people change most, written into the config file.
    Settings,
}

impl MenuKind {
    /// Build the menu. `open` lists the open windows, for the windows menu.
    pub fn build(self, config: &MenuConfig, open: &[windows::OpenWindow]) -> Menu {
        let dir = config.dir.as_deref();
        match self {
            MenuKind::Launcher => launcher::menu(&config.launcher, dir),
            MenuKind::Power => power::menu(&config.power, dir),
            MenuKind::Windows => windows::menu(&config.windows, open, dir),
            MenuKind::Help => help::menu(&config.help, &config.keys),
            MenuKind::Settings => settings::menu(&config.settings, settings::Page::Main, None),
        }
    }
}

/// The parts of the config the menus are built from.
#[derive(Debug, Clone, Default)]
pub struct MenuConfig {
    pub launcher: launcher::Launcher,
    pub power: power::Power,
    pub windows: windows::Windows,
    pub help: help::Help,
    /// The config in force and its file, for the settings menu.
    pub settings: settings::Context,
    /// The key bindings, for the help menu.
    pub keys: crate::config::Keymap,
    /// The config file's directory, which relative paths (such as the
    /// icons directory) start from.
    pub dir: Option<PathBuf>,
}

impl MenuConfig {
    /// Take the menus' tables from the config, their colours fitted to
    /// the host terminal.
    /// `file` is the config file, which the settings menu writes.
    pub fn from_config(
        config: &Config,
        file: Option<PathBuf>,
        dir: Option<PathBuf>,
        depth: ColorDepth,
    ) -> Self {
        let mut out = Self {
            launcher: config.launcher.clone(),
            power: config.power.clone(),
            windows: config.windows.clone(),
            help: config.help.clone(),
            settings: settings::Context {
                look: config.settings.clone(),
                config: config.clone(),
                file,
                dir: dir.clone(),
            },
            keys: config.keys.clone(),
            dir,
        };
        out.launcher.colors = out.launcher.colors.fit(depth);
        out.power.colors = out.power.colors.fit(depth);
        out.windows.colors = out.windows.colors.fit(depth);
        out.help.colors = out.help.colors.fit(depth);
        out.settings.look.colors = out.settings.look.colors.fit(depth);
        out
    }
}

/// What picking an item does. The app carries it out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuAction {
    /// Open a window running `argv` (the shell when empty), floating or
    /// tiled.
    Open { argv: Vec<String>, float: bool },
    /// Run `argv` in the background, with no window (e.g. `systemctl
    /// reboot`).
    Run { argv: Vec<String> },
    /// Quit termos.
    Quit,
    /// Show this window: switch to its workspace and focus it.
    Focus(WindowId),
    /// Just close the menu (the help menu's lines).
    Close,
    /// Something in the settings menu: another page, or a change to the
    /// config file.
    Settings(settings::Action),
}

/// One line in a menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuItem {
    /// What the line says; the filter matches it first.
    pub label: String,
    /// Grey text on the right; the filter matches it too.
    pub detail: String,
    pub action: MenuAction,
    /// Only listed once something is typed (for long lists such as every
    /// program on `$PATH`).
    pub hidden: bool,
    /// A picture shown beside the list while this item is picked.
    pub icon: Option<Icon>,
    /// Ask this question ("Reboot?") and run the item only on `y`.
    pub confirm: Option<String>,
}

impl MenuItem {
    pub fn new(label: impl Into<String>, detail: impl Into<String>, action: MenuAction) -> Self {
        Self {
            label: label.into(),
            detail: detail.into(),
            action,
            hidden: false,
            icon: None,
            confirm: None,
        }
    }
}

/// What a key press in a menu means for the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The menu handled it; keep it open.
    Stay,
    /// Close the menu.
    Close,
    /// Carry out this action. The menu stays open until the app closes it,
    /// so it can show an error when the action fails.
    Run(MenuAction),
}

/// Makes an extra last item out of the typed text, such as "run what I
/// typed". `None` when the text makes no item.
#[derive(Clone)]
pub struct TypedItem(std::rc::Rc<MakeItem>);

/// What a [`TypedItem`] calls with the typed text.
pub type MakeItem = dyn Fn(&str) -> Option<MenuItem>;

/// Takes the next key press instead of the filter (to set a shortcut):
/// the action to run for that key.
#[derive(Clone)]
pub struct Capture(std::rc::Rc<dyn Fn(&KeyEvent) -> MenuAction>);

impl std::fmt::Debug for Capture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Capture")
    }
}

impl std::fmt::Debug for TypedItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TypedItem")
    }
}

/// An open menu: its items, what is typed, and which item is picked.
#[derive(Debug, Clone)]
pub struct Menu {
    title: String,
    items: Vec<MenuItem>,
    size: MenuSize,
    colors: MenuColors,
    typed: Option<TypedItem>,
    /// The words before the typed text: "Search: ", or what to type.
    prompt: String,
    /// Every key but Esc goes here instead.
    capture: Option<Capture>,
    /// What Esc does instead of closing the menu (go back a page).
    back: Option<MenuAction>,
    filter: String,
    /// The item made from the typed text, if any.
    typed_item: Option<MenuItem>,
    /// The items that match the filter, best first: indexes into `items`,
    /// with `items.len()` standing for `typed_item`.
    shown: Vec<usize>,
    selected: usize,
    /// A message shown under the filter line, e.g. why an item failed.
    error: Option<String>,
    /// Waiting for `y` to run the picked item, which asks first.
    confirming: bool,
    /// The first list row on screen, and how many rows fit, from the last
    /// draw (paging and scrolling depend on them).
    scroll: Cell<usize>,
    rows: Cell<usize>,
    /// Where the last draw put the menu's box and its list, for clicks.
    frame: Cell<Rect>,
    list: Cell<Rect>,
}

impl Menu {
    pub fn new(title: impl Into<String>, items: Vec<MenuItem>) -> Self {
        let mut menu = Self {
            title: title.into(),
            items,
            size: MenuSize::default(),
            colors: MenuColors::default(),
            typed: None,
            prompt: "Search: ".into(),
            capture: None,
            back: None,
            filter: String::new(),
            typed_item: None,
            shown: Vec::new(),
            selected: 0,
            error: None,
            confirming: false,
            scroll: Cell::new(0),
            rows: Cell::new(10),
            frame: Cell::new(Rect::default()),
            list: Cell::new(Rect::default()),
        };
        menu.refilter();
        menu
    }

    /// Give the menu a size from its config, instead of fitting it.
    pub fn with_size(mut self, size: MenuSize) -> Self {
        self.size = size;
        self
    }

    /// Give the menu its own colours from its config.
    pub fn with_colors(mut self, colors: MenuColors) -> Self {
        self.colors = colors;
        self
    }

    /// Pick the `n`th item shown.
    pub fn select(&mut self, n: usize) {
        if n < self.shown.len() {
            self.selected = n;
        }
    }

    /// Make Esc run `action` (such as going back a page) instead of
    /// closing the menu. With something typed, Esc clears it first.
    pub fn with_back(mut self, action: MenuAction) -> Self {
        self.back = Some(action);
        self
    }

    /// Pick the first item shown with this label, if there is one.
    pub fn select_label(&mut self, label: &str) {
        let found = self.shown().position(|item| item.label == label);
        if let Some(n) = found {
            self.selected = n;
        }
    }

    /// Offer an extra item made from the typed text, after the matches.
    pub fn with_typed(mut self, typed: impl Fn(&str) -> Option<MenuItem> + 'static) -> Self {
        self.typed = Some(TypedItem(std::rc::Rc::new(typed)));
        self.refilter();
        self
    }

    /// Take the next key press (but Esc) and run what `capture` makes of
    /// it; `prompt` says so on the filter line.
    pub fn with_capture(
        mut self,
        prompt: impl Into<String>,
        capture: impl Fn(&KeyEvent) -> MenuAction + 'static,
    ) -> Self {
        self.prompt = prompt.into();
        self.capture = Some(Capture(std::rc::Rc::new(capture)));
        self
    }

    /// Ask for text: `prompt` instead of "Search: " in front of what is
    /// typed, which starts as `text`.
    pub fn with_input(mut self, prompt: impl Into<String>, text: impl Into<String>) -> Self {
        self.prompt = format!("{} ", prompt.into().trim_end());
        self.filter = text.into();
        self.refilter();
        self
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn filter(&self) -> &str {
        &self.filter
    }

    /// Show a message in the menu, such as why an action failed.
    pub fn set_error(&mut self, error: impl Into<String>) {
        self.error = Some(error.into());
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    fn item(&self, index: usize) -> &MenuItem {
        match self.items.get(index) {
            Some(item) => item,
            None => self.typed_item.as_ref().expect("typed item is shown"),
        }
    }

    /// The items shown, best match first.
    pub fn shown(&self) -> impl Iterator<Item = &MenuItem> {
        self.shown.iter().map(|&i| self.item(i))
    }

    /// The picked item, if the list is not empty.
    pub fn selected(&self) -> Option<&MenuItem> {
        self.shown.get(self.selected).map(|&i| self.item(i))
    }

    /// Work out the shown items again after the filter changed. The pick
    /// goes back to the best match.
    fn refilter(&mut self) {
        let needle = self.filter.trim().to_lowercase();
        let mut scored: Vec<(u8, usize)> = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| !(item.hidden && needle.is_empty()))
            .filter_map(|(i, item)| Some((score(item, &needle)?, i)))
            .collect();
        // Stable: equal scores keep the menu's own order.
        scored.sort_by_key(|&(s, _)| s);
        self.shown = scored.into_iter().map(|(_, i)| i).collect();
        self.typed_item = self.typed.as_ref().and_then(|f| (f.0)(self.filter.trim()));
        if self.typed_item.is_some() {
            self.shown.push(self.items.len());
        }
        self.selected = 0;
        self.scroll.set(0);
    }

    fn step(&mut self, by: isize) {
        let len = self.shown.len();
        if len == 0 {
            return;
        }
        let at = self.selected as isize + by;
        self.selected = if by.abs() == 1 {
            // Single steps wrap around.
            at.rem_euclid(len as isize) as usize
        } else {
            at.clamp(0, len as isize - 1) as usize
        };
    }

    /// Handle a key press.
    pub fn key(&mut self, key: &KeyEvent) -> Outcome {
        if key.kind == KeyEventKind::Release {
            return Outcome::Stay;
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let page = self.rows.get().max(1) as isize;
        if let Some(capture) = &self.capture {
            if key.code == KeyCode::Esc && key.modifiers.is_empty() {
                return match &self.back {
                    Some(back) => Outcome::Run(back.clone()),
                    None => Outcome::Close,
                };
            }
            return Outcome::Run((capture.0)(key));
        }
        if self.confirming {
            // `y` runs it; any other key says no.
            self.confirming = false;
            let yes = matches!(key.code, KeyCode::Char('y' | 'Y')) && !ctrl && !alt;
            return match self.selected() {
                Some(item) if yes => Outcome::Run(item.action.clone()),
                _ => Outcome::Stay,
            };
        }
        match key.code {
            KeyCode::Esc if self.back.is_some() && !self.filter.is_empty() => {
                self.filter.clear();
                self.edited();
            }
            KeyCode::Backspace if self.filter.is_empty() && self.back.is_some() => {
                return Outcome::Run(self.back.clone().expect("checked"));
            }
            KeyCode::Esc => {
                return match &self.back {
                    Some(back) => Outcome::Run(back.clone()),
                    None => Outcome::Close,
                };
            }
            KeyCode::Char('c' | 'g') if ctrl => return Outcome::Close,
            KeyCode::Enter => {
                return match self.selected() {
                    Some(item) if item.confirm.is_some() => {
                        self.confirming = true;
                        Outcome::Stay
                    }
                    Some(item) => Outcome::Run(item.action.clone()),
                    None => Outcome::Stay,
                };
            }
            KeyCode::Up | KeyCode::BackTab => self.step(-1),
            KeyCode::Down | KeyCode::Tab => self.step(1),
            KeyCode::Char('p' | 'k') if ctrl => self.step(-1),
            KeyCode::Char('n' | 'j') if ctrl => self.step(1),
            KeyCode::PageUp => self.step(-page),
            KeyCode::PageDown => self.step(page),
            KeyCode::Home => self.selected = 0,
            KeyCode::End => self.selected = self.shown.len().saturating_sub(1),
            KeyCode::Backspace => {
                self.filter.pop();
                self.edited();
            }
            KeyCode::Char('u') if ctrl => {
                self.filter.clear();
                self.edited();
            }
            KeyCode::Char('w') if ctrl => {
                let trimmed = self.filter.trim_end().len();
                let start = self.filter[..trimmed]
                    .rfind(char::is_whitespace)
                    .map_or(0, |i| i + 1);
                self.filter.truncate(start);
                self.edited();
            }
            KeyCode::Char(c) if !ctrl && !alt => {
                self.filter.push(c);
                self.edited();
            }
            _ => {}
        }
        Outcome::Stay
    }

    /// A left click at cell `x, y`: an item runs (as Enter would, asking
    /// first where it asks), a click outside the menu closes it.
    pub fn click(&mut self, x: u16, y: u16) -> Outcome {
        let at = Position::new(x, y);
        if !self.frame.get().contains(at) {
            return Outcome::Close;
        }
        let list = self.list.get();
        if !list.contains(at) {
            return Outcome::Stay;
        }
        let n = self.scroll.get() + usize::from(y - list.y);
        if n >= self.shown.len() {
            return Outcome::Stay;
        }
        if self.confirming {
            // A second click on the same item says yes.
            self.confirming = false;
            if n != self.selected {
                self.selected = n;
                return Outcome::Stay;
            }
            return match self.selected() {
                Some(item) => Outcome::Run(item.action.clone()),
                None => Outcome::Stay,
            };
        }
        self.selected = n;
        match self.selected() {
            Some(item) if item.confirm.is_some() => {
                self.confirming = true;
                Outcome::Stay
            }
            Some(item) => Outcome::Run(item.action.clone()),
            None => Outcome::Stay,
        }
    }

    /// A wheel step: the pick moves one item, without wrapping around.
    pub fn wheel(&mut self, down: bool) {
        self.confirming = false;
        let len = self.shown.len();
        if len == 0 {
            return;
        }
        self.selected = if down {
            (self.selected + 1).min(len - 1)
        } else {
            self.selected.saturating_sub(1)
        };
    }

    fn edited(&mut self) {
        self.error = None;
        self.refilter();
    }
}

/// How well an item matches the (lowercase) filter: lower is better.
/// `None` when it does not match. An empty filter matches everything.
/// The label's start beats a word in it, which beats the middle of a
/// word; then the label's letters in order, then the detail.
fn score(item: &MenuItem, needle: &str) -> Option<u8> {
    if needle.is_empty() {
        return Some(0);
    }
    let label = item.label.to_lowercase();
    if label.starts_with(needle) {
        return Some(0);
    }
    if let Some(at) = label.find(needle) {
        // A match at the start of a word beats one inside a word.
        let word_start = label[..at]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_alphanumeric());
        return Some(if word_start { 1 } else { 2 });
    }
    // Loose matches only for the menu's own items: hidden ones are a long
    // list (every program), where they would bury the good matches.
    if item.hidden {
        return None;
    }
    if is_subsequence(needle, &label) {
        return Some(3);
    }
    if item.detail.to_lowercase().contains(needle) {
        return Some(4);
    }
    None
}

/// Every character of `needle` appears in `hay`, in order.
fn is_subsequence(needle: &str, hay: &str) -> bool {
    let mut hay = hay.chars();
    needle.chars().all(|n| hay.any(|h| h == n))
}

// ---------------------------------------------------------------------------
// Drawing

/// The widest and tallest a menu gets.
const MAX_WIDTH: u16 = 64;
const MAX_LIST_ROWS: u16 = 16;
/// The most room an icon makes a fitted menu take; a bigger icon is cut.
const MAX_ICON_WIDTH: u16 = 30;
const MAX_ICON_HEIGHT: u16 = 12;

/// Draw `menu` centred on `area`, above whatever is there. Returns where
/// the cursor goes (the end of the filter line).
pub fn draw(
    menu: &Menu,
    theme: &Theme,
    borders: Borders,
    area: Rect,
    buf: &mut Buffer,
) -> Option<Position> {
    let unicode = borders.unicode();
    const MIN_WIDTH: u16 = 12;
    const MIN_HEIGHT: u16 = 4;
    if area.width < MIN_WIDTH || area.height < MIN_HEIGHT {
        return None;
    }
    let theme = &menu.colors.apply(theme);
    let message = if menu.confirming {
        menu.selected()
            .and_then(|item| item.confirm.as_ref())
            .map(|q| format!("{q} y = yes, any other key = no"))
    } else {
        menu.error.clone()
    };
    let text_width = |s: &str| Line::from(s).width() as u16;
    // Sized by the items listed before typing, so the box does not jump
    // about as the list changes; longer lines are cut.
    let widest = menu
        .items
        .iter()
        .filter(|item| !item.hidden)
        .map(|item| text_width(&item.label) + text_width(&item.detail) + 3)
        .max()
        .unwrap_or(0)
        .max(text_width(&menu.title) + 4)
        .max(message.as_deref().map_or(0, &text_width))
        .max(32);
    // Room for the biggest icon, when any item has one: the picture, a
    // space each side and a dividing line.
    let icons = menu.items.iter().filter_map(|item| item.icon.as_ref());
    let icon_width = icons
        .clone()
        .flat_map(|icon| icon.iter().map(|l| text_width(l)))
        .max()
        .unwrap_or(0)
        .min(MAX_ICON_WIDTH);
    let icon_height = icons
        .map(|icon| icon.len() as u16)
        .max()
        .unwrap_or(0)
        .min(MAX_ICON_HEIGHT);
    let panel_fit = if icon_width > 0 { icon_width + 3 } else { 0 };
    let fit_width = (widest + 4).min(MAX_WIDTH) + panel_fit;
    let width = menu
        .size
        .width
        .resolve(fit_width, area.width)
        .max(MIN_WIDTH);
    // The frame, the filter line, maybe an error line, then the list.
    let error_rows = u16::from(message.is_some());
    let fixed = 3 + error_rows;
    let fit_rows = (menu.shown.len().max(1) as u16)
        .min(MAX_LIST_ROWS)
        .max(icon_height.min(MAX_LIST_ROWS));
    let height = menu
        .size
        .height
        .resolve(fixed + fit_rows, area.height)
        .max(MIN_HEIGHT);
    let rect = Rect::new(
        area.x + (area.width - width) / 2,
        // A little above the middle, where the eye looks first.
        area.y + (area.height - height) / 3,
        width,
        height,
    );

    menu.frame.set(rect);
    menu.list.set(Rect::default());
    Clear.render(rect, buf);
    buf.set_style(rect, theme.menu);
    Block::bordered()
        .border_set(borders.set())
        .border_style(theme.menu.patch(theme.menu_border))
        .title(Line::from(Span::styled(
            format!(" {} ", menu.title),
            theme.menu.patch(theme.menu_title),
        )))
        .render(rect, buf);
    let inner = Rect::new(rect.x + 1, rect.y + 1, rect.width - 2, rect.height - 2);
    if inner.height == 0 {
        return None;
    }

    // The filter line: a prompt and what is typed, its end kept in view.
    let prompt = menu.prompt.as_str();
    let room = inner.width.saturating_sub(text_width(prompt) + 1) as usize;
    let chars: Vec<char> = menu.filter.chars().collect();
    let visible: String = chars[chars.len().saturating_sub(room)..].iter().collect();
    let filter_line = Line::from(vec![
        Span::styled(prompt, theme.menu.patch(theme.menu_border)),
        Span::styled(visible.clone(), theme.menu),
    ]);
    filter_line.render(Rect::new(inner.x, inner.y, inner.width, 1), buf);
    let cursor = Position::new(
        (inner.x + text_width(prompt) + text_width(&visible)).min(inner.right() - 1),
        inner.y,
    );

    let mut y = inner.y + 1;
    if let Some(error) = &message
        && y < inner.bottom()
    {
        Line::from(Span::styled(
            error.as_str(),
            theme.menu.patch(theme.menu_error),
        ))
        .render(Rect::new(inner.x, y, inner.width, 1), buf);
        y += 1;
    }

    // The icon panel on the right, when there is room for it beside a
    // useful list.
    let rows_rect = Rect::new(inner.x, y, inner.width, inner.bottom().saturating_sub(y));
    let panel = if icon_width > 0 && inner.width >= 24 {
        (icon_width + 3).min(inner.width / 2)
    } else {
        0
    };
    let list_width = inner.width - panel;
    if panel > 0 && rows_rect.height > 0 {
        let x = inner.x + list_width;
        let bar = if unicode { "\u{2502}" } else { "|" };
        for row in rows_rect.y..rows_rect.bottom() {
            buf[(x, row)]
                .set_symbol(bar)
                .set_style(theme.menu.patch(theme.menu_border));
        }
        if let Some(icon) = menu.selected().and_then(|item| item.icon.as_ref()) {
            let at = Rect::new(x + 2, rows_rect.y, panel - 3, rows_rect.height);
            render::draw_wallpaper(icon, theme.menu.patch(theme.menu_icon), at, buf);
        }
    }

    // The list, scrolled so the pick stays in view.
    let rows = rows_rect.height as usize;
    menu.rows.set(rows);
    if rows == 0 {
        return Some(cursor);
    }
    let mut scroll = menu.scroll.get();
    if menu.selected < scroll {
        scroll = menu.selected;
    } else if menu.selected >= scroll + rows {
        scroll = menu.selected + 1 - rows;
    }
    scroll = scroll.min(menu.shown.len().saturating_sub(rows));
    menu.scroll.set(scroll);
    menu.list
        .set(Rect::new(inner.x, y, list_width, rows as u16));

    if menu.shown.is_empty() {
        if menu.capture.is_some() {
            // Waiting for a key: the prompt says it all.
            return Some(cursor);
        }
        let empty = Line::from(Span::styled(
            " nothing matches",
            theme.menu.patch(theme.menu_detail),
        ));
        empty.render(Rect::new(inner.x, y, list_width, 1), buf);
        return Some(cursor);
    }
    for (row, (i, item)) in menu.shown().enumerate().skip(scroll).take(rows).enumerate() {
        let line = Rect::new(inner.x, y + row as u16, list_width, 1);
        let picked = i == menu.selected;
        let base = if picked {
            theme.menu.patch(theme.menu_selected)
        } else {
            theme.menu
        };
        buf.set_style(line, base);
        let detail_style = if picked {
            base
        } else {
            base.patch(theme.menu_detail)
        };
        // The detail sits on the right; the label gets the rest.
        let detail = format!("{} ", item.detail);
        let detail_width = if item.detail.is_empty() {
            0
        } else {
            // As much as the label leaves, and at least half the line.
            let label = text_width(&item.label) + 2;
            text_width(&detail).min((line.width / 2).max(line.width.saturating_sub(label)))
        };
        if detail_width > 0 {
            let at = Rect::new(line.right() - detail_width, line.y, detail_width, 1);
            Line::from(Span::styled(detail, detail_style)).render(at, buf);
        }
        let label_width = line.width.saturating_sub(detail_width + 1);
        let marker = if picked { ">" } else { " " };
        Line::from(vec![
            Span::styled(marker, base),
            Span::styled(item.label.as_str(), base),
        ])
        .render(Rect::new(line.x, line.y, label_width, 1), buf);
    }
    // More items above or below than fit: say so on the frame.
    let mut more = |s: &str, y: u16| {
        let x = (inner.x + list_width).saturating_sub(4);
        Span::styled(s.to_string(), theme.menu.patch(theme.menu_border))
            .render(Rect::new(x, y, 3, 1), buf)
    };
    if scroll > 0 {
        more(" ^ ", rect.y);
    }
    if scroll + rows < menu.shown.len() {
        more(" v ", rect.bottom() - 1);
    }
    Some(cursor)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(argv: &[&str]) -> MenuAction {
        MenuAction::Open {
            argv: argv.iter().map(|s| s.to_string()).collect(),
            float: false,
        }
    }

    fn menu() -> Menu {
        Menu::new(
            "Apps",
            vec![
                MenuItem::new("Shell", "bash", open(&[])),
                MenuItem::new("htop", "processes", open(&["htop"])),
                MenuItem::new("Midnight Commander", "files", open(&["mc"])),
                MenuItem::new("vim", "editor", open(&["vim"])),
                MenuItem {
                    hidden: true,
                    ..MenuItem::new("hexdump", "command", open(&["hexdump"]))
                },
            ],
        )
    }

    fn labels(menu: &Menu) -> Vec<&str> {
        menu.shown().map(|i| i.label.as_str()).collect()
    }

    fn press(menu: &mut Menu, code: KeyCode) -> Outcome {
        menu.key(&KeyEvent::from(code))
    }

    fn typing(menu: &mut Menu, text: &str) {
        for c in text.chars() {
            press(menu, KeyCode::Char(c));
        }
    }

    #[test]
    fn clicks_run_items_and_close_outside() {
        let mut m = menu();
        let area = Rect::new(0, 0, 80, 24);
        let mut buf = Buffer::empty(area);
        draw(&m, &Theme::default(), Borders::Square, area, &mut buf);
        let list = m.list.get();
        assert!(list.height >= 4);
        // The third row is Midnight Commander.
        assert_eq!(m.click(list.x + 2, list.y + 2), Outcome::Run(open(&["mc"])));
        // Inside the box but not on an item: nothing.
        let frame = m.frame.get();
        assert_eq!(m.click(frame.x + 1, frame.y), Outcome::Stay);
        assert_eq!(m.click(0, 0), Outcome::Close);
        m.wheel(true);
        assert_eq!(m.selected().unwrap().label, "vim");
        m.wheel(true);
        assert_eq!(m.selected().unwrap().label, "vim");
    }

    #[test]
    fn a_click_asks_first_where_enter_would() {
        let mut item = MenuItem::new("Shut down", "", open(&["poweroff"]));
        item.confirm = Some("Shut down?".into());
        let mut m = Menu::new("Power", vec![item, MenuItem::new("Other", "", open(&[]))]);
        let area = Rect::new(0, 0, 80, 24);
        let mut buf = Buffer::empty(area);
        draw(&m, &Theme::default(), Borders::Square, area, &mut buf);
        let list = m.list.get();
        assert_eq!(m.click(list.x, list.y), Outcome::Stay);
        draw(&m, &Theme::default(), Borders::Square, area, &mut buf);
        let list = m.list.get();
        assert_eq!(m.click(list.x, list.y), Outcome::Run(open(&["poweroff"])));
    }

    #[test]
    fn lists_everything_but_hidden_items_at_first() {
        let m = menu();
        assert_eq!(labels(&m), ["Shell", "htop", "Midnight Commander", "vim"]);
        assert_eq!(m.selected().unwrap().label, "Shell");
    }

    #[test]
    fn typing_filters_best_match_first() {
        let mut m = menu();
        typing(&mut m, "h");
        // Prefix matches first, in menu order, then the rest.
        assert_eq!(
            labels(&m),
            ["htop", "hexdump", "Shell", "Midnight Commander"]
        );
        typing(&mut m, "top");
        assert_eq!(labels(&m), ["htop"]);
        for _ in 0..4 {
            press(&mut m, KeyCode::Backspace);
        }
        assert_eq!(labels(&m).len(), 4);
    }

    #[test]
    fn matches_words_letters_and_details() {
        let mut m = menu();
        typing(&mut m, "comm");
        // A word start in the label. Hidden items only match their label.
        assert_eq!(labels(&m), ["Midnight Commander"]);
        let mut m = menu();
        typing(&mut m, "mdc");
        assert_eq!(labels(&m), ["Midnight Commander"]);
        let mut m = menu();
        typing(&mut m, "EDIT");
        assert_eq!(labels(&m), ["vim"]);
    }

    #[test]
    fn arrows_pick_and_wrap() {
        let mut m = menu();
        press(&mut m, KeyCode::Up);
        assert_eq!(m.selected().unwrap().label, "vim");
        press(&mut m, KeyCode::Down);
        press(&mut m, KeyCode::Down);
        assert_eq!(m.selected().unwrap().label, "htop");
        press(&mut m, KeyCode::End);
        assert_eq!(m.selected().unwrap().label, "vim");
        press(&mut m, KeyCode::PageDown);
        assert_eq!(m.selected().unwrap().label, "vim");
        press(&mut m, KeyCode::Home);
        assert_eq!(m.selected().unwrap().label, "Shell");
    }

    #[test]
    fn enter_runs_and_esc_closes() {
        let mut m = menu();
        press(&mut m, KeyCode::Down);
        assert_eq!(press(&mut m, KeyCode::Enter), Outcome::Run(open(&["htop"])));
        assert_eq!(press(&mut m, KeyCode::Esc), Outcome::Close);
        typing(&mut m, "zzz");
        assert_eq!(press(&mut m, KeyCode::Enter), Outcome::Stay);
    }

    #[test]
    fn ctrl_keys_edit_the_filter() {
        let mut m = menu();
        typing(&mut m, "foo bar");
        m.key(&KeyEvent::new(KeyCode::Char('w'), KeyModifiers::CONTROL));
        assert_eq!(m.filter(), "foo ");
        m.key(&KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
        assert_eq!(m.filter(), "");
    }

    #[test]
    fn typed_item_comes_last() {
        fn run(text: &str) -> Option<MenuItem> {
            (!text.is_empty()).then(|| MenuItem::new(format!("run {text}"), "", open(&[text])))
        }
        let mut m = menu().with_typed(run);
        assert_eq!(labels(&m).len(), 4);
        typing(&mut m, "zzz");
        assert_eq!(labels(&m), ["run zzz"]);
        assert_eq!(press(&mut m, KeyCode::Enter), Outcome::Run(open(&["zzz"])));
    }

    #[test]
    fn confirm_asks_first() {
        let mut items = menu().items;
        items[1].confirm = Some("Really htop?".into());
        let mut m = Menu::new("Apps", items);
        press(&mut m, KeyCode::Down);
        // Enter only asks.
        assert_eq!(press(&mut m, KeyCode::Enter), Outcome::Stay);
        let (buf, _) = screen(&m, false, 60, 12);
        assert!(
            text(&buf).contains("Really htop? y = yes"),
            "{}",
            text(&buf)
        );
        // Any key but y says no.
        assert_eq!(press(&mut m, KeyCode::Enter), Outcome::Stay);
        let (buf, _) = screen(&m, false, 60, 12);
        assert!(!text(&buf).contains("Really"));
        press(&mut m, KeyCode::Enter);
        assert_eq!(
            press(&mut m, KeyCode::Char('y')),
            Outcome::Run(open(&["htop"]))
        );
        // Items without a question run straight away.
        press(&mut m, KeyCode::Up);
        assert_eq!(press(&mut m, KeyCode::Enter), Outcome::Run(open(&[])));
    }

    #[test]
    fn errors_clear_on_typing() {
        let mut m = menu();
        m.set_error("cannot run");
        assert_eq!(m.error(), Some("cannot run"));
        typing(&mut m, "x");
        assert_eq!(m.error(), None);
    }

    fn screen(m: &Menu, unicode: bool, w: u16, h: u16) -> (Buffer, Option<Position>) {
        let area = Rect::new(0, 0, w, h);
        let mut buf = Buffer::empty(area);
        let cursor = draw(m, &Theme::default(), unicode.into(), area, &mut buf);
        (buf, cursor)
    }

    fn text(buf: &Buffer) -> String {
        let area = buf.area;
        (0..area.height)
            .map(|y| {
                (0..area.width)
                    .map(|x| buf[(x, y)].symbol().to_string())
                    .collect::<String>()
                    .trim_end()
                    .to_string()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn draws_a_box_in_ascii() {
        let mut m = menu();
        typing(&mut m, "h");
        let (buf, cursor) = screen(&m, false, 60, 12);
        let t = text(&buf);
        assert!(t.contains("+ Apps ---"), "{t}");
        assert!(t.contains("|Search: h "), "{t}");
        assert!(t.contains("|>htop"), "{t}");
        assert!(t.contains("processes |"), "{t}");
        assert!(t.is_ascii(), "{t}");
        let cursor = cursor.unwrap();
        assert_eq!(buf[(cursor.x - 1, cursor.y)].symbol(), "h");
    }

    #[test]
    fn scrolls_to_keep_the_pick_in_view() {
        let items = (0..40)
            .map(|i| MenuItem::new(format!("item {i}"), "", open(&[])))
            .collect();
        let mut m = Menu::new("Long", items);
        let (buf, _) = screen(&m, false, 50, 10);
        assert!(text(&buf).contains(" v "));
        press(&mut m, KeyCode::End);
        let (buf, _) = screen(&m, false, 50, 10);
        let t = text(&buf);
        assert!(t.contains(">item 39"), "{t}");
        assert!(t.contains(" ^ "), "{t}");
        assert!(!t.contains("item 0 "), "{t}");
    }

    #[test]
    fn size_comes_from_the_config() {
        use size::Dim;
        let m = menu().with_size(MenuSize {
            width: Dim::Cells(40),
            height: Dim::Percent(50),
        });
        let (buf, _) = screen(&m, false, 80, 24);
        let t = text(&buf);
        let rows: Vec<&str> = t
            .lines()
            .filter(|l| l.contains('|') || l.contains('+'))
            .collect();
        assert_eq!(rows.len(), 12, "{t}");
        assert_eq!(rows[0].trim().len(), 40, "{t}");
        // Bigger than the screen: the screen.
        let m = menu().with_size(MenuSize {
            width: Dim::Cells(500),
            height: Dim::Cells(500),
        });
        let (buf, _) = screen(&m, false, 30, 10);
        assert!(text(&buf).lines().all(|l| l.len() == 30), "{}", text(&buf));
    }

    #[test]
    fn shows_the_picked_items_icon() {
        let icon: Icon = std::rc::Rc::new(vec!["/\\".into(), "\\/".into()]);
        let mut items = menu().items;
        items[1].icon = Some(icon);
        let mut m = Menu::new("Apps", items);
        let (buf, _) = screen(&m, false, 60, 12);
        let t = text(&buf);
        // No icon for the shell: an empty panel.
        assert!(!t.contains("/\\"), "{t}");
        assert!(t.contains("bash |"), "{t}");
        press(&mut m, KeyCode::Down);
        let (buf, _) = screen(&m, false, 60, 12);
        let t = text(&buf);
        assert!(t.contains(r"processes | /\ |"), "{t}");
        assert!(t.contains(r"files | \/ |"), "{t}");
    }

    #[test]
    fn tiny_screens_draw_nothing() {
        let (buf, cursor) = screen(&menu(), false, 8, 3);
        assert!(cursor.is_none());
        assert_eq!(text(&buf).trim(), "");
    }
}
