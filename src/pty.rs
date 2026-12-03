//! Spawning an app in its own PTY. Reading the PTY and waiting for the
//! child both block, so each gets a small thread that forwards what it sees
//! into the event loop's channel.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::thread;

use anyhow::{Context, Result};
use portable_pty::{ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};
use tokio::sync::mpsc::UnboundedSender;

use crate::pane::Size;

/// What the PTY threads report.
#[derive(Debug)]
pub enum PtyEvent {
    Output(Vec<u8>),
    /// The PTY reached end of file or failed to read.
    Closed,
    /// The child process exited with this code.
    // termos no longer exits with the code; the tests still check it.
    #[cfg_attr(not(test), allow(dead_code))]
    Exited(u32),
}

pub struct Pty {
    master: Box<dyn MasterPty + Send>,
    writer: Box<dyn Write + Send>,
    killer: Box<dyn ChildKiller + Send + Sync>,
    pid: Option<u32>,
}

fn pty_size(size: Size) -> PtySize {
    PtySize {
        rows: size.rows,
        cols: size.cols,
        pixel_width: 0,
        pixel_height: 0,
    }
}

/// The command a new window runs: the given one, else `$SHELL`, else
/// `/bin/sh`. It starts in `cwd`, or termos's own working directory.
pub fn command(argv: &[String], cwd: Option<&Path>) -> CommandBuilder {
    let mut cmd = match argv.split_first() {
        Some((program, args)) => {
            let mut cmd = CommandBuilder::new(program);
            cmd.args(args);
            cmd
        }
        None => {
            let shell = std::env::var("SHELL").ok().filter(|s| !s.is_empty());
            CommandBuilder::new(shell.unwrap_or_else(|| "/bin/sh".into()))
        }
    };
    match cwd {
        Some(dir) => cmd.cwd(dir),
        None => {
            if let Ok(dir) = std::env::current_dir() {
                cmd.cwd(dir);
            }
        }
    }
    // Apps talk to termos's emulator, not the host terminal, so they get
    // the TERM that emulator implements. termos downsamples colours for the
    // host itself.
    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");
    cmd.env("TERMOS", env!("CARGO_PKG_VERSION"));
    cmd
}

impl Pty {
    /// Start `cmd` in a new PTY of `size`. Events about it are sent to `tx`
    /// wrapped by `wrap`, so the caller can tag them with a window id later.
    pub fn spawn<E, F>(
        cmd: CommandBuilder,
        size: Size,
        tx: UnboundedSender<E>,
        wrap: F,
    ) -> Result<Self>
    where
        E: Send + 'static,
        F: Fn(PtyEvent) -> E + Send + Sync + Clone + 'static,
    {
        let pair = native_pty_system()
            .openpty(pty_size(size))
            .context("opening a PTY")?;
        let mut child = pair
            .slave
            .spawn_command(cmd)
            .context("starting the program")?;
        // The child holds its own copy of the slave; ours must close so the
        // master sees EOF when the child is gone.
        drop(pair.slave);

        let killer = child.clone_killer();
        let pid = child.process_id();
        let mut reader = pair
            .master
            .try_clone_reader()
            .context("cloning the PTY reader")?;
        let writer = pair.master.take_writer().context("taking the PTY writer")?;

        let (out_tx, out_wrap) = (tx.clone(), wrap.clone());
        thread::Builder::new()
            .name("pty-reader".into())
            .spawn(move || {
                let mut buf = vec![0u8; 64 * 1024];
                loop {
                    match reader.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            if out_tx
                                .send(out_wrap(PtyEvent::Output(buf[..n].to_vec())))
                                .is_err()
                            {
                                return;
                            }
                        }
                    }
                }
                let _ = out_tx.send(out_wrap(PtyEvent::Closed));
            })?;

        thread::Builder::new()
            .name("pty-wait".into())
            .spawn(move || {
                let code = child.wait().map(|s| s.exit_code()).unwrap_or(1);
                let _ = tx.send(wrap(PtyEvent::Exited(code)));
            })?;

        Ok(Self {
            master: pair.master,
            writer,
            killer,
            pid,
        })
    }

    pub fn write(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        self.writer.write_all(bytes)?;
        self.writer.flush()
    }

    pub fn resize(&self, size: Size) -> Result<()> {
        self.master
            .resize(pty_size(size))
            .context("resizing the PTY")
    }

    /// The child's current working directory, so a new window can open
    /// where the focused one is. Linux only (it reads `/proc`).
    pub fn cwd(&self) -> Option<PathBuf> {
        std::fs::read_link(format!("/proc/{}/cwd", self.pid?)).ok()
    }

    /// Ask the child to stop. Dropping the `Pty` afterwards hangs up the
    /// terminal, which ends most programs that ignore the kill.
    pub fn kill(&mut self) {
        let _ = self.killer.kill();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use tokio::sync::mpsc;

    #[tokio::test]
    async fn runs_a_command_and_reports_exit() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let argv: Vec<String> = ["sh", "-c", "printf \"$TERM $(tput cols)\"; exit 3"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let _pty = Pty::spawn(command(&argv, None), Size::new(42, 10), tx, |e| e).unwrap();

        let mut output = Vec::new();
        let mut code = None;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
        while code.is_none() || !String::from_utf8_lossy(&output).contains("42") {
            match tokio::time::timeout_at(deadline, rx.recv())
                .await
                .expect("timed out")
            {
                Some(PtyEvent::Output(b)) => output.extend(b),
                Some(PtyEvent::Exited(c)) => code = Some(c),
                Some(PtyEvent::Closed) => {}
                None => break,
            }
        }
        assert_eq!(String::from_utf8_lossy(&output), "xterm-256color 42");
        assert_eq!(code, Some(3));
    }

    #[tokio::test]
    async fn starts_in_the_given_directory_and_reports_it() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let dir = std::env::temp_dir().canonicalize().unwrap();
        let argv: Vec<String> = ["sh", "-c", "pwd; sleep 5"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let mut pty = Pty::spawn(command(&argv, Some(&dir)), Size::new(80, 5), tx, |e| e).unwrap();
        let mut output = Vec::new();
        let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
        while !String::from_utf8_lossy(&output).contains('\n') {
            match tokio::time::timeout_at(deadline, rx.recv())
                .await
                .expect("timed out")
            {
                Some(PtyEvent::Output(b)) => output.extend(b),
                _ => break,
            }
        }
        assert_eq!(
            String::from_utf8_lossy(&output).trim(),
            dir.to_str().unwrap()
        );
        assert_eq!(pty.cwd(), Some(dir));
        pty.kill();
    }
}
