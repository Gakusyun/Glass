use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, Sizable as _, TITLE_BAR_HEIGHT, Theme, TitleBar, h_flex,
    v_flex,
};
use gpui_kit::{
    Context, FocusHandle, FontWeight, InteractiveElement as _, IntoElement, KeyDownEvent,
    MouseButton, ParentElement as _, Pixels, Render, ScrollDelta, ScrollEvent, SharedString,
    Styled as _, Subscription, Window, canvas, div, px, size,
};

use crate::shell;
use crate::terminal::{
    GridMetrics, Terminal, TerminalFrame, TerminalPalette, encode_key, preferred_font_family,
};

/// The application window: a title bar with the session tab above the terminal.
pub struct Workspace {
    shell_name: SharedString,
    font_family: SharedString,
    focus_handle: FocusHandle,
    terminal: Option<Terminal>,
    startup_error: Option<SharedString>,
    /// Height of one terminal row, used to turn pixel scroll deltas into rows.
    line_height: Pixels,
    /// Fractional scroll lines carried over between smooth scroll events.
    pending_scroll_lines: f32,
    _activation_subscription: Subscription,
    _appearance_subscription: Subscription,
}

impl Workspace {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);
        let activation_subscription = cx.observe_window_activation(window, |_, _, cx| cx.notify());
        let appearance_subscription = window
            .observe_window_appearance(|window, cx| Theme::sync_system_appearance(Some(window), cx));

        let shell = shell::detect();
        let shell_name = shell.display_name().into();
        let font_family = preferred_font_family(cx.text_system());
        let (terminal, startup_error) = match Terminal::spawn(&shell) {
            Ok(terminal) => {
                Self::pump_output(&terminal, cx);
                (Some(terminal), None)
            }
            Err(err) => (None, Some(format!("Couldn’t start the shell: {err:#}").into())),
        };
        Self {
            shell_name,
            font_family,
            focus_handle,
            terminal,
            startup_error,
            line_height: px(19.),
            pending_scroll_lines: 0.,
            _activation_subscription: activation_subscription,
            _appearance_subscription: appearance_subscription,
        }
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(terminal) = &mut self.terminal else {
            return;
        };
        let application_cursor = terminal.screen().application_cursor();
        let Some(bytes) = encode_key(
            &event.keystroke,
            event.prefer_character_input,
            application_cursor,
        ) else {
            return;
        };
        let was_scrolled = terminal.screen().scrollback() != 0;
        if was_scrolled {
            terminal.scroll_to_bottom();
        }
        terminal.write(&bytes);
        if was_scrolled {
            cx.notify();
        }
    }

    fn on_scroll(&mut self, event: &ScrollEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(terminal) = &mut self.terminal else {
            return;
        };
        let lines = match event.delta {
            ScrollDelta::Lines(delta) => delta.y,
            ScrollDelta::Pixels(delta) => delta.y.as_f32() / self.line_height.as_f32(),
        };
        self.pending_scroll_lines += lines;
        let whole = self.pending_scroll_lines.trunc();
        if whole == 0. {
            return;
        }
        self.pending_scroll_lines -= whole;
        let whole = whole as i32;
        if whole > 0 {
            terminal.scroll_up(whole as usize);
        } else {
            terminal.scroll_down(whole.unsigned_abs() as usize);
        }
        cx.notify();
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
        let palette = TerminalPalette::for_mode(cx.theme().mode);
        let content = if self.terminal.is_some() {
            let metrics = GridMetrics::new(self.font_family.clone(), window);
            self.sync_terminal_size(window, &metrics);
            self.render_terminal(&palette, &metrics, window, cx)
                .into_any_element()
        } else {
            let area = div().flex_1().min_h_0().w_full();
            match &self.startup_error {
                Some(error) => area
                    .p_4()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(error.clone())
                    .into_any_element(),
                None => area.into_any_element(),
            }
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

    /// Keeps the terminal grid and PTY size matched to the viewport. The
    /// terminal area is everything below the title bar.
    fn sync_terminal_size(&mut self, window: &Window, metrics: &GridMetrics) {
        let viewport = window.viewport_size();
        let area_height = viewport.height - TITLE_BAR_HEIGHT;
        if viewport.width <= px(0.) || area_height <= px(0.) {
            return;
        }
        let (cols, rows) = metrics.grid_size(size(viewport.width, area_height));
        self.line_height = metrics.line_height();
        if let Some(terminal) = &mut self.terminal {
            terminal.resize(cols, rows);
        }
    }

    fn render_terminal(
        &self,
        palette: &TerminalPalette,
        metrics: &GridMetrics,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let Some(terminal) = &self.terminal else {
            return div();
        };
        let frame = TerminalFrame::capture(
            terminal.screen(),
            palette,
            metrics,
            window.is_window_active(),
        );

        div()
            .size_full()
            .relative()
            .track_focus(&self.focus_handle)
            .key_context("Terminal")
            .on_key_down(cx.listener(Self::on_key_down))
            .on_scroll(cx.listener(Self::on_scroll))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _event, window, cx| {
                    this.focus_handle.focus(window, cx);
                    cx.notify();
                }),
            )
            .child(
                canvas(
                    |bounds, _window, _cx| bounds,
                    move |bounds, _state, window, cx| frame.paint(bounds, window, cx),
                )
                .size_full(),
            )
    }
}
