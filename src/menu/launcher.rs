//! The application launcher: a menu of the apps listed under `[launcher]`
//! in the config, plus (when typing) every program on `$PATH`, plus "run
//! what I typed". Picking one opens it in a new window.

use std::collections::BTreeSet;
use std::path::Path;

use serde::Deserialize;

use super::common::{MenuColors, argv, split};
use super::size::Dim;
use super::{Icons, Menu, MenuAction, MenuItem, MenuSize};

/// The `[launcher]` table.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Launcher {
    /// The apps listed, in this order. Setting `apps` replaces the whole
    /// default list.
    pub apps: Vec<App>,
    /// Leave out apps whose program is not installed.
    pub hide_missing: bool,
    /// While typing, also list every program on `$PATH`, and offer to run
    /// exactly what was typed.
    pub path_commands: bool,
    /// The menu's size: cells, "50%" of the screen, or "auto".
    pub width: Dim,
    pub height: Dim,
    /// This menu's own colours, in place of the `menu*` ones.
    pub colors: MenuColors,
    /// The directory of icon files (`<app name>.txt`), relative to the
    /// config file's directory; "" turns icons off.
    pub icons: String,
}

/// One app in the launcher.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct App {
    /// What the menu says.
    pub name: String,
    /// The program and its arguments: a string split at spaces, or a list.
    /// Empty runs the shell (`$SHELL`).
    #[serde(default, deserialize_with = "argv")]
    pub command: Vec<String>,
    /// Grey text next to the name; the command when empty.
    #[serde(default)]
    pub description: String,
    /// Open it in a floating window instead of a tiled one.
    #[serde(default)]
    pub float: bool,
}

impl App {
    fn new(name: &str, command: &str, description: &str) -> Self {
        Self {
            name: name.into(),
            command: split(command),
            description: description.into(),
            float: false,
        }
    }
}

impl Default for Launcher {
    fn default() -> Self {
        Self {
            apps: vec![
                App::new("Shell", "", "a new shell"),
                App::new("htop", "htop", "processes"),
                App::new("btop", "btop", "processes"),
                App::new("top", "top", "processes"),
                App::new("glances", "glances", "system monitor"),
                App::new("nvtop", "nvtop", "GPU monitor"),
                App::new("ncdu", "ncdu", "disk usage"),
                App::new("gdu", "gdu", "disk usage"),
                App::new("Midnight Commander", "mc", "files"),
                App::new("ranger", "ranger", "files"),
                App::new("yazi", "yazi", "files"),
                App::new("lf", "lf", "files"),
                App::new("nnn", "nnn", "files"),
                App::new("vifm", "vifm", "files"),
                App::new("nano", "nano", "editor"),
                App::new("micro", "micro", "editor"),
                App::new("Vim", "vim", "editor"),
                App::new("Neovim", "nvim", "editor"),
                App::new("Helix", "hx", "editor"),
                App::new("Emacs", "emacs -nw", "editor"),
                App::new("lazygit", "lazygit", "git"),
                App::new("tig", "tig", "git history"),
                App::new("lazydocker", "lazydocker", "docker"),
                App::new("k9s", "k9s", "kubernetes"),
                App::new("w3m", "w3m https://duckduckgo.com/lite", "web browser"),
                App::new("Lynx", "lynx https://duckduckgo.com/lite", "web browser"),
                App::new("newsboat", "newsboat", "RSS feeds"),
                App::new("NeoMutt", "neomutt", "email"),
                App::new("aerc", "aerc", "email"),
                App::new("WeeChat", "weechat", "chat (IRC)"),
                App::new("Irssi", "irssi", "chat (IRC)"),
                App::new("cmus", "cmus", "music player"),
                App::new("ncmpcpp", "ncmpcpp", "music player (MPD)"),
                App::new("pulsemixer", "pulsemixer", "volume"),
                App::new("alsamixer", "alsamixer", "volume"),
                App::new("Network", "nmtui", "network (NetworkManager)"),
                App::new("bluetuith", "bluetuith", "bluetooth"),
                App::new("calcurse", "calcurse", "calendar"),
                App::new("bc", "bc -l", "calculator"),
            ],
            hide_missing: true,
            path_commands: true,
            width: Dim::Auto,
            height: Dim::Auto,
            colors: MenuColors::default(),
            icons: "icons".into(),
        }
    }
}

impl Launcher {
    /// Check what serde cannot: every app has a name.
    pub fn check(&self) -> anyhow::Result<()> {
        for (i, app) in self.apps.iter().enumerate() {
            if app.name.trim().is_empty() {
                anyhow::bail!("[launcher] apps: app {} has no name", i + 1);
            }
        }
        Ok(())
    }
}

