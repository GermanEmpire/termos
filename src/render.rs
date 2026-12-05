//! Draw a pane's screen into a ratatui buffer. ratatui then diffs the
//! buffer against the last frame and sends only the cells that changed.

use alacritty_terminal::term::cell::Flags;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::symbols::border;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Widget};

use crate::color::{self, ColorDepth};
use crate::config::{self as cfg, Key, Keymap, Theme, Wallpaper};
use crate::input::Mode;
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

/// Highlight the selection and copy mode's search match over a pane
/// drawn into `area` by [`draw_pane`].
pub fn draw_marks(pane: &Pane, area: Rect, buf: &mut Buffer, theme: &Theme) {
    let marks = pane.marks();
    if !marks.any() {
        return;
    }
    for row in 0..area.height {
        for col in 0..area.width {
            let (selected, found) = marks.at(col, row);
            let style = match (selected, found) {
                (_, true) => theme.search_match,
                (true, _) => theme.selection,
                _ => continue,
            };
            if let Some(cell) = buf.cell_mut((area.x + col, area.y + row)) {
                // Reverse video flips what is there: a cell the app drew
                // reversed shows selected the other way round.
                if style.add_modifier.contains(Modifier::REVERSED) {
                    cell.modifier.toggle(Modifier::REVERSED);
                    let mut rest = style;
                    rest.add_modifier.remove(Modifier::REVERSED);
                    cell.set_style(rest);
                } else {
                    cell.set_style(style);
                }
            }
        }
    }
}

/// Frame characters for consoles and locales without Unicode.
pub const ASCII_BORDER: border::Set<'static> = border::Set {
    top_left: "+",
    top_right: "+",
    bottom_left: "+",
    bottom_right: "+",
    vertical_left: "|",
    vertical_right: "|",
    horizontal_top: "-",
    horizontal_bottom: "-",
};

/// Which characters frames are drawn with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Borders {
    /// `+-|`, for consoles and locales without Unicode.
    Ascii,
    /// Unicode lines with square corners.
    Square,
    /// Unicode lines with rounded corners (`╭╮╰╯`).
    Rounded,
}

impl Borders {
    /// The frame style for this host and the `corners` setting: rounded
    /// corners only where the host can show them, square Unicode lines
    /// otherwise, and ASCII without Unicode.
    pub fn pick(unicode: bool, rounded_ok: bool, corners: cfg::Corners) -> Self {
        match (unicode, corners) {
            (false, _) => Self::Ascii,
            (true, cfg::Corners::Rounded) if rounded_ok => Self::Rounded,
            (true, _) => Self::Square,
        }
    }

    /// Whether Unicode lines and blocks can be drawn.
    pub fn unicode(self) -> bool {
        self != Self::Ascii
    }

    pub fn set(self) -> border::Set<'static> {
        match self {
            Self::Ascii => ASCII_BORDER,
            Self::Square => border::PLAIN,
            Self::Rounded => border::ROUNDED,
        }
    }
}

impl From<bool> for Borders {
    /// Square Unicode lines, or ASCII.
    fn from(unicode: bool) -> Self {
        if unicode { Self::Square } else { Self::Ascii }
    }
}

/// How to draw one window's frame.
pub struct Frame<'a> {
    pub title: &'a str,
    pub focused: bool,
    /// Shown on the right of the title bar, e.g. that the prefix is armed.
    pub badge: Option<&'a str>,
    pub borders: Borders,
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
        .border_set(frame.borders.set())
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
    /// The prefix turns toggle mode on and off.
    toggles: bool,
    /// The key, then what it does.
    hints: Vec<(String, String)>,
    /// Extra hints while the prefix waits for its key.
    armed: Vec<(String, String)>,
    /// Hints in resize mode.
    resize: Vec<(String, String)>,
    /// Hints while waiting for the workspace to send a window to.
    send: Vec<(String, String)>,
    /// Hints in copy mode.
    copy: Vec<(String, String)>,
    /// Hints in toggle (command) mode: how to leave, then every command.
    command: Vec<(String, String)>,
}

/// The first key of each list, joined: `hjkl` when they are all single
/// characters, else `Left/Down/...`. `None` when no list has a key.
fn key_group(lists: &[&[Key]]) -> Option<String> {
    let keys: Vec<String> = lists
        .iter()
        .filter_map(|l| l.first().map(Key::to_string))
        .collect();
    if keys.is_empty() {
        return None;
    }
    let sep = if keys.iter().all(|k| k.chars().count() == 1) {
        ""
    } else {
        "/"
    };
    Some(keys.join(sep))
}

