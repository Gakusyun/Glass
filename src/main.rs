use gpui_kit::component::{ActiveTheme as _, TitleBar, v_flex};
use gpui_kit::{
    App, AppContext as _, Context, IntoElement, ParentElement as _, Render, Styled as _,
    TaskExt as _, Window, WindowOptions, div, px, size,
};

struct GlassWindow;

impl Render for GlassWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(TitleBar::new().child(div().text_sm().child("Glass")))
            .child(div().flex_1().min_h_0().w_full())
    }
}

fn main() {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(|cx: &mut App| {
            gpui_kit::init(cx);

            let options = WindowOptions {
                window_min_size: Some(size(px(640.), px(400.))),
                ..TitleBar::window_options()
            };
            gpui_kit::open_window(options, cx, |_window, cx| {
                cx.new(|_| GlassWindow)
            })
            .detach_and_log_err(cx);
        });
}
