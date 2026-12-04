//! One window's terminal state: an alacritty_terminal `Term` fed by the
//! bytes its app writes. This module does no I/O, so it can be tested
//! without a PTY: bytes go in, replies for the PTY come out.

use std::sync::mpsc;

use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Boundary, Column, Direction, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::search::{Match, RegexSearch};
use alacritty_terminal::term::{Config, Osc52, Term, TermMode};
use alacritty_terminal::vi_mode::ViMotion;
use alacritty_terminal::vte::ansi::{CursorShape, Processor};

use crate::color;

/// Nominal cell size in pixels, reported to apps that ask (CSI 14 t).
/// Text terminals have no pixels; this keeps the answers plausible.
const CELL_WIDTH: u16 = 8;
const CELL_HEIGHT: u16 = 16;

/// Lines of scrollback kept per window, until `[scrollback] lines` says
/// otherwise.
pub const SCROLLBACK: usize = 10_000;

/// A size in character cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Size {
    pub cols: u16,
    pub rows: u16,
}

impl Size {
    pub fn new(cols: u16, rows: u16) -> Self {
        // A zero-sized grid panics inside alacritty_terminal.
        Self {
            cols: cols.max(1),
            rows: rows.max(1),
        }
    }
}

impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.rows as usize
    }
    fn screen_lines(&self) -> usize {
        self.rows as usize
    }
    fn columns(&self) -> usize {
        self.cols as usize
    }
}

/// Collects the events `Term` emits while it parses, so they can be handled
/// after `advance` returns, without borrowing the term twice.
#[derive(Clone)]
pub struct Listener(mpsc::Sender<Event>);

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        let _ = self.0.send(event);
    }
}

/// What the app asked for while its output was parsed.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Effects {
    /// Bytes to write back to the app's PTY (answers to queries).
    pub reply: Vec<u8>,
    /// The app rang the bell.
    pub bell: bool,
    /// The app copied this text with OSC 52 (when apps may).
    pub copy: Option<String>,
}

/// Copy mode: the keyboard moves a cursor through the window's history
/// and selects text. alacritty_terminal's vi mode does the moving.
#[derive(Debug, Default)]
pub struct CopyState {
    /// The search being typed, and which way it goes.
    pub prompt: Option<(String, Direction)>,
    /// The last search, for `n` and `N`.
    last: Option<(String, Direction)>,
    /// The match the cursor is on, to highlight.
    found: Option<Match>,
}

pub struct Pane {
    term: Term<Listener>,
    parser: Processor,
    events: mpsc::Receiver<Event>,
    size: Size,
    title: Option<String>,
    /// Copy mode, while it is on.
    copy: Option<CopyState>,
    /// Where a mouse selection started, in the grid.
    anchor: Option<Point>,
}

impl Pane {
    pub fn new(size: Size) -> Self {
        let (tx, events) = mpsc::channel();
        let config = Config {
            scrolling_history: SCROLLBACK,
            ..Config::default()
        };
        Self {
            term: Term::new(config, &size, Listener(tx)),
            parser: Processor::new(),
            events,
            size,
            title: None,
            copy: None,
            anchor: None,
        }
    }

    /// How many lines of history to keep, and whether the app may copy
    /// to the clipboard with OSC 52. Reading the clipboard is never
    /// allowed: any app could read what you copied.
    pub fn set_options(&mut self, scrollback: usize, app_copy: bool) {
        let config = Config {
            scrolling_history: scrollback,
            osc52: if app_copy {
                Osc52::OnlyCopy
            } else {
                Osc52::Disabled
            },
            ..Config::default()
        };
        self.term.set_options(config);
    }

    /// Parse output from the app.
    pub fn feed(&mut self, bytes: &[u8]) -> Effects {
        self.parser.advance(&mut self.term, bytes);
        if let Some(copy) = self.copy.as_mut() {
            // The lines moved under the match.
            copy.found = None;
        }
        self.drain_events()
    }

