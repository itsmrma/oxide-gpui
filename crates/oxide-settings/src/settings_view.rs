use std::sync::Arc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::{
    App, Context, ElementId, EventEmitter, FocusHandle, Focusable, InteractiveElement as _,
    IntoElement, KeyDownEvent, ParentElement as _, Render, StatefulInteractiveElement as _,
    Styled as _, Subscription, Window, div, px,
};
use oxide_core::Core;
use oxide_theme::{OxideIcon, OxideTokens};

use crate::SettingsEvent;
use crate::appearance_section::AppearanceSectionState;
use crate::code_section::CodeSectionState;
use crate::github_section::GithubSectionState;
use crate::session_section::SessionSectionState;
use crate::shortcuts_section::ShortcutsSectionState;
use crate::terminal_section::TerminalSectionState;
use crate::updates::NativeUpdater;
use crate::updates_section::UpdatesSectionState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsSectionId {
    Appearance,
    Terminal,
    Code,
    Session,
    Shortcuts,
    GitHub,
    Updates,
}

impl SettingsSectionId {
    pub const ALL: [Self; 7] = [
        Self::Appearance,
        Self::Terminal,
        Self::Code,
        Self::Session,
        Self::Shortcuts,
        Self::GitHub,
        Self::Updates,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Appearance => "Appearance",
            Self::Terminal => "Terminal",
            Self::Code => "Code",
            Self::Session => "Session",
            Self::Shortcuts => "Shortcuts",
            Self::GitHub => "GitHub",
            Self::Updates => "Updates",
        }
    }

    pub fn description(self) -> Option<&'static str> {
        match self {
            Self::Appearance => Some("Changes apply right away."),
            Self::Terminal => {
                Some("Applies to newly opened Terminals; running Terminals stay unaffected.")
            }
            Self::Code => Some("Editor options apply immediately to every open Code workspace."),
            Self::Session => None,
            Self::Shortcuts => Some(
                "Click a shortcut and press a new key combination. Bare Ctrl+letter keys stay reserved for the Terminal unless explicitly bound here.",
            ),
            Self::GitHub => Some("Issues and Pull request work through Git and the GitHub CLI."),
            Self::Updates => Some(
                "Oxide checks at launch and every few hours. A check that fails stays silent outside this page.",
            ),
        }
    }
}

pub struct SettingsView {
    active_section: SettingsSectionId,
    pub(crate) focus_handle: FocusHandle,
    pub(crate) appearance: AppearanceSectionState,
    pub(crate) terminal: TerminalSectionState,
    pub(crate) code: CodeSectionState,
    pub(crate) session: SessionSectionState,
    pub(crate) shortcuts: ShortcutsSectionState,
    pub(crate) github: GithubSectionState,
    pub(crate) updates: UpdatesSectionState,
    _subscriptions: Vec<Subscription>,
}

impl SettingsView {
    pub fn new(
        core: Arc<Core>,
        updater: Arc<NativeUpdater>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut subscriptions = Vec::new();
        let appearance =
            AppearanceSectionState::new(Arc::clone(&core), window, cx, &mut subscriptions);
        let terminal = TerminalSectionState::new(Arc::clone(&core), window, cx, &mut subscriptions);
        let code = CodeSectionState::new(Arc::clone(&core), window, cx, &mut subscriptions);
        let session = SessionSectionState::new(Arc::clone(&core));
        let shortcuts =
            ShortcutsSectionState::new(Arc::clone(&core), window, cx, &mut subscriptions);
        let github = GithubSectionState::new(Arc::clone(&core), cx);
        let updates = UpdatesSectionState::new(core, updater, cx);

        Self {
            active_section: SettingsSectionId::Appearance,
            focus_handle: cx.focus_handle(),
            appearance,
            terminal,
            code,
            session,
            shortcuts,
            github,
            updates,
            _subscriptions: subscriptions,
        }
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if self.active_section == SettingsSectionId::Shortcuts
            && self.shortcuts.is_recording()
            && self.shortcuts.handle_recording_key_down(event, cx)
        {
            cx.stop_propagation();
            return;
        }

        let current_ix = SettingsSectionId::ALL
            .iter()
            .position(|&s| s == self.active_section)
            .unwrap_or(0);
        let total = SettingsSectionId::ALL.len();

        let next = match event.keystroke.key.as_str() {
            "escape" => {
                cx.emit(SettingsEvent::Close);
                return;
            }
            "down" | "right" => Some((current_ix + 1) % total),
            "up" | "left" => Some((current_ix + total - 1) % total),
            "home" => Some(0),
            "end" => Some(total - 1),
            _ => None,
        };

        if let Some(ix) = next {
            self.active_section = SettingsSectionId::ALL[ix];
            cx.notify();
        }
    }
}

