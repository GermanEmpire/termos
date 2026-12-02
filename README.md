# termos

A keyboard-first window manager for terminal (TUI) apps, written in Rust.
Each app runs in its own PTY and is shown in a tiled or floating window.
termos works inside a normal terminal emulator and on a bare Linux TTY.

**Status: version 0.0.2 (tiling).** termos takes over the terminal and
shows each program in its own tiled window, with its own PTY and terminal
emulator. It exits when the last window closes. Window controls (move,
resize, zoom, floating, workspaces), config, menus and the systemd unit
come in later versions. See [CHANGELOG.md](CHANGELOG.md).

## Build and run

```sh
cargo build --release
./target/release/termos            # runs $SHELL
./target/release/termos -- htop    # runs a given program in the first window
```

Press `Ctrl-a`, then a key. The bar along the bottom of the screen lists
these keys, and lights up (as does the focused window's title bar) while
`Ctrl-a` waits for its key. Any other key, such as `Esc`, cancels.

| Key | Action |
| --- | --- |
| `Enter` or `c` | Open a new window (your shell) next to the focused one, in the same directory |
| `x` | Close the focused window |
| `h` `j` `k` `l` or arrows | Focus the window to the left, below, above, right |
| `o` or `Tab` | Focus the next window (`Shift-Tab`: the previous one) |
| `v` | Flip the focused window's split between side by side and stacked |
| `q` | Quit termos, closing every window |
| `Ctrl-a` or `a` | Send `Ctrl-a` to the app |

Everything else goes straight to the focused app. A new window splits the
focused one along its longer side, so opening four shells gives a 2x2-like
grid. When there is no room left for another window, termos rings the bell
instead.

Window frames use Unicode lines in a UTF-8 locale and `+-|` otherwise (for
example on a Linux console without a UTF-8 locale). Set `TERMOS_BORDERS` to
`unicode` or `ascii` to choose. Apps see `TERM=xterm-256color`
and `COLORTERM=truecolor`; termos fits colours to the host itself (16 on the
Linux console, 256 or true colour in emulators). Set `TERMOS_COLORS` to
`16`, `256` or `truecolor` to override the detection.

## How it fits together

| Module | Job |
| --- | --- |
| `layout` | The split tree: where each window goes, focus, open and close. No I/O. |
| `pane` | One window's screen state: an `alacritty_terminal::Term` fed by the app's output. No I/O. |
| `render` | Draws panes and window frames into a ratatui buffer; ratatui sends only changed cells. |
| `color` | Maps terminal colours to the host's colour depth. |
| `input` | Prefix key routing and xterm key encoding for the PTY. |
| `pty` | Spawns the app in a PTY (portable-pty), with reader and wait threads. |
| `host` | Raw mode, alternate screen, restoring the terminal on exit, signal or panic. |
| `app` | The windows and the tokio event loop: one channel, one redraw per frame at most. |

## Tests

```sh
cargo test
```

Unit tests cover the layout tree, the emulator glue, rendering, colour
mapping, key encoding and spawning a real PTY.
