# Keys

Press `Ctrl-a` to turn toggle mode on: from then on every key below is a
termos command, so you can press several in a row, until `Ctrl-a` or
`Esc` turns it off and keys go to your apps again. The bar along the
bottom of the screen lists these keys and shows `TOGGLE MODE` while it is
on. (With `prefix_toggles = false` in the config, `Ctrl-a` takes just one
key instead, as in tmux. See [Configuration](configuration.md) to change
any key.)

| Key | Action |
| --- | --- |
| `Enter` or `c` | Open a new window (your shell) next to the focused one, in the same directory |
| `Space` or `d` | Open the app launcher (see [Menus](configuration.md#menus)) |
| `w` | Open the windows menu: jump to any window on any workspace |
| `p` | Open the power menu: log out, suspend, reboot, shut down |
| `?` | Open the help menu: every key binding and what it does |
| `s` | Open the settings menu: colour scheme, bars, layout, mouse, idle times and more, saved to the config file |
| `q` | Close the focused window |
| `h` `j` `k` `l` or arrows | Focus the window to the left, below, above, right |
| `o` or `Tab` | Focus the next window (`Shift-Tab`: the previous one) |
| `v` | Flip the focused window's split between side by side and stacked (master layout: turn the master area to the next side) |
| `e` / `E` | Next / previous layout on this workspace: split, master, grid, monocle |
| `.` / `,` | One window more / fewer in the master area (master layout) |
| `H` `J` `K` `L` or `Shift`-arrows | Move the focused window: swap a tiled one with its neighbour, or move a floating one |
| `r` | Resize mode: `l`/`j` (or `Right`/`Down`) wider/taller, `h`/`k` (or `Left`/`Up`) narrower/shorter, any other key ends it |
| `z` | Zoom the focused window to fill the screen, or stop |
| `f` | Float the focused window above the others, or tile it again |
| `1` to `9` | Show that workspace |
| `m`, then `1` to `9` | Send the focused window to that workspace |
| `[` or `PageUp` | Copy mode: scroll back and copy with the keyboard (below) |
| `]` | Paste the clipboard into the focused window |
| `+` (or `=`) / `-` / `M` | Sound volume up / down / mute |
| `>` / `<` | Screen brighter / darker (laptop brightness keys work too on a bare TTY, see [Configuration](configuration.md#the-top-bar)) |
| `Ctrl-l` | Draw the whole screen again (when kernel messages wrote over it on the console) |
| `Q` (`Shift-q`) | Quit termos, closing every window |
| `a` | Send `Ctrl-a` to the app |
| `Ctrl-a`, `Esc` or `t` | Leave toggle mode |

Everything else goes straight to the focused app. A new window splits the
focused one along its longer side, so opening four shells gives a 2x2-like
grid. When there is no room left for another window, termos rings the bell
instead (as it does for a move or resize that cannot happen).

Floating windows sit above the tiled ones; `h` `j` `k` `l` move the focus
within the layer that has it, and `o`/`Tab` goes through every window on
the workspace. While a window is zoomed, `o`/`Tab` flips through the
windows one at a time.

## Layouts

Each workspace has its own layout, shown by the `layout` module on the
top bar (click it, or turn the wheel on it, to change it):

- **split** (the default): every new window splits the focused one, as
  in i3. `v` flips a split, resize mode and the mouse move any edge.
- **master**: the first window is big on the left (55%), the others are
  stacked beside it, as in dwm. Resize mode (`r`, then `h`/`l`) or
  dragging the edge between them changes the master's share; `.` and `,`
  put more or fewer windows in the master area; `v` moves it to the top,
  right or bottom. Move a window into the master area with `H J K L`.
- **grid**: equal rows and columns, as square as the screen allows.
- **monocle**: the focused window fills the screen; `h j k l` and
  `H J K L` page through the windows, and the bar shows which one of how
  many is on screen.

Going back to split finds the split tree as you left it. The layout each
workspace starts with, the order `e` goes through, and the master's
share, count and side are in [`[layout]`](configuration.md#layouts).

The mouse can do most of this too: click to focus, drag frames to move
and resize, drag a title onto another window to swap. See
[Mouse](configuration.md#mouse).

`Ctrl-a ?` shows every key from your own config. Key names and the command names to rebind them are in [Configuration](configuration.md#the-config-file).

## Copy mode

`Ctrl-a [` puts the focused window in copy mode: a cursor moves through
its history, and keys no longer reach the app (which keeps running).

| Key | Action |
| --- | --- |
| `h` `j` `k` `l` or arrows | Move the cursor |
| `w` `b` `e` | Next word, previous word, end of word (`W` `B` `E`: words split by spaces only) |
| `0` / `Home`, `^`, `$` / `End` | Start of the line, first character, end of the line |
| `H` `M` `L` | Top, middle, bottom of the window |
| `{` `}`, `%` | Previous / next paragraph, the matching bracket |
| `g`, `G` | The oldest line of the history, the last line |
| `Ctrl-u` `Ctrl-d` | Half a page up, down |
| `Ctrl-b` `Ctrl-f`, `PageUp` `PageDown` | A page up, down |
| `Ctrl-y` `Ctrl-e` | One line up, down |
| `v` or `Space` | Start (or stop) selecting |
| `V` | Select whole lines |
| `Ctrl-v` | Select a block |
| `y` or `Enter` | Copy the selection (the cursor's line when nothing is selected) and leave |
| `/`, `?` | Search down, up (type, then `Enter`; lower case ignores case, it is a regex) |
| `n`, `N` | Next match, the other way |
| `Esc` | Drop the selection, or leave copy mode |
| `q` or `Ctrl-c` | Leave copy mode |

The mouse works in copy mode too: the wheel scrolls, a click moves the
cursor, a drag selects. Outside copy mode `Shift-PageUp` and
`Shift-PageDown` scroll the history without the prefix. See
[Scrollback and copy/paste](configuration.md#scrollback-and-copypaste)
for where copied text goes.
