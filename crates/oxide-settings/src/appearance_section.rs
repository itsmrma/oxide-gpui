use std::sync::Arc;

use gpui_kit::component::button::Button;
use gpui_kit::component::select::{SearchableVec, Select, SelectEvent, SelectState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::{
    App, AppContext as _, Context, ElementId, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _, Subscription,
    Window, div, px,
};
use oxide_core::{Core, system_fonts};
use oxide_theme::{
    AppStore, AppearanceSettings, FontRole, FontSpec, OxideMode, OxideTokens, apply_oxide_theme,
    storage_keys,
};

use crate::SettingsEvent;
use crate::settings_view::SettingsView;
use crate::ui_helpers::{SelectOption, build_select_state, setting_card, setting_row};

const SIZES: [u16; 13] = [10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22];
const WEIGHTS: [(u16, &str); 4] = [
    (400, "Regular"),
    (500, "Medium"),
    (600, "Semibold"),
    (700, "Bold"),
];

struct RoleMeta {
    role: FontRole,
    key: &'static str,
    label: &'static str,
    sample: &'static str,
    recommended: &'static [(&'static str, &'static str)],
}

const ROLES: [RoleMeta; 4] = [
    RoleMeta {
        role: FontRole::Ui,
        key: "ui",
        label: "Interface",
        sample: "Projects, tabs and buttons",
        recommended: &[("Inter", "Inter"), ("System", "System")],
    },
    RoleMeta {
        role: FontRole::Code,
        key: "code",
        label: "Code editor",
        sample: "const answer = 42;",
        recommended: &[
            ("JetBrains Mono", "JetBrains Mono"),
            ("System monospace", "System monospace"),
        ],
    },
    RoleMeta {
        role: FontRole::Terminal,
        key: "terminal",
        label: "Terminal",
        sample: "~/project $ git status",
        recommended: &[
            ("JetBrains Mono", "JetBrains Mono"),
            ("System monospace", "System monospace"),
        ],
    },
    RoleMeta {
        role: FontRole::Surfaces,
        key: "surfaces",
        label: "Issues & Pull requests",
        sample: "Reviewing #544 · ready for merge",
        recommended: &[("Inter", "Inter"), ("System", "System")],
    },
];

struct RoleControls {
    family: Entity<SelectState<SearchableVec<SelectOption<String>>>>,
    weight: Entity<SelectState<SearchableVec<SelectOption<u16>>>>,
    size: Entity<SelectState<SearchableVec<SelectOption<u16>>>>,
}

pub struct AppearanceSectionState {
    core: Arc<Core>,
    settings: AppearanceSettings,
    system_font_list: Vec<String>,
    fonts_loading: bool,
    fonts_error: Option<String>,
    roles: Vec<RoleControls>,
}

impl AppearanceSectionState {
    pub fn new(
        core: Arc<Core>,
        window: &mut Window,
        cx: &mut Context<SettingsView>,
        subscriptions: &mut Vec<Subscription>,
    ) -> Self {
        let settings = AppStore::get_json::<AppearanceSettings>(&core, storage_keys::APPEARANCE)
            .map(AppearanceSettings::normalized)
            .unwrap_or_default();

        let mut roles = Vec::with_capacity(ROLES.len());
        for meta in &ROLES {
            let spec = role_spec(&settings, meta.role).clone();
            let family_opts =
                family_options_for(meta, &spec.family, settings.show_system_fonts, &[]);
            let family = build_select_state(family_opts, &spec.family.to_string(), window, cx);
            let weight_opts: Vec<_> = WEIGHTS
                .iter()
                .map(|(w, name)| SelectOption::new(*w, *name))
                .collect();
            let weight = build_select_state(weight_opts, &spec.weight, window, cx);
            let size_opts: Vec<_> = SIZES
                .iter()
                .map(|s| SelectOption::new(*s, format!("{s} px")))
                .collect();
            let size = build_select_state(size_opts, &spec.size, window, cx);

            let role_kind = meta.role;
            subscriptions.push(cx.subscribe_in(
                &family,
                window,
                move |view,
                      _,
                      event: &SelectEvent<SearchableVec<SelectOption<String>>>,
                      window,
                      cx| {
                    if let SelectEvent::Confirm(Some(val)) = event {
                        let val = val.clone();
                        view.appearance
                            .update_role_family(role_kind, &val, window, cx);
                    }
                },
            ));
            subscriptions.push(cx.subscribe_in(
                &weight,
                window,
                move |view,
                      _,
                      event: &SelectEvent<SearchableVec<SelectOption<u16>>>,
                      window,
                      cx| {
                    if let SelectEvent::Confirm(Some(val)) = event {
                        view.appearance
                            .update_role_weight(role_kind, *val, window, cx);
                    }
                },
            ));
            subscriptions.push(cx.subscribe_in(
                &size,
                window,
                move |view,
                      _,
                      event: &SelectEvent<SearchableVec<SelectOption<u16>>>,
                      window,
                      cx| {
                    if let SelectEvent::Confirm(Some(val)) = event {
                        view.appearance
                            .update_role_size(role_kind, *val, window, cx);
                    }
                },
            ));

            roles.push(RoleControls {
                family,
                weight,
                size,
            });
        }

        let mut this = Self {
            core,
            settings,
            system_font_list: Vec::new(),
            fonts_loading: false,
            fonts_error: None,
            roles,
        };
        if this.settings.show_system_fonts {
            this.load_system_fonts(window, cx);
        }
        this
    }

    fn apply_and_save(&mut self, next: AppearanceSettings, cx: &mut Context<SettingsView>) {
        self.settings = next.normalized();
        apply_oxide_theme(&self.settings, cx);
        let core = Arc::clone(&self.core);
        let snapshot = self.settings.clone();
        cx.background_executor()
            .spawn(async move {
                AppStore::set_json(&core, storage_keys::APPEARANCE, &snapshot);
            })
            .detach();
        cx.emit(SettingsEvent::AppearanceUpdated(self.settings.clone()));
        cx.notify();
    }

    fn set_mode(&mut self, mode: OxideMode, cx: &mut Context<SettingsView>) {
        let mut next = self.settings.clone();
        next.mode = mode;
        self.apply_and_save(next, cx);
    }

    fn update_role_family(
        &mut self,
        role: FontRole,
        family: &str,
        _window: &mut Window,
        cx: &mut Context<SettingsView>,
    ) {
        let mut next = self.settings.clone();
        let spec = role_spec_mut(&mut next, role);
        spec.family = SharedString::from(family.to_string());
        self.apply_and_save(next, cx);
    }

    fn update_role_weight(
        &mut self,
        role: FontRole,
        weight: u16,
        _window: &mut Window,
        cx: &mut Context<SettingsView>,
    ) {
        let mut next = self.settings.clone();
        let spec = role_spec_mut(&mut next, role);
        spec.weight = weight;
        self.apply_and_save(next, cx);
    }

    fn update_role_size(
        &mut self,
        role: FontRole,
        size: u16,
        _window: &mut Window,
        cx: &mut Context<SettingsView>,
    ) {
        let mut next = self.settings.clone();
        let spec = role_spec_mut(&mut next, role);
        spec.size = size;
        self.apply_and_save(next, cx);
    }

    fn toggle_system_fonts(
        &mut self,
        show: bool,
        window: &mut Window,
        cx: &mut Context<SettingsView>,
    ) {
        let mut next = self.settings.clone();
        next.show_system_fonts = show;
        self.apply_and_save(next, cx);
        if show && self.system_font_list.is_empty() && !self.fonts_loading {
            self.load_system_fonts(window, cx);
        } else {
            self.refresh_family_selects(window, cx);
        }
    }

    fn load_system_fonts(&mut self, window: &mut Window, cx: &mut Context<SettingsView>) {
        self.fonts_loading = true;
        self.fonts_error = None;
        cx.notify();

        let win_handle = window.window_handle();
        cx.spawn(async move |weak, cx| {
            let fonts = cx
                .background_executor()
                .spawn(async move { system_fonts() })
                .await;
            if cx
                .update_window(win_handle, |_, window, cx| {
                    if weak
                        .update(cx, |view, cx| {
                            view.appearance.fonts_loading = false;
                            if fonts.is_empty() {
                                view.appearance.fonts_error =
                                    Some("No additional system fonts were found.".to_string());
                            } else {
                                view.appearance.system_font_list = fonts;
                            }
                            view.appearance.refresh_family_selects(window, cx);
                            cx.notify();
                        })
                        .is_err()
                    {}
                })
                .is_err()
            {}
        })
        .detach();
    }

    fn refresh_family_selects(&mut self, window: &mut Window, cx: &mut Context<SettingsView>) {
        for (idx, meta) in ROLES.iter().enumerate() {
            if let Some(ctrl) = self.roles.get(idx) {
                let current = role_spec(&self.settings, meta.role).family.clone();
                let opts = family_options_for(
                    meta,
                    &current,
                    self.settings.show_system_fonts,
                    &self.system_font_list,
                );
                let current_str = current.to_string();
                ctrl.family.update(cx, |state, cx| {
                    state.set_items(SearchableVec::new(opts), window, cx);
                    state.set_selected_value(&current_str, window, cx);
                });
            }
        }
    }

    fn restore_defaults(&mut self, window: &mut Window, cx: &mut Context<SettingsView>) {
        let defaults = AppearanceSettings::default();
        self.apply_and_save(defaults.clone(), cx);
        for (idx, meta) in ROLES.iter().enumerate() {
            if let Some(ctrl) = self.roles.get(idx) {
                let spec = role_spec(&defaults, meta.role).clone();
                let fam = spec.family.to_string();
                ctrl.family
                    .update(cx, |s, cx| s.set_selected_value(&fam, window, cx));
                ctrl.weight
                    .update(cx, |s, cx| s.set_selected_value(&spec.weight, window, cx));
                ctrl.size
                    .update(cx, |s, cx| s.set_selected_value(&spec.size, window, cx));
            }
        }
    }

    pub fn render(&self, cx: &mut Context<SettingsView>) -> impl IntoElement {
        let tokens = OxideTokens::global(cx);
        let is_default = self.settings == AppearanceSettings::default();

        let mut card = setting_card(cx);

        // Theme swatches
        let dark_selected = self.settings.mode == OxideMode::Dark;
        let light_selected = self.settings.mode == OxideMode::Light;
        let dark_preview = OxideTokens::from_appearance(&AppearanceSettings {
            mode: OxideMode::Dark,
            ..Default::default()
        });
        let light_preview = OxideTokens::from_appearance(&AppearanceSettings {
            mode: OxideMode::Light,
            ..Default::default()
        });

        card = card.child(
            v_flex()
                .w_full()
                .px_4()
                .py_3()
                .gap_2()
                .child(
                    div()
                        .text_sm()
                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                        .text_color(tokens.fg)
                        .child("Theme"),
                )
                .child(
                    h_flex()
                        .gap_3()
                        .child(theme_swatch(
                            "theme-dark",
                            "Titanium Dark",
                            &dark_preview,
                            dark_selected,
                            cx.listener(|view, _, _, cx| {
                                view.appearance.set_mode(OxideMode::Dark, cx);
                            }),
                            tokens,
                        ))
                        .child(theme_swatch(
                            "theme-light",
                            "Titanium Light",
                            &light_preview,
                            light_selected,
                            cx.listener(|view, _, _, cx| {
                                view.appearance.set_mode(OxideMode::Light, cx);
                            }),
                            tokens,
                        )),
                ),
        );

        // Show all system fonts switch
        let show_fonts = self.settings.show_system_fonts;
        let mut fonts_controls = h_flex().gap_2().items_center();
        if self.fonts_loading {
            fonts_controls = fonts_controls.child(
                div()
                    .text_xs()
                    .text_color(tokens.fg_muted)
                    .child("Loading fonts…"),
            );
        }
        if show_fonts && let Some(err) = &self.fonts_error {
            fonts_controls = fonts_controls
                .child(div().text_xs().text_color(tokens.error).child(err.clone()))
                .child(
                    Button::new("retry-system-fonts")
                        .outline()
                        .xsmall()
                        .label("Retry")
                        .on_click(cx.listener(|view, _, window, cx| {
                            view.appearance.load_system_fonts(window, cx);
                        })),
                );
        }
        fonts_controls = fonts_controls.child(
            Switch::new("show-all-system-fonts")
                .checked(show_fonts)
                .accessibility_label("Show all system fonts")
                .on_change(cx.listener(|view, checked: &bool, window, cx| {
                    view.appearance.toggle_system_fonts(*checked, window, cx);
                })),
        );

        card = card.child(setting_row(
            "Show all system fonts",
            Some(SharedString::from(
                "Reveal every font installed on your system alongside Oxide's recommended fonts.",
            )),
            fonts_controls,
            true,
            cx,
        ));

        // 4 Font role rows
        for (idx, meta) in ROLES.iter().enumerate() {
            if let Some(ctrl) = self.roles.get(idx) {
                let spec = role_spec(&self.settings, meta.role);
                let preview = div()
                    .text_color(tokens.fg_muted)
                    .font_family(spec.family.clone())
                    .text_size(px(spec.size as f32))
                    .font_weight(weight_to_gpui(spec.weight))
                    .child(meta.sample);

                let left = v_flex()
                    .gap_1()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(gpui_kit::FontWeight::MEDIUM)
                            .text_color(tokens.fg)
                            .child(meta.label),
                    )
                    .child(preview);

                let controls = h_flex()
                    .gap_2()
                    .items_center()
                    .flex_shrink_0()
                    .child(div().w(px(160.0)).child(Select::new(&ctrl.family).small()))
                    .child(div().w(px(110.0)).child(Select::new(&ctrl.weight).small()))
                    .child(div().w(px(84.0)).child(Select::new(&ctrl.size).small()));

                card = card.child(
                    h_flex()
                        .id(ElementId::from(format!("font-role-{}", meta.key)))
                        .w_full()
                        .px_4()
                        .py_3()
                        .gap_4()
                        .items_center()
                        .justify_between()
                        .border_t_1()
                        .border_color(tokens.border)
                        .child(left)
                        .child(controls),
                );
            }
        }

        // Restore defaults footer
        card = card.child(
            h_flex()
                .w_full()
                .px_4()
                .py_3()
                .border_t_1()
                .border_color(tokens.border)
                .justify_end()
                .child(
                    Button::new("appearance-restore-defaults")
                        .outline()
                        .small()
                        .disabled(is_default)
                        .label("Restore defaults")
                        .on_click(cx.listener(|view, _, window, cx| {
                            view.appearance.restore_defaults(window, cx);
                        })),
                ),
        );

        card
    }
}

