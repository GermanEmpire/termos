# Changelog

## 0.3.14: termos (TTY) with ly

- **termos (TTY) works with the ly display manager**, which lists it
  from `/usr/share/wayland-sessions/` like GDM and SDDM. When ly runs on
  kmscon instead of the plain console, `termos --tty-session` now runs on
  the terminal ly gives it (not a VT) instead of failing, and keeps that
  terminal's `TERM`.
- The login docs say how to check that the entry is installed (it needs
  termos 0.3.12 or later).

## 0.3.13: install script

- **`install.sh`**, one command to install termos:
  `curl -fsSL https://raw.githubusercontent.com/GermanEmpire/termos/main/install.sh | sh`.
  It takes the newest published release and installs the package that
  fits: the `.deb` with apt, the `.rpm` with dnf, yum or zypper, the Arch
  package with pacman, or else the static binary into `/usr`. Every
  download is checked against the release's `SHA256SUMS` first.
- It asks before it installs the optional programs (gpm; cage, foot and
  wlr-randr for the login screen session; kbd when `setfont` is missing)
  and before it runs `termos-service enable` on a TTY. Through a pipe the
  questions still go to the terminal; `--yes` asks nothing.
- `--source` clones the release (or a branch, `--version main`) and
  builds it with cargo, then installs the same files as the packages;
  other CPUs than x86_64 build from source on their own.
- `--uninstall` turns termos off on every TTY first, then removes the
  package or the files it installed (listed in
  `/usr/share/termos/install-manifest`). `~/.config/termos` is kept.
- Run it again to update.

## 0.3.12: termos (TTY) on the login screen

- **termos (TTY)**, a second termos entry on the graphical login screen
  (GDM, SDDM): termos straight on the console, as after a TTY login, with
  no cage and no terminal emulator, so nothing extra to install. Quitting
  termos brings the login screen back.
- It is `/usr/share/wayland-sessions/termos-tty.desktop`, running the new
  `termos --tty-session`: that takes the session's TTY back from the
  graphics mode the login screen leaves it in (text mode, keyboard on,
  `Ctrl-Alt-F1` to `F12` switching TTYs again) and runs termos on it,
  with the console font, colours, gpm mouse and display blanking as on
  any TTY. Installed by the `.deb`, `.rpm`, Arch package and tarball.
- `termos-service status` says whether it is installed. LightDM doesn't
  hand a session its TTY, so there termos (TTY) returns to the login
  screen; use `termos-service enable` instead.

## 0.3.11: software rendering when 3D is missing

- **The login screen session starts without 3D acceleration**, such as
  in a VirtualBox or VMware machine with 3D turned off, where cage
  stopped with "Unable to create the wlroots renderer". termos now starts
  cage again with software rendering (`WLR_RENDERER=pixman`, and
  `LIBGL_ALWAYS_SOFTWARE=1` for terminals that draw with OpenGL) when it
  can't come up with the graphics card.
- New `[graphical] renderer = "auto"` (the graphics card, then software)
  or `"gles2"`, `"vulkan"`, `"pixman"` to use only that one; in the
  settings menu under Login screen session, Renderer.
- `termos --graphical-session` now waits for cage instead of replacing
  itself with it, and passes on the signals that end the session.

## 0.3.10: screen resolution in the login screen session

