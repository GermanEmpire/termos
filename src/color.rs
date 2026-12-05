//! Colour handling: map alacritty_terminal colours to ratatui colours, and
//! downsample them to what the host terminal can show.
//!
//! The Linux console shows 8 or 16 colours, most emulators show 256 or
//! true colour. Apps inside termos always see `TERM=xterm-256color` and
//! `COLORTERM=truecolor`, so the downsampling happens here, once.

use alacritty_terminal::term::color::Colors;
use alacritty_terminal::vte::ansi::{Color as TermColor, NamedColor, Rgb};
use ratatui::style::Color;

/// How many colours the host terminal can show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorDepth {
    /// 16 colours (the Linux console, or an unknown terminal).
    Ansi16,
    /// The xterm 256-colour palette.
    Ansi256,
    /// 24-bit colour.
    TrueColor,
}

impl ColorDepth {
    /// Pick a colour depth from the environment.
    ///
    /// `TERMOS_COLORS` (`16`, `256` or `truecolor`) wins; then
    /// `COLORTERM=truecolor|24bit`; then a `TERM` ending in `256color`.
    /// Everything else, including `TERM=linux`, gets 16 colours.
    pub fn detect(term: Option<&str>, colorterm: Option<&str>, forced: Option<&str>) -> Self {
        match forced.map(str::trim) {
            Some("16") | Some("8") => return Self::Ansi16,
            Some("256") => return Self::Ansi256,
            Some("truecolor") | Some("24bit") => return Self::TrueColor,
            _ => {}
        }
        let term = term.unwrap_or("");
        if term == "linux" {
            return Self::Ansi16;
        }
        if matches!(colorterm, Some("truecolor") | Some("24bit")) {
            return Self::TrueColor;
        }
        if term.ends_with("256color") {
            return Self::Ansi256;
        }
        Self::Ansi16
    }

    pub fn from_env() -> Self {
        let term = std::env::var("TERM").ok();
        let colorterm = std::env::var("COLORTERM").ok();
        let forced = std::env::var("TERMOS_COLORS").ok();
        Self::detect(term.as_deref(), colorterm.as_deref(), forced.as_deref())
    }
}

/// Default foreground answered to OSC 10 queries.
pub const DEFAULT_FG: Rgb = Rgb {
    r: 0xe5,
    g: 0xe5,
    b: 0xe5,
};
/// Default background answered to OSC 11 queries.
pub const DEFAULT_BG: Rgb = Rgb {
    r: 0x00,
    g: 0x00,
    b: 0x00,
};

/// The xterm default for the first 16 palette entries.
const ANSI16: [Rgb; 16] = [
    Rgb {
        r: 0x00,
        g: 0x00,
        b: 0x00,
    },
    Rgb {
        r: 0xcd,
        g: 0x00,
        b: 0x00,
    },
    Rgb {
        r: 0x00,
        g: 0xcd,
        b: 0x00,
    },
    Rgb {
        r: 0xcd,
        g: 0xcd,
        b: 0x00,
    },
    Rgb {
        r: 0x00,
        g: 0x00,
        b: 0xee,
    },
    Rgb {
        r: 0xcd,
        g: 0x00,
        b: 0xcd,
    },
    Rgb {
        r: 0x00,
        g: 0xcd,
        b: 0xcd,
    },
    Rgb {
        r: 0xe5,
        g: 0xe5,
        b: 0xe5,
    },
    Rgb {
        r: 0x7f,
        g: 0x7f,
        b: 0x7f,
    },
    Rgb {
        r: 0xff,
        g: 0x00,
        b: 0x00,
    },
    Rgb {
        r: 0x00,
        g: 0xff,
        b: 0x00,
    },
    Rgb {
        r: 0xff,
        g: 0xff,
        b: 0x00,
    },
    Rgb {
        r: 0x5c,
        g: 0x5c,
        b: 0xff,
    },
    Rgb {
        r: 0xff,
        g: 0x00,
        b: 0xff,
    },
    Rgb {
        r: 0x00,
        g: 0xff,
        b: 0xff,
    },
    Rgb {
        r: 0xff,
        g: 0xff,
        b: 0xff,
    },
];

