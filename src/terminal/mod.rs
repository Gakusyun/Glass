mod input;
mod palette;
mod pty;
mod render;

use std::num::NonZeroU16;

use anyhow::Result;
use async_channel::Receiver;
use vt100::{Callbacks, Parser, Screen};

pub use self::input::{encode_key, encode_paste};
pub use self::palette::TerminalPalette;
pub use self::pty::PtySession;
pub use self::render::{
    CursorShape, GridGeometry, GridMetrics, Selection, TerminalFrame, preferred_font_family,
};
use crate::shell::Shell;

/// Rows kept in the scrollback history.
const SCROLLBACK_LEN: usize = 10_000;
const DEFAULT_ROWS: NonZeroU16 = match NonZeroU16::new(24) {
    Some(rows) => rows,
    None => unreachable!(),
};
const DEFAULT_COLS: NonZeroU16 = match NonZeroU16::new(80) {
    Some(cols) => cols,
    None => unreachable!(),
};

/// Replies to terminal queries that `vt100` leaves to the host.
#[derive(Default)]
struct TerminalCallbacks {
    replies: Vec<u8>,
}

impl Callbacks for TerminalCallbacks {
    fn unhandled_csi(
        &mut self,
        screen: &mut Screen,
        intermediate: Option<u8>,
        _intermediate2: Option<u8>,
        params: &[&[u16]],
        action: char,
    ) {
        if intermediate.is_some() {
            return;
        }
        let first = params.first().and_then(|param| param.first().copied());
        match (action, first) {
            // Device Status Report. ConPTY asks for the cursor position and
            // waits for the reply before it sends more output.
            ('n', Some(6)) => {
                let (row, col) = screen.cursor_position();
                self.replies
                    .extend_from_slice(format!("\x1b[{};{}R", row + 1, col + 1).as_bytes());
            }
            ('n', Some(5)) => self.replies.extend_from_slice(b"\x1b[0n"),
            _ => {}
        }
    }
}

/// The terminal session model: a shell running in a PTY and its parsed screen.
pub struct Terminal {
    parser: Parser<TerminalCallbacks>,
    pty: PtySession,
}

impl Terminal {
    pub fn spawn(shell: &Shell) -> Result<Self> {
        let pty = PtySession::spawn(
            shell.program(),
            shell.args(),
            DEFAULT_COLS.get(),
            DEFAULT_ROWS.get(),
        )?;
        let parser = Parser::new_with_callbacks(
            DEFAULT_ROWS,
            DEFAULT_COLS,
            SCROLLBACK_LEN,
            TerminalCallbacks::default(),
        );
        Ok(Self { parser, pty })
    }

    pub fn output(&self) -> &Receiver<Vec<u8>> {
        self.pty.output()
    }

    /// Resolves once the shell process has exited.
    pub fn exit(&self) -> &Receiver<()> {
        self.pty.exit()
    }

    pub fn process_output(&mut self, bytes: &[u8]) {
        self.parser.process(bytes);
        let replies = std::mem::take(&mut self.parser.callbacks_mut().replies);
        if !replies.is_empty() {
            // The shell may already have exited; there is nobody left to answer.
            let _ = self.pty.write(&replies);
        }
    }

    pub fn screen(&self) -> &Screen {
        self.parser.screen()
    }

    /// Sends input bytes to the shell. The shell may have already exited, in
    /// which case the input is dropped.
    pub fn write(&mut self, bytes: &[u8]) {
        let _ = self.pty.write(bytes);
    }

    /// Resizes the terminal grid and tells the shell about the new size.
    /// Returns whether the size changed.
    pub fn resize(&mut self, cols: u16, rows: u16) -> bool {
        let (Some(cols), Some(rows)) = (NonZeroU16::new(cols), NonZeroU16::new(rows)) else {
            return false;
        };
        let (current_rows, current_cols) = self.parser.screen().size();
        if (current_rows, current_cols) == (rows, cols) {
            return false;
        }
        self.parser.set_size(rows, cols);
        let _ = self.pty.resize(cols.get(), rows.get());
        true
    }

    /// Types pasted text as terminal input.
    pub fn paste(&mut self, text: &str) {
        let bytes = encode_paste(text, self.parser.screen().bracketed_paste());
        self.write(&bytes);
    }

    /// Scrolls the view `lines` rows up into the scrollback history.
    pub fn scroll_up(&mut self, lines: usize) {
        let offset = self.parser.screen().scrollback();
        self.parser
            .screen_mut()
            .set_scrollback(offset.saturating_add(lines));
    }

    /// Scrolls the view `lines` rows back down toward the live screen.
    pub fn scroll_down(&mut self, lines: usize) {
        let offset = self.parser.screen().scrollback();
        self.parser
            .screen_mut()
            .set_scrollback(offset.saturating_sub(lines));
    }

