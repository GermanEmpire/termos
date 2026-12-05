//! Keyboard input: the prefix key, and turning host key events back into
//! the bytes a terminal app expects on its PTY.

use alacritty_terminal::term::TermMode;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use crate::config::{Binding, Keymap};
use crate::layout::Dir;
use crate::menu::MenuKind;

/// What a key press means.
#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    /// Send these bytes to the focused window's PTY.
    Write(Vec<u8>),
    /// A command for termos itself.
    Command(Command),
    /// Nothing to do (the prefix itself, an unbound command, a key release).
    None,
}

/// What termos can be told to do from the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// Quit termos, closing every window.
    Quit,
    /// Open a new window running the shell, next to the focused one.
    NewWindow,
    /// Close the focused window.
    Close,
    /// Move the focus to the window in a direction.
    Focus(Dir),
    /// Move the focus to the next window, or the previous one.
    FocusCycle { forward: bool },
    /// Flip the focused window's split between side by side and stacked.
    ToggleSplit,
    /// Lay the workspace's tiled windows out the next (or previous) way:
    /// split tree, master and stack, grid, monocle.
    Layout { forward: bool },
    /// One window more (or fewer) in the master area.
    Masters { more: bool },
    /// Move the focused window: swap a tiled one with its neighbour, or
    /// move a floating one a step.
    Move(Dir),
    /// Grow (right, down) or shrink (left, up) the focused window a step.
    Resize(Dir),
    /// Zoom the focused window to fill the screen, or stop zooming.
    Zoom,
    /// Float the focused window, or tile it again.
    ToggleFloating,
    /// Show workspace 1 to 9.
    Workspace(u8),
    /// Show the next (or previous) workspace, stopping at the ends.
    WorkspaceStep { next: bool },
    /// Send the focused window to workspace 1 to 9.
    SendToWorkspace(u8),
    /// Open a menu, such as the app launcher.
    OpenMenu(MenuKind),
    /// Draw the whole screen again, for when something else wrote over it
    /// (kernel messages on the Linux console, for example).
    Redraw,
    /// Read the config file (and its colour scheme and wallpaper) again
    /// and apply it, keeping every window.
    ReloadConfig,
    /// Turn the sound up or down a step, or mute / unmute it.
    Volume(crate::bar::VolumeChange),
    /// Turn the screen brighter (`up`) or darker a step.
    Brightness { up: bool },
    /// Copy mode in the focused window: scroll its history, select and
    /// copy with the keyboard.
    CopyMode,
    /// Paste the clipboard into the focused window.
    Paste,
    /// The `n`th custom shortcut under `[keys] custom`: open an app or
    /// run a command.
    Custom(u16),
}

/// What the router is waiting for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Keys go to the app, except the prefix.
    Normal,
    /// The prefix was pressed; the next key is a command.
    Prefix,
    /// Direction keys resize the focused window until any other key.
    Resize,
    /// The next key picks the workspace to send the focused window to.
    SendTo,
    /// Toggle (command) mode: every key is a termos command, without the
    /// prefix, until Esc.
    Command,
}

/// Routes keys: the prefix key followed by a bound key is a command for
/// termos; everything else goes to the app. Pressing the prefix twice, or
/// the prefix and a `send_prefix` key, sends the prefix key itself to the
/// app. Any other key after the prefix (such as Esc) cancels it.
///
/// Two commands wait for more keys: resize mode takes direction keys (the
/// focus keys) until any other key ends it, and send-to-workspace takes
/// one workspace key.
///
/// Command mode (`command_mode`, `t` by default) stays on: every key is
/// read as if the prefix came before it, so several commands run in a row,
/// until Esc (or the prefix, or the toggle key again) turns it off. Resize
/// mode and send-to started from it go back to it when they end.
pub struct Router {
    keys: Keymap,
    mode: Mode,
    /// Command mode is on, under resize mode or send-to.
    sticky: bool,
}

impl Default for Router {
    fn default() -> Self {
        Self::new(Keymap::default())
    }
}

