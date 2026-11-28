use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::popover::Popover;
use gpui_kit::{
    Anchor, App, Context, EventEmitter, FocusHandle, Focusable, IntoElement, ParentElement as _,
    Render, SharedString, Styled as _, Subscription, Window, div, px,
};
use oxide_core::{Core, UpdateOperation, UpdateState};
use oxide_theme::{ExternalLinkRequest, OxideIcon, OxideTokens};

use crate::update_flow::{UpdateFlowCallbacks, render_update_install_flow};
use crate::updates::NativeUpdater;
use crate::{UpdateButtonEvent, external_link_request};

pub struct UpdateButton {
    core: Arc<Core>,
    updater: Arc<NativeUpdater>,
    state: UpdateState,
    popover_open: bool,
    previous_installed: bool,
    problem: Option<String>,
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl UpdateButton {
    pub fn new(
        core: Arc<Core>,
        updater: Arc<NativeUpdater>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let state = core.update_state();
        let previous_installed = matches!(state.operation, UpdateOperation::Installed { .. });
        let rx = updater.subscribe();

        cx.spawn(async move |weak, cx| {
            while let Ok(next) = rx.recv().await {
                if weak
                    .update(cx, |this, cx| {
                        let now_installed =
                            matches!(next.operation, UpdateOperation::Installed { .. });
                        if now_installed && !this.previous_installed {
                            this.popover_open = true;
                        }
                        this.previous_installed = now_installed;
                        this.state = next;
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
            popover_open: false,
            previous_installed,
            problem: None,
            focus_handle: cx.focus_handle(),
            _subscriptions: Vec::new(),
        }
    }

    fn start_install(&mut self, cx: &mut Context<Self>) {
        self.problem = None;
        let updater = Arc::clone(&self.updater);
        cx.spawn(async move |weak, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { updater.install_available() })
                .await;
            if weak
                .update(cx, |this, cx| {
                    this.state = this.core.update_state();
                    if let Err(err) = result {
                        this.problem = Some(err);
                    }
                    cx.notify();
                })
                .is_err()
            {}
        })
        .detach();
    }

    fn request_restart(&mut self, cx: &mut Context<Self>) {
        if self.core.request_update_restart() {
            self.popover_open = false;
            cx.emit(UpdateButtonEvent::RequestRestart);
            cx.notify();
        } else {
            self.problem = Some("Update is not ready to restart yet.".to_string());
            cx.notify();
        }
    }
}

impl Focusable for UpdateButton {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EventEmitter<UpdateButtonEvent> for UpdateButton {}

impl Render for UpdateButton {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(available) = self.state.available.clone() else {
            return div().into_any_element();
        };
        if self.state.channel == oxide_core::InstallChannel::Development {
            return div().into_any_element();
        }

        let tokens = OxideTokens::global(cx);
        let is_installed = matches!(self.state.operation, UpdateOperation::Installed { .. });
        let label = if is_installed { "Restart" } else { "Update" };

        let entity = cx.entity();
        let entity_install = entity.clone();
        let entity_restart = entity.clone();
        let entity_notes = entity.clone();
        let entity_later = entity.clone();
        let entity_copy = entity;

        let state = self.state.clone();
        let problem = self.problem.clone();

        let callbacks = UpdateFlowCallbacks {
            on_install: Rc::new(move |_, cx| {
                entity_install.update(cx, |this, cx| this.start_install(cx));
            }),
            on_restart: Rc::new(move |_, cx| {
                entity_restart.update(cx, |this, cx| this.request_restart(cx));
            }),
            on_release_notes: Rc::new(move |url, _, cx| {
                let req: ExternalLinkRequest = external_link_request(url);
                entity_notes.update(cx, |_, cx| {
                    cx.emit(UpdateButtonEvent::ExternalLink(req));
                });
            }),
            on_later: Some(Rc::new(move |_, cx| {
                entity_later.update(cx, |this, cx| {
                    this.popover_open = false;
                    cx.notify();
                });
            })),
            on_copy_error: Rc::new(move |err, _, cx| {
                entity_copy.update(cx, |this, cx| {
                    this.problem = if err.is_empty() {
                        None
                    } else {
                        Some(err.to_string())
                    };
                    cx.notify();
                });
            }),
        };

        let trigger = Button::new("titlebar-update-btn")
            .ghost()
            .xsmall()
            .icon(OxideIcon::Download.lucide())
            .label(label)
            .text_color(tokens.accent_text);

        Popover::new("titlebar-update-popover")
            .anchor(Anchor::TopRight)
            .open(self.popover_open)
            .on_open_change(cx.listener(|this, open: &bool, _, cx| {
                this.popover_open = *open;
                cx.notify();
            }))
            .trigger(trigger)
            .content(move |_, _, cx| {
                let tokens = OxideTokens::global(cx);
                div()
                    .w(px(280.0))
                    .p_3()
                    .bg(tokens.surface)
                    .rounded(px(10.0))
                    .child(render_update_install_flow(
                        SharedString::from("popover-update"),
                        &state,
                        &available,
                        problem.as_deref(),
                        callbacks.clone(),
                        cx,
                    ))
            })
            .into_any_element()
    }
}