fn theme_swatch(
    id: &'static str,
    label: &'static str,
    preview: &OxideTokens,
    selected: bool,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static,
    tokens: &OxideTokens,
) -> impl IntoElement {
    let border_color = if selected {
        tokens.accent
    } else {
        tokens.border
    };

    v_flex()
        .id(id)
        .w(px(156.0))
        .p_2()
        .gap_2()
        .rounded(px(8.0))
        .border_1()
        .border_color(border_color)
        .bg(if selected {
            tokens.accent.opacity(0.1)
        } else {
            tokens.elevated
        })
        .cursor_pointer()
        .on_click(on_click)
        .child(
            h_flex()
                .h(px(44.0))
                .w_full()
                .rounded(px(6.0))
                .border_1()
                .border_color(preview.border)
                .bg(preview.bg)
                .overflow_hidden()
                .child(
                    div()
                        .w(px(34.0))
                        .h_full()
                        .bg(preview.surface)
                        .border_r_1()
                        .border_color(preview.border),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .p_1p5()
                        .gap_1()
                        .child(div().h(px(6.0)).w_3_4().rounded(px(2.0)).bg(preview.fg))
                        .child(div().h(px(6.0)).w_1_2().rounded(px(2.0)).bg(preview.accent)),
                ),
        )
        .child(
            div()
                .text_xs()
                .font_weight(if selected {
                    gpui_kit::FontWeight::SEMIBOLD
                } else {
                    gpui_kit::FontWeight::MEDIUM
                })
                .text_color(tokens.fg)
                .child(label),
        )
}

