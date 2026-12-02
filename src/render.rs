//! Draw a pane's screen into a ratatui buffer. ratatui then diffs the
//! buffer against the last frame and sends only the cells that changed.

use alacritty_terminal::term::cell::Flags;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::symbols::border;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Widget};

use crate::color::{self, ColorDepth};
use crate::pane::Pane;

pub fn draw_pane(pane: &Pane, area: Rect, buf: &mut Buffer, depth: ColorDepth) {
    let term = pane.term();
    let content = term.renderable_content();
    let offset = content.display_offset as i32;
    let colors = content.colors;
    let mut symbol = String::new();

    for indexed in content.display_iter {
        let row = indexed.point.line.0 + offset;
        let col = indexed.point.column.0;
        if row < 0 || row as u16 >= area.height || col >= area.width as usize {
            continue;
        }
        let cell = indexed.cell;
        // The second half of a wide character: ratatui skips it on its own
        // once the first half is drawn.
        if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
            continue;
        }

        let (fg, fg_dim) = color::convert(cell.fg, colors, depth);
        let (bg, _) = color::convert(cell.bg, colors, depth);
        let mut modifier = modifiers(cell.flags);
        if fg_dim {
            modifier |= Modifier::DIM;
        }

        let x = area.x + col as u16;
        let y = area.y + row as u16;
        let Some(out) = buf.cell_mut((x, y)) else {
            continue;
        };
        out.reset();
        out.set_fg(fg).set_bg(bg).modifier = modifier;

        // A tab leaves '\t' in its first cell, and a wide character that did
        // not fit at the end of a line leaves a spacer: both draw as blanks.
        let c = if cell.c == '\t' || cell.flags.contains(Flags::LEADING_WIDE_CHAR_SPACER) {
            ' '
        } else {
            cell.c
        };
        match cell.zerowidth() {
            Some(extra) if !extra.is_empty() => {
                symbol.clear();
                symbol.push(c);
                symbol.extend(extra.iter());
                out.set_symbol(&symbol);
            }
            _ => {
                out.set_char(c);
            }
        }
    }
}

/// Frame characters for consoles and locales without Unicode.
const ASCII_BORDER: border::Set<'static> = border::Set {
    top_left: "+",
    top_right: "+",
    bottom_left: "+",
    bottom_right: "+",
    vertical_left: "|",
    vertical_right: "|",
    horizontal_top: "-",
    horizontal_bottom: "-",
};

/// How to draw one window's frame.
pub struct Frame<'a> {
    pub title: &'a str,
    pub focused: bool,
    /// Shown on the right of the title bar, e.g. that the prefix is armed.
    pub badge: Option<&'a str>,
    pub unicode: bool,
}

/// Draw a window's frame around `area`: the top edge is its title bar.
/// The focused window gets a bright, bold frame and a reversed title, which
/// still stands out on an 8-colour console.
pub fn draw_frame(frame: &Frame, area: Rect, buf: &mut Buffer) {
    let (border, title) = if frame.focused {
        (
            Style::new().fg(Color::Cyan).add_modifier(Modifier::BOLD),
            Style::new().add_modifier(Modifier::REVERSED | Modifier::BOLD),
        )
    } else {
        (Style::new().fg(Color::DarkGray), Style::new())
    };
    let mut block = Block::bordered()
        .border_set(if frame.unicode {
            border::PLAIN
        } else {
            ASCII_BORDER
        })
        .border_style(border)
        .title(Line::from(Span::styled(
            format!(" {} ", frame.title),
            title,
        )));
    if let Some(badge) = frame.badge {
        block = block.title_top(
            Line::from(Span::styled(
                format!(" {badge} "),
                Style::new().fg(Color::Yellow).add_modifier(Modifier::BOLD),
            ))
            .right_aligned(),
        );
    }
    block.render(area, buf);
}

/// Key hints on the bar at the bottom: the key, then what it does.
const HINTS: &[(&str, &str)] = &[
    ("Enter", "new"),
    ("x", "close"),
    ("hjkl", "focus"),
    ("o", "next"),
    ("v", "split"),
    ("q", "quit"),
];

