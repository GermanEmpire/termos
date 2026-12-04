//! Scrollback, copy and paste: `[scrollback]` and `[clipboard]` in the
//! config, copy mode's keys, and getting copied text out to the desktop's
//! clipboard (wl-copy, xclip, xsel) or the host terminal's (OSC 52).
//!
//! termos keeps its own clipboard too, so copy and paste work on a bare
//! Linux TTY, where there is no other.

use std::io::{Read, Write};
use std::process::{Command as Process, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use alacritty_terminal::index::Direction;
use alacritty_terminal::selection::SelectionType;
use alacritty_terminal::vi_mode::ViMotion;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use serde::Deserialize;

use crate::pane::Pane;

/// `[scrollback]`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ScrollbackConfig {
    /// Lines of history each window keeps.
    pub lines: usize,
    /// Shift-PageUp and Shift-PageDown scroll the focused window's
    /// history without the prefix, as in most terminals.
    pub page_keys: bool,
}

impl Default for ScrollbackConfig {
    fn default() -> Self {
        Self {
            lines: crate::pane::SCROLLBACK,
            page_keys: true,
        }
    }
}

impl ScrollbackConfig {
    pub fn check(&self) -> anyhow::Result<()> {
        if self.lines > 1_000_000 {
            anyhow::bail!("[scrollback] lines must be 0 to 1000000");
        }
        Ok(())
    }
}

/// `[clipboard]`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ClipboardConfig {
    /// Copy a mouse selection as soon as the button comes up.
    pub copy_on_select: bool,
    /// A middle click in a window pastes.
    pub middle_click_paste: bool,
    /// Also copy to the desktop's clipboard, and paste from it, when
    /// termos runs on a desktop (wl-copy / xclip / xsel).
    pub system: bool,
    /// The program that takes copied text on its input. Empty: wl-copy on
    /// Wayland, else xclip or xsel on X.
    pub copy_command: Vec<String>,
    /// The program that prints the clipboard. Empty: wl-paste on Wayland,
    /// else xclip or xsel on X.
    pub paste_command: Vec<String>,
    /// Also send copied text to the host terminal with OSC 52, so it
    /// reaches your desktop's clipboard over SSH too (not on a bare TTY).
    pub osc52: bool,
    /// Let apps in windows copy to the clipboard with OSC 52 (vim, tmux,
    /// ...). They can never read it.
    pub app_copy: bool,
    /// Wrap pasted text in bracketed paste marks for apps that ask, so a
    /// shell does not run pasted lines on its own.
    pub bracketed_paste: bool,
}

impl Default for ClipboardConfig {
    fn default() -> Self {
        Self {
            copy_on_select: true,
            middle_click_paste: true,
            system: true,
            copy_command: Vec::new(),
            paste_command: Vec::new(),
            osc52: true,
            app_copy: true,
            bracketed_paste: true,
        }
    }
}

// ---------------------------------------------------------------------------
// Copy mode keys

/// What a key in copy mode came to.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Keep going (redraw).
    Stay,
    /// Nothing to do there: ring the bell.
    Bell,
    /// Copy this and leave copy mode.
    Copy(String),
    /// Leave copy mode.
    Leave,
}

