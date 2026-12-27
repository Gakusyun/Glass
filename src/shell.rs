use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

use rust_i18n::t;

use crate::settings::{AppSettings, ShellKind};

/// A shell command ready to be started in a pseudo-terminal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shell {
    program: PathBuf,
    args: Vec<String>,
    display_name: String,
}

impl Shell {
    /// The executable that starts the shell.
    pub fn program(&self) -> &Path {
        &self.program
    }

    /// Arguments passed to the shell executable.
    pub fn args(&self) -> &[String] {
        &self.args
    }

    /// The human-readable name shown in the session tab.
    pub fn display_name(&self) -> &str {
        &self.display_name
    }

    /// Resolves the shell configured in `settings`.
    pub fn resolve(settings: &AppSettings) -> Result<Self, String> {
        match settings.shell {
            ShellKind::Auto => Ok(detect()),
            ShellKind::Pwsh => find_on_path("pwsh.exe")
                .map(|program| Self::new(program, [], "PowerShell"))
                .ok_or_else(|| missing("PowerShell 7 (pwsh.exe)")),
            ShellKind::WindowsPowerShell => {
                Ok(Self::new(windows_powershell(), [], "Windows PowerShell"))
            }
            ShellKind::GitBash => git_bash().ok_or_else(|| missing("Git Bash (bash.exe)")),
            ShellKind::Wsl => {
                let distro = settings
                    .wsl_distro
                    .as_deref()
                    .map(str::trim)
                    .filter(|distro| !distro.is_empty());
                let args = distro
                    .map(|distro| vec!["-d".to_owned(), distro.to_owned()])
                    .unwrap_or_default();
                let display_name = match distro {
                    Some(distro) => format!("WSL ({distro})"),
                    None => "WSL".to_owned(),
                };
                Ok(Self {
                    program: wsl_exe(),
                    args,
                    display_name,
                })
            }
            ShellKind::Custom => {
                let typed = settings
                    .custom_shell_program
                    .as_deref()
                    .unwrap_or_default()
                    .trim();
                let program = expand_env_vars(typed.trim_matches('"').trim());
                if program.is_empty() {
                    return Err(t!("shell.custom_missing").to_string());
                }
                let display_name = display_name_for(&program);
                Ok(Self {
                    program: PathBuf::from(program),
                    args: split_args(&settings.custom_shell_args),
                    display_name,
                })
            }
        }
    }

    fn new(program: PathBuf, args: impl IntoIterator<Item = &'static str>, name: &str) -> Self {
        Self {
            program,
            args: args.into_iter().map(str::to_owned).collect(),
            display_name: name.to_owned(),
        }
    }
}

fn missing(name: &str) -> String {
    t!("shell.not_found", name = name).to_string()
}

/// Prefer PowerShell 7 (`pwsh`) when it is installed, otherwise Windows PowerShell.
pub fn detect() -> Shell {
    match find_on_path("pwsh.exe") {
        Some(program) => Shell::new(program, [], "PowerShell"),
        None => Shell::new(windows_powershell(), [], "Windows PowerShell"),
    }
}

fn git_bash() -> Option<Shell> {
    let program = find_git_bash()?;
    Some(Shell {
        program,
        args: vec!["--login".into(), "-i".into()],
        display_name: "Git Bash".into(),
    })
}

/// Git for Windows installs bash under a few fixed locations; `PATH` may also
/// contain WSL's `System32\bash.exe`, which is not Git Bash.
fn find_git_bash() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(program_files) = env::var_os("ProgramFiles") {
        candidates.push(PathBuf::from(program_files).join(r"Git\bin\bash.exe"));
    }
    if let Some(program_files_x86) = env::var_os("ProgramFiles(x86)") {
        candidates.push(PathBuf::from(program_files_x86).join(r"Git\bin\bash.exe"));
    }
    if let Some(local_app_data) = env::var_os("LocalAppData") {
        candidates.push(PathBuf::from(local_app_data).join(r"Programs\Git\bin\bash.exe"));
    }
    if let Some(found) = candidates.into_iter().find(|candidate| candidate.is_file()) {
        return Some(found);
    }
    find_on_path_excluding("bash.exe", |candidate| {
        candidate
            .parent()
            .and_then(Path::file_name)
            .is_some_and(|dir| dir.eq_ignore_ascii_case("System32"))
    })
}

