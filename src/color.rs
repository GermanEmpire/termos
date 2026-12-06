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
// Console colours

/// What the 16 base colours (black, red ... bright white) look like on a
/// bare Linux console: termos loads these RGB values into the console's
/// own palette, so "blue" in a colour scheme, and in every app, is this
/// blue. An entry that is not set keeps the console's colour.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ConsoleColors {
    /// `false`: leave the console's colours alone.
    pub enable: bool,
    pub ansi: [Option<Color>; 16],
}

impl Default for ConsoleColors {
    fn default() -> Self {
        Self {
            enable: true,
            ansi: [None; 16],
        }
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

impl ConsoleColors {
    /// The escape codes that load these colours into the Linux console
    /// (`ESC ] R` first, so entries not set go back to the console's
    /// own); empty when there is nothing to load.
    pub fn setup(&self) -> Vec<u8> {
        let mut out = Vec::new();
        if !self.enable || self.ansi.iter().all(Option::is_none) {
            return out;
        }
        out.extend_from_slice(CONSOLE_RESET);
        for (i, c) in self.ansi.iter().enumerate() {
            if let Some(c) = c.and_then(rgb_of) {
                out.extend(format!("\x1b]P{i:X}{:02x}{:02x}{:02x}", c.r, c.g, c.b).bytes());
            }
        }
        out
    }
}

/// Puts the Linux console's colours back (to the system's palette).
pub const CONSOLE_RESET: &[u8] = b"\x1b]R";

/// Puts a terminal emulator's own 16 colours, text colour and background
/// back (OSC 104, 110, 111).
pub const OSC_RESET: &[u8] = b"\x1b]104\x1b\\\x1b]110\x1b\\\x1b]111\x1b\\";

impl ConsoleColors {
    /// The colours that are set, as `(index, rgb)`; none when off.
    pub fn rgbs(&self) -> Vec<(usize, Rgb)> {
        if !self.enable {
            return Vec::new();
        }
        self.ansi
            .iter()
            .enumerate()
            .filter_map(|(i, c)| Some((i, c.and_then(rgb_of)?)))
            .collect()
    }

    /// The same colours for a terminal emulator, as on the console: OSC 4
    /// for each of the 16, and black and white (0 and 7) as the
    /// background and text colour (OSC 11, 10), which is what the console
    /// shows them as. Empty when there is nothing to load.
    pub fn osc_setup(&self) -> Vec<u8> {
        let set = self.rgbs();
        let mut out = Vec::new();
        if set.is_empty() {
            return out;
        }
        out.extend_from_slice(OSC_RESET);
        let spec = |c: &Rgb| format!("rgb:{:02x}/{:02x}/{:02x}", c.r, c.g, c.b);
        for (i, c) in &set {
            out.extend(format!("\x1b]4;{i};{}\x1b\\", spec(c)).bytes());
            match i {
                0 => out.extend(format!("\x1b]11;{}\x1b\\", spec(c)).bytes()),
                7 => out.extend(format!("\x1b]10;{}\x1b\\", spec(c)).bytes()),
                _ => {}
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_palette_codes() {
        let mut c = ConsoleColors::default();
        assert!(c.osc_setup().is_empty());
        c.ansi[0] = Some(Color::Rgb(0x2e, 0x34, 0x40));
        c.ansi[4] = Some(Color::Rgb(1, 2, 255));
        let codes = String::from_utf8(c.osc_setup()).unwrap();
        assert!(codes.starts_with("\x1b]104\x1b\\"), "{codes:?}");
        assert!(codes.contains("\x1b]4;0;rgb:2e/34/40\x1b\\\x1b]11;rgb:2e/34/40\x1b\\"));
        assert!(codes.contains("\x1b]4;4;rgb:01/02/ff\x1b\\"));
        assert!(!codes.contains("]10;"));
        c.enable = false;
        assert!(c.osc_setup().is_empty());
    }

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

    #[test]
    fn console_colours() {
        let mut c = ConsoleColors::default();
        assert!(c.setup().is_empty());
        c.ansi[1] = Some(Color::Rgb(255, 80, 80));
        c.ansi[12] = Some(Color::LightCyan);
        assert_eq!(
            String::from_utf8_lossy(&c.setup()),
            "\x1b]R\x1b]P1ff5050\x1b]PC00ffff"
        );
        c.enable = false;
        assert!(c.setup().is_empty());
    }
}
