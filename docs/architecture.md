# How termos fits together

| Module | Job |
| --- | --- |
| `layout` | The split tree: where each tiled window goes, sizes, focus, swap, open and close. No I/O. |
| `workspace` | One workspace: the split tree, floating windows on top, and zoom. No I/O. |
| `pane` | One window's screen state: an `alacritty_terminal::Term` fed by the app's output. No I/O. |
| `render` | Draws panes and window frames into a ratatui buffer; ratatui sends only changed cells. |
| `color` | Maps terminal colours to the host's colour depth. |
| `config` | Reads `config.toml`: key bindings and the colour theme, with clear errors. |
| `input` | Prefix key routing and xterm key encoding for the PTY. |
| `menu` | The menu framework (filter, pick, confirm, draw, size, icons, colours) and the menus built on it: `launcher.rs`, `power.rs`, `windows.rs`. |
| `mouse` | `[mouse]`, where a click lands on a frame, drag geometry, and xterm mouse encoding for apps. No I/O. |
| `copy` | `[scrollback]`, `[clipboard]`, copy mode's keys, and copying out (wl-copy, xclip, xsel, OSC 52). |
| `gpm` | The mouse on a bare TTY: a gpm client on `/dev/gpmctl`. |
| `pty` | Spawns the app in a PTY (portable-pty), with reader and wait threads. |
| `host` | Raw mode, alternate screen, restoring the terminal on exit, signal or panic. |
| `session` | termos as the login shell or a TTY service: picks a real shell for windows, starts at home. |
| `app` | The windows and the tokio event loop: one channel, one redraw per frame at most. |

## Tests

```sh
cargo test
```

Unit tests cover the config file, the layout tree, the emulator glue, rendering, colour
mapping, key encoding and spawning a real PTY.
