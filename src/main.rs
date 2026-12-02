//! termos: a keyboard-first window manager for terminal apps.
//!
//! Phase 0: one window. termos takes over the terminal it runs in, starts
//! one program in a PTY (your shell by default) and draws it through its own
//! terminal emulator (alacritty_terminal), until that program exits.

mod app;
mod color;
mod host;
mod input;
mod pane;
mod pty;
mod render;

const USAGE: &str = "\
termos - a window manager for terminal apps

Usage: termos [OPTIONS] [--] [COMMAND [ARGS...]]

Runs COMMAND (default: $SHELL) in a window. termos exits when it does.

Keys:
  Ctrl-a q        quit termos
  Ctrl-a Ctrl-a   send Ctrl-a to the app (also Ctrl-a a)

Options:
  -h, --help      print this help
  -V, --version   print the version

Environment:
  TERMOS_COLORS   force the host colour depth: 16, 256 or truecolor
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
