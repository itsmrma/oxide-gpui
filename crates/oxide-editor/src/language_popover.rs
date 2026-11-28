use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::{Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Anchor, App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use oxide_core::LanguageTool;
use oxide_theme::{OxideIcon, OxideTokens, PillVariant, StatusPill};

use crate::language::{SUPPORTED_LANGUAGES, language_display_name, lsp_language_for_highlighter};

/// Runtime state of a language server session.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum LspServerStatus {
    #[default]
    Stopped,
    Starting,
    Running,
    NotInstalled,
    Error(SharedString),
}

/// Callback for triggering a language action without arguments.
pub type NoticeAction = Rc<dyn Fn(&mut Window, &mut App)>;

/// Callback for language-scoped actions (install or restart).
pub type LanguageAction = Rc<dyn Fn(String, &mut Window, &mut App)>;

/// Callback for selecting a highlighter language mode.
pub type LanguageModeAction = Rc<dyn Fn(&'static str, &mut Window, &mut App)>;

/// Dismissible notice shown when editing a language whose server is not installed.
#[allow(clippy::too_many_arguments)]
pub fn render_language_support_notice(
    language_id: &str,
    tool: Option<&LanguageTool>,
    installing: bool,
    install_log: Option<&str>,
    on_install: NoticeAction,
    on_dismiss: NoticeAction,
    cx: &App,
) -> impl IntoElement {
    let tokens = OxideTokens::global(cx);
    let display = tool
        .map(|t| t.name.clone())
        .unwrap_or_else(|| language_display_name(language_id).to_string());

    v_flex()
        .w_full()
        .px_3()
        .py_2()
        .gap_1()
        .bg(tokens.surface)
        .border_b_1()
        .border_color(tokens.border)
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .min_w_0()
                        .flex_1()
                        .child(OxideIcon::Info.icon().small().text_color(tokens.accent_text))
                        .child(
                            div()
                                .text_xs()
                                .text_color(tokens.fg)
                                .truncate()
                                .child(if installing {
                                    format!("Installing {display}...")
                                } else {
                                    format!("{display} is not installed. Install it for diagnostics, hover, and completions.")
                                }),
                        ),
                )
                .child(
                    h_flex()
                        .gap_1p5()
                        .items_center()
                        .child(
                            Button::new(ElementId::Name(format!("install-lsp-{language_id}").into()))
                                .primary()
                                .xsmall()
                                .label(if installing { "Installing…" } else { "Install" })
                                .disabled(installing)
                                .on_click(move |_, window, cx| on_install(window, cx)),
                        )
                        .child(
                            Button::new(ElementId::Name(format!("dismiss-lsp-{language_id}").into()))
                                .ghost()
                                .xsmall()
                                .icon(OxideIcon::Close.lucide())
                                .on_click(move |_, window, cx| on_dismiss(window, cx)),
                        ),
                ),
        )
        .when_some(install_log.filter(|s| !s.is_empty()), |this, log| {
            this.child(
                div()
                    .w_full()
                    .px_2()
                    .py_1()
                    .rounded(px(4.0))
                    .bg(tokens.bg)
                    .border_1()
                    .border_color(tokens.border)
                    .text_xs()
                    .font_family(tokens.appearance.code.family.clone())
                    .text_color(tokens.fg_muted)
                    .truncate()
                    .child(log.to_string()),
            )
        })
}

