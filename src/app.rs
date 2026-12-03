//! The event loop and the windows. Every source of events (each window's
//! PTY, the host keyboard, signals) sends into one channel, and the loop
//! handles them one at a time, so no state needs a lock. Redraws are
//! batched to one per frame.

use std::collections::HashMap;
use std::io::{self, BufWriter, Stdout, Write};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use alacritty_terminal::vte::ansi::CursorShape;
use anyhow::{Context, Result};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::crossterm::cursor::SetCursorStyle;
use ratatui::crossterm::event::{self, Event as HostEvent};
use ratatui::crossterm::{queue, terminal};
use ratatui::layout::{Position, Rect};
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::mpsc::{self, UnboundedSender};
use tokio::time::Instant;

use crate::color::ColorDepth;
use crate::config::{Config, Theme};
use crate::host::{HostGuard, HostInfo};
use crate::input::{self, Action, Command, Router};
use crate::layout::{self, Layout, WindowId};
use crate::pane::{Pane, Size};
use crate::pty::{self, Pty, PtyEvent};
use crate::render::{self, HintBar};

/// At most one redraw per this long (about 60 frames a second).
const FRAME: Duration = Duration::from_millis(16);

#[derive(Debug)]
enum AppEvent {
    Pty(WindowId, PtyEvent),
    Host(HostEvent),
    HostClosed(String),
    Signal,
}

/// Why the loop ended.
enum Exit {
    /// The last window's program exited with this code.
    Child(u32),
    Quit,
    Signal,
    HostClosed(String),
}

type HostTerminal = Terminal<CrosstermBackend<BufWriter<Stdout>>>;

/// Run termos with a first window running `argv` (or the user's shell)
/// until the last window closes. Returns the exit code termos should exit
/// with.
pub async fn run(argv: Vec<String>, config: Config) -> Result<i32> {
    let info = HostInfo::from_env();
    let depth = ColorDepth::from_env();
    let hints = HintBar::new(&config.keys);
    let theme = config.colors.fit(depth);
    let (cols, rows) = terminal::size().context("reading the terminal size")?;

    let guard = HostGuard::enter(info)?;
    let backend = CrosstermBackend::new(BufWriter::new(io::stdout()));
    let mut host = Terminal::new(backend)?;
    host.clear()?;

    let (tx, mut rx) = mpsc::unbounded_channel();
    spawn_host_reader(tx.clone())?;
    spawn_signal_handlers(&tx)?;

    let mut app = App {
        windows: HashMap::new(),
        layout: Layout::default(),
        next_id: 1,
        area: Rect::default(),
        bar: None,
        router: Router::new(config.keys),
        hints,
        theme,
        info,
        depth,
        cursor_shape: None,
        tx,
    };
    app.set_screen(cols, rows);
    app.open_window(&argv, None)?;

    let mut dirty = true;
    let mut last_draw = Instant::now() - FRAME;
    let exit = loop {
        let event = tokio::select! {
            event = rx.recv() => event,
            _ = tokio::time::sleep_until(last_draw + FRAME), if dirty => {
                app.draw(&mut host)?;
                last_draw = Instant::now();
                dirty = false;
                continue;
            }
        };
        let Some(event) = event else { break Exit::Quit };
        match event {
            AppEvent::Pty(id, PtyEvent::Output(bytes)) => {
                // Output can still arrive from a window that was just closed.
                let Some(window) = app.windows.get_mut(&id) else {
                    continue;
                };
                let effects = window.pane.feed(&bytes);
                if !effects.reply.is_empty() {
                    let _ = window.pty.write(&effects.reply);
                }
                if effects.bell {
                    // Pass the bell on to the host terminal.
                    let _ = host.backend_mut().write_all(b"\x07");
                }
                dirty = true;
            }
            AppEvent::Pty(_, PtyEvent::Closed) => {}
            AppEvent::Pty(id, PtyEvent::Exited(code)) => {
                app.close_window(id);
                if app.layout.is_empty() {
                    break Exit::Child(code);
                }
                dirty = true;
            }
            AppEvent::Host(HostEvent::Key(key)) => {
                let mode = app.focused().map(|w| w.pane.mode()).unwrap_or_default();
                match app.router.key(key, mode) {
                    Action::Write(bytes) => app.write_focused(&bytes),
                    Action::Command(Command::Quit) => break Exit::Quit,
                    Action::Command(cmd) => {
                        app.command(cmd, &mut host);
                        if app.layout.is_empty() {
                            break Exit::Quit;
                        }
                    }
                    Action::None => {}
                }
                // The prefix badge comes and goes with key presses.
                dirty = true;
            }
            AppEvent::Host(HostEvent::Paste(text)) => {
                if let Some(window) = app.focused() {
                    let bytes = input::encode_paste(&text, window.pane.mode());
                    app.write_focused(&bytes);
                }
            }
            AppEvent::Host(HostEvent::Resize(cols, rows)) => {
                app.set_screen(cols, rows);
                app.relayout();
                dirty = true;
            }
            AppEvent::Host(_) => {}
            AppEvent::HostClosed(err) => break Exit::HostClosed(err),
            AppEvent::Signal => break Exit::Signal,
        }
        // Draw right away when the last frame is old enough, so typing feels
        // immediate; otherwise the timer above picks it up.
        if dirty && Instant::now() >= last_draw + FRAME {
            app.draw(&mut host)?;
            last_draw = Instant::now();
            dirty = false;
        }
    };

    for window in app.windows.values_mut() {
        window.pty.kill();
    }
    drop(app);
    drop(host);
    drop(guard);
    Ok(match exit {
        Exit::Child(code) => code as i32,
        Exit::Quit => 0,
        Exit::Signal => 143,
        Exit::HostClosed(err) => anyhow::bail!("lost the terminal: {err}"),
    })
}

