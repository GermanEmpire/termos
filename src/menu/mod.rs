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
//! Everything is plain ASCII unless the host can show Unicode, so menus
//! read the same on a bare Linux console.

pub mod launcher;

use std::cell::Cell;

use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::{Position, Rect};
use ratatui::symbols::border;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Widget};

use crate::config::{Config, Theme};
use crate::render::ASCII_BORDER;

/// Which menu to open. Each kind builds its menu from the config.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuKind {
    /// The application launcher.
    Launcher,
}

impl MenuKind {
    pub fn build(self, config: &MenuConfig) -> Menu {
        match self {
            MenuKind::Launcher => launcher::menu(&config.launcher),
        }
    }
}

/// The parts of the config the menus are built from.
#[derive(Debug, Clone, Default)]
pub struct MenuConfig {
    pub launcher: launcher::Launcher,
}

impl MenuConfig {
    pub fn from_config(config: &Config) -> Self {
        Self {
            launcher: config.launcher.clone(),
        }
    }
}

/// What picking an item does. The app carries it out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuAction {
    /// Open a window running `argv` (the shell when empty), floating or
    /// tiled.
    Open { argv: Vec<String>, float: bool },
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
}

impl MenuItem {
    pub fn new(label: impl Into<String>, detail: impl Into<String>, action: MenuAction) -> Self {
        Self {
            label: label.into(),
            detail: detail.into(),
            action,
            hidden: false,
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
pub type TypedItem = fn(&str) -> Option<MenuItem>;

/// An open menu: its items, what is typed, and which item is picked.
#[derive(Debug, Clone)]
pub struct Menu {
    title: String,
    items: Vec<MenuItem>,
    typed: Option<TypedItem>,
    filter: String,
    /// The item made from the typed text, if any.
    typed_item: Option<MenuItem>,
    /// The items that match the filter, best first: indexes into `items`,
    /// with `items.len()` standing for `typed_item`.
    shown: Vec<usize>,
    selected: usize,
    /// A message shown under the filter line, e.g. why an item failed.
    error: Option<String>,
    /// The first list row on screen, and how many rows fit, from the last
    /// draw (paging and scrolling depend on them).
    scroll: Cell<usize>,
    rows: Cell<usize>,
}

impl Menu {
    pub fn new(title: impl Into<String>, items: Vec<MenuItem>) -> Self {
        let mut menu = Self {
            title: title.into(),
            items,
            typed: None,
            filter: String::new(),
            typed_item: None,
            shown: Vec::new(),
            selected: 0,
            error: None,
            scroll: Cell::new(0),
            rows: Cell::new(10),
        };
        menu.refilter();
        menu
    }

    /// Offer an extra item made from the typed text, after the matches.
    pub fn with_typed(mut self, typed: TypedItem) -> Self {
        self.typed = Some(typed);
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
        self.typed_item = self.typed.and_then(|f| f(self.filter.trim()));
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
        match key.code {
            KeyCode::Esc => return Outcome::Close,
            KeyCode::Char('c' | 'g') if ctrl => return Outcome::Close,
            KeyCode::Enter => {
                return match self.selected() {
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

/// Draw `menu` centred on `area`, above whatever is there. Returns where
/// the cursor goes (the end of the filter line).
pub fn draw(
    menu: &Menu,
    theme: &Theme,
    unicode: bool,
    area: Rect,
    buf: &mut Buffer,
) -> Option<Position> {
    if area.width < 12 || area.height < 4 {
        return None;
    }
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
        .max(32);
    let width = (widest + 4).min(MAX_WIDTH).min(area.width);
    // The frame, the filter line, maybe an error line, then the list.
    let error_rows = u16::from(menu.error.is_some());
    let fixed = 3 + error_rows;
    let list_rows = (menu.shown.len().max(1) as u16)
        .min(MAX_LIST_ROWS)
        .min(area.height.saturating_sub(fixed));
    let height = (fixed + list_rows).min(area.height);
    let rect = Rect::new(
        area.x + (area.width - width) / 2,
        // A little above the middle, where the eye looks first.
        area.y + (area.height - height) / 3,
        width,
        height,
    );

    Clear.render(rect, buf);
    buf.set_style(rect, theme.menu);
    Block::bordered()
        .border_set(if unicode { border::PLAIN } else { ASCII_BORDER })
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
    let prompt = "Search: ";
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
    if let Some(error) = &menu.error
        && y < inner.bottom()
    {
        Line::from(Span::styled(
            error.as_str(),
            theme.menu.patch(theme.menu_error),
        ))
        .render(Rect::new(inner.x, y, inner.width, 1), buf);
        y += 1;
    }

    // The list, scrolled so the pick stays in view.
    let rows = inner.bottom().saturating_sub(y) as usize;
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

    if menu.shown.is_empty() {
        let empty = Line::from(Span::styled(
            " nothing matches",
            theme.menu.patch(theme.menu_detail),
        ));
        empty.render(Rect::new(inner.x, y, inner.width, 1), buf);
        return Some(cursor);
    }
    for (row, (i, item)) in menu.shown().enumerate().skip(scroll).take(rows).enumerate() {
        let line = Rect::new(inner.x, y + row as u16, inner.width, 1);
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
            text_width(&detail).min(line.width / 2)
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
        let x = rect.right().saturating_sub(5);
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
        let cursor = draw(m, &Theme::default(), unicode, area, &mut buf);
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
    fn tiny_screens_draw_nothing() {
        let (buf, cursor) = screen(&menu(), false, 8, 3);
        assert!(cursor.is_none());
        assert_eq!(text(&buf).trim(), "");
    }
}
