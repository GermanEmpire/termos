//! The event loop and the windows. Every source of events (each window's
//! PTY, the host keyboard, signals) sends into one channel, and the loop
//! handles them one at a time, so no state needs a lock. Redraws are
//! batched to one per frame.

use std::collections::HashMap;
use std::io::{self, BufWriter, Stdout, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::thread;
use std::time::Duration;

use alacritty_terminal::selection::SelectionType;
use alacritty_terminal::vte::ansi::CursorShape;
use anyhow::{Context, Result};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::crossterm::cursor::SetCursorStyle;
use ratatui::crossterm::event::{
    self, Event as HostEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::crossterm::{queue, terminal};
use ratatui::layout::{Position, Rect};
use ratatui::style::Modifier;
use ratatui::widgets::{Clear, Widget};
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::mpsc::{self, UnboundedSender};
use tokio::time::Instant;

use crate::bar::{BarConfig, Module, Status};
use crate::color::ColorDepth;
use crate::config::MAX_WORKSPACES;
use crate::config::{Config, Theme, Wallpaper};
use crate::console::ConsoleFont;
use crate::copy::{self, ClipboardConfig, ScrollbackConfig};
use crate::host::{HostGuard, HostInfo};
use crate::idle::{self, Idle, Step, What};
use crate::input::{self, Action, Command, Mode, Router};
use crate::layout::{self, Dir, WindowId};
use crate::menu::{self, Menu, MenuAction, MenuConfig, Outcome, launcher, settings};
use crate::mouse::{self, MouseConfig, Part};
use crate::notify::{self, Kind, Notifications, Toast};
use crate::pane::{Pane, Size};
use crate::pty::{self, Pty, PtyEvent};
use crate::render::{self, BarHit, BarState, Borders, HintBar};
use crate::workspace::Workspace;

/// At most one redraw per this long (about 60 frames a second).
const FRAME: Duration = Duration::from_millis(16);
/// How long a passing message stays on the shortcut bar.
const FLASH: Duration = Duration::from_secs(3);

#[derive(Debug)]
enum AppEvent {
    Pty(WindowId, PtyEvent),
    Host(HostEvent),
    /// The mouse on a bare TTY, from gpm.
    Gpm(MouseEvent),
    HostClosed(String),
    Signal,
    /// A new second on the clock (and a time to read the system).
    Tick,
    /// Paint the whole screen again: the machine woke from suspend, and
    /// the kernel or systemd may have written over termos on the console.
    Repaint,
    /// A notification popup's time may be up.
    Expire,
    /// Try the console font again: the console was not ready for it.
    RetryFont,
    /// A laptop brightness key, read from `/dev/input` on a bare TTY.
    BrightnessKey(crate::brightness::KeyEvent),
    /// The desktop's clipboard was read, to paste into a window (`None`:
    /// that did not work, so termos's own clipboard goes in).
    Pasted(WindowId, Option<String>),
    /// `[graphical]` resolution and scale were put in force (`Ok(true)`:
    /// the screen changed), or could not be.
    Display(Result<bool, String>),
}

/// Why the loop ended.
enum Exit {
    Quit,
    Signal,
    HostClosed(String),
}

type HostTerminal = Terminal<CrosstermBackend<BufWriter<Stdout>>>;

/// Wipe the screen and forget what ratatui last drew, so the next frame
/// paints every cell. Unlike `Terminal::clear` this does not ask the
/// terminal where its cursor is: once the input thread runs, the answer
/// goes to that thread, and the question fails after two seconds without
/// clearing anything.
fn repaint(host: &mut HostTerminal) -> io::Result<()> {
    use ratatui::backend::{Backend, ClearType};
    host.backend_mut().clear_region(ClearType::All)?;
    // Each swap resets the buffer it swaps out: two reset both.
    host.swap_buffers();
    host.swap_buffers();
    Ok(())
}

/// Run termos until it is told to quit. It starts on an empty desktop
/// showing the wallpaper, or with a first window running `argv` when that
/// is not empty, and keeps running when the last window closes. Returns
/// the exit code termos should exit with.
pub async fn run(
    argv: Vec<String>,
    config: Config,
    config_path: Option<PathBuf>,
    config_dir: Option<PathBuf>,
    wallpaper: Wallpaper,
    notice: Option<String>,
) -> Result<i32> {
    let info = HostInfo::from_env();
    let depth = ColorDepth::from_env();
    let hints = HintBar::new(&config.keys);
    // The console font first: it decides how many cells the screen has.
    let mut console_font = ConsoleFont::default();
    let mut notice = notice;
    // At boot (autologin) the console may not take a font yet: try again
    // a few times in the background before saying so.
    let mut retry_font = false;
    match console_font.apply(&config.console, config_dir.as_deref()) {
        Err(err) if err.transient => retry_font = true,
        Err(err) => {
            notice.get_or_insert(format!("console font: {err}"));
        }
        Ok(_) => {}
    }
    let console_config = config.console.clone();
    let config_file = config_path.clone().or_else(Config::default_path);
    let menus = MenuConfig::from_config(&config, config_file, config_dir, depth);
    let on_vt = crate::console::is_virtual_console();
    let theme = config.colors.fit(depth).for_console(on_vt);
    let (cols, rows) = terminal::size().context("reading the terminal size")?;

    let guard = HostGuard::enter(info)?;
    let backend = CrosstermBackend::new(BufWriter::new(io::stdout()));
    let mut host = Terminal::new(backend)?;
    host.clear()?;

    let (tx, mut rx) = mpsc::unbounded_channel();
    spawn_host_reader(tx.clone())?;
    spawn_signal_handlers(&tx)?;
    spawn_resume_watch(tx.clone());

    let mut app = App {
        windows: HashMap::new(),
        workspaces: (0..MAX_WORKSPACES)
            .map(|i| {
                let mut ws = Workspace::default();
                ws.configure(&config.layout, i);
                ws
            })
            .collect(),
        layouts: config.layout.clone(),
        current: 0,
        next_id: 1,
        area: Rect::default(),
        bar: None,
        top: None,
        show_top: config.bar.show,
        show_bottom: config.desktop.bottom_bar,
        screen: (0, 0),
        status: Status::default(),
        top_config: config.bar.clone(),
        notes: Notifications::new(config.notifications.clone()),
        router: Router::new(config.keys),
        hints,
        wallpaper,
        theme,
        borders: Borders::pick(info.unicode, info.rounded, config.desktop.corners),
        info,
        depth,
        cursor_shape: None,
        menu: None,
        menus,
        notice,
        flash: None,
        config_path,
        session: config.session.clone(),
        clock_running: false,
        console_font,
        console_config,
        font_retries: 0,
        display: None,
        mouse: config.mouse.clone(),
        idle: Idle::new(config.idle.clone(), std::time::Instant::now()),
        can_suspend: false,
        can_blank: false,
        on_vt,
        console_colors: Vec::new(),
        gpm: None,
        brightness_keys: None,
        sensitivity: Arc::new(AtomicU32::new(1.0f32.to_bits())),
        pointer: None,
        drag: None,
        hits: Hits::default(),
        scrollback: config.scrollback.clone(),
        clipboard: config.clipboard.clone(),
        copied: String::new(),
        to_host: Vec::new(),
        palette_codes: Vec::new(),
        last_click: None,
        tx,
    };
    app.set_console_colors();
    app.apply_display(&config.graphical);
    app.apply_mouse();
    app.apply_brightness_keys();
    app.apply_idle();
    if retry_font {
        app.retry_font_later();
    }
    app.set_screen(cols, rows);
    app.start_clock();
    if !argv.is_empty() {
        app.open_window(&argv, None)?;
    }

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
        if matches!(
            event,
            AppEvent::Host(HostEvent::Key(_) | HostEvent::Mouse(_) | HostEvent::Paste(_))
                | AppEvent::Gpm(_)
        ) && app.wake()
        {
            // The key or the mouse that turned the display back on, or
            // stopped a suspend, does nothing else.
            let _ = repaint(&mut host);
            dirty = true;
            continue;
        }
        if matches!(event, AppEvent::Host(HostEvent::Key(_))) && app.flash.take().is_some() {
            // A passing message goes with the next key, which still does
            // what it does.
            dirty = true;
        }
        if matches!(event, AppEvent::Host(HostEvent::Key(_))) && app.notes.dismiss_warnings() {
            // So do warning popups, once you are back at the keys.
            dirty = true;
        }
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
                if let Some(text) = effects.copy {
                    // The app copied with OSC 52.
                    app.set_clipboard(text, false);
                }
                dirty = true;
            }
            AppEvent::Pty(_, PtyEvent::Closed) => {}
            AppEvent::Pty(id, PtyEvent::Exited(_)) => {
                app.close_window(id);
                dirty = true;
            }
            AppEvent::Host(HostEvent::Key(_)) if app.notice.is_some() => {
                // The first key only puts the shortcuts back, so it is not
                // lost on a command the user did not mean.
                app.notice = None;
                if !app.show_bottom {
                    let (cols, rows) = app.screen;
                    app.set_screen(cols, rows);
                    app.relayout();
                }
                dirty = true;
            }
            AppEvent::Host(HostEvent::Key(key)) if app.menu.is_some() => {
                if app.menu_key(key, &mut host) {
                    break Exit::Quit;
                }
                dirty = true;
            }
            AppEvent::Host(HostEvent::Key(key))
                if app.router.mode() == Mode::Normal
                    && !app.router.is_prefix(&key)
                    && (app.copy_key(&key, &mut host) || app.page_key(&key)) =>
            {
                // Copy mode, or Shift-PageUp/Down, took the key.
                dirty = true;
            }
            AppEvent::Host(HostEvent::Key(key)) => {
                let mode = app.focused().map(|w| w.pane.mode()).unwrap_or_default();
                match app.router.key(key, mode) {
                    Action::Write(bytes) => app.write_focused(&bytes),
                    Action::Command(Command::Quit) => break Exit::Quit,
                    Action::Command(cmd) => app.command(cmd, &mut host),
                    Action::None => {}
                }
                // The prefix badge comes and goes with key presses.
                dirty = true;
            }
            AppEvent::Host(HostEvent::Mouse(ev)) => {
                let (redraw, quit) = app.mouse(ev, &mut host);
                if quit {
                    break Exit::Quit;
                }
                dirty |= redraw;
            }
            AppEvent::BrightnessKey(ev) => {
                dirty |= app.brightness_key(ev, &mut host);
            }
            AppEvent::Gpm(ev) => {
                // termos draws gpm's pointer itself.
                let at = Some((ev.column, ev.row));
                if app.pointer != at && app.gpm_on() {
                    app.pointer = at;
                    dirty = true;
                }
                let (redraw, quit) = app.mouse(ev, &mut host);
                if quit {
                    break Exit::Quit;
                }
                dirty |= redraw;
            }
            AppEvent::Host(HostEvent::Paste(text)) => {
                // The host terminal's own paste (Ctrl-Shift-V and such).
                if let Some(id) = app.ws().focused() {
                    app.paste_text(id, &text);
                    dirty = true;
                }
            }
            AppEvent::Pasted(id, text) => {
                let text = text
                    .filter(|t| !t.is_empty())
                    .unwrap_or_else(|| app.copied.clone());
                if !app.paste_text(id, &text) {
                    let _ = host.backend_mut().write_all(b"\x07");
                }
                dirty = true;
            }
            AppEvent::Host(HostEvent::Resize(cols, rows)) => {
                app.set_screen(cols, rows);
                app.relayout();
                dirty = true;
            }
            AppEvent::Host(_) => {}
            AppEvent::HostClosed(err) => break Exit::HostClosed(err),
            AppEvent::Signal => break Exit::Signal,
            AppEvent::Repaint => {
                // Also sent after a resume: the idle time starts over, and
                // a display turned off before the suspend comes back on.
                app.wake();
                // Forget what is on screen, so the next frame paints every
                // cell, also those someone else wrote over.
                let _ = repaint(&mut host);
                dirty = true;
            }
            AppEvent::RetryFont => {
                app.retry_font();
                dirty = true;
            }
            AppEvent::Display(result) => {
                if let Err(err) = result {
                    app.notify(Toast::new(Kind::Config, "Resolution not set", err).warning());
                    dirty = true;
                } else if result == Ok(true) {
                    // The terminal resizes on its own; paint it all again.
                    let _ = repaint(&mut host);
                    dirty = true;
                }
            }
            AppEvent::Expire => {
                if app.notes.expire(std::time::Instant::now()) {
                    dirty = true;
                }
            }
            AppEvent::Tick => {
                // Draw only when a text changed, e.g. once a minute.
                if app.status.tick(&app.top_config) {
                    dirty = true;
                }
                let bar = &app.top_config;
                let ends = app.notes.poll(&bar.battery.name, &bar.network.interface);
                if !ends.is_empty() {
                    dirty = true;
                }
                for until in ends {
                    app.expire_at(until);
                }
                if app.idle_tick() {
                    dirty = true;
                }
                if app
                    .flash
                    .as_ref()
                    .is_some_and(|(_, until)| Instant::now() >= *until)
                {
                    app.flash = None;
                    dirty = true;
                }
            }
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
    if app.idle.is_blank() {
        let _ = idle::set_display(true);
    }
    // Back to the console's own font before the login prompt returns.
    app.console_font.quit();
    drop(app);
    drop(host);
    drop(guard);
    Ok(match exit {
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
    /// Workspaces 1 to 9; each window is on exactly one.
    workspaces: Vec<Workspace>,
    /// The index of the workspace on screen.
    current: usize,
    /// `[layout]`: what the layout keys cycle through.
    layouts: crate::layout::LayoutConfig,
    next_id: WindowId,
    /// The part of the host screen the windows tile.
    area: Rect,
    /// The shortcut bar's line at the bottom, when the screen has room.
    bar: Option<Rect>,
    /// The workspace bar's line at the top, when it is on and fits.
    top: Option<Rect>,
    show_top: bool,
    show_bottom: bool,
    /// The host screen's size, in cells.
    screen: (u16, u16),
    /// The top bar modules' last readings: the clock, CPU, RAM ...
    status: Status,
    /// `[bar]`: the top bar's modules, where they go, their options.
    top_config: BarConfig,
    /// Notification popups, and the battery and network they watch.
    notes: Notifications,
    router: Router,
    /// What the shortcut bar lists, from the key bindings.
    hints: HintBar,
    /// The wallpaper, shown where no tiled window is.
    wallpaper: Wallpaper,
    theme: Theme,
    info: HostInfo,
    /// How frames, menus and popups are drawn.
    borders: Borders,
    depth: ColorDepth,
    cursor_shape: Option<CursorShape>,
    /// The open menu, drawn above everything; it gets every key.
    menu: Option<Menu>,
    /// What the menus are built from.
    menus: MenuConfig,
    /// A message on the shortcut bar (such as a config error) until the
    /// next key press.
    notice: Option<String>,
    /// A passing message on the shortcut bar ("config reloaded"), until
    /// the next key or the time given.
    flash: Option<(String, Instant)>,
    /// The config file named with --config, or None for the default one.
    config_path: Option<PathBuf>,
    /// `[session]` as termos started with it; it does not change live.
    session: crate::config::Session,
    /// Whether the once-a-second tick task runs.
    clock_running: bool,
    /// The bare TTY's font from `[console]`, and the one to put back.
    console_font: ConsoleFont,
    /// `[console]` in force, for trying the font again.
    console_config: crate::console::ConsoleConfig,
    /// How often the console font was tried again since it last failed.
    font_retries: u32,
    /// `[graphical]` resolution, scale and output last put in force, in
    /// the login-screen session.
    display: Option<crate::display::Wanted>,
    /// `[mouse]` in force.
    mouse: MouseConfig,
    /// `[idle]`: the timers for the display off and suspend.
    idle: Idle,
    /// Whether termos may suspend the machine when idle here.
    can_suspend: bool,
    /// Whether termos can turn the display off here (a console that
    /// took the ioctl, or has not been tried yet).
    can_blank: bool,
    /// termos runs on a Linux virtual console, where the mouse comes from
    /// gpm rather than the host terminal.
    on_vt: bool,
    /// The console colours loaded into the Linux console (their escape
    /// codes; empty for none).
    console_colors: Vec<u8>,
    /// Whether the gpm reader should be connected, once it was started.
    gpm: Option<Arc<AtomicBool>>,
    /// The brightness key watcher: whether it acts, and the backlight it
    /// compares; `None` when it is not running.
    brightness_keys: Option<(Arc<AtomicBool>, Arc<std::sync::Mutex<String>>)>,
    /// `[mouse] sensitivity` for the gpm reader, as f32 bits.
    sensitivity: Arc<AtomicU32>,
    /// Where gpm's pointer is, drawn by termos on a bare TTY.
    pointer: Option<(u16, u16)>,
    /// What a held mouse button is doing.
    drag: Option<Drag>,
    /// Where the last frame put the things a click can land on.
    hits: Hits,
    /// `[scrollback]` in force.
    scrollback: ScrollbackConfig,
    /// `[clipboard]` in force.
    clipboard: ClipboardConfig,
    /// termos's own clipboard: the last text copied.
    copied: String,
    /// Bytes for the host terminal (OSC 52), sent with the next frame.
    to_host: Vec<u8>,
    /// Escape codes that change the console's colours, sent before the
    /// next frame. The Linux console keeps the old colours on what is
    /// already on screen, so the whole frame is drawn again after them.
    palette_codes: Vec<u8>,
    /// The last click in a window: when, where, and how many in a row,
    /// for double and triple clicks.
    last_click: Option<(std::time::Instant, (u16, u16), u8)>,
    tx: UnboundedSender<AppEvent>,
}

/// Where the last frame drew what can be clicked, besides the windows.
#[derive(Debug, Default)]
struct Hits {
    /// The top bar's workspaces and modules.
    bar: Vec<(Rect, BarHit)>,
    /// Each side's modules, for a [`BarHit::Module`].
    modules: [Vec<Module>; 3],
    /// The popups, newest first.
    popups: Vec<Rect>,
}

/// What a held mouse button is doing.
#[derive(Debug, Clone, Copy)]
enum Drag {
    /// Pressed inside an app that asked for the mouse: its drags and the
    /// release go to it too, wherever the pointer goes.
    App { id: WindowId, button: MouseButton },
    /// Moving a floating window by its title.
    Move {
        id: WindowId,
        from: (u16, u16),
        start: Rect,
    },
    /// Resizing a floating window by its frame.
    Resize {
        id: WindowId,
        from: (u16, u16),
        start: Rect,
        edges: mouse::Edges,
    },
    /// Moving the edges a tiled window shares with its neighbours: the
    /// side and where its boundary was, across and down.
    Split {
        id: WindowId,
        from: (u16, u16),
        across: Option<(Dir, u16)>,
        down: Option<(Dir, u16)>,
    },
    /// A tiled window's title, to drop on another tiled window.
    Swap { id: WindowId },
    /// Selecting text in a window.
    Select { id: WindowId },
}

impl App {
    /// Read every module on the top bar, and start the once-a-second tick
    /// when the bar shows a clock or a system module and it is not ticking
    /// yet.
    fn start_clock(&mut self) {
        self.status.nerd = self.top_config.icons.nerd(self.info.console || self.on_vt);
        self.status.reset(&self.top_config);
        let ticks =
            self.top_config.ticks() || self.notes.config.watches() || self.idle.config.wanted();
        if ticks && !self.clock_running {
            spawn_clock(self.tx.clone());
            self.clock_running = true;
        }
    }

    /// Show a notification popup, and take it down when its time is up.
    fn notify(&mut self, toast: Toast) {
        if let Some(until) = self.notes.push(toast) {
            self.expire_at(until);
        }
    }

    /// Check the popups just after `until`.
    fn expire_at(&self, until: std::time::Instant) {
        let tx = self.tx.clone();
        let at = Instant::from_std(until) + Duration::from_millis(20);
        tokio::spawn(async move {
            tokio::time::sleep_until(at).await;
            let _ = tx.send(AppEvent::Expire);
        });
    }

    /// Read the config file again and put it in force, keeping every
    /// window. A mistake keeps the settings as they are and says so in a
    /// popup, or on the shortcut bar when config popups are off.
    fn reload_config(&mut self) {
        self.reload(false);
    }

    /// Load the scheme's console colours into the Linux console (on a
    /// real virtual console) or into the terminal of the login-screen
    /// session (OSC 4/10/11), or put their own back. Other terminal
    /// emulators keep their colours.
    fn set_console_colors(&mut self) {
        let (codes, reset) = if self.on_vt {
            (self.theme.console.setup(), crate::color::CONSOLE_RESET)
        } else if crate::graphical::active() {
            (self.theme.console.osc_setup(), crate::color::OSC_RESET)
        } else {
            (Vec::new(), crate::color::CONSOLE_RESET)
        };
        if codes == self.console_colors {
            return;
        }
        if codes.is_empty() {
            self.palette_codes.extend_from_slice(reset);
        }
        self.palette_codes.extend_from_slice(&codes);
        crate::host::set_palette_reset((!codes.is_empty()).then_some(reset));
        self.console_colors = codes;
    }

    /// Reload the config; `quiet` leaves out the "config reloaded" popup
    /// (the settings menu shows the change itself). Errors always show.
    fn reload(&mut self, quiet: bool) {
        let dir = self.menus.dir.clone();
        let loaded = Config::load(self.config_path.as_deref()).and_then(|config| {
            let wallpaper = config.desktop.load_wallpaper(dir.as_deref())?;
            Ok((config, wallpaper))
        });
        let (config, wallpaper) = match loaded {
            Ok(it) => it,
            Err(err) if self.notes.config.config_on() => {
                self.notify(
                    Toast::new(
                        Kind::Config,
                        "Config not reloaded",
                        crate::config::one_line(&err),
                    )
                    .warning(),
                );
                return;
            }
            Err(err) => {
                self.flash = None;
                self.notice = Some(format!(
                    "config not reloaded: {}",
                    crate::config::one_line(&err)
                ));
                let (cols, rows) = self.screen;
                self.set_screen(cols, rows);
                self.relayout();
                return;
            }
        };
        self.hints = HintBar::new(&config.keys);
        let file = self.config_path.clone().or_else(Config::default_path);
        self.menus = MenuConfig::from_config(&config, file, dir, self.depth);
        self.router = Router::new(config.keys);
        self.theme = config.colors.fit(self.depth).for_console(self.on_vt);
        self.set_console_colors();
        self.apply_display(&config.graphical);
        self.show_top = config.bar.show;
        self.show_bottom = config.desktop.bottom_bar;
        self.borders = Borders::pick(self.info.unicode, self.info.rounded, config.desktop.corners);
        self.top_config = config.bar;
        self.notes.set_config(config.notifications.clone());
        if config.layout != self.layouts {
            // A changed [layout] table sets every workspace up again.
            for (i, ws) in self.workspaces.iter_mut().enumerate() {
                ws.configure(&config.layout, i);
            }
            self.layouts = config.layout.clone();
            self.relayout();
        }
        self.mouse = config.mouse.clone();
        self.apply_mouse();
        self.apply_brightness_keys();
        self.scrollback = config.scrollback.clone();
        self.clipboard = config.clipboard.clone();
        for window in self.windows.values_mut() {
            window
                .pane
                .set_options(self.scrollback.lines, self.clipboard.app_copy);
        }
        self.idle
            .set_config(config.idle.clone(), std::time::Instant::now());
        self.apply_idle();
        self.wallpaper = wallpaper;
        self.start_clock();
        self.console_config = config.console.clone();
        self.font_retries = 0;
        let font = self
            .console_font
            .apply(&config.console, self.menus.dir.as_deref());
        if let Ok(true) = font {
            // Another font size gives the screen another number of cells.
            if let Ok((cols, rows)) = terminal::size() {
                self.screen = (cols, rows);
            }
            let _ = self.tx.send(AppEvent::Repaint);
        }
        let popups = self.notes.config.config_on();
        if let Err(err) = font {
            if popups {
                self.notify(
                    Toast::new(
                        Kind::Config,
                        "Config reloaded",
                        format!("but the console font: {err}"),
                    )
                    .warning(),
                );
                self.relayout();
                return;
            }
            self.flash = None;
            self.notice = Some(format!("config reloaded, but the console font: {err}"));
            let (cols, rows) = self.screen;
            self.set_screen(cols, rows);
            self.relayout();
            return;
        }
        let mut text = String::from("config reloaded");
        if config.session != self.session {
            text.push_str(" ([session] shell takes a restart)");
        }
        self.notice = None;
        if quiet {
            let (cols, rows) = self.screen;
            self.set_screen(cols, rows);
            self.relayout();
            return;
        }
        if popups {
            self.flash = None;
            let body = text.replacen("config reloaded", "reloaded", 1);
            self.notify(Toast::new(Kind::Config, "Config", body));
            let (cols, rows) = self.screen;
            self.set_screen(cols, rows);
            self.relayout();
            return;
        }
        self.flash = Some((text, Instant::now() + FLASH));
        let tx = self.tx.clone();
        tokio::spawn(async move {
            tokio::time::sleep(FLASH + Duration::from_millis(50)).await;
            let _ = tx.send(AppEvent::Tick);
        });
        let (cols, rows) = self.screen;
        self.set_screen(cols, rows);
        self.relayout();
    }

    /// In the login-screen session: set the screen resolution and scale
    /// from `[graphical]` when they changed, with wlr-randr in the
    /// background (it can take a moment while the screen switches mode).
    fn apply_display(&mut self, config: &crate::graphical::GraphicalConfig) {
        if !crate::graphical::active() {
            return;
        }
        let wanted = config.display();
        if self.display.as_ref() == Some(&wanted) {
            return;
        }
        self.display = Some(wanted.clone());
        let compositor = config.compositor.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let off_first = crate::display::needs_off_first(&compositor);
            let _ = tx.send(AppEvent::Display(crate::display::apply(&wanted, off_first)));
        });
    }

    /// Work out what `[idle]` can do here: turn the display off on a
    /// Linux console, suspend where the machine can (and, by default,
    /// only on a console).
    fn apply_idle(&mut self) {
        let config = &self.idle.config;
        self.can_blank = self.on_vt;
        self.can_suspend = (self.on_vt || crate::graphical::active() || !config.only_tty)
            && config.wanted()
            && idle::suspend_available(&config.command);
    }

    /// A key, the mouse, or a resume: the idle time starts over, a
    /// "suspending" popup goes, and a dark display comes back on. True
    /// when the display was off or the popup showed.
    fn wake(&mut self) -> bool {
        let warned = self.idle.is_warning() && self.notes.dismiss_kind(Kind::Idle);
        if !self.idle.input(std::time::Instant::now()) {
            return warned;
        }
        let _ = idle::set_display(true);
        true
    }

    /// Once a second: the display off, the warning, or suspend, when it is
    /// time. True when something on screen changed.
    fn idle_tick(&mut self) -> bool {
        let now = std::time::Instant::now();
        if self.on_vt && !idle::console_in_front() {
            // Someone may be busy on another TTY.
            return self.wake();
        }
        let host = idle::Host {
            can_blank: self.can_blank,
            can_suspend: self.can_suspend,
            on_battery: self.can_suspend && on_battery(),
        };
        match self.idle.tick(now, host) {
            Step::Nothing => false,
            Step::Blank => {
                if idle::inhibited(What::Idle) {
                    self.idle.inhibited(now);
                } else if idle::set_display(false).is_ok() {
                    self.idle.blanked();
                } else {
                    // This console does not take it; don't try every second.
                    self.can_blank = false;
                }
                false
            }
            Step::Warn(secs) => {
                self.notify(
                    Toast::new(
                        Kind::Idle,
                        "Suspending",
                        format!("in {secs} s, press any key to stay awake"),
                    )
                    .warning(),
                );
                true
            }
            Step::Suspend => {
                self.notes.dismiss_kind(Kind::Idle);
                if idle::inhibited(What::Sleep) {
                    self.idle.inhibited(now);
                } else {
                    let command = self.idle.config.command.clone();
                    if let Err(err) = spawn_detached(&command) {
                        self.notify(Toast::new(Kind::Idle, "Not suspended", err).warning());
                        self.can_suspend = false;
                    }
                    self.idle.suspended(now);
                }
                true
            }
        }
    }

    /// Delays between tries of the console font at boot: about a minute
    /// in all, long enough for the graphics driver to take the console.
    const FONT_RETRIES: [u64; 7] = [500, 1000, 2000, 4000, 8000, 15000, 30000];

    fn retry_font_later(&mut self) {
        let Some(&ms) = Self::FONT_RETRIES.get(self.font_retries as usize) else {
            return;
        };
        self.font_retries += 1;
        let tx = self.tx.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(ms)).await;
            let _ = tx.send(AppEvent::RetryFont);
        });
    }

    /// Try the console font again; say what went wrong only once the
    /// last try failed.
    fn retry_font(&mut self) {
        let config = self.console_config.clone();
        match self.console_font.apply(&config, self.menus.dir.as_deref()) {
            Ok(changed) => {
                self.font_retries = 0;
                if changed {
                    if let Ok((cols, rows)) = terminal::size() {
                        self.set_screen(cols, rows);
                        self.relayout();
                    }
                    let _ = self.tx.send(AppEvent::Repaint);
                }
            }
            Err(err)
                if err.transient && (self.font_retries as usize) < Self::FONT_RETRIES.len() =>
            {
                self.retry_font_later();
            }
            Err(err) => {
                self.notice = Some(format!("console font: {err}"));
                let (cols, rows) = self.screen;
                self.set_screen(cols, rows);
                self.relayout();
            }
        }
    }

    /// Share the host screen between the windows, the workspace bar on
    /// its first line and the shortcut bar on its last. A screen too small
    /// for them gives the windows what the bars would take.
    fn set_screen(&mut self, cols: u16, rows: u16) {
        self.screen = (cols, rows);
        let top = u16::from(self.show_top && rows >= 3);
        // A hidden shortcut bar still comes back for a notice.
        let bottom = u16::from((self.show_bottom || self.notice.is_some()) && rows >= 2);
        self.top = (top == 1).then(|| Rect::new(0, 0, cols, 1));
        self.bar = (bottom == 1).then(|| Rect::new(0, rows - 1, cols, 1));
        self.area = Rect::new(0, top, cols, rows - top - bottom);
    }

    fn ws(&self) -> &Workspace {
        &self.workspaces[self.current]
    }

    fn ws_mut(&mut self) -> &mut Workspace {
        &mut self.workspaces[self.current]
    }

    fn focused(&self) -> Option<&Window> {
        self.windows.get(&self.ws().focused()?)
    }

    fn write_focused(&mut self, bytes: &[u8]) {
        if let Some(window) = self.ws().focused().and_then(|id| self.windows.get_mut(&id)) {
            // Typing goes back to where the app writes, and drops a
            // selection made with the mouse.
            window.pane.scroll_to_bottom();
            window.pane.clear_selection();
            let _ = window.pty.write(bytes);
        }
    }

    /// A key for the focused window's copy mode. Returns false when it
    /// is not in copy mode, so the key goes on as usual.
    fn copy_key(&mut self, key: &event::KeyEvent, host: &mut HostTerminal) -> bool {
        let Some(window) = self.ws().focused().and_then(|id| self.windows.get_mut(&id)) else {
            return false;
        };
        if !window.pane.in_copy() {
            return false;
        }
        match copy::key(&mut window.pane, key) {
            copy::Outcome::Stay => {}
            copy::Outcome::Bell => {
                let _ = host.backend_mut().write_all(b"\x07");
            }
            copy::Outcome::Leave => window.pane.leave_copy(),
            copy::Outcome::Copy(text) => {
                window.pane.leave_copy();
                self.set_clipboard(text, true);
            }
        }
        true
    }

    /// Shift-PageUp and Shift-PageDown scroll the focused window's history
    /// a page, outside full-screen apps. True when the key did that.
    fn page_key(&mut self, key: &event::KeyEvent) -> bool {
        use ratatui::crossterm::event::{KeyCode, KeyEventKind, KeyModifiers};
        if !self.scrollback.page_keys
            || key.kind == KeyEventKind::Release
            || key.modifiers != KeyModifiers::SHIFT
        {
            return false;
        }
        let up = match key.code {
            KeyCode::PageUp => true,
            KeyCode::PageDown => false,
            _ => return false,
        };
        let Some(window) = self.ws().focused().and_then(|id| self.windows.get_mut(&id)) else {
            return false;
        };
        if window
            .pane
            .mode()
            .contains(alacritty_terminal::term::TermMode::ALT_SCREEN)
        {
            return false;
        }
        let page = i32::from(window.pane.size().rows.saturating_sub(1).max(1));
        window.pane.scroll(if up { page } else { -page });
        true
    }

    /// Put `text` on termos's clipboard, the desktop's and (OSC 52) the
    /// host terminal's, as `[clipboard]` says. `say` shows how much was
    /// copied on the shortcut bar.
    fn set_clipboard(&mut self, text: String, say: bool) {
        if text.is_empty() {
            return;
        }
        copy::copy_to_system(&self.clipboard, &text);
        // The Linux console has no clipboard to give it to.
        if self.clipboard.osc52 && !self.info.console {
            self.to_host.extend(copy::osc52(&text));
        }
        if say {
            let n = text.chars().count();
            let what = if n == 1 { "character" } else { "characters" };
            self.flash_for(format!("copied {n} {what}"));
        }
        self.copied = text;
    }

    /// A passing message on the shortcut bar, gone after a few seconds.
    fn flash_for(&mut self, text: String) {
        self.flash = Some((text, Instant::now() + FLASH));
        let tx = self.tx.clone();
        tokio::spawn(async move {
            tokio::time::sleep(FLASH + Duration::from_millis(50)).await;
            let _ = tx.send(AppEvent::Tick);
        });
    }

    /// Paste into window `id`: the desktop's clipboard when termos runs on
    /// a desktop, else termos's own.
    fn paste_into(&mut self, id: WindowId) {
        if copy::pastes_from_system(&self.clipboard) {
            let tx = self.tx.clone();
            copy::read_system(&self.clipboard, move |text| {
                let _ = tx.send(AppEvent::Pasted(id, text));
            });
        } else {
            let _ = self.tx.send(AppEvent::Pasted(id, None));
        }
    }

    /// Type `text` into window `id` as a paste. False when there is
    /// nothing to paste or no such window.
    fn paste_text(&mut self, id: WindowId, text: &str) -> bool {
        let Some(window) = self.windows.get_mut(&id) else {
            return false;
        };
        if text.is_empty() {
            return false;
        }
        if window.pane.in_copy() {
            window.pane.leave_copy();
        }
        let mut mode = window.pane.mode();
        if !self.clipboard.bracketed_paste {
            mode.remove(alacritty_terminal::term::TermMode::BRACKETED_PASTE);
        }
        window.pane.scroll_to_bottom();
        window.pane.clear_selection();
        let _ = window.pty.write(&input::encode_paste(text, mode));
        true
    }

    /// Open a window running `argv` (the shell when empty) next to the
    /// focused one. Returns `false` when there is no room for it.
    fn open_window(&mut self, argv: &[String], cwd: Option<PathBuf>) -> Result<bool> {
        let id = self.next_id;
        // The first window on a workspace always opens, however small the
        // screen.
        let Some(rect) = self.ws().preview_tiled(id, self.area) else {
            return Ok(false);
        };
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
        let area = self.area;
        self.ws_mut().insert_tiled(id, area);
        let mut pane = Pane::new(size);
        pane.set_options(self.scrollback.lines, self.clipboard.app_copy);
        self.windows.insert(id, Window { pane, pty, name });
        self.relayout();
        Ok(true)
    }

    fn close_window(&mut self, id: WindowId) {
        if let Some(mut window) = self.windows.remove(&id) {
            window.pty.kill();
        }
        for ws in &mut self.workspaces {
            if ws.contains(id) {
                ws.remove(id);
            }
        }
        self.relayout();
    }

    /// Fit every window's emulator and PTY to its place on its workspace,
    /// whether or not that workspace is on screen.
    fn relayout(&mut self) {
        let rects: Vec<_> = self
            .workspaces
            .iter()
            .flat_map(|ws| ws.rects(self.area))
            .collect();
        for (id, rect) in rects {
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
                if let Some(id) = self.ws().focused() {
                    self.close_window(id);
                }
                true
            }
            Command::Focus(dir) => {
                let area = self.area;
                let ok = self.ws_mut().focus_dir(dir, area);
                // Leaving a zoom changes sizes even when the focus stays.
                self.relayout();
                ok
            }
            Command::FocusCycle { forward } => {
                self.ws_mut().focus_cycle(forward);
                self.relayout();
                true
            }
            Command::ToggleSplit => {
                self.ws_mut().toggle_split();
                self.relayout();
                true
            }
            Command::Layout { forward } => {
                let area = self.area;
                let layouts = self.layouts.clone();
                let ok = self.ws_mut().cycle_arrange(&layouts, forward, area);
                self.relayout();
                ok
            }
            Command::Masters { more } => {
                let area = self.area;
                let ok = self.ws_mut().change_masters(more, area);
                self.relayout();
                ok
            }
            Command::Move(dir) => {
                let area = self.area;
                let ok = self.ws_mut().move_dir(dir, area);
                self.relayout();
                ok
            }
            Command::Resize(dir) => {
                let area = self.area;
                let ok = self.ws_mut().resize(dir, area);
                self.relayout();
                ok
            }
            Command::Zoom => {
                let ok = self.ws_mut().toggle_zoom();
                self.relayout();
                ok
            }
            Command::ToggleFloating => {
                let area = self.area;
                let ok = self.ws_mut().toggle_floating(area);
                self.relayout();
                ok
            }
            Command::Workspace(n) => {
                self.current = usize::from(n.max(1) - 1).min(MAX_WORKSPACES - 1);
                true
            }
            Command::SendToWorkspace(n) => self.send_to_workspace(n),
            Command::WorkspaceStep { next } => {
                // Through the workspaces, without wrapping around.
                self.current = if next {
                    (self.current + 1).min(MAX_WORKSPACES - 1)
                } else {
                    self.current.saturating_sub(1)
                };
                true
            }
            Command::Custom(i) => {
                let Some(custom) = self.menus.keys.custom.get(usize::from(i)).cloned() else {
                    return;
                };
                match self.exec(custom.command.clone(), custom.action) {
                    Ok(()) => true,
                    Err(err) => {
                        self.flash =
                            Some((format!("{}: {err}", custom.key), Instant::now() + FLASH));
                        false
                    }
                }
            }
            Command::OpenMenu(kind) => {
                let open = self.open_windows();
                self.menu = Some(kind.build(&self.menus, &open));
                true
            }
            Command::ReloadConfig => {
                // Every cell that changes colour differs from the last
                // frame, so the next draw repaints it; no clear needed.
                self.reload_config();
                true
            }
            Command::Volume(change) => {
                let ok = self.status.change_volume(change, &self.top_config.volume);
                // Show the new level at once, not at the next reading.
                self.status.read_volume(&self.top_config);
                if self.notes.config.volume_on() {
                    match self.status.volume_level().filter(|_| ok) {
                        Some((percent, muted)) => self.notify(Toast::volume(percent, muted)),
                        None => self.notify(Toast::new(
                            Kind::Volume,
                            "Volume",
                            "no sound control found (wpctl, pactl, amixer)",
                        )),
                    }
                }
                ok
            }
            Command::Brightness { up } => {
                let options = self.top_config.brightness.clone();
                let result = self.status.change_brightness(up, &options);
                // Show the new level at once, not at the next reading.
                self.status.read_brightness(&self.top_config);
                self.brightness_popup(result.err());
                true
            }
            Command::Redraw => {
                // Forget what is on screen, so the next frame paints every
                // cell.
                let _ = repaint(host);
                true
            }
            Command::CopyMode => {
                let id = self.ws().focused();
                match id.and_then(|id| self.windows.get_mut(&id)) {
                    Some(window) => {
                        window.pane.enter_copy();
                        // Keys go to copy mode now, also from toggle mode.
                        self.router.reset();
                        true
                    }
                    None => false,
                }
            }
            Command::Paste => match self.ws().focused() {
                Some(id) => {
                    self.router.reset();
                    self.paste_into(id);
                    true
                }
                None => false,
            },
        };
        if !ok {
            // No room for another window, or no window that way.
            let _ = host.backend_mut().write_all(b"\x07");
        }
    }

    /// Every window, for the windows menu, in workspace order.
    fn open_windows(&self) -> Vec<menu::windows::OpenWindow> {
        let mut out = Vec::new();
        for (i, ws) in self.workspaces.iter().enumerate() {
            for id in ws.windows() {
                let Some(window) = self.windows.get(&id) else {
                    continue;
                };
                out.push(menu::windows::OpenWindow {
                    id,
                    workspace: i as u8 + 1,
                    title: window.pane.title().unwrap_or(&window.name).to_string(),
                    program: window.name.clone(),
                    floating: ws.is_floating(id),
                    focused: i == self.current && ws.focused() == Some(id),
                });
            }
        }
        out
    }

    /// A key while a menu is open. The prefix closes the menu too, so it
    /// never gets stuck. Returns true when termos should quit.
    fn menu_key(&mut self, key: event::KeyEvent, host: &mut HostTerminal) -> bool {
        let Some(menu) = self.menu.as_mut() else {
            return false;
        };
        let outcome = if self.router.is_prefix(&key) {
            Outcome::Close
        } else {
            menu.key(&key)
        };
        self.menu_outcome(outcome, host)
    }

    /// Do what a key or click in the menu came to. Returns true when
    /// termos should quit.
    fn menu_outcome(&mut self, outcome: Outcome, host: &mut HostTerminal) -> bool {
        match outcome {
            Outcome::Stay => {}
            Outcome::Close => self.menu = None,
            Outcome::Run(MenuAction::Quit) => return true,
            Outcome::Run(MenuAction::Close) => self.menu = None,
            Outcome::Run(MenuAction::Settings(action)) => self.settings_action(action, host),
            Outcome::Run(action) => match self.menu_action(&action) {
                Ok(()) => {
                    self.menu = None;
                    // Typing goes to what was just opened.
                    self.router.reset();
                }
                Err(err) => {
                    if let Some(menu) = self.menu.as_mut() {
                        menu.set_error(err);
                    }
                    let _ = host.backend_mut().write_all(b"\x07");
                }
            },
        }
        false
    }

    /// Something picked in the settings menu: show another page, or write
    /// a change into the config file and put it in force at once.
    fn settings_action(&mut self, action: settings::Action, host: &mut HostTerminal) {
        match action {
            settings::Action::Open(page, pick) => {
                self.menu = Some(settings::menu(&self.menus.settings, page, pick.as_deref()));
            }
            settings::Action::SetScheme {
                scheme,
                edits,
                then,
                pick,
            } => {
                if let Err(err) = settings::write_scheme(&self.menus.settings, &scheme, &edits) {
                    if let Some(menu) = self.menu.as_mut() {
                        menu.set_error(err);
                    }
                    let _ = host.backend_mut().write_all(b"\x07");
                    return;
                }
                self.reload(true);
                self.menu = Some(settings::menu(&self.menus.settings, then, Some(&pick)));
            }
            settings::Action::CopyScheme { from, to } => {
                let made = settings::copy_scheme(&self.menus.settings, &from, &to).and_then(|()| {
                    let edit =
                        settings::Edit::set("colors", "scheme", settings::Value::Str(to.clone()));
                    match &self.menus.settings.file {
                        Some(file) => settings::write(file, &[edit]),
                        None => Err("no config file".into()),
                    }
                });
                if let Err(err) = made {
                    if let Some(menu) = self.menu.as_mut() {
                        menu.set_error(err);
                    }
                    let _ = host.backend_mut().write_all(b"\x07");
                    return;
                }
                self.reload(true);
                self.menu = Some(settings::menu(
                    &self.menus.settings,
                    settings::Page::Scheme(to),
                    None,
                ));
            }
            ref action @ (settings::Action::RemoveScheme(_)
            | settings::Action::RenameScheme { .. }) => {
                let done = settings::scheme_file_action(&self.menus.settings, action).and_then(
                    |(edit, page, pick)| {
                        if let Some(edit) = edit {
                            match &self.menus.settings.file {
                                Some(file) => settings::write(file, &[edit])?,
                                None => return Err("no config file".to_string()),
                            }
                        }
                        Ok((page, pick))
                    },
                );
                match done {
                    Ok((page, pick)) => {
                        self.reload(true);
                        self.menu =
                            Some(settings::menu(&self.menus.settings, page, pick.as_deref()));
                    }
                    Err(err) => {
                        if let Some(menu) = self.menu.as_mut() {
                            menu.set_error(err);
                        }
                        let _ = host.backend_mut().write_all(b"\x07");
                    }
                }
            }
            settings::Action::Fail(err) => {
                if let Some(menu) = self.menu.as_mut() {
                    menu.set_error(err);
                }
                let _ = host.backend_mut().write_all(b"\x07");
            }
            settings::Action::Reload => {
                self.menu = None;
                self.reload_config();
            }
            settings::Action::Set { edits, then, pick } => {
                let written = match &self.menus.settings.file {
                    Some(file) => settings::write(file, &edits),
                    None => Err("no config file: neither $XDG_CONFIG_HOME nor $HOME is set".into()),
                };
                if let Err(err) = written {
                    if let Some(menu) = self.menu.as_mut() {
                        menu.set_error(err);
                    }
                    let _ = host.backend_mut().write_all(b"\x07");
                    return;
                }
                self.reload(true);
                self.menu = Some(settings::menu(&self.menus.settings, then, Some(&pick)));
            }
        }
    }

    /// Carry out what was picked in a menu. The error says what went wrong,
    /// for the menu to show.
    fn menu_action(&mut self, action: &MenuAction) -> Result<(), String> {
        match action {
            MenuAction::Open { argv, float } => {
                let cwd = self.focused().and_then(|w| w.pty.cwd());
                let name = argv.first().map_or("the shell", |p| p.as_str());
                if let Some(program) = argv.first()
                    && !launcher::installed(program, &launcher::path_dirs())
                {
                    return Err(format!("{program}: no such program"));
                }
                match self.open_window(argv, cwd) {
                    Ok(true) => {}
                    Ok(false) => return Err("no room for another window here".into()),
                    Err(err) => return Err(format!("cannot run {name}: {}", root_cause(&err))),
                }
                if *float {
                    let area = self.area;
                    self.ws_mut().toggle_floating(area);
                    self.relayout();
                }
                Ok(())
            }
            MenuAction::Run { argv } => spawn_detached(argv),
            // Handled by the caller.
            MenuAction::Quit | MenuAction::Close | MenuAction::Settings(_) => Ok(()),
            MenuAction::Focus(id) => {
                let Some(n) = self.workspaces.iter().position(|ws| ws.contains(*id)) else {
                    return Err("that window has closed".into());
                };
                self.current = n;
                self.ws_mut().set_focus(*id);
                self.relayout();
                Ok(())
            }
        }
    }

    /// Send the focused window to workspace `n` (1 to 9). It keeps
    /// floating if it floated, and the screen stays where it is.
    fn send_to_workspace(&mut self, n: u8) -> bool {
        let target = usize::from(n.max(1) - 1);
        let Some(id) = self.ws().focused() else {
            return false;
        };
        if target == self.current || target >= MAX_WORKSPACES {
            return false;
        }
        let area = self.area;
        let mut ws = self.ws().clone();
        let floating = ws.remove(id);
        let mut dest = self.workspaces[target].clone();
        match floating {
            Some(rect) => dest.insert_floating(id, rect),
            None => {
                if !dest.insert_tiled(id, area) {
                    return false;
                }
            }
        }
        self.workspaces[self.current] = ws;
        self.workspaces[target] = dest;
        self.relayout();
        true
    }

    /// The popup after a brightness change: the new level, or why it did
    /// not change.
    fn brightness_popup(&mut self, error: Option<crate::brightness::SetError>) {
        if !self.notes.config.brightness_on() {
            return;
        }
        let options = self.top_config.brightness.clone();
        match (error, self.status.brightness_level(&options)) {
            (None, Some((percent, _))) => self.notify(Toast::brightness(percent)),
            (error, _) => {
                let error = error.unwrap_or(crate::brightness::SetError::NoBacklight);
                self.notify(Toast::new(Kind::Brightness, "Brightness", error.message()));
            }
        }
    }

    /// A laptop brightness key: change the brightness, or when the
    /// firmware already did, show the new level.
    fn brightness_key(&mut self, ev: crate::brightness::KeyEvent, host: &mut HostTerminal) -> bool {
        match ev {
            crate::brightness::KeyEvent::Press { up } => {
                self.command(Command::Brightness { up }, host);
                true
            }
            crate::brightness::KeyEvent::Changed => {
                self.status.read_brightness(&self.top_config);
                self.brightness_popup(None);
                true
            }
        }
    }

    /// Put `[bar.brightness] hardware_keys` in force: on a bare TTY, watch
    /// the laptop's brightness keys (a desktop handles them itself).
    fn apply_brightness_keys(&mut self) {
        let options = &self.top_config.brightness;
        if let Some((flag, device)) = &self.brightness_keys {
            flag.store(options.hardware_keys, Ordering::SeqCst);
            if let Ok(mut d) = device.lock() {
                d.clone_from(&options.device);
            }
            return;
        }
        if !self.on_vt || !options.hardware_keys {
            return;
        }
        let flag = Arc::new(AtomicBool::new(true));
        let device = Arc::new(std::sync::Mutex::new(options.device.clone()));
        let tx = self.tx.clone();
        // Without read access to /dev/input (the `input` group) nothing
        // starts, and the keys stay with whatever else handles them.
        if crate::brightness::spawn_keys(flag.clone(), device.clone(), move |ev| {
            tx.send(AppEvent::BrightnessKey(ev)).is_ok()
        }) {
            self.brightness_keys = Some((flag, device));
        }
    }

    /// Whether termos reads the mouse from gpm now.
    fn gpm_on(&self) -> bool {
        self.gpm
            .as_ref()
            .is_some_and(|on| on.load(Ordering::SeqCst))
    }

    /// Put `[mouse]` in force: the host terminal's mouse reporting in a
    /// terminal emulator, gpm on a bare TTY.
    fn apply_mouse(&mut self) {
        let on = self.mouse.enable;
        self.sensitivity
            .store(self.mouse.sensitivity.to_bits(), Ordering::SeqCst);
        if self.on_vt {
            let want = on && self.mouse.gpm;
            if want
                && self.gpm.is_none()
                && let Some(vc) = crate::gpm::console_number()
            {
                let flag = Arc::new(AtomicBool::new(true));
                let tx = self.tx.clone();
                crate::gpm::spawn(vc, flag.clone(), self.sensitivity.clone(), move |ev| {
                    tx.send(AppEvent::Gpm(ev)).is_ok()
                });
                self.gpm = Some(flag);
            }
            if let Some(flag) = &self.gpm {
                flag.store(want, Ordering::SeqCst);
            }
            if !want {
                self.pointer = None;
            }
        } else {
            crate::host::set_mouse_capture(on);
        }
        if !on {
            self.drag = None;
        }
    }

    /// Handle a mouse event. Returns whether to redraw, and whether termos
    /// should quit (a menu item clicked).
    fn mouse(&mut self, ev: MouseEvent, host: &mut HostTerminal) -> (bool, bool) {
        if !self.mouse.enable {
            return (false, false);
        }
        let (x, y) = (ev.column, ev.row);
        let at = Position::new(x, y);

        if let Some(menu) = self.menu.as_mut() {
            let outcome = match ev.kind {
                MouseEventKind::Down(MouseButton::Left) => menu.click(x, y),
                MouseEventKind::Down(_) => Outcome::Close,
                MouseEventKind::ScrollUp => {
                    menu.wheel(false);
                    Outcome::Stay
                }
                MouseEventKind::ScrollDown => {
                    menu.wheel(true);
                    Outcome::Stay
                }
                _ => return (false, false),
            };
            let quit = self.menu_outcome(outcome, host);
            return (true, quit);
        }

        if let Some(drag) = self.drag {
            match ev.kind {
                MouseEventKind::Drag(_) | MouseEventKind::Moved => {
                    return (self.drag_to(drag, &ev), false);
                }
                MouseEventKind::Up(_) => {
                    self.drag = None;
                    self.drag_end(drag, &ev);
                    return (true, false);
                }
                // Another button or the wheel while dragging: as usual.
                _ => {}
            }
        }

        if ev.kind == MouseEventKind::Down(MouseButton::Left)
            && let Some(k) = self.hits.popups.iter().position(|r| r.contains(at))
        {
            self.notes.dismiss(k);
            return (true, false);
        }

        if self.top.is_some_and(|top| top.contains(at)) {
            return self.bar_mouse(&ev, host);
        }
        if self.area.contains(at) {
            return (self.window_mouse(&ev), false);
        }
        (false, false)
    }

    /// A click or the wheel on the top bar: what the module's `click`
    /// table says, else its default (workspaces switch, the layout
    /// cycles, the volume mutes and turns up and down ...). Returns
    /// whether to redraw, and whether to quit.
    fn bar_mouse(&mut self, ev: &MouseEvent, host: &mut HostTerminal) -> (bool, bool) {
        use crate::bar::{Button, ClickAction};
        let at = Position::new(ev.column, ev.row);
        let Some(&(_, hit)) = self.hits.bar.iter().find(|(r, _)| r.contains(at)) else {
            return (false, false);
        };
        let button = match ev.kind {
            MouseEventKind::Down(MouseButton::Left) => Button::Left,
            MouseEventKind::Down(MouseButton::Middle) => Button::Middle,
            MouseEventKind::Down(MouseButton::Right) => Button::Right,
            MouseEventKind::ScrollUp | MouseEventKind::ScrollLeft => Button::WheelUp,
            MouseEventKind::ScrollDown | MouseEventKind::ScrollRight => Button::WheelDown,
            _ => return (false, false),
        };
        let module = match hit {
            BarHit::Workspace(_) => Module::Workspaces,
            BarHit::Module { side, index } => match self.hits.modules[side].get(index) {
                Some(&m) => m,
                None => return (false, false),
            },
        };
        let action = match self.top_config.click(module, button) {
            Some(action) => action,
            None => match hit {
                BarHit::Workspace(n) if button == Button::Left => {
                    self.command(Command::Workspace(n), host);
                    return (true, false);
                }
                _ => return (false, false),
            },
        };
        match action {
            ClickAction::Nothing => (false, false),
            ClickAction::Command(name) => match crate::config::click_command(&name) {
                Some(Command::Quit) => (true, true),
                Some(cmd) => {
                    self.command(cmd, host);
                    (true, false)
                }
                None => (false, false),
            },
            ClickAction::Exec { command, action } => {
                if let Err(err) = self.exec(command, action) {
                    self.flash = Some((format!("{module} click: {err}"), Instant::now() + FLASH));
                }
                (true, false)
            }
        }
    }

    /// Open `argv` in a new window or floating window, or run it in the
    /// background, as a custom shortcut or a bar click says.
    fn exec(&mut self, argv: Vec<String>, how: crate::config::CustomAction) -> Result<(), String> {
        let action = match how {
            crate::config::CustomAction::Run => MenuAction::Run { argv },
            how => MenuAction::Open {
                argv,
                float: how == crate::config::CustomAction::Float,
            },
        };
        self.menu_action(&action).map_err(|err| err.to_string())
    }

    /// The bytes for `ev` that window `id`'s app asked for, at the place
    /// in its window nearest the pointer.
    fn encode_for(
        &self,
        id: WindowId,
        ev: &MouseEvent,
        held: Option<MouseButton>,
    ) -> Option<Vec<u8>> {
        let window = self.windows.get(&id)?;
        let (_, rect) = self
            .ws()
            .rects(self.area)
            .into_iter()
            .find(|(w, _)| *w == id)?;
        let inner = layout::inner(rect);
        if inner.width == 0 || inner.height == 0 {
            return None;
        }
        let col = ev.column.clamp(inner.x, inner.right() - 1) - inner.x;
        let row = ev.row.clamp(inner.y, inner.bottom() - 1) - inner.y;
        mouse::encode(ev, col, row, window.pane.mode(), held)
    }

    fn write_to(&mut self, id: WindowId, bytes: &[u8]) {
        if let Some(window) = self.windows.get_mut(&id) {
            let _ = window.pty.write(bytes);
        }
    }

    /// A mouse event over the windows.
    fn window_mouse(&mut self, ev: &MouseEvent) -> bool {
        let (x, y) = (ev.column, ev.row);
        let area = self.area;
        let Some((id, rect)) = self.ws().window_at(x, y, area) else {
            return false;
        };
        let Some(part) = mouse::part(rect, x, y) else {
            return false;
        };
        let Some(mode) = self.windows.get(&id).map(|w| w.pane.mode()) else {
            return false;
        };
        let in_copy = self.windows.get(&id).is_some_and(|w| w.pane.in_copy());
        // In copy mode termos has the mouse; Shift or Alt takes it from an
        // app that asked for it, to select text there.
        let bypass = ev
            .modifiers
            .intersects(KeyModifiers::SHIFT | KeyModifiers::ALT);
        let wants_mouse =
            mode.intersects(alacritty_terminal::term::TermMode::MOUSE_MODE) && !in_copy;
        let ours = !wants_mouse || bypass;
        match ev.kind {
            MouseEventKind::Down(button) => {
                // Any click focuses (and raises) the window.
                if self.ws().focused() != Some(id) {
                    self.ws_mut().set_focus(id);
                    self.relayout();
                }
                let floating = self.ws().is_floating(id);
                let zoomed = self.ws().is_zoomed();
                let from = (x, y);
                self.drag = match (part, button) {
                    (Part::Inside, MouseButton::Left) if ours => self.select_start(id, ev),
                    (Part::Inside, MouseButton::Middle) if ours => {
                        if self.clipboard.middle_click_paste {
                            self.paste_into(id);
                        }
                        None
                    }
                    (Part::Inside, _) if in_copy => None,
                    (Part::Inside, _) => self.encode_for(id, ev, None).map(|bytes| {
                        self.write_to(id, &bytes);
                        Drag::App { id, button }
                    }),
                    (Part::Title, MouseButton::Left) if floating => Some(Drag::Move {
                        id,
                        from,
                        start: rect,
                    }),
                    (Part::Title, MouseButton::Left) if !zoomed => Some(Drag::Swap { id }),
                    (Part::Edge(edges), MouseButton::Left) if floating => Some(Drag::Resize {
                        id,
                        from,
                        start: rect,
                        edges,
                    }),
                    (Part::Edge(edges), MouseButton::Left) if !zoomed => {
                        let ws = self.ws();
                        let across = if edges.left && ws.has_edge(id, Dir::Left) {
                            Some((Dir::Left, rect.x))
                        } else if edges.right && ws.has_edge(id, Dir::Right) {
                            Some((Dir::Right, rect.right()))
                        } else {
                            None
                        };
                        let down = (edges.bottom && ws.has_edge(id, Dir::Down))
                            .then_some((Dir::Down, rect.bottom()));
                        (across.is_some() || down.is_some()).then_some(Drag::Split {
                            id,
                            from,
                            across,
                            down,
                        })
                    }
                    _ => None,
                };
                true
            }
            MouseEventKind::ScrollUp
            | MouseEventKind::ScrollDown
            | MouseEventKind::ScrollLeft
            | MouseEventKind::ScrollRight => {
                if part == Part::Inside && wants_mouse {
                    if let Some(bytes) = self.encode_for(id, ev, None) {
                        self.write_to(id, &bytes);
                    }
                    return false;
                }
                let up = match ev.kind {
                    MouseEventKind::ScrollUp => true,
                    MouseEventKind::ScrollDown => false,
                    _ => return false,
                };
                let lines = self.mouse.scroll_lines;
                let Some(window) = self.windows.get_mut(&id) else {
                    return false;
                };
                use alacritty_terminal::term::TermMode;
                if !in_copy && mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL) {
                    // Full-screen apps without the mouse (less, man) get
                    // arrow keys, as terminals do.
                    let _ = window.pty.write(&mouse::wheel_keys(up, lines, mode));
                    false
                } else {
                    let lines = i32::from(lines);
                    window.pane.scroll(if up { lines } else { -lines })
                }
            }
            MouseEventKind::Moved if part == Part::Inside && wants_mouse => {
                if let Some(bytes) = self.encode_for(id, ev, None) {
                    self.write_to(id, &bytes);
                }
                false
            }
            _ => false,
        }
    }

    /// The pointer moved with a button held. Returns whether to redraw.
    fn drag_to(&mut self, drag: Drag, ev: &MouseEvent) -> bool {
        let area = self.area;
        let delta = |from: (u16, u16)| {
            (
                i32::from(ev.column) - i32::from(from.0),
                i32::from(ev.row) - i32::from(from.1),
            )
        };
        let shift = |at: u16, by: i32| (i32::from(at) + by).max(0) as u16;
        match drag {
            Drag::App { id, button } => {
                if let Some(bytes) = self.encode_for(id, ev, Some(button)) {
                    self.write_to(id, &bytes);
                }
                false
            }
            Drag::Move { id, from, start } => {
                let (dx, dy) = delta(from);
                let rect = mouse::moved(start, dx, dy, area);
                self.ws_mut().set_float_rect(id, rect, area)
            }
            Drag::Resize {
                id,
                from,
                start,
                edges,
            } => {
                let (dx, dy) = delta(from);
                let min = (layout::MIN_WIDTH, layout::MIN_HEIGHT);
                let rect = mouse::resized(start, edges, dx, dy, area, min);
                let changed = self.ws_mut().set_float_rect(id, rect, area);
                if changed {
                    self.relayout();
                }
                changed
            }
            Drag::Split {
                id,
                from,
                across,
                down,
            } => {
                let (dx, dy) = delta(from);
                let mut changed = false;
                if let Some((side, at)) = across {
                    changed |= self.ws_mut().drag_edge(id, side, shift(at, dx), area);
                }
                if let Some((side, at)) = down {
                    changed |= self.ws_mut().drag_edge(id, side, shift(at, dy), area);
                }
                if changed {
                    self.relayout();
                }
                changed
            }
            Drag::Swap { .. } => false,
            Drag::Select { id } => {
                let Some(inner) = self.inner_rect(id) else {
                    return false;
                };
                let Some(window) = self.windows.get_mut(&id) else {
                    return false;
                };
                // Past the top or bottom, the history scrolls along.
                if ev.row < inner.y {
                    window.pane.scroll(1);
                } else if ev.row >= inner.bottom() {
                    window.pane.scroll(-1);
                }
                let col = ev.column.clamp(inner.x, inner.right() - 1) - inner.x;
                let row = ev.row.clamp(inner.y, inner.bottom() - 1) - inner.y;
                window.pane.select_to(col, row);
                true
            }
        }
    }

    /// Where window `id`'s app is drawn on this workspace.
    fn inner_rect(&self, id: WindowId) -> Option<Rect> {
        let (_, rect) = self
            .ws()
            .rects(self.area)
            .into_iter()
            .find(|(w, _)| *w == id)?;
        let inner = layout::inner(rect);
        (inner.width > 0 && inner.height > 0).then_some(inner)
    }

    /// The cell of window `id`'s app under the pointer.
    fn inside(&self, id: WindowId, ev: &MouseEvent) -> Option<(u16, u16)> {
        let inner = self.inner_rect(id)?;
        let at = Position::new(ev.column, ev.row);
        inner
            .contains(at)
            .then(|| (ev.column - inner.x, ev.row - inner.y))
    }

    /// A left click inside window `id`, for termos: start selecting, by
    /// cells, words (a double click) or lines (a triple click).
    fn select_start(&mut self, id: WindowId, ev: &MouseEvent) -> Option<Drag> {
        let (col, row) = self.inside(id, ev)?;
        let ty = match self.click_count((ev.column, ev.row)) {
            1 => SelectionType::Simple,
            2 => SelectionType::Semantic,
            _ => SelectionType::Lines,
        };
        let window = self.windows.get_mut(&id)?;
        window.pane.select_start(col, row, ty);
        Some(Drag::Select { id })
    }

    /// Count clicks on the same cell in quick succession: 1, 2, 3, 1 ...
    fn click_count(&mut self, at: (u16, u16)) -> u8 {
        let now = std::time::Instant::now();
        let n = match self.last_click {
            Some((when, place, n))
                if place == at && now.duration_since(when) < Duration::from_millis(400) =>
            {
                n % 3 + 1
            }
            _ => 1,
        };
        self.last_click = Some((now, at, n));
        n
    }

    /// The held button came up.
    fn drag_end(&mut self, drag: Drag, ev: &MouseEvent) {
        match drag {
            Drag::App { id, .. } => {
                if let Some(bytes) = self.encode_for(id, ev, None) {
                    self.write_to(id, &bytes);
                }
            }
            Drag::Select { id } => {
                let text = self.windows.get(&id).and_then(|w| w.pane.selection_text());
                if self.clipboard.copy_on_select
                    && let Some(text) = text
                {
                    self.set_clipboard(text, true);
                }
            }
            Drag::Swap { id } => {
                let area = self.area;
                if let Some((other, _)) = self.ws().window_at(ev.column, ev.row, area)
                    && other != id
                    && !self.ws().is_floating(other)
                    && self.ws_mut().swap_tiled(id, other)
                {
                    self.relayout();
                }
            }
            _ => {}
        }
    }

    fn bar_state(&self) -> BarState {
        // With the workspaces on the top bar, they are listed there instead.
        let on_top = self.top.is_some() && self.top_config.has(Module::Workspaces);
        let workspaces = self
            .workspaces
            .iter()
            .enumerate()
            .filter(|_| !on_top)
            .filter(|&(i, ws)| i == self.current || !ws.is_empty())
            .map(|(i, _)| (i as u8 + 1, i == self.current))
            .collect();
        BarState {
            mode: Some(self.router.mode()),
            menu: self.menu.is_some(),
            copy: self.focused_in_copy(),
            workspaces,
            zoomed: self.ws().is_zoomed(),
            notice: self.notice.clone(),
            flash: self.flash.as_ref().map(|(text, _)| text.clone()),
        }
    }

    /// The focused window is in copy mode, and keys go there.
    fn focused_in_copy(&self) -> bool {
        self.router.mode() == Mode::Normal && self.focused().is_some_and(|w| w.pane.in_copy())
    }

    fn draw(&mut self, host: &mut HostTerminal) -> Result<()> {
        if !self.palette_codes.is_empty() {
            let out = host.backend_mut();
            out.write_all(&std::mem::take(&mut self.palette_codes))?;
            out.flush()?;
            // Cells already on screen keep the old colours on the console:
            // forget them, so this frame draws every cell again.
            repaint(host)?;
        }
        let ws = self.ws();
        let focus = ws.focused();
        let rects = ws.rects(self.area);
        let floating: Vec<bool> = rects.iter().map(|(id, _)| ws.is_floating(*id)).collect();
        let badge = match self.router.mode() {
            Mode::Normal => None,
            Mode::Prefix => Some(self.hints.prefix.as_str()),
            Mode::Resize => Some("resize"),
            Mode::SendTo => Some("send to"),
            Mode::Command => Some("toggle mode"),
        };
        // The wallpaper shows wherever no tiled window covers the screen.
        let bare = !ws.has_tiled() && !ws.is_zoomed();
        let bar_state = self.bar_state();
        let mode_text = render::mode_label(self.router.mode(), &self.hints.prefix)
            .or_else(|| self.focused_in_copy().then(|| "COPY".to_string()))
            .filter(|_| self.menu.is_none());
        let layout_text =
            self.top_config
                .layout
                .text(ws.arrange(), &layout_label(ws), self.status.nerd);
        let mut cursor = None;
        let mut bar_hits = Vec::new();
        let mut modules: [Vec<Module>; 3] = Default::default();
        let mut popup_rects = Vec::new();
        let pointer = self.pointer.filter(|_| self.gpm_on());
        host.draw(|frame| {
            let whole = frame.area();
            let buf = frame.buffer_mut();
            if bare {
                render::draw_desktop(&self.wallpaper, self.theme.wallpaper, self.area, buf);
            }
            for (&(id, rect), &float) in rects.iter().zip(&floating) {
                let Some(window) = self.windows.get(&id) else {
                    continue;
                };
                // A floating window hides what is under it, cursor included.
                if float {
                    Clear.render(rect, buf);
                    if let Some((x, y, _)) = cursor
                        && rect.contains(Position::new(x, y))
                    {
                        cursor = None;
                    }
                }
                let focused = focus == Some(id);
                let mut title = window.pane.title().unwrap_or(&window.name).to_string();
                // Scrolled up into the history: say how far.
                let scrolled = window.pane.display_offset();
                if scrolled > 0 {
                    title.push_str(&format!(" [+{scrolled}]"));
                }
                // The prefix's badge on the focused window, else copy
                // mode's (or the search being typed).
                let copy_badge = copy::badge(&window.pane);
                let chrome = render::Frame {
                    title: &title,
                    focused,
                    badge: badge.filter(|_| focused).or(copy_badge.as_deref()),
                    borders: self.borders,
                    theme: &self.theme,
                };
                render::draw_frame(&chrome, rect, buf);
                let inner = layout::inner(rect);
                render::draw_pane(&window.pane, inner, buf, self.depth);
                render::draw_marks(&window.pane, inner, buf, &self.theme);
                if focused
                    && let Some((x, y, shape)) = window.pane.cursor()
                    && x < inner.width
                    && y < inner.height
                {
                    cursor = Some((inner.x + x, inner.y + y, shape));
                }
            }
            if let Some(top) = self.top {
                let tags: Vec<_> = self
                    .workspaces
                    .iter()
                    .enumerate()
                    .map(|(i, ws)| render::WorkspaceTag {
                        number: i as u8 + 1,
                        occupied: !ws.is_empty(),
                        active: i == self.current,
                    })
                    .collect();
                let theme = &self.theme;
                let status = &self.status;
                let segment = |module: Module| -> Option<render::Segment> {
                    let style = |normal: ratatui::style::Style, warn: bool| {
                        if warn { theme.bar_warning } else { normal }
                    };
                    let text = |m: Module, normal: ratatui::style::Style| {
                        status
                            .get(m)
                            .filter(|r| !r.text.is_empty())
                            .map(|r| render::Segment::Text(&r.text, style(normal, r.warn)))
                    };
                    match module {
                        Module::Workspaces => Some(render::Segment::Workspaces(&tags)),
                        Module::Mode => mode_text
                            .as_deref()
                            .map(|t| render::Segment::Text(t, theme.mode)),
                        Module::Layout => Some(render::Segment::Text(&layout_text, theme.layout)),
                        Module::Clock => text(module, theme.clock),
                        Module::Cpu => text(module, theme.cpu),
                        Module::Temp => text(module, theme.temp),
                        Module::Ram => text(module, theme.ram),
                        Module::Storage => text(module, theme.storage),
                        Module::Network => text(module, theme.network),
                        Module::Battery => text(module, theme.battery),
                        Module::Brightness => text(module, theme.brightness),
                        // Muted is no warning: it has its own colour.
                        Module::Volume => {
                            status.get(module).filter(|r| !r.text.is_empty()).map(|r| {
                                let s = if r.warn {
                                    theme.volume_muted
                                } else {
                                    theme.volume
                                };
                                render::Segment::Text(&r.text, s)
                            })
                        }
                    }
                };
                let sides = self.top_config.sides().map(|side| {
                    side.iter()
                        .filter_map(|m| segment(*m).map(|s| (*m, s)))
                        .collect::<Vec<_>>()
                });
                modules = sides
                    .each_ref()
                    .map(|side| side.iter().map(|(m, _)| *m).collect());
                let [left, center, right] =
                    sides.map(|side| side.into_iter().map(|(_, s)| s).collect());
                let bar = render::TopBar {
                    left,
                    center,
                    right,
                    separator: &self.top_config.separator,
                };
                bar_hits = render::draw_top_bar(&bar, &self.theme, top, buf);
            }
            if let Some(bar) = self.bar {
                render::draw_hints(&self.hints, &bar_state, &self.theme, bar, buf);
            }
            if let Some(open) = &self.menu {
                // The menu covers the windows and bars, cursor included.
                cursor = menu::draw(open, &self.theme, self.borders, whole, buf)
                    .map(|p| (p.x, p.y, CursorShape::Block));
            }
            // Popups go over everything; a cursor under one is hidden.
            let popups = notify::draw(&self.notes, &self.theme, self.borders, self.area, buf);
            if let Some((x, y, _)) = cursor
                && popups.iter().any(|r| r.contains(Position::new(x, y)))
            {
                cursor = None;
            }
            popup_rects = popups;
            // gpm's pointer on a bare TTY: the cell under it reversed.
            if let Some((x, y)) = pointer
                && let Some(cell) = buf.cell_mut((x, y))
            {
                cell.modifier.toggle(Modifier::REVERSED);
            }
            if let Some((x, y, _)) = cursor {
                frame.set_cursor_position(Position::new(x, y));
            }
        })?;
        self.hits = Hits {
            bar: bar_hits,
            modules,
            popups: popup_rects,
        };
        if !self.to_host.is_empty() {
            // OSC 52 for the host terminal's clipboard.
            let out = host.backend_mut();
            out.write_all(&std::mem::take(&mut self.to_host))?;
            out.flush()?;
        }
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

/// Run a program in the background with no terminal, in its own process
/// group so it is not hit by signals meant for termos. A thread reaps it.
fn spawn_detached(argv: &[String]) -> Result<(), String> {
    use std::os::unix::process::CommandExt;
    use std::process::{Command as Process, Stdio};
    let Some((program, args)) = argv.split_first() else {
        return Err("no command to run".into());
    };
    let mut child = Process::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .map_err(|err| format!("cannot run {program}: {err}"))?;
    thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// Whether the machine runs on its battery: by the charger when it lists
/// one, else by the battery discharging.
fn on_battery() -> bool {
    match crate::bar::read_ac() {
        Some(ac) => !ac,
        None => crate::bar::read_battery("")
            .is_some_and(|(_, charge)| charge == crate::bar::Charge::Discharging),
    }
}

/// The innermost error, which says what actually went wrong (e.g. "No
/// such file or directory").
fn root_cause(err: &anyhow::Error) -> String {
    let text = err.root_cause().to_string();
    text.lines().next().unwrap_or_default().to_string()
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

/// How often to look whether the machine was suspended.
const RESUME_CHECK: Duration = Duration::from_secs(2);
/// After a resume, paint everything again now and after these delays:
/// messages from drivers and services waking up keep coming for a few
/// seconds.
const RESUME_REPAINTS: [Duration; 3] = [
    Duration::from_secs(2),
    Duration::from_secs(5),
    Duration::from_secs(10),
];

/// Watch for the machine waking from suspend and send [`AppEvent::Repaint`]
/// then. On a TTY the kernel and systemd print straight onto the console
/// on suspend and resume, over what termos drew, and termos cannot see
/// that; painting every cell again wipes it.
fn spawn_resume_watch(tx: UnboundedSender<AppEvent>) {
    let Some(mut last) = time_suspended() else {
        return;
    };
    tokio::spawn(async move {
        loop {
            // Runs on the monotonic clock, which stops while suspended, so
            // this wakes within RESUME_CHECK of a resume.
            tokio::time::sleep(RESUME_CHECK).await;
            let Some(now) = time_suspended() else { return };
            let slept = now.saturating_sub(last) >= Duration::from_secs(1);
            last = now;
            if !slept {
                continue;
            }
            if tx.send(AppEvent::Repaint).is_err() {
                return;
            }
            let mut waited = Duration::ZERO;
            for at in RESUME_REPAINTS {
                tokio::time::sleep(at - waited).await;
                waited = at;
                if tx.send(AppEvent::Repaint).is_err() {
                    return;
                }
            }
            // A suspend during those repaints still counts as one.
            last = time_suspended().unwrap_or(last);
        }
    });
}

/// How long the machine has been suspended since it booted: the boot-time
/// clock keeps counting through a suspend, the monotonic clock does not.
/// None where there is no such clock.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn time_suspended() -> Option<Duration> {
    fn read(clock: libc::clockid_t) -> Option<Duration> {
        let mut ts = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        // SAFETY: ts is a valid timespec for clock_gettime to fill.
        if unsafe { libc::clock_gettime(clock, &mut ts) } != 0 {
            return None;
        }
        Some(Duration::new(
            u64::try_from(ts.tv_sec).ok()?,
            u32::try_from(ts.tv_nsec).ok()?,
        ))
    }
    // Read monotonic first, so the difference never comes out negative.
    let monotonic = read(libc::CLOCK_MONOTONIC)?;
    let boot = read(libc::CLOCK_BOOTTIME)?;
    Some(boot.saturating_sub(monotonic))
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn time_suspended() -> Option<Duration> {
    None
}

/// Send a tick just after each whole second, so a clock with seconds
/// stays exact and one without turns over with the minute.
fn spawn_clock(tx: UnboundedSender<AppEvent>) {
    tokio::spawn(async move {
        loop {
            let into = chrono::Local::now().timestamp_subsec_millis().min(999);
            tokio::time::sleep(Duration::from_millis(u64::from(1000 - into) + 5)).await;
            if tx.send(AppEvent::Tick).is_err() {
                break;
            }
        }
    });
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

/// The layout module's text: the arrangement's name; with monocle, which
/// window of how many is showing; with master and stack, the number of
/// masters when it is not one.
fn layout_label(ws: &Workspace) -> String {
    use crate::layout::Arrange;
    let arrange = ws.arrange();
    let tiled = ws.tiled_windows();
    match arrange {
        Arrange::Monocle if tiled.len() > 1 => {
            let at = ws
                .tiled_focus()
                .and_then(|f| tiled.iter().position(|&w| w == f))
                .map_or(0, |i| i + 1);
            format!("monocle {at}/{}", tiled.len())
        }
        Arrange::Master if ws.masters() != 1 => format!("master {}", ws.masters()),
        _ => arrange.name().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn suspended_time_reads_and_never_goes_back() {
        let first = time_suspended().expect("boot-time clock");
        let second = time_suspended().expect("boot-time clock");
        // Nothing suspends between the two reads; allow for clock jitter.
        assert!(second + Duration::from_millis(50) >= first);
        assert!(second < first + Duration::from_millis(50));
    }
}
