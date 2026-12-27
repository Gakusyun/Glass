use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, IndexPath, Sizable as _, Theme, TitleBar,
    combobox::{Combobox, ComboboxEvent, ComboboxState},
    h_flex,
    searchable_list::SearchableVec,
    setting::{NumberFieldOptions, SettingField, SettingGroup, SettingItem, SettingPage, Settings},
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AppContext as _, Axis, Context, Entity, FontWeight, IntoElement, ParentElement as _, Render,
    SharedString, Styled as _, Subscription, Window, div, rems,
};
use rust_i18n::t;

use crate::settings::{
    AppSettings, ColorSchemeSetting, CursorStyleSetting, DEFAULT_FONT_SIZE, DEFAULT_LINE_HEIGHT,
    FONT_SIZE_RANGE, LINE_HEIGHT_RANGE, LanguageSetting, ShellKind, ordered_font_families,
    update_settings,
};

type FontPicker = ComboboxState<SearchableVec<SharedString>>;

/// The separate settings window.
pub struct SettingsWindow {
    /// The font family the terminal uses when no explicit font is selected.
    preferred_font_family: SharedString,
    font_picker: Entity<FontPicker>,
    wsl_distros: Vec<String>,
    _subscriptions: Vec<Subscription>,
}

impl SettingsWindow {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let text_system = cx.text_system();
        let available = text_system.all_font_names();
        let preferred_font_family = crate::terminal::preferred_font_family(text_system);
        let settings = cx.global::<AppSettings>().clone();
        let current = resolved_font(&settings, &preferred_font_family);
        let choices = ordered_font_families(&available, &preferred_font_family);
        let selected = choices
            .iter()
            .position(|family| family.eq_ignore_ascii_case(&current))
            .map(IndexPath::new)
            .into_iter()
            .collect();

        let font_picker = cx.new(|cx| {
            FontPicker::new(SearchableVec::new(choices), selected, window, cx).searchable(true)
        });
        let font_subscription = cx.subscribe(
            &font_picker,
            |_, _, event: &ComboboxEvent<SearchableVec<SharedString>>, cx| {
                if let ComboboxEvent::Change(values) = event
                    && let Some(font) = values.first()
                {
                    update_settings(cx, |settings| {
                        settings.font_family = Some(font.to_string());
                    });
                }
            },
        );
        let appearance_subscription = window.observe_window_appearance(|window, cx| {
            Theme::sync_system_appearance(Some(window), cx)
        });

