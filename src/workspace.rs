use std::time::Duration;

use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, Sizable as _, TITLE_BAR_HEIGHT, Theme, TitleBar,
    button::{Button, ButtonVariants as _},
    h_flex, v_flex,
};
use gpui_kit::{
    AnyWindowHandle, AppContext as _, ClickEvent, ClipboardItem, Context, FocusHandle, FontWeight,
    InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ParentElement as _, Pixels, Point, Render, ScrollDelta,
    ScrollEvent, SharedString, Styled as _, Subscription, Window, WindowBounds, WindowOptions,
    canvas, div, px, size,
};

use rust_i18n::t;

use crate::settings::{AppSettings, CursorStyleSetting, SettingsWindow};
use crate::shell;
use crate::terminal::{
    CursorShape, GridGeometry, GridMetrics, Selection, Terminal, TerminalFrame, TerminalPalette,
    encode_key, preferred_font_family,
};

/// The application window: a title bar with the session tab above the terminal.
pub struct Workspace {
    shell_name: SharedString,
    /// The font used when the settings do not name one explicitly.
    preferred_font_family: SharedString,
    focus_handle: FocusHandle,
    terminal: Option<Terminal>,
    /// The shell startup error, without the localized prefix.
    startup_error: Option<SharedString>,
    geometry: GridGeometry,
    /// Fractional scroll lines carried over between smooth scroll events.
    pending_scroll_lines: f32,
    selection: Option<Selection>,
    /// The cell where the current left-button drag started.
    drag_anchor: Option<(u16, u16)>,
    /// Whether the blinking cursor is currently in its visible phase.
    cursor_blink_phase: bool,
    /// The settings window opened from the title bar, if it is still open.
    settings_window: Option<AnyWindowHandle>,
    _activation_subscription: Subscription,
    _appearance_subscription: Subscription,
    _window_close_subscription: Subscription,
}

