use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::button::Button;
use gpui_kit::component::{Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::{Context, IntoElement, ParentElement as _, SharedString, Styled as _, div};
use oxide_core::{Core, InstallChannel, UpdateOperation, UpdateState};
use oxide_theme::OxideTokens;

use crate::SettingsEvent;
use crate::external_link_request;
use crate::settings_view::SettingsView;
use crate::ui_helpers::setting_card;
use crate::update_flow::{UpdateFlowCallbacks, render_update_install_flow};
use crate::updates::NativeUpdater;

pub struct UpdatesSectionState {
    core: Arc<Core>,
    updater: Arc<NativeUpdater>,
    state: UpdateState,
    problem: Option<String>,
}

impl UpdatesSectionState {
    pub fn new(
        core: Arc<Core>,
        updater: Arc<NativeUpdater>,
        cx: &mut Context<SettingsView>,
    ) -> Self {
        let state = core.update_state();
        let rx = updater.subscribe();

        cx.spawn(async move |weak, cx| {
            while let Ok(next) = rx.recv().await {
                if weak
                    .update(cx, |view, cx| {
                        view.updates.state = next;
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();

        Self {
            core,
            updater,
            state,
            problem: None,
        }
    }

    fn check_now(&mut self, cx: &mut Context<SettingsView>) {
        self.problem = None;
        let updater = Arc::clone(&self.updater);
        cx.spawn(async move |weak, cx| {
            let next = cx
                .background_executor()
                .spawn(async move { updater.check_now() })
                .await;
            if weak
                .update(cx, |view, cx| {
                    view.updates.state = next;
                    cx.notify();
                })
                .is_err()
            {}
        })
        .detach();
    }

    fn start_install(&mut self, cx: &mut Context<SettingsView>) {
        self.problem = None;
        let updater = Arc::clone(&self.updater);
        cx.spawn(async move |weak, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { updater.install_available() })
                .await;
            if weak
                .update(cx, |view, cx| {
                    view.updates.state = view.updates.core.update_state();
                    if let Err(err) = result {
                        view.updates.problem = Some(err);
                    }
                    cx.notify();
                })
                .is_err()
            {}
        })
        .detach();
    }

    fn request_restart(&mut self, cx: &mut Context<SettingsView>) {
        if self.core.request_update_restart() {
            cx.emit(SettingsEvent::RequestRestartForUpdate);
        } else {
            self.problem = Some("Update is not ready to restart yet.".to_string());
            cx.notify();
        }
    }

    pub fn render(&self, cx: &mut Context<SettingsView>) -> impl IntoElement {
        let tokens = OxideTokens::global(cx);
        let development = self.state.channel == InstallChannel::Development;
        let busy = self.state.checking || self.state.operation != UpdateOperation::Idle;

        let status = if development {
            "This is a development build: it does not check for updates.".to_string()
        } else if self.state.checking {
            "Checking…".to_string()
        } else if let Some(last) = self.state.last_check {
            if !last.succeeded {
                format!(
                    "Last check failed ({}). Oxide could not reach the update server.",
                    format_unix_seconds(last.at)
                )
            } else if let Some(avail) = &self.state.available {
                format!(
                    "Version {} is available. Checked {}.",
                    avail.version,
                    format_unix_seconds(last.at)
                )
            } else {
                format!("Up to date. Checked {}.", format_unix_seconds(last.at))
            }
        } else {
            "Not checked yet".to_string()
        };

        let mut left = v_flex()
            .gap_1()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .text_sm()
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .text_color(tokens.fg)
                    .child(format!("Oxide {}", self.state.current_version)),
            )
            .child(div().text_xs().text_color(tokens.fg_muted).child(status));

        if !development
            && let Some(last) = self.state.last_check
            && !last.succeeded
            && let Some(last_ok) = self.state.last_checked_at
        {
            left = left.child(div().text_xs().text_color(tokens.fg_faint).child(format!(
                "Last successful check: {}.",
                format_unix_seconds(last_ok)
            )));
        }

        let mut header_row = h_flex()
            .w_full()
            .px_4()
            .py_3()
            .gap_4()
            .items_center()
            .justify_between()
            .child(left);

        if !development {
            header_row = header_row.child(
                Button::new("settings-check-updates")
                    .outline()
                    .small()
                    .disabled(busy)
                    .label("Check for updates")
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.updates.check_now(cx);
                    })),
            );
        }

        let mut card = setting_card(cx).child(header_row);

        if let Some(problem) = &self.problem {
            card = card.child(
                div()
                    .px_4()
                    .py_2()
                    .border_t_1()
                    .border_color(tokens.border)
                    .text_xs()
                    .text_color(tokens.error)
                    .child(problem.clone()),
            );
        }

        if !development && let Some(available) = &self.state.available {
            let entity = cx.entity();
            let entity_install = entity.clone();
            let entity_restart = entity.clone();
            let entity_notes = entity.clone();
            let entity_copy = entity;

            let callbacks = UpdateFlowCallbacks {
                on_install: Rc::new(move |_, cx| {
                    entity_install.update(cx, |view, cx| view.updates.start_install(cx));
                }),
                on_restart: Rc::new(move |_, cx| {
                    entity_restart.update(cx, |view, cx| view.updates.request_restart(cx));
                }),
                on_release_notes: Rc::new(move |url, _, cx| {
                    let req = external_link_request(url);
                    entity_notes.update(cx, |_, cx| {
                        cx.emit(SettingsEvent::ExternalLink(req));
                    });
                }),
                on_later: None,
                on_copy_error: Rc::new(move |err, _, cx| {
                    entity_copy.update(cx, |view, cx| {
                        view.updates.problem = if err.is_empty() {
                            None
                        } else {
                            Some(err.to_string())
                        };
                        cx.notify();
                    });
                }),
            };

            card = card.child(
                div()
                    .w_full()
                    .px_4()
                    .py_3()
                    .border_t_1()
                    .border_color(tokens.border)
                    .child(render_update_install_flow(
                        SharedString::from("settings-update"),
                        &self.state,
                        available,
                        self.problem.as_deref(),
                        callbacks,
                        cx,
                    )),
            );
        }

        card
    }
}

fn format_unix_seconds(secs: i64) -> String {
    if secs <= 0 {
        return "an unknown time".to_string();
    }
    format!("at {secs}s")
}
