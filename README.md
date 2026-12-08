# termos

**A keyboard-first window manager for terminal apps, written in Rust.**

```
      %@@:                                                                               
     :@@%.                                                                               
 -@@@@@@@@@@@@:   .*%@@@@@#:    .@@@-#@@@@#.  .@@*@@@++@@@+.   :#@@@@@@+.    .*@@@@@@@#. 
 -+++@@@*++++=   -@@#:..-@@@-   :@@@#=-+@@@*. #@@-.*@@..@@%.  *@@%=-=%@@#.  :@@@=...+@@%.
    :@@@.       :@@@.   .%@@-  .*@@*.   =@@*..@@@..#@+ .@@#. =@@#.   .@@#.  =@@%-..      
    =@@#        +@@@@@@@@@%-   .%@@:    .... -@@+ .@@= +@@- .#@@=    +@@*.  .*@@@@@@@@+  
    *@@-        *@@:           :@@@          +@@. -@@..*@@. :%@@.   .%@@-       ...-@@@: 
    %@@=::::.   *@@+. .:%@%.   =@@*          #@%  @@%..%@*  :%@@+..:#@@#.  *@@*.  .-@@%. 
    -@@@@@@@:   .*@@@@@@@*.   .#@@:         .@@+ .@@- :@@=   .%@@@@@@%-.   .#@@@@@@@@#.  
```

termos runs each terminal (TUI) program in its own PTY and shows it in a
tiled or floating window. It works inside any terminal emulator and on a
bare Linux TTY, with no X11 or Wayland.

![termos with btop, yazi and fastfetch in the master layout, purple scheme](docs/screenshots/tiling.png)

![The default termos wallpaper with the logo and version](docs/screenshots/wallpaper.png)