/// The RGB value of an xterm 256-colour palette entry.
pub fn palette_rgb(index: u8) -> Rgb {
    match index {
        0..=15 => ANSI16[index as usize],
        16..=231 => {
            let i = index - 16;
            let level = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
            Rgb {
                r: level(i / 36),
                g: level((i / 6) % 6),
                b: level(i % 6),
            }
        }
        232..=255 => {
            let v = 8 + (index - 232) * 10;
            Rgb { r: v, g: v, b: v }
        }
    }
}

/// The RGB value a colour query (OSC 4/10/11/12) should be answered with.
pub fn query_rgb(index: usize, colors: &Colors) -> Rgb {
    if let Some(rgb) = colors[index] {
        return rgb;
    }
    if let Some(rgb) = queried(index) {
        return rgb;
    }
    match index {
        0..=255 => palette_rgb(index as u8),
        i if i == NamedColor::Background as usize => DEFAULT_BG,
        _ => DEFAULT_FG,
    }
}

fn dist(a: Rgb, b: Rgb) -> u32 {
    let d = |x: u8, y: u8| (x as i32 - y as i32).pow(2) as u32;
    // Weighted for perceived brightness, cheap and good enough here.
    2 * d(a.r, b.r) + 4 * d(a.g, b.g) + 3 * d(a.b, b.b)
}

/// The palette index in `range` closest to `rgb`.
fn nearest(rgb: Rgb, range: std::ops::RangeInclusive<u8>) -> u8 {
    range
        .min_by_key(|&i| dist(rgb, palette_rgb(i)))
        .unwrap_or(0)
}

fn ansi(index: u8) -> Color {
    match index {
        0 => Color::Black,
        1 => Color::Red,
        2 => Color::Green,
        3 => Color::Yellow,
        4 => Color::Blue,
        5 => Color::Magenta,
        6 => Color::Cyan,
        7 => Color::Gray,
        8 => Color::DarkGray,
        9 => Color::LightRed,
        10 => Color::LightGreen,
        11 => Color::LightYellow,
        12 => Color::LightBlue,
        13 => Color::LightMagenta,
        14 => Color::LightCyan,
        15 => Color::White,
        i => Color::Indexed(i),
    }
}

/// Fit an RGB value to the host's colour depth.
fn fit_rgb(rgb: Rgb, depth: ColorDepth) -> Color {
    match depth {
        ColorDepth::TrueColor => Color::Rgb(rgb.r, rgb.g, rgb.b),
        ColorDepth::Ansi256 => Color::Indexed(nearest(rgb, 16..=255)),
        ColorDepth::Ansi16 => ansi(nearest(rgb, 0..=15)),
    }
}

/// Fit a palette index to the host's colour depth.
fn fit_index(index: u8, depth: ColorDepth) -> Color {
    if index < 16 || depth != ColorDepth::Ansi16 {
        ansi(index)
    } else {
        ansi(nearest(palette_rgb(index), 0..=15))
    }
}

/// Fit a colour from the config to the host's colour depth. Named colours
/// and `Reset` pass through; RGB and palette colours are downsampled.
pub fn fit(color: Color, depth: ColorDepth) -> Color {
    match color {
        Color::Rgb(r, g, b) => fit_rgb(Rgb { r, g, b }, depth),
        Color::Indexed(i) => fit_index(i, depth),
        other => other,
    }
}

/// A terminal cell colour as the host should draw it. The second value is
/// true when the colour was one of the "dim" named colours, so the caller
/// can add the DIM modifier.
pub fn convert(color: TermColor, colors: &Colors, depth: ColorDepth) -> (Color, bool) {
    match color {
        TermColor::Spec(rgb) => (fit_rgb(rgb, depth), false),
        TermColor::Indexed(i) => (resolve_index(i, colors, depth), false),
        TermColor::Named(named) => convert_named(named, colors, depth),
    }
}

