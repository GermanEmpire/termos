# Changelog

## Unreleased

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
