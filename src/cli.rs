use std::io::{self, Write};

use rust_i18n::t;

use crate::settings::AppSettings;
use crate::update;

/// Handles command-line invocations. Returns the process exit code, or `None`
/// when the GUI should start.
pub fn run() -> Option<i32> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let command = args.first()?.as_str();
    crate::i18n::apply_locale(&AppSettings::load());
    let mut output = Output::new();
    let code = match command {
        "update" => match update::update(&mut |line| output.stdout(line)) {
            Ok(()) => 0,
            Err(err) => {
                output.stderr(&t!("update.failed", error = format!("{err:#}")));
                1
            }
        },
        "--version" | "-V" | "version" => {
            output.stdout(&t!(
                "update.version",
                version = update::current_version().to_string()
            ));
            0
        }
        "--help" | "-h" | "help" => {
            output.stdout(&t!("update.help"));
            0
        }
        other => {
            output.stderr(&t!("update.unknown", arg = other));
            output.stderr(&t!("update.help"));
            2
        }
    };
    Some(code)
}

struct Output {
    stdout: Box<dyn Write>,
    stderr: Box<dyn Write>,
}

impl Output {
    fn new() -> Self {
        Self {
            stdout: open_std_stream(true),
            stderr: open_std_stream(false),
        }
    }

    fn stdout(&mut self, line: &str) {
        let _ = writeln!(self.stdout, "{line}");
    }

    fn stderr(&mut self, line: &str) {
        let _ = writeln!(self.stderr, "{line}");
    }
}

#[cfg(windows)]
fn open_std_stream(stdout: bool) -> Box<dyn Write> {
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::System::Console::{
        ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE,
    };

    let which = if stdout {
        STD_OUTPUT_HANDLE
    } else {
        STD_ERROR_HANDLE
    };
    let handle = unsafe { GetStdHandle(which) };
    if !handle.is_null() && handle != INVALID_HANDLE_VALUE {
        return if stdout {
            Box::new(io::stdout())
        } else {
            Box::new(io::stderr())
        };
    }
    // The release build is a Windows-subsystem program, so it starts without
    // standard handles. Attach to the caller's console to print CLI output.
    unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    if let Ok(console) = std::fs::OpenOptions::new().write(true).open("CONOUT$") {
        return Box::new(console);
    }
    if stdout {
        Box::new(io::stdout())
    } else {
        Box::new(io::stderr())
    }
}

#[cfg(not(windows))]
fn open_std_stream(stdout: bool) -> Box<dyn Write> {
    if stdout {
        Box::new(io::stdout())
    } else {
        Box::new(io::stderr())
    }
}