- **Screen resolution and scale** for the termos session on the
  graphical login screen: `[graphical] resolution = "auto"` (the
  screen's own) or a size such as `"1280x720"` or `"1920x1080@60"`,
  `scale = 1.0` (such as 1.5 or 2 on a HiDPI screen), and `output` to set
  one screen only (empty: every screen).
- They take effect at once, at login, on `Ctrl-a R` and from the
  settings menu (`Ctrl-a s`, Login screen session: Screen resolution,
  Screen scale, Screen to set). The resolution page lists the screen's
  own modes and takes one typed in, such as `1600x900`.
- termos sets them with `wlr-randr`, now an optional dependency (deb
  Suggests, rpm suggests, Arch optdepends). With cage before 0.2 (Ubuntu
  24.04), which aborts when a screen it shows gets a new mode, termos
  turns the screen off and on with the new mode instead, so it goes dark
  for a moment. A mode that doesn't work shows a popup and the screen
  keeps its own mode.

## 0.3.9: Arch Linux package

- **Arch Linux package**: `packaging/arch/termos/PKGBUILD` builds a
  release with `makepkg -si`, `packaging/arch/termos-git/PKGBUILD` the
  latest main. They install the same files as the `.deb` and `.rpm`, add
  termos to `/etc/shells`, and list cage, foot, gpm, kbd, brightnessctl,
  the volume tools, the clipboard tools, a Nerd Font, btop and
  NetworkManager as optional dependencies.
- Each release now has `termos-<version>-1-x86_64.pkg.tar.zst`
  (`sudo pacman -U` it) and a `PKGBUILD` with its checksum, ready for the
  AUR. CI builds, installs and removes the Arch package on every pull
  request.
- New [docs/packaging.md](docs/packaging.md): building with makepkg and
  publishing `termos` and `termos-git` to the AUR.
- A test no longer fails on machines with `cal` installed (all Arch
  systems), where the clock's default left click opens the calendar.

## 0.3.8: icons on the top bar

- **Nerd Font icons** replace the text labels of the top bar's modules
  (`CPU`, `RAM`, `VOL` ...) where the terminal can show them. Each
  module's `format` now starts with `{icon}`; the clock and the layout
  got one too. The battery icon shows the charge and charging, the
  volume icon its level and mute, the network icon wifi, wired or
  offline, the temperature icon how hot, the layout icon which layout.
- `[bar] icons = "auto" | "nerd" | "text"`. `auto` (the default) uses
  icons only in a terminal on this machine with a Nerd Font installed
  (`fc-list`), and the old text labels on the Linux console (its fonts
  can't hold the icons), over SSH and without a Nerd Font, so the bar
  never shows boxes. `TERMOS_ICONS=nerd|text` overrides it.
- `icon` and `label` in each module's table set your own icon and text
  label; `{icon}` also works in `[bar.network] offline` and
  `[bar.volume] muted`. New `[bar.layout] format` (`{icon} {layout}`).
- Settings menu: Bars > Top bar icons, and Nerd Font icon / Text label
  on each module's page.
- The login-screen session with no `[graphical] font` set starts its
  terminal with an installed Nerd Font (a "... Nerd Font Mono" first),
  so the icons fit their cell.
- Config files written by older versions hold every module's old
  default `format` (`"CPU {percent}%"` ...); termos reads those as the new
  defaults, so the icons show without editing the file. With text labels
  the bar reads exactly as before. A `format` of your own without
  `{icon}` keeps its text.
## 0.3.7: termos on the graphical login screen

- **Login screen session**: termos is now a session on the graphical
  login screen (GDM, SDDM, LightDM), picked like GNOME or Sway. It runs
  fullscreen in a terminal emulator (foot, alacritty, kitty, wezterm or
  xterm) inside the cage kiosk compositor; quitting termos goes back to
  the login screen. The packages install
  `/usr/share/wayland-sessions/termos.desktop` and only suggest `cage`
  and `foot` (install them yourself for this session; TTY use needs
  neither); the session is listed once cage is installed.
- `termos --graphical-session` starts it (that is what the login screen
  runs).
- New `[graphical]` table: `terminal`, `font`, `font_size`, `compositor`,
  `keyboard_layout` (empty: the system layout, so cage does not fall back
  to US). Settings menu: **Login screen session** with the terminal, the
  font (from the monospace fonts installed) and the size.
- Colour schemes colour the whole terminal in this session, as on a
  TTY: the scheme's `[console]` colours become the terminal's 16
  colours (0 the background, 7 the text), given to foot or kitty at
  start and loaded with OSC 4/10/11 by termos, so changing the scheme in
  the settings menu or `Ctrl-a R` recolours every window at once.
  `[colors.console] enable = false` keeps the terminal's own colours.
  termos in other terminal emulators leaves their colours alone, as
  before.
- Idle suspend works in this session as on a TTY.
- Windows open your login shell (what `chsh` set, such as zsh) when
  `[session] shell` is empty, also where the login screen set `$SHELL`
  to bash.
- `termos-service status` says whether the login screen session is ready.

## 0.3.6: readable bars and menus on the TTY

- On a bare Linux console termos's frames, bars, menus and popups no
  longer use bold. The console has no bold font: it shows bold text in
  the bright colour slot instead, so with `gruvbox`, `onedark` and the
  other theme palettes black text on the yellow menu line turned grey
  (nearly invisible) and grey text turned white in some lines and not
  others. Apps in the windows keep their bold. Terminal emulators are
  unchanged.

## 0.3.5: console colours

- **Console colours**: on a bare Linux console a colour scheme can now
  say what the 16 base colours look like. Its `[console]` table gives
  `black`, `red`, `green`, `yellow`, `blue`, `magenta`, `cyan`, `white`
  and `bright_black` ... `bright_white` as `#rrggbb`, and termos loads
  them into the console, so "blue" in the scheme, and in every app in
  the windows, is that blue. Only termos's own TTY changes, and the
  console's colours come back when termos quits. Terminal emulators keep
  their own colours.
- `[colors.console]` in config.toml: `enable` (true; false leaves the
  console's colours alone) and any of the 16, which win over the
  scheme's.
- The built-in schemes `blue`, `magenta` and `gray` turn green, yellow, blue,
  magenta and cyan (normal and light) into their own colour on the
  console; black, red, gray and white stay the console's.
- **New scheme `onedark`**: blue highlights; on a bare console all 16
  colours become the One Dark palette.
- **New scheme `nord`**: frost highlights; on a bare console all 16
  colours become the Nord palette.
- **New schemes `gruvbox`, `dracula`, `catppuccin` and `tokyonight`**:
  the same for Gruvbox (dark), Dracula, Catppuccin Mocha and Tokyo
  Night.
- A copy of a built-in scheme in `colors/` without a `[console]` table
  (as older termos versions wrote them) gets the built-in scheme's
  console colours.
- **Removed schemes `red`, `green`, `yellow` and `cyan`**: termos moves
  its copies of them to `colors/old/`; a config that names one gets
  `blue` (`cyan` gets `nord`).
- Settings menu: *Console (bare TTY)* → *Load the scheme's console
  colours* (on/off) and *Edit the console colours* of the scheme in use;
  every scheme in the scheme editor has a *Console colours (TTY)* page to
  type each colour (`#rrggbb` or 0-255) or remove them.
- Fixed: *redraw* (Ctrl-a Ctrl-l) and waking the display did not
  repaint the screen: they waited for the terminal's cursor position,
  which the key reader took, and gave up after two seconds. termos now
  also draws the whole screen again after loading console colours, as
  the console keeps the old colours on what is already there.

## 0.3.4: bar click actions

- **Click actions on the top bar**: every module has a `click` table
  saying what `left`, `middle`, `right`, `wheel_up` and `wheel_down` do
  on it: a termos command by its `[keys]` name (`"launcher"`,
  `"settings"`, `"next_layout"`, `"volume_mute"` ..., plus
  `"next_workspace"` / `"prev_workspace"`), `"none"`, or a program as
  custom shortcuts have it, `{ command = "htop", action = "float" }`
  (`window`, `float` or `run`). For example `[bar.clock.click]
  right = "settings"`. `workspaces`, `mode` and `layout` get
  `[bar.workspaces.click]`, `[bar.mode.click]` and `[bar.layout.click]`.
  Buttons left out keep today's behaviour. A name that is not a command
  is a config error with its line.
- **More default clicks**, each opening the first installed program in
  a floating window (nothing when none is): clock → calendar
  (`calcurse`, else `cal -3`), cpu / ram → `btop`, `htop` or `top`,
  temp → `watch sensors`, storage → `gdu` / `ncdu` on your home, else
  `df -h`, network → `nmtui`, else `ip -br address`, volume right →
  `pulsemixer`, `wiremix` or `alsamixer`. And: battery → power menu,
  mode → help (right: settings), clock right → settings, workspaces
  right → windows menu and middle → new window, layout right →
  previous layout.
- Settings menu: *Bars* → *Top bar modules* → a module now also lists
  its five buttons with what each does, and sets each to the default,
  nothing, any termos command, or a launcher app / typed command opened
  in a window, floating, or in the background.

## 0.3.3: new colour schemes

- New colour schemes, one design in seven colours: `blue`, `magenta`,
  `red`, `green`, `yellow`, `cyan` and `gray`. A dark screen with grey
  bars; the colour is on the focused frame, the workspaces, the mode
  indicator and menu and popup titles. Only the 16 named colours, so
  they look the same on a bare Linux console. `red` shows warnings in
  yellow, and `yellow`, `cyan` and `gray` put black text on their
  coloured highlights.
- `blue` is the new default. The old default is now called `classic`.
- The other old schemes are gone: `black-white`, `purple`, `orange` and
  the old `red`, `green`, `blue`, `yellow` and `cyan`. termos moves its
  copies of the old schemes (`default` included, and ones changed in the
  settings menu) from `colors/` to `colors/old/`; a scheme file you
  wrote yourself stays. A config that names `default` gets `blue`,
  `purple` gets `magenta`, `orange` gets `red`, and `black-white` gets
  `classic`.

## 0.3.2: settings menu

- New settings menu, `Ctrl-a s`, in categories: **Appearance** (colour
  scheme, window corners), **Bars** (top bar on/off, where each module
  sits: left, center, right or off, the shortcut bar), **Layout** (layout
  of new workspaces, the master area's share, windows and side),
  **Mouse** (on/off, wheel lines, TTY pointer speed), **Idle and
  suspend** (display off, suspend, suspend on battery),
  **Notifications** (popups on/off, position) and **Console** (font
  size). Each setting shows the value in force. Typing on the first page
  finds a setting in any category.
- **Custom shortcuts**: `[keys] custom` binds your own keys (after the
  prefix) to open an app in a new window, in a floating window, or to
  run a command in the background:
  `custom = [{ key = "b", command = "btop" }, { key = "Alt-l", command = "loginctl lock-session", action = "run" }]`.
  They show in the help menu, and a key another command has is an error
  as usual. In the settings menu, Shortcuts has *Add a custom shortcut*
  (pick one of the launcher's apps or type a command, pick how it opens,
  press the key), and each one
  can get a new key, command or way to open, or be removed.
- **Colour scheme editor** in the settings menu (Appearance, *Edit
  colour schemes*): make a new scheme as a copy of the one in use (it is
  saved to `colors/<name>.toml` and put in use), or pick any scheme to
  change its colours. Each entry (border, bar, clock ...) has a text
  colour and a background, picked from the 16 base colours, `default`
  or "not set", or typed in as `#rrggbb` or a palette number 0-255, and
  bold and reversed. Changes to the scheme in use show at once. A
  built-in scheme is saved to `colors/` the first time it is changed;
  the file keeps its comments.
  Your own schemes can be renamed and removed (asks first); renaming or
  removing the scheme in use updates `scheme` in the config (removing it
  goes back to `default`). A changed built-in scheme can be reset to
  termos's colours.
- **Shortcuts** in the settings menu: the prefix, whether it turns
  toggle mode on and off, and every command's keys (the help menu's
  list). Pick one to press a new key for it, add another key, remove
  one, or go back to the default. A key another command already has is
  refused with a message saying which; the workspace keys stay in the
  file.
- **Menus** in the settings menu: the width and height of all menus at
  once, or of the launcher, windows, power, help and settings menus one
  by one: auto (fit), a share
  of the screen (30% to 100%) or a number of cells, or type your own
  (`72`, `45%`).
- **Launcher apps** in the settings menu: *Add a program* asks for a
  name, then a command, and adds it to `[launcher] apps` (it says when
  the program is not installed). Pick an app to change its name, command
  or description, open it floating, move it up or down, or remove it
  (asks first). *Hide programs not installed* turns `hide_missing` on or
  off. A config without an `apps` list gets the default list written out
  first; `[[launcher.apps]]` tables work too.
- Enter flips an on/off setting or lists the choices of another (the one
  in use is marked); Esc or Backspace goes back a page.
- A change is written into `config.toml` straight away, keeping your
  comments, order and layout, and takes effect at once like
  `reload_config`. termos checks the changed file first and writes
  nothing if it would not load. A symlinked config is written where the
  link points.
- Everything else stays in the file: *Edit the config file* opens it in
  `$VISUAL`, `$EDITOR` or nano in a new window, *Read the config file
  again* puts your edits in force.
- New key `settings` (default `s`, in the help menu) and a `[settings]`
  table for the menu's `width`, `height` and `colors`. If your config
  already binds `s` to something else, set `settings` to another key.

## 0.3.1: screen brightness

- `Ctrl-a >` and `Ctrl-a <` make the screen brighter and darker by
  `[bar.brightness] step` (5%), never below `min` (1%, so it does not go
  black by mistake). New keys `brightness_up` and `brightness_down`, in
  the help menu too.
- A popup shows the new level as a bar, like the volume; turn it off
  with `[notifications] brightness = false`.
- New top bar module `brightness` (or `backlight`), on the right before
  the clock by default: `BRI 60%`. The wheel on it changes the
  brightness. `[bar.brightness]` has `format` (`{percent}`, `{device}`),
  `device` (one backlight by name; empty picks the firmware, platform or
  raw one), `step`, `min` and `hardware_keys`. New colour `brightness`
  in every scheme. Left off the bar on a machine without a backlight.
- The brightness is read from `/sys/class/backlight` and set with
  `brightnessctl` when it is installed, else by writing the sysfs file
  (the `video` group), else through systemd-logind, which needs no group
  for the user on screen. When none is allowed, the popup says so.
- On a bare TTY the laptop's own brightness keys work too: termos reads
  them from `/dev/input` (needs the `input` group). Where the firmware
  already changes the brightness on those keys, termos only shows it.
  `hardware_keys = false` leaves the keys alone. Inside a terminal
  emulator the desktop handles them as before.
- A `colors/` directory from an older termos has no `brightness` entry;
  the module then uses the bar's own colour.

## 0.3.0: layouts

- Every workspace has a layout of its own: **split** (the i3-style split
  tree, as before), **master** (one big master window with the others
  stacked beside it, as in dwm), **grid** (equal rows and columns) and
  **monocle** (the focused window fills the screen; the focus and move
  keys page through the others). Going back to split finds the split
  tree as it was.
- `Ctrl-a e` / `Ctrl-a E`: next / previous layout. A layout the windows
  don't fit in is skipped.
- Master layout: resize mode and dragging the edge between master and
  stack set the master's share; `Ctrl-a .` / `Ctrl-a ,` put one window
  more / fewer in the master area; `Ctrl-a v` turns it to the next side
  (left, top, right, bottom).
- New `[layout]` table: `default`, `cycle`, `master_ratio` (55 percent),
  `masters` (1), `master_side` (left), and `[layout.workspaces]` for a
  layout per workspace (`2 = "master"`).
- New top bar module `layout`, on the left by default after the
  workspaces: the layout's name (`monocle 2/5` shows which window of how
  many; `master 2` the number of masters). Click it or turn the wheel on
  it to change the layout. New colour `layout` in every scheme.
- New keys `next_layout`, `prev_layout`, `more_masters`, `fewer_masters`
  in the help menu and the shortcut bar.

## 0.2.0-beta.10: scrollback, copy and paste

- Copy mode: `Ctrl-a [` (or `Ctrl-a PageUp`) moves a cursor through the
  focused window's history with vi keys and the arrows (`hjkl`, `w b e`,
  `0 ^ $`, `g G`, `Ctrl-u/d`, PageUp/PageDown ...). `v` selects, `V`
  selects lines, `Ctrl-v` a block, `y` or `Enter` copies and leaves,
  `/` and `?` search the history (regex), `n`/`N` find the next match,
  `q` or `Esc` leave. The title shows `copy`, the bars `COPY`.
- Select with the mouse: drag in a window (double click: a word, triple
  click: a line; dragging past the edge scrolls). The selection is copied
  when you let go. Hold `Shift` or `Alt` to select in an app that has
  the mouse.
- Paste with `Ctrl-a ]` or a middle click, as a bracketed paste for apps
  that ask for it.
- Copied text goes to termos's own clipboard (so it works on a bare
  TTY), to the desktop's clipboard on Wayland or X (wl-copy, xclip,
  xsel), and to the terminal emulator with OSC 52. Apps in windows can
  copy with OSC 52 too; they can never read the clipboard.
