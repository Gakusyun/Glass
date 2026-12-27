use std::env;
use std::fs;
use std::io;
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};

use gpui_kit::{App, Global};
use serde::{Deserialize, Serialize};

use crate::i18n::apply_locale;

/// Default terminal font size in pixels.
pub const DEFAULT_FONT_SIZE: f64 = 14.0;
/// Default line height as a multiple of the font size.
pub const DEFAULT_LINE_HEIGHT: f64 = 1.35;
/// Allowed terminal font sizes in pixels.
pub const FONT_SIZE_RANGE: RangeInclusive<f64> = 8.0..=36.0;
/// Allowed line heights as a multiple of the font size.
pub const LINE_HEIGHT_RANGE: RangeInclusive<f64> = 1.0..=2.0;

/// Which cursor shape the terminal draws.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CursorStyleSetting {
    #[default]
    #[serde(alias = "follow_program")]
    Block,
    Underline,
    Bar,
}

impl CursorStyleSetting {
    pub fn tag(self) -> &'static str {
        match self {
            Self::Block => "block",
            Self::Underline => "underline",
            Self::Bar => "bar",
        }
    }

    pub fn from_tag(tag: &str) -> Option<Self> {
        match tag {
            "block" => Some(Self::Block),
            "underline" => Some(Self::Underline),
            "bar" => Some(Self::Bar),
            _ => None,
        }
    }
}

/// The terminal color scheme.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColorSchemeSetting {
    #[default]
    FollowSystem,
    Campbell,
    OneHalfLight,
    Dracula,
    SolarizedDark,
    SolarizedLight,
}

impl ColorSchemeSetting {
    pub fn tag(self) -> &'static str {
        match self {
            Self::FollowSystem => "follow_system",
            Self::Campbell => "campbell",
            Self::OneHalfLight => "one_half_light",
            Self::Dracula => "dracula",
            Self::SolarizedDark => "solarized_dark",
            Self::SolarizedLight => "solarized_light",
        }
    }

    pub fn from_tag(tag: &str) -> Option<Self> {
        match tag {
            "follow_system" => Some(Self::FollowSystem),
            "campbell" => Some(Self::Campbell),
            "one_half_light" => Some(Self::OneHalfLight),
            "dracula" => Some(Self::Dracula),
            "solarized_dark" => Some(Self::SolarizedDark),
            "solarized_light" => Some(Self::SolarizedLight),
            _ => None,
        }
    }
}

/// The interface language.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LanguageSetting {
    #[default]
    FollowSystem,
    English,
    Chinese,
}

impl LanguageSetting {
    pub fn tag(self) -> &'static str {
        match self {
            Self::FollowSystem => "follow_system",
            Self::English => "english",
            Self::Chinese => "chinese",
        }
    }

    pub fn from_tag(tag: &str) -> Option<Self> {
        match tag {
            "follow_system" => Some(Self::FollowSystem),
            "english" => Some(Self::English),
            "chinese" => Some(Self::Chinese),
            _ => None,
        }
    }
}

/// Which shell the terminal launches.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShellKind {
    /// PowerShell 7 when installed, otherwise Windows PowerShell.
    #[default]
    Auto,
    Pwsh,
    WindowsPowerShell,
    GitBash,
    Wsl,
    Custom,
}

impl ShellKind {
    pub const ALL: [Self; 6] = [
        Self::Auto,
        Self::Pwsh,
        Self::WindowsPowerShell,
        Self::GitBash,
        Self::Wsl,
        Self::Custom,
    ];

    pub fn tag(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Pwsh => "pwsh",
            Self::WindowsPowerShell => "windows_powershell",
            Self::GitBash => "git_bash",
            Self::Wsl => "wsl",
            Self::Custom => "custom",
        }
    }

    pub fn from_tag(tag: &str) -> Option<Self> {
        match tag {
            "auto" => Some(Self::Auto),
            "pwsh" => Some(Self::Pwsh),
            "windows_powershell" => Some(Self::WindowsPowerShell),
            "git_bash" => Some(Self::GitBash),
            "wsl" => Some(Self::Wsl),
            "custom" => Some(Self::Custom),
            _ => None,
        }
    }
}

