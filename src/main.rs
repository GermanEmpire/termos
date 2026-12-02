//! termos: a keyboard-first window manager for terminal apps.
//!
//! Version 0.0.2: tiling. termos takes over the terminal it runs in and
//! shows each program in its own tiled window, each with its own PTY and
//! terminal emulator (alacritty_terminal), until the last window closes.

mod app;
mod color;
mod host;
mod input;
mod layout;
mod pane;
mod pty;
mod render;

const USAGE: &str = "\
termos - a window manager for terminal apps

Usage: termos [OPTIONS] [--] [COMMAND [ARGS...]]

Runs COMMAND (default: $SHELL) in the first window. New windows run
$SHELL. termos exits when the last window closes.

Keys (press Ctrl-a, then the key):
  Enter, c        open a new window next to the focused one
  x               close the focused window
  h j k l         focus the window left, down, up, right (arrows too)
  o, Tab          focus the next window (Shift-Tab: previous)
  v               flip the focused split: side by side or stacked
  q               quit termos, closing every window
  Ctrl-a, a       send Ctrl-a to the app

Options:
  -h, --help      print this help
  -V, --version   print the version

Environment:
  TERMOS_COLORS   force the host colour depth: 16, 256 or truecolor
  TERMOS_BORDERS  force window frames: unicode or ascii
";

fn main() {
    let mut args = std::env::args().skip(1).peekable();
    let mut argv = Vec::new();
    while let Some(arg) = args.next() {
        match arg.as_str() {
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
    let result = runtime.block_on(app::run(argv));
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
