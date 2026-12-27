mod fonts;
mod model;
mod view;

pub use self::fonts::ordered_font_families;
pub use self::model::{
    AppSettings, ColorSchemeSetting, CursorStyleSetting, DEFAULT_FONT_SIZE, DEFAULT_LINE_HEIGHT,
    FONT_SIZE_RANGE, LINE_HEIGHT_RANGE, LanguageSetting, ShellKind, update_settings,
};
pub use self::view::SettingsWindow;