    /// Returns the view to the live screen.
    pub fn scroll_to_bottom(&mut self) {
        if self.parser.screen().scrollback() != 0 {
            self.parser.screen_mut().set_scrollback(0);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;
    use crate::shell;

    #[test]
    fn resizes_the_screen_grid() {
        let mut terminal = Terminal::spawn(&shell::detect()).unwrap();
        terminal.resize(100, 30);
        assert_eq!(
            terminal.screen().size(),
            (NonZeroU16::new(30).unwrap(), NonZeroU16::new(100).unwrap())
        );
        // Zero is not a valid terminal size and is ignored.
        terminal.resize(0, 30);
        assert_eq!(terminal.screen().size().0.get(), 30);
    }

    #[test]
    fn scrolls_through_history_and_returns_to_the_live_screen() {
        let mut terminal = Terminal::spawn(&shell::detect()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        terminal.write(b"1..60\r");
        loop {
            while let Ok(chunk) = terminal.output().try_recv() {
                terminal.process_output(&chunk);
            }
            if terminal
                .screen()
                .contents()
                .lines()
                .any(|line| line.trim() == "60")
            {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "the shell did not print the numbered lines"
            );
            std::thread::sleep(Duration::from_millis(10));
        }

        let live_top = terminal.screen().contents();
        terminal.scroll_up(10);
        assert_eq!(terminal.screen().scrollback(), 10);
        assert_ne!(terminal.screen().contents(), live_top);
        terminal.scroll_up(usize::MAX);
        assert_eq!(
            terminal.screen().scrollback(),
            terminal.screen().scrollback_len()
        );
        terminal.scroll_down(5);
        terminal.scroll_to_bottom();
        assert_eq!(terminal.screen().scrollback(), 0);
        assert_eq!(terminal.screen().contents(), live_top);
    }

    #[test]
    fn signals_when_the_shell_exits() {
        let mut terminal = Terminal::spawn(&shell::detect()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        while Instant::now() < deadline {
            while let Ok(chunk) = terminal.output().try_recv() {
                terminal.process_output(&chunk);
            }
            if !terminal.screen().contents().trim().is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        terminal.write(b"exit\r");

        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            match terminal.exit().try_recv() {
                Ok(()) => break,
                Err(async_channel::TryRecvError::Empty) => {
                    assert!(
                        Instant::now() < deadline,
                        "the shell exit was not signalled"
                    );
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(async_channel::TryRecvError::Closed) => {
                    panic!("the exit channel closed without signalling")
                }
            }
        }
    }

    #[test]
    fn runs_a_command_in_git_bash_when_installed() {
        let settings = crate::settings::AppSettings {
            shell: crate::settings::ShellKind::GitBash,
            ..Default::default()
        };
        let Ok(shell) = Shell::resolve(&settings) else {
            return;
        };
        let mut terminal = Terminal::spawn(&shell).unwrap();
        terminal.write(b"echo glass-git-bash-ok\r");
        assert!(
            wait_for_text(&mut terminal, "glass-git-bash-ok", Duration::from_secs(20)),
            "git bash did not run the command: {:?}",
            terminal.screen().contents()
        );
    }

    #[test]
    fn runs_a_command_in_wsl_when_installed() {
        let settings = crate::settings::AppSettings {
            shell: crate::settings::ShellKind::Wsl,
            wsl_distro: crate::shell::wsl_distros().into_iter().next(),
            ..Default::default()
        };
        let shell = Shell::resolve(&settings).unwrap();
        if shell.args().is_empty() && crate::shell::wsl_distros().is_empty() {
            return;
        }
        let mut terminal = Terminal::spawn(&shell).unwrap();
        terminal.write(b"echo glass-wsl-ok\r");
        assert!(
            wait_for_text(&mut terminal, "glass-wsl-ok", Duration::from_secs(30)),
            "wsl did not run the command: {:?}",
            terminal.screen().contents()
        );
    }

    fn wait_for_text(terminal: &mut Terminal, needle: &str, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            while let Ok(chunk) = terminal.output().try_recv() {
                terminal.process_output(&chunk);
            }
            if terminal.screen().contents().contains(needle) {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn starts_a_shell_and_parses_its_prompt() {
        let mut terminal = Terminal::spawn(&shell::detect()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut received_output = false;
        while Instant::now() < deadline {
            while let Ok(chunk) = terminal.output().try_recv() {
                terminal.process_output(&chunk);
                received_output = true;
            }
            if received_output && !terminal.screen().contents().trim().is_empty() {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!(
            "the shell did not draw its prompt: {:?}",
            terminal.screen().contents()
        );
    }
}
