# Configuring termos

Everything here is optional: termos works out of the box. [config.example.toml](../config.example.toml) lists every setting with its default.

- [The config file](#the-config-file)
- [Colour schemes](#colour-schemes)
- [The top bar](#the-top-bar)
- [Menus](#menus)
- [Wallpaper and display](#wallpaper-and-display)
- [Mouse](#mouse)
- [Console font (bare TTY)](#console-font-bare-tty)

## The config file

termos reads `~/.config/termos/config.toml` (or
`$XDG_CONFIG_HOME/termos/config.toml`, or the file given with
`--config FILE`). The first time termos runs it creates that file with
the defaults, every setting commented, ready to edit. It never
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
scheme = "gray"             # no bright colours, see Colour schemes below
border_focused = { bold = true, reverse = true }
```

Keys are written like `x`, `Q`, `Enter`, `Tab`, `Shift-Tab`, `Esc`,
`Space`, `Left`, `PageUp`, `F5`, with `Ctrl-`, `Alt-` or `Shift-` in
front. The commands are `new_window`, `close`, `focus_left`,
`focus_down`, `focus_up`, `focus_right`, `focus_next`, `focus_prev`,
`toggle_split`, `move_left`, `move_down`, `move_up`, `move_right`,
`resize`, `zoom`, `toggle_floating`, `send_to_workspace`,
`command_mode`, `launcher`, `power`, `windows`, `help`, `settings`, `copy_mode`,
`paste`, `redraw`,
`reload_config`, `volume_up`, `volume_down`, `volume_mute`,
`brightness_up`, `brightness_down`, `quit` and
`send_prefix`; each takes a key or a list. `workspaces` is a list of up
to nine keys, the first for workspace 1. Resize mode uses the focus keys
for its directions.

**Custom shortcuts** open an app or run a command on a key of your own
(after the prefix), under `[keys]`:

```toml
[keys]
custom = [
  { key = "b", command = "btop" },                          # a new window
  { key = "n", command = "nmtui", action = "float" },       # a floating window
  { key = "Alt-l", command = "loginctl lock-session", action = "run", name = "lock" },  # no window
]
```

`action` is `window` (the default), `float` or `run`; `name` is what the
help menu calls it. The settings menu's Shortcuts page adds and changes
them too.

## Colour schemes

The colours of termos's own chrome come from a colour scheme: a file in
`~/.config/termos/colors/`, picked by name under `[colors]`:

```toml
[colors]
scheme = "magenta"          # colors/magenta.toml
```

termos writes its schemes there the first time it runs (or when the
`colors/` directory is missing), and never replaces them:

- `blue` (the default), `magenta`, `gray`: one design in three colours.
  A dark screen with plain grey bars; the colour is on the focused
  frame, the workspaces, the mode indicator and menu and popup titles.
- `onedark`: blue highlights, and on a bare console all 16 colours
  set to the One Dark palette.
- `nord`: frost (light cyan) highlights, and on a bare console all 16
  colours set to the Nord palette.
- `gruvbox` (dark, yellow highlights), `dracula` (purple), `catppuccin`
  (Mocha, pink) and `tokyonight` (purple): the same, with those themes'
  palettes.
- `classic`: cyan and yellow on blue bars, the default before 0.3.3.

The schemes before 0.3.3 (`default`, `black-white`, `purple`, `orange`,
and the old `red`, `green`, `blue`, `yellow`, `cyan`) are gone. termos
moves its copies of them from `colors/` to `colors/old/` (also ones you
changed in the settings menu), so you can still copy one back. A config
that names `default` gets `blue`, `purple` gets `magenta`, `orange` gets
`blue`, and `black-white` gets `classic`. The `red`, `green` and
`yellow` schemes of 0.3.3 to 0.3.4 went in 0.3.5 the same way and give
`blue`; `cyan` gives `nord`.

To make your own, copy one to `colors/<name>.toml`, change it, and set
`scheme = "<name>"`. Switching is one line, so you can keep as many as
you like. A scheme file only needs the entries it changes; the rest come
from `classic`. When there is no file of that name, termos uses its own
copy of the scheme of that name, so `scheme = "magenta"` works even
when `colors/` was written by an older termos and has no magenta.toml.
Entries under `[colors]` in
config.toml win over the scheme, for a quick change on top of it. (A
config.toml from before 0.0.9 lists every colour under `[colors]`, so
it overrides any scheme: delete those lines to use one.)

Colour entries are `border`, `border_focused`, `title`, `title_focused`,
`badge`, `bar`, `bar_key`, `bar_armed`, `top_bar`, `workspace_empty`,
`workspace_occupied`, `workspace_active`, `mode`, `clock`, `cpu`, `temp`, `ram`,
`storage`, `network`, `battery`, `volume`, `volume_muted`, `brightness`, `bar_warning`, `wallpaper`, and for menus
`menu`, `menu_border`, `menu_title`, `menu_selected`, `menu_detail`,
`menu_error` and `menu_icon`, and for notification popups `notification`,
`notification_border`, `notification_title`, `notification_warning` and
`notification_bar`, and for copy mode `selection` and `search_match`. Each is a colour for the text,
or a table with `fg`, `bg`, `bold` and `reverse`. Colours are names
(`black` ... `white`, `light-red`, `dark-gray`, `default`), palette
numbers 0-255, or `#rrggbb`; termos fits them to the terminal, so a bare
Linux console gets the nearest of its 16 colours.
[colors/classic.toml](../colors/classic.toml) describes each entry.

### Console colours

On a bare Linux console only 16 colours exist, but what they look like
can change. A scheme's `[console]` table gives RGB values for them:
`black`, `red`, `green`, `yellow`, `blue`, `magenta`, `cyan`, `white`, and
`bright_black` ... `bright_white` (what `dark-gray`, `light-red` ...
`white` are in the entries above). termos loads them into the console, so
the scheme's "blue", and blue in every app in the windows, is that blue.
Only termos's own TTY changes, and the console's colours come back when
termos quits. Terminal emulators keep their own colours, except in the
[login screen session](#login-screen-session), where termos loads them
into the terminal the same way. The built-in
schemes `blue`, `magenta` and `gray` set green, yellow, blue, magenta and cyan (and
their light versions) to the scheme's own colour, and leave black, red,
gray and white alone; `onedark`, `nord`, `gruvbox`, `dracula`, `catppuccin` and
`tokyonight` set all 16 to their palettes.

```toml
[colors.console]
enable = true        # false: leave the console's colours alone
blue = "#5f87ff"     # any of the 16 here wins over the scheme's
```
[config.example.toml](../config.example.toml) lists every setting with its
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
`"/usr/bin/zsh"`. Left empty it is your login shell, the one `chsh` sets,
however termos was started (a login screen may set `$SHELL` to bash).
When that is termos itself (termos as your login shell), windows run your
`$SHELL`, else `/bin/bash`, or `/bin/sh` where there is no bash.

## Layouts

`[layout]` sets how each workspace lays out its tiled windows:
`"split"` (the i3-style split tree), `"master"` (a master area and a
stack, as in dwm), `"grid"` or `"monocle"` (one window at a time). See
[Layouts](keys.md#layouts) for how each one works.

```toml
[layout]
default = "split"                               # every workspace not listed below
cycle = ["split", "master", "grid", "monocle"]  # what Ctrl-a e / E go through
master_ratio = 55                               # the master area's share, 10 to 90 percent
masters = 1                                     # windows in the master area (0: none)
master_side = "left"                            # left, right, top or bottom

[layout.workspaces]
2 = "master"
9 = "monocle"
```

Layouts change at run time with `Ctrl-a e` / `Ctrl-a E` (next and
previous), `Ctrl-a .` / `Ctrl-a ,` (more or fewer masters), resize mode
and the mouse. Reloading the config (`Ctrl-a R`) after changing
`[layout]` sets every workspace up from it again; it leaves them alone
when `[layout]` did not change.

## The top bar

The bar along the top is built from modules: `workspaces` (1 to 9 in
three colours: the one on screen, the ones with windows, the empty
ones), `layout` (the workspace's layout; click it or turn the wheel on
it to change it), `mode` (`TOGGLE MODE`, `RESIZE`, `SEND TO` or `Ctrl-a ...` while
termos takes your keys), `clock`, `cpu`, `temp`, `ram`, `storage`, `network`,
`battery`, `volume` and `brightness`. `[bar]` lists them on the `left`, `center` and `right`; each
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
`[bar.network] interface = "wlan0"`; CPU, temp, RAM, storage and battery turn
the `bar_warning` colour past their `warn` level, and the network module
says `NET offline` without a connection. They read `/proc`, `/sys` and
the file system every `interval` seconds (2 by default).

The `temp` module shows the processor's temperature (`TEMP 52°C`). It
finds the sensor by itself: `coretemp` on Intel, `k10temp` or
`zenpower` on AMD (the whole package, not one core), else the ThinkPad
or ACPI sensor in `/sys/class/hwmon` and `/sys/class/thermal`. It is
left off the bar where there is none, such as in most VMs.
`[bar.temp] sensor` picks another one, by its chip name (as `sensors`
shows it), thermal zone type, or the path of its file;
`fahrenheit = true` shows Fahrenheit, and `warn` (85) is in degrees
Celsius. `{sensor}` in `format` shows the sensor's name.

The `volume` module shows the default output's volume (`VOL 40%`), or
`VOL muted` in the `volume_muted` colour. It asks `wpctl` (PipeWire, as
on Ubuntu), `pactl` (PulseAudio) or `amixer` (ALSA), whichever works,
and is left off the bar when none does. This works on a bare TTY too:
PipeWire starts as a user service when you log in. `Ctrl-a +` (or `=`)
and `Ctrl-a -` turn it up and down by `[bar.volume] step` (5%) up to
`max` (100%), and `Ctrl-a M` mutes or unmutes; in toggle mode you can
press them in a row.

The `brightness` module shows the screen's backlight (`BRI 60%`) from
`/sys/class/backlight`, and is left off the bar on a machine without
one, such as a desktop PC. `Ctrl-a >` and `Ctrl-a <` make the screen
brighter and darker by `[bar.brightness] step` (5%), never below `min`
(1%, so the screen does not go black by mistake; 0 allows it), with a
popup showing the level; the wheel on the module does the same.
`device` picks one backlight by name (`intel_backlight`, `amdgpu_bl0`);
empty takes the first firmware, platform or raw one, as the kernel
advises. `{device}` in `format` shows its name.

Changing the brightness needs permission, and termos tries three ways in
turn:

1. `brightnessctl` (`sudo apt install brightnessctl`), which brings its
   own permission rules. This is the easy way.
2. Writing `/sys/class/backlight/<device>/brightness` itself, which
   works for members of the `video` group on most distributions
   (`sudo usermod -aG video $USER`, then log in again). Where it does
   not, a udev rule gives that group the file:

   ```
   # /etc/udev/rules.d/90-backlight.rules
   ACTION=="add", SUBSYSTEM=="backlight", RUN+="/bin/chgrp video /sys/class/backlight/%k/brightness", RUN+="/bin/chmod g+w /sys/class/backlight/%k/brightness"
   ```
3. systemd-logind (systemd 243 or later), which lets the user of the
   session on screen set its backlight without any group. termos's
   login and autologin both start such a session.

When none works the popup says so, and nothing else happens.

On a bare TTY the laptop's own brightness keys (Fn+F5/F6 on a ThinkPad)
work too: termos reads them from `/dev/input`, which needs the `input`
group (`sudo usermod -aG input $USER`, then log in again). Without it,
or with `[bar.brightness] hardware_keys = false`, termos leaves the keys
alone. On machines whose firmware or kernel already changes the
brightness on those keys, termos sees the change and only shows the
popup, so one press is never counted twice. Inside a terminal emulator
the desktop handles these keys, and termos does not read them.

### Icons

Each module's `format` starts with `{icon}`: a [Nerd Font](https://www.nerdfonts.com)
icon where the terminal can show one, else the text label it always had
(`CPU`, `TEMP`, `RAM`, `DISK`, `NET`, `BAT`, `VOL`, `BRI`; the clock and
the layout have none, and the space next to an empty `{icon}` goes too).
Some icons change with the reading: the battery's shows its charge and
when it charges (so `{status}` stays empty), the volume's its level and
mute, the network's wifi, wired or offline, the temperature's how hot,
and the layout's which layout.

Icons are characters in a range only Nerd Fonts fill, so whether they
show depends on the font, not on termos. `[bar] icons` decides:

- `"auto"` (the default): icons in a terminal on this machine when a
  Nerd Font is installed (`fc-list` lists one), else text. Always text
  on the Linux console, whose fonts hold 512 characters at most, and
  over SSH, where the fonts are on the other end. Terminals such as
  foot, kitty, Alacritty and GNOME Terminal take a character their own
  font lacks from any installed font, so the Nerd Font needn't be the
  terminal's font.
- `"nerd"`: always icons (boxes where the font has none).
- `"text"`: always the text labels.

`TERMOS_ICONS=nerd` or `text` in the environment wins over the config.

Ubuntu ships no Nerd Font. To install one, download for example
`JetBrainsMono.zip` from the Nerd Fonts releases, then

```sh
mkdir -p ~/.local/share/fonts
unzip JetBrainsMono.zip -d ~/.local/share/fonts/JetBrainsMono
fc-cache -f
```

and restart termos (or press `Ctrl-a R`).

Each module's table takes `icon`, your own icon instead of termos's
(one for every state), and `label`, your own text label. Both are in the
settings menu too (Bars > Top bar modules > a module), and `icons` is
under Bars > Top bar icons.

```toml
[bar]
icons = "auto"

[bar.cpu]
icon = "\U000F0EE0"   # or paste the icon
label = "C"
```

### Clicking the bar's modules

Every module can say what the left, middle and right buttons and the
wheel do on it, in a `click` table under its own:

```toml
[bar.clock.click]
left = { command = "calcurse", action = "float" }
right = "settings"

[bar.mode.click]
left = "launcher"
right = "power"
middle = "none"
```

The keys are `left`, `middle`, `right`, `wheel_up` and `wheel_down`.
A value is one of:

- a **termos command**, by its name under `[keys]`: `launcher`,
  `power`, `windows`, `help`, `settings`, `new_window`, `close`,
  `next_layout`, `prev_layout`, `zoom`, `toggle_floating`, `copy_mode`,
  `paste`, `reload_config`, `volume_up`, `volume_mute`,
  `brightness_up`, `quit` and the others, plus `next_workspace` and
  `prev_workspace`;
- `"none"`: nothing, not even the module's own default;
- a **program**, as a custom shortcut has it:
  `{ command = "htop", action = "float" }`, where `action` is `window`
  (a new tiled window, the default), `float` (a floating window) or
  `run` (in the background, no window). An empty command opens your
  shell. A command with spaces inside one argument is a list:
  `command = ["sh", "-c", "notify-send hi"]`.

A button left out keeps the module's default. Programs are only used
where installed (the first one found), and open in a floating window;
with none installed the click does nothing:

| Module | Left | Middle | Right | Wheel |
|---|---|---|---|---|
| workspaces | show that workspace | new window | windows menu | previous / next workspace |
| mode | help menu | | settings menu | |
| layout | next layout | | previous layout | previous / next layout |
| clock | calendar: `calcurse`, else `cal -3` | | settings menu | |
| cpu, ram | `btop`, `htop` or `top` | | | |
| temp | `watch sensors`, else `btop` / `htop` | | | |
| storage | `gdu` or `ncdu` on your home, else `df -h` | | | |
| network | `nmtui`, else `ip -br address` | | | |
| battery | power menu | | | |
| volume | mute / unmute | | `pulsemixer`, `wiremix` or `alsamixer` | up / down |
| brightness | | | | brighter / darker |

`workspaces`, `mode` and `layout` have no
other options, but take `[bar.workspaces.click]`, `[bar.mode.click]` and
`[bar.layout.click]` the same way. On `workspaces`, an action of yours
replaces the switch for every number. In the settings menu, *Bars* →
*Top bar modules* → a module lists the five buttons, each with what it
does now; pick one to set the default, nothing, any termos command, or
an app or command (from the launcher's apps or typed) and how it opens.

`show = false`
hides the bar; the shortcut bar then lists the workspaces in use on its
right. Every module and option is in
[config.example.toml](../config.example.toml). `bottom_bar = false` hides the shortcut bar completely and
gives its line to the windows; it only comes back to show a config error
until the next key. Programs on other workspaces
keep running. termos keeps running when the last window closes; quit it
with `Ctrl-a Q`.

## Menus

termos has five menus, all with the same keys and look: the app
launcher (`Ctrl-a Space`), the windows menu (`Ctrl-a w`), the power
menu (`Ctrl-a p`), the help menu (`Ctrl-a ?`) and the settings menu
(`Ctrl-a s`). Each has its own key, and its own table in the config with
`width`, `height`, `icons` and `colors` (see below; `[help]` and
`[settings]` take no `icons`).

**Settings menu:** the settings people change most, in categories:
Appearance (colour scheme, window corners, and a colour scheme editor:
make a new scheme as a copy of the one in use, or change any scheme's
colours entry by entry, from the base colours or a typed `#rrggbb` or
0-255, with bold and reversed; built-in schemes are saved to `colors/`
when first changed and can be reset; your own schemes can be renamed or
removed), Bars (the top bar, where
each of its modules sits, the shortcut bar), Layout (layout of new
workspaces, the master area's share, windows and side), Mouse (on/off,
wheel lines, TTY pointer speed), Idle and suspend (display off, suspend,
suspend on battery), Notifications (popups on/off, position) and Console
(font size, the scheme's console colours on/off and each of them),
Shortcuts (the prefix, toggle mode, and every command's
keys: press a new key, add one, remove one, or back to the default; a
key another command has is refused; and custom shortcuts, see below), Menus (width and height of all menus at once or of each menu: auto, a share of
the screen or a number of cells; type your own such as `72` or `45%`),
and Launcher apps: *Add a program* asks for a name and then
a command and adds it to `[launcher] apps`; pick an app to change its
name, command or description, open it floating, move it up or down, or
remove it. Each setting shows the value in force on the right. Typing
on the first page finds a setting in any category. Enter flips an on/off setting, or lists the choices of another
(the one in use is marked); Esc or Backspace goes back a page. A change
is written into the config file at once, keeping your comments and
layout, and takes effect without a restart, like `reload_config`.
termos checks the changed file first and writes nothing if it would not
load. Everything else stays in the file: *Edit the config file* opens it
in `$VISUAL`, `$EDITOR` or nano in a new window, and *Read the config
file again* puts your edits in force.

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

## Wallpaper and display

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

Window frames, menus (the launcher too) and popups use Unicode lines in a
UTF-8 locale and `+-|` otherwise (for example on a Linux console without a
UTF-8 locale). `corners` under `[desktop]` picks their corners: `"rounded"`
(`╭╮╰╯`, the default) or `"square"`. On a bare Linux TTY rounded corners
are always drawn square, because console fonts don't have them; it
switches back by itself in a terminal emulator. Set `TERMOS_BORDERS` to
`unicode` or `ascii` to choose the lines, or to `rounded` to allow rounded
corners on a console font that has them. A changed `corners` takes effect
with `Ctrl-a R` (reload config). Apps see `TERM=xterm-256color`
and `COLORTERM=truecolor`; termos fits colours to the host itself (16 on the
Linux console, 256 or true colour in emulators). Set `TERMOS_COLORS` to
`16`, `256` or `truecolor` to override the detection.

## Notifications

termos shows a small popup in a corner of the screen when something
happens, and takes it down after a few seconds:

- **Battery low**: at `battery_low` percent (15) while not charging, and
  again at `battery_critical` (5). Plug in the charger and it is ready
  for next time.
- **Charger** plugged in or out, with the battery's level, and a battery
  taken out or put in. Without a charger in `/sys/class/power_supply`
  (some laptops, VMs) termos goes by whether the battery charges.
- **Network** connected (interface, wifi or wired, address) or
  disconnected.
- **Config** reloaded with `Ctrl-a R`, or why it was not, with the line.
- **Volume** up, down or muted, as a level bar. Pressing the key again
  updates the same popup rather than stacking new ones.
- **Brightness** brighter or darker, as a level bar, the same way.

Warnings (battery low, disconnected, a config error, a battery taken
out) have a red title and stay until you press a key. Up to four popups
stack from the corner, newest nearest it; each kind shows once.

```toml
[notifications]
enable = true
position = "top-right"      # top-left, bottom-right, bottom-left, top, bottom, center
timeout = 3                 # seconds, 1 to 60
battery_low = 15            # percent, 0 = off
battery_critical = 5
charger = true
network = true
config = true               # false: "config reloaded" on the bottom bar instead
volume = true
brightness = true
```

termos reads the battery and network once a second for this, from the
same files as the top bar's modules, whether or not those modules are
on the bar; `[bar.battery] name` and `[bar.network] interface` pick which
battery and interface. Popups work the same in a terminal emulator and
on a bare TTY (with ASCII frames and a `#---` bar where the console has
no Unicode).

## Mouse

The mouse works out of the box. What it does:

- **Click** a window to focus it (a floating one comes to the top).
- **Drag a floating window's title** to move it, and **its other edges
  or bottom corners** to resize it.
- **Drag the edge between two tiled windows** to resize them, as with
  `Ctrl-a r`.
- **Drag a tiled window's title onto another tiled window** to swap
  the two.
- **The wheel** scrolls a window's history (the title shows `[+N]`,
  how many lines up you are; typing takes you back down). In a
  full-screen app that doesn't use the mouse, such as `less` or `man`,
  the wheel sends arrow keys instead.
- **Apps that ask for the mouse** (vim with `set mouse=a`, htop, mc,
  tmux ...) get clicks, drags and the wheel inside their window, like
  in any terminal. The frame stays termos's, so its edges still resize.
- **The top bar**: click a workspace to show it, or use the wheel on the
  workspaces to go through them. Click the volume to mute, wheel on it
  to turn it up and down; the wheel on the brightness makes the screen
  brighter or darker. Other modules open a matching program (a process
  monitor, calendar, mixer, nmtui ...). Each module's buttons and wheel can do something
  else: see [Clicking the bar's modules](#clicking-the-bars-modules).
- **Menus**: click an item to run it (the power menu asks first: click
  it again to confirm), the wheel moves the pick, a click outside
  closes the menu.
- **Popups**: click one to take it down.
- **Select text** by dragging in a window: double click selects a word,
  triple click a line, and dragging past the top or bottom scrolls the
  history. The selection is copied when you let go (see
  [Scrollback and copy/paste](#scrollback-and-copypaste)), and a
  **middle click** pastes. In an app that has the mouse, hold `Shift`
  or `Alt` to select or paste anyway (in a terminal emulator, `Shift`
  usually goes to the emulator's own selection instead).

```toml
[mouse]
enable = true               # false: the mouse is the terminal's again
scroll_lines = 3            # lines per wheel step, 1 to 100
gpm = true                  # bare TTY: read the mouse from gpm
sensitivity = 1.0           # bare TTY: pointer speed, 0.1 to 10 (0.5 = half, 2 = double)
```

In a terminal emulator termos turns on the emulator's mouse reporting,
so the emulator's own text selection needs `Shift` held while you drag
(most emulators: GNOME Terminal, Konsole, kitty, Alacritty, xterm).
`enable = false` gives the mouse back to the emulator; `Ctrl-a R`
applies it at once.

**On a bare Linux TTY** the mouse comes from gpm, the console mouse
daemon. Install and start it once:

```sh
sudo apt install gpm        # Debian, Ubuntu; it starts at boot from then on
```

termos then connects to gpm on its own console and draws the pointer as
a reversed cell. While termos runs, gpm's own copy and paste is off on
that TTY; `gpm = false` (or `enable = false`) leaves the mouse to gpm.
`sensitivity` sets the pointer's speed on the TTY without root or
touching gpm's own settings: termos moves its pointer by gpm's movement
times this number. `Ctrl-a R` applies a change at once. In a terminal
emulator the pointer belongs to your desktop, so its speed is set in the
desktop's mouse settings (GNOME Settings > Mouse & Touchpad, for
example). If gpm starts after termos (early at boot) or restarts, termos connects
again within a few seconds. Without gpm the TTY has no mouse: the kernel
doesn't give one to programs on its own.

## Scrollback and copy/paste

Every window keeps its history (10 000 lines by default). Scroll it with
the wheel, with `Shift-PageUp` / `Shift-PageDown`, or in copy mode.

**Copy mode** (`Ctrl-a [` or `Ctrl-a PageUp`) gives the focused window's
history a cursor you move with vi keys or the arrows; the title shows
`copy`, the bars `COPY`. The keys are in [Keys](keys.md#copy-mode):
`v` starts selecting, `y` or `Enter` copies and leaves, `/` and `?`
search, `q` or `Esc` leave. Other windows keep running, and the prefix
still works: you can switch windows and come back.

**Paste** with `Ctrl-a ]` or a middle click. Pasted text is marked as
pasted for apps that ask (bracketed paste), so a shell does not run
pasted lines by itself. The terminal emulator's own paste
(`Ctrl-Shift-V`) works as before.

Where does copied text go? Always to termos's own clipboard, which is
what pastes on a bare TTY. On a desktop (Wayland or X) termos also hands
it to `wl-copy`, `xclip` or `xsel`, and pastes from `wl-paste`, `xclip`
or `xsel`, so it shares the clipboard with your other apps (`sudo apt
install wl-clipboard` or `xclip`). In a terminal emulator it also sends
it to the emulator with OSC 52, which reaches your clipboard even over
SSH (most emulators allow it; some, like GNOME Terminal, ignore it).

```toml
[scrollback]
lines = 10000               # history per window, 0 to 1000000
page_keys = true            # Shift-PageUp/PageDown scroll without the prefix

[clipboard]
copy_on_select = true       # copy a mouse selection when the button comes up
middle_click_paste = true
system = true               # use the desktop's clipboard where there is one
copy_command = []           # e.g. ["wl-copy"]; empty: wl-copy, xclip or xsel
paste_command = []          # e.g. ["wl-paste", "--no-newline"]
osc52 = true                # also copy to the terminal emulator (OSC 52)
app_copy = true             # apps (vim, tmux) may copy with OSC 52, never read
bracketed_paste = true
```

`Ctrl-a R` applies changes at once; a new `lines` applies to the history
from then on. The selection's colours are the `selection` and
`search_match` colour entries.

## Idle: display off and suspend

When you don't press a key or move the mouse for a while, termos turns
the display off, and later suspends the machine:

```toml
[idle]
display_off = 5             # minutes, 0 = never (bare TTY only)
suspend = 30                # minutes, 0 = never
suspend_on_battery = 15     # minutes on battery; leave out for suspend's time
warning = 30                # seconds of "Suspending in N s" first, 0 = none
command = "systemctl suspend"
only_tty = true             # false: suspend inside a terminal emulator too
```

- **Display off** works on a bare Linux TTY: termos blanks the console
  (as `setterm --blank force` does), which with a graphics driver also
  turns off the panel and its backlight. Any key or mouse movement
  turns it back on, and that key is not passed to the app. In a terminal
  emulator the desktop owns the screen, so `display_off` does nothing
  there; use the desktop's own setting.
- **Suspend** happens only where the machine can: the kernel offers a
  sleep state (`/sys/power/state` lists `mem` or `freeze`) and `command`
  is installed. `warning` seconds before, a popup counts down (unless the
  display is already off); any key or the mouse keeps the machine awake.
  After waking up the display is on again and the time starts over.
- **On battery** `suspend_on_battery` counts instead of `suspend`
  (0 = never on battery).
- **Inhibitors**: while a program holds a systemd inhibitor in block mode
  (`systemd-inhibit --list` shows them), termos waits: an `idle` one (a
  video player) holds off both, a `sleep` one (a running update) holds off
  suspend. termos looks again every 30 seconds.
- **Only termos's own input counts.** Output in a window (a download, a
  build) does not keep the machine awake; wrap long jobs in
  `systemd-inhibit --what=idle <command>` for that. While you are on
  another TTY termos does nothing. By default termos suspends only on a
  bare TTY (`only_tty = true`): in a terminal emulator you may be busy in
  other windows termos can't see, and the desktop has its own timer.

`Ctrl-a R` applies a change, and starts the time over.

## Console font (bare TTY)

On a bare Linux TTY termos can set the console font, and with it the
size of the text:

```toml
[console]
size = 32                   # Terminus, 32 pixels high: big text
```

```toml
[console]
font = "Uni2-Terminus"      # the family
size = 24                   # Uni2-Terminus24x12
```

`font` is a family name together with `size`, a whole font name such as
`Lat2-Terminus16` (with `size` left at 0), or a path to a font file
(`~/` is your home directory, a relative path is next to the config
file). With only `size`, termos picks Terminus (`Uni2-Terminus`, else
`Lat2-Terminus`, else Fedora's `ter-v`).

- Console fonts are bitmaps in fixed sizes, so `size` is the height in
  pixels of a font file that exists. Terminus comes in 12, 14, 16, 20, 22,
  24, 28 and 32. Asking for a size that is not there shows the sizes that
  are on the bar. A bigger font means fewer rows and columns; termos lays
  the windows out again.
- The fonts are in `/usr/share/consolefonts` (Debian, Ubuntu),
  `/usr/share/kbd/consolefonts` (Arch) or `/usr/lib/kbd/consolefonts`
  (Fedora). termos loads them with `setfont` from the kbd package.
- It works on the TTY you are logged in on (termos as your session or
  started there). In a terminal emulator, over SSH or in tmux the setting
  is skipped without a word: there the emulator's own settings set the
  font.
- The font is for the whole console, not just termos. When termos quits
  it puts back the font that was there before; `restore_font = false`
  keeps the new one.
- `Ctrl-a R` (reload) applies a changed font at once; removing the
  setting puts the console's own font back.

To change the font for every TTY, also outside termos, use the system's
own setting instead: on Debian and Ubuntu `sudo dpkg-reconfigure
console-setup` (or `FONTFACE` and `FONTSIZE` in
`/etc/default/console-setup`), on Fedora, Arch and other systemd
distributions `FONT=` in `/etc/vconsole.conf`.

## Login screen session

`[graphical]` sets up the termos session on the graphical login screen
(see [Starting at login](login.md#4-on-the-graphical-login-screen)):

```toml
[graphical]
terminal = "auto"           # foot, alacritty, kitty, wezterm, xterm, or a command
font = "JetBrains Mono"     # empty: a Nerd Font if installed, else the terminal's default
font_size = 13              # in points; 0: the terminal's default
compositor = "cage -s -d"
keyboard_layout = ""        # such as "de"; empty: the system's
resolution = "auto"         # or "1920x1080", "1280x720@60"
scale = 1.0                 # 1.5 or 2 draws everything bigger
output = ""                 # one screen, such as "eDP-1"; empty: every screen
renderer = "auto"           # or "gles2", "vulkan", "pixman" (software)
```

- `terminal = "auto"` takes the first installed of foot, alacritty,
  kitty, wezterm and xterm. Another terminal's command line works too:
  termos adds `-e termos --session` to it. Options you give a known
  terminal (such as `foot -c ~/my-foot.ini`) are kept.
- `font` and `font_size` are passed to the terminal as its own options,
  so they win over its config file for this session only.
  `fc-list :spacing=mono family` lists the monospace fonts installed;
  the settings menu (`Ctrl-a s`, Login screen session) offers them.
- The colour scheme's `[console]` colours are the terminal's colours in
  this session (see [Console colours](#console-colours)): foot and kitty
  get them at start, and termos loads them into any terminal with the
  standard palette codes, again on every scheme change.
- `compositor` is cage with its options: `-s` keeps `Ctrl-Alt-F1` to
  `F12` switching TTYs, `-d` hides window decorations.
- `keyboard_layout` empty uses the system layout (on Ubuntu
  `/etc/default/keyboard`, set by `sudo dpkg-reconfigure
  keyboard-configuration`); cage would otherwise start with the US layout.
- `resolution` is the screen's mode: `auto` (the screen's own,
  preferred one), `WIDTHxHEIGHT` (such as `1280x720`), or
  `WIDTHxHEIGHT@HZ` (such as `1920x1080@60`). A size the screen doesn't
  list is tried as a custom mode. `scale` draws everything bigger (or
  smaller below 1), such as `1.5` or `2` on a HiDPI screen; with a big
  scale the terminal has fewer, larger cells, like a bigger font.
  `output` limits both to one screen (`wlr-randr` in the session lists
  them, with their modes); empty sets every screen.
- The screen settings need `wlr-randr` (`sudo apt install wlr-randr`,
  `dnf install wlr-randr`, `pacman -S wlr-randr`), and take effect at
  once: at login, on `Ctrl-a R`, and from the settings menu (`Ctrl-a s`,
  Login screen session), which lists the screen's own modes and takes a
  size typed in. With cage older than 0.2 (Ubuntu 24.04 has 0.1.5) the
  screen goes dark for a moment while it switches, since that cage only
  takes a new mode on a screen turned off first. If a mode doesn't work,
  a popup says so and the screen goes back to its own mode.
- `renderer` is how cage draws. `auto` uses the graphics card (OpenGL
  ES, then Vulkan) and, when cage can't start with it, starts cage again
  with software rendering (`WLR_RENDERER=pixman`). That happens on a
  card without 3D acceleration, such as a VirtualBox or VMware machine
  with 3D acceleration turned off ("VMware: No 3D enabled", "Unable to
  create the wlroots renderer"). Software rendering works everywhere and
  is plenty for terminal windows. `gles2` or `vulkan` use only the card,
  `pixman` only software. A `WLR_RENDERER` set in the environment is
  what `auto` tries first.
- The other settings count from the next login, not on reload.
