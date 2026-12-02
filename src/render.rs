//! Draw a pane's screen into a ratatui buffer. ratatui then diffs the
//! buffer against the last frame and sends only the cells that changed.

use alacritty_terminal::term::cell::Flags;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Modifier;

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
    use ratatui::style::Color;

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

    #[test]
    fn combining_marks_stay_on_their_cell() {
        let mut pane = Pane::new(Size::new(4, 1));
        pane.feed("e\u{301}x".as_bytes());
        let buf = render(&pane);
        assert_eq!(buf[(0, 0)].symbol(), "e\u{301}");
        assert_eq!(buf[(1, 0)].symbol(), "x");
    }
}