/// A palette index, honouring palette changes the app made with OSC 4 when
/// the host can show them.
fn resolve_index(index: u8, colors: &Colors, depth: ColorDepth) -> Color {
    match (depth, colors[index as usize]) {
        (ColorDepth::TrueColor, Some(rgb)) => fit_rgb(rgb, depth),
        _ => fit_index(index, depth),
    }
}

fn convert_named(named: NamedColor, colors: &Colors, depth: ColorDepth) -> (Color, bool) {
    use NamedColor::*;
    let n = named as usize;
    match named {
        Foreground | Background | Cursor | BrightForeground => (Color::Reset, false),
        DimForeground => (Color::Reset, true),
        DimBlack | DimRed | DimGreen | DimYellow | DimBlue | DimMagenta | DimCyan | DimWhite => {
            let base = (n - DimBlack as usize) as u8;
            (resolve_index(base, colors, depth), true)
        }
        _ if n < 16 => (resolve_index(n as u8, colors, depth), false),
        _ => (Color::Reset, false),
    }
}

// ---------------------------------------------------------------------------
// The terminal palette

/// The terminal palette a colour scheme gives the windows (and termos's
/// own chrome): the default text and background colours, the cursor, and
/// the 16 ANSI colours apps pick by number. An entry that is not set
/// keeps the host terminal's own colour.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TermPalette {
    /// `false`: apps' colours go to the terminal as they are.
    pub enable: bool,
    /// On the Linux console, load the 16 colours into the console itself.
    pub console: bool,
    pub foreground: Option<Color>,
    pub background: Option<Color>,
    pub cursor: Option<Color>,
    pub ansi: [Option<Color>; 16],
}

impl Default for TermPalette {
    fn default() -> Self {
        Self {
            enable: true,
            console: true,
            foreground: None,
            background: None,
            cursor: None,
            ansi: [None; 16],
        }
    }
}

impl TermPalette {
    /// Anything to do: enabled, with at least one colour set.
    pub fn is_set(&self) -> bool {
        self.enable
            && (self.foreground.is_some()
                || self.background.is_some()
                || self.cursor.is_some()
                || self.ansi.iter().any(Option::is_some))
    }
}

/// The palette index a named colour stands for.
fn named_index(color: Color) -> Option<u8> {
    Some(match color {
        Color::Black => 0,
        Color::Red => 1,
        Color::Green => 2,
        Color::Yellow => 3,
        Color::Blue => 4,
        Color::Magenta => 5,
        Color::Cyan => 6,
        Color::Gray => 7,
        Color::DarkGray => 8,
        Color::LightRed => 9,
        Color::LightGreen => 10,
        Color::LightYellow => 11,
        Color::LightBlue => 12,
        Color::LightMagenta => 13,
        Color::LightCyan => 14,
        Color::White => 15,
        Color::Indexed(i) => i,
        _ => return None,
    })
}

/// The RGB value of a colour from the config (named and numbered colours
/// as xterm shows them); `None` for "default".
pub fn rgb_of(color: Color) -> Option<Rgb> {
    match color {
        Color::Rgb(r, g, b) => Some(Rgb { r, g, b }),
        other => named_index(other).map(palette_rgb),
    }
}

/// How a palette is put on screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteMode {
    /// No palette: colours pass through.
    Off,
    /// termos swaps the colours itself as it draws each frame.
    Draw,
    /// The Linux console: its own 16 colours are loaded with `ESC ] P`.
    Console,
}

/// A palette fitted to the host, ready to draw with.
#[derive(Debug, Clone, PartialEq)]
pub struct PaletteMap {
    pub mode: PaletteMode,
    foreground: Option<Color>,
    background: Option<Color>,
    ansi: [Option<Color>; 16],
    /// What the palette says, for answering colour queries.
    query: Query,
    /// The escape codes that set the host's palette and cursor colour.
    setup: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Query {
    foreground: Option<Rgb>,
    background: Option<Rgb>,
    cursor: Option<Rgb>,
    ansi: [Option<Rgb>; 16],
}

impl PaletteMap {
    pub fn off() -> Self {
        Self {
            mode: PaletteMode::Off,
            foreground: None,
            background: None,
            ansi: [None; 16],
            query: Query::default(),
            setup: Vec::new(),
        }
    }