/// Handle a key in copy mode. The keys are vi's, with the arrows, Home,
/// End, PageUp and PageDown too:
///
/// - `h` `j` `k` `l`, `w` `b` `e` (`W` `B` `E`), `0` `^` `$`, `H` `M` `L`,
///   `{` `}`, `%`, `g` (top), `G` (bottom), `Ctrl-u`/`Ctrl-d` half a page,
///   `Ctrl-b`/`Ctrl-f` a page, `Ctrl-y`/`Ctrl-e` a line
/// - `v` (or Space) select, `V` select lines, `Ctrl-v` a block
/// - `y` or Enter copy and leave (the cursor's line when nothing is
///   selected), `/` `?` search, `n` `N` next match
/// - `Esc` drop the selection, or leave; `q` or `Ctrl-c` leave
pub fn key(pane: &mut Pane, key: &KeyEvent) -> Outcome {
    if key.kind == KeyEventKind::Release {
        return Outcome::Stay;
    }
    if pane.copy_state().is_some_and(|c| c.prompt.is_some()) {
        return prompt_key(pane, key);
    }
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let rows = i32::from(pane.size().rows);
    let half = (rows / 2).max(1);
    use ViMotion as M;
    let motion = match key.code {
        KeyCode::Char(c) if ctrl => {
            match c.to_ascii_lowercase() {
                'u' => pane.page(half),
                'd' => pane.page(-half),
                'b' => pane.page(rows),
                'f' => pane.page(-rows),
                'y' => pane.page(1),
                'e' => pane.page(-1),
                'v' => pane.toggle_selection(SelectionType::Block),
                'c' => return Outcome::Leave,
                _ => return Outcome::Stay,
            }
            return Outcome::Stay;
        }
        KeyCode::Char(c) => match c {
            'h' => M::Left,
            'j' => M::Down,
            'k' => M::Up,
            'l' => M::Right,
            'w' => M::SemanticRight,
            'b' => M::SemanticLeft,
            'e' => M::SemanticRightEnd,
            'W' => M::WordRight,
            'B' => M::WordLeft,
            'E' => M::WordRightEnd,
            '0' => M::First,
            '^' => M::FirstOccupied,
            '$' => M::Last,
            'H' => M::High,
            'M' => M::Middle,
            'L' => M::Low,
            '{' => M::ParagraphUp,
            '}' => M::ParagraphDown,
            '%' => M::Bracket,
            'g' => {
                pane.goto_top();
                return Outcome::Stay;
            }
            'G' => {
                pane.goto_bottom();
                return Outcome::Stay;
            }
            'v' | ' ' => {
                pane.toggle_selection(SelectionType::Simple);
                return Outcome::Stay;
            }
            'V' => {
                pane.toggle_selection(SelectionType::Lines);
                return Outcome::Stay;
            }
            'y' => return copy(pane),
            '/' | '?' => {
                // As in vi: `/` searches down, `?` up into the history.
                let dir = if c == '/' {
                    Direction::Right
                } else {
                    Direction::Left
                };
                if let Some(state) = pane.copy_state_mut() {
                    state.prompt = Some((String::new(), dir));
                }
                return Outcome::Stay;
            }
            'n' | 'N' => {
                return if pane.search_again(c == 'N') {
                    Outcome::Stay
                } else {
                    Outcome::Bell
                };
            }
            'q' => return Outcome::Leave,
            _ => return Outcome::Stay,
        },
        KeyCode::Left => M::Left,
        KeyCode::Down => M::Down,
        KeyCode::Up => M::Up,
        KeyCode::Right => M::Right,
        KeyCode::Home => M::First,
        KeyCode::End => M::Last,
        KeyCode::PageUp => {
            pane.page(rows);
            return Outcome::Stay;
        }
        KeyCode::PageDown => {
            pane.page(-rows);
            return Outcome::Stay;
        }
        KeyCode::Enter => return copy(pane),
        KeyCode::Esc if pane.has_selection() => {
            pane.clear_selection();
            return Outcome::Stay;
        }
        KeyCode::Esc => return Outcome::Leave,
        _ => return Outcome::Stay,
    };
    pane.motion(motion);
    Outcome::Stay
}

/// `y` or Enter: the selection, or the cursor's line without one.
fn copy(pane: &Pane) -> Outcome {
    let text = pane
        .selection_text()
        .unwrap_or_else(|| pane.cursor_line_text());
    if text.is_empty() {
        Outcome::Bell
    } else {
        Outcome::Copy(text)
    }
}

