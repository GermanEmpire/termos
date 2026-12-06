# Starting termos at login

There are three ways to have termos start when you log in on a TTY. The
systemd service is the one to use; the other two need no root. A fourth
puts termos on the graphical login screen (GDM, SDDM, LightDM), next to
Ubuntu or GNOME.

## Install

Install termos with the install script (see the
[README](../README.md#install)), or the `.deb`, `.rpm` or Arch package from the
[releases page](https://github.com/GermanEmpire/termos/releases). Each
holds `termos`, `termos-service`, the systemd unit and the login hook
`/etc/profile.d/termos.sh`. To build the package yourself on Ubuntu or
Debian:

```sh
cargo install cargo-deb      # once
cargo deb
sudo apt install ./target/debian/termos_*_amd64.deb
```

On Fedora, openSUSE or RHEL-like systems:

```sh
cargo install cargo-generate-rpm      # once
cargo build --release
cargo generate-rpm -s 'version = "0.2.0~beta.1"'   # RPM versions use ~ for -
sudo dnf install ./target/generate-rpm/termos-*.rpm
```

On Arch Linux, build and install the package with `makepkg` (details in
[packaging.md](packaging.md)):

```sh
cd packaging/arch/termos      # or termos-git for the latest main
makepkg -si
```

Elsewhere, copy the files by hand:

```sh
cargo build --release
sudo install -m755 target/release/termos packaging/termos-service /usr/bin/
sudo install -m644 packaging/systemd/termos@.service /usr/lib/systemd/system/
sudo install -m644 packaging/profile.d/termos.sh /etc/profile.d/
sudo systemctl daemon-reload
```

## 1. On a TTY at boot, logged in or after the login prompt (recommended)

`termos-service` sets a TTY up one of two ways:

| | Command | On that TTY |
| --- | --- | --- |
| Normal login (default) | `sudo termos-service enable tty3 [--now] [--switch]` | the usual login prompt; whoever logs in gets termos |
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
breaks). It works whatever the login shell: bash, sh, dash and ksh read
the hook through `/etc/profile`, zsh through a line `enable` adds to the
system zprofile (`/etc/zsh/zprofile` on Debian and Ubuntu, `/etc/zprofile`
on Fedora), and fish through `/usr/share/fish/vendor_conf.d/termos.fish`.
If you install zsh later, run `enable` again to add the zsh line.

`--now` shows the login prompt on that TTY right away, switching the
screen there (also from a terminal window on your desktop). `--switch`
shows it at every boot too, so the machine boots to that login prompt.
If you are logged in on that TTY while you run `enable`, log out there
and in again to get termos.

Nothing happens after logging in? `termos-service status` warns about a
missing hook or an unreadable `/etc/termos/login-ttys`. Check that
`tty` prints the TTY you enabled, and that `echo $TERMOS` prints nothing
(it is set only inside termos).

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

## 2. As your login shell

Log in on any TTY and termos starts instead of bash:

```sh
chsh -s /usr/bin/termos
```

The package adds termos to `/etc/shells` (which `chsh` requires); after a
manual install run `sudo add-shell /usr/bin/termos` first. Windows still
run a real shell: `/bin/bash`, or the one set in `[session] shell`.
Quitting termos logs you out. This changes the shell for SSH logins too;
if you do not want that, use way 3.

## 3. From your shell profile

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

## 4. On the graphical login screen

The package installs `/usr/share/wayland-sessions/termos.desktop`, so
termos shows up as a session on the login screen, like GNOME or Sway. A
login screen starts graphical sessions, so termos runs fullscreen in a
terminal emulator inside [cage](https://github.com/cage-kiosk/cage), a
compositor that shows one program and nothing else. termos itself, and
every TTY setup above, need nothing extra; only this session needs cage
and a terminal, which the package suggests but doesn't install:

```sh
sudo apt install cage foot wlr-randr    # Debian, Ubuntu
sudo dnf install cage foot wlr-randr    # Fedora
sudo pacman -S cage foot wlr-randr      # Arch
```

Then log out. On the login screen, click your name, then the gear (GDM,
bottom right) or the session list (SDDM, LightDM), pick **termos**, and
log in. The session is listed only while cage is installed.

- Quitting termos (`Ctrl-a Q`, or Log out in the power menu) ends the
  session and the login screen comes back. Suspend, reboot and shut down
  in the power menu work as on the desktop.
- Any of foot, alacritty, kitty, wezterm or xterm works (the first one
  installed, in that order); `[graphical]` in the config picks one, and
  its font and size (see the [configuration](configuration.md#login-screen-session)).
  In the settings menu, `Ctrl-a s`, Login screen session.
- The colour scheme colours the whole terminal, as on a TTY: its
  `[console]` colours become the terminal's 16 colours, background and
  text colour, and switching schemes (settings menu, `Ctrl-a R`)
  recolours every window at once. `[colors.console] enable = false`
  keeps the terminal's own colours.
- The keyboard layout is the system's, unless `[graphical]
  keyboard_layout` says otherwise.
- The screen resolution and scale are the screen's own, unless
  `[graphical] resolution` and `scale` say otherwise (see the
  [configuration](configuration.md#login-screen-session)); they need
  `wlr-randr` (`sudo apt install wlr-randr`) and change at once from the
  settings menu.
- `Ctrl-Alt-F1` to `F12` switch TTYs as on the desktop.
- Unlike the TTY setups, here termos has the terminal's fonts (any size,
  every character), true colour, and the mouse without gpm. termos's
  idle suspend works as on a TTY; turning the display off does not (cage
  has no way to).
- GDM lists Wayland sessions only when it runs on Wayland itself, which is
  the default on Ubuntu. If termos is missing there although cage is
  installed, check that `/etc/gdm3/custom.conf` doesn't say
  `WaylandEnable=false` (some NVIDIA setups do).
- No 3D acceleration (a virtual machine without it, or a missing
  graphics driver): termos starts cage again with software rendering, so
  the session still comes up. `[graphical] renderer` (settings menu,
  Login screen session, Renderer) picks one renderer instead.
- It didn't start? The messages are in `journalctl --user -b` (or
  `~/.local/share/sddm/wayland-session.log` with SDDM). To try it from a
  TTY, log in there and run `termos --graphical-session`.

Without the package: `sudo install -m644
packaging/wayland-sessions/termos.desktop /usr/share/wayland-sessions/`
(and change its `Exec=` line if termos is not in `/usr/bin`).

### termos (TTY): the console, from the login screen

The package also installs `/usr/share/wayland-sessions/termos-tty.desktop`,
listed on the login screen as **termos (TTY)**. It runs termos straight on
the console, exactly as after a TTY login: no cage, no terminal emulator,
nothing extra to install. Pick it the same way as the termos session.

- The login screen gives the session its own TTY (usually tty2) and
  switches to it; `termos --tty-session` turns that TTY back from graphics
  to text mode, turns the keyboard on and lets `Ctrl-Alt-F1` to `F12`
  switch TTYs as usual, then starts termos on it.
- Everything is as on a TTY: the console font and colours (`[console]`,
  settings menu: Console (bare TTY)), the mouse through gpm, turning the
  display off when idle, idle suspend.
- Quitting termos (`Ctrl-a Q`, or Log out in the power menu) ends the
  session and the login screen comes back.
- Works with GDM, SDDM and ly (where it is listed as termos (TTY) with
  a wayland tag, because that is the folder ly reads it from; it runs on
  the console all the same, and on kmscon too when ly uses it). LightDM
  doesn't, and a user can't open a TTY by itself, so there termos (TTY)
  goes straight back to the login screen; use a TTY login instead
  (`sudo termos-service enable tty3`).
- It is a Wayland session entry (that is where login screens look for
  sessions without X), so GDM shows it only when Wayland isn't turned off
  (`WaylandEnable=false` in `/etc/gdm3/custom.conf`).
- Not listed? Check that `/usr/share/wayland-sessions/termos-tty.desktop`
  exists: it comes with termos 0.3.12 and later (`termos --version`).
  ly reads the folder set by `waylandsessions` in `/etc/ly/config.ini`.
- It didn't start? `journalctl --user -b | grep termos` shows why. From a
  TTY, `termos --tty-session` runs it the same way.

Without the package: `sudo install -m644
packaging/wayland-sessions/termos-tty.desktop /usr/share/wayland-sessions/`.

## Moving between TTYs

`Ctrl-Alt-F1` to `F12` switch TTYs as always: the kernel handles them
before termos sees them. Programs in termos keep running while you are
away. If anything (such as a kernel message) draws over termos, `Ctrl-a`
then `Ctrl-l` draws the screen again.

After a suspend, termos draws the whole screen again by itself as the
machine wakes, and again 2, 5 and 10 seconds later, wiping the messages
the kernel and systemd print on the console while going to sleep and
waking up.
