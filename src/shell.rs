use std::env;
use std::path::{Path, PathBuf};

/// The default shell detected on this machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shell {
    program: PathBuf,
    display_name: &'static str,
}

impl Shell {
    /// The executable that starts the shell.
    #[allow(dead_code)] // read when the PTY session launches the shell
    pub fn program(&self) -> &Path {
        &self.program
    }

    /// The human-readable name shown in the session tab.
    pub fn display_name(&self) -> &'static str {
        self.display_name
    }
}

/// Prefer PowerShell 7 (`pwsh`) when it is installed, otherwise Windows PowerShell.
pub fn detect() -> Shell {
    match find_on_path("pwsh.exe") {
        Some(program) => Shell {
            program,
            display_name: "PowerShell",
        },
        None => Shell {
            program: windows_powershell(),
            display_name: "Windows PowerShell",
        },
    }
}

fn find_on_path(exe: &str) -> Option<PathBuf> {
    let paths = env::var_os("PATH")?;
    find_in_dirs(env::split_paths(&paths), exe)
}

fn find_in_dirs(dirs: impl IntoIterator<Item = PathBuf>, exe: &str) -> Option<PathBuf> {
    dirs.into_iter()
        .filter(|dir| !dir.as_os_str().is_empty())
        .map(|dir| dir.join(exe))
        .find(|candidate| candidate.is_file())
}

/// `powershell.exe` lives in a fixed location on every supported Windows install;
/// fall back to the bare name (resolved through `PATH`) when that file is missing.
fn windows_powershell() -> PathBuf {
    let system_root = env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let installed = system_root.join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    if installed.is_file() {
        installed
    } else {
        PathBuf::from("powershell.exe")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_first_matching_executable() {
        let root = env::temp_dir().join(format!("glass-shell-test-{}", std::process::id()));
        let empty = root.join("empty");
        let with_pwsh = root.join("with-pwsh");
        std::fs::create_dir_all(&empty).unwrap();
        std::fs::create_dir_all(&with_pwsh).unwrap();
        std::fs::write(with_pwsh.join("pwsh.exe"), b"").unwrap();

        let found = find_in_dirs(
            [PathBuf::new(), empty.clone(), with_pwsh.clone()],
            "pwsh.exe",
        );
        assert_eq!(found, Some(with_pwsh.join("pwsh.exe")));
        assert_eq!(find_in_dirs([empty.clone()], "pwsh.exe"), None);

        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn detected_shell_has_a_program_and_a_name() {
        let shell = detect();
        assert!(!shell.program().as_os_str().is_empty());
        assert!(!shell.display_name().is_empty());
    }
}