    /// Fit `palette` to the host. `on_vt`: termos runs on a Linux virtual
    /// console, which can take a palette of its own. A 16-colour terminal
    /// that is not the console keeps its own colours: fitting a palette
    /// to the same 16 colours would only swap some of them about.
    pub fn new(palette: &TermPalette, depth: ColorDepth, on_vt: bool) -> Self {
        if !palette.is_set() {
            return Self::off();
        }
        let mode = if on_vt {
            if !palette.console {
                return Self::off();
            }
            PaletteMode::Console
        } else if depth == ColorDepth::Ansi16 {
            return Self::off();
        } else {
            PaletteMode::Draw
        };
        let ansi_rgb = palette.ansi.map(|c| c.and_then(rgb_of));
        let mut query = Query {
            foreground: palette.foreground.and_then(rgb_of),
            background: palette.background.and_then(rgb_of),
            cursor: palette.cursor.and_then(rgb_of),
            ansi: ansi_rgb,
        };
        let mut setup = Vec::new();
        let mut map = Self::off();
        map.mode = mode;
        match mode {
            PaletteMode::Console => {
                // The console's default colours are its colours 7 on 0,
                // so the text and background follow white and black.
                query.foreground = ansi_rgb[7].or(Some(palette_rgb(7)));
                query.background = ansi_rgb[0].or(Some(palette_rgb(0)));
                query.cursor = None;
                setup.extend_from_slice(b"\x1b]R");
                for (i, rgb) in ansi_rgb.iter().enumerate() {
                    if let Some(c) = rgb {
                        setup.extend(
                            format!("\x1b]P{i:X}{:02x}{:02x}{:02x}", c.r, c.g, c.b).bytes(),
                        );
                    }
                }
            }
            PaletteMode::Draw => {
                let fit = |c: Option<Color>| c.map(|c| self::fit(c, depth));
                map.foreground = fit(palette.foreground);
                map.background = fit(palette.background);
                map.ansi = palette.ansi.map(fit);
                if let Some(c) = query.cursor {
                    setup.extend(format!("\x1b]12;#{:02x}{:02x}{:02x}\x07", c.r, c.g, c.b).bytes());
                }
            }
            PaletteMode::Off => {}
        }
        map.query = query;
        map.setup = setup;
        map
    }

    /// The escape codes that set the host up for this palette.
    pub fn setup(&self) -> &[u8] {
        &self.setup
    }

    /// The escape codes that undo [`setup`](Self::setup).
    pub fn teardown(&self) -> &'static [u8] {
        match self.mode {
            PaletteMode::Console => b"\x1b]R",
            PaletteMode::Draw if self.query.cursor.is_some() => b"\x1b]112\x07",
            _ => b"",
        }
    }

    /// Swap one colour of a drawn frame for the palette's.
    fn swap(&self, color: Color, default: Option<Color>) -> Color {
        match color {
            Color::Reset => default.unwrap_or(Color::Reset),
            Color::Indexed(i) if i >= 16 => color,
            other => named_index(other)
                .and_then(|i| self.ansi[i as usize])
                .unwrap_or(other),
        }
    }

    /// Put the palette's colours into a drawn frame: the terminal's
    /// default colours and the 16 ANSI colours become the palette's.
    pub fn apply(&self, buf: &mut ratatui::buffer::Buffer) {
        if self.mode != PaletteMode::Draw {
            return;
        }
        for cell in buf.content.iter_mut() {
            cell.fg = self.swap(cell.fg, self.foreground);
            cell.bg = self.swap(cell.bg, self.background);
        }
    }

    /// Answer colour queries (OSC 4/10/11/12) with this palette.
    pub fn publish(&self) {
        if let Ok(mut q) = QUERY.write() {
            *q = self.query;
        }
    }
}