- `Shift-PageUp` / `Shift-PageDown` scroll a window's history without
  the prefix (outside full-screen apps).
- New `[scrollback]` table (`lines`, `page_keys`), new `[clipboard]`
  table (`copy_on_select`, `middle_click_paste`, `system`,
  `copy_command`, `paste_command`, `osc52`, `app_copy`,
  `bracketed_paste`), new keys `copy_mode` and `paste`, new colours
  `selection` and `search_match` in every scheme.

## 0.2.0-beta.9: display off and suspend when idle

- New `[idle]` table. After `display_off` minutes (5) without a key or
  the mouse, termos turns the display off on a bare Linux TTY (console
  blanking, which also turns the laptop panel off); any key or the mouse
  turns it back on, and that key does nothing else.
- After `suspend` minutes (30; `suspend_on_battery`, 15, on battery)
  termos runs `command` (`systemctl suspend`), only where the machine can
  suspend. A popup counts down the last `warning` seconds (30) while the
  display is on; any key keeps it awake.
- termos waits while a systemd inhibitor blocks idle or sleep (a video
  player, an update), does nothing while you are on another TTY, and by
  default suspends only on a bare TTY (`only_tty`).

## 0.2.0-beta.8: mouse support

- Click a window to focus it. Drag a floating window by its title to
  move it, or by its side and bottom edges to resize it. Drag the edge
  between two tiled windows to resize them, and drag a tiled window's
  title onto another to swap them.
