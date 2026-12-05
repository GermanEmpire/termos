//! The help menu: every key binding as the config sets it, one line per
//! command, with its keys on the right. Typing filters it like any menu,
//! by what a command does or by its key. `[help]` only sets its look.

use serde::Deserialize;

use super::common::MenuColors;
use super::size::Dim;
use super::{Menu, MenuAction, MenuItem, MenuSize};
use crate::config::{Key, Keymap};

/// The `[help]` table.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Help {
    pub width: Dim,
    pub height: Dim,
    pub colors: MenuColors,
}

impl Default for Help {
    fn default() -> Self {
        Self {
            width: Dim::Auto,
            height: Dim::Auto,
            colors: MenuColors::default(),
        }
    }
}

/// What each binding in the config does, by its name there.
pub fn describe(name: &str) -> &'static str {
    match name {
        "new_window" => "open a shell next to the focused window",
        "close" => "close the focused window",
        "focus_left" => "focus the window to the left",
        "focus_down" => "focus the window below",
        "focus_up" => "focus the window above",
        "focus_right" => "focus the window to the right",
        "focus_next" => "focus the next window",
        "focus_prev" => "focus the previous window",
        "toggle_split" => "side by side <-> stacked (master: turn its side)",
        "next_layout" => "next layout: split, master, grid, monocle",
        "prev_layout" => "previous layout",
        "more_masters" => "one more window in the master area",
        "fewer_masters" => "one window fewer in the master area",
        "move_left" => "move the window left",
        "move_down" => "move the window down",
        "move_up" => "move the window up",
        "move_right" => "move the window right",
        "resize" => "resize mode (then the focus keys)",
        "zoom" => "zoom the focused window, or stop",
        "toggle_floating" => "float the window, or tile it again",
        "send_to_workspace" => "send the window to a workspace (then its key)",
        "command_mode" => "toggle mode on/off (no prefix needed)",
        "launcher" => "app launcher",
        "power" => "power menu",
        "windows" => "windows menu",
        "help" => "this list of keys",
        "settings" => "settings menu",
        "copy_mode" => "copy mode: scroll back, select, copy",
        "paste" => "paste the clipboard",
        "redraw" => "draw the whole screen again",
        "reload_config" => "read the config file again",
        "volume_up" => "sound volume up a step",
        "volume_down" => "sound volume down a step",
        "volume_mute" => "mute or unmute the sound",
        "brightness_up" => "screen brighter a step",
        "brightness_down" => "screen darker a step",
        "quit" => "quit termos",
        "send_prefix" => "send the prefix key to the app",
        "next_workspace" => "show the next workspace",
        "prev_workspace" => "show the previous workspace",
        _ => "",
    }
}

fn join(keys: &[Key]) -> String {
    keys.iter()
        .map(|k| k.to_string())
        .collect::<Vec<_>>()
        .join(", ")
}

/// Build the help menu from the key bindings in force.
pub fn menu(config: &Help, keys: &Keymap) -> Menu {
    let prefix = keys.prefix.to_string();
    let how = if keys.prefix_toggles {
        "turns toggle mode on/off; Esc leaves it"
    } else {
        "press it, then one key below"
    };
    let mut items = vec![MenuItem::new(
        format!("prefix: {how}"),
        prefix.clone(),
        MenuAction::Close,
    )];
    let mut workspaces = Vec::new();
    for (name, _, bound) in keys.bindings() {
        if bound.is_empty() {
            continue;
        }
        if name == "workspaces" {
            workspaces.extend(bound.iter().map(|k| k.to_string()));
            continue;
        }
        if name == "custom" {
            continue;
        }
        items.push(MenuItem::new(
            describe(name),
            join(bound),
            MenuAction::Close,
        ));
    }
    if !workspaces.is_empty() {
        let n = workspaces.len();
        let label = if n == 1 {
            "show workspace 1".to_string()
        } else {
            format!("show workspace 1 to {n}")
        };
        items.push(MenuItem::new(
            label,
            workspaces.join(" "),
            MenuAction::Close,
        ));
    }
    for custom in &keys.custom {
        items.push(MenuItem::new(
            format!("{} ({})", custom.label(), custom.action.about()),
            custom.key.to_string(),
            MenuAction::Close,
        ));
    }
    Menu::new(format!("Keys after {prefix}"), items)
        .with_size(MenuSize {
            width: config.width,
            height: config.height,
        })
        .with_colors(config.colors)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[test]
    fn lists_every_binding_from_the_config() {
        let config = Config::parse("[keys]\nclose = \"X\"\nzoom = []\n").unwrap();
        let m = menu(&Help::default(), &config.keys);
        let rows: Vec<_> = m
            .shown()
            .map(|i| (i.label.as_str(), i.detail.as_str()))
            .collect();
        assert!(rows.contains(&("close the focused window", "X")));
        assert!(rows.contains(&("open a shell next to the focused window", "Enter, c")));
        assert!(rows.contains(&("this list of keys", "?")));
        assert!(rows.contains(&("show workspace 1 to 9", "1 2 3 4 5 6 7 8 9")));
        // Unbound commands are left out.
        assert!(!rows.iter().any(|r| r.0.starts_with("zoom")));
        // Every binding has words.
        assert!(rows.iter().all(|r| !r.0.is_empty()));
        assert_eq!(rows[0].1, "Ctrl-a");
    }
}
