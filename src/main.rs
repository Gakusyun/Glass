#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

rust_i18n::i18n!("locales", fallback = "en");

mod cli;
mod i18n;
mod settings;
mod shell;
mod terminal;
mod update;
mod workspace;

use gpui_kit::component::{Theme, TitleBar};
use gpui_kit::{App, AppContext as _, TaskExt as _, WindowBounds, WindowOptions, px, size};
use workspace::Workspace;

fn main() {
    if let Some(code) = cli::run() {
        std::process::exit(code);
    }
    update::cleanup_leftovers();
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(|cx: &mut App| {
            gpui_kit::init(cx);
            Theme::sync_system_appearance(None, cx);

            let mut settings = settings::AppSettings::load();
            settings.retain_installed_font(&cx.text_system().all_font_names());
            i18n::apply_locale(&settings);
            cx.set_global(settings);

            let options = WindowOptions {
                window_bounds: Some(WindowBounds::centered(None, size(px(1040.), px(680.)), cx)),
                window_min_size: Some(size(px(640.), px(400.))),
                ..TitleBar::window_options()
            };
            gpui_kit::open_window(options, cx, |window, cx| {
                cx.new(|cx| Workspace::new(window, cx))
            })
            .detach_and_log_err(cx);
        });
}
