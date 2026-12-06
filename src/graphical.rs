//! termos as a session on the graphical login screen (GDM, SDDM,
//! LightDM). Those start a display server session, so termos runs
//! fullscreen in a terminal emulator inside a kiosk Wayland compositor
//! (cage), started by `termos --graphical-session` from
//! `/usr/share/wayland-sessions/termos.desktop`. Quitting termos closes
//! the terminal, the compositor exits, and the login screen comes back.

use std::path::{Path, PathBuf};

use serde::Deserialize;

/// `[graphical]`: the compositor and the terminal of the login-screen
/// session.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GraphicalConfig {
    /// The terminal termos runs in: `auto`, one of [`TERMINALS`], or a
    /// command line of another terminal (which gets `-e termos ...`).
    pub terminal: String,
    /// The terminal's font family. Empty: an installed Nerd Font (so the
    /// top bar's icons show), else the terminal's own default.
    pub font: String,
    /// The font size in points. 0: the terminal's own default.
    pub font_size: u8,
    /// The kiosk compositor, with its options.
    pub compositor: String,
    /// The keyboard layout, such as `de` or `us,de`. Empty: the
    /// system's, from `/etc/default/keyboard` or `/etc/vconsole.conf`.
    pub keyboard_layout: String,
    /// The screen resolution: `auto` (the screen's preferred mode) or
    /// `WIDTHxHEIGHT[@HZ]`, set with wlr-randr (see [`crate::display`]).
    pub resolution: crate::display::Resolution,
    /// How much bigger everything is drawn, such as 1.5 or 2.
    pub scale: f32,
    /// The screen `resolution` and `scale` are for, such as `eDP-1`.
    /// Empty: every screen.
    pub output: String,
}

impl GraphicalConfig {
    /// The screen settings, which termos puts in force from inside the
    /// session.
    pub fn display(&self) -> crate::display::Wanted {
        crate::display::Wanted {
            resolution: self.resolution,
            scale: self.scale,
            output: self.output.clone(),
        }
    }
}

impl Default for GraphicalConfig {
    fn default() -> Self {
        Self {
            terminal: "auto".into(),
            font: String::new(),
            font_size: 0,
            compositor: "cage -s -d".into(),
            keyboard_layout: String::new(),
            resolution: crate::display::Resolution::Auto,
            scale: 1.0,
            output: String::new(),
        }
    }
}

/// The terminals termos knows how to start, in the order `auto` tries
/// them.
pub const TERMINALS: [&str; 5] = ["foot", "alacritty", "kitty", "wezterm", "xterm"];