impl Router {
    pub fn new(keys: Keymap) -> Self {
        Self {
            keys,
            mode: Mode::Normal,
            sticky: false,
        }
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// True while termos, not the app, gets the next key.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn armed(&self) -> bool {
        self.mode != Mode::Normal
    }

    pub fn key(&mut self, key: KeyEvent, mode: TermMode) -> Action {
        if key.kind == KeyEventKind::Release {
            return Action::None;
        }
        let is_prefix = self.keys.prefix.matches(&key);
        // Where resize mode and send-to go back to when they end.
        let home = if self.sticky {
            Mode::Command
        } else {
            Mode::Normal
        };
        match self.mode {
            Mode::Normal if is_prefix => {
                if self.keys.prefix_toggles {
                    self.mode = Mode::Command;
                    self.sticky = true;
                } else {
                    self.mode = Mode::Prefix;
                }
                Action::None
            }
            Mode::Normal => encode_key(&key, mode).map_or(Action::None, Action::Write),
            Mode::Prefix => {
                self.mode = Mode::Normal;
                if is_prefix {
                    return self.send_prefix(mode);
                }
                self.binding(&key, mode)
            }
            Mode::Command => {
                // Esc, the prefix or the toggle key again turns it off.
                let esc = key.code == KeyCode::Esc && key.modifiers.is_empty();
                if esc || is_prefix {
                    self.leave_command_mode();
                    return Action::None;
                }
                self.binding(&key, mode)
            }
            Mode::Resize => {
                if let Some(dir) = self.keys.direction(&key) {
                    return Action::Command(Command::Resize(dir));
                }
                // Any other key ends resize mode. The prefix turns toggle
                // mode off, or starts a command straight away.
                if is_prefix && self.sticky {
                    self.leave_command_mode();
                } else if is_prefix {
                    self.mode = Mode::Prefix;
                } else {
                    self.mode = home;
                }
                Action::None
            }
            Mode::SendTo => {
                self.mode = home;
                if is_prefix && self.sticky {
                    self.leave_command_mode();
                    return Action::None;
                }
                match self.keys.workspace(&key) {
                    Some(n) => Action::Command(Command::SendToWorkspace(n)),
                    None => Action::None,
                }
            }
        }
    }

    /// Act on a key after the prefix, or in command mode.
    fn binding(&mut self, key: &KeyEvent, mode: TermMode) -> Action {
        match self.keys.lookup(key) {
            Some(Binding::Command(cmd)) => Action::Command(cmd),
            Some(Binding::SendPrefix) => self.send_prefix(mode),
            Some(Binding::ResizeMode) => {
                self.mode = Mode::Resize;
                Action::None
            }
            Some(Binding::SendToWorkspace) => {
                self.mode = Mode::SendTo;
                Action::None
            }
            Some(Binding::CommandMode) if self.mode == Mode::Command => {
                self.leave_command_mode();
                Action::None
            }
            Some(Binding::CommandMode) => {
                self.mode = Mode::Command;
                self.sticky = true;
                Action::None
            }
            None => Action::None,
        }
    }

    /// Whether a key press is the prefix key.
    pub fn is_prefix(&self, key: &KeyEvent) -> bool {
        self.keys.prefix.matches(key)
    }

    /// Go back to passing keys to the app, leaving toggle mode too (after
    /// an app is launched from a menu, so typing reaches it).
    pub fn reset(&mut self) {
        self.leave_command_mode();
    }

    fn leave_command_mode(&mut self) {
        self.mode = Mode::Normal;
        self.sticky = false;
    }

    fn send_prefix(&self, mode: TermMode) -> Action {
        encode_key(&self.keys.prefix.event(), mode).map_or(Action::None, Action::Write)
    }
}

/// The xterm modifier parameter: 1 + shift + 2·alt + 4·ctrl.
fn modifier_param(mods: KeyModifiers) -> u8 {
    let mut p = 1;
    if mods.contains(KeyModifiers::SHIFT) {
        p += 1;
    }
    if mods.contains(KeyModifiers::ALT) {
        p += 2;
    }
    if mods.contains(KeyModifiers::CONTROL) {
        p += 4;
    }
    p
}