impl HintBar {
    pub fn new(keys: &Keymap) -> Self {
        let mut hints = Vec::new();
        let mut push = |lists: &[&[Key]], what: &str| {
            if let Some(k) = key_group(lists) {
                hints.push((k, what.to_string()));
            }
        };
        push(&[&keys.new_window], "new");
        push(&[&keys.launcher], "apps");
        push(&[&keys.help], "keys");
        push(&[&keys.close], "close");
        let focus: [&[Key]; 4] = [
            &keys.focus_left,
            &keys.focus_down,
            &keys.focus_up,
            &keys.focus_right,
        ];
        push(&focus, "focus");
        push(
            &[
                &keys.move_left,
                &keys.move_down,
                &keys.move_up,
                &keys.move_right,
            ],
            "move",
        );
        push(&[&keys.zoom], "zoom");
        push(&[&keys.toggle_floating], "float");
        push(&[&keys.resize], "resize");
        push(&[&keys.copy_mode], "copy");
        let workspaces = match keys.workspaces.as_slice() {
            [] => None,
            [one] => Some(one.to_string()),
            [first, .., last] => Some(format!("{first}-{last}")),
        };
        if let Some(k) = &workspaces {
            hints.push((k.clone(), "workspace".into()));
        }
        let mut push = |lists: &[&[Key]], what: &str| {
            if let Some(k) = key_group(lists) {
                hints.push((k, what.to_string()));
            }
        };
        push(&[&keys.send_to_workspace], "send to");
        push(&[&keys.command_mode], "toggle mode");
        push(&[&keys.focus_next], "next");
        push(&[&keys.toggle_split], "split");
        push(&[&keys.next_layout], "layout");
        push(&[&keys.windows], "windows");
        push(&[&keys.power], "power");
        push(&[&keys.quit], "quit");

        let prefix = keys.prefix.to_string();
        let esc =
            ratatui::crossterm::event::KeyEvent::from(ratatui::crossterm::event::KeyCode::Esc);
        let mut armed = Vec::new();
        if let Some(k) = key_group(&[&keys.send_prefix]) {
            armed.push((k, format!("send {prefix}")));
        }
        if keys.lookup(&esc).is_none() && !keys.prefix.matches(&esc) {
            armed.push(("Esc".into(), "cancel".into()));
        }

        let mut resize = Vec::new();
        if let Some(k) = key_group(&[&keys.focus_right, &keys.focus_down]) {
            resize.push((k, "wider/taller".into()));
        }
        if let Some(k) = key_group(&[&keys.focus_left, &keys.focus_up]) {
            resize.push((k, "narrower/shorter".into()));
        }
        resize.push(("Esc".into(), "done".into()));

        let mut send = Vec::new();
        if let Some(k) = workspaces {
            send.push((k, "workspace".into()));
        }
        send.push(("Esc".into(), "cancel".into()));

        let leave = if keys.prefix_toggles {
            format!("Esc/{prefix}")
        } else {
            "Esc".to_string()
        };
        let mut command = vec![(leave, "leave".to_string())];
        command.extend(
            hints
                .iter()
                .filter(|(_, what)| what != "toggle mode")
                .cloned(),
        );
        let copy = [
            ("hjkl", "move"),
            ("v", "select"),
            ("V", "lines"),
            ("y/Enter", "copy"),
            ("/ ?", "search"),
            ("n/N", "next"),
            ("Ctrl-u/d", "half page"),
            ("g/G", "top/bottom"),
            ("w/b", "word"),
            ("Ctrl-v", "block"),
            ("q/Esc", "leave"),
        ]
        .into_iter()
        .map(|(k, what)| (k.to_string(), what.to_string()))
        .collect();
        Self {
            prefix,
            toggles: keys.prefix_toggles,
            hints,
            armed,
            resize,
            send,
            copy,
            command,
        }
    }
}

/// What the bar shows besides the keys.
#[derive(Debug, Clone, Default)]
pub struct BarState {
    pub mode: Option<Mode>,
    /// The workspaces to list (those with windows, and the current one):
    /// the number, and whether it is the current one.
    pub workspaces: Vec<(u8, bool)>,
    /// The focused window is zoomed.
    pub zoomed: bool,
    /// A menu is open and takes the keys.
    pub menu: bool,
    /// The focused window is in copy mode and takes the keys.
    pub copy: bool,
    /// A message that takes the place of the hints, such as a config error.
    pub notice: Option<String>,
    /// A passing message, in place of the shortcuts.
    pub flash: Option<String>,
}