- The wheel scrolls a window's history (10 000 lines); the title shows
  `[+N]` while scrolled up, and typing goes back down. Full-screen apps
  without the mouse (`less`, `man`) get arrow keys.
- Apps that turn on mouse reporting (vim, htop, mc ...) get clicks,
  drags, motion and the wheel inside their window, in the encoding they
  asked for (SGR, UTF-8 or the classic one).
- Click a workspace on the top bar to show it, or use the wheel on them;
  click the volume to mute it, wheel on it to change it. Click a menu
  item to run it (the power menu asks first: click again to confirm),
  click outside a menu to close it, click a popup to take it down.
- On a bare Linux TTY the mouse comes from gpm (`sudo apt install
  gpm`): termos is a gpm client and draws the pointer itself.
- New `[mouse]` table: `enable`, `scroll_lines`, `gpm`, and `sensitivity`
  (pointer speed on a bare TTY, 0.1 to 10, no root needed). In a terminal
  emulator, hold Shift to select text with the emulator.

## 0.2.0-beta.7: CPU temperature on the bar

- New top bar module `temp` (also `cputemp`), on by default after
  `cpu`: the processor's temperature, such as `TEMP 52°C`. It reads
  `coretemp` (Intel), `k10temp` / `zenpower` (AMD) or else the
  ThinkPad or ACPI sensor from `/sys`, and is left off the bar where
  there is none (most VMs).
- `[bar.temp]`: `sensor` (a chip name, thermal zone type or file path;
  empty finds it), `format` with `{temp}` and `{sensor}`, `fahrenheit`,
  and `warn` (85 degrees Celsius) for the `bar_warning` colour.
- New colour `temp` in every built-in scheme.
- A config that sets `[bar] right` itself doesn't get the module: add
  `"temp"` to the list.

## 0.2.0-beta.6: console font at boot

- With `--autologin`, termos starts so early at boot that the console
  could not take a font yet (`ioctl(KDFONTOP): Function not
  implemented`), so `[console]` only worked after `Ctrl-a R`. termos now
  tries the font again in the background (after 0.5, 1, 2, 4, 8, 15 and
  30 seconds) and shows an error only when the last try fails.
