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
| `q` | Close the focused window |
| `h` `j` `k` `l` or arrows | Focus the window to the left, below, above, right |
| `o` or `Tab` | Focus the next window (`Shift-Tab`: the previous one) |
| `v` | Flip the focused window's split between side by side and stacked |
| `H` `J` `K` `L` or `Shift`-arrows | Move the focused window: swap a tiled one with its neighbour, or move a floating one |
| `r` | Resize mode: `l`/`j` (or `Right`/`Down`) wider/taller, `h`/`k` (or `Left`/`Up`) narrower/shorter, any other key ends it |
| `z` | Zoom the focused window to fill the screen, or stop |
| `f` | Float the focused window above the others, or tile it again |
| `1` to `9` | Show that workspace |
| `m`, then `1` to `9` | Send the focused window to that workspace |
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

The mouse can do most of this too: click to focus, drag frames to move
and resize, drag a title onto another window to swap. See
[Mouse](configuration.md#mouse).

`Ctrl-a ?` shows every key from your own config. Key names and the command names to rebind them are in [Configuration](configuration.md#the-config-file).
