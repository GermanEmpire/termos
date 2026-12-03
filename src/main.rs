//! termos: a keyboard-first window manager for terminal apps.
//!
//! Version 0.0.6: system service. termos takes over the terminal it runs
//! in and shows each program in its own tiled or floating window, each with
//! its own PTY and terminal emulator (alacritty_terminal), on nine
//! workspaces over an ASCII wallpaper, until it is told to quit. Menus
//! launch apps, jump between windows and handle power. It can be the login
//! shell or a systemd service on a TTY (`--session`).

mod app;
mod color;
mod config;
mod host;
mod input;
mod layout;
mod menu;
mod pane;
mod pty;
mod render;
mod session;
mod workspace;

const USAGE: &str = "\
termos - a window manager for terminal apps

Usage: termos [OPTIONS] [--] [COMMAND [ARGS...]]

Starts on an empty desktop with the wallpaper, or with COMMAND in the
first window when one is given. New windows run $SHELL. termos keeps
running when the last window closes; Ctrl-a q quits.

Ctrl-a turns toggle mode on: every key below is then a termos command,
until Ctrl-a or Esc turns it off. (prefix_toggles = false in the config
makes Ctrl-a take one key instead.) Default keys, all changeable:
  Enter, c        open a new window next to the focused one
  Space, d        open the app launcher (type to filter, Enter opens)
  w               open the windows menu: go to any window
  p               open the power menu: log out, suspend, reboot, shut down
  Ctrl-l          draw the whole screen again
  x               close the focused window
  h j k l         focus the window left, down, up, right (arrows too)
  o, Tab          focus the next window (Shift-Tab: previous)
  v               flip the focused split: side by side or stacked
  H J K L         move the focused window (Shift-arrows too)
  r               resize mode: h j k l or arrows resize, Esc ends it
  z               zoom the focused window to fill the screen, or stop
  f               float the focused window, or tile it again
  1 to 9          show that workspace
  m, then 1 to 9  send the focused window to that workspace
  q               quit termos, closing every window
  a               send Ctrl-a to the app
  Ctrl-a, Esc, t  leave toggle mode

Options:
  -c, --config FILE   read the config from FILE
      --session       run as your session (login shell or TTY service):
                      a broken config shows an error and uses the
                      defaults instead of stopping termos. On when
                      termos is started as a login shell.
      --check-config  check the config file and exit
      --default-config
                      print the default config (a commented example)
  -h, --help          print this help
  -V, --version       print the version

Config file:
  $XDG_CONFIG_HOME/termos/config.toml, else ~/.config/termos/config.toml.
  It sets the colours and every key, including the prefix. termos creates
  it with the commented defaults the first time it runs. The wallpaper is
  wallpaper.txt next to it (any text, drawn centred); without one the
  desktop shows \"termos\".

Starting at login:
  After the normal login prompt (sudo termos-service enable tty3),
  logged in at boot (sudo termos-service enable tty3 --autologin USER),
  as your login shell (chsh -s /usr/bin/termos), or with exec termos in
  ~/.bash_profile. See the README.

Environment:
  TERMOS_COLORS   force the host colour depth: 16, 256 or truecolor
  TERMOS_BORDERS  force window frames: unicode or ascii
";

fn main() {
    let mut args = std::env::args().peekable();
    // A login shell is started with a `-` in front of its name.
    let mut session = args.next().is_some_and(|name| name.starts_with('-'));
    let mut argv = Vec::new();
    let mut config_path = None;
    let mut check_only = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-c" | "--config" if argv.is_empty() => match args.next() {
                Some(path) => config_path = Some(std::path::PathBuf::from(path)),
                None => {
                    eprintln!("termos: {arg} needs a file name");
                    std::process::exit(2);
                }
            },
            s if s.starts_with("--config=") && argv.is_empty() => {
                config_path = Some(s["--config=".len()..].into());
            }
            "--check-config" => check_only = true,
            "--session" if argv.is_empty() => session = true,
            "--default-config" => {
                print!("{}", config::EXAMPLE);
                return;
            }
            "-h" | "--help" => {
                print!("{USAGE}");
                return;
            }
            "-V" | "--version" => {
                println!("termos {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            "--" => {
                argv.extend(args.by_ref());
            }
            s if s.starts_with('-') && argv.is_empty() => {
                eprintln!("termos: unknown option {s}\n\n{USAGE}");
                std::process::exit(2);
            }
            _ => {
                argv.push(arg);
                argv.extend(args.by_ref());
            }
        }
    }

    // Read the config before taking over the screen, so a mistake in it
    // shows up as a plain message. As a session, a mistake must not lock
    // the user out of the TTY: termos starts with the defaults and shows
    // the error on its bar instead.
    let mut notice = None;
    let config = match config::Config::load(config_path.as_deref()) {
        Ok(config) => config,
        Err(err) if session && !check_only => {
            eprintln!("termos: {err:#}");
            notice = Some(format!(
                "config error, using the defaults: {}",
                one_line(&err)
            ));
            config::Config::default()
        }
        Err(err) => {
            eprintln!("termos: {err:#}");
            eprintln!("termos: fix the config file, or move it away to use the defaults");
            std::process::exit(1);
        }
    };
    let config_dir = config_path
        .clone()
        .or_else(config::Config::default_path)
        .and_then(|p| p.parent().map(|d| d.to_path_buf()));
    let wallpaper = match config.desktop.load_wallpaper(config_dir.as_deref()) {
        Ok(lines) => lines,
        Err(err) if session && !check_only => {
            notice.get_or_insert_with(|| one_line(&err));
            config::wallpaper_lines(config::DEFAULT_WALLPAPER)
        }
        Err(err) => {
            eprintln!("termos: {err:#}");
            std::process::exit(1);
        }
    };
    if check_only {
        match config_path.or_else(config::Config::default_path) {
            Some(path) if path.exists() => println!("termos: {} is fine", path.display()),
            Some(path) => println!("termos: no {}, using the defaults", path.display()),
            None => println!("termos: no config file, using the defaults"),
        }
        return;
    }

    // Before any thread starts: the environment is still ours alone.
    session::prepare(&config.session, session);

    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(err) => {
            eprintln!("termos: {err}");
            std::process::exit(1);
        }
    };
    let result = runtime.block_on(app::run(argv, config, config_dir, wallpaper, notice));
    // Reader threads may still be blocked on the PTY or the keyboard; do not
    // wait for them.
    runtime.shutdown_background();
    match result {
        Ok(code) => std::process::exit(code),
        Err(err) => {
            eprintln!("termos: {err:#}");
            std::process::exit(1);
        }
    }
}

/// A config error on one line, for the shortcut bar: where it is (for a
/// TOML error) and what is wrong, without the file name or the drawing of
/// the line.
fn one_line(err: &anyhow::Error) -> String {
    let text = err.root_cause().to_string();
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let what = lines.last().map_or("", |l| l.trim());
    match lines.first().and_then(|l| l.split(" at ").nth(1)) {
        Some(at) if lines.len() > 1 && at.starts_with("line") => format!("{at}: {what}"),
        _ => what.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_errors_fit_on_one_line() {
        let toml = toml::from_str::<config::Config>("[keys]\nquit = 5\n").unwrap_err();
        let err = anyhow::Error::from(toml).context("in the config file x");
        let line = one_line(&err);
        assert!(line.starts_with("line 2, column 8: invalid type"), "{line}");
        let err = anyhow::anyhow!("[keys]: `x` is bound to both close and quit").context("in x");
        assert_eq!(
            one_line(&err),
            "[keys]: `x` is bound to both close and quit"
        );
    }
}