    fn drain_events(&mut self) -> Effects {
        let mut effects = Effects::default();
        while let Ok(event) = self.events.try_recv() {
            match event {
                Event::PtyWrite(text) => effects.reply.extend_from_slice(text.as_bytes()),
                Event::ColorRequest(index, format) => {
                    let rgb = color::query_rgb(index, self.term.colors());
                    effects.reply.extend_from_slice(format(rgb).as_bytes());
                }
                Event::TextAreaSizeRequest(format) => {
                    let size = self.window_size();
                    effects.reply.extend_from_slice(format(size).as_bytes());
                }
                Event::Title(title) => self.title = Some(title),
                Event::ResetTitle => self.title = None,
                Event::Bell => effects.bell = true,
                // Only when `set_options` allowed it.
                Event::ClipboardStore(_, text) => effects.copy = Some(text),
                // Clipboard reads are never answered; the rest only
                // matter to a GUI.
                _ => {}
            }
        }
        effects
    }

    fn window_size(&self) -> WindowSize {
        WindowSize {
            num_lines: self.size.rows,
            num_cols: self.size.cols,
            cell_width: CELL_WIDTH,
            cell_height: CELL_HEIGHT,
        }
    }

    pub fn resize(&mut self, size: Size) {
        let size = Size::new(size.cols, size.rows);
        if size != self.size {
            self.size = size;
            self.term.resize(size);
        }
    }

    pub fn size(&self) -> Size {
        self.size
    }

    pub fn mode(&self) -> TermMode {
        *self.term.mode()
    }

    pub fn term(&self) -> &Term<Listener> {
        &self.term
    }

    /// Scroll the view into the history (`lines` > 0) or back towards
    /// the bottom. Returns whether the view moved.
    pub fn scroll(&mut self, lines: i32) -> bool {
        let before = self.display_offset();
        self.term.scroll_display(Scroll::Delta(lines));
        self.display_offset() != before
    }

    /// Back to the bottom, where the app writes. Returns whether it moved.
    pub fn scroll_to_bottom(&mut self) -> bool {
        let before = self.display_offset();
        self.term.scroll_display(Scroll::Bottom);
        before != 0
    }

    /// How many lines up into the history the view is.
    pub fn display_offset(&self) -> usize {
        self.term.grid().display_offset()
    }

    /// The window title the app set with OSC 0/2, if any.
    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    /// Where to draw the cursor, relative to the pane's top-left corner,
    /// or `None` when it is hidden or scrolled out of view.
    pub fn cursor(&self) -> Option<(u16, u16, CursorShape)> {
        let content = self.term.renderable_content();
        let cursor = content.cursor;
        if cursor.shape == CursorShape::Hidden {
            return None;
        }
        let row = cursor.point.line.0 + content.display_offset as i32;
        if row < 0 || row >= self.size.rows as i32 {
            return None;
        }
        // Copy mode's cursor is always a block, whatever the app set.
        let shape = if self.copy.is_some() {
            CursorShape::Block
        } else {
            cursor.shape
        };
        Some((cursor.point.column.0 as u16, row as u16, shape))
    }

    // -----------------------------------------------------------------
    // Selection and copy mode

    /// The grid point at `col, row` of the window as it shows now.
    fn view_point(&self, col: u16, row: u16) -> Point {
        let col = col.min(self.size.cols - 1);
        let row = row.min(self.size.rows - 1);
        let line = i32::from(row) - self.display_offset() as i32;
        Point::new(Line(line), Column(usize::from(col)))
    }

    /// Whether the cell at `col, row` of the view is selected, and
    /// whether it is in the search match copy mode's cursor is on.
    pub fn marks(&self) -> Marks {
        let selection = self
            .term
            .selection
            .as_ref()
            .and_then(|s| s.to_range(&self.term));
        let found = self.copy.as_ref().and_then(|c| c.found.clone());
        Marks {
            selection,
            found,
            offset: self.display_offset() as i32,
        }
    }

    /// Start a mouse selection at `col, row`: by cells, words or lines.
    pub fn select_start(&mut self, col: u16, row: u16, ty: SelectionType) {
        let point = self.view_point(col, row);
        self.anchor = Some(point);
        self.term.selection = Some(Selection::new(ty, point, Side::Left));
        if self.copy.is_some() {
            self.term.vi_goto_point(point);
        }
    }

    /// Stretch the mouse selection to `col, row`. Both the cell it
    /// started on and this one are in it, whichever way it goes.
    pub fn select_to(&mut self, col: u16, row: u16) {
        let Some(anchor) = self.anchor else {
            return;
        };
        let Some(ty) = self.term.selection.as_ref().map(|s| s.ty) else {
            return;
        };
        let point = self.view_point(col, row);
        let (from, to) = if point >= anchor {
            (Side::Left, Side::Right)
        } else {
            (Side::Right, Side::Left)
        };
        let mut selection = Selection::new(ty, anchor, from);
        selection.update(point, to);
        self.term.selection = Some(selection);
        if self.copy.is_some() {
            self.term.vi_mode_cursor.point = point;
        }
    }