> **Beta:** termos is in public beta (0.3.13). It is used daily on
> Ubuntu, but expect rough edges, and the config format may still change
> before 1.0. Please report bugs in
> [Issues](https://github.com/GermanEmpire/termos/issues).

## Features

- **Tiling and floating windows** you move, resize, zoom and float from the keyboard
- **Layouts per workspace**: i3-style split tree, master and stack (dwm-style, resizable master area), grid and monocle; `Ctrl-a e` cycles them
- **Mouse support**: click to focus, drag to move and resize windows (tiled too), wheel scrollback, clickable bar (each module's clicks and wheel configurable) and menus; apps like vim and htop get the mouse too; on a bare TTY through gpm
- **Scrollback, copy and paste**: a vi-style copy mode with search, mouse selection (double click: word, triple: line), middle-click paste, bracketed paste; copies to the desktop clipboard or over OSC 52, and works on a bare TTY too
- **Nine workspaces**, with a key to send a window to any of them
- **Menus**: app launcher, window switcher, power menu, a help menu with every key, and a settings menu that saves to the config file
- **A modular top bar**: workspaces, mode, clock, CPU, CPU temperature, RAM, storage, network, battery, volume and screen brightness
- **Display off and suspend when idle**, with a countdown popup, on battery sooner
- **Notification popups** for battery low, charger, network, volume, brightness and config reloads
- **One config file** with live reload, and ten built-in colour schemes, and your own RGB base colours on a bare TTY
- **Console friendly**: 16-colour fallback, ASCII borders, a configurable TTY font and size.

## Install

The install script picks the right package for your system from the
newest release (`.deb`, `.rpm`, Arch package, or else the static binary),
checks its SHA256 checksum and installs it:

```sh
curl -fsSL https://raw.githubusercontent.com/GermanEmpire/termos/main/install.sh | sh
```

It asks before it adds the optional programs (gpm for the mouse on a bare
TTY; cage, foot and wlr-randr for the login screen session) and before
it starts termos on a TTY. Run it again to update. Options go after
`sh -s --`, for example:

```sh
curl -fsSL https://raw.githubusercontent.com/GermanEmpire/termos/main/install.sh | sh -s -- --source       # build with cargo instead
curl -fsSL https://raw.githubusercontent.com/GermanEmpire/termos/main/install.sh | sh -s -- --uninstall    # remove termos again
```

`--help` lists the rest (`--version`, `--method`, `--extras`,
`--enable tty3`, `--yes`). Or install a package by hand: download it from the
[releases page](https://github.com/GermanEmpire/termos/releases).

**Ubuntu or Debian (amd64):**

```sh
sudo apt install ./termos_<version>_amd64.deb
```

**Fedora, openSUSE or RHEL-like (x86_64):**

```sh
sudo dnf install ./termos-<version>.x86_64.rpm
```

**Arch Linux (x86_64):**

```sh
sudo pacman -U ./termos-<version>-1-x86_64.pkg.tar.zst
```

or build it with `makepkg -si` in `packaging/arch/termos` (or
`termos-git` for the latest main); see [docs/packaging.md](docs/packaging.md).

**Any x86_64 Linux:** unpack `termos-<version>-x86_64-linux-musl.tar.gz`, a
static binary with no dependencies, and run `./termos`.

**From source**, with a current Rust from [rustup](https://rustup.rs)
(Ubuntu's apt `cargo` is too old):

```sh
git clone https://github.com/GermanEmpire/termos
cd termos
cargo build --release
./target/release/termos
```

`cargo deb` ([cargo-deb](https://crates.io/crates/cargo-deb)) builds the `.deb`, and
`cargo generate-rpm` ([cargo-generate-rpm](https://crates.io/crates/cargo-generate-rpm))
the `.rpm` after a release build.

## Quick start

```sh
termos            # start on the empty desktop
termos -- htop    # start with a program in the first window
```

Press `Ctrl-a` to turn on **toggle mode**: every key is then a termos
command, so you can press several in a row. `Ctrl-a` or `Esc` turns it
off and keys go to your apps again. The bar at the bottom lists the keys.

| Key | Action |
| --- | --- |
| `Enter` | New window (your shell) |
| `Space` | App launcher |
| `w` | Jump to any window |
| `p` | Power menu: log out, suspend, reboot, shut down |
| `?` | Help: every key and what it does |
| `q` | Close the focused window |
| `h` `j` `k` `l` / arrows | Move focus |
| `H` `J` `K` `L` | Move the focused window |
| `r` | Resize mode (`h` `j` `k` `l`, any other key ends it) |
| `z` / `f` | Zoom / float the focused window |
| `v` | Flip the split between side by side and stacked |
| `1`-`9` | Show a workspace |
| `m`, then `1`-`9` | Send the window to a workspace |
| `+` `-` `M` | Volume up, down, mute |
| `>` `<` | Screen brighter, darker |
| `R` | Reload the config |
| `Ctrl-l` | Redraw the screen |
| `Q` | Quit termos |
| `a` | Send `Ctrl-a` to the app |

termos keeps running when the last window closes, so quit with
`Ctrl-a Q`. All keys: [docs/keys.md](docs/keys.md).

## Configuration

termos creates `~/.config/termos/config.toml` on its first start, with
every setting commented out. Change any key, colour, bar module or menu,
then press `Ctrl-a R` to apply it without closing a window.

```toml
[keys]
prefix = "Ctrl-b"           # tmux-style prefix instead of Ctrl-a

[colors]
scheme = "magenta"          # blue (default), magenta, gray, onedark, nord, gruvbox, dracula, catppuccin, tokyonight, classic

[bar]
left = ["workspaces", "mode"]
center = []
right = ["volume", "battery", "clock"]

[console]
size = 32                   # bigger text on a bare TTY (Terminus 32 px)
```

`termos --check-config` checks the file without starting termos. The
full reference is in [docs/configuration.md](docs/configuration.md).

## On a bare TTY

The same desktop on the Linux console, with no X11 or Wayland: square
borders, a text-only top bar and the key hints at the bottom.

![termos on a bare TTY with btop, ranger and fastfetch tiled](docs/screenshots/tty-tiling.png)

![The termos wallpaper on a bare TTY](docs/screenshots/tty-wallpaper.png)

## Start termos at login

With the `.deb`, `.rpm` or Arch package installed, pick a TTY:

```sh
sudo termos-service enable tty3 --now                    # normal login prompt, then termos (--now: go there now)
sudo termos-service enable tty3 --autologin YOUR_USER    # boot straight into termos
sudo termos-service disable tty3                         # back to the plain login prompt
```

It never runs as root, and after repeated crashes the login prompt comes
back, so you are never locked out.

On a desktop, termos can also be a session on the graphical login screen
(GDM, SDDM, LightDM), next to Ubuntu or GNOME. That one needs two extra
programs the package doesn't pull in: `sudo apt install cage foot` (or
`sudo dnf install cage foot`, `sudo pacman -S cage foot`). Then log out and pick **termos** in the
session list; it runs fullscreen in the terminal. Or pick **termos (TTY)**
(GDM, SDDM): termos on the console itself, as after a TTY login, with
nothing extra to install. On a TTY you need nothing extra.

Other ways (login shell, shell profile) and the details are in
[docs/login.md](docs/login.md).

## Documentation

- [Keys](docs/keys.md): every key binding, toggle mode, floating and zoom
- [Configuration](docs/configuration.md): config file, colour schemes, top bar, menus, launcher, wallpaper, TTY font
- [Starting at login](docs/login.md): the systemd service, login shell and profile setups
- [Packaging](docs/packaging.md): the Arch Linux PKGBUILDs, makepkg and the AUR
- [Architecture](docs/architecture.md): how the code fits together, and tests
- [Changelog](CHANGELOG.md)

## License

termos is free software under the [GNU General Public License v3.0](LICENSE)
or (at your option) any later version.