/// The user's settings, stored as a GPUI global and persisted as JSON.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    /// The terminal font family; `None` uses the preferred installed font.
    pub font_family: Option<String>,
    /// Terminal font size in pixels.
    pub font_size: f64,
    /// Line height as a multiple of the font size.
    pub line_height: f64,
    pub cursor_style: CursorStyleSetting,
    pub cursor_blink: bool,
    pub color_scheme: ColorSchemeSetting,
    pub language: LanguageSetting,
    /// The shell started in the terminal.
    pub shell: ShellKind,
    /// The WSL distribution for [`ShellKind::Wsl`]; `None` uses the default.
    pub wsl_distro: Option<String>,
    /// The executable for [`ShellKind::Custom`].
    pub custom_shell_program: Option<String>,
    /// Space-separated arguments for [`ShellKind::Custom`].
    pub custom_shell_args: String,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            font_family: None,
            font_size: DEFAULT_FONT_SIZE,
            line_height: DEFAULT_LINE_HEIGHT,
            cursor_style: CursorStyleSetting::Block,
            cursor_blink: true,
            color_scheme: ColorSchemeSetting::FollowSystem,
            language: LanguageSetting::FollowSystem,
            shell: ShellKind::Auto,
            wsl_distro: None,
            custom_shell_program: None,
            custom_shell_args: String::new(),
        }
    }
}

impl Global for AppSettings {}

impl AppSettings {
    /// Reads the settings from the standard config file, falling back to
    /// defaults when it is missing or malformed.
    pub fn load() -> Self {
        match config_path() {
            Some(path) => Self::load_from(&path),
            None => Self::default(),
        }
    }

    pub fn load_from(path: &Path) -> Self {
        fs::read_to_string(path)
            .ok()
            .and_then(|contents| serde_json::from_str::<Self>(&contents).ok())
            .map_or_else(Self::default, |mut settings| {
                settings.normalize();
                settings
            })
    }

    /// Writes the settings to the standard config file; errors are ignored
    /// because a failed save must not interrupt the UI.
    pub fn save(&self) {
        if let Some(path) = config_path() {
            let _ = self.save_to(&path);
        }
    }

    pub fn save_to(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self).map_err(io::Error::other)?;
        // Write to a sibling temp file first so a crash mid-write never leaves
        // a truncated settings file behind.
        let temp = path.with_extension("json.tmp");
        fs::write(&temp, json)?;
        fs::rename(&temp, path)
    }

    /// Clears a font family that is not installed, so the preferred font is
    /// used instead of silently falling back per frame.
    pub fn retain_installed_font(&mut self, available: &[String]) {
        if let Some(name) = &self.font_family
            && !available
                .iter()
                .any(|family| family.eq_ignore_ascii_case(name))
        {
            self.font_family = None;
        }
    }

    /// Keeps every value inside its valid range.
    pub fn normalize(&mut self) {
        if let Some(name) = &self.font_family {
            let trimmed = name.trim();
            self.font_family = (!trimmed.is_empty()).then(|| trimmed.to_owned());
        }
        self.font_size = self
            .font_size
            .clamp(*FONT_SIZE_RANGE.start(), *FONT_SIZE_RANGE.end());
        self.line_height = self
            .line_height
            .clamp(*LINE_HEIGHT_RANGE.start(), *LINE_HEIGHT_RANGE.end());
        self.wsl_distro = trimmed(self.wsl_distro.take());
        self.custom_shell_program = trimmed(self.custom_shell_program.take());
        self.custom_shell_args = self.custom_shell_args.trim().to_owned();
    }
}

/// The config file location: `%APPDATA%\Glass\settings.json`.
pub fn config_path() -> Option<PathBuf> {
    env::var_os("APPDATA")
        .filter(|dir| !dir.is_empty())
        .map(|dir| PathBuf::from(dir).join("Glass").join("settings.json"))
}

fn trimmed(value: Option<String>) -> Option<String> {
    value.and_then(|value| {
        let trimmed = value.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    })
}

