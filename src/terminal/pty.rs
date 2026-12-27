use std::io::{self, Read, Write};
use std::path::Path;
use std::thread;

use anyhow::{Context as _, Result};
use async_channel::{Receiver, Sender};
use portable_pty::{ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};

/// A shell process attached to a pseudo-terminal.
///
/// Output is read on a dedicated thread and forwarded through a channel so the
/// UI thread can await it without blocking. A second thread waits for the
/// shell process itself, since ConPTY keeps the output pipe open after the
/// shell exits.
pub struct PtySession {
    master: Box<dyn MasterPty + Send>,
    writer: Box<dyn Write + Send>,
    killer: Box<dyn ChildKiller + Send + Sync>,
    output: Receiver<Vec<u8>>,
    exit: Receiver<()>,
}

impl PtySession {
    pub fn spawn(program: &Path, args: &[String], cols: u16, rows: u16) -> Result<Self> {
        let pty_system = native_pty_system();
        let size = PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        };
        let pair = pty_system
            .openpty(size)
            .context("failed to open a pseudo-terminal")?;

        let mut command = CommandBuilder::new(program);
        command.args(args);
        let mut child = pair
            .slave
            .spawn_command(command)
            .with_context(|| format!("failed to start {}", program.display()))?;
        // The master side keeps the pseudo-terminal open; the slave handle is
        // only needed to start the process.
        drop(pair.slave);

        let mut reader = pair
            .master
            .try_clone_reader()
            .context("failed to read from the pseudo-terminal")?;
        let writer = pair
            .master
            .take_writer()
            .context("failed to write to the pseudo-terminal")?;
        let killer = child.clone_killer();

        let (sender, output) = async_channel::unbounded();
        thread::Builder::new()
            .name("glass-pty-reader".into())
            .spawn(move || forward_output(&mut reader, sender))
            .context("failed to start the terminal reader thread")?;

        let (exit_sender, exit) = async_channel::bounded(1);
        thread::Builder::new()
            .name("glass-pty-waiter".into())
            .spawn(move || {
                let _ = child.wait();
                let _ = exit_sender.send_blocking(());
            })
            .context("failed to start the shell waiter thread")?;

        Ok(Self {
            master: pair.master,
            writer,
            killer,
            output,
            exit,
        })
    }

    /// Bytes produced by the shell, in arrival order.
    pub fn output(&self) -> &Receiver<Vec<u8>> {
        &self.output
    }

    /// Resolves once the shell process has exited.
    pub fn exit(&self) -> &Receiver<()> {
        &self.exit
    }

    pub fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.writer.write_all(bytes)?;
        self.writer.flush()
    }

    pub fn resize(&self, cols: u16, rows: u16) -> Result<()> {
        self.master
            .resize(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .context("failed to resize the pseudo-terminal")
    }
}

impl Drop for PtySession {
    fn drop(&mut self) {
        let _ = self.killer.kill();
    }
}

fn forward_output(reader: &mut impl Read, sender: Sender<Vec<u8>>) {
    let mut buf = [0u8; 8192];
    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if sender.send_blocking(buf[..n].to_vec()).is_err() {
                    break;
                }
            }
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            // The pseudo-terminal closed, usually because the shell exited.
            Err(_) => break,
        }
    }
}
