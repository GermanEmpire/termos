# termos

A keyboard-first window manager for terminal (TUI) apps, written in Rust.
Each app runs in its own PTY and is shown in a tiled or floating window.
termos works inside a normal terminal emulator and on a bare Linux TTY.

**Status: 0.2.0-beta.1, the first public beta.** termos takes over the
terminal and shows each program in its own tiled or floating window, with
its own PTY and terminal emulator, on nine workspaces. Windows can be
moved, resized, zoomed and floated. Menus launch apps, jump between
windows, list every key and log out, reboot or shut down. A top bar shows
the workspaces, the clock and CPU, RAM, storage, network, battery and
volume. Keys, colours (nine built-in schemes), the bar and the menus come
from a config file that reloads while termos runs. termos can start at
boot on a TTY, after the normal login prompt or logged in already (see
[Starting termos at login](#starting-termos-at-login)). See
[CHANGELOG.md](CHANGELOG.md).

## Install

Download the latest release from the
[releases page](https://github.com/GermanEmpire/termos/releases):

- **Ubuntu or Debian (amd64):** `termos_<version>_amd64.deb`, then
  `sudo apt install ./termos_<version>_amd64.deb`. It holds `termos`,
  `termos-service`, the systemd unit and the login hook.
- **Any x86_64 Linux:** `termos-<version>-x86_64-linux-musl.tar.gz`, a
  static binary that needs no libraries. Unpack it and run `./termos`, or
  install it with the files beside it (see
  [Install](#install-1) under Starting termos at login).

Or build it from source with a current stable Rust from
[rustup](https://rustup.rs) (the `cargo` from apt on Ubuntu is too old),
as below.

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
| `Space` or `d` | Open the app launcher (see [Menus](#menus)) |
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

The bar along the top is built from modules: `workspaces` (1 to 9 in
three colours: the one on screen, the ones with windows, the empty
ones), `mode` (`TOGGLE MODE`, `RESIZE`, `SEND TO` or `Ctrl-a ...` while
termos takes your keys), `clock`, `cpu`, `ram`, `storage`, `network`,
`battery` and `volume`. `[bar]` lists them on the `left`, `center` and `right`; each
side shows its modules left to right in the order written, and a module
in no list is off:

```toml
[bar]
left = ["workspaces", "mode"]
center = []
right = ["ram", "cpu", "clock"]
```

Each module has its own table for its options, such as
`[bar.clock] format = "%H:%M:%S"` (strftime style),
`[bar.ram] format = "RAM {percent}%"`, `[bar.storage] path = "/home"` or
`[bar.network] interface = "wlan0"`; CPU, RAM, storage and battery turn
the `bar_warning` colour past their `warn` level, and the network module
says `NET offline` without a connection. They read `/proc`, `/sys` and
the file system every `interval` seconds (2 by default).

The `volume` module shows the default output's volume (`VOL 40%`), or
`VOL muted` in the `volume_muted` colour. It asks `wpctl` (PipeWire, as
on Ubuntu), `pactl` (PulseAudio) or `amixer` (ALSA), whichever works,
and is left off the bar when none does. This works on a bare TTY too:
PipeWire starts as a user service when you log in. `Ctrl-a +` (or `=`)
and `Ctrl-a -` turn it up and down by `[bar.volume] step` (5%) up to
`max` (100%), and `Ctrl-a M` mutes or unmutes; in toggle mode you can
press them in a row. `show = false`
hides the bar; the shortcut bar then lists the workspaces in use on its
right. Every module and option is in
[config.example.toml](config.example.toml). `bottom_bar = false` hides the shortcut bar completely and
gives its line to the windows; it only comes back to show a config error
until the next key. Programs on other workspaces
keep running. termos keeps running when the last window closes; quit it
with `Ctrl-a Q`.

## Menus

termos has four menus, all with the same keys and look: the app
launcher (`Ctrl-a Space`), the windows menu (`Ctrl-a w`), the power
menu (`Ctrl-a p`) and the help menu (`Ctrl-a ?`). Each has its own key,
and its own table in the config with `width`, `height`, `icons` and
`colors` (see below; `[help]` takes no `icons`).

**Help menu:** every key binding from your config, one command per line
with its keys on the right, starting with the prefix. Type part of what a
command does, or a key, to find it. Enter or Esc closes it.

**Windows menu:** lists every window on every workspace with its
workspace number. Type part of a title and press Enter to switch to that
workspace and focus the window. The focused window is picked to start
with.

**Power menu:** Log out (quits termos), Suspend, Reboot and Shut down
(through `systemctl`). Log out, Reboot and Shut down ask first: the menu
shows `Reboot? y = yes, any other key = no`, and only `y` goes ahead. The
items come from `[power] items`, so you can change them or add your own:

```toml
[power]
items = [
  { name = "Log out", action = "quit", confirm = true },
  { name = "Lock", command = "vlock", action = "window" },
  { name = "Reboot", command = "sudo reboot", confirm = true },
]
```

`action` is `"run"` (the default: run `command` in the background),
`"window"` (run it in a new window) or `"quit"`. Items whose program is
not installed are left out (`hide_missing`). There is no lock by default,
because locking a whole console needs a program such as `vlock` or
`physlock` and the right permissions; add the one you use as above.

Each menu can have its own colours, which replace the colour scheme's
`menu*` colours for that menu only:

```toml
[power]
colors = { border = "red", selected = { fg = "white", bg = "red", bold = true } }
```

The keys are `text`, `border`, `title`, `selected`, `detail`, `error` and
`icon`.

### App launcher

`Ctrl-a Space` (or `Ctrl-a d`) opens the app launcher, a menu in the
middle of the screen. Type to filter it, pick with `Up`/`Down` (also
`Tab`, `Ctrl-n`/`Ctrl-p`, `PageUp`/`PageDown`, `Home`/`End`), and press
`Enter` to open the app in a new window next to the focused one. `Esc`
(or `Ctrl-a`) closes the menu. `Backspace` deletes a letter, `Ctrl-w` a
word and `Ctrl-u` the whole filter. After an app opens, toggle mode is
off, so you can type into it straight away.

The menu lists the apps under `[launcher]` in the config, leaving out
those that are not installed. The default list has about 40 common
terminal apps (htop, btop, ncdu, lazygit, tig, yazi, ranger, nnn, vim,
Neovim, Helix, w3m, Lynx, newsboat, NeoMutt, WeeChat, cmus, ncmpcpp,
pulsemixer, nmtui, calcurse and more), so it shows what you have. While you type it also lists every program
on `$PATH`, and its last line runs exactly what you typed (`run: htop -d
10`). A program that does not exist shows an error in the menu instead.
Add your own apps like this (setting `apps` replaces the default list):

```toml
[launcher]
apps = [
  { name = "Shell", command = "" },             # "" is your shell
  { name = "htop", command = "htop -d 10", description = "processes" },
  { name = "Notes", command = ["nano", "/home/you/notes.txt"], float = true },
]
```

The menu's size is `width` and `height` under `[launcher]`: a number of
cells (frame included) such as `60`, a share of the screen such as
`"50%"`, or `"auto"` (the default) to fit the apps. Every menu takes
these two settings in its own table.

Apps can have icons: put any ASCII art in
`~/.config/termos/icons/<app>.txt` and it shows beside the list while that
app is picked. The file is named after the app (`htop.txt`,
`Midnight Commander.txt`), the name in lower case with dashes
(`midnight-commander.txt`), or the program (`mc.txt`). Programs found on
`$PATH` get their icon by program name too. Icons bigger than the space
are cut evenly from the sides, control characters are dropped so an icon
can't mess up the screen, and an app without an icon just shows an empty
panel. `icons = "other/dir"` under `[launcher]` uses another directory,
and `icons = ""` turns them off.

## Wallpaper

The empty desktop shows a picture from a text file,
`~/.config/termos/wallpaper.txt` by default (set `wallpaper` under
`[desktop]` in the config to use another file). Any plain text works. It
is drawn centred, keeping its shape, and when the screen is smaller than
the picture it is cut evenly from both sides, so its middle stays in view.
Tabs count as spaces to the next multiple of 8, and blank lines at the top
and bottom are ignored. Without the file the desktop shows the built-in
termos logo with the version under it; on a screen too small for the whole
logo (about 115 columns by 15 rows) it shows a plain `termos` and the
version instead. Its colour is `wallpaper` under `[colors]`.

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
scheme = "black-white"      # no colours, see Colour schemes below
border_focused = { bold = true, reverse = true }
```

Keys are written like `x`, `Q`, `Enter`, `Tab`, `Shift-Tab`, `Esc`,
`Space`, `Left`, `PageUp`, `F5`, with `Ctrl-`, `Alt-` or `Shift-` in
front. The commands are `new_window`, `close`, `focus_left`,
`focus_down`, `focus_up`, `focus_right`, `focus_next`, `focus_prev`,
`toggle_split`, `move_left`, `move_down`, `move_up`, `move_right`,
`resize`, `zoom`, `toggle_floating`, `send_to_workspace`,
`command_mode`, `launcher`, `power`, `windows`, `help`, `redraw`,
`reload_config`, `volume_up`, `volume_down`, `volume_mute`, `quit` and
`send_prefix`; each takes a key or a list. `workspaces` is a list of up
to nine keys, the first for workspace 1. Resize mode uses the focus keys
for its directions.

### Colour schemes

The colours of termos's own chrome come from a colour scheme: a file in
`~/.config/termos/colors/`, picked by name under `[colors]`:

```toml
[colors]
scheme = "black-white"      # colors/black-white.toml
```

termos writes its schemes there the first time it runs (or when the
`colors/` directory is missing), and never replaces them:

- `default`: cyan and yellow on blue bars.
- `black-white`: no colour at all. Only the terminal's own text colour,
  black, white, grey, bold and reverse video, so it looks the same on a
  bare Linux console, a monochrome screen and light or dark terminal
  themes. The focused window's title, the workspace on screen and the
  picked menu line are in reverse video; workspaces with windows are
  bold, empty ones grey.
- `purple`: violet bars, pink-violet focus and gold highlights.
- `green`: green bars with black text, bright green focus and lime
  highlights.
- `blue`: deep blue bars, sky-blue focus and aqua highlights.
- `red`: dark red bars, bright red focus and amber highlights.
- `orange`: rust bars, orange focus and sky-blue highlights.
- `yellow`: gold bars with dark text, yellow focus and rust highlights.
- `cyan`: teal bars, aqua focus and pink highlights.

The colour schemes are written in `#rrggbb`. On a bare Linux console
(16 colours) termos uses the nearest of those, picked so each scheme
keeps its hue there; `orange` turns into red bars with yellow focus,
since the console has no orange.

To make your own, copy one to `colors/<name>.toml`, change it, and set
`scheme = "<name>"`. Switching is one line, so you can keep as many as
you like. A scheme file only needs the entries it changes; the rest come
from `default`. When there is no file of that name, termos uses its own
copy of the scheme of that name, so `scheme = "purple"` works even
when `colors/` was written by an older termos and has no purple.toml.
Entries under `[colors]` in
config.toml win over the scheme, for a quick change on top of it. (A
config.toml from before 0.0.9 lists every colour under `[colors]`, so
it overrides any scheme: delete those lines to use one.)

Colour entries are `border`, `border_focused`, `title`, `title_focused`,
`badge`, `bar`, `bar_key`, `bar_armed`, `top_bar`, `workspace_empty`,
`workspace_occupied`, `workspace_active`, `mode`, `clock`, `cpu`, `ram`,
`storage`, `network`, `battery`, `volume`, `volume_muted`, `bar_warning`, `wallpaper`, and for menus
`menu`, `menu_border`, `menu_title`, `menu_selected`, `menu_detail`,
`menu_error` and `menu_icon`. Each is a colour for the text,
or a table with `fg`, `bg`, `bold` and `reverse`. Colours are names
(`black` ... `white`, `light-red`, `dark-gray`, `default`), palette
numbers 0-255, or `#rrggbb`; termos fits them to the terminal, so a bare
Linux console gets the nearest of its 16 colours.
[colors/default.toml](colors/default.toml) describes each entry.
[config.example.toml](config.example.toml) lists every setting with its
default.

`Ctrl-a R` (`reload_config`) reads the file again while termos runs,
with its colour scheme and wallpaper, and applies it without closing a
window: keys, colours, bars and their modules, menus, launcher apps and icons all
change at once, and the bar says `config reloaded` for a moment. Only
`[session] shell` waits for a restart. A mistake in the file at that
point shows on the shortcut bar with its line, and the settings in force
stay as they were.

A mistake in the file at startup stops termos before it takes over the
screen, and says where:

```
termos: in the config file /home/you/.config/termos/config.toml: TOML parse error at line 3, column 8
  |
3 | quit = "Hyper-q"
  |        ^^^^^^^^^
unknown modifier `hyper` in `Hyper-q` (use Ctrl, Alt or Shift)
```

`[session]` has one setting, `shell`: the shell new windows run, such as
`"/usr/bin/zsh"`. Left empty it is your `$SHELL`, except when `$SHELL` is
termos itself (termos as your login shell); then windows run `/bin/bash`,
or `/bin/sh` where there is no bash.

## Starting termos at login

There are three ways to have termos start when you log in on a TTY. The
systemd service is the one to use; the other two need no root.

### Install

On Ubuntu or Debian, build and install the package (it holds `termos`,
`termos-service`, the systemd unit and the login hook
`/etc/profile.d/termos.sh`):

```sh
cargo install cargo-deb      # once
cargo deb
sudo apt install ./target/debian/termos_*_amd64.deb
```

Elsewhere, copy the files by hand:

```sh
cargo build --release
sudo install -m755 target/release/termos packaging/termos-service /usr/bin/
sudo install -m644 packaging/systemd/termos@.service /usr/lib/systemd/system/
sudo install -m644 packaging/profile.d/termos.sh /etc/profile.d/
sudo systemctl daemon-reload
```

### 1. On a TTY at boot, logged in or after the login prompt (recommended)

`termos-service` sets a TTY up one of two ways:

| | Command | On that TTY |
| --- | --- | --- |
| Normal login (default) | `sudo termos-service enable tty3` | the usual login prompt; whoever logs in gets termos |
| Logged in | `sudo termos-service enable tty3 --autologin YOUR_USER` | termos, already logged in as you, no password |

Running `enable` again with the other form switches the TTY over.
`termos-service status` lists the TTYs and how each is set up, and
`sudo termos-service disable tty3` gives the TTY back to the plain login
prompt.

**Normal login** keeps the system's own login prompt, so it asks for your
user name and password as always. When you log in there, the hook
`/etc/profile.d/termos.sh` starts termos; quitting termos logs you out and
the login prompt comes back. It only acts on the TTYs listed in
`/etc/termos/login-ttys`, so other TTYs, SSH logins and your desktop are
untouched, and root gets a normal shell there (a way in if termos ever
breaks). It works for bash and sh login shells; other shells read
`/etc/profile` only if their own profile includes it.

**Logged in:** `termos@ttyN.service` runs termos on that TTY instead of the login
prompt, as your user, in a normal login session (PAM and logind, so
`systemctl suspend`, sound and USB drives work as at any login). It
never runs as root. To set it up:

```sh
sudo termos-service enable tty3 --autologin YOUR_USER
```

From the next boot, `Ctrl-Alt-F3` shows termos, already logged in.
Add `--now` to start it right away (from a different TTY or a terminal
window), and `--switch` to show that TTY as soon as termos starts, so the
machine boots straight into it. `termos-service status` lists the TTYs
set up this way, and `sudo termos-service disable tty3` gives the TTY back
to the login prompt.

Which TTY: on Ubuntu with a desktop, the login screen and your desktop
use tty1 and tty2, so take tty3 or higher. On a machine without a desktop,
tty1 is the one it boots to, so `sudo termos-service enable tty1 --autologin YOUR_USER`
boots straight into termos.

What happens when:

- **You quit termos** (`Ctrl-a Q`, or Log out in the power menu): the TTY
  shows the normal login prompt until the next boot.
- **Shutdown, reboot, or `systemctl stop`:** termos closes every window
  (the programs get a hang-up, as when a terminal closes) and puts the
  console back.
- **termos crashes:** systemd starts it again. After 3 crashes in a
  minute it stops trying and the login prompt comes back, so you are
  never locked out.
- **The config file has a mistake:** termos starts anyway, with the
  defaults, and shows the error on the bottom bar. `termos --check-config`
  shows the whole message. Error messages from termos go to the journal:
  `journalctl -u termos@tty3`.

`termos-service enable` only writes the user into a small drop-in file,
`/etc/systemd/system/termos@tty3.service.d/user.conf`. To do the same by
hand:

```sh
sudo systemctl edit termos@tty3     # add the two lines: [Service] and User=YOUR_USER
sudo systemctl enable --now termos@tty3
```

### 2. As your login shell

Log in on any TTY and termos starts instead of bash:

```sh
chsh -s /usr/bin/termos
```

The package adds termos to `/etc/shells` (which `chsh` requires); after a
manual install run `sudo add-shell /usr/bin/termos` first. Windows still
run a real shell: `/bin/bash`, or the one set in `[session] shell`.
Quitting termos logs you out. This changes the shell for SSH logins too;
if you do not want that, use way 3.

### 3. From your shell profile

Keep bash as your shell and start termos from `~/.bash_profile` (or
`~/.profile`) when you log in on a chosen TTY:

```sh
if [ -z "$TERMOS" ] && [ "$(tty)" = /dev/tty3 ]; then
    exec termos --session
fi
```

`$TERMOS` is set inside termos windows, so a login shell in a window does
not start termos again. Drop the `exec` to come back to bash when you
quit termos.

`--session` (also on whenever termos is started as a login shell) means a
broken config file shows an error instead of stopping termos, and termos
opens windows in your home directory.

### Moving between TTYs

`Ctrl-Alt-F1` to `F12` switch TTYs as always: the kernel handles them
before termos sees them. Programs in termos keep running while you are
away. If anything (such as a kernel message) draws over termos, `Ctrl-a`
then `Ctrl-l` draws the screen again.

After a suspend, termos draws the whole screen again by itself as the
machine wakes, and again 2, 5 and 10 seconds later, wiping the messages
the kernel and systemd print on the console while going to sleep and
waking up.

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
| `menu` | The menu framework (filter, pick, confirm, draw, size, icons, colours) and the menus built on it: `launcher.rs`, `power.rs`, `windows.rs`. |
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