impl Workspace {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);
        let activation_subscription = cx.observe_window_activation(window, |_, _, cx| cx.notify());
        let appearance_subscription = window.observe_window_appearance(|window, cx| {
            Theme::sync_system_appearance(Some(window), cx)
        });
        // The terminal window owns the app: closing it also closes an open
        // settings window instead of leaving the app running without a shell.
        let main_window_id = window.window_handle().window_id();
        let window_close_subscription = cx.on_window_closed(move |app, closed_id| {
            if closed_id == main_window_id {
                app.quit();
            }
        });
        Self::spawn_cursor_blink(window, cx);

        let settings = cx.global::<AppSettings>().clone();
        let preferred_font_family = preferred_font_family(cx.text_system());
        let (shell_name, terminal, startup_error) = match shell::Shell::resolve(&settings) {
            Ok(shell) => {
                let shell_name: SharedString = shell.display_name().into();
                match Terminal::spawn(&shell) {
                    Ok(terminal) => {
                        Self::pump_output(&terminal, window, cx);
                        (shell_name, Some(terminal), None)
                    }
                    Err(err) => (shell_name, None, Some(format!("{err:#}").into())),
                }
            }
            Err(err) => (
                SharedString::from(t!("settings.page.shell").to_string()),
                None,
                Some(err.into()),
            ),
        };
        Self {
            shell_name,
            preferred_font_family,
            focus_handle,
            terminal,
            startup_error,
            geometry: GridGeometry::default(),
            pending_scroll_lines: 0.,
            selection: None,
            drag_anchor: None,
            cursor_blink_phase: true,
            settings_window: None,
            _activation_subscription: activation_subscription,
            _appearance_subscription: appearance_subscription,
            _window_close_subscription: window_close_subscription,
        }
    }

    /// Toggles the cursor between visible and hidden while the terminal has
    /// focus, like a console cursor.
    fn spawn_cursor_blink(window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(530))
                    .await;
                let updated = this.update_in(cx, |workspace, window, cx| {
                    let focused =
                        window.is_window_active() && workspace.focus_handle.is_focused(window);
                    if focused {
                        workspace.cursor_blink_phase = !workspace.cursor_blink_phase;
                        cx.notify();
                    } else {
                        workspace.cursor_blink_phase = true;
                    }
                });
                if updated.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;

        if modifiers.control && !modifiers.alt && !modifiers.platform {
            match keystroke.key.as_str() {
                // Ctrl+Shift+C copies what is selected; with nothing selected it
                // stays silent instead of interrupting the shell.
                "c" if modifiers.shift => {
                    self.copy_selection(cx);
                    return;
                }
                // Ctrl+C copies when there is a selection, like a console window;
                // otherwise it falls through and sends the interrupt character.
                "c" if self.selection.is_some() => {
                    self.copy_selection(cx);
                    return;
                }
                "insert" => {
                    self.copy_selection(cx);
                    return;
                }
                "v" => {
                    self.paste(cx);
                    return;
                }
                _ => {}
            }
        }
        if modifiers.shift
            && !modifiers.control
            && !modifiers.alt
            && !modifiers.platform
            && keystroke.key == "insert"
        {
            self.paste(cx);
            return;
        }

        let Some(terminal) = &mut self.terminal else {
            return;
        };
        let application_cursor = terminal.screen().application_cursor();
        let Some(bytes) = encode_key(keystroke, event.prefer_character_input, application_cursor)
        else {
            return;
        };
        let was_scrolled = terminal.screen().scrollback() != 0;
        if was_scrolled {
            terminal.scroll_to_bottom();
        }
        terminal.write(&bytes);
        let had_selection = self.selection.take().is_some();
        self.cursor_blink_phase = true;
        if was_scrolled || had_selection {
            cx.notify();
        }
    }

    fn on_scroll(&mut self, event: &ScrollEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(terminal) = &mut self.terminal else {
            return;
        };
        let lines = match event.delta {
            ScrollDelta::Lines(delta) => delta.y,
            ScrollDelta::Pixels(delta) => delta.y.as_f32() / self.geometry.line_height.as_f32(),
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
        self.selection = None;
        self.drag_anchor = None;
        cx.notify();
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_handle.focus(window, cx);
        let Some(cell) = self.cell_at(event.position) else {
            return;
        };
        self.drag_anchor = Some(cell);
        if self.selection.take().is_some() {
            cx.notify();
        }
    }

    fn on_right_mouse_down(
        &mut self,
        _event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_handle.focus(window, cx);
        if self.selection.is_some() {
            self.copy_selection(cx);
        } else {
            self.paste(cx);
        }
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.pressed_button != Some(MouseButton::Left) {
            return;
        }
        let (Some(anchor), Some(cell)) = (self.drag_anchor, self.cell_at(event.position)) else {
            return;
        };
        let selection = Selection::between(anchor, cell);
        if selection != self.selection {
            self.selection = selection;
            cx.notify();
        }
    }

    fn on_mouse_up(
        &mut self,
        _event: &MouseUpEvent,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        self.drag_anchor = None;
    }

    /// The grid cell under a pointer position in window coordinates.
    fn cell_at(&self, position: Point<Pixels>) -> Option<(u16, u16)> {
        let terminal = self.terminal.as_ref()?;
        let (rows, cols) = terminal.screen().size();
        let (rows, cols) = (rows.get(), cols.get());
        let geometry = self.geometry;
        let col = (position.x - geometry.padding).as_f32() / geometry.cell_width.as_f32();
        let row = (position.y - TITLE_BAR_HEIGHT - geometry.padding).as_f32()
            / geometry.line_height.as_f32();
        let col = col.floor().clamp(0., f32::from(cols - 1)) as u16;
        let row = row.floor().clamp(0., f32::from(rows - 1)) as u16;
        Some((row, col))
    }

    /// Copies the selected text to the clipboard and clears the selection.
    /// Returns whether there was anything selected.
    fn copy_selection(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(selection) = self.selection.take() else {
            return false;
        };
        if let Some(terminal) = &self.terminal {
            let (start_row, start_col) = selection.start();
            let (end_row, end_col) = selection.end();
            let text = terminal
                .screen()
                .contents_between(start_row, start_col, end_row, end_col);
            if !text.is_empty() {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
            }
        }
        cx.notify();
        true
    }

    fn paste(&mut self, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            return;
        };
        let Some(terminal) = &mut self.terminal else {
            return;
        };
        let was_scrolled = terminal.screen().scrollback() != 0;
        if was_scrolled {
            terminal.scroll_to_bottom();
        }
        terminal.paste(&text);
        let had_selection = self.selection.take().is_some();
        if was_scrolled || had_selection {
            cx.notify();
        }
    }

    /// Forward shell output from the PTY reader thread to the terminal model.
    fn pump_output(terminal: &Terminal, window: &mut Window, cx: &mut Context<Self>) {
        let output = terminal.output().clone();
        cx.spawn_in(window, async move |this, cx| {
            let mut batch = Vec::new();
            while let Ok(first) = output.recv().await {
                batch.clear();
                batch.extend_from_slice(&first);
                while let Ok(more) = output.try_recv() {
                    batch.extend_from_slice(&more);
                }
                let updated =
                    this.update_in(cx, |workspace, _window, cx| workspace.on_output(&batch, cx));
                if updated.is_err() {
                    return;
                }
            }
        })
        .detach();
        Self::watch_shell_exit(terminal, window, cx);
    }

    /// Closes the window when the shell exits, after letting any output it
    /// produced just before exiting arrive and render.
    fn watch_shell_exit(terminal: &Terminal, window: &mut Window, cx: &mut Context<Self>) {
        let exit = terminal.exit().clone();
        cx.spawn_in(window, async move |this, cx| {
            if exit.recv().await.is_err() {
                return;
            }
            cx.background_executor()
                .timer(Duration::from_millis(150))
                .await;
            let _ = this.update_in(cx, |_, window, _| window.remove_window());
        })
        .detach();
    }

    fn on_output(&mut self, bytes: &[u8], cx: &mut Context<Self>) {
        if let Some(terminal) = &mut self.terminal {
            terminal.process_output(bytes);
            self.cursor_blink_phase = true;
            cx.notify();
        }
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = cx.global::<AppSettings>().clone();
        let palette = TerminalPalette::for_settings(settings.color_scheme, cx.theme().mode);
        let content = if self.terminal.is_some() {
            let font_family = settings
                .font_family
                .as_deref()
                .map_or_else(|| self.preferred_font_family.clone(), SharedString::from);
            let metrics = GridMetrics::new(
                font_family,
                px(settings.font_size as f32),
                settings.line_height as f32,
                window,
            );
            self.sync_terminal_size(window, &metrics);
            self.render_terminal(&palette, &metrics, &settings, window, cx)
                .into_any_element()
        } else {
            let area = div().flex_1().min_h_0().w_full();
            match &self.startup_error {
                Some(error) => area
                    .p_4()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(t!("shell.start_failed", error = error.as_ref()).to_string())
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
        let settings_label = SharedString::from(t!("settings.tooltip").to_string());
        TitleBar::new()
            .child(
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
            .child(
                // The title bar's drag area lets Windows treat presses as caption
                // presses, which starts a window move and swallows the click.
                // Occluding the button makes the OS hit-test fall through to the
                // client area so its clicks reach the button.
                div().occlude().child(
                    Button::new("open-settings")
                        .ghost()
                        .small()
                        .icon(IconName::Settings)
                        .tooltip(settings_label.clone())
                        .accessibility_label(settings_label)
                        .on_click(cx.listener(Self::open_settings)),
                ),
            )
    }

    /// Opens the settings window, or brings the existing one to the front.
    fn open_settings(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(handle) = self.settings_window {
            if handle
                .update(cx, |_, window, _| window.activate_window())
                .is_ok()
            {
                return;
            }
            self.settings_window = None;
        }
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::centered(None, size(px(820.), px(600.)), cx)),
            window_min_size: Some(size(px(600.), px(420.))),
            ..TitleBar::window_options()
        };
        let task = gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| SettingsWindow::new(window, cx))
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok((handle, _)) = task.await {
                let _ = this.update_in(cx, |workspace, _window, _cx| {
                    workspace.settings_window = Some(handle);
                });
            }
        })
        .detach();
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
        self.geometry = metrics.geometry();
        if let Some(terminal) = &mut self.terminal
            && terminal.resize(cols, rows)
        {
            self.selection = None;
            self.drag_anchor = None;
        }
    }

    fn render_terminal(
        &self,
        palette: &TerminalPalette,
        metrics: &GridMetrics,
        settings: &AppSettings,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let Some(terminal) = &self.terminal else {
            return div();
        };
        let cursor_shape = match settings.cursor_style {
            CursorStyleSetting::Block => CursorShape::Block,
            CursorStyleSetting::Underline => CursorShape::Underline,
            CursorStyleSetting::Bar => CursorShape::Bar,
        };
        let cursor_visible = window.is_window_active()
            && self.focus_handle.is_focused(window)
            && (!settings.cursor_blink || self.cursor_blink_phase);
        let frame = TerminalFrame::capture(
            terminal.screen(),
            palette,
            metrics,
            cursor_visible,
            cursor_shape,
            self.selection,
        );

        div()
            .size_full()
            .relative()
            .track_focus(&self.focus_handle)
            .key_context("Terminal")
            .on_key_down(cx.listener(Self::on_key_down))
            .on_scroll(cx.listener(Self::on_scroll))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::on_right_mouse_down))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .child(
                canvas(
                    |bounds, _window, _cx| bounds,
                    move |bounds, _state, window, cx| frame.paint(bounds, window, cx),
                )
                .size_full(),
            )
    }
}
