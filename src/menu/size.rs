//! How big a menu is: each menu's table in the config takes `width` and
//! `height`, as a number of cells, a share of the screen such as "50%", or
//! "auto" (or 0) to fit the menu's contents.

use std::fmt;

use serde::Deserialize;
use serde::de::{self, Deserializer, Visitor};

/// One side of a menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Dim {
    /// Fit the contents (within the screen and a sensible maximum).
    #[default]
    Auto,
    /// This many cells, frame included.
    Cells(u16),
    /// This share of the screen, 1 to 100.
    Percent(u8),
}

impl Dim {
    /// The size on a screen side of `screen` cells, `fit` being what the
    /// contents want. Never more than the screen.
    pub fn resolve(self, fit: u16, screen: u16) -> u16 {
        let n = match self {
            Dim::Auto => fit,
            Dim::Cells(n) => n,
            Dim::Percent(p) => (u32::from(screen) * u32::from(p) / 100) as u16,
        };
        n.min(screen)
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let t = text.trim();
        if t.eq_ignore_ascii_case("auto") || t.is_empty() {
            return Ok(Dim::Auto);
        }
        if let Some(p) = t.strip_suffix('%') {
            return match p.trim().parse::<u8>() {
                Ok(p @ 1..=100) => Ok(Dim::Percent(p)),
                _ => Err(format!("`{text}`: a share of the screen is 1% to 100%")),
            };
        }
        match t.parse::<u16>() {
            Ok(0) => Ok(Dim::Auto),
            Ok(n) => Ok(Dim::Cells(n)),
            Err(_) => Err(format!(
                "`{text}` is not a size (use a number of cells such as 60, a share \
                 of the screen such as \"50%\", or \"auto\")"
            )),
        }
    }
}

impl<'de> Deserialize<'de> for Dim {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Dim;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str(r#"a size such as 60, "50%" or "auto""#)
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<Dim, E> {
                Dim::parse(v).map_err(E::custom)
            }
            fn visit_i64<E: de::Error>(self, v: i64) -> Result<Dim, E> {
                match u16::try_from(v) {
                    Ok(0) => Ok(Dim::Auto),
                    Ok(n) => Ok(Dim::Cells(n)),
                    Err(_) => Err(E::custom(format!("size {v} is not in 0-65535"))),
                }
            }
        }
        d.deserialize_any(V)
    }
}

/// A menu's width and height.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MenuSize {
    pub width: Dim,
    pub height: Dim,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_sizes() {
        assert_eq!(Dim::parse("auto"), Ok(Dim::Auto));
        assert_eq!(Dim::parse("0"), Ok(Dim::Auto));
        assert_eq!(Dim::parse("60"), Ok(Dim::Cells(60)));
        assert_eq!(Dim::parse(" 50 % "), Ok(Dim::Percent(50)));
        assert!(Dim::parse("0%").is_err());
        assert!(Dim::parse("150%").is_err());
        assert!(Dim::parse("wide").is_err());
    }

    #[test]
    fn resolves_against_the_screen() {
        assert_eq!(Dim::Auto.resolve(40, 80), 40);
        assert_eq!(Dim::Cells(100).resolve(40, 80), 80);
        assert_eq!(Dim::Percent(50).resolve(40, 81), 40);
        assert_eq!(Dim::Percent(100).resolve(40, 25), 25);
    }
}