/// Extra hints while the prefix waits for its key.
const ARMED_HINTS: &[(&str, &str)] = &[("a", "send Ctrl-a"), ("Esc", "cancel")];

/// Draw the shortcut bar along `area` (one line). It lists the commands
/// that follow `Ctrl-a`, and lights up while `Ctrl-a` waits for its key.
/// Hints that do not fit are left off from the end. Plain ASCII and the
/// eight basic colours, so it reads the same on a bare console.
pub fn draw_hints(armed: bool, area: Rect, buf: &mut Buffer) {
    let bar = Style::new().fg(Color::White).bg(Color::Blue);
    let key = bar.fg(Color::Yellow).add_modifier(Modifier::BOLD);
    let label = if armed {
        Style::new()
            .fg(Color::Black)
            .bg(Color::Yellow)
            .add_modifier(Modifier::BOLD)
    } else {
        key
    };
    buf.set_style(area, bar);

    let width = area.width as usize;
    let lead = if armed {
        " Ctrl-a ... "
    } else {
        " Ctrl-a then "
    };
    let mut spans = vec![Span::styled(lead, label), Span::styled(" ", bar)];
    let mut used = lead.len() + 1;
    let extra = if armed { ARMED_HINTS } else { &[] };
    for (k, what) in HINTS.iter().chain(extra) {
        let len = k.len() + 1 + what.len() + 2;
        if used + len > width {
            break;
        }
        used += len;
        spans.push(Span::styled(*k, key));
        spans.push(Span::styled(format!(" {what}  "), bar));
    }
    Line::from(spans).render(area, buf);
}