        Self {
            preferred_font_family,
            font_picker,
            wsl_distros: crate::shell::wsl_distros(),
            _subscriptions: vec![font_subscription, appearance_subscription],
        }
    }

    fn font_family_item(&self) -> SettingItem {
        let picker = self.font_picker.clone();
        let preferred = self.preferred_font_family.clone();
        let placeholder = SharedString::from(t!("settings.font.placeholder").to_string());
        let search_placeholder =
            SharedString::from(t!("settings.font.search_placeholder").to_string());
        let picker_for_reset = picker.clone();
        let preferred_for_reset = preferred.clone();

        SettingItem::new(
            t!("settings.font.family").to_string(),
            SettingField::render(move |options, _window, _cx| {
                let picker = picker.clone();
                div()
                    .when(options.layout() == Axis::Vertical, |this| this.w_full())
                    .when(options.layout() == Axis::Horizontal, |this| this.w_64())
                    .child(
                        Combobox::new(&picker)
                            .placeholder(placeholder.clone())
                            .search_placeholder(search_placeholder.clone())
                            .cleanable(false)
                            .menu_width(rems(24.))
                            .menu_max_h(rems(18.)),
                    )
                    .into_any_element()
            })
            .on_reset(
                {
                    let preferred = preferred.clone();
                    move |app| {
                        !resolved_font(app.global::<AppSettings>(), &preferred)
                            .eq_ignore_ascii_case(&preferred)
                    }
                },
                move |window, cx| {
                    update_settings(cx, |settings| settings.font_family = None);
                    picker_for_reset.update(cx, |state, cx| {
                        state.set_selected_values(
                            std::slice::from_ref(&preferred_for_reset),
                            window,
                            cx,
                        );
                    });
                },
            ),
        )
        .id("setting-font-family")
        .description(t!("settings.font.family_description").to_string())
    }

    fn font_size_item() -> SettingItem {
        SettingItem::new(
            t!("settings.font.size").to_string(),
            SettingField::number_input(
                NumberFieldOptions {
                    min: *FONT_SIZE_RANGE.start(),
                    max: *FONT_SIZE_RANGE.end(),
                    step: 1.0,
                },
                |app| app.global::<AppSettings>().font_size,
                |value, app| update_settings(app, |settings| settings.font_size = value),
            )
            .default_value(DEFAULT_FONT_SIZE),
        )
        .id("setting-font-size")
        .description(t!("settings.font.size_description").to_string())
    }

    fn line_height_item() -> SettingItem {
        SettingItem::new(
            t!("settings.font.line_height").to_string(),
            SettingField::number_input(
                NumberFieldOptions {
                    min: *LINE_HEIGHT_RANGE.start(),
                    max: *LINE_HEIGHT_RANGE.end(),
                    step: 0.05,
                },
                |app| app.global::<AppSettings>().line_height,
                |value, app| update_settings(app, |settings| settings.line_height = value),
            )
            .default_value(DEFAULT_LINE_HEIGHT),
        )
        .id("setting-line-height")
        .description(t!("settings.font.line_height_description").to_string())
    }

    fn cursor_shape_item() -> SettingItem {
        let options = vec![
            (
                SharedString::from(CursorStyleSetting::Block.tag()),
                SharedString::from(t!("settings.cursor.shape_block").to_string()),
            ),
            (
                SharedString::from(CursorStyleSetting::Underline.tag()),
                SharedString::from(t!("settings.cursor.shape_underline").to_string()),
            ),
            (
                SharedString::from(CursorStyleSetting::Bar.tag()),
                SharedString::from(t!("settings.cursor.shape_bar").to_string()),
            ),
        ];
        SettingItem::new(
            t!("settings.cursor.shape").to_string(),
            SettingField::dropdown(
                options,
                |app| SharedString::from(app.global::<AppSettings>().cursor_style.tag()),
                |value, app| {
                    if let Some(style) = CursorStyleSetting::from_tag(value.as_ref()) {
                        update_settings(app, |settings| settings.cursor_style = style);
                    }
                },
            )
            .default_value(SharedString::from(CursorStyleSetting::default().tag())),
        )
        .id("setting-cursor-shape")
    }

    fn cursor_blink_item() -> SettingItem {
        SettingItem::new(
            t!("settings.cursor.blink").to_string(),
            SettingField::switch(
                |app| app.global::<AppSettings>().cursor_blink,
                |value, app| update_settings(app, |settings| settings.cursor_blink = value),
            )
            .default_value(true),
        )
        .id("setting-cursor-blink")
    }

    fn color_scheme_item() -> SettingItem {
        let mut options = vec![(
            SharedString::from(ColorSchemeSetting::FollowSystem.tag()),
            SharedString::from(t!("settings.color_scheme_follow_system").to_string()),
        )];
        for (scheme, label) in [
            (ColorSchemeSetting::Campbell, "Campbell"),
            (ColorSchemeSetting::OneHalfLight, "One Half Light"),
            (ColorSchemeSetting::Dracula, "Dracula"),
            (ColorSchemeSetting::SolarizedDark, "Solarized Dark"),
            (ColorSchemeSetting::SolarizedLight, "Solarized Light"),
        ] {
            options.push((SharedString::from(scheme.tag()), SharedString::from(label)));
        }
        SettingItem::new(
            t!("settings.color_scheme").to_string(),
            SettingField::dropdown(
                options,
                |app| SharedString::from(app.global::<AppSettings>().color_scheme.tag()),
                |value, app| {
                    if let Some(scheme) = ColorSchemeSetting::from_tag(value.as_ref()) {
                        update_settings(app, |settings| settings.color_scheme = scheme);
                    }
                },
            )
            .default_value(SharedString::from(ColorSchemeSetting::default().tag())),
        )
        .id("setting-color-scheme")
    }

    fn language_item() -> SettingItem {
        let options = vec![
            (
                SharedString::from(LanguageSetting::FollowSystem.tag()),
                SharedString::from(t!("settings.language_follow_system").to_string()),
            ),
            (
                SharedString::from(LanguageSetting::English.tag()),
                SharedString::from("English"),
            ),
            (
                SharedString::from(LanguageSetting::Chinese.tag()),
                SharedString::from("中文"),
            ),
        ];
        SettingItem::new(
            t!("settings.language").to_string(),
            SettingField::dropdown(
                options,
                |app| SharedString::from(app.global::<AppSettings>().language.tag()),
                |value, app| {
                    if let Some(language) = LanguageSetting::from_tag(value.as_ref()) {
                        update_settings(app, |settings| settings.language = language);
                    }
                },
            )
            .default_value(SharedString::from(LanguageSetting::default().tag())),
        )
        .id("setting-language")
    }

    fn shell_kind_item() -> SettingItem {
        let options = ShellKind::ALL
            .iter()
            .map(|kind| {
                let label = match kind {
                    ShellKind::Auto => t!("settings.shell.kind_auto"),
                    ShellKind::Pwsh => t!("settings.shell.kind_pwsh"),
                    ShellKind::WindowsPowerShell => t!("settings.shell.kind_windows_powershell"),
                    ShellKind::GitBash => t!("settings.shell.kind_git_bash"),
                    ShellKind::Wsl => t!("settings.shell.kind_wsl"),
                    ShellKind::Custom => t!("settings.shell.kind_custom"),
                };
                (
                    SharedString::from(kind.tag()),
                    SharedString::from(label.to_string()),
                )
            })
            .collect();
        SettingItem::new(
            t!("settings.shell.kind").to_string(),
            SettingField::dropdown(
                options,
                |app| SharedString::from(app.global::<AppSettings>().shell.tag()),
                |value, app| {
                    if let Some(kind) = ShellKind::from_tag(value.as_ref()) {
                        update_settings(app, |settings| settings.shell = kind);
                    }
                },
            )
            .default_value(SharedString::from(ShellKind::default().tag())),
        )
        .id("setting-shell-kind")
        .description(t!("settings.shell.kind_description").to_string())
    }

    fn wsl_distro_item(&self) -> SettingItem {
        let mut options = vec![(
            SharedString::from(""),
            SharedString::from(t!("settings.shell.default_distro").to_string()),
        )];
        options.extend(self.wsl_distros.iter().map(|distro| {
            (
                SharedString::from(distro.clone()),
                SharedString::from(distro.clone()),
            )
        }));
        SettingItem::new(
            t!("settings.shell.wsl_distro").to_string(),
            SettingField::dropdown(
                options,
                |app| {
                    SharedString::from(
                        app.global::<AppSettings>()
                            .wsl_distro
                            .clone()
                            .unwrap_or_default(),
                    )
                },
                |value, app| {
                    let distro = (!value.is_empty()).then(|| value.to_string());
                    update_settings(app, |settings| settings.wsl_distro = distro);
                },
            )
            .default_value(SharedString::default()),
        )
        .id("setting-shell-wsl-distro")
    }

    fn custom_program_item() -> SettingItem {
        SettingItem::new(
            t!("settings.shell.custom_program").to_string(),
            SettingField::input(
                |app| {
                    SharedString::from(
                        app.global::<AppSettings>()
                            .custom_shell_program
                            .clone()
                            .unwrap_or_default(),
                    )
                },
                |value, app| {
                    let program = value.trim();
                    let program = (!program.is_empty()).then(|| program.to_owned());
                    update_settings(app, |settings| settings.custom_shell_program = program);
                },
            )
            .default_value(SharedString::default()),
        )
        .id("setting-shell-custom-program")
        .description(t!("settings.shell.custom_program_description").to_string())
    }

    fn custom_args_item() -> SettingItem {
        SettingItem::new(
            t!("settings.shell.custom_args").to_string(),
            SettingField::input(
                |app| SharedString::from(app.global::<AppSettings>().custom_shell_args.clone()),
                |value, app| {
                    update_settings(app, |settings| {
                        settings.custom_shell_args = value.to_string();
                    });
                },
            )
            .default_value(SharedString::default()),
        )
        .id("setting-shell-custom-args")
        .description(t!("settings.shell.custom_args_description").to_string())
    }

    fn shell_page(&self, cx: &Context<Self>) -> SettingPage {
        let kind = cx.global::<AppSettings>().shell;
        let mut items = vec![Self::shell_kind_item()];
        if kind == ShellKind::Wsl {
            items.push(self.wsl_distro_item());
        }
        if kind == ShellKind::Custom {
            items.push(Self::custom_program_item());
            items.push(Self::custom_args_item());
        }
        SettingPage::new(t!("settings.page.shell").to_string())
            .icon(IconName::Settings2)
            .group(
                SettingGroup::new()
                    .title(t!("settings.shell.group").to_string())
                    .description(t!("settings.shell.restart_hint").to_string())
                    .items(items),
            )
    }

    fn terminal_page(&self) -> SettingPage {
        SettingPage::new(t!("settings.page.terminal").to_string())
            .icon(IconName::SquareTerminal)
            .group(
                SettingGroup::new()
                    .title(t!("settings.group.font").to_string())
                    .items([
                        self.font_family_item(),
                        Self::font_size_item(),
                        Self::line_height_item(),
                    ]),
            )
            .group(
                SettingGroup::new()
                    .title(t!("settings.group.cursor").to_string())
                    .items([Self::cursor_shape_item(), Self::cursor_blink_item()]),
            )
            .group(
                SettingGroup::new()
                    .title(t!("settings.group.colors").to_string())
                    .item(Self::color_scheme_item()),
            )
    }

    fn general_page() -> SettingPage {
        SettingPage::new(t!("settings.page.general").to_string())
            .icon(IconName::Settings)
            .group(
                SettingGroup::new()
                    .title(t!("settings.group.interface").to_string())
                    .item(Self::language_item()),
            )
    }
}

impl Render for SettingsWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(
                TitleBar::new().child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .child(Icon::new(IconName::Settings).small())
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(SharedString::from(t!("settings.title").to_string())),
                        ),
                ),
            )
            .child(
                div().flex_1().min_h_0().w_full().child(
                    Settings::new("settings-window")
                        .searchable(false)
                        .page(self.terminal_page())
                        .page(self.shell_page(cx))
                        .page(Self::general_page()),
                ),
            )
    }
}

/// The font family the terminal will actually use for the given settings.
fn resolved_font(settings: &AppSettings, preferred: &str) -> String {
    settings
        .font_family
        .clone()
        .unwrap_or_else(|| preferred.to_owned())
}