    /// The selected text, if anything is selected.
    pub fn selection_text(&self) -> Option<String> {
        self.term
            .selection_to_string()
            .filter(|text| !text.is_empty())
    }

    pub fn has_selection(&self) -> bool {
        self.term
            .selection
            .as_ref()
            .and_then(|s| s.to_range(&self.term))
            .is_some()
    }

    pub fn clear_selection(&mut self) {
        self.term.selection = None;
        self.anchor = None;
    }

    pub fn in_copy(&self) -> bool {
        self.copy.is_some()
    }

    pub fn copy_state(&self) -> Option<&CopyState> {
        self.copy.as_ref()
    }

    pub fn copy_state_mut(&mut self) -> Option<&mut CopyState> {
        self.copy.as_mut()
    }

    /// Turn copy mode on, with its cursor where the app's cursor is (or
    /// at the top, when the view is scrolled away from it).
    pub fn enter_copy(&mut self) {
        if self.copy.is_none() {
            self.term.toggle_vi_mode();
            self.copy = Some(CopyState::default());
        }
    }

    /// Turn copy mode off: the selection goes, and the view goes back to
    /// the bottom, where the app writes.
    pub fn leave_copy(&mut self) {
        if self.copy.take().is_some() {
            self.term.toggle_vi_mode();
        }
        self.clear_selection();
        self.scroll_to_bottom();
    }

    /// Move copy mode's cursor.
    pub fn motion(&mut self, motion: ViMotion) {
        self.term.vi_motion(motion);
    }

    /// Move copy mode's cursor and the view up (`lines` > 0) or down.
    pub fn page(&mut self, lines: i32) {
        self.term.vi_mode_cursor = self.term.vi_mode_cursor.scroll(&self.term, lines);
        self.term.scroll_display(Scroll::Delta(lines));
    }

    /// Copy mode's cursor to the oldest line of the history.
    pub fn goto_top(&mut self) {
        let line = self.term.topmost_line();
        self.term.vi_goto_point(Point::new(line, Column(0)));
    }

    /// Copy mode's cursor to the last line, where the app writes.
    pub fn goto_bottom(&mut self) {
        let line = self.term.bottommost_line();
        self.term.vi_goto_point(Point::new(line, Column(0)));
    }

    /// Start selecting at copy mode's cursor, by cells, lines or a block;
    /// the same kind again stops, another kind switches to it.
    pub fn toggle_selection(&mut self, ty: SelectionType) {
        let point = self.term.vi_mode_cursor.point;
        match self.term.selection.as_mut() {
            Some(s) if s.ty == ty && !s.is_empty() => self.clear_selection(),
            Some(s) if !s.is_empty() => s.ty = ty,
            _ => {
                let mut selection = Selection::new(ty, point, Side::Left);
                selection.include_all();
                self.term.selection = Some(selection);
            }
        }
    }

    /// The line copy mode's cursor is on, as text.
    pub fn cursor_line_text(&self) -> String {
        let line = self.term.vi_mode_cursor.point.line;
        let last = Column(self.term.columns() - 1);
        let text = self
            .term
            .bounds_to_string(Point::new(line, Column(0)), Point::new(line, last));
        text.trim_end().to_string()
    }

    /// Search for `pattern` (a regex; lower case ignores case) from copy
    /// mode's cursor, and put the cursor on the match. Returns false
    /// when nothing matches or the pattern is no regex.
    pub fn search(&mut self, pattern: &str, dir: Direction) -> bool {
        let Ok(mut regex) = RegexSearch::new(pattern) else {
            return false;
        };
        let cursor = self.term.vi_mode_cursor.point;
        let origin = match dir {
            Direction::Right => cursor.add(&self.term, Boundary::None, 1),
            Direction::Left => cursor.sub(&self.term, Boundary::None, 1),
        };
        let side = match dir {
            Direction::Right => Side::Left,
            Direction::Left => Side::Right,
        };
        let Some(found) = self.term.search_next(&mut regex, origin, dir, side, None) else {
            return false;
        };
        self.term.vi_goto_point(*found.start());
        if let Some(copy) = self.copy.as_mut() {
            copy.found = Some(found);
            copy.last = Some((pattern.to_string(), dir));
        }
        true
    }

