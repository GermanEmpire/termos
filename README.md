# termos

A keyboard-first window manager for terminal (TUI) apps, written in Rust.
Each app runs in its own PTY and is shown in a tiled or floating window.
termos works inside a normal terminal emulator and on a bare Linux TTY.

**Status: version 0.0.4 (window controls).** termos takes over the
terminal and shows each program in its own tiled or floating window, with
its own PTY and terminal emulator, on nine workspaces. Windows can be
moved, resized and zoomed. It starts on an empty desktop with an ASCII
wallpaper and runs until you quit it. Colours
and keys come from a config file. Menus and the systemd unit come in
later versions. See [CHANGELOG.md](CHANGELOG.md).

## Build and run

```sh
cargo build --release
./target/release/termos            # starts on the empty desktop
./target/release/termos -- htop    # starts with a program in the first window
```

Press `Ctrl-a` to turn toggle mode on: from then on every key below is a
termos command, so you can press several in a row, until `Ctrl-a` or
`Esc` turns it off and keys go to your apps again. The bar along the
bottom of the screen lists these keys and shows `TOGGLE MODE` while it is
on. (With `prefix_toggles = false` in the config, `Ctrl-a` takes just one
key instead, as in tmux. See [Configuration](#configuration) to change
any key.)

| Key | Action |
| --- | --- |
| `Enter` or `c` | Open a new window (your shell) next to the focused one, in the same directory |
| `x` | Close the focused window |
| `h` `j` `k` `l` or arrows | Focus the window to the left, below, above, right |
| `o` or `Tab` | Focus the next window (`Shift-Tab`: the previous one) |
| `v` | Flip the focused window's split between side by side and stacked |
| `H` `J` `K` `L` or `Shift`-arrows | Move the focused window: swap a tiled one with its neighbour, or move a floating one |
| `r` | Resize mode: `l`/`j` (or `Right`/`Down`) wider/taller, `h`/`k` (or `Left`/`Up`) narrower/shorter, any other key ends it |
| `z` | Zoom the focused window to fill the screen, or stop |
| `f` | Float the focused window above the others, or tile it again |
| `1` to `9` | Show that workspace |
| `m`, then `1` to `9` | Send the focused window to that workspace |
| `q` | Quit termos, closing every window |
| `a` | Send `Ctrl-a` to the app |
| `Ctrl-a`, `Esc` or `t` | Leave toggle mode |

Everything else goes straight to the focused app. A new window splits the
focused one along its longer side, so opening four shells gives a 2x2-like
grid. When there is no room left for another window, termos rings the bell
instead (as it does for a move or resize that cannot happen).

Floating windows sit above the tiled ones; `h` `j` `k` `l` move the focus
within the layer that has it, and `o`/`Tab` goes through every window on
the workspace. While a window is zoomed, `o`/`Tab` flips through the
windows one at a time. A bar along the top lists workspaces 1 to 9 in
three colours: the one on screen, the ones with windows, and the empty
ones (`top_bar = false` under `[desktop]` hides it; the shortcut bar then
lists the workspaces in use on its right). Programs on other workspaces
keep running. termos keeps running when the last window closes; quit it
with `Ctrl-a q`.

## Wallpaper

The empty desktop shows a picture from a text file,
`~/.config/termos/wallpaper.txt` by default (set `wallpaper` under
`[desktop]` in the config to use another file). Any plain text works. It
is drawn centred, keeping its shape, and when the screen is smaller than
the picture it is cut evenly from both sides, so its middle stays in view.
Tabs count as spaces to the next multiple of 8, and blank lines at the top
and bottom are ignored. Without the file the desktop shows `termos`. Its
colour is `wallpaper` under `[colors]`.

Window frames use Unicode lines in a UTF-8 locale and `+-|` otherwise (for
example on a Linux console without a UTF-8 locale). Set `TERMOS_BORDERS` to
`unicode` or `ascii` to choose. Apps see `TERM=xterm-256color`
and `COLORTERM=truecolor`; termos fits colours to the host itself (16 on the
Linux console, 256 or true colour in emulators). Set `TERMOS_COLORS` to
`16`, `256` or `truecolor` to override the detection.

## Configuration

termos reads `~/.config/termos/config.toml` (or
`$XDG_CONFIG_HOME/termos/config.toml`, or the file given with
`--config FILE`). The first time termos runs it creates that file with
the defaults above, every setting commented, ready to edit. It never
replaces a file that is already there. To check your changes without
starting termos:

```sh
termos --check-config
```

Every setting is optional. A small example:

```toml
[keys]
prefix = "Ctrl-b"           # instead of Ctrl-a
send_prefix = "b"           # Ctrl-b b sends Ctrl-b to the app
new_window = ["n", "Enter"]
quit = "Q"
close = []                  # no key closes windows

[colors]
border_focused = { fg = "magenta", bold = true }
bar = { fg = "black", bg = "green" }
bar_key = "red"
```

Keys are written like `x`, `Q`, `Enter`, `Tab`, `Shift-Tab`, `Esc`,
`Space`, `Left`, `PageUp`, `F5`, with `Ctrl-`, `Alt-` or `Shift-` in
front. The commands are `new_window`, `close`, `focus_left`,
`focus_down`, `focus_up`, `focus_right`, `focus_next`, `focus_prev`,
`toggle_split`, `move_left`, `move_down`, `move_up`, `move_right`,
`resize`, `zoom`, `toggle_floating`, `send_to_workspace`,
`command_mode`, `quit` and
`send_prefix`; each takes a key or a list. `workspaces` is a list of up
to nine keys, the first for workspace 1. Resize mode uses the focus keys
for its directions.

Colour entries are `border`, `border_focused`, `title`, `title_focused`,
`badge`, `bar`, `bar_key`, `bar_armed`, `top_bar`, `workspace_empty`,
`workspace_occupied`, `workspace_active`
and `wallpaper`. Each is a colour for the text,
or a table with `fg`, `bg`, `bold` and `reverse`. Colours are names
(`black` ... `white`, `light-red`, `dark-gray`, `default`), palette
numbers 0-255, or `#rrggbb`; termos fits them to the terminal, so a bare
Linux console gets the nearest of its 16 colours.
[config.example.toml](config.example.toml) lists every setting with its
default.

A mistake in the file stops termos before it takes over the screen, and
says where:

```
termos: in the config file /home/you/.config/termos/config.toml: TOML parse error at line 3, column 8
  |
3 | quit = "Hyper-q"
  |        ^^^^^^^^^
unknown modifier `hyper` in `Hyper-q` (use Ctrl, Alt or Shift)
```

## How it fits together

| Module | Job |
| --- | --- |
| `layout` | The split tree: where each tiled window goes, sizes, focus, swap, open and close. No I/O. |
| `workspace` | One workspace: the split tree, floating windows on top, and zoom. No I/O. |
| `pane` | One window's screen state: an `alacritty_terminal::Term` fed by the app's output. No I/O. |
| `render` | Draws panes and window frames into a ratatui buffer; ratatui sends only changed cells. |
| `color` | Maps terminal colours to the host's colour depth. |
| `config` | Reads `config.toml`: key bindings and the colour theme, with clear errors. |
| `input` | Prefix key routing and xterm key encoding for the PTY. |
| `pty` | Spawns the app in a PTY (portable-pty), with reader and wait threads. |
| `host` | Raw mode, alternate screen, restoring the terminal on exit, signal or panic. |
| `app` | The windows and the tokio event loop: one channel, one redraw per frame at most. |

## Tests

```sh
cargo test
```

Unit tests cover the config file, the layout tree, the emulator glue, rendering, colour
mapping, key encoding and spawning a real PTY.
