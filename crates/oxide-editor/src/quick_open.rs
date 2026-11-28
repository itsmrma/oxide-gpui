use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, ElementId, Entity, Focusable, InteractiveElement as _,
    IntoElement, KeyDownEvent, ParentElement as _, SharedString, StatefulInteractiveElement as _,
    Styled as _, Subscription, Task, Window, div, px,
};
use oxide_core::{Core, diag};
use oxide_theme::{OxideIcon, OxideTokens};

/// Callback invoked when a file is chosen in Quick Open.
pub type OnQuickOpenPick = Rc<dyn Fn(String, &mut Window, &mut App)>;

/// Callback invoked when Quick Open is dismissed.
pub type OnQuickOpenDismiss = Rc<dyn Fn(&mut Window, &mut App)>;

/// Quick-open modal state backed by `core.find_files`.
pub struct QuickOpenState {
    core: Arc<Core>,
    project_id: u32,
    open: bool,
    input: Entity<InputState>,
    results: Vec<String>,
    selected_index: usize,
    loading: bool,
    search_task: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl QuickOpenState {
    pub fn new(
        core: Arc<Core>,
        project_id: u32,
        on_pick: OnQuickOpenPick,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Find file by name…"));
        let sub = cx.subscribe_in(
            &input,
            window,
            move |this, state, event: &InputEvent, window, cx| match event {
                InputEvent::Change => {
                    let query = state.read(cx).value().to_string();
                    this.run_search(query, cx);
                }
                InputEvent::PressEnter { .. } => {
                    if let Some(path) = this.results.get(this.selected_index).cloned() {
                        this.open = false;
                        cx.notify();
                        on_pick(path, window, cx);
                    }
                }
                _ => {}
            },
        );

        Self {
            core,
            project_id,
            open: false,
            input,
            results: Vec::new(),
            selected_index: 0,
            loading: false,
            search_task: Task::ready(()),
            _subscriptions: vec![sub],
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open = true;
        self.selected_index = 0;
        self.input.update(cx, |input, cx| {
            input.set_value("", window, cx);
            input.focus_handle(cx).focus(window, cx);
        });
        self.run_search(String::new(), cx);
        cx.notify();
    }

    pub fn hide(&mut self, cx: &mut Context<Self>) {
        self.open = false;
        self.search_task = Task::ready(());
        cx.notify();
    }

    fn run_search(&mut self, query: String, cx: &mut Context<Self>) {
        self.loading = true;
        let core = Arc::clone(&self.core);
        let project_id = self.project_id;
        cx.notify();

        self.search_task = cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { core.find_files(project_id, &query) })
                .await;
            diag::best_effort(
                "quick open update",
                this.update(cx, |this, cx| {
                    this.loading = false;
                    if let Ok(files) = result {
                        this.results = files;
                        this.selected_index = 0;
                    }
                    cx.notify();
                }),
            );
        });
    }

    pub fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        on_pick: &OnQuickOpenPick,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.open {
            return;
        }
        match event.keystroke.key.as_str() {
            "escape" => {
                self.hide(cx);
                cx.stop_propagation();
            }
            "down" => {
                if !self.results.is_empty() {
                    self.selected_index = (self.selected_index + 1) % self.results.len();
                    cx.notify();
                }
                cx.stop_propagation();
            }
            "up" => {
                if !self.results.is_empty() {
                    self.selected_index = self
                        .selected_index
                        .checked_sub(1)
                        .unwrap_or(self.results.len() - 1);
                    cx.notify();
                }
                cx.stop_propagation();
            }
            "enter" => {
                if let Some(path) = self.results.get(self.selected_index).cloned() {
                    self.hide(cx);
                    on_pick(path, window, cx);
                }
                cx.stop_propagation();
            }
            _ => {}
        }
    }

    pub fn render_overlay(
        &self,
        self_entity: &Entity<Self>,
        on_pick: &OnQuickOpenPick,
        on_dismiss: OnQuickOpenDismiss,
        cx: &App,
    ) -> impl IntoElement {
        let tokens = OxideTokens::global(cx);
        let on_pick_key = Rc::clone(on_pick);
        let self_entity_key = self_entity.clone();

        div()
            .id("quick-open-backdrop")
            .absolute()
            .inset_0()
            .bg(tokens.backdrop)
            .flex()
            .justify_center()
            .pt(px(48.0))
            .on_mouse_down(gpui_kit::MouseButton::Left, move |_, window, cx| {
                on_dismiss(window, cx);
            })
            .on_key_down(move |ev, window, cx| {
                self_entity_key.update(cx, |state, cx| {
                    state.handle_key_down(ev, &on_pick_key, window, cx);
                });
            })
            .child(
                v_flex()
                    .id("quick-open-modal")
                    .w(px(540.0))
                    .max_h(px(400.0))
                    .bg(tokens.surface)
                    .border_1()
                    .border_color(tokens.border_focused)
                    .rounded(px(12.0))
                    .overflow_hidden()
                    .on_mouse_down(gpui_kit::MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .child(
                        h_flex()
                            .w_full()
                            .p_2()
                            .gap_2()
                            .items_center()
                            .border_b_1()
                            .border_color(tokens.border)
                            .child(OxideIcon::Search.icon().small().text_color(tokens.fg_muted))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(Input::new(&self.input).small().appearance(false)),
                            ),
                    )
                    .child(
                        v_flex()
                            .id("quick-open-results")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .p_1()
                            .when(self.results.is_empty(), |this| {
                                this.child(
                                    div()
                                        .px_3()
                                        .py_6()
                                        .text_xs()
                                        .text_center()
                                        .text_color(tokens.fg_muted)
                                        .child(if self.loading {
                                            "Searching files…"
                                        } else {
                                            "No matching files found."
                                        }),
                                )
                            })
                            .children(self.results.iter().enumerate().map(|(ix, path)| {
                                let selected = ix == self.selected_index;
                                let path_for_click = path.clone();
                                let on_pick = Rc::clone(on_pick);
                                let self_entity = self_entity.clone();
                                h_flex()
                                    .id(ElementId::Name(SharedString::from(format!(
                                        "quick-open-row-{ix}"
                                    ))))
                                    .w_full()
                                    .px_2p5()
                                    .py_1p5()
                                    .gap_2()
                                    .items_center()
                                    .rounded(px(6.0))
                                    .cursor_pointer()
                                    .when(selected, |s| s.bg(tokens.selection_bg))
                                    .when(!selected, |s| s.hover(|h| h.bg(tokens.elevated)))
                                    .on_click(move |_, window, cx| {
                                        self_entity.update(cx, |state, cx| state.hide(cx));
                                        on_pick(path_for_click.clone(), window, cx);
                                    })
                                    .child(OxideIcon::File.icon().xsmall().text_color(
                                        if selected {
                                            tokens.fg_bright
                                        } else {
                                            tokens.fg_muted
                                        },
                                    ))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .text_xs()
                                            .text_color(if selected {
                                                tokens.fg_bright
                                            } else {
                                                tokens.fg
                                            })
                                            .truncate()
                                            .child(path.clone()),
                                    )
                            })),
                    ),
            )
    }
}
