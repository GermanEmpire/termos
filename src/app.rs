//! The event loop. Every source of events (the PTY, the host keyboard,
//! signals) sends into one channel, and the loop handles them one at a
//! time, so no state needs a lock. Redraws are batched to one per frame.

use std::io::{self, BufWriter, Stdout, Write};
use std::thread;
use std::time::Duration;

use alacritty_terminal::vte::ansi::CursorShape;
use anyhow::{Context, Result};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::crossterm::cursor::SetCursorStyle;
use ratatui::crossterm::event::{self, Event as HostEvent};
use ratatui::crossterm::{queue, terminal};
use ratatui::layout::Position;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::mpsc::{self, UnboundedSender};
use tokio::time::Instant;

use crate::color::ColorDepth;
use crate::host::{HostGuard, HostInfo};
use crate::input::{self, Action, Router};
use crate::pane::{Pane, Size};
use crate::pty::{self, Pty, PtyEvent};
use crate::render;

/// At most one redraw per this long (about 60 frames a second).
const FRAME: Duration = Duration::from_millis(16);

#[derive(Debug)]
enum AppEvent {
    Pty(PtyEvent),
    Host(HostEvent),
    HostClosed(String),
    Signal,
}

/// Why the loop ended.
enum Exit {
    Child(u32),
    Quit,
    Signal,
    HostClosed(String),
}

type HostTerminal = Terminal<CrosstermBackend<BufWriter<Stdout>>>;

/// Run termos with one window running `argv` (or the user's shell) until
/// that program exits. Returns the exit code termos should exit with.
pub async fn run(argv: Vec<String>) -> Result<i32> {
    let info = HostInfo::from_env();
    let depth = ColorDepth::from_env();
    let (cols, rows) = terminal::size().context("reading the terminal size")?;
    let size = Size::new(cols, rows);

    let guard = HostGuard::enter(info)?;
    let backend = CrosstermBackend::new(BufWriter::new(io::stdout()));
    let mut host = Terminal::new(backend)?;
    host.clear()?;

    let (tx, mut rx) = mpsc::unbounded_channel();
    let mut pty = Pty::spawn(pty::command(&argv), size, tx.clone(), AppEvent::Pty)?;
    spawn_host_reader(tx.clone())?;
    spawn_signal_handlers(&tx)?;

    let mut app = App {
        pane: Pane::new(size),
        router: Router::default(),
        info,
        depth,
        cursor_shape: None,
    };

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
            AppEvent::Pty(PtyEvent::Output(bytes)) => {
                let effects = app.pane.feed(&bytes);
                if !effects.reply.is_empty() {
                    let _ = pty.write(&effects.reply);
                }
                if effects.bell {
                    // Pass the bell on to the host terminal.
                    let _ = host.backend_mut().write_all(b"\x07");
                }
                dirty = true;
            }
            AppEvent::Pty(PtyEvent::Closed) => {}
            AppEvent::Pty(PtyEvent::Exited(code)) => break Exit::Child(code),
            AppEvent::Host(HostEvent::Key(key)) => match app.router.key(key, app.pane.mode()) {
                Action::Write(bytes) => {
                    let _ = pty.write(&bytes);
                }
                Action::Quit => break Exit::Quit,
                Action::None => {}
            },
            AppEvent::Host(HostEvent::Paste(text)) => {
                let _ = pty.write(&input::encode_paste(&text, app.pane.mode()));
            }
            AppEvent::Host(HostEvent::Resize(cols, rows)) => {
                let size = Size::new(cols, rows);
                app.pane.resize(size);
                let _ = pty.resize(size);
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

    pty.kill();
    drop(pty);
    drop(host);
    drop(guard);
    Ok(match exit {
        Exit::Child(code) => code as i32,
        Exit::Quit => 0,
        Exit::Signal => 143,
        Exit::HostClosed(err) => anyhow::bail!("lost the terminal: {err}"),
    })
}

struct App {
    pane: Pane,
    router: Router,
    info: HostInfo,
    depth: ColorDepth,
    cursor_shape: Option<CursorShape>,
}

impl App {
    fn draw(&mut self, host: &mut HostTerminal) -> Result<()> {
        let cursor = self.pane.cursor();
        host.draw(|frame| {
            let area = frame.area();
            render::draw_pane(&self.pane, area, frame.buffer_mut(), self.depth);
            if let Some((x, y, _)) = cursor
                && x < area.width
                && y < area.height
            {
                frame.set_cursor_position(Position::new(area.x + x, area.y + y));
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