- When saving the console's own font fails but loading the new one
  works, termos now loads it anyway; the old font then stays after
  termos quits.
## 0.2.0-beta.5: rounded corners

- Window frames (tiled and floating), menus (the launcher, windows,
  power and help menus) and popups can have rounded corners. Set
  `corners = "rounded"` (the default) or `"square"` under `[desktop]`;
  `Ctrl-a R` applies a change without a restart.
- On a bare Linux TTY rounded corners are drawn square, as console fonts
  don't have `╭╮╰╯` (notification popups used to try them there too).
  Without a UTF-8 locale frames stay `+-|`. `TERMOS_BORDERS=rounded`
  allows rounded corners on a console font that has them.

## 0.2.0-beta.4: termos after the normal login, for every shell

- `termos-service enable TTY` (normal login, no `--autologin`) now
  starts termos whatever your login shell is. Before, only bash and sh
  read the hook, so zsh users (zsh on Ubuntu and Debian doesn't read
  `/etc/profile`) and fish users got a plain shell. `enable` now adds a
  line to the system zprofile for zsh, and the package ships
  `/usr/share/fish/vendor_conf.d/termos.fish` for fish. `disable` takes
  the zsh line out again when no TTY is left.
- `enable TTY --now` (without `--autologin`) shows that TTY's login
  prompt right away; it used to stop with "--now and --switch go with
  --autologin USER" and set nothing up. `--switch` shows it at every boot.
- `/etc/termos/login-ttys` is always readable by every user, even when
  root's umask is strict, as each user's login reads it.
- `termos-service status` warns when the login hook is missing, the TTY
  list isn't readable, or the zsh line is missing.
- `enable` run on the TTY itself says to log out and in again there.

## 0.2.0-beta.3: notification popups