/// A key while a search is typed after `/` or `?`.
fn prompt_key(pane: &mut Pane, key: &KeyEvent) -> Outcome {
    let Some(state) = pane.copy_state_mut() else {
        return Outcome::Stay;
    };
    let Some((text, dir)) = state.prompt.as_mut() else {
        return Outcome::Stay;
    };
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    match key.code {
        KeyCode::Char('c' | 'g') if ctrl => state.prompt = None,
        KeyCode::Char('u') if ctrl => text.clear(),
        KeyCode::Char(c) if !ctrl => text.push(c),
        KeyCode::Backspace if text.is_empty() => state.prompt = None,
        KeyCode::Backspace => {
            text.pop();
        }
        KeyCode::Esc => state.prompt = None,
        KeyCode::Enter => {
            let (text, dir) = (std::mem::take(text), *dir);
            state.prompt = None;
            // An empty search repeats the last one.
            let found = if text.is_empty() {
                pane.search_again(false)
            } else {
                pane.search(&text, dir)
            };
            return if found { Outcome::Stay } else { Outcome::Bell };
        }
        _ => {}
    }
    Outcome::Stay
}

/// What the window's title bar says in copy mode: `copy`, or the search
/// being typed.
pub fn badge(pane: &Pane) -> Option<String> {
    let state = pane.copy_state()?;
    Some(match &state.prompt {
        Some((text, Direction::Right)) => format!("/{text}_"),
        Some((text, Direction::Left)) => format!("?{text}_"),
        None if pane.has_selection() => "copy: selecting".into(),
        None => "copy".into(),
    })
}

// ---------------------------------------------------------------------------
// The clipboard outside termos

/// OSC 52: put `text` on the host terminal's clipboard.
pub fn osc52(text: &str) -> Vec<u8> {
    let mut out = b"\x1b]52;c;".to_vec();
    out.extend_from_slice(base64(text.as_bytes()).as_bytes());
    out.push(0x07);
    out
}

fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ABC[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Which desktop termos runs on, by its environment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Desktop {
    Wayland,
    X11,
}

fn desktop() -> Option<Desktop> {
    let set = |name: &str| std::env::var_os(name).is_some_and(|v| !v.is_empty());
    if set("WAYLAND_DISPLAY") {
        Some(Desktop::Wayland)
    } else if set("DISPLAY") {
        Some(Desktop::X11)
    } else {
        None
    }
}

/// The program to copy with: the configured one, or the first of the
/// usual ones for this desktop that is installed. `None` on a bare TTY.
fn copy_command(config: &ClipboardConfig) -> Option<Vec<String>> {
    if !config.copy_command.is_empty() {
        return Some(config.copy_command.clone());
    }
    let desktop = desktop()?;
    let choices: &[&[&str]] = match desktop {
        Desktop::Wayland => &[&["wl-copy"]],
        Desktop::X11 => &[
            &["xclip", "-selection", "clipboard", "-in"],
            &["xsel", "--clipboard", "--input"],
        ],
    };
    pick(choices)
}

/// The program that prints the clipboard, as for [`copy_command`].
fn paste_command(config: &ClipboardConfig) -> Option<Vec<String>> {
    if !config.paste_command.is_empty() {
        return Some(config.paste_command.clone());
    }
    let desktop = desktop()?;
    let choices: &[&[&str]] = match desktop {
        Desktop::Wayland => &[&["wl-paste", "--no-newline"]],
        Desktop::X11 => &[
            &["xclip", "-selection", "clipboard", "-out"],
            &["xsel", "--clipboard", "--output"],
        ],
    };
    pick(choices)
}

fn pick(choices: &[&[&str]]) -> Option<Vec<String>> {
    let dirs = crate::menu::launcher::path_dirs();
    choices
        .iter()
        .find(|argv| crate::menu::launcher::installed(argv[0], &dirs))
        .map(|argv| argv.iter().map(|s| s.to_string()).collect())
}

/// Hand `text` to the desktop's clipboard, in the background. Does
/// nothing where there is no desktop or no program for it.
pub fn copy_to_system(config: &ClipboardConfig, text: &str) {
    if !config.system {
        return;
    }
    let Some(argv) = copy_command(config) else {
        return;
    };
    let text = text.to_string();
    thread::spawn(move || {
        let Ok(mut child) = spawn(&argv, true) else {
            return;
        };
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(text.as_bytes());
        }
        // wl-copy and xclip stay around to serve the clipboard; wait so
        // they don't linger as zombies once they go.
        let _ = child.wait();
    });
}

