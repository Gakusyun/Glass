use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, Sizable as _, TitleBar, h_flex, v_flex,
};
use gpui_kit::{
    Context, FontWeight, IntoElement, ParentElement as _, Render, SharedString, Styled as _,
    Window, div,
};

/// The application window: a title bar with the session tab above the terminal area.
pub struct Workspace {
    shell_name: SharedString,
}

impl Workspace {
    pub fn new(shell_name: impl Into<SharedString>) -> Self {
        Self {
            shell_name: shell_name.into(),
        }
    }
}

impl Render for Workspace {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(self.render_title_bar(cx))
            .child(div().flex_1().min_h_0().w_full())
    }
}

impl Workspace {
    fn render_title_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        TitleBar::new().child(
            h_flex()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Glass"),
                )
                .child(self.render_session_tab(cx)),
        )
    }

    /// The single session tab. It is presentation only until multiple sessions exist.
    fn render_session_tab(&self, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .items_center()
            .gap_2()
            .h_6()
            .px_3()
            .rounded(cx.theme().radius)
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().tab_active)
            .text_color(cx.theme().tab_active_foreground)
            .text_sm()
            .child(Icon::new(IconName::SquareTerminal).small())
            .child(div().whitespace_nowrap().child(self.shell_name.clone()))
    }
}
