mod shell;
mod workspace;

use gpui_kit::component::TitleBar;
use gpui_kit::{
    App, AppContext as _, TaskExt as _, WindowBounds, WindowOptions, px, size,
};
use workspace::Workspace;

fn main() {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(|cx: &mut App| {
            gpui_kit::init(cx);

            let shell = shell::detect();
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::centered(
                    None,
                    size(px(1040.), px(680.)),
                    cx,
                )),
                window_min_size: Some(size(px(640.), px(400.))),
                ..TitleBar::window_options()
            };
            gpui_kit::open_window(options, cx, move |_window, cx| {
                cx.new(move |_| Workspace::new(shell.display_name()))
            })
            .detach_and_log_err(cx);
        });
}