/// The installed WSL distributions, in the order `wsl -l -q` lists them.
pub fn wsl_distros() -> Vec<String> {
    let Ok(output) = Command::new(wsl_exe()).args(["-l", "-q"]).output() else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    parse_wsl_distros(&output.stdout)
}

fn parse_wsl_distros(output: &[u8]) -> Vec<String> {
    decode_wsl_output(output)
        .lines()
        .map(|line| line.trim_matches(|c: char| c.is_whitespace() || c == '\0'))
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}

/// `wsl.exe -l` writes UTF-16LE on Windows; tolerate plain UTF-8 too.
fn decode_wsl_output(bytes: &[u8]) -> String {
    let bytes = bytes
        .strip_prefix(&[0xFF, 0xFE])
        .or_else(|| bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]))
        .unwrap_or(bytes);
    let pairs = bytes.as_chunks::<2>().0;
    if bytes.len() % 2 == 0 && pairs.iter().any(|pair| pair[1] == 0) {
        let units: Vec<u16> = pairs.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

/// Splits a custom argument string on whitespace, keeping double-quoted spans
/// together (`--config "my file"` becomes two arguments).
fn split_args(input: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut has_token = false;
    for ch in input.chars() {
        match ch {
            '"' => {
                in_quotes = !in_quotes;
                has_token = true;
            }
            c if c.is_whitespace() && !in_quotes => {
                if has_token {
                    args.push(std::mem::take(&mut current));
                    has_token = false;
                }
            }
            c => {
                current.push(c);
                has_token = true;
            }
        }
    }
    if has_token {
        args.push(current);
    }
    args
}

/// Expands `%NAME%` references in a custom shell path; unknown names are kept.
fn expand_env_vars(input: &str) -> String {
    let mut output = String::new();
    let mut rest = input;
    while let Some(start) = rest.find('%') {
        output.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let Some(end) = after.find('%') else {
            output.push('%');
            rest = after;
            break;
        };
        let name = &after[..end];
        match env::var(name) {
            Ok(value) if !name.is_empty() => output.push_str(&value),
            _ => {
                output.push('%');
                output.push_str(name);
                output.push('%');
            }
        }
        rest = &after[end + 1..];
    }
    output.push_str(rest);
    output
}

fn display_name_for(program: &str) -> String {
    Path::new(program)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|stem| !stem.is_empty())
        .unwrap_or(program)
        .to_owned()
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

fn find_on_path_excluding(exe: &str, exclude: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    let paths = env::var_os("PATH")?;
    env::split_paths(&paths)
        .filter(|dir| !dir.as_os_str().is_empty())
        .map(|dir| dir.join(exe))
        .find(|candidate| candidate.is_file() && !exclude(candidate))
}

/// `powershell.exe` lives in a fixed location on every supported Windows install;
/// fall back to the bare name (resolved through `PATH`) when that file is missing.
fn windows_powershell() -> PathBuf {
    system_executable(
        r"System32\WindowsPowerShell\v1.0\powershell.exe",
        "powershell.exe",
    )
}

fn wsl_exe() -> PathBuf {
    system_executable(r"System32\wsl.exe", "wsl.exe")
}

fn system_executable(relative: &str, fallback: &str) -> PathBuf {
    let system_root = env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let installed = system_root.join(relative);
    if installed.is_file() {
        installed
    } else {
        PathBuf::from(fallback)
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
        assert!(shell.args().is_empty());
    }

    #[test]
    fn resolves_wsl_with_and_without_a_distro() {
        let settings = AppSettings {
            shell: ShellKind::Wsl,
            ..Default::default()
        };
        let shell = Shell::resolve(&settings).unwrap();
        assert!(shell.program().ends_with("wsl.exe"));
        assert!(shell.args().is_empty());
        assert_eq!(shell.display_name(), "WSL");

        let settings = AppSettings {
            wsl_distro: Some("Ubuntu".into()),
            ..settings
        };
        let shell = Shell::resolve(&settings).unwrap();
        assert_eq!(shell.args(), ["-d", "Ubuntu"]);
        assert_eq!(shell.display_name(), "WSL (Ubuntu)");
    }

    #[test]
    fn whitespace_in_shell_settings_is_ignored_when_resolving() {
        let settings = AppSettings {
            shell: ShellKind::Wsl,
            wsl_distro: Some("  ".into()),
            ..Default::default()
        };
        let shell = Shell::resolve(&settings).unwrap();
        assert!(shell.args().is_empty());
        assert_eq!(shell.display_name(), "WSL");

        let settings = AppSettings {
            wsl_distro: Some(" Ubuntu ".into()),
            ..settings
        };
        let shell = Shell::resolve(&settings).unwrap();
        assert_eq!(shell.args(), ["-d", "Ubuntu"]);
        assert_eq!(shell.display_name(), "WSL (Ubuntu)");

        let settings = AppSettings {
            shell: ShellKind::Custom,
            custom_shell_program: Some(" C:\\tools\\nu.exe ".into()),
            custom_shell_args: "  -l   -i ".into(),
            ..Default::default()
        };
        let shell = Shell::resolve(&settings).unwrap();
        assert_eq!(shell.program(), Path::new(r"C:\tools\nu.exe"));
        assert_eq!(shell.args(), ["-l", "-i"]);
    }

    #[test]
    fn resolves_a_custom_shell_with_quoted_args() {
        let settings = AppSettings {
            shell: ShellKind::Custom,
            custom_shell_program: Some(r#""C:\tools\nu.exe""#.into()),
            custom_shell_args: r#"-l --config "my file""#.into(),
            ..Default::default()
        };
        let shell = Shell::resolve(&settings).unwrap();
        assert_eq!(shell.program(), Path::new(r"C:\tools\nu.exe"));
        assert_eq!(shell.args(), ["-l", "--config", "my file"]);
        assert_eq!(shell.display_name(), "nu");
    }

    #[test]
    fn a_custom_shell_without_a_program_is_an_error() {
        let settings = AppSettings {
            shell: ShellKind::Custom,
            custom_shell_program: Some("   ".into()),
            ..Default::default()
        };
        assert!(Shell::resolve(&settings).is_err());
    }

    #[test]
    fn git_bash_resolves_when_installed() {
        let settings = AppSettings {
            shell: ShellKind::GitBash,
            ..Default::default()
        };
        if let Ok(shell) = Shell::resolve(&settings) {
            assert!(shell.program().ends_with("bash.exe"));
            assert_eq!(shell.args(), ["--login", "-i"]);
            assert_eq!(shell.display_name(), "Git Bash");
        }
    }

    #[test]
    fn decodes_utf16le_and_utf8_distro_lists() {
        let utf16: Vec<u8> = "Ubuntu\r\nrocky\r\n"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(parse_wsl_distros(&utf16), ["Ubuntu", "rocky"]);
        assert_eq!(
            parse_wsl_distros(b"Ubuntu\r\nrocky\r\n"),
            ["Ubuntu", "rocky"]
        );
        assert!(parse_wsl_distros(b"\xEF\xBB\xBF").is_empty());
    }

    #[test]
    fn splits_arguments_around_quotes() {
        assert_eq!(split_args("  -l  -i "), ["-l", "-i"]);
        assert_eq!(split_args(r#"-c "echo hi""#), ["-c", "echo hi"]);
        assert!(split_args("   ").is_empty());
    }

    #[test]
    fn expands_known_environment_variables_and_keeps_unknown_ones() {
        assert_eq!(
            expand_env_vars("%SystemRoot%\\System32"),
            format!("{}\\System32", env::var("SystemRoot").unwrap())
        );
        assert_eq!(
            expand_env_vars("%GLASS_NO_SUCH_VAR%\\a"),
            "%GLASS_NO_SUCH_VAR%\\a"
        );
        assert_eq!(expand_env_vars("C:\\plain\\path"), r"C:\plain\path");
    }
}