/// Build the launcher menu. Looks at `$PATH` once, when it opens, so newly
/// installed programs show up the next time.
pub fn menu(config: &Launcher, config_dir: Option<&Path>) -> Menu {
    let dirs = path_dirs();
    let icons = Icons::load(crate::config::resolve_path(&config.icons, config_dir));
    let mut items = Vec::new();
    for app in &config.apps {
        if config.hide_missing && !app.command.is_empty() && !installed(&app.command[0], &dirs) {
            continue;
        }
        let detail = if !app.description.is_empty() {
            app.description.clone()
        } else if app.command.is_empty() {
            "shell".into()
        } else {
            app.command.join(" ")
        };
        let program = app.command.first().map(|p| program_name(p));
        let icon = icons.find(&[app.name.as_str(), program.unwrap_or("")]);
        items.push(MenuItem {
            icon,
            ..MenuItem::new(
                &app.name,
                detail,
                MenuAction::Open {
                    argv: app.command.clone(),
                    float: app.float,
                },
            )
        });
    }
    let size = MenuSize {
        width: config.width,
        height: config.height,
    };
    let mut menu = if config.path_commands {
        // Programs the list already has are not listed twice.
        let listed: BTreeSet<&str> = config
            .apps
            .iter()
            .filter_map(|a| a.command.first())
            .map(|p| program_name(p))
            .collect();
        for program in programs(&dirs) {
            if listed.contains(program.as_str()) {
                continue;
            }
            items.push(MenuItem {
                hidden: true,
                icon: icons.find(&[&program]),
                ..MenuItem::new(
                    &program,
                    "program",
                    MenuAction::Open {
                        argv: vec![program.clone()],
                        float: false,
                    },
                )
            });
        }
        Menu::new("Apps", items).with_typed(typed)
    } else {
        Menu::new("Apps", items)
    }
    .with_size(size)
    .with_colors(config.colors);
    if menu.shown().next().is_none() && !config.path_commands {
        menu.set_error("no apps: add some under [launcher] in the config");
    }
    menu
}

/// `/usr/bin/htop` -> `htop`.
fn program_name(program: &str) -> &str {
    program.rsplit('/').next().unwrap_or(program)
}

/// "Run what I typed", listed after the matches.
fn typed(text: &str) -> Option<MenuItem> {
    let argv = split(text);
    if argv.is_empty() {
        return None;
    }
    Some(MenuItem::new(
        format!("run: {}", argv.join(" ")),
        "command",
        MenuAction::Open { argv, float: false },
    ))
}

/// The `$PATH` directories.
pub fn path_dirs() -> Vec<std::path::PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path).collect()
}

/// Whether `program` can be run: a path to an executable, or the name of
/// one in a `$PATH` directory.
pub fn installed(program: &str, dirs: &[std::path::PathBuf]) -> bool {
    if program.contains('/') {
        return is_executable(Path::new(program));
    }
    dirs.iter().any(|d| is_executable(&d.join(program)))
}

fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// Every program in the `$PATH` directories, sorted, each name once.
fn programs(dirs: &[std::path::PathBuf]) -> Vec<String> {
    let mut names = BTreeSet::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            if !name.starts_with('.') && is_executable(&entry.path()) {
                names.insert(name);
            }
        }
    }
    names.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_split_or_list() {
        #[derive(Deserialize)]
        struct T {
            apps: Vec<App>,
        }
        let t: T = toml::from_str(
            r#"apps = [
                { name = "a", command = "htop  -d 10" },
                { name = "b", command = ["sh", "-c", "echo hi; read"], float = true },
                { name = "c" },
            ]"#,
        )
        .unwrap();
        assert_eq!(t.apps[0].command, ["htop", "-d", "10"]);
        assert_eq!(t.apps[1].command, ["sh", "-c", "echo hi; read"]);
        assert!(t.apps[1].float);
        assert!(t.apps[2].command.is_empty());
    }

    #[test]
    fn finds_programs_on_the_path() {
        let dir = std::env::temp_dir().join(format!("termos-launcher-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("frob");
        std::fs::write(&exe, "#!/bin/sh\n").unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::write(dir.join("notes.txt"), "").unwrap();
        let dirs = vec![dir.clone()];
        assert!(installed("frob", &dirs));
        assert!(!installed("notes.txt", &dirs));
        assert!(!installed("missing", &dirs));
        assert!(installed(exe.to_str().unwrap(), &[]));
        assert_eq!(programs(&dirs), ["frob"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn missing_apps_are_hidden() {
        let config = Launcher {
            apps: vec![
                App::new("Shell", "", ""),
                App::new("Nope", "termos-no-such-program", ""),
                App::new("sh", "sh", ""),
            ],
            hide_missing: true,
            path_commands: false,
            ..Launcher::default()
        };
        let m = menu(&config, None);
        let labels: Vec<_> = m.shown().map(|i| i.label.as_str()).collect();
        assert_eq!(labels, ["Shell", "sh"]);
        assert_eq!(m.shown().next().unwrap().detail, "shell");
        let shown = Launcher {
            hide_missing: false,
            ..config
        };
        assert_eq!(menu(&shown, None).shown().count(), 3);
    }

    #[test]
    fn typing_offers_to_run_it() {
        let config = Launcher {
            apps: vec![App::new("Shell", "", "")],
            hide_missing: false,
            path_commands: true,
            ..Launcher::default()
        };
        let mut m = menu(&config, None);
        for c in "termos-xyz --flag".chars() {
            m.key(&ratatui::crossterm::event::KeyEvent::from(
                ratatui::crossterm::event::KeyCode::Char(c),
            ));
        }
        let last = m.shown().last().unwrap();
        assert_eq!(last.label, "run: termos-xyz --flag");
        assert_eq!(
            last.action,
            MenuAction::Open {
                argv: vec!["termos-xyz".into(), "--flag".into()],
                float: false
            }
        );
    }

    #[test]
    fn empty_names_are_an_error() {
        let config = Launcher {
            apps: vec![App::new(" ", "htop", "")],
            ..Launcher::default()
        };
        assert!(config.check().is_err());
    }
}
