//! The windows menu: every window on every workspace, to jump to one by
//! typing part of its title. Unlike the other menus it is built from what
//! is open, not from the config; `[windows]` only sets its look.

use std::path::Path;

use serde::Deserialize;

use super::common::MenuColors;
use super::size::Dim;
use super::{Icons, Menu, MenuAction, MenuItem, MenuSize};
use crate::layout::WindowId;

/// The `[windows]` table.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Windows {
    pub width: Dim,
    pub height: Dim,
    pub colors: MenuColors,
    /// The icons directory; a window's icon is its program's, as in the
    /// launcher (`htop.txt`).
    pub icons: String,
}

impl Default for Windows {
    fn default() -> Self {
        Self {
            width: Dim::Auto,
            height: Dim::Auto,
            colors: MenuColors::default(),
            icons: "icons".into(),
        }
    }
}

/// One open window, as the menu lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenWindow {
    pub id: WindowId,
    /// Workspace 1 to 9.
    pub workspace: u8,
    /// The title the app set, or its program.
    pub title: String,
    /// The program's name, for its icon.
    pub program: String,
    pub floating: bool,
    pub focused: bool,
}

/// Build the windows menu from the open windows, in workspace order. The
/// focused window is picked to start with, so Enter alone stays put.
pub fn menu(config: &Windows, open: &[OpenWindow], config_dir: Option<&Path>) -> Menu {
    let icons = Icons::load(crate::config::resolve_path(&config.icons, config_dir));
    let items = open
        .iter()
        .map(|w| {
            let mut detail = format!("workspace {}", w.workspace);
            if w.floating {
                detail.push_str(", floating");
            }
            MenuItem {
                icon: icons.find(&[&w.program]),
                ..MenuItem::new(&w.title, detail, MenuAction::Focus(w.id))
            }
        })
        .collect();
    let mut menu = Menu::new("Windows", items)
        .with_size(MenuSize {
            width: config.width,
            height: config.height,
        })
        .with_colors(config.colors);
    if let Some(at) = open.iter().position(|w| w.focused) {
        menu.select(at);
    }
    if open.is_empty() {
        menu.set_error("no windows open");
    }
    menu
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(id: WindowId, workspace: u8, title: &str, focused: bool) -> OpenWindow {
        OpenWindow {
            id,
            workspace,
            title: title.into(),
            program: title.into(),
            floating: id == 3,
            focused,
        }
    }

    #[test]
    fn lists_windows_and_picks_the_focused_one() {
        let open = [
            window(1, 1, "bash", false),
            window(2, 1, "htop", true),
            window(3, 4, "vim notes.txt", false),
        ];
        let m = menu(&Windows::default(), &open, None);
        let rows: Vec<_> = m
            .shown()
            .map(|i| (i.label.as_str(), i.detail.as_str()))
            .collect();
        assert_eq!(
            rows,
            [
                ("bash", "workspace 1"),
                ("htop", "workspace 1"),
                ("vim notes.txt", "workspace 4, floating"),
            ]
        );
        assert_eq!(m.selected().unwrap().action, MenuAction::Focus(2));
    }

    #[test]
    fn says_when_nothing_is_open() {
        let m = menu(&Windows::default(), &[], None);
        assert_eq!(m.error(), Some("no windows open"));
    }
}