/// Whether pasting asks the desktop's clipboard (else termos's own).
pub fn pastes_from_system(config: &ClipboardConfig) -> bool {
    config.system && paste_command(config).is_some()
}

/// Read the desktop's clipboard in the background and hand the text to
/// `done`, or `None` when that did not work (no program, an error, or no
/// answer within two seconds).
pub fn read_system(config: &ClipboardConfig, done: impl FnOnce(Option<String>) + Send + 'static) {
    let argv = paste_command(config);
    thread::spawn(move || {
        let text = argv.and_then(|argv| run_for_output(&argv, Duration::from_secs(2)));
        done(text);
    });
}

fn spawn(argv: &[String], stdin: bool) -> std::io::Result<std::process::Child> {
    use std::os::unix::process::CommandExt;
    let (program, args) = argv
        .split_first()
        .ok_or_else(|| std::io::Error::other("no command"))?;
    Process::new(program)
        .args(args)
        .stdin(if stdin { Stdio::piped() } else { Stdio::null() })
        .stdout(if stdin { Stdio::null() } else { Stdio::piped() })
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
}

fn run_for_output(argv: &[String], timeout: Duration) -> Option<String> {
    let mut child = spawn(argv, false).ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = thread::spawn(move || {
        let mut out = Vec::new();
        let _ = stdout.read_to_end(&mut out);
        out
    });
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let out = reader.join().ok()?;
                return status
                    .success()
                    .then(|| String::from_utf8_lossy(&out).into_owned());
            }
            Ok(None) if start.elapsed() < timeout => thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pane::Size;

    fn press(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn pane_with(lines: &[&str]) -> Pane {
        let mut pane = Pane::new(Size::new(20, 4));
        let text = lines.join("\r\n");
        pane.feed(text.as_bytes());
        pane
    }

    #[test]
    fn base64_pads() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(osc52("hi"), b"\x1b]52;c;aGk=\x07");
    }

    #[test]
    fn select_a_word_and_copy_it() {
        let mut pane = pane_with(&["hello world"]);
        pane.enter_copy();
        // The cursor starts where the app's was: after "world".
        for c in ['0', 'w', 'v', 'e'] {
            assert_eq!(key(&mut pane, &press(KeyCode::Char(c))), Outcome::Stay);
        }
        assert_eq!(
            key(&mut pane, &press(KeyCode::Char('y'))),
            Outcome::Copy("world".into())
        );
    }

    #[test]
    fn y_without_a_selection_copies_the_line() {
        let mut pane = pane_with(&["first", "second   "]);
        pane.enter_copy();
        key(&mut pane, &press(KeyCode::Char('k')));
        assert_eq!(
            key(&mut pane, &press(KeyCode::Enter)),
            Outcome::Copy("first".into())
        );
    }

    #[test]
    fn line_selection_takes_whole_lines() {
        let mut pane = pane_with(&["one", "two", "three"]);
        pane.enter_copy();
        key(&mut pane, &press(KeyCode::Char('V')));
        key(&mut pane, &press(KeyCode::Char('k')));
        assert_eq!(
            key(&mut pane, &press(KeyCode::Char('y'))),
            Outcome::Copy("two\nthree\n".into())
        );
    }

    #[test]
    fn search_moves_through_the_history() {
        let mut lines: Vec<String> = (0..30).map(|i| format!("line {i}")).collect();
        lines[3] = "needle here".into();
        let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
        let mut pane = pane_with(&refs);
        pane.enter_copy();
        assert_eq!(pane.display_offset(), 0);
        key(&mut pane, &press(KeyCode::Char('?')));
        for c in "needle".chars() {
            key(&mut pane, &press(KeyCode::Char(c)));
        }
        assert_eq!(badge(&pane).as_deref(), Some("?needle_"));
        assert_eq!(key(&mut pane, &press(KeyCode::Enter)), Outcome::Stay);
        // The view went up to the match, and it is highlighted.
        assert!(pane.display_offset() > 0);
        assert!(pane.marks().any());
        // Copy from the match to the end of its word.
        key(&mut pane, &press(KeyCode::Char('v')));
        key(&mut pane, &press(KeyCode::Char('e')));
        assert_eq!(
            key(&mut pane, &press(KeyCode::Char('y'))),
            Outcome::Copy("needle".into())
        );
        // No match rings the bell.
        key(&mut pane, &press(KeyCode::Char('/')));
        key(&mut pane, &press(KeyCode::Char('Z')));
        assert_eq!(key(&mut pane, &press(KeyCode::Enter)), Outcome::Bell);
    }

    #[test]
    fn esc_drops_the_selection_then_leaves() {
        let mut pane = pane_with(&["abc"]);
        pane.enter_copy();
        key(&mut pane, &press(KeyCode::Char('v')));
        key(&mut pane, &press(KeyCode::Char('h')));
        assert!(pane.has_selection());
        assert_eq!(key(&mut pane, &press(KeyCode::Esc)), Outcome::Stay);
        assert!(!pane.has_selection());
        assert_eq!(key(&mut pane, &press(KeyCode::Esc)), Outcome::Leave);
        pane.leave_copy();
        assert!(!pane.in_copy());
    }

    #[test]
    fn page_keys_scroll_the_history() {
        let lines: Vec<String> = (0..30).map(|i| format!("line {i}")).collect();
        let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
        let mut pane = pane_with(&refs);
        pane.enter_copy();
        key(&mut pane, &press(KeyCode::PageUp));
        assert_eq!(pane.display_offset(), 4);
        key(&mut pane, &press(KeyCode::Char('g')));
        assert_eq!(pane.display_offset(), 26);
        key(&mut pane, &press(KeyCode::Char('G')));
        assert_eq!(pane.display_offset(), 0);
    }

    #[test]
    fn mouse_selection_either_way() {
        let mut pane = pane_with(&["hello world", "second line"]);
        pane.select_start(6, 0, SelectionType::Simple);
        pane.select_to(10, 0);
        assert_eq!(pane.selection_text().as_deref(), Some("world"));
        pane.select_to(2, 0);
        assert_eq!(pane.selection_text().as_deref(), Some("llo w"));
        pane.select_to(5, 1);
        assert_eq!(pane.selection_text().as_deref(), Some("world\nsecond"));
        // A click without a drag selects nothing.
        pane.select_start(3, 0, SelectionType::Simple);
        assert_eq!(pane.selection_text(), None);
        // Double and triple clicks: a word, a line.
        pane.select_start(1, 1, SelectionType::Semantic);
        assert_eq!(pane.selection_text().as_deref(), Some("second"));
        pane.select_start(1, 1, SelectionType::Lines);
        assert_eq!(pane.selection_text().as_deref(), Some("second line\n"));
    }

    #[test]
    fn apps_copy_only_when_allowed() {
        let mut pane = Pane::new(Size::new(20, 4));
        pane.set_options(100, true);
        let effects = pane.feed(b"\x1b]52;c;aGk=\x07");
        assert_eq!(effects.copy.as_deref(), Some("hi"));
        pane.set_options(100, false);
        let effects = pane.feed(b"\x1b]52;c;aGk=\x07");
        assert_eq!(effects.copy, None);
        // Reading the clipboard is never answered.
        pane.set_options(100, true);
        let effects = pane.feed(b"\x1b]52;c;?\x07");
        assert!(effects.reply.is_empty());
    }
}