/// Start the session: replace this process with the compositor, which
/// runs the terminal, which runs `termos --session`. Returns only on an
/// error.
pub fn run(
    config: &GraphicalConfig,
    colors: &crate::color::ConsoleColors,
    config_path: Option<&Path>,
) -> anyhow::Error {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let find = |name: &str| find_in(name, &path);

    let compositor = crate::menu::common::split(&config.compositor);
    let Some(program) = compositor.first() else {
        return anyhow::anyhow!("[graphical] compositor is empty");
    };
    if find(program).is_none() {
        return anyhow::anyhow!(
            "{program} is not installed: termos needs it to run on the login screen \
             (sudo apt install cage, or dnf install cage)"
        );
    }

    let Some((terminal, kind)) = pick_terminal(&config.terminal, |n| find(n).is_some()) else {
        return anyhow::anyhow!(
            "no terminal emulator found for the termos session; install foot \
             (sudo apt install foot), or set [graphical] terminal"
        );
    };

    let termos = std::env::current_exe()
        .ok()
        .filter(|p| p.exists())
        .unwrap_or_else(|| PathBuf::from("termos"));
    let mut inner = vec![termos.to_string_lossy().into_owned()];
    if let Some(path) = config_path {
        inner.push("--config".into());
        inner.push(path.to_string_lossy().into_owned());
    }
    inner.push("--session".into());

    // No font set: a Nerd Font when one is installed, so the top bar's
    // icons show in the font's own style (they show with any font via
    // fallback, but a Nerd Font Mono keeps them one cell wide).
    let font = if config.font.trim().is_empty() {
        crate::bar::run("fc-list", &[":spacing=mono", "family"])
            .and_then(|list| nerd_mono_font(&list))
            .unwrap_or_default()
    } else {
        config.font.clone()
    };
    let mut argv = compositor.clone();
    argv.push("--".into());
    argv.extend(terminal_argv(
        &terminal,
        kind,
        &font,
        config.font_size,
        &palette(colors),
        &inner,
    ));

    // SAFETY: called from main before any thread starts.
    unsafe {
        std::env::set_var("TERMOS_GRAPHICAL", "1");
        std::env::set_var("XDG_CURRENT_DESKTOP", "termos");
        std::env::set_var("XDG_SESSION_DESKTOP", "termos");
        std::env::set_var("XDG_SESSION_TYPE", "wayland");
        // cage starts with the US layout unless told otherwise.
        let system = system_keyboard();
        for (var, value) in keyboard_env(&config.keyboard_layout, &system) {
            if std::env::var_os(var).is_none_or(|v| v.is_empty()) {
                std::env::set_var(var, value);
            }
        }
    }
    if let Some(home) = std::env::var_os("HOME") {
        let _ = std::env::set_current_dir(home);
    }

    eprintln!("termos: starting {}", argv.join(" "));
    use std::os::unix::process::CommandExt;
    let err = std::process::Command::new(&argv[0]).args(&argv[1..]).exec();
    anyhow::anyhow!("could not start {}: {err}", argv[0])
}

/// The Nerd Font to use from `fc-list :spacing=mono family`: a
/// "... Nerd Font Mono" first (its icons are one cell wide), else another
/// "... Nerd Font"; never the symbols-only one, which has no letters.
/// Among equals, the first by name.
fn nerd_mono_font(fc_list: &str) -> Option<String> {
    let mut fonts: Vec<String> = fc_list
        .lines()
        .flat_map(|l| l.split(','))
        .map(|f| f.trim().replace("\\-", "-"))
        .filter(|f| f.contains("Nerd Font") && !f.starts_with("Symbols"))
        .collect();
    fonts.sort_by_key(|f| (!f.ends_with("Nerd Font Mono"), f.to_lowercase()));
    fonts.into_iter().next()
}

/// Whether termos runs in the login-screen session (set by `run` for
/// everything inside it).
pub fn active() -> bool {
    std::env::var_os("TERMOS_GRAPHICAL").is_some_and(|v| v == "1")
}

fn find_in(name: &str, path: &std::ffi::OsStr) -> Option<PathBuf> {
    if name.contains('/') {
        return Path::new(name).is_file().then(|| PathBuf::from(name));
    }
    std::env::split_paths(path)
        .map(|dir| dir.join(name))
        .find(|p| p.is_file())
}

/// The terminal command line, and which known terminal it is (`None`:
/// another one, started with `-e`).
fn pick_terminal(
    configured: &str,
    installed: impl Fn(&str) -> bool,
) -> Option<(Vec<String>, Option<&'static str>)> {
    let configured = configured.trim();
    if configured.is_empty() || configured == "auto" {
        return TERMINALS
            .iter()
            .find(|t| installed(t))
            .map(|t| (vec![t.to_string()], Some(*t)));
    }
    let argv = crate::menu::common::split(configured);
    let name = Path::new(argv.first()?).file_name()?.to_str()?.to_string();
    let kind = TERMINALS.iter().find(|t| **t == name).copied();
    Some((argv, kind))
}