fn role_spec(settings: &AppearanceSettings, role: FontRole) -> &FontSpec {
    match role {
        FontRole::Ui => &settings.ui,
        FontRole::Code => &settings.code,
        FontRole::Terminal => &settings.terminal,
        FontRole::Surfaces => settings.effective_surfaces(),
    }
}

fn role_spec_mut(settings: &mut AppearanceSettings, role: FontRole) -> &mut FontSpec {
    match role {
        FontRole::Ui => &mut settings.ui,
        FontRole::Code => &mut settings.code,
        FontRole::Terminal => &mut settings.terminal,
        FontRole::Surfaces => {
            if settings.surfaces.is_none() {
                settings.surfaces = Some(settings.ui.clone());
            }
            settings.surfaces.get_or_insert_with(|| settings.ui.clone())
        }
    }
}

fn family_options_for(
    meta: &RoleMeta,
    current: &SharedString,
    show_system_fonts: bool,
    system_font_list: &[String],
) -> Vec<SelectOption<String>> {
    let mut opts: Vec<SelectOption<String>> = meta
        .recommended
        .iter()
        .map(|(label, val)| SelectOption::new((*val).to_string(), *label))
        .collect();

    let cur = current.as_ref();
    if !opts.iter().any(|o| o.value == cur)
        && (!show_system_fonts || !system_font_list.iter().any(|name| name == cur))
    {
        opts.push(SelectOption::new(cur.to_string(), current.clone()));
    }

    if show_system_fonts {
        for name in system_font_list {
            if !opts.iter().any(|o| o.value == *name) {
                opts.push(SelectOption::new(name.clone(), name.clone()));
            }
        }
    }

    opts
}

fn weight_to_gpui(weight: u16) -> gpui_kit::FontWeight {
    match weight {
        500 => gpui_kit::FontWeight::MEDIUM,
        600 => gpui_kit::FontWeight::SEMIBOLD,
        700 => gpui_kit::FontWeight::BOLD,
        _ => gpui_kit::FontWeight::NORMAL,
    }
}