    /// The last search again: the same way, or (`reverse`) the other.
    pub fn search_again(&mut self, reverse: bool) -> bool {
        let Some((pattern, dir)) = self.copy.as_ref().and_then(|c| c.last.clone()) else {
            return false;
        };
        let way = match (dir, reverse) {
            (d, false) => d,
            (Direction::Right, true) => Direction::Left,
            (Direction::Left, true) => Direction::Right,
        };
        let found = self.search(&pattern, way);
        // `N` does not turn the search around for good.
        if let Some(copy) = self.copy.as_mut() {
            copy.last = Some((pattern, dir));
        }
        found
    }
}

/// What to highlight in a pane's view.
pub struct Marks {
    selection: Option<alacritty_terminal::selection::SelectionRange>,
    found: Option<Match>,
    offset: i32,
}

impl Marks {
    /// Whether anything is highlighted at all.
    pub fn any(&self) -> bool {
        self.selection.is_some() || self.found.is_some()
    }

    /// Is the cell at `col, row` of the view selected, and is it in the
    /// search match?
    pub fn at(&self, col: u16, row: u16) -> (bool, bool) {
        let point = Point::new(Line(i32::from(row) - self.offset), Column(usize::from(col)));
        let selected = self.selection.as_ref().is_some_and(|s| s.contains(point));
        let found = self.found.as_ref().is_some_and(|m| m.contains(&point));
        (selected, found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_cursor_position_report() {
        let mut pane = Pane::new(Size::new(80, 24));
        pane.feed(b"\x1b[5;10H");
        let effects = pane.feed(b"\x1b[6n");
        assert_eq!(effects.reply, b"\x1b[5;10R");
    }

    #[test]
    fn answers_device_attributes() {
        let mut pane = Pane::new(Size::new(80, 24));
        let effects = pane.feed(b"\x1b[c");
        assert!(effects.reply.starts_with(b"\x1b[?"), "{:?}", effects.reply);
    }

    #[test]
    fn answers_background_colour_query() {
        let mut pane = Pane::new(Size::new(80, 24));
        let effects = pane.feed(b"\x1b]11;?\x07");
        let reply = String::from_utf8(effects.reply).unwrap();
        assert!(reply.starts_with("\x1b]11;rgb:0000/0000/0000"), "{reply:?}");
    }

    #[test]
    fn tracks_title_and_bell() {
        let mut pane = Pane::new(Size::new(80, 24));
        let effects = pane.feed(b"\x1b]2;hello\x07\x07");
        assert_eq!(pane.title(), Some("hello"));
        assert!(effects.bell);
    }

    #[test]
    fn cursor_follows_output_and_can_hide() {
        let mut pane = Pane::new(Size::new(80, 24));
        pane.feed(b"abc\r\nde");
        assert_eq!(pane.cursor().map(|c| (c.0, c.1)), Some((2, 1)));
        pane.feed(b"\x1b[?25l");
        assert_eq!(pane.cursor(), None);
    }

    #[test]
    fn tracks_modes() {
        let mut pane = Pane::new(Size::new(80, 24));
        assert!(!pane.mode().contains(TermMode::APP_CURSOR));
        pane.feed(b"\x1b[?1h\x1b[?2004h");
        assert!(pane.mode().contains(TermMode::APP_CURSOR));
        assert!(pane.mode().contains(TermMode::BRACKETED_PASTE));
    }

    #[test]
    fn scrolls_through_history() {
        let mut pane = Pane::new(Size::new(20, 5));
        for i in 0..30 {
            pane.feed(format!("line {i}\r\n").as_bytes());
        }
        assert!(pane.scroll(3));
        assert_eq!(pane.display_offset(), 3);
        // The cursor is below the view now.
        assert_eq!(pane.cursor(), None);
        assert!(pane.scroll_to_bottom());
        assert_eq!(pane.display_offset(), 0);
        assert!(!pane.scroll(-1));
    }

    #[test]
    fn resize_never_goes_to_zero() {
        let mut pane = Pane::new(Size::new(80, 24));
        pane.resize(Size { cols: 0, rows: 0 });
        assert_eq!(pane.size(), Size::new(1, 1));
        pane.feed(b"still fine");
    }
}