/// The colour scheme's `[console]` colours as `(index, "rrggbb")`, for
/// the terminal to start with (termos loads them again with OSC 4 once it
/// runs, and on every scheme change).
fn palette(colors: &crate::color::ConsoleColors) -> Vec<(usize, String)> {
    colors
        .rgbs()
        .into_iter()
        .map(|(i, c)| (i, format!("{:02x}{:02x}{:02x}", c.r, c.g, c.b)))
        .collect()
}

/// The whole terminal command: the terminal with its font and colour
/// options, then `inner` the way that terminal takes a program to run.
fn terminal_argv(
    terminal: &[String],
    kind: Option<&str>,
    font: &str,
    size: u8,
    colors: &[(usize, String)],
    inner: &[String],
) -> Vec<String> {
    let mut out = terminal.to_vec();
    let font = font.trim();
    let mut push = |args: &[String]| out.extend(args.iter().cloned());
    match kind {
        Some("foot") => {
            if !font.is_empty() || size > 0 {
                let family = if font.is_empty() { "monospace" } else { font };
                let spec = if size > 0 {
                    format!("{family}:size={size}")
                } else {
                    family.to_string()
                };
                push(&["--font".into(), spec]);
            }
            for (i, hex) in colors {
                let key = if *i < 8 {
                    format!("regular{i}")
                } else {
                    format!("bright{}", i - 8)
                };
                push(&["-o".into(), format!("colors.{key}={hex}")]);
                match i {
                    0 => push(&["-o".into(), format!("colors.background={hex}")]),
                    7 => push(&["-o".into(), format!("colors.foreground={hex}")]),
                    _ => {}
                }
            }
            push(inner);
        }
        Some("alacritty") => {
            if !font.is_empty() {
                push(&["-o".into(), format!("font.normal.family=\"{font}\"")]);
            }
            if size > 0 {
                push(&["-o".into(), format!("font.size={size}")]);
            }
            push(&["-e".into()]);
            push(inner);
        }
        Some("kitty") => {
            if !font.is_empty() {
                push(&["-o".into(), format!("font_family={font}")]);
            }
            if size > 0 {
                push(&["-o".into(), format!("font_size={size}")]);
            }
            for (i, hex) in colors {
                push(&["-o".into(), format!("color{i}=#{hex}")]);
                match i {
                    0 => push(&["-o".into(), format!("background=#{hex}")]),
                    7 => push(&["-o".into(), format!("foreground=#{hex}")]),
                    _ => {}
                }
            }
            push(inner);
        }
        Some("wezterm") => {
            if !font.is_empty() {
                push(&["--config".into(), format!("font=wezterm.font(\"{font}\")")]);
            }
            if size > 0 {
                push(&["--config".into(), format!("font_size={size}.0")]);
            }
            push(&["start".into(), "--".into()]);
            push(inner);
        }
        Some("xterm") => {
            if !font.is_empty() || size > 0 {
                let family = if font.is_empty() { "monospace" } else { font };
                push(&["-fa".into(), family.to_string()]);
                if size > 0 {
                    push(&["-fs".into(), size.to_string()]);
                }
            }
            push(&["-e".into()]);
            push(inner);
        }
        _ => {
            push(&["-e".into()]);
            push(inner);
        }
    }
    out
}

/// The system keyboard as `(layout, variant, options, model)`, from
/// Debian's `/etc/default/keyboard` or systemd's
/// `/etc/X11/xorg.conf.d/00-keyboard.conf` / `/etc/vconsole.conf`.
fn system_keyboard() -> [String; 4] {
    let mut out: [String; 4] = Default::default();
    if let Ok(text) = std::fs::read_to_string("/etc/default/keyboard") {
        for (i, key) in ["XKBLAYOUT", "XKBVARIANT", "XKBOPTIONS", "XKBMODEL"]
            .iter()
            .enumerate()
        {
            out[i] = shell_var(&text, key).unwrap_or_default();
        }
        return out;
    }
    if let Ok(text) = std::fs::read_to_string("/etc/X11/xorg.conf.d/00-keyboard.conf") {
        for (i, key) in ["XkbLayout", "XkbVariant", "XkbOptions", "XkbModel"]
            .iter()
            .enumerate()
        {
            out[i] = xorg_option(&text, key).unwrap_or_default();
        }
        return out;
    }
    if let Ok(text) = std::fs::read_to_string("/etc/vconsole.conf") {
        // KEYMAP=de-latin1 → de
        if let Some(map) = shell_var(&text, "KEYMAP") {
            out[0] = map.split(['-', '_']).next().unwrap_or("").to_string();
        }
    }
    out
}

