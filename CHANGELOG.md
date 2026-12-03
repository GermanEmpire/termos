# Changelog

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
