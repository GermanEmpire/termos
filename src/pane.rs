//! One window's terminal state: an alacritty_terminal `Term` fed by the
//! bytes its app writes. This module does no I/O, so it can be tested
//! without a PTY: bytes go in, replies for the PTY come out.

use std::sync::mpsc;

use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::term::{Config, Term, TermMode};
use alacritty_terminal::vte::ansi::{CursorShape, Processor};

use crate::color;

/// Nominal cell size in pixels, reported to apps that ask (CSI 14 t).
/// Text terminals have no pixels; this keeps the answers plausible.
const CELL_WIDTH: u16 = 8;
const CELL_HEIGHT: u16 = 16;

/// Lines of scrollback kept per window.
const SCROLLBACK: usize = 10_000;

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
}

pub struct Pane {
    term: Term<Listener>,
    parser: Processor,
    events: mpsc::Receiver<Event>,
    size: Size,
    title: Option<String>,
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
        }
    }

    /// Parse output from the app.
    pub fn feed(&mut self, bytes: &[u8]) -> Effects {
        self.parser.advance(&mut self.term, bytes);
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
                // Clipboard access (OSC 52) needs an allowlist first; see the
                // design doc's risks table. The rest only matter to a GUI.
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
        Some((cursor.point.column.0 as u16, row as u16, cursor.shape))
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