fn modifiers(flags: Flags) -> Modifier {
    let mut m = Modifier::empty();
    if flags.contains(Flags::BOLD) {
        m |= Modifier::BOLD;
    }
    if flags.contains(Flags::DIM) {
        m |= Modifier::DIM;
    }
    if flags.contains(Flags::ITALIC) {
        m |= Modifier::ITALIC;
    }
    if flags.intersects(Flags::ALL_UNDERLINES) {
        m |= Modifier::UNDERLINED;
    }
    if flags.contains(Flags::INVERSE) {
        m |= Modifier::REVERSED;
    }
    if flags.contains(Flags::HIDDEN) {
        m |= Modifier::HIDDEN;
    }
    if flags.contains(Flags::STRIKEOUT) {
        m |= Modifier::CROSSED_OUT;
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pane::Size;

    fn render(pane: &Pane) -> Buffer {
        let size = pane.size();
        let area = Rect::new(0, 0, size.cols, size.rows);
        let mut buf = Buffer::empty(area);
        draw_pane(pane, area, &mut buf, ColorDepth::Ansi16);
        buf
    }

    fn row(buf: &Buffer, y: u16) -> String {
        (0..buf.area.width).map(|x| buf[(x, y)].symbol()).collect()
    }

    #[test]
    fn draws_text() {
        let mut pane = Pane::new(Size::new(10, 3));
        pane.feed(b"hello\r\nworld");
        let buf = render(&pane);
        assert_eq!(row(&buf, 0), "hello     ");
        assert_eq!(row(&buf, 1), "world     ");
    }

    #[test]
    fn draws_colours_and_attributes() {
        let mut pane = Pane::new(Size::new(10, 1));
        pane.feed(b"\x1b[1;31;44mX\x1b[0m\x1b[7mY\x1b[38;2;250;0;0mZ");
        let buf = render(&pane);
        let x = &buf[(0, 0)];
        assert_eq!((x.fg, x.bg), (Color::Red, Color::Blue));
        assert!(x.modifier.contains(Modifier::BOLD));
        assert!(buf[(1, 0)].modifier.contains(Modifier::REVERSED));
        assert_eq!(buf[(2, 0)].fg, Color::LightRed);
    }

    #[test]
    fn alternate_screen_and_back() {
        let mut pane = Pane::new(Size::new(10, 2));
        pane.feed(b"shell");
        pane.feed(b"\x1b[?1049h\x1b[2J\x1b[Hvim");
        assert_eq!(row(&render(&pane), 0), "vim       ");
        pane.feed(b"\x1b[?1049l");
        assert_eq!(row(&render(&pane), 0), "shell     ");
    }

    #[test]
    fn wide_characters_take_two_cells() {
        let mut pane = Pane::new(Size::new(6, 1));
        pane.feed("a漢b".as_bytes());
        let buf = render(&pane);
        assert_eq!(buf[(0, 0)].symbol(), "a");
        assert_eq!(buf[(1, 0)].symbol(), "漢");
        assert_eq!(buf[(3, 0)].symbol(), "b");
    }

    fn frame(title: &str, focused: bool, unicode: bool) -> Buffer {
        let area = Rect::new(0, 0, 12, 3);
        let mut buf = Buffer::empty(area);
        let f = Frame {
            title,
            focused,
            badge: None,
            unicode,
        };
        draw_frame(&f, area, &mut buf);
        buf
    }

    #[test]
    fn frames_in_unicode_and_ascii() {
        let buf = frame("sh", false, true);
        assert_eq!(row(&buf, 0), "┌ sh ──────┐");
        assert_eq!(row(&buf, 1), "│          │");
        assert_eq!(row(&buf, 2), "└──────────┘");
        let buf = frame("sh", false, false);
        assert_eq!(row(&buf, 0), "+ sh ------+");
        assert_eq!(row(&buf, 1), "|          |");
        assert_eq!(row(&buf, 2), "+----------+");
    }

    #[test]
    fn focused_frame_stands_out() {
        let buf = frame("sh", true, true);
        assert_eq!(buf[(0, 0)].fg, Color::Cyan);
        assert!(buf[(0, 0)].modifier.contains(Modifier::BOLD));
        assert!(buf[(2, 0)].modifier.contains(Modifier::REVERSED));
        let buf = frame("sh", false, true);
        assert!(!buf[(2, 0)].modifier.contains(Modifier::REVERSED));
    }

    #[test]
    fn badge_sits_on_the_right() {
        let area = Rect::new(0, 0, 20, 3);
        let mut buf = Buffer::empty(area);
        let f = Frame {
            title: "sh",
            focused: true,
            badge: Some("^A"),
            unicode: false,
        };
        draw_frame(&f, area, &mut buf);
        assert_eq!(row(&buf, 0), "+ sh ---------- ^A +");
    }

    fn hints(armed: bool, width: u16) -> Buffer {
        let area = Rect::new(0, 0, width, 1);
        let mut buf = Buffer::empty(area);
        draw_hints(armed, area, &mut buf);
        buf
    }

    #[test]
    fn hint_bar_lists_the_keys() {
        let buf = hints(false, 90);
        assert_eq!(
            row(&buf, 0).trim_end(),
            " Ctrl-a then  Enter new  x close  hjkl focus  o next  v split  q quit"
        );
        // The whole line is the bar's colour, padding included.
        assert_eq!(buf[(89, 0)].bg, Color::Blue);
        assert_eq!(buf[(14, 0)].fg, Color::Yellow);
    }

    #[test]
    fn hint_bar_lights_up_while_armed() {
        let buf = hints(true, 100);
        let text = row(&buf, 0);
        assert!(text.starts_with(" Ctrl-a ... "), "{text:?}");
        assert!(text.contains("Esc cancel"), "{text:?}");
        assert_eq!(buf[(1, 0)].bg, Color::Yellow);
    }

    #[test]
    fn hint_bar_drops_what_does_not_fit() {
        let buf = hints(false, 30);
        assert_eq!(row(&buf, 0).trim_end(), " Ctrl-a then  Enter new");
    }

    #[test]
    fn combining_marks_stay_on_their_cell() {
        let mut pane = Pane::new(Size::new(4, 1));
        pane.feed("e\u{301}x".as_bytes());
        let buf = render(&pane);
        assert_eq!(buf[(0, 0)].symbol(), "e\u{301}");
        assert_eq!(buf[(1, 0)].symbol(), "x");
    }
}