/// Draw the shortcut bar along `area` (one line). It lists the commands
/// that follow the prefix, and lights up while termos waits for a key
/// (after the prefix, in resize mode, or for a workspace). The workspaces
/// in use sit on the right, the current one highlighted. Hints that do not
/// fit are left off from the end. With the default colours it uses plain
/// ASCII and the eight basic colours, so it reads the same on a bare
/// console.
pub fn draw_hints(hints: &HintBar, state: &BarState, theme: &Theme, area: Rect, buf: &mut Buffer) {
    let bar = theme.bar;
    let key = bar.patch(theme.bar_key);
    let mode = state.mode.unwrap_or(Mode::Normal);
    let armed = mode != Mode::Normal || state.menu || state.copy;
    let label = if armed { theme.bar_armed } else { key };
    Clear.render(area, buf);
    buf.set_style(area, bar);

    // The right side first: it always shows, so the hints get what is left.
    let mut right: Vec<Span> = Vec::new();
    if state.zoomed {
        right.push(Span::styled("zoom", key));
        right.push(Span::styled(" ", bar));
    }
    for &(n, current) in &state.workspaces {
        let style = if current {
            bar.patch(theme.workspace_active)
        } else {
            bar.patch(theme.workspace_occupied)
        };
        right.push(Span::styled(format!(" {n} "), style));
    }
    let right = Line::from(right);
    let right_width = (right.width() as u16).min(area.width);
    if right_width > 0 {
        let at = Rect::new(area.right() - right_width, area.y, right_width, 1);
        right.render(at, buf);
    }
    let width = (area.width - right_width) as usize;

    if let Some(notice) = &state.notice {
        let spans = vec![
            Span::styled(" ! ", theme.bar_armed),
            Span::styled(format!(" {notice}  "), bar),
            Span::styled("any key", key),
            Span::styled(" dismiss", bar),
        ];
        let left = Rect::new(area.x, area.y, width as u16, 1);
        Line::from(spans).render(left, buf);
        return;
    }
    if let Some(flash) = &state.flash {
        let left = Rect::new(area.x, area.y, width as u16, 1);
        Line::from(Span::styled(format!(" {flash} "), key)).render(left, buf);
        return;
    }

    let menu_keys = [
        ("Enter".to_string(), "open".to_string()),
        ("Up/Down".into(), "pick".into()),
        ("type".into(), "to filter".into()),
        ("Esc".into(), "close".into()),
    ];
    let (lead, list): (String, &[(String, String)]) = match mode {
        _ if state.menu => (" MENU ".into(), &menu_keys),
        Mode::Normal if state.copy => (" COPY ".into(), &hints.copy),
        Mode::Normal if hints.toggles => (format!(" {} toggles ", hints.prefix), &hints.hints),
        Mode::Normal => (format!(" {} then ", hints.prefix), &hints.hints),
        Mode::Prefix => (format!(" {} ... ", hints.prefix), &hints.hints),
        Mode::Resize => (" resize ".into(), &hints.resize),
        Mode::SendTo => (" send to ".into(), &hints.send),
        Mode::Command => (" TOGGLE MODE ".into(), &hints.command),
    };
    let mut used = Line::from(lead.as_str()).width() + 1;
    if used > width {
        return;
    }
    let mut spans = vec![Span::styled(lead, label), Span::styled(" ", bar)];
    let extra = if mode == Mode::Prefix && !state.menu {
        hints.armed.as_slice()
    } else {
        &[]
    };
    for (k, what) in list.iter().chain(extra) {
        let text = format!(" {what}  ");
        let len = Line::from(k.as_str()).width() + Line::from(text.as_str()).width();
        if used + len > width {
            break;
        }
        used += len;
        spans.push(Span::styled(k.clone(), key));
        spans.push(Span::styled(text, bar));
    }
    let left = Rect::new(area.x, area.y, width as u16, 1);
    Line::from(spans).render(left, buf);
}

/// One workspace on the top bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkspaceTag {
    pub number: u8,
    pub occupied: bool,
    pub active: bool,
}

/// One module on the top bar, ready to draw.
#[derive(Debug, Clone, Copy)]
pub enum Segment<'a> {
    /// The workspace numbers, each coloured by its own state.
    Workspaces(&'a [WorkspaceTag]),
    /// A module's text, in its colour (put over the bar's).
    Text(&'a str, Style),
}

/// What the top bar shows: each side's modules, left to right.
pub struct TopBar<'a> {
    pub left: Vec<Segment<'a>>,
    pub center: Vec<Segment<'a>>,
    pub right: Vec<Segment<'a>>,
    /// Drawn between two modules on one side.
    pub separator: &'a str,
}

/// What the mode indicator says in `mode`, or `None` in normal mode.
/// `prefix` is the prefix key's name.
pub fn mode_label(mode: Mode, prefix: &str) -> Option<String> {
    match mode {
        Mode::Normal => None,
        Mode::Prefix => Some(format!("{prefix} ...")),
        Mode::Resize => Some("RESIZE".into()),
        Mode::SendTo => Some("SEND TO".into()),
        Mode::Command => Some("TOGGLE MODE".into()),
    }
}

