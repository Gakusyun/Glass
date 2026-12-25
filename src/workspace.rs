use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, Sizable as _, TitleBar, h_flex, v_flex,
};
use gpui_kit::{
    Context, FontWeight, IntoElement, ParentElement as _, Render, SharedString, Styled as _,
    Window, canvas, div,
};

use crate::shell;
use crate::terminal::{
    GridMetrics, Terminal, TerminalFrame, TerminalPalette, preferred_font_family,
};

/// The application window: a title bar with the session tab above the terminal.
pub struct Workspace {
    shell_name: SharedString,
    font_family: SharedString,
    terminal: Option<Terminal>,
    startup_error: Option<SharedString>,
}

impl Workspace {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let shell = shell::detect();
        let shell_name = shell.display_name().into();
        let font_family = preferred_font_family(cx.text_system());
        match Terminal::spawn(&shell) {
            Ok(terminal) => {
                Self::pump_output(&terminal, cx);
                Self {
                    shell_name,
                    font_family,
                    terminal: Some(terminal),
                    startup_error: None,
                }
            }
            Err(err) => Self {
                shell_name,
                font_family,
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
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = match (&self.terminal, &self.startup_error) {
            (Some(terminal), _) => self
                .render_terminal(terminal, window, cx)
                .into_any_element(),
            (None, Some(error)) => div()
                .flex_1()
                .min_h_0()
                .w_full()
                .p_4()
                .text_sm()
                .text_color(cx.theme().danger)
                .child(error.clone())
                .into_any_element(),
            (None, None) => div().flex_1().min_h_0().w_full().into_any_element(),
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

    fn render_terminal(
        &self,
        terminal: &Terminal,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let palette = TerminalPalette::for_mode(cx.theme().mode);
        let metrics = GridMetrics::new(self.font_family.clone(), window);
        let frame = TerminalFrame::capture(
            terminal.screen(),
            &palette,
            &metrics,
            window.is_window_active(),
        );

        div().size_full().relative().child(
            canvas(
                |bounds, _window, _cx| bounds,
                move |bounds, _state, window, cx| frame.paint(bounds, window, cx),
            )
            .size_full(),
        )
    }
}