- termos now shows small popups in a corner of the screen, which go
  away after a few seconds: battery low (at 15%, and again at 5%),
  charger plugged in or out (with the battery's level), battery taken
  out or put in, network connected or disconnected, config reloaded or
  not reloaded (with the error's line), and the volume as a level bar
  when you press `Ctrl-a +`, `-` or `M` (one popup that updates, not a
  new one per press).
- Warnings (battery low, disconnected, config error) have a red title
  and stay until the next key.
- A new `[notifications]` table: `enable`, `position` (`top-right`,
  `top-left`, `bottom-right`, `bottom-left`, `top`, `bottom`,
  `center`), `timeout` (seconds), `battery_low`, `battery_critical`,
  and `charger`, `network`, `config`, `volume` to turn each kind off.
  With `config = false` the reload message goes back to the bottom bar.
- New colour entries `notification`, `notification_border`,
  `notification_title`, `notification_warning` and `notification_bar`,
  set in every built-in scheme. Scheme files termos already wrote to
  `colors/` don't have them and keep the default scheme's colours for
  popups; copy the new files from the source to get matching ones.
- The battery and network are read once a second for this, whether or
  not their modules are on the top bar.

## 0.2.0-beta.2: console font on the TTY

- A new `[console]` table sets the font of a bare Linux TTY: `size = 32`
  for big Terminus text, `font = "Uni2-Terminus"` with `size = 24`, a
  whole font name such as `Lat2-Terminus16`, or a font file. termos
  loads it with `setfont` when it starts and on `Ctrl-a R`, lays the
  windows out again for the new number of rows and columns, and puts
  the console's own font back when it quits (`restore_font = false`
  keeps it).
- In a terminal emulator, over SSH or in tmux the setting is skipped:
  the emulator owns the font there.
- A font that is not there, or a size the family does not come in, shows
  on the bar with the sizes there are; termos keeps running.
- The `.deb` recommends `kbd`, which has `setfont`.

## 0.2.0-beta.1: the first public beta

- termos is now released on GitHub, as a beta: a `.deb` for Ubuntu and
  Debian (amd64), an `.rpm` for Fedora, openSUSE and RHEL-like systems
  (x86_64) and a static x86_64 Linux binary in a `.tar.gz`, built
  by a new release workflow when a `v*` tag is pushed.
- termos is licensed under the GPL, version 3 or later (`LICENSE`).
- No changes to termos itself since 0.1.6. The version on the wallpaper
  and from `termos --version` is now `0.2.0-beta.1`.
- A shorter README: features, install, quick start, configuration and
  login in brief. The full reference moved to `docs/` (keys,
  configuration, login, architecture), which the `.deb` and the
  `.tar.gz` include.

## 0.1.6: black text on the green bars

- The `green` scheme's bars now have black text: the shortcut bar, the
  top bar, its modules and clock, the keys and the workspaces with
  windows. Empty workspaces and a muted volume are dark grey-green.
- The bars are a lighter green (`#2ea043`) so the black text reads well;
  on a bare Linux console they stay green.
- A `colors/green.toml` termos already wrote keeps the old colours.
  Delete it (or copy the new one from the source) to get the new look.

## 0.1.5: no leftover messages after a suspend

- On a TTY, the kernel and systemd print messages straight onto the
  console while the laptop suspends and wakes, and they stayed on top
  of termos. termos now notices a resume (the boot-time clock moved on
  further than the monotonic one) and draws the whole screen again at
  once, then 2, 5 and 10 seconds later for messages that come late.
- `Ctrl-a Ctrl-l` (`redraw`) still repaints by hand for anything else
  that draws over termos.

## 0.1.4: more colour schemes

- Seven new built-in colour schemes, picked with `scheme = "<name>"`
  under `[colors]`: `purple`, `green`, `blue`, `red`, `orange`,
  `yellow` and `cyan`. Each sets every colour, the top bar modules
  included.
- They are written in `#rrggbb` and chosen so that on a bare Linux
  console (16 colours) each one keeps its hue. The console has no
  orange, so `orange` shows red bars with yellow focus there.
- termos writes the scheme files to `colors/` only when that directory
  is missing, so a `colors/` from an older termos will not have them.
  They work anyway: without a file of that name termos uses its own
  copy. To get the files to edit, copy them from the `colors/` folder in
  the source, or rename your `colors/` directory and start termos once.

## 0.1.3: a volume module

- A new `volume` top bar module (or `audio`) shows the default output's
  volume, `VOL 40%`, and `VOL muted` while it is muted. It is on by
  default, between battery and the clock.
- It reads the volume with `wpctl` (PipeWire, Ubuntu's default),
  `pactl` (PulseAudio) or `amixer` (ALSA), whichever answers first, every
  `interval` seconds. With none of them, or no sound server running, the
  module is left off the bar until one answers.
- `[bar.volume]`: `format` and `muted` text (both with `{percent}`),
  `step` (5) and `max` (100, up to 150).
- New keys: `Ctrl-a +` (or `=`) volume up, `Ctrl-a -` volume down,
  `Ctrl-a M` mute / unmute (`volume_up`, `volume_down`, `volume_mute`
  under `[keys]`). They work with the module off the bar too, and the bar
  shows the new level at once.
- New colours `volume` and `volume_muted` (dark, like an empty
  workspace).
- A config.toml written by an older termos lists `right = [...]` without
  `volume`; add `"volume"` to the list to see it.

## 0.1.2: a new default wallpaper

- Without a wallpaper file the empty desktop now shows the termos logo,
  with the version (for example `v0.1.2`) centred under it.
- On a screen too small for the whole logo (115 columns by 15 rows), it
  falls back to a plain `termos` with the version under it.
- Your own `wallpaper.txt` works as before, without the version line.
  Live reload (`Ctrl-a R`) switches between the two as the file comes and
  goes.

## 0.1.1: q closes, Q quits

- `Ctrl-a q` now closes the focused window (was `x`), and `Ctrl-a Q`
  (`Shift-q`) quits termos (was `q`). `x` is free again. The help menu
  (`Ctrl-a ?`), the shortcut bar, `termos --help` and the example config
  show the new keys.
- If your config.toml sets `quit = "q"` or `close = "x"` itself, those
  lines still win; remove them to get the new defaults. A config that
  sets `quit = "q"` but not `close` now clashes with the new `close`
  default and termos says so with the line; set `close` too, or drop it.

## 0.1.0: a modular top bar

- The top bar is now made of modules: `workspaces`, `mode`, `clock`,
  `cpu`, `ram` (or `memory`), `storage` (or `disk`), `network` (or
  `internet`) and `battery`. A new `[bar]` table lists them under
  `left`, `center` and `right`; each side draws its modules left to
  right in the order written, and a module in no list is off. Default:
  workspaces on the left, the mode in the middle, and CPU, RAM, storage,
  network, battery and the clock on the right.
- Each module has its own options table: `[bar.clock] format`
  (strftime), and for the system modules a `format` with placeholders
  (`{percent}`, `{used}`, `{free}`, `{total}`, `{path}`, `{ip}`,
  `{interface}`, `{kind}`, `{status}`), `[bar.storage] path`,
  `[bar.network] interface` and `offline` text, `[bar.battery] name`. A
  placeholder the module does not have, or a module listed twice, is an
  error with its line.
- CPU, RAM, storage and battery have a `warn` level and turn the new
  `bar_warning` colour past it; the network module shows `NET offline`
  in that colour without a connection. A machine without a battery
  leaves the battery module out.
- The system modules read `/proc`, `/sys` and the file system every
  `[bar] interval` seconds (default 2). New colours `cpu`, `ram`,
  `storage`, `network`, `battery` and `bar_warning`.
- `[bar] separator` puts text such as `|` between modules on one side.
- `Ctrl-a R` applies all of `[bar]` live.
- Breaking: `top_bar`, `workspaces`, `mode_indicator`, `clock` and
  `clock_format` under `[desktop]` are gone. Use `[bar] show`, the
  `left`/`center`/`right` lists and `[bar.clock] format`. An old config
  stops with an error that points to `[bar]`; delete those lines from
  `[desktop]`, or move your config aside so termos writes a new one.
- With the `workspaces` module left out, the shortcut bar lists the
  workspaces in use, as it does with the top bar hidden.

## 0.0.9: colour schemes, black-and-white mode, more apps, config reload

- Colour schemes: the colours now live in their own files,
  `~/.config/termos/colors/<name>.toml`, and `scheme = "<name>"` under
  `[colors]` picks one. Keep as many as you like and switch with one
  line. A scheme file only needs the entries it changes. Entries under
  `[colors]` itself still work and win over the scheme.
- Reload the config without restarting: `Ctrl-a R` (new `reload_config`
  key, listed in `Ctrl-a ?`) reads config.toml, its colour scheme and
  the wallpaper again and applies them, keeping every window. Keys,
  colours, bars, clock, menus and launcher apps all change live; only
  `[session] shell` needs a restart. A mistake shows on the shortcut bar
  with its line and keeps the old settings.
- termos writes two schemes to `colors/` on its first run, or when that
  directory is missing (so existing setups get them too), and never
  replaces them: `default` (the colours so far) and `black-white`.
- `black-white`: a mode with no colour, only bold, reverse video, black,
  white and grey. The focused window, the workspace on screen and the
  picked menu line are reversed; workspaces with windows are bold,
  empty ones grey.
- A scheme that does not exist, or a mistake in a scheme file, is an
  error that names the file and the line, before termos takes the screen.
- The launcher's default list grew from 10 to 39 apps: system monitors
  (glances, nvtop), disk usage (ncdu, gdu), file managers (yazi, lf, nnn,
  vifm), editors (micro, Helix, Emacs), git (lazygit, tig), lazydocker,
  k9s, Lynx, newsboat, mail (NeoMutt, aerc), chat (WeeChat, Irssi), music
  (cmus, ncmpcpp), volume (pulsemixer, alsamixer), nmtui, bluetuith,
  calcurse and bc. Uninstalled ones stay hidden.
- Upgrading: a config.toml from before 0.0.9 lists every colour under
  `[colors]`, which overrides any scheme. Delete those lines (keep
  `[colors]`) and add `scheme = "black-white"`, or compare with
  `termos --default-config`. A config that sets its own `apps` list keeps
  it; copy new apps from `termos --default-config`.

## 0.0.8: hideable shortcut bar, mode indicator, help menu

- `bottom_bar = false` under `[desktop]` hides the shortcut bar
  completely; the windows get its line. A config error still shows there
  until the next key, then the bar goes again.
- A mode indicator on the top bar shows `TOGGLE MODE`, `RESIZE`,
  `SEND TO` or `Ctrl-a ...` while termos takes your keys. `mode_indicator`
  under `[desktop]` puts it on the left, in the middle (the default) or
  on the right, or `"off"`. Its colour is `mode` under `[colors]`.
- Help menu: `Ctrl-a ?` lists every key binding from the config with what
  it does; type to find a command or a key. New `help` key and `[help]`
  table (`width`, `height`, `colors`). The shortcut bar lists it as
  `? keys`.

## 0.0.7: clock on the top bar

- The top bar shows a clock, on the right by default. It reads the
  system time zone (or `$TZ`) and turns over on the second.
- The workspaces and the clock each go on the left, in the middle or on
  the right of the top bar, or are left out: `workspaces` and `clock`
  under `[desktop]` take `"left"`, `"center"` (or `"middle"`), `"right"`
  or `"off"`. Two things in the same place sit side by side. When the bar
  is too narrow, the right side stays whole and the middle goes first.
- `clock_format` under `[desktop]` sets how the clock reads, in
  `strftime` style; the default `"%a %d %b  %H:%M"` reads
  `Thu 03 Dec  14:05`. A format termos cannot read is a config error
  with its line.
- New `clock` colour under `[colors]` (default bold, on the top bar's
  colours).

## 0.0.6: system service

- termos can start when you log in on a TTY: `sudo termos-service enable
  tty3` keeps the normal login prompt there, lists the TTY in
  `/etc/termos/login-ttys`, and `/etc/profile.d/termos.sh` starts termos
  after you log in with your user name and password (not for root, not
  over SSH, not on other TTYs). Quitting termos logs you out.
- Or logged in already at boot: `sudo termos-service enable tty3
  --autologin USER` uses `termos@.service`, a systemd template unit that
  runs termos as that user in a proper login session (PAM and logind),
  never as root, in place of the login prompt. `--now` starts it straight
  away, `--switch` shows that TTY when termos starts, so a machine boots
  straight into it. `disable` and `status` cover both forms.
- Quitting termos under the service gives the TTY back to the login
  prompt. A crash restarts termos; after 3 crashes in a minute the login
  prompt comes back instead, so a broken termos cannot lock you out.
- `--session`: a broken config file shows its error on the bottom bar and
  termos starts with the defaults, instead of stopping. On by itself when
  termos is a login shell, and in the systemd unit.
- termos works as a login shell (`chsh -s /usr/bin/termos`): windows run
  a real shell, never termos again. New `[session] shell` setting picks
  it (empty: `$SHELL`, or `/bin/bash` when `$SHELL` is termos). As a
  session, windows open in your home directory when termos starts in `/`.
- New `redraw` key (`Ctrl-l` after the prefix) draws the whole screen
  again, for when kernel messages wrote over it on the console.
- A `.deb` package: `cargo deb` builds it with `termos`, `termos-service`,
  the unit and the docs, and adds termos to `/etc/shells`. CI builds it on
  every pull request.
- The README covers the three ways to start termos at login: the service,
  the login shell and `~/.bash_profile`.

## 0.0.5: menus

- Power menu: `Ctrl-a p` lists Log out (quits termos), Suspend, Reboot
  and Shut down (via `systemctl`). Log out, Reboot and Shut down ask
  `y/n` first. The items come from `[power] items`, each running a
  command in the background, in a window, or quitting termos, with
  `confirm = true` to ask first; items whose program is missing are left
  out.
- Windows menu: `Ctrl-a w` lists every window on every workspace; type
  part of a title and Enter switches to its workspace and focuses it.
- Every menu has its own key, its own table (`[launcher]`, `[power]`,
  `[windows]`) with `width`, `height` and `icons`, and its own `colors`
  that replace the shared `menu*` colours for that menu.

- App launcher: `Ctrl-a Space` (or `Ctrl-a d`) opens a menu of apps in
  the middle of the screen. Type to filter it (best matches first),
  `Up`/`Down` to pick, `Enter` to open the app in a new window, `Esc` to
  close it. Toggle mode turns off after an app opens, so typing goes to
  it. The shortcut bar shows the menu's keys while it is open.
- The apps come from `[launcher] apps` in the config, each a name, a
  command (a string or a list; `""` is your shell), an optional
  description and `float = true` to open it floating. The default list
  is a shell, htop, btop, top, Midnight Commander, ranger, nano, Vim,
  Neovim and w3m; apps that are not installed are left out
  (`hide_missing`).
- While typing, the menu also lists every program on `$PATH` and offers
  to run exactly what was typed (`path_commands`). A program that does
  not exist shows an error in the menu.
- Menu size: `width` and `height` under `[launcher]` take a number of
  cells (`60`), a share of the screen (`"50%"`) or `"auto"` to fit. Every
  menu gets these two settings in its own table.
- Icons: ASCII art in `~/.config/termos/icons/<app>.txt` (the app's name,
  the name in lower case with dashes, or its program) shows beside the
  list for the picked app. Big icons are cut evenly to fit, and control
  characters are dropped. `[launcher] icons` sets another directory, `""`
  turns icons off; `menu_icon` under `[colors]` colours them.
- A menu framework (`src/menu/`) that all three menus are built on: a
  menu is a title and items with actions, and shares filtering, keys,
  scrolling, `y/n` confirmation, icons, size, colours and drawing (plain
  ASCII on a bare TTY). New menus need only their items.
- New config: the `launcher`, `power` and `windows` keys under `[keys]`,
  the `[launcher]`, `[power]` and `[windows]` tables,
  and the colours `menu`, `menu_border`, `menu_title`, `menu_selected`,
  `menu_detail`, `menu_error` and `menu_icon`. A config file from 0.0.4 keeps working
  and gets these at their defaults.

## 0.0.4: window controls

- Move windows: `Ctrl-a` then `H` `J` `K` `L` (or `Shift`-arrows) swaps
  a tiled window with its neighbour that way, or moves a floating window
  a step.
- Resize mode: `Ctrl-a r`, then `l`/`j` (or `Right`/`Down`) make the
  focused window wider or taller and `h`/`k` (or `Left`/`Up`) narrower or
  shorter, as often as you like. Any other key, such as `Esc`, ends it.
  Splits now keep their sizes; new windows in a resized split get an
  average share.
- Zoom: `Ctrl-a z` fills the screen with the focused window, and again
  goes back. While zoomed, `o`/`Tab` flips through the windows one at a
  time; other window commands end the zoom.
- Floating windows: `Ctrl-a f` lifts the focused window out of the tiling
  into a centred window drawn above the others, and back. Floating
  windows move and resize freely and stay on screen when it shrinks.
  `Tab` cycles through tiled and floating windows alike.
- Workspaces 1 to 9: `Ctrl-a 1` ... `Ctrl-a 9` switches, and `Ctrl-a m`
  then a number sends the focused window there. Windows on other
  workspaces keep running.
- A workspace bar along the top lists workspaces 1 to 9, coloured by
  state: the one on screen (black on cyan), ones with windows (bold
  yellow) and empty ones (black), all on blue by default and plain ASCII,
  so it reads on a bare TTY. `[desktop] top_bar = false` turns it off;
  the shortcut bar then lists the workspaces in use on its right.
- The shortcut bar lists the new keys, shows `zoom` while zoomed, and
  changes to the resize or send-to keys in those modes.
- Toggle mode, now the default: `Ctrl-a` turns it on, and every key is a
  command without `Ctrl-a` first (`h` `j` `k` `l`, `H` `J` `K` `L`, `z`,
  `1`-`9` ... one after another) until `Ctrl-a` or `Esc` turns it off. Keys that are
  not bound do nothing instead of reaching the app. The bar shows
  `TOGGLE MODE` and `Esc leave`, and resize mode or send-to started from it
  come back to it. `prefix_toggles = false` under `[keys]` brings back the
  0.0.3 behaviour, where `Ctrl-a` takes one key; toggle mode is then
  `Ctrl-a t` (`command_mode`). In toggle mode `a` sends `Ctrl-a` to the
  app.
- termos starts on an empty desktop instead of opening a shell (give it
  a command, as in `termos -- htop`, to start with that in a window), and
  keeps running when the last window closes. `Ctrl-a q` quits.
- ASCII wallpaper: the empty desktop shows the text from
  `~/.config/termos/wallpaper.txt` (set `[desktop] wallpaper` to use
  another file), centred, and cut evenly on all sides when the screen is
  smaller than the picture. Without the file it shows `termos`. It also
  shows behind floating windows when nothing is tiled.
  Its colour is `wallpaper` under `[colors]` (for the whole picture).
  termos never rewrites an existing config file, so a file made by 0.0.3
  does not list the new settings: add them by hand, or move the file away
  and start termos to get a fresh one (`termos --default-config` prints
  it).
- New config keys: `move_left`, `move_down`, `move_up`, `move_right`,
  `resize`, `zoom`, `toggle_floating`, `workspaces` (a list, one key per
  workspace), `send_to_workspace`, `command_mode` and `prefix_toggles`;
  new colours `top_bar`, `workspace_empty`, `workspace_occupied`,
  `workspace_active` and `wallpaper`; and `[desktop] wallpaper` and
  `top_bar`. All are
  in the default config. An existing config
  file keeps working and gets the new keys at their defaults.

## 0.0.3: configuration

- A config file at `~/.config/termos/config.toml` (or
  `$XDG_CONFIG_HOME/termos/config.toml`) sets the colours of frames,
  titles, the prefix badge and the shortcut bar, and every key binding,
  including the prefix key (still `Ctrl-a` by default). Every setting is
  optional; with the defaults termos looks and works as before.
- On first run termos writes the commented default config to that path,
  creating the directory. It never overwrites an existing file.
- Keys are written like `x`, `Enter`, `Ctrl-b`, `Alt-Left`, `Shift-Tab` or
  `F5`, one per command or a list. Colours are names (`cyan`,
  `light-blue`), palette numbers, or `#rrggbb`, fitted to what the
  terminal can show.
- A mistake in the file (bad TOML, an unknown setting, key or colour, or
  one key bound to two commands) stops termos before it takes over the
  screen, with the file, line and column and what is wrong.
- New options: `--config FILE`, `--check-config`, and `--default-config`,
  which prints a commented example (also in `config.example.toml`).
- The shortcut bar and the title badge show the configured keys.
- Uppercase keys can be bound on their own: `Q` and `q` are different.
- A shortcut bar along the bottom of the screen lists the keys that follow
  `Ctrl-a`, and lights up while `Ctrl-a` waits for its key. It uses plain
  ASCII and the basic colours, so it looks the same on a bare TTY.

## 0.0.2: tiling

- Many windows at once, each running its own program in its own PTY.
- i3-style split tree: a new window splits the focused one along its
  longer side; closing a window gives its space back.
- Keys after `Ctrl-a`: `Enter`/`c` new window, `x` close, `h` `j` `k` `l`
  (or arrows) move focus, `o`/`Tab` next window, `v` flip split direction.
- New windows open in the focused window's working directory.
- Every window has a frame whose top edge is its title bar (the app's
  title, else the program name). The focused window is bold and cyan with
  a reversed title, so it stands out on an 8-colour console too.
- Unicode or ASCII frames, chosen from the locale or `TERMOS_BORDERS`.
- The title bar shows when `Ctrl-a` is waiting for its key.
- termos exits when the last window closes, with that program's exit code.

## 0.0.1: one window

- One program in a PTY, drawn through alacritty_terminal, with colour
  fitting for the Linux console and emulators, clean exit on signals and
  panics, and `Ctrl-a q` to quit.