/// Draw the top bar along `area` (one line): each side's modules in the
/// order given, the workspaces coloured by whether they have windows and
/// whether they are on screen (so it reads on a bare console too). When
/// the bar is too narrow, the right side stays whole, the left is cut at
/// its end, and the middle goes first.
pub fn draw_top_bar(
    bar: &TopBar,
    theme: &Theme,
    area: Rect,
    buf: &mut Buffer,
) -> Vec<(Rect, BarHit)> {
    Clear.render(area, buf);
    buf.set_style(area, theme.top_bar);
    // Each side's spans, and where each module (and workspace) is on it:
    // a start and end column from the side's start.
    let side = |n: usize, segments: &[Segment]| {
        let mut spans: Vec<Span> = Vec::new();
        let mut hits: Vec<(u16, u16, BarHit)> = Vec::new();
        let mut at = 0u16;
        let mut push = |spans: &mut Vec<Span<'static>>, span: Span<'static>| {
            let w = span.width().min(u16::MAX as usize) as u16;
            let start = at;
            at = at.saturating_add(w);
            spans.push(span);
            (start, at)
        };
        for (i, segment) in segments.iter().enumerate() {
            if i > 0 && !bar.separator.is_empty() {
                push(
                    &mut spans,
                    Span::styled(bar.separator.to_string(), theme.top_bar),
                );
            }
            match *segment {
                Segment::Workspaces(tags) => {
                    for tag in tags {
                        let style = if tag.active {
                            theme.workspace_active
                        } else if tag.occupied {
                            theme.workspace_occupied
                        } else {
                            theme.workspace_empty
                        };
                        let span =
                            Span::styled(format!(" {} ", tag.number), theme.top_bar.patch(style));
                        let (a, b) = push(&mut spans, span);
                        hits.push((a, b, BarHit::Workspace(tag.number)));
                    }
                }
                Segment::Text(text, style) => {
                    let span = Span::styled(format!(" {text} "), theme.top_bar.patch(style));
                    let (a, b) = push(&mut spans, span);
                    hits.push((a, b, BarHit::Module { side: n, index: i }));
                }
            }
        }
        (spans, hits)
    };
    let (left, left_hits) = side(0, &bar.left);
    let (middle, middle_hits) = side(1, &bar.center);
    let (right, right_hits) = side(2, &bar.right);
    let [left, middle, right] = [left, middle, right].map(Line::from);
    let total = area.width;
    let width = |line: &Line| line.width().min(u16::MAX as usize) as u16;
    let (lw, mw, mut rw) = (width(&left), width(&middle), width(&right));

    let mut hits = Vec::new();
    // Where each side went, and how much of it shows.
    let mut place = |side: Vec<(u16, u16, BarHit)>, x: u16, shown: u16| {
        for (a, b, hit) in side {
            let b = b.min(shown);
            if a < b {
                hits.push((Rect::new(area.x + x + a, area.y, b - a, 1), hit));
            }
        }
    };
    if rw > total {
        rw = 0;
    } else {
        right.render(Rect::new(area.x + total - rw, area.y, rw, 1), buf);
        place(right_hits, total - rw, rw);
    }
    let lw = lw.min(total - rw);
    left.render(Rect::new(area.x, area.y, lw, 1), buf);
    place(left_hits, 0, lw);
    let room = total - rw - lw;
    if mw > 0 && mw <= room {
        // Centred on the whole bar, nudged aside if it would cover a side.
        let x = ((total - mw) / 2).clamp(lw, total - rw - mw);
        middle.render(Rect::new(area.x + x, area.y, mw, 1), buf);
        place(middle_hits, x, mw);
    }
    hits
}

/// What a click on the top bar lands on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarHit {
    /// A workspace number.
    Workspace(u8),
    /// A module's text: the side (0 left, 1 center, 2 right) and its place
    /// among that side's segments.
    Module { side: usize, index: usize },
}

/// Draw the desktop's wallpaper on `area`: the user's picture as it is,
/// or the built-in logo with the termos version under it. When the logo
/// (and its version line) does not fit, plain `termos` stands in.
pub fn draw_desktop(wallpaper: &Wallpaper, style: Style, area: Rect, buf: &mut Buffer) {
    match wallpaper {
        Wallpaper::Custom(lines) => draw_wallpaper(lines, style, area, buf),
        Wallpaper::Builtin => draw_wallpaper(&builtin_wallpaper(area), style, area, buf),
    }
}

/// The built-in wallpaper's lines for a screen of `area`'s size: the logo,
/// a blank line and the version, or `termos` and the version when the
/// logo would not fit whole.
fn builtin_wallpaper(area: Rect) -> Vec<String> {
    static LOGO: std::sync::LazyLock<Vec<String>> =
        std::sync::LazyLock::new(|| cfg::wallpaper_lines(cfg::DEFAULT_WALLPAPER));
    let version = format!("v{}", env!("CARGO_PKG_VERSION"));
    let width = |lines: &[String]| {
        lines
            .iter()
            .map(|l| Line::from(l.as_str()).width())
            .max()
            .unwrap_or(0)
    };
    let logo_width = width(&LOGO);
    let (mut lines, gap) =
        if logo_width <= area.width as usize && LOGO.len() + 2 <= area.height as usize {
            (LOGO.clone(), true)
        } else {
            (cfg::wallpaper_lines(cfg::DEFAULT_WALLPAPER_SMALL), false)
        };
    let w = width(&lines).max(version.len());
    if gap {
        lines.push(String::new());
    }
    lines.push(format!("{}{version}", " ".repeat((w - version.len()) / 2)));
    lines
}