impl Focusable for SettingsView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EventEmitter<SettingsEvent> for SettingsView {}

impl Render for SettingsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body_section = match self.active_section {
            SettingsSectionId::Appearance => self.appearance.render(cx).into_any_element(),
            SettingsSectionId::Terminal => self.terminal.render(cx).into_any_element(),
            SettingsSectionId::Code => self.code.render(cx).into_any_element(),
            SettingsSectionId::Session => self.session.render(cx).into_any_element(),
            SettingsSectionId::Shortcuts => self.shortcuts.render(cx).into_any_element(),
            SettingsSectionId::GitHub => self.github.render(cx).into_any_element(),
            SettingsSectionId::Updates => self.updates.render(cx).into_any_element(),
        };

        let tokens = OxideTokens::global(cx);

        let header = h_flex()
            .w_full()
            .px_6()
            .py_4()
            .border_b_1()
            .border_color(tokens.border)
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_lg()
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .text_color(tokens.fg_bright)
                    .child("Settings"),
            )
            .child(
                Button::new("settings-close")
                    .ghost()
                    .small()
                    .icon(OxideIcon::Close.lucide())
                    .on_click(cx.listener(|_, _, _, cx| {
                        cx.emit(SettingsEvent::Close);
                    })),
            );

        let mut nav = v_flex().w(px(196.0)).flex_shrink_0().gap_1().p_3();
        for section in SettingsSectionId::ALL {
            let active = section == self.active_section;
            nav = nav.child(
                div()
                    .id(ElementId::from(format!("settings-nav-{}", section.label())))
                    .px_3()
                    .py_1p5()
                    .rounded(px(6.0))
                    .cursor_pointer()
                    .text_sm()
                    .font_weight(if active {
                        gpui_kit::FontWeight::MEDIUM
                    } else {
                        gpui_kit::FontWeight::NORMAL
                    })
                    .bg(if active {
                        tokens.elevated
                    } else {
                        tokens.bg.opacity(0.0)
                    })
                    .text_color(if active {
                        tokens.fg_bright
                    } else {
                        tokens.fg_muted
                    })
                    .hover(|s| s.bg(tokens.surface).text_color(tokens.fg))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.active_section = section;
                        cx.notify();
                    }))
                    .child(section.label()),
            );
        }

        let mut content = v_flex()
            .flex_1()
            .min_w_0()
            .p_6()
            .gap_3()
            .overflow_y_scrollbar();

        content = content.child(
            div()
                .text_base()
                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                .text_color(tokens.fg_bright)
                .child(self.active_section.label()),
        );
        if let Some(desc) = self.active_section.description() {
            content = content.child(div().text_xs().text_color(tokens.fg_muted).child(desc));
        }

        content = content.child(body_section);

        v_flex()
            .id("settings-view-root")
            .size_full()
            .bg(tokens.bg)
            .text_color(tokens.fg)
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .child(header)
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .max_w(px(920.0))
                    .mx_auto()
                    .child(nav)
                    .child(content),
            )
    }
}