/// `KEY="value"` in a shell-style file.
fn shell_var(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let rest = line.trim().strip_prefix(key)?.strip_prefix('=')?;
        Some(rest.trim().trim_matches(['"', '\'']).to_string())
    })
}

/// `Option "XkbLayout" "de"` in an xorg.conf file.
fn xorg_option(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let mut parts = line.split('"').map(str::trim);
        (parts.next()? == "Option" && parts.next()? == key).then_some(())?;
        parts.next();
        parts.next().map(str::to_string)
    })
}

/// The `XKB_DEFAULT_*` variables for the compositor: the configured
/// layout, else the system's.
fn keyboard_env(layout: &str, system: &[String; 4]) -> Vec<(&'static str, String)> {
    let vars = [
        "XKB_DEFAULT_LAYOUT",
        "XKB_DEFAULT_VARIANT",
        "XKB_DEFAULT_OPTIONS",
        "XKB_DEFAULT_MODEL",
    ];
    let layout = layout.trim();
    if !layout.is_empty() {
        return vec![(vars[0], layout.to_string())];
    }
    vars.iter()
        .zip(system)
        .filter(|(_, v)| !v.is_empty())
        .map(|(k, v)| (*k, v.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn auto_takes_the_first_installed_terminal() {
        let (argv, kind) = pick_terminal("auto", |n| n == "kitty" || n == "xterm").unwrap();
        assert_eq!((argv, kind), (s(&["kitty"]), Some("kitty")));
        assert!(pick_terminal("", |_| false).is_none());
    }

    #[test]
    fn a_configured_terminal_keeps_its_options() {
        let (argv, kind) = pick_terminal("/usr/bin/foot -c x.ini", |_| false).unwrap();
        assert_eq!(argv, s(&["/usr/bin/foot", "-c", "x.ini"]));
        assert_eq!(kind, Some("foot"));
        assert_eq!(pick_terminal("st", |_| true).unwrap().1, None);
    }

    #[test]
    fn each_terminal_runs_termos_its_own_way() {
        let inner = s(&["/usr/bin/termos", "--session"]);
        let t = |name: &str, font, size| {
            terminal_argv(
                &s(&[name]),
                TERMINALS.iter().copied().find(|t| *t == name),
                font,
                size,
                &[],
                &inner,
            )
        };
        assert_eq!(
            t("foot", "", 0),
            s(&["foot", "/usr/bin/termos", "--session"])
        );
        assert_eq!(
            t("foot", "", 14),
            s(&[
                "foot",
                "--font",
                "monospace:size=14",
                "/usr/bin/termos",
                "--session"
            ])
        );
        assert_eq!(
            t("alacritty", "Hack", 12),
            s(&[
                "alacritty",
                "-o",
                "font.normal.family=\"Hack\"",
                "-o",
                "font.size=12",
                "-e",
                "/usr/bin/termos",
                "--session"
            ])
        );
        assert_eq!(
            t("wezterm", "", 11),
            s(&[
                "wezterm",
                "--config",
                "font_size=11.0",
                "start",
                "--",
                "/usr/bin/termos",
                "--session"
            ])
        );
        assert_eq!(
            t("st", "", 0),
            s(&["st", "-e", "/usr/bin/termos", "--session"])
        );
    }

    #[test]
    fn foot_and_kitty_start_with_the_scheme_colours() {
        let inner = s(&["termos"]);
        let colors = vec![(0, "2e3440".to_string()), (12, "81a1c1".to_string())];
        assert_eq!(
            terminal_argv(&s(&["foot"]), Some("foot"), "", 0, &colors, &inner),
            s(&[
                "foot",
                "-o",
                "colors.regular0=2e3440",
                "-o",
                "colors.background=2e3440",
                "-o",
                "colors.bright4=81a1c1",
                "termos"
            ])
        );
        assert_eq!(
            terminal_argv(&s(&["kitty"]), Some("kitty"), "", 0, &colors, &inner),
            s(&[
                "kitty",
                "-o",
                "color0=#2e3440",
                "-o",
                "background=#2e3440",
                "-o",
                "color12=#81a1c1",
                "termos"
            ])
        );
    }

    #[test]
    fn picks_an_installed_nerd_font() {
        let list = "DejaVu Sans Mono,DejaVu Sans Mono Book\n\
                    Symbols Nerd Font Mono\n\
                    JetBrainsMono Nerd Font,JetBrainsMono NF\n\
                    JetBrainsMono Nerd Font Mono,JetBrainsMono NFM\n\
                    Hack Nerd Font Mono\n";
        assert_eq!(nerd_mono_font(list).as_deref(), Some("Hack Nerd Font Mono"));
        let list = "Symbols Nerd Font Mono\nFiraCode Nerd Font\n";
        assert_eq!(nerd_mono_font(list).as_deref(), Some("FiraCode Nerd Font"));
        assert_eq!(
            nerd_mono_font("DejaVu Sans Mono\nSymbols Nerd Font\n"),
            None
        );
    }

    #[test]
    fn reads_the_system_keyboard() {
        let debian =
            "XKBMODEL=\"pc105\"\nXKBLAYOUT=\"de\"\nXKBVARIANT=\"nodeadkeys\"\nXKBOPTIONS=\"\"\n";
        assert_eq!(shell_var(debian, "XKBLAYOUT").as_deref(), Some("de"));
        assert_eq!(shell_var(debian, "XKBOPTIONS").as_deref(), Some(""));
        let xorg = "Section \"InputClass\"\n  Option \"XkbLayout\" \"de\"\nEndSection\n";
        assert_eq!(xorg_option(xorg, "XkbLayout").as_deref(), Some("de"));
        assert_eq!(xorg_option(xorg, "XkbVariant"), None);
    }

    #[test]
    fn the_configured_layout_wins() {
        let system = [
            s(&["de"])[0].clone(),
            "nodeadkeys".into(),
            String::new(),
            "pc105".into(),
        ];
        assert_eq!(
            keyboard_env("us", &system),
            vec![("XKB_DEFAULT_LAYOUT", "us".to_string())]
        );
        assert_eq!(
            keyboard_env("", &system),
            vec![
                ("XKB_DEFAULT_LAYOUT", "de".to_string()),
                ("XKB_DEFAULT_VARIANT", "nodeadkeys".to_string()),
                ("XKB_DEFAULT_MODEL", "pc105".to_string()),
            ]
        );
    }

    #[test]
    fn reads_the_screen_settings() {
        let c = crate::config::Config::parse(
            "[graphical]\nresolution = \"1280x720@60\"\nscale = 2\noutput = \"eDP-1\"\n",
        )
        .unwrap();
        assert_eq!(c.graphical.resolution.to_string(), "1280x720@60");
        assert_eq!(c.graphical.scale, 2.0);
        assert_eq!(c.graphical.display().output, "eDP-1");
        let err = crate::config::Config::parse("[graphical]\nresolution = \"huge\"\n").unwrap_err();
        assert!(format!("{err:#}").contains("WIDTHxHEIGHT"), "{err:#}");
        let c = crate::config::Config::parse("").unwrap();
        assert_eq!(
            c.graphical.display().resolution,
            crate::display::Resolution::Auto
        );
    }
}