/// One window: an app in its PTY and the emulator showing its screen.
struct Window {
    pane: Pane,
    pty: Pty,
    /// The program's name, the title until the app sets its own.
    name: String,
}

struct App {
    windows: HashMap<WindowId, Window>,
    layout: Layout,
    next_id: WindowId,
    /// The part of the host screen the windows tile.
    area: Rect,
    /// The shortcut bar's line at the bottom, when the screen has room.
    bar: Option<Rect>,
    router: Router,
    /// What the shortcut bar lists, from the key bindings.
    hints: HintBar,
    theme: Theme,
    info: HostInfo,
    depth: ColorDepth,
    cursor_shape: Option<CursorShape>,
    tx: UnboundedSender<AppEvent>,
}

impl App {
    /// Share the host screen between the windows and the shortcut bar on
    /// its last line. A one-line screen gives it all to the windows.
    fn set_screen(&mut self, cols: u16, rows: u16) {
        if rows >= 2 {
            self.area = Rect::new(0, 0, cols, rows - 1);
            self.bar = Some(Rect::new(0, rows - 1, cols, 1));
        } else {
            self.area = Rect::new(0, 0, cols, rows);
            self.bar = None;
        }
    }

    fn focused(&self) -> Option<&Window> {
        self.windows.get(&self.layout.focused()?)
    }

    fn write_focused(&mut self, bytes: &[u8]) {
        if let Some(window) = self
            .layout
            .focused()
            .and_then(|id| self.windows.get_mut(&id))
        {
            let _ = window.pty.write(bytes);
        }
    }

    /// Open a window running `argv` (the shell when empty) next to the
    /// focused one. Returns `false` when there is no room for it.
    fn open_window(&mut self, argv: &[String], cwd: Option<PathBuf>) -> Result<bool> {
        let id = self.next_id;
        let mut layout = self.layout.clone();
        layout.insert(id, layout.auto_split(self.area));
        // The first window always opens, however small the screen.
        if !self.layout.is_empty() && !layout.fits(self.area) {
            return Ok(false);
        }
        let rect = layout.focused_rect(self.area).unwrap_or(self.area);
        let inner = layout::inner(rect);
        let size = Size::new(inner.width, inner.height);

        let cmd = pty::command(argv, cwd.as_deref());
        let name = cmd
            .get_argv()
            .first()
            .map(|p| Path::new(p).file_name().unwrap_or(p.as_os_str()))
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        let pty = Pty::spawn(cmd, size, self.tx.clone(), move |e| AppEvent::Pty(id, e))?;

        self.next_id += 1;
        self.layout = layout;
        self.windows.insert(
            id,
            Window {
                pane: Pane::new(size),
                pty,
                name,
            },
        );
        self.relayout();
        Ok(true)
    }

    fn close_window(&mut self, id: WindowId) {
        if let Some(mut window) = self.windows.remove(&id) {
            window.pty.kill();
        }
        self.layout.remove(id);
        self.relayout();
    }

