use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, Sizable as _, TitleBar, h_flex, v_flex,
};
use gpui_kit::{
    Context, FontWeight, IntoElement, ParentElement as _, Render, SharedString, Styled as _,
    Window, div,
};

use crate::shell;
use crate::terminal::Terminal;

/// The application window: a title bar with the session tab above the terminal.
pub struct Workspace {
    shell_name: SharedString,
    terminal: Option<Terminal>,
    startup_error: Option<SharedString>,
}

impl Workspace {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let shell = shell::detect();
        let shell_name = shell.display_name().into();
        match Terminal::spawn(&shell) {
            Ok(terminal) => {
                Self::pump_output(&terminal, cx);
                Self {
                    shell_name,
                    terminal: Some(terminal),
                    startup_error: None,
                }
            }
            Err(err) => Self {
                shell_name,
                terminal: None,
                startup_error: Some(format!("Couldn’t start the shell: {err:#}").into()),
            },
        }
    }

    /// Forward shell output from the PTY reader thread to the terminal model.
    fn pump_output(terminal: &Terminal, cx: &mut Context<Self>) {
        let output = terminal.output().clone();
        cx.spawn(async move |this, cx| {
            let mut batch = Vec::new();
            while let Ok(first) = output.recv().await {
                batch.clear();
                batch.extend_from_slice(&first);
                while let Ok(more) = output.try_recv() {
                    batch.extend_from_slice(&more);
                }
                let updated = this.update(cx, |workspace, cx| workspace.on_output(&batch, cx));
                if updated.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn on_output(&mut self, bytes: &[u8], cx: &mut Context<Self>) {
        if let Some(terminal) = &mut self.terminal {
            terminal.process_output(bytes);
            cx.notify();
        }
    }
}

impl Render for Workspace {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = div().flex_1().min_h_0().w_full();
        let content = match &self.startup_error {
            Some(error) => content
                .p_4()
                .text_sm()
                .text_color(cx.theme().danger)
                .child(error.clone()),
            None => content,
        };

        v_flex()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(self.render_title_bar(cx))
            .child(content)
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
