use std::io::{self, Read, Write};
use std::path::Path;
use std::thread;

use anyhow::{Context as _, Result};
use async_channel::{Receiver, Sender};
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};

/// A shell process attached to a pseudo-terminal.
///
/// Output is read on a dedicated thread and forwarded through a channel so the
/// UI thread can await it without blocking.
pub struct PtySession {
    master: Box<dyn MasterPty + Send>,
    writer: Box<dyn Write + Send>,
    child: Box<dyn Child + Send + Sync>,
    output: Receiver<Vec<u8>>,
}

impl PtySession {
    pub fn spawn(program: &Path, cols: u16, rows: u16) -> Result<Self> {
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

        let child = pair
            .slave
            .spawn_command(CommandBuilder::new(program))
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

        let (sender, output) = async_channel::unbounded();
        thread::Builder::new()
            .name("glass-pty-reader".into())
            .spawn(move || forward_output(&mut reader, sender))
            .context("failed to start the terminal reader thread")?;

        Ok(Self {
            master: pair.master,
            writer,
            child,
            output,
        })
    }

    /// Bytes produced by the shell, in arrival order.
    pub fn output(&self) -> &Receiver<Vec<u8>> {
        &self.output
    }

    #[allow(dead_code)] // called when keyboard input is wired up
    pub fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.writer.write_all(bytes)?;
        self.writer.flush()
    }

    #[allow(dead_code)] // used when the terminal view resizes the session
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
        let _ = self.child.kill();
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