    /// Fit every window's emulator and PTY to its place in the layout.
    fn relayout(&mut self) {
        for (id, rect) in self.layout.rects(self.area) {
            let Some(window) = self.windows.get_mut(&id) else {
                continue;
            };
            let inner = layout::inner(rect);
            let size = Size::new(inner.width, inner.height);
            if window.pane.size() != size {
                window.pane.resize(size);
                let _ = window.pty.resize(size);
            }
        }
    }

    fn command(&mut self, cmd: Command, host: &mut HostTerminal) {
        let ok = match cmd {
            Command::Quit => true,
            Command::NewWindow => {
                // Open where the focused window's shell is.
                let cwd = self.focused().and_then(|w| w.pty.cwd());
                self.open_window(&[], cwd).unwrap_or(false)
            }
            Command::Close => {
                if let Some(id) = self.layout.focused() {
                    self.close_window(id);
                }
                true
            }
            Command::Focus(dir) => self.layout.focus_dir(dir, self.area),
            Command::FocusCycle { forward } => {
                self.layout.focus_cycle(forward);
                true
            }
            Command::ToggleSplit => {
                self.layout.toggle_split();
                self.relayout();
                true
            }
        };
        if !ok {
            // No room for another window, or no window that way.
            let _ = host.backend_mut().write_all(b"\x07");
        }
    }

    fn draw(&mut self, host: &mut HostTerminal) -> Result<()> {
        let focus = self.layout.focused();
        let rects = self.layout.rects(self.area);
        let badge = self.router.armed().then_some(self.hints.prefix.as_str());
        let mut cursor = None;
        host.draw(|frame| {
            let buf = frame.buffer_mut();
            for &(id, rect) in &rects {
                let Some(window) = self.windows.get(&id) else {
                    continue;
                };
                let focused = focus == Some(id);
                let title = window.pane.title().unwrap_or(&window.name);
                let chrome = render::Frame {
                    title,
                    focused,
                    badge: badge.filter(|_| focused),
                    unicode: self.info.unicode,
                    theme: &self.theme,
                };
                render::draw_frame(&chrome, rect, buf);
                let inner = layout::inner(rect);
                render::draw_pane(&window.pane, inner, buf, self.depth);
                if focused
                    && let Some((x, y, shape)) = window.pane.cursor()
                    && x < inner.width
                    && y < inner.height
                {
                    cursor = Some((inner.x + x, inner.y + y, shape));
                }
            }
            if let Some(bar) = self.bar {
                render::draw_hints(&self.hints, self.router.armed(), &self.theme, bar, buf);
            }
            if let Some((x, y, _)) = cursor {
                frame.set_cursor_position(Position::new(x, y));
            }
        })?;
        // The Linux console has no cursor shapes, so leave it alone there.
        if let Some((_, _, shape)) = cursor
            && !self.info.console
            && self.cursor_shape != Some(shape)
        {
            self.cursor_shape = Some(shape);
            let style = match shape {
                CursorShape::Underline => SetCursorStyle::SteadyUnderScore,
                CursorShape::Beam => SetCursorStyle::SteadyBar,
                _ => SetCursorStyle::SteadyBlock,
            };
            let out = host.backend_mut();
            queue!(out, style)?;
            out.flush()?;
        }
        Ok(())
    }
}

/// Host keyboard and resize events come from a blocking read, on a thread.
fn spawn_host_reader(tx: UnboundedSender<AppEvent>) -> Result<()> {
    thread::Builder::new()
        .name("host-input".into())
        .spawn(move || {
            loop {
                match event::read() {
                    Ok(ev) => {
                        if tx.send(AppEvent::Host(ev)).is_err() {
                            return;
                        }
                    }
                    Err(err) => {
                        let _ = tx.send(AppEvent::HostClosed(err.to_string()));
                        return;
                    }
                }
            }
        })?;
    Ok(())
}

/// SIGTERM and SIGHUP (systemd stopping the unit, the TTY hanging up) and
/// SIGINT (if raw mode ever lets one through) end termos cleanly.
fn spawn_signal_handlers(tx: &UnboundedSender<AppEvent>) -> Result<()> {
    for kind in [
        SignalKind::terminate(),
        SignalKind::hangup(),
        SignalKind::interrupt(),
    ] {
        let mut stream = signal(kind)?;
        let tx = tx.clone();
        tokio::spawn(async move {
            if stream.recv().await.is_some() {
                let _ = tx.send(AppEvent::Signal);
            }
        });
    }
    Ok(())
}
