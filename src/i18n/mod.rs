use std::sync::OnceLock;

use crate::settings::{AppSettings, LanguageSetting};

/// The interface language in effect after resolving "follow system".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Locale {
    En,
    Zh,
}

impl Locale {
    /// The language tag used by rust-i18n and gpui-component.
    pub fn tag(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Zh => "zh-CN",
        }
    }
}

impl LanguageSetting {
    /// Resolves the language setting, detecting the system language lazily.
    pub fn resolve(self) -> Locale {
        match self {
            Self::FollowSystem => system_locale(),
            Self::English => Locale::En,
            Self::Chinese => Locale::Zh,
        }
    }
}

/// The language the application should use, cached after the first lookup.
pub fn system_locale() -> Locale {
    static SYSTEM_LOCALE: OnceLock<Locale> = OnceLock::new();
    *SYSTEM_LOCALE.get_or_init(detect_system_locale)
}

/// Applies the language in `settings` to the application's own strings and to
/// gpui-component's built-in translations.
pub fn apply_locale(settings: &AppSettings) {
    let tag = settings.language.resolve().tag();
    rust_i18n::set_locale(tag);
    gpui_kit::component::set_locale(tag);
}

#[cfg(windows)]
fn detect_system_locale() -> Locale {
    // Primary language id 0x04 is Chinese; every other language uses English.
    let lang_id = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
    match lang_id & 0x03ff {
        0x04 => Locale::Zh,
        _ => Locale::En,
    }
}

#[cfg(not(windows))]
fn detect_system_locale() -> Locale {
    Locale::En
}

#[cfg(test)]
mod tests {
    use rust_i18n::t;

    use super::*;

    #[test]
    fn language_setting_resolves_explicit_and_system_locales() {
        assert_eq!(LanguageSetting::English.resolve(), Locale::En);
        assert_eq!(LanguageSetting::Chinese.resolve(), Locale::Zh);
        assert_eq!(LanguageSetting::FollowSystem.resolve(), system_locale());
    }

    #[test]
    fn both_locales_load_their_translations() {
        assert_eq!(t!("settings.title", locale = "en").to_string(), "Settings");
        assert_eq!(t!("settings.title", locale = "zh-CN").to_string(), "设置");
        assert_eq!(
            t!("shell.start_failed", locale = "en", error = "boom").to_string(),
            "Couldn’t start the shell: boom"
        );
        assert_eq!(
            t!("shell.start_failed", locale = "zh-CN", error = "boom").to_string(),
            "无法启动 shell：boom"
        );
    }
}
