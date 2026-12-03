//! Settings and config helpers every menu shares: a command line, and the
//! colours one menu can use instead of the `menu*` colours under
//! `[colors]`.

use std::fmt;

use ratatui::style::Style;
use serde::Deserialize;
use serde::de::{self, Deserializer, SeqAccess, Visitor};

use crate::color::{self, ColorDepth};
use crate::config::{Theme, style};

/// Split a command line at spaces.
pub fn split(command: &str) -> Vec<String> {
    command.split_whitespace().map(str::to_string).collect()
}

/// Deserialize a command: a string split at spaces, or a list of strings.
pub fn argv<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    struct V;
    impl<'de> Visitor<'de> for V {
        type Value = Vec<String>;
        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
            f.write_str(r#"a command such as "htop -d 10", or a list such as ["htop", "-d", "10"]"#)
        }
        fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
            Ok(split(v))
        }
        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
            let mut out = Vec::new();
            while let Some(arg) = seq.next_element::<String>()? {
                out.push(arg);
            }
            Ok(out)
        }
    }
    d.deserialize_any(V)
}

fn opt_style<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Style>, D::Error> {
    style(d).map(Some)
}

/// One menu's own colours, as `colors = { ... }` in its table. Each entry
/// replaces the `menu*` colour of the same name under `[colors]`; what is
/// left out keeps that colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MenuColors {
    #[serde(deserialize_with = "opt_style")]
    pub text: Option<Style>,
    #[serde(deserialize_with = "opt_style")]
    pub border: Option<Style>,
    #[serde(deserialize_with = "opt_style")]
    pub title: Option<Style>,
    #[serde(deserialize_with = "opt_style")]
    pub selected: Option<Style>,
    #[serde(deserialize_with = "opt_style")]
    pub detail: Option<Style>,
    #[serde(deserialize_with = "opt_style")]
    pub error: Option<Style>,
    #[serde(deserialize_with = "opt_style")]
    pub icon: Option<Style>,
}

impl MenuColors {
    /// Fit every colour to what the host terminal can show.
    pub fn fit(mut self, depth: ColorDepth) -> Self {
        for style in [
            &mut self.text,
            &mut self.border,
            &mut self.title,
            &mut self.selected,
            &mut self.detail,
            &mut self.error,
            &mut self.icon,
        ]
        .into_iter()
        .flatten()
        {
            style.fg = style.fg.map(|c| color::fit(c, depth));
            style.bg = style.bg.map(|c| color::fit(c, depth));
        }
        self
    }

    /// The theme with this menu's colours in place of the shared ones.
    pub fn apply(&self, theme: &Theme) -> Theme {
        let mut out = theme.clone();
        let set = |slot: &mut Style, value: Option<Style>| {
            if let Some(v) = value {
                *slot = v;
            }
        };
        set(&mut out.menu, self.text);
        set(&mut out.menu_border, self.border);
        set(&mut out.menu_title, self.title);
        set(&mut out.menu_selected, self.selected);
        set(&mut out.menu_detail, self.detail);
        set(&mut out.menu_error, self.error);
        set(&mut out.menu_icon, self.icon);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::style::{Color, Modifier};

    #[test]
    fn colours_replace_the_shared_ones() {
        #[derive(Deserialize)]
        struct T {
            colors: MenuColors,
        }
        let t: T = toml::from_str(
            r#"colors = { border = "red", selected = { fg = "white", bg = "red", bold = true } }"#,
        )
        .unwrap();
        let theme = t.colors.apply(&Theme::default());
        assert_eq!(theme.menu_border, Style::new().fg(Color::Red));
        assert_eq!(
            theme.menu_selected,
            Style::new()
                .fg(Color::White)
                .bg(Color::Red)
                .add_modifier(Modifier::BOLD)
        );
        assert_eq!(theme.menu_title, Theme::default().menu_title);
        assert!(toml::from_str::<T>(r#"colors = { frame = "red" }"#).is_err());
    }
}