/// Applies a change to the global settings, persists it, updates the UI
/// language, and redraws every window so the terminal updates live.
pub fn update_settings(app: &mut App, update: impl FnOnce(&mut AppSettings)) {
    let mut settings = app.global::<AppSettings>().clone();
    update(&mut settings);
    settings.normalize();
    apply_locale(&settings);
    settings.save();
    app.set_global(settings);
    app.refresh_windows();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_config(name: &str) -> PathBuf {
        env::temp_dir()
            .join(format!("glass-settings-test-{}-{name}", std::process::id()))
            .join("settings.json")
    }

    #[test]
    fn defaults_match_the_0_0_1_terminal_look() {
        let settings = AppSettings::default();
        assert_eq!(settings.font_family, None);
        assert_eq!(settings.font_size, 14.0);
        assert_eq!(settings.line_height, 1.35);
        assert_eq!(settings.cursor_style, CursorStyleSetting::Block);
        assert!(settings.cursor_blink);
        assert_eq!(settings.color_scheme, ColorSchemeSetting::FollowSystem);
        assert_eq!(settings.language, LanguageSetting::FollowSystem);
        assert_eq!(settings.shell, ShellKind::Auto);
        assert_eq!(settings.wsl_distro, None);
        assert_eq!(settings.custom_shell_program, None);
        assert!(settings.custom_shell_args.is_empty());
    }

    #[test]
    fn settings_round_trip_through_the_config_file() {
        let path = temp_config("round-trip");
        let settings = AppSettings {
            font_family: Some("Cascadia Mono".into()),
            font_size: 18.0,
            line_height: 1.5,
            cursor_style: CursorStyleSetting::Bar,
            cursor_blink: false,
            color_scheme: ColorSchemeSetting::Dracula,
            language: LanguageSetting::Chinese,
            shell: ShellKind::Wsl,
            wsl_distro: Some("Ubuntu".into()),
            custom_shell_program: Some(r"C:\tools\bash.exe".into()),
            custom_shell_args: "--login -i".into(),
        };
        settings.save_to(&path).unwrap();
        assert_eq!(AppSettings::load_from(&path), settings);
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn missing_or_malformed_config_files_fall_back_to_defaults() {
        let path = temp_config("malformed");
        assert_eq!(AppSettings::load_from(&path), AppSettings::default());

        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "{ not json").unwrap();
        assert_eq!(AppSettings::load_from(&path), AppSettings::default());
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn partial_configs_keep_defaults_for_missing_fields() {
        let path = temp_config("partial");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, r#"{"font_size": 20, "cursor_blink": false}"#).unwrap();
        let settings = AppSettings::load_from(&path);
        assert_eq!(settings.font_size, 20.0);
        assert!(!settings.cursor_blink);
        assert_eq!(settings.line_height, DEFAULT_LINE_HEIGHT);
        assert_eq!(settings.color_scheme, ColorSchemeSetting::FollowSystem);
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn out_of_range_values_are_clamped() {
        let path = temp_config("clamp");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, r#"{"font_size": 200, "line_height": 0.1}"#).unwrap();
        let settings = AppSettings::load_from(&path);
        assert_eq!(settings.font_size, 36.0);
        assert_eq!(settings.line_height, 1.0);
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn uninstalled_fonts_are_cleared() {
        let mut settings = AppSettings {
            font_family: Some("Missing Mono".into()),
            ..Default::default()
        };
        settings.retain_installed_font(&["Cascadia Mono".into(), "Consolas".into()]);
        assert_eq!(settings.font_family, None);

        let mut settings = AppSettings {
            font_family: Some("consolas".into()),
            ..Default::default()
        };
        settings.retain_installed_font(&["Cascadia Mono".into(), "Consolas".into()]);
        assert_eq!(settings.font_family.as_deref(), Some("consolas"));
    }

    #[test]
    fn enum_tags_round_trip() {
        for style in [
            CursorStyleSetting::Block,
            CursorStyleSetting::Underline,
            CursorStyleSetting::Bar,
        ] {
            assert_eq!(CursorStyleSetting::from_tag(style.tag()), Some(style));
        }
        for scheme in [
            ColorSchemeSetting::FollowSystem,
            ColorSchemeSetting::Campbell,
            ColorSchemeSetting::OneHalfLight,
            ColorSchemeSetting::Dracula,
            ColorSchemeSetting::SolarizedDark,
            ColorSchemeSetting::SolarizedLight,
        ] {
            assert_eq!(ColorSchemeSetting::from_tag(scheme.tag()), Some(scheme));
        }
        for language in [
            LanguageSetting::FollowSystem,
            LanguageSetting::English,
            LanguageSetting::Chinese,
        ] {
            assert_eq!(LanguageSetting::from_tag(language.tag()), Some(language));
        }
        for kind in ShellKind::ALL {
            assert_eq!(ShellKind::from_tag(kind.tag()), Some(kind));
        }
        assert_eq!(CursorStyleSetting::from_tag("unknown"), None);
        assert_eq!(ColorSchemeSetting::from_tag("unknown"), None);
        assert_eq!(LanguageSetting::from_tag("unknown"), None);
        assert_eq!(ShellKind::from_tag("unknown"), None);
    }

    #[test]
    fn shell_fields_are_trimmed_and_empty_values_dropped() {
        let path = temp_config("shell-normalize");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            &path,
            r#"{"wsl_distro": "  ", "custom_shell_program": "  ", "custom_shell_args": " -l  "}"#,
        )
        .unwrap();
        let settings = AppSettings::load_from(&path);
        assert_eq!(settings.wsl_distro, None);
        assert_eq!(settings.custom_shell_program, None);
        assert_eq!(settings.custom_shell_args, "-l");
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn legacy_follow_program_cursor_style_loads_as_block() {
        let path = temp_config("legacy-cursor");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, r#"{"cursor_style": "follow_program"}"#).unwrap();
        let settings = AppSettings::load_from(&path);
        assert_eq!(settings.cursor_style, CursorStyleSetting::Block);
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