/// The control byte for Ctrl plus a character, as a VT100 sends it.
fn ctrl_byte(c: char) -> Option<u8> {
    match c {
        'a'..='z' => Some(c as u8 - b'a' + 1),
        'A'..='Z' => Some(c as u8 - b'A' + 1),
        '@' | ' ' | '2' => Some(0),
        '[' | '3' => Some(0x1b),
        '\\' | '4' => Some(0x1c),
        ']' | '5' => Some(0x1d),
        '^' | '6' => Some(0x1e),
        '_' | '7' | '/' => Some(0x1f),
        '?' | '8' => Some(0x7f),
        _ => None,
    }
}

/// Encode a key the way xterm does, so apps inside termos see what they
/// would see in a normal terminal.
pub fn encode_key(key: &KeyEvent, mode: TermMode) -> Option<Vec<u8>> {
    let mods = key.modifiers;
    let alt = mods.contains(KeyModifiers::ALT);
    let ctrl = mods.contains(KeyModifiers::CONTROL);
    let param = modifier_param(mods);
    let app_cursor = mode.contains(TermMode::APP_CURSOR);

    // ESC prefix for Alt, then the plain encoding.
    let with_alt = |bytes: Vec<u8>| {
        if alt {
            let mut out = vec![0x1b];
            out.extend(bytes);
            out
        } else {
            bytes
        }
    };
    // Cursor-style keys: ESC [ X, ESC O X in app mode, ESC [ 1 ; m X with mods.
    let cursor = |letter: u8| {
        if param > 1 {
            format!("\x1b[1;{param}{}", letter as char).into_bytes()
        } else if app_cursor {
            vec![0x1b, b'O', letter]
        } else {
            vec![0x1b, b'[', letter]
        }
    };
    // Tilde keys: ESC [ n ~, ESC [ n ; m ~ with mods.
    let tilde = |n: u8| {
        if param > 1 {
            format!("\x1b[{n};{param}~").into_bytes()
        } else {
            format!("\x1b[{n}~").into_bytes()
        }
    };
    // F1 to F4: ESC O P..S, ESC [ 1 ; m P..S with mods.
    let ss3 = |letter: u8| {
        if param > 1 {
            format!("\x1b[1;{param}{}", letter as char).into_bytes()
        } else {
            vec![0x1b, b'O', letter]
        }
    };

    let bytes = match key.code {
        KeyCode::Char(c) => {
            if ctrl {
                with_alt(vec![ctrl_byte(c)?])
            } else {
                let mut buf = [0u8; 4];
                with_alt(c.encode_utf8(&mut buf).as_bytes().to_vec())
            }
        }
        KeyCode::Enter => with_alt(vec![b'\r']),
        KeyCode::Tab => with_alt(vec![b'\t']),
        KeyCode::BackTab => b"\x1b[Z".to_vec(),
        KeyCode::Backspace => with_alt(vec![if ctrl { 0x08 } else { 0x7f }]),
        KeyCode::Esc => with_alt(vec![0x1b]),
        KeyCode::Null => vec![0],
        KeyCode::Up => cursor(b'A'),
        KeyCode::Down => cursor(b'B'),
        KeyCode::Right => cursor(b'C'),
        KeyCode::Left => cursor(b'D'),
        KeyCode::Home => cursor(b'H'),
        KeyCode::End => cursor(b'F'),
        KeyCode::Insert => tilde(2),
        KeyCode::Delete => tilde(3),
        KeyCode::PageUp => tilde(5),
        KeyCode::PageDown => tilde(6),
        KeyCode::F(n) => match n {
            1 => ss3(b'P'),
            2 => ss3(b'Q'),
            3 => ss3(b'R'),
            4 => ss3(b'S'),
            5 => tilde(15),
            6 => tilde(17),
            7 => tilde(18),
            8 => tilde(19),
            9 => tilde(20),
            10 => tilde(21),
            11 => tilde(23),
            12 => tilde(24),
            _ => return None,
        },
        _ => return None,
    };
    Some(bytes)
}