/// Draw the wallpaper centred on `area`. A picture bigger than the area is
/// cut evenly on both sides (and top and bottom), so its middle stays in
/// the middle at any screen size.
pub fn draw_wallpaper(lines: &[String], style: Style, area: Rect, buf: &mut Buffer) {
    let char_width = |c: char| Line::from(c.to_string()).width() as i32;
    let width = lines
        .iter()
        .map(|l| Line::from(l.as_str()).width())
        .max()
        .unwrap_or(0) as i32;
    let height = lines.len() as i32;
    let left = area.x as i32 + (area.width as i32 - width) / 2;
    let top = area.y as i32 + (area.height as i32 - height) / 2;
    for (row, line) in lines.iter().enumerate() {
        let y = top + row as i32;
        if y < area.y as i32 || y >= area.bottom() as i32 {
            continue;
        }
        let mut x = left;
        for c in line.chars() {
            let w = char_width(c);
            // Only characters that fit whole.
            if x >= area.x as i32 && x + w <= area.right() as i32 && w > 0 {
                buf[(x as u16, y as u16)].set_char(c).set_style(style);
            }
            x += w;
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

    fn frame(title: &str, focused: bool, unicode: bool) -> Buffer {
        let area = Rect::new(0, 0, 12, 3);
        let mut buf = Buffer::empty(area);
        let f = Frame {
            title,
            focused,
            badge: None,
            borders: unicode.into(),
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
    fn rounded_frames() {
        let area = Rect::new(0, 0, 12, 3);
        let mut buf = Buffer::empty(area);
        let f = Frame {
            title: "sh",
            focused: false,
            badge: None,
            borders: Borders::Rounded,
            theme: &Theme::default(),
        };
        draw_frame(&f, area, &mut buf);
        assert_eq!(row(&buf, 0), "╭ sh ──────╮");
        assert_eq!(row(&buf, 2), "╰──────────╯");
    }

    #[test]
    fn rounded_corners_fall_back() {
        use cfg::Corners::{Rounded, Square};
        assert_eq!(Borders::pick(true, true, Rounded), Borders::Rounded);
        assert_eq!(Borders::pick(true, false, Rounded), Borders::Square);
        assert_eq!(Borders::pick(true, true, Square), Borders::Square);
        assert_eq!(Borders::pick(false, true, Rounded), Borders::Ascii);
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
            borders: Borders::Ascii,
            theme: &Theme::default(),
        };
        draw_frame(&f, area, &mut buf);
        assert_eq!(row(&buf, 0), "+ sh ---------- ^A +");
    }

    fn state(mode: Mode) -> BarState {
        BarState {
            mode: Some(mode),
            ..Default::default()
        }
    }

    /// Keys where the prefix takes one key (`prefix_toggles = false`).
    fn one_shot() -> Keymap {
        Keymap {
            prefix_toggles: false,
            ..Keymap::default()
        }
    }

    fn hints(mode: Mode, width: u16) -> Buffer {
        let area = Rect::new(0, 0, width, 1);
        let mut buf = Buffer::empty(area);
        let bar = HintBar::new(&one_shot());
        draw_hints(&bar, &state(mode), &Theme::default(), area, &mut buf);
        buf
    }

    #[test]
    fn hint_bar_follows_the_config() {
        let config = crate::config::Config::parse(
            "[keys]\nprefix_toggles = false\nprefix = \"Ctrl-b\"\nnew_window = \"n\"\nclose = []\n\
             focus_left = \"Left\"\nfocus_right = \"Right\"\n\
             move_left = []\nmove_down = []\nmove_up = []\nmove_right = []\n\
             workspaces = [\"F1\", \"F2\", \"F3\"]\n\
             [colors]\nbar = { bg = \"red\" }\nbar_key = \"green\"\n",
        )
        .unwrap();
        let bar = HintBar::new(&config.keys);
        let area = Rect::new(0, 0, 210, 1);
        let mut buf = Buffer::empty(area);
        draw_hints(&bar, &state(Mode::Normal), &config.colors, area, &mut buf);
        assert_eq!(
            row(&buf, 0).trim_end(),
            " Ctrl-b then  n new  Space apps  ? keys  Left/j/k/Right focus  z zoom  f float  r resize  \
             [ copy  F1-F3 workspace  m send to  t toggle mode  o next  v split  e layout  w windows  p power  Q quit"
        );
        assert_eq!(buf[(199, 0)].bg, Color::Red);
        // Keys keep the bar's background under their own colour.
        assert_eq!(
            (buf[(14, 0)].fg, buf[(14, 0)].bg),
            (Color::Green, Color::Red)
        );
        draw_hints(&bar, &state(Mode::Prefix), &config.colors, area, &mut buf);
        assert!(row(&buf, 0).contains("a send Ctrl-b"));
        draw_hints(&bar, &state(Mode::SendTo), &config.colors, area, &mut buf);
        assert_eq!(
            row(&buf, 0).trim_end(),
            " send to  F1-F3 workspace  Esc cancel"
        );
    }

    #[test]
    fn hint_bar_lists_the_keys() {
        let buf = hints(Mode::Normal, 210);
        assert_eq!(
            row(&buf, 0).trim_end(),
            " Ctrl-a then  Enter new  Space apps  ? keys  q close  hjkl focus  HJKL move  z zoom  f float  \
             r resize  [ copy  1-9 workspace  m send to  t toggle mode  o next  v split  e layout  \
             w windows  p power  Q quit"
        );
        // The whole line is the bar's colour, padding included.
        assert_eq!(buf[(209, 0)].bg, Color::Blue);
        assert_eq!(buf[(14, 0)].fg, Color::Yellow);
    }

    #[test]
    fn hint_bar_lights_up_while_armed() {
        let buf = hints(Mode::Prefix, 240);
        let text = row(&buf, 0);
        assert!(text.starts_with(" Ctrl-a ... "), "{text:?}");
        assert!(text.contains("Esc cancel"), "{text:?}");
        assert_eq!(buf[(1, 0)].bg, Color::Yellow);
    }

    #[test]
    fn hint_bar_in_resize_mode() {
        let buf = hints(Mode::Resize, 80);
        assert_eq!(
            row(&buf, 0).trim_end(),
            " resize  lj wider/taller  hk narrower/shorter  Esc done"
        );
        assert_eq!(buf[(1, 0)].bg, Color::Yellow);
    }

    #[test]
    fn hint_bar_in_toggle_mode() {
        let buf = hints(Mode::Command, 60);
        assert_eq!(
            row(&buf, 0).trim_end(),
            " TOGGLE MODE  Esc leave  Enter new  Space apps  ? keys"
        );
        assert_eq!(buf[(1, 0)].bg, Color::Yellow);
    }

    #[test]
    fn hint_bar_when_the_prefix_toggles() {
        let keys = crate::config::Config::parse("[keys]\nprefix_toggles = true\n")
            .unwrap()
            .keys;
        let bar = HintBar::new(&keys);
        let area = Rect::new(0, 0, 40, 1);
        let mut buf = Buffer::empty(area);
        draw_hints(
            &bar,
            &state(Mode::Normal),
            &Theme::default(),
            area,
            &mut buf,
        );
        assert_eq!(
            row(&buf, 0).trim_end(),
            " Ctrl-a toggles  Enter new  Space apps"
        );
        draw_hints(
            &bar,
            &state(Mode::Command),
            &Theme::default(),
            area,
            &mut buf,
        );
        assert_eq!(row(&buf, 0).trim_end(), " TOGGLE MODE  Esc/Ctrl-a leave");
    }

    #[test]
    fn hint_bar_drops_what_does_not_fit() {
        let buf = hints(Mode::Normal, 30);
        assert_eq!(row(&buf, 0).trim_end(), " Ctrl-a then  Enter new");
    }

    #[test]
    fn hint_bar_shows_the_workspaces_on_the_right() {
        let area = Rect::new(0, 0, 40, 1);
        let mut buf = Buffer::empty(area);
        let bar = HintBar::new(&one_shot());
        let state = BarState {
            mode: Some(Mode::Normal),
            workspaces: vec![(1, false), (3, true)],
            zoomed: true,
            menu: false,
            copy: false,
            notice: None,
            flash: None,
        };
        draw_hints(&bar, &state, &Theme::default(), area, &mut buf);
        assert_eq!(row(&buf, 0), " Ctrl-a then  Enter new      zoom  1  3 ");
        // The current workspace stands out.
        assert_eq!(buf[(38, 0)].bg, Color::Cyan);
        assert_eq!(buf[(34, 0)].bg, Color::Blue);
    }

    fn wall(lines: &[&str], width: u16, height: u16) -> Buffer {
        let lines: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
        let area = Rect::new(0, 0, width, height);
        let mut buf = Buffer::empty(area);
        draw_wallpaper(&lines, Style::new(), area, &mut buf);
        buf
    }

    #[test]
    fn top_bar_colours_each_workspace() {
        let area = Rect::new(0, 0, 30, 1);
        let mut buf = Buffer::empty(area);
        let tags: Vec<WorkspaceTag> = (1..=9)
            .map(|n| WorkspaceTag {
                number: n,
                occupied: n == 1 || n == 4,
                active: n == 2,
            })
            .collect();
        draw_top_bar(
            &bar(&tags, BarPosition::Left, None),
            &Theme::default(),
            area,
            &mut buf,
        );
        assert_eq!(row(&buf, 0), " 1  2  3  4  5  6  7  8  9    ");
        let fg = |x: u16| buf[(x, 0)].fg;
        assert_eq!(fg(1), Color::Yellow); // occupied
        assert_eq!(buf[(4, 0)].bg, Color::Cyan); // on screen
        assert_eq!(fg(7), Color::Black); // empty
        assert_eq!(fg(10), Color::Yellow);
        assert_eq!(buf[(29, 0)].bg, Color::Blue);
    }

    /// Where a test puts something on the top bar.
    #[derive(Clone, Copy, PartialEq)]
    enum BarPosition {
        Left,
        Center,
        Right,
        Off,
    }

    fn bar<'a>(
        tags: &'a [WorkspaceTag],
        at: BarPosition,
        clock: Option<(&'a str, BarPosition)>,
    ) -> TopBar<'a> {
        let mut top = TopBar {
            left: vec![],
            center: vec![],
            right: vec![],
            separator: "",
        };
        let mut put = |pos: BarPosition, segment| match pos {
            BarPosition::Left => top.left.push(segment),
            BarPosition::Center => top.center.push(segment),
            BarPosition::Right => top.right.push(segment),
            BarPosition::Off => {}
        };
        put(at, Segment::Workspaces(tags));
        if let Some((text, pos)) = clock {
            put(pos, Segment::Text(text, Theme::default().clock));
        }
        top
    }

    fn three() -> Vec<WorkspaceTag> {
        (1..=3)
            .map(|n| WorkspaceTag {
                number: n,
                occupied: false,
                active: n == 1,
            })
            .collect()
    }

    fn top(bar: &TopBar, width: u16) -> String {
        let area = Rect::new(0, 0, width, 1);
        let mut buf = Buffer::empty(area);
        draw_top_bar(bar, &Theme::default(), area, &mut buf);
        row(&buf, 0)
    }

    #[test]
    fn top_bar_says_where_each_thing_is() {
        let tags = three();
        let bar = TopBar {
            left: vec![Segment::Workspaces(&tags)],
            center: vec![],
            right: vec![
                Segment::Text("VOL 50%", Theme::default().volume),
                Segment::Text("12:34", Theme::default().clock),
            ],
            separator: "|",
        };
        let area = Rect::new(0, 0, 40, 1);
        let mut buf = Buffer::empty(area);
        let hits = draw_top_bar(&bar, &Theme::default(), area, &mut buf);
        let at = |hit| hits.iter().find(|(_, h)| *h == hit).map(|(r, _)| *r);
        assert_eq!(at(BarHit::Workspace(1)), Some(Rect::new(0, 0, 3, 1)));
        assert_eq!(at(BarHit::Workspace(2)), Some(Rect::new(3, 0, 3, 1)));
        let vol = BarHit::Module { side: 2, index: 0 };
        assert_eq!(at(vol), Some(Rect::new(23, 0, 9, 1)));
        let clock = BarHit::Module { side: 2, index: 1 };
        assert_eq!(at(clock), Some(Rect::new(33, 0, 7, 1)));
        assert_eq!(hits.len(), 5);
    }

    #[test]
    fn top_bar_places_workspaces_and_clock() {
        use BarPosition::*;
        let tags = three();
        let clock = Some(("12:34", Right));
        assert_eq!(
            top(&bar(&tags, Left, clock), 24),
            " 1  2  3          12:34 "
        );
        assert_eq!(
            top(&bar(&tags, Right, Some(("12:34", Left))), 24),
            " 12:34          1  2  3 "
        );
        assert_eq!(
            top(&bar(&tags, Center, clock), 24),
            "        1  2  3   12:34 "
        );
        // Pushed aside so it does not cover the workspaces.
        assert_eq!(
            top(&bar(&tags, Left, Some(("12:34", Center))), 24),
            " 1  2  3  12:34         "
        );
        // Both in one place: side by side, the workspaces first.
        assert_eq!(
            top(&bar(&tags, Right, clock), 24),
            "         1  2  3  12:34 "
        );
        assert_eq!(top(&bar(&tags, Off, clock), 12), "      12:34 ");
        assert_eq!(top(&bar(&tags, Left, None), 12), " 1  2  3    ");
    }

    #[test]
    fn narrow_top_bar_keeps_the_right_side() {
        use BarPosition::*;
        let tags = three();
        // The middle goes first when it does not fit.
        assert_eq!(
            top(&bar(&tags, Center, Some(("12:34", Right))), 12),
            "      12:34 "
        );
        // The left is cut at its end.
        assert_eq!(
            top(&bar(&tags, Left, Some(("12:34", Right))), 12),
            " 1  2 12:34 "
        );
        // Too wide for the bar: the right side is left out.
        assert_eq!(
            top(&bar(&tags, Left, Some(("a long clock", Right))), 10),
            " 1  2  3  "
        );
    }

    #[test]
    fn top_bar_shows_the_mode() {
        use BarPosition::*;
        let tags = three();
        let mode = Segment::Text("TOGGLE MODE", Theme::default().mode);
        let mut top_bar = bar(&tags, Left, Some(("12:34", Right)));
        top_bar.center.push(mode);
        assert_eq!(
            top(&top_bar, 40),
            " 1  2  3      TOGGLE MODE         12:34 "
        );
        // Next to the workspaces, the separator between them, in the
        // order listed.
        top_bar.center.clear();
        top_bar.left.push(mode);
        top_bar.separator = " ";
        assert_eq!(top(&top_bar, 32), " 1  2  3   TOGGLE MODE    12:34 ");
        top_bar.left.reverse();
        assert_eq!(top(&top_bar, 32), " TOGGLE MODE   1  2  3    12:34 ");
        top_bar.left.reverse();
        let area = Rect::new(0, 0, 32, 1);
        let mut buf = Buffer::empty(area);
        draw_top_bar(&top_bar, &Theme::default(), area, &mut buf);
        assert_eq!(buf[(10, 0)].bg, Color::Yellow);
        assert_eq!(buf[(9, 0)].bg, Color::Blue);
        // Normal mode shows nothing.
        assert_eq!(mode_label(Mode::Normal, "Ctrl-a"), None);
        assert_eq!(
            mode_label(Mode::Prefix, "Ctrl-a").as_deref(),
            Some("Ctrl-a ...")
        );
    }

    #[test]
    fn clock_has_its_own_colour() {
        let tags = three();
        let theme = Theme {
            clock: Style::new().fg(Color::Red),
            ..Theme::default()
        };
        let area = Rect::new(0, 0, 20, 1);
        let mut buf = Buffer::empty(area);
        let mut top_bar = bar(&tags, BarPosition::Left, None);
        top_bar.right.push(Segment::Text("12:34", theme.clock));
        draw_top_bar(&top_bar, &theme, area, &mut buf);
        assert_eq!(buf[(15, 0)].fg, Color::Red);
        assert_eq!(buf[(15, 0)].bg, Color::Blue);
    }

    #[test]
    fn wallpaper_is_centred() {
        let buf = wall(&["termos"], 10, 3);
        assert_eq!(row(&buf, 0), "          ");
        assert_eq!(row(&buf, 1), "  termos  ");
        // Lines keep their shape: the block is centred, not each line.
        let buf = wall(&["/\\", "|__|"], 8, 2);
        assert_eq!(row(&buf, 0), "  /\\    ");
        assert_eq!(row(&buf, 1), "  |__|  ");
    }

    #[test]
    fn wallpaper_colour_covers_the_whole_picture() {
        let lines = vec!["/\\".to_string(), "|__|".to_string()];
        let area = Rect::new(0, 0, 6, 2);
        let mut buf = Buffer::empty(area);
        let style = Style::new().fg(Color::Green).add_modifier(Modifier::BOLD);
        draw_wallpaper(&lines, style, area, &mut buf);
        for (x, y) in [(2, 0), (1, 1), (2, 1), (4, 1)] {
            assert_eq!(buf[(x, y)].fg, Color::Green, "({x}, {y})");
            assert!(buf[(x, y)].modifier.contains(Modifier::BOLD));
        }
    }

    #[test]
    fn builtin_wallpaper_falls_back_to_the_name() {
        let version = format!("v{}", env!("CARGO_PKG_VERSION"));
        // Big enough: the logo, a blank line, the version centred under it.
        let lines = builtin_wallpaper(Rect::new(0, 0, 200, 50));
        assert!(lines.len() > 3);
        assert!(lines[lines.len() - 2].is_empty());
        let last = lines.last().unwrap();
        assert_eq!(last.trim_start(), version);
        assert!(last.len() > 40, "version is centred under the logo");
        // Too narrow, or too short: just the name and the version.
        for area in [Rect::new(0, 0, 80, 50), Rect::new(0, 0, 200, 10)] {
            let lines = builtin_wallpaper(area);
            assert_eq!(lines[0], "termos");
            assert_eq!(lines[1].trim_start(), version);
            assert_eq!(lines.len(), 2);
        }
    }

    #[test]
    fn big_wallpaper_is_cut_evenly() {
        let buf = wall(&["abcdefgh", "12345678", "ABCDEFGH", "........"], 4, 2);
        assert_eq!(row(&buf, 0), "3456");
        assert_eq!(row(&buf, 1), "CDEF");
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
