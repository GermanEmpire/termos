//! The power menu: log out (quit termos), suspend, reboot, shut down, and
//! whatever else is listed under `[power]` in the config. Items that cannot
//! be undone ask "y/n" first.

use std::path::Path;

use serde::Deserialize;

use super::common::{MenuColors, argv, split};
use super::launcher::{installed, path_dirs};
use super::size::Dim;
use super::{Icons, Menu, MenuAction, MenuItem, MenuSize};

/// The `[power]` table.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Power {
    /// The items, in this order. Setting `items` replaces the default list.
    pub items: Vec<PowerItem>,
    /// Leave out items whose program is not installed.
    pub hide_missing: bool,
    pub width: Dim,
    pub height: Dim,
    pub colors: MenuColors,
    /// The icons directory, as for the launcher.
    pub icons: String,
}

/// What a power item does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PowerAction {
    /// Run `command` in the background.
    #[default]
    Run,
    /// Run `command` in a new window (for something that wants a
    /// terminal, such as a lock program).
    Window,
    /// Quit termos (log out, when termos is the login shell or a TTY
    /// service).
    Quit,
}

/// One item in the power menu.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PowerItem {
    pub name: String,
    #[serde(default, deserialize_with = "argv")]
    pub command: Vec<String>,
    #[serde(default)]
    pub action: PowerAction,
    #[serde(default)]
    pub description: String,
    /// Ask "y/n" before doing it.
    #[serde(default)]
    pub confirm: bool,
}

impl PowerItem {
    fn new(
        name: &str,
        command: &str,
        action: PowerAction,
        description: &str,
        confirm: bool,
    ) -> Self {
        Self {
            name: name.into(),
            command: split(command),
            action,
            description: description.into(),
            confirm,
        }
    }
}

impl Default for Power {
    fn default() -> Self {
        use PowerAction::*;
        Self {
            items: vec![
                PowerItem::new("Log out", "", Quit, "quit termos", true),
                PowerItem::new("Suspend", "systemctl suspend", Run, "", false),
                PowerItem::new("Reboot", "systemctl reboot", Run, "", true),
                PowerItem::new("Shut down", "systemctl poweroff", Run, "", true),
            ],
            hide_missing: true,
            width: Dim::Auto,
            height: Dim::Auto,
            colors: MenuColors::default(),
            icons: "icons".into(),
        }
    }
}

impl Power {
    /// Check what serde cannot: names, and a command where one is needed.
    pub fn check(&self) -> anyhow::Result<()> {
        for (i, item) in self.items.iter().enumerate() {
            if item.name.trim().is_empty() {
                anyhow::bail!("[power] items: item {} has no name", i + 1);
            }
            if item.action != PowerAction::Quit && item.command.is_empty() {
                anyhow::bail!(
                    "[power] items: `{}` needs a command (or action = \"quit\")",
                    item.name
                );
            }
        }
        Ok(())
    }
}

/// Build the power menu.
pub fn menu(config: &Power, config_dir: Option<&Path>) -> Menu {
    let dirs = path_dirs();
    let icons = Icons::load(crate::config::resolve_path(&config.icons, config_dir));
    let items = config
        .items
        .iter()
        .filter(|item| {
            !config.hide_missing
                || item.action == PowerAction::Quit
                || installed(&item.command[0], &dirs)
        })
        .map(|item| {
            let action = match item.action {
                PowerAction::Quit => MenuAction::Quit,
                PowerAction::Run => MenuAction::Run {
                    argv: item.command.clone(),
                },
                PowerAction::Window => MenuAction::Open {
                    argv: item.command.clone(),
                    float: false,
                },
            };
            let detail = if item.description.is_empty() {
                item.command.join(" ")
            } else {
                item.description.clone()
            };
            MenuItem {
                confirm: item.confirm.then(|| format!("{}?", item.name)),
                icon: icons.find(&[&item.name]),
                ..MenuItem::new(&item.name, detail, action)
            }
        })
        .collect();
    Menu::new("Power", items)
        .with_size(MenuSize {
            width: config.width,
            height: config.height,
        })
        .with_colors(config.colors)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_items() {
        let config = Power {
            hide_missing: false,
            ..Power::default()
        };
        config.check().unwrap();
        let m = menu(&config, None);
        let labels: Vec<_> = m.shown().map(|i| i.label.as_str()).collect();
        assert_eq!(labels, ["Log out", "Suspend", "Reboot", "Shut down"]);
        let first = m.shown().next().unwrap();
        assert_eq!(first.action, MenuAction::Quit);
        assert_eq!(first.confirm.as_deref(), Some("Log out?"));
        let suspend = m.shown().nth(1).unwrap();
        assert!(suspend.confirm.is_none());
        assert_eq!(suspend.detail, "systemctl suspend");
    }

    #[test]
    fn missing_programs_are_hidden_but_quit_stays() {
        let config = Power {
            items: vec![
                PowerItem::new("Log out", "", PowerAction::Quit, "", true),
                PowerItem::new(
                    "Nope",
                    "termos-no-such-program",
                    PowerAction::Run,
                    "",
                    false,
                ),
            ],
            ..Power::default()
        };
        let m = menu(&config, None);
        assert_eq!(m.shown().count(), 1);
    }

    #[test]
    fn parses_items_and_needs_commands() {
        #[derive(Deserialize)]
        struct T {
            power: Power,
        }
        let t: T = toml::from_str(
            r#"[power]
            items = [
              { name = "Lock", command = "vlock", action = "window" },
              { name = "Bye", action = "quit", confirm = true },
            ]"#,
        )
        .unwrap();
        t.power.check().unwrap();
        assert_eq!(t.power.items[0].action, PowerAction::Window);
        let bad = Power {
            items: vec![PowerItem::new("Reboot", "", PowerAction::Run, "", true)],
            ..Power::default()
        };
        assert!(bad.check().is_err());
        assert!(
            toml::from_str::<T>(r#"power = { items = [{ name = "x", action = "dance" }] }"#)
                .is_err()
        );
    }
}