/// Encode pasted text. Line breaks become carriage returns, as a terminal
/// sends them, and bracketed paste wraps the text when the app asked for it.
pub fn encode_paste(text: &str, mode: TermMode) -> Vec<u8> {
    let text = text.replace("\r\n", "\r").replace('\n', "\r");
    if mode.contains(TermMode::BRACKETED_PASTE) {
        // Strip ESC so pasted text cannot end the bracket early.
        let inner: String = text.chars().filter(|&c| c != '\x1b').collect();
        format!("\x1b[200~{inner}\x1b[201~").into_bytes()
    } else {
        text.into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: KeyCode, mods: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, mods)
    }
    fn enc(code: KeyCode, mods: KeyModifiers) -> Vec<u8> {
        encode_key(&key(code, mods), TermMode::empty()).unwrap()
    }
    const NONE: KeyModifiers = KeyModifiers::NONE;

    /// A router where the prefix takes one key, as with
    /// `prefix_toggles = false`.
    fn one_shot() -> Router {
        Router::new(Keymap {
            prefix_toggles: false,
            ..Keymap::default()
        })
    }

    #[test]
    fn by_default_the_prefix_toggles() {
        let mode = TermMode::empty();
        let mut r = Router::default();
        r.key(key(KeyCode::Char('a'), CTRL), mode);
        assert_eq!(r.mode(), Mode::Command);
        r.key(key(KeyCode::Char('a'), CTRL), mode);
        assert_eq!(r.mode(), Mode::Normal);
    }
    const CTRL: KeyModifiers = KeyModifiers::CONTROL;
    const ALT: KeyModifiers = KeyModifiers::ALT;

    #[test]
    fn plain_and_control_characters() {
        assert_eq!(enc(KeyCode::Char('x'), NONE), b"x");
        assert_eq!(enc(KeyCode::Char('ä'), NONE), "ä".as_bytes());
        assert_eq!(enc(KeyCode::Char('c'), CTRL), [3]);
        assert_eq!(enc(KeyCode::Char(' '), CTRL), [0]);
        assert_eq!(enc(KeyCode::Char('['), CTRL), [0x1b]);
        assert_eq!(enc(KeyCode::Char('x'), ALT), b"\x1bx");
        assert_eq!(enc(KeyCode::Enter, NONE), b"\r");
        assert_eq!(enc(KeyCode::Backspace, NONE), [0x7f]);
        assert_eq!(enc(KeyCode::BackTab, KeyModifiers::SHIFT), b"\x1b[Z");
    }

    #[test]
    fn cursor_keys_follow_app_cursor_mode() {
        assert_eq!(enc(KeyCode::Up, NONE), b"\x1b[A");
        let app = encode_key(&key(KeyCode::Up, NONE), TermMode::APP_CURSOR).unwrap();
        assert_eq!(app, b"\x1bOA");
        assert_eq!(enc(KeyCode::Right, CTRL), b"\x1b[1;5C");
        assert_eq!(enc(KeyCode::Home, NONE), b"\x1b[H");
    }

    #[test]
    fn tilde_and_function_keys() {
        assert_eq!(enc(KeyCode::Delete, NONE), b"\x1b[3~");
        assert_eq!(enc(KeyCode::PageDown, KeyModifiers::SHIFT), b"\x1b[6;2~");
        assert_eq!(enc(KeyCode::F(1), NONE), b"\x1bOP");
        assert_eq!(enc(KeyCode::F(5), NONE), b"\x1b[15~");
        assert_eq!(enc(KeyCode::F(12), NONE), b"\x1b[24~");
    }

    #[test]
    fn prefix_routing() {
        let mode = TermMode::empty();
        let mut r = one_shot();
        assert_eq!(
            r.key(key(KeyCode::Char('l'), NONE), mode),
            Action::Write(b"l".to_vec())
        );
        assert_eq!(r.key(key(KeyCode::Char('a'), CTRL), mode), Action::None);
        assert!(r.armed());
        assert_eq!(
            r.key(key(KeyCode::Char('Q'), KeyModifiers::SHIFT), mode),
            Action::Command(Command::Quit)
        );
        assert!(!r.armed());
        // Prefix twice sends the prefix through.
        r.key(key(KeyCode::Char('a'), CTRL), mode);
        assert_eq!(
            r.key(key(KeyCode::Char('a'), CTRL), mode),
            Action::Write(vec![1])
        );
        // Unbound command keys are swallowed.
        r.key(key(KeyCode::Char('a'), CTRL), mode);
        assert_eq!(r.key(key(KeyCode::Char('y'), NONE), mode), Action::None);
        assert_eq!(
            r.key(key(KeyCode::Char('y'), NONE), mode),
            Action::Write(b"y".to_vec())
        );
    }

    #[test]
    fn window_commands() {
        let mode = TermMode::empty();
        let mut r = one_shot();
        let mut after_prefix = |code| {
            r.key(key(KeyCode::Char('a'), CTRL), mode);
            r.key(key(code, NONE), mode)
        };
        let cmd = Action::Command;
        assert_eq!(after_prefix(KeyCode::Enter), cmd(Command::NewWindow));
        assert_eq!(after_prefix(KeyCode::Char('c')), cmd(Command::NewWindow));
        assert_eq!(after_prefix(KeyCode::Char('q')), cmd(Command::Close));
        assert_eq!(
            after_prefix(KeyCode::Char('h')),
            cmd(Command::Focus(Dir::Left))
        );
        assert_eq!(after_prefix(KeyCode::Down), cmd(Command::Focus(Dir::Down)));
        assert_eq!(
            after_prefix(KeyCode::Char('k')),
            cmd(Command::Focus(Dir::Up))
        );
        assert_eq!(
            after_prefix(KeyCode::Right),
            cmd(Command::Focus(Dir::Right))
        );
        assert_eq!(
            after_prefix(KeyCode::Char('o')),
            cmd(Command::FocusCycle { forward: true })
        );
        assert_eq!(after_prefix(KeyCode::Char('v')), cmd(Command::ToggleSplit));
        // Without the prefix the same keys go to the app.
        assert_eq!(
            r.key(key(KeyCode::Char('x'), NONE), mode),
            Action::Write(b"x".to_vec())
        );
    }

    #[test]
    fn window_control_commands() {
        let mode = TermMode::empty();
        let mut r = one_shot();
        let mut after_prefix = |code, mods| {
            r.key(key(KeyCode::Char('a'), CTRL), mode);
            r.key(key(code, mods), mode)
        };
        let cmd = Action::Command;
        let shift = KeyModifiers::SHIFT;
        assert_eq!(
            after_prefix(KeyCode::Char('L'), shift),
            cmd(Command::Move(Dir::Right))
        );
        assert_eq!(after_prefix(KeyCode::Char('z'), NONE), cmd(Command::Zoom));
        assert_eq!(
            after_prefix(KeyCode::Char('f'), NONE),
            cmd(Command::ToggleFloating)
        );
        assert_eq!(
            after_prefix(KeyCode::Char('4'), NONE),
            cmd(Command::Workspace(4))
        );
    }

    #[test]
    fn resize_mode_repeats_until_another_key() {
        let mode = TermMode::empty();
        let mut r = one_shot();
        r.key(key(KeyCode::Char('a'), CTRL), mode);
        assert_eq!(r.key(key(KeyCode::Char('r'), NONE), mode), Action::None);
        assert_eq!(r.mode(), Mode::Resize);
        for _ in 0..3 {
            assert_eq!(
                r.key(key(KeyCode::Char('l'), NONE), mode),
                Action::Command(Command::Resize(Dir::Right))
            );
        }
        assert_eq!(
            r.key(key(KeyCode::Up, NONE), mode),
            Action::Command(Command::Resize(Dir::Up))
        );
        assert_eq!(r.key(key(KeyCode::Esc, NONE), mode), Action::None);
        assert_eq!(r.mode(), Mode::Normal);
        assert_eq!(
            r.key(key(KeyCode::Char('l'), NONE), mode),
            Action::Write(b"l".to_vec())
        );
        // The prefix leaves resize mode and starts a command.
        r.key(key(KeyCode::Char('a'), CTRL), mode);
        r.key(key(KeyCode::Char('r'), NONE), mode);
        r.key(key(KeyCode::Char('a'), CTRL), mode);
        assert_eq!(r.mode(), Mode::Prefix);
    }

    #[test]
    fn send_to_workspace_takes_one_key() {
        let mode = TermMode::empty();
        let mut r = one_shot();
        r.key(key(KeyCode::Char('a'), CTRL), mode);
        r.key(key(KeyCode::Char('m'), NONE), mode);
        assert_eq!(r.mode(), Mode::SendTo);
        assert_eq!(
            r.key(key(KeyCode::Char('2'), NONE), mode),
            Action::Command(Command::SendToWorkspace(2))
        );
        assert_eq!(r.mode(), Mode::Normal);
        r.key(key(KeyCode::Char('a'), CTRL), mode);
        r.key(key(KeyCode::Char('m'), NONE), mode);
        assert_eq!(r.key(key(KeyCode::Esc, NONE), mode), Action::None);
        assert_eq!(r.mode(), Mode::Normal);
    }

    #[test]
    fn command_mode_keeps_going_until_esc() {
        let mode = TermMode::empty();
        let mut r = one_shot();
        r.key(key(KeyCode::Char('a'), CTRL), mode);
        assert_eq!(r.key(key(KeyCode::Char('t'), NONE), mode), Action::None);
        assert_eq!(r.mode(), Mode::Command);
        // Commands without the prefix, one after another.
        assert_eq!(
            r.key(key(KeyCode::Char('l'), NONE), mode),
            Action::Command(Command::Focus(Dir::Right))
        );
        assert_eq!(
            r.key(key(KeyCode::Char('H'), KeyModifiers::SHIFT), mode),
            Action::Command(Command::Move(Dir::Left))
        );
        assert_eq!(
            r.key(key(KeyCode::Char('2'), NONE), mode),
            Action::Command(Command::Workspace(2))
        );
        // Unbound keys do nothing and do not reach the app.
        assert_eq!(r.key(key(KeyCode::Char('y'), NONE), mode), Action::None);
        assert_eq!(r.mode(), Mode::Command);
        // Resize mode comes back to command mode.
        r.key(key(KeyCode::Char('r'), NONE), mode);
        assert_eq!(
            r.key(key(KeyCode::Char('l'), NONE), mode),
            Action::Command(Command::Resize(Dir::Right))
        );
        r.key(key(KeyCode::Esc, NONE), mode);
        assert_eq!(r.mode(), Mode::Command);
        // So does send-to.
        r.key(key(KeyCode::Char('m'), NONE), mode);
        assert_eq!(
            r.key(key(KeyCode::Char('3'), NONE), mode),
            Action::Command(Command::SendToWorkspace(3))
        );
        assert_eq!(r.mode(), Mode::Command);
        // The send_prefix key still sends the prefix.
        assert_eq!(
            r.key(key(KeyCode::Char('a'), NONE), mode),
            Action::Write(vec![1])
        );
        // Esc turns it off; keys go to the app again.
        r.key(key(KeyCode::Esc, NONE), mode);
        assert_eq!(r.mode(), Mode::Normal);
        assert_eq!(
            r.key(key(KeyCode::Char('l'), NONE), mode),
            Action::Write(b"l".to_vec())
        );
    }

    #[test]
    fn command_mode_toggles_off_with_its_key_or_the_prefix() {
        let mode = TermMode::empty();
        let mut r = one_shot();
        r.key(key(KeyCode::Char('a'), CTRL), mode);
        r.key(key(KeyCode::Char('t'), NONE), mode);
        r.key(key(KeyCode::Char('t'), NONE), mode);
        assert_eq!(r.mode(), Mode::Normal);
        r.key(key(KeyCode::Char('a'), CTRL), mode);
        r.key(key(KeyCode::Char('t'), NONE), mode);
        r.key(key(KeyCode::Char('a'), CTRL), mode);
        assert_eq!(r.mode(), Mode::Normal);
        // A resize started outside command mode ends in normal mode.
        r.key(key(KeyCode::Char('a'), CTRL), mode);
        r.key(key(KeyCode::Char('r'), NONE), mode);
        r.key(key(KeyCode::Esc, NONE), mode);
        assert_eq!(r.mode(), Mode::Normal);
    }

    #[test]
    fn prefix_can_toggle_command_mode() {
        let mode = TermMode::empty();
        let keys = crate::config::Config::parse("[keys]\nprefix_toggles = true\n")
            .unwrap()
            .keys;
        let mut r = Router::new(keys);
        let prefix = || key(KeyCode::Char('a'), CTRL);
        assert_eq!(r.key(prefix(), mode), Action::None);
        assert_eq!(r.mode(), Mode::Command);
        assert_eq!(
            r.key(key(KeyCode::Char('l'), NONE), mode),
            Action::Command(Command::Focus(Dir::Right))
        );
        assert_eq!(
            r.key(key(KeyCode::Char('z'), NONE), mode),
            Action::Command(Command::Zoom)
        );
        // The prefix again turns it off.
        r.key(prefix(), mode);
        assert_eq!(r.mode(), Mode::Normal);
        assert_eq!(
            r.key(key(KeyCode::Char('l'), NONE), mode),
            Action::Write(b"l".to_vec())
        );
        // Esc does too, and the prefix also leaves from resize mode.
        r.key(prefix(), mode);
        r.key(key(KeyCode::Esc, NONE), mode);
        assert_eq!(r.mode(), Mode::Normal);
        r.key(prefix(), mode);
        r.key(key(KeyCode::Char('r'), NONE), mode);
        r.key(prefix(), mode);
        assert_eq!(r.mode(), Mode::Normal);
        // `a` in toggle mode sends the prefix key to the app.
        r.key(prefix(), mode);
        assert_eq!(
            r.key(key(KeyCode::Char('a'), NONE), mode),
            Action::Write(vec![1])
        );
    }

    #[test]
    fn configured_keys() {
        let mode = TermMode::empty();
        let keys = crate::config::Config::parse(
            "[keys]\nprefix_toggles = false\nprefix = \"Ctrl-b\"\nquit = \"Q\"\nnew_window = \"n\"\nsend_prefix = \"b\"\n",
        )
        .unwrap()
        .keys;
        let mut r = Router::new(keys);
        // The old prefix is just a key now.
        assert_eq!(
            r.key(key(KeyCode::Char('a'), CTRL), mode),
            Action::Write(vec![1])
        );
        r.key(key(KeyCode::Char('b'), CTRL), mode);
        assert_eq!(
            r.key(key(KeyCode::Char('Q'), KeyModifiers::SHIFT), mode),
            Action::Command(Command::Quit)
        );
        r.key(key(KeyCode::Char('b'), CTRL), mode);
        assert_eq!(
            r.key(key(KeyCode::Char('q'), NONE), mode),
            Action::Command(Command::Close)
        );
        r.key(key(KeyCode::Char('b'), CTRL), mode);
        assert_eq!(
            r.key(key(KeyCode::Char('n'), NONE), mode),
            Action::Command(Command::NewWindow)
        );
        r.key(key(KeyCode::Char('b'), CTRL), mode);
        assert_eq!(r.key(key(KeyCode::Enter, NONE), mode), Action::None);
        r.key(key(KeyCode::Char('b'), CTRL), mode);
        assert_eq!(
            r.key(key(KeyCode::Char('b'), NONE), mode),
            Action::Write(vec![2])
        );
    }

    #[test]
    fn paste() {
        assert_eq!(encode_paste("a\nb", TermMode::empty()), b"a\rb");
        assert_eq!(
            encode_paste("a\x1b\nb", TermMode::BRACKETED_PASTE),
            b"\x1b[200~a\rb\x1b[201~"
        );
    }
}
