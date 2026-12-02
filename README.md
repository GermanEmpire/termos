# termos

A keyboard-first window manager for terminal (TUI) apps, written in Rust.
Each app runs in its own PTY and is shown in a tiled or floating window.
termos works inside a normal terminal emulator and on a bare Linux TTY.

**Status: phase 0 (one window).** termos takes over the terminal, runs one
program in a PTY through its own terminal emulator, and exits when that
program does. Tiling, window controls, config, menus and the systemd unit
come in phases 1 to 5 of the design doc.

## Build and run

```sh
cargo build --release
./target/release/termos            # runs $SHELL
./target/release/termos -- htop    # runs a given program
```

| Key | Action |
| --- | --- |
| `Ctrl-a q` | Quit termos |
| `Ctrl-a Ctrl-a` (or `Ctrl-a a`) | Send `Ctrl-a` to the app |

Everything else goes straight to the app. Apps see `TERM=xterm-256color`
and `COLORTERM=truecolor`; termos fits colours to the host itself (16 on the
Linux console, 256 or true colour in emulators). Set `TERMOS_COLORS` to
`16`, `256` or `truecolor` to override the detection.

## How it fits together

| Module | Job |
| --- | --- |
| `pane` | One window's screen state: an `alacritty_terminal::Term` fed by the app's output. No I/O. |
| `render` | Draws a pane into a ratatui buffer; ratatui sends only changed cells. |
| `color` | Maps terminal colours to the host's colour depth. |
| `input` | Prefix key routing and xterm key encoding for the PTY. |
| `pty` | Spawns the app in a PTY (portable-pty), with reader and wait threads. |
| `host` | Raw mode, alternate screen, restoring the terminal on exit, signal or panic. |
| `app` | The tokio event loop: one channel, one redraw per frame at most. |

## Tests

```sh
cargo test
```

Unit tests cover the emulator glue, rendering, colour mapping, key encoding
and spawning a real PTY.