/// Renders the Language / LSP status button in the status bar with its popover.
#[allow(clippy::too_many_arguments)]
pub fn render_language_popover(
    active_language: SharedString,
    lsp_status: LspServerStatus,
    tool: Option<LanguageTool>,
    installing: bool,
    install_log: Option<SharedString>,
    on_install: LanguageAction,
    on_restart: LanguageAction,
    on_select_language: LanguageModeAction,
    cx: &App,
) -> impl IntoElement {
    let tokens = OxideTokens::global(cx);
    let label = language_display_name(&active_language);
    let lsp_lang = lsp_language_for_highlighter(&active_language);

    let (status_text, status_variant) = match &lsp_status {
        LspServerStatus::Running => ("LSP Ready", PillVariant::Success),
        LspServerStatus::Starting => ("Starting…", PillVariant::Accent),
        LspServerStatus::NotInstalled => ("Not installed", PillVariant::Warning),
        LspServerStatus::Error(_) => ("Error", PillVariant::Danger),
        LspServerStatus::Stopped => ("Stopped", PillVariant::Neutral),
    };

    let trigger_label = if lsp_lang.is_some() {
        format!("{label} · {status_text}")
    } else {
        label.to_string()
    };

    let trigger = Button::new("status-language-btn")
        .ghost()
        .xsmall()
        .label(trigger_label);

    let fg = tokens.fg;
    let fg_muted = tokens.fg_muted;
    let border = tokens.border;
    let bg = tokens.bg;
    let elevated = tokens.elevated;
    let accent_text = tokens.accent_text;
    let code_font = tokens.appearance.code.family.clone();

    Popover::new("language-lsp-popover")
        .anchor(Anchor::BottomRight)
        .trigger(trigger)
        .content(move |_, _, cx| {
            let state_for_picker = cx.entity();
            v_flex()
                .w(px(280.0))
                .gap_2p5()
                .when_some(lsp_lang, |this, lsp_id| {
                    let lsp_id_install = lsp_id.to_string();
                    let lsp_id_restart = lsp_id.to_string();
                    let on_install = Rc::clone(&on_install);
                    let on_restart = Rc::clone(&on_restart);
                    let server_title = tool
                        .as_ref()
                        .map(|t| t.name.clone())
                        .unwrap_or_else(|| lsp_id.to_string());
                    let is_installed = tool.as_ref().is_some_and(|t| t.installed);

                    this.child(
                        v_flex()
                            .w_full()
                            .gap_1p5()
                            .pb_2()
                            .border_b_1()
                            .border_color(border)
                            .child(
                                h_flex()
                                    .w_full()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                            .text_color(fg)
                                            .child(server_title),
                                    )
                                    .child(StatusPill::new(status_text).variant(status_variant)),
                            )
                            .when_some(
                                match &lsp_status {
                                    LspServerStatus::Error(err) => Some(err.clone()),
                                    _ => None,
                                },
                                |col, err| {
                                    col.child(div().text_xs().text_color(fg_muted).child(err))
                                },
                            )
                            .when_some(install_log.clone(), |col, log| {
                                col.child(
                                    div()
                                        .w_full()
                                        .p_1p5()
                                        .rounded(px(4.0))
                                        .bg(bg)
                                        .text_xs()
                                        .font_family(code_font.clone())
                                        .text_color(fg_muted)
                                        .truncate()
                                        .child(log),
                                )
                            })
                            .child(
                                h_flex()
                                    .gap_2()
                                    .when(!is_installed, |row| {
                                        row.child(
                                            Button::new("popover-lsp-install")
                                                .primary()
                                                .xsmall()
                                                .label(if installing {
                                                    "Installing…"
                                                } else {
                                                    "Install Server"
                                                })
                                                .disabled(installing)
                                                .on_click(move |_, window, cx| {
                                                    on_install(lsp_id_install.clone(), window, cx);
                                                }),
                                        )
                                    })
                                    .when(is_installed, |row| {
                                        row.child(
                                            Button::new("popover-lsp-restart")
                                                .outline()
                                                .xsmall()
                                                .icon(OxideIcon::Refresh.lucide())
                                                .label("Restart Server")
                                                .on_click(move |_, window, cx| {
                                                    on_restart(lsp_id_restart.clone(), window, cx);
                                                }),
                                        )
                                    }),
                            ),
                    )
                })
                .child(
                    div()
                        .text_xs()
                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                        .text_color(fg_muted)
                        .child("Language Mode"),
                )
                .child(
                    v_flex()
                        .id("language-mode-list")
                        .w_full()
                        .max_h(px(220.0))
                        .overflow_y_scroll()
                        .gap_0p5()
                        .children(SUPPORTED_LANGUAGES.iter().map(|(id, name)| {
                            let selected = *id == active_language.as_ref();
                            let lang_id = *id;
                            let on_select = Rc::clone(&on_select_language);
                            let popover_state = state_for_picker.clone();
                            h_flex()
                                .id(ElementId::Name(format!("lang-mode-{id}").into()))
                                .w_full()
                                .px_2()
                                .py_1()
                                .rounded(px(4.0))
                                .items_center()
                                .justify_between()
                                .cursor_pointer()
                                .when(selected, |s| s.bg(elevated))
                                .hover(|s| s.bg(elevated))
                                .on_click(move |_, window, cx| {
                                    on_select(lang_id, window, cx);
                                    popover_state.update(cx, |s, cx| s.dismiss(window, cx));
                                })
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(if selected { accent_text } else { fg })
                                        .child(*name),
                                )
                                .when(selected, |row| {
                                    row.child(
                                        OxideIcon::Check.icon().xsmall().text_color(accent_text),
                                    )
                                })
                        })),
                )
        })
}