/// The palette colour queries are answered with.
static QUERY: std::sync::RwLock<Query> = std::sync::RwLock::new(Query {
    foreground: None,
    background: None,
    cursor: None,
    ansi: [None; 16],
});

fn queried(index: usize) -> Option<Rgb> {
    let q = QUERY.read().ok()?;
    match index {
        0..=15 => q.ansi[index],
        i if i == NamedColor::Foreground as usize => q.foreground,
        i if i == NamedColor::Background as usize => q.background,
        i if i == NamedColor::Cursor as usize => q.cursor.or(q.foreground),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_depth() {
        use ColorDepth::*;
        assert_eq!(ColorDepth::detect(Some("linux"), None, None), Ansi16);
        assert_eq!(
            ColorDepth::detect(Some("linux"), Some("truecolor"), None),
            Ansi16
        );
        assert_eq!(
            ColorDepth::detect(Some("xterm-256color"), None, None),
            Ansi256
        );
        assert_eq!(
            ColorDepth::detect(Some("xterm-256color"), Some("truecolor"), None),
            TrueColor
        );
        assert_eq!(ColorDepth::detect(Some("vt100"), None, None), Ansi16);
        assert_eq!(ColorDepth::detect(None, None, None), Ansi16);
        assert_eq!(
            ColorDepth::detect(Some("linux"), None, Some("256")),
            Ansi256
        );
    }

    #[test]
    fn palette_matches_xterm() {
        assert_eq!(palette_rgb(16), Rgb { r: 0, g: 0, b: 0 });
        assert_eq!(palette_rgb(196), Rgb { r: 255, g: 0, b: 0 });
        assert_eq!(
            palette_rgb(231),
            Rgb {
                r: 255,
                g: 255,
                b: 255
            }
        );
        assert_eq!(palette_rgb(232), Rgb { r: 8, g: 8, b: 8 });
        assert_eq!(
            palette_rgb(255),
            Rgb {
                r: 238,
                g: 238,
                b: 238
            }
        );
    }

    #[test]
    fn downsamples_to_16() {
        let colors = Colors::default();
        let red = TermColor::Spec(Rgb {
            r: 250,
            g: 10,
            b: 10,
        });
        assert_eq!(convert(red, &colors, ColorDepth::Ansi16).0, Color::LightRed);
        assert_eq!(
            convert(TermColor::Indexed(196), &colors, ColorDepth::Ansi16).0,
            Color::LightRed
        );
        assert_eq!(
            convert(TermColor::Indexed(232), &colors, ColorDepth::Ansi16).0,
            Color::Black
        );
        assert_eq!(
            convert(TermColor::Indexed(3), &colors, ColorDepth::Ansi16).0,
            Color::Yellow
        );
    }

    #[test]
    fn keeps_colours_the_host_can_show() {
        let colors = Colors::default();
        let rgb = TermColor::Spec(Rgb { r: 1, g: 2, b: 3 });
        assert_eq!(
            convert(rgb, &colors, ColorDepth::TrueColor).0,
            Color::Rgb(1, 2, 3)
        );
        assert_eq!(
            convert(TermColor::Indexed(100), &colors, ColorDepth::Ansi256).0,
            Color::Indexed(100)
        );
        let red = TermColor::Spec(Rgb { r: 255, g: 0, b: 0 });
        assert_eq!(
            convert(red, &colors, ColorDepth::Ansi256).0,
            Color::Indexed(196)
        );
    }

    #[test]
    fn named_colours() {
        let colors = Colors::default();
        let d = ColorDepth::Ansi16;
        assert_eq!(
            convert(TermColor::Named(NamedColor::Foreground), &colors, d),
            (Color::Reset, false)
        );
        assert_eq!(
            convert(TermColor::Named(NamedColor::BrightBlue), &colors, d),
            (Color::LightBlue, false)
        );
        assert_eq!(
            convert(TermColor::Named(NamedColor::DimGreen), &colors, d),
            (Color::Green, true)
        );
    }

    fn palette() -> TermPalette {
        let mut p = TermPalette {
            foreground: Some(Color::Rgb(200, 200, 200)),
            background: Some(Color::Rgb(10, 10, 30)),
            cursor: Some(Color::Rgb(0, 128, 255)),
            ..TermPalette::default()
        };
        p.ansi[1] = Some(Color::Rgb(255, 80, 80));
        p.ansi[12] = Some(Color::LightCyan);
        p
    }

    #[test]
    fn palette_swaps_colours_as_it_draws() {
        use ratatui::buffer::Buffer;
        use ratatui::layout::Rect;
        let map = PaletteMap::new(&palette(), ColorDepth::TrueColor, false);
        assert_eq!(map.mode, PaletteMode::Draw);
        assert_eq!(map.setup(), b"\x1b]12;#0080ff\x07");
        assert_eq!(map.teardown(), b"\x1b]112\x07");
        let mut buf = Buffer::empty(Rect::new(0, 0, 5, 1));
        let colours = [
            (Color::Reset, Color::Reset),
            (Color::Red, Color::Indexed(1)),
            (Color::LightBlue, Color::Green),
            (Color::Indexed(100), Color::Rgb(1, 2, 3)),
            (Color::Indexed(12), Color::Blue),
        ];
        for (i, (fg, bg)) in colours.iter().enumerate() {
            buf[(i as u16, 0)].set_fg(*fg).set_bg(*bg);
        }
        map.apply(&mut buf);
        let got: Vec<_> = (0..5).map(|x| (buf[(x, 0)].fg, buf[(x, 0)].bg)).collect();
        assert_eq!(
            got,
            [
                (Color::Rgb(200, 200, 200), Color::Rgb(10, 10, 30)),
                (Color::Rgb(255, 80, 80), Color::Rgb(255, 80, 80)),
                (Color::LightCyan, Color::Green),
                (Color::Indexed(100), Color::Rgb(1, 2, 3)),
                (Color::LightCyan, Color::Blue),
            ]
        );
        // 256 colours: the palette is fitted.
        let map = PaletteMap::new(&palette(), ColorDepth::Ansi256, false);
        let mut buf = Buffer::empty(Rect::new(0, 0, 1, 1));
        buf[(0, 0)].set_fg(Color::Red);
        map.apply(&mut buf);
        assert!(matches!(buf[(0, 0)].fg, Color::Indexed(i) if i >= 16));
    }

    #[test]
    fn palette_off_and_on_the_console() {
        // A 16-colour emulator, or the palette turned off: nothing.
        assert_eq!(
            PaletteMap::new(&palette(), ColorDepth::Ansi16, false).mode,
            PaletteMode::Off
        );
        let off = TermPalette {
            enable: false,
            ..palette()
        };
        assert_eq!(
            PaletteMap::new(&off, ColorDepth::TrueColor, false).mode,
            PaletteMode::Off
        );
        assert_eq!(
            PaletteMap::new(&TermPalette::default(), ColorDepth::TrueColor, false).mode,
            PaletteMode::Off
        );
        // The console: its own colours are loaded, frames are left alone.
        let map = PaletteMap::new(&palette(), ColorDepth::Ansi16, true);
        assert_eq!(map.mode, PaletteMode::Console);
        assert_eq!(
            String::from_utf8_lossy(map.setup()),
            "\x1b]R\x1b]P1ff5050\x1b]PC00ffff"
        );
        assert_eq!(map.teardown(), b"\x1b]R");
        let mut buf = ratatui::buffer::Buffer::empty(ratatui::layout::Rect::new(0, 0, 1, 1));
        buf[(0, 0)].set_fg(Color::Red);
        map.apply(&mut buf);
        assert_eq!(buf[(0, 0)].fg, Color::Red);
        let no_console = TermPalette {
            console: false,
            ..palette()
        };
        assert_eq!(
            PaletteMap::new(&no_console, ColorDepth::Ansi16, true).mode,
            PaletteMode::Off
        );
    }
}
