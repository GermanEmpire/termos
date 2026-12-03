//! Draw a pane's screen into a ratatui buffer. ratatui then diffs the
//! buffer against the last frame and sends only the cells that changed.

use alacritty_terminal::term::cell::Flags;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::symbols::border;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Widget};

use crate::color::{self, ColorDepth};
use crate::config::{Key, Keymap, Theme};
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
    pub theme: &'a Theme,
}

/// Draw a window's frame around `area`: the top edge is its title bar.
/// By default the focused window gets a bright, bold frame and a reversed
/// title, which still stands out on an 8-colour console.
pub fn draw_frame(frame: &Frame, area: Rect, buf: &mut Buffer) {
    let theme = frame.theme;
    let (border, title) = if frame.focused {
        (theme.border_focused, theme.title_focused)
    } else {
        (theme.border, theme.title)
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
        block = block
            .title_top(Line::from(Span::styled(format!(" {badge} "), theme.badge)).right_aligned());
    }
    block.render(area, buf);
}

/// What the shortcut bar says, worked out once from the key bindings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HintBar {
    /// The prefix key's name, e.g. `Ctrl-a`.
    pub prefix: String,
    /// The key, then what it does.
    hints: Vec<(String, &'static str)>,
    /// Extra hints while the prefix waits for its key.
    armed: Vec<(String, String)>,
}

impl HintBar {
    pub fn new(keys: &Keymap) -> Self {
        let first = |list: &[Key]| list.first().map(Key::to_string);
        let mut hints = Vec::new();
        let mut push = |list: &[Key], what| {
            if let Some(k) = first(list) {
                hints.push((k, what));
            }
        };
        push(&keys.new_window, "new");
        push(&keys.close, "close");
        // The four focus keys share one hint: `hjkl`, or `Left/Down/...`.
        let focus: Vec<String> = [
            &keys.focus_left,
            &keys.focus_down,
            &keys.focus_up,
            &keys.focus_right,
        ]
        .into_iter()
        .filter_map(|l| first(l))
        .collect();
        if !focus.is_empty() {
            let sep = if focus.iter().all(|k| k.chars().count() == 1) {
                ""
            } else {
                "/"
            };
            hints.push((focus.join(sep), "focus"));
        }
        let mut push = |list: &[Key], what| {
            if let Some(k) = first(list) {
                hints.push((k, what));
            }
        };
        push(&keys.focus_next, "next");
        push(&keys.toggle_split, "split");
        push(&keys.quit, "quit");

        let prefix = keys.prefix.to_string();
        let mut armed = Vec::new();
        if let Some(k) = first(&keys.send_prefix) {
            armed.push((k, format!("send {prefix}")));
        }
        let esc =
            ratatui::crossterm::event::KeyEvent::from(ratatui::crossterm::event::KeyCode::Esc);
        if keys.lookup(&esc).is_none() && !keys.prefix.matches(&esc) {
            armed.push(("Esc".into(), "cancel".into()));
        }
        Self {
            prefix,
            hints,
            armed,
        }
    }
}

/// Draw the shortcut bar along `area` (one line). It lists the commands
/// that follow the prefix, and lights up while the prefix waits for its
/// key. Hints that do not fit are left off from the end. With the default
/// colours it uses plain ASCII and the eight basic colours, so it reads the
/// same on a bare console.
pub fn draw_hints(hints: &HintBar, armed: bool, theme: &Theme, area: Rect, buf: &mut Buffer) {
    let bar = theme.bar;
    let key = bar.patch(theme.bar_key);
    let label = if armed { theme.bar_armed } else { key };
    buf.set_style(area, bar);

    let width = area.width;
    let lead = if armed {
        format!(" {} ... ", hints.prefix)
    } else {
        format!(" {} then ", hints.prefix)
    };
    let mut used = Line::from(lead.as_str()).width() + 1;
    let mut spans = vec![Span::styled(lead, label), Span::styled(" ", bar)];
    let extra = if armed { hints.armed.as_slice() } else { &[] };
    let all = hints
        .hints
        .iter()
        .map(|(k, what)| (k.as_str(), *what))
        .chain(extra.iter().map(|(k, what)| (k.as_str(), what.as_str())));
    for (k, what) in all {
        let text = format!(" {what}  ");
        let len = Line::from(k).width() + Line::from(text.as_str()).width();
        if used + len > width as usize {
            break;
        }
        used += len;
        spans.push(Span::styled(k.to_string(), key));
        spans.push(Span::styled(text, bar));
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

    fn frame(title: &str, focused: bool, unicode: bool) -> Buffer {
        let area = Rect::new(0, 0, 12, 3);
        let mut buf = Buffer::empty(area);
        let f = Frame {
            title,
            focused,
            badge: None,
            unicode,
            theme: &Theme::default(),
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
            theme: &Theme::default(),
        };
        draw_frame(&f, area, &mut buf);
        assert_eq!(row(&buf, 0), "+ sh ---------- ^A +");
    }

    fn hints(armed: bool, width: u16) -> Buffer {
        let area = Rect::new(0, 0, width, 1);
        let mut buf = Buffer::empty(area);
        let bar = HintBar::new(&Keymap::default());
        draw_hints(&bar, armed, &Theme::default(), area, &mut buf);
        buf
    }

    #[test]
    fn hint_bar_follows_the_config() {
        let config = crate::config::Config::parse(
            "[keys]\nprefix = \"Ctrl-b\"\nnew_window = \"n\"\nclose = []\n\
             focus_left = \"Left\"\nfocus_right = \"Right\"\n\
             [colors]\nbar = { bg = \"red\" }\nbar_key = \"green\"\n",
        )
        .unwrap();
        let bar = HintBar::new(&config.keys);
        let area = Rect::new(0, 0, 100, 1);
        let mut buf = Buffer::empty(area);
        draw_hints(&bar, false, &config.colors, area, &mut buf);
        assert_eq!(
            row(&buf, 0).trim_end(),
            " Ctrl-b then  n new  Left/j/k/Right focus  o next  v split  q quit"
        );
        assert_eq!(buf[(99, 0)].bg, Color::Red);
        // Keys keep the bar's background under their own colour.
        assert_eq!(
            (buf[(14, 0)].fg, buf[(14, 0)].bg),
            (Color::Green, Color::Red)
        );
        draw_hints(&bar, true, &config.colors, area, &mut buf);
        assert!(row(&buf, 0).contains("a send Ctrl-b"));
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
