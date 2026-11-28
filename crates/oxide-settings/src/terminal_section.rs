use std::sync::Arc;

use gpui_kit::component::Sizable as _;
use gpui_kit::component::select::{SearchableVec, Select, SelectEvent, SelectState};
use gpui_kit::component::switch::Switch;
use gpui_kit::{
    Context, Entity, IntoElement, ParentElement as _, SharedString, Styled as _, Subscription,
    Window, div, px,
};
use oxide_core::{AvailableShell, Core, ShellKind, TerminalSettings};
use oxide_theme::OxideTokens;

use crate::settings_view::SettingsView;
use crate::ui_helpers::{SelectOption, build_select_state, setting_card, setting_row};

pub struct TerminalSectionState {
    core: Arc<Core>,
    settings: TerminalSettings,
    shell_select: Entity<SelectState<SearchableVec<SelectOption<ShellKind>>>>,
    error: Option<String>,
}

impl TerminalSectionState {
    pub fn new(
        core: Arc<Core>,
        window: &mut Window,
        cx: &mut Context<SettingsView>,
        subscriptions: &mut Vec<Subscription>,
    ) -> Self {
        let shells = core.available_shells();
        let settings = core.terminal_settings().unwrap_or_default();
        let shell_opts = shell_options(&shells);
        let shell_select = build_select_state(shell_opts, &settings.shell, window, cx);

        subscriptions.push(cx.subscribe_in(
            &shell_select,
            window,
            |view, _, event: &SelectEvent<SearchableVec<SelectOption<ShellKind>>>, _, cx| {
                if let SelectEvent::Confirm(Some(kind)) = event {
                    let mut next = view.terminal.settings;
                    next.shell = *kind;
                    view.terminal.persist(next, cx);
                }
            },
        ));

        Self {
            core,
            settings,
            shell_select,
            error: None,
        }
    }

    fn persist(&mut self, next: TerminalSettings, cx: &mut Context<SettingsView>) {
        self.error = None;
        self.settings = next;
        cx.notify();

        let core = Arc::clone(&self.core);
        cx.spawn(async move |weak, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { core.set_terminal_settings(next) })
                .await;
            if weak
                .update(cx, |view, cx| {
                    match result {
                        Ok(saved) => {
                            view.terminal.settings = saved;
                        }
                        Err(err) => {
                            view.terminal.error = Some(err.to_string());
                        }
                    }
                    cx.notify();
                })
                .is_err()
            {}
        })
        .detach();
    }

    pub fn render(&self, cx: &mut Context<SettingsView>) -> impl IntoElement {
        let tokens = OxideTokens::global(cx);
        let mut card = setting_card(cx);

        card = card.child(setting_row(
            "Shell",
            Some(SharedString::from(
                "Choose the interactive shell Oxide launches for new Terminals.",
            )),
            div()
                .w(px(200.0))
                .child(Select::new(&self.shell_select).small()),
            false,
            cx,
        ));

        card = card.child(setting_row(
            "Load user configuration",
            Some(SharedString::from(
                "Sources your shell's profile and rc files at startup. Turn off to start a clean shell with Command blocks still enabled.",
            )),
            Switch::new("terminal-load-user-config")
                .checked(self.settings.load_user_config)
                .accessibility_label("Load user configuration")
                .on_change(cx.listener(|view, checked: &bool, _, cx| {
                    let mut next = view.terminal.settings;
                    next.load_user_config = *checked;
                    view.terminal.persist(next, cx);
                })),
            true,
            cx,
        ));

        if let Some(error) = &self.error {
            card = card.child(
                div()
                    .px_4()
                    .py_2()
                    .border_t_1()
                    .border_color(tokens.border)
                    .text_xs()
                    .text_color(tokens.error)
                    .child(error.clone()),
            );
        }

        card
    }
}

fn shell_options(shells: &[AvailableShell]) -> Vec<SelectOption<ShellKind>> {
    if shells.is_empty() {
        return vec![SelectOption::new(ShellKind::Default, "System default")];
    }
    shells
        .iter()
        .map(|s| SelectOption::new(s.kind, s.label.clone()))
        .collect()
}
