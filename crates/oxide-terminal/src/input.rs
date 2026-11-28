use std::sync::Arc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AppContext as _, Context, Entity, Focusable as _, InteractiveElement as _, IntoElement,
    KeyDownEvent, ParentElement as _, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, Subscription, Task, Window, div, px,
};
use oxide_core::{Core, TerminalCompletion, diag};
use oxide_theme::{OxideIcon, OxideTokens};

use crate::blocks::quote_path_for_shell;
use crate::session::TerminalHistory;

/// Events emitted by [`TerminalInput`] to [`crate::TerminalWorkbench`].
#[derive(Debug, Clone)]
pub enum TerminalInputEvent {
    Submit(String),
    ClearBlocks,
    Interrupt,
    FocusGained,
}

impl gpui_kit::EventEmitter<TerminalInputEvent> for TerminalInput {}

/// Multi-line terminal command composer with inline history autosuggestion,
/// Tab completion popover, and `Ctrl+R` history search.
pub struct TerminalInput {
    core: Arc<Core>,
    project_id: u32,
    terminal_id: Option<u32>,
    is_powershell: bool,
    textarea: Entity<TextareaState>,
    history: TerminalHistory,
    history_index: Option<usize>,
    draft_before_history: String,
    suggestion: Option<SharedString>,
    completion: Option<TerminalCompletion>,
    completion_index: usize,
    completion_open: bool,
    history_search_open: bool,
    history_search_query: String,
    history_search_index: usize,
    _subscriptions: Vec<Subscription>,
    _completion_task: Option<Task<()>>,
}

impl TerminalInput {
    pub fn new(
        core: &Arc<Core>,
        project_id: u32,
        is_powershell: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let textarea = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 6)
                .placeholder("Run a command...")
        });

        let mut subscriptions = Vec::new();
        subscriptions.push(cx.subscribe_in(
            &textarea,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => {
                    this.on_text_changed(cx);
                }
                InputEvent::PressEnter {
                    secondary: _,
                    shift,
                } => {
                    if !shift {
                        this.submit_current(window, cx);
                    }
                }
                InputEvent::Focus => {
                    cx.emit(TerminalInputEvent::FocusGained);
                }
                InputEvent::Blur => {
                    this.completion_open = false;
                    cx.notify();
                }
            },
        ));

        let mut input = Self {
            core: Arc::clone(core),
            project_id,
            terminal_id: None,
            is_powershell,
            textarea,
            history: TerminalHistory::default(),
            history_index: None,
            draft_before_history: String::new(),
            suggestion: None,
            completion: None,
            completion_index: 0,
            completion_open: false,
            history_search_open: false,
            history_search_query: String::new(),
            history_search_index: 0,
            _subscriptions: subscriptions,
            _completion_task: None,
        };

        input.load_history(cx);
        input
    }

    fn load_history(&mut self, cx: &mut Context<Self>) {
        let core = Arc::clone(&self.core);
        let project_id = self.project_id;
        cx.spawn(async move |this, cx| {
            let history = cx
                .background_spawn(async move { TerminalHistory::load(&core, project_id) })
                .await;
            diag::best_effort(
                "load terminal history",
                this.update(cx, |this, cx| {
                    this.history = history;
                    this.refresh_suggestion(cx);
                    cx.notify();
                }),
            );
        })
        .detach();
    }

    pub fn set_terminal_id(&mut self, terminal_id: Option<u32>, is_powershell: bool) {
        self.terminal_id = terminal_id;
        self.is_powershell = is_powershell;
    }

    pub fn focus(&self, window: &mut Window, cx: &mut gpui_kit::App) {
        self.textarea.read(cx).focus_handle(cx).focus(window, cx);
    }

    pub fn insert_paths(&mut self, paths: &[String], window: &mut Window, cx: &mut Context<Self>) {
        if paths.is_empty() {
            return;
        }
        let quoted: Vec<String> = paths
            .iter()
            .map(|p| quote_path_for_shell(p, self.is_powershell))
            .collect();
        let snippet = quoted.join(" ");

        let current = self.textarea.read(cx).value().to_string();
        let next = if current.is_empty() {
            snippet
        } else if current.ends_with(char::is_whitespace) {
            format!("{current}{snippet}")
        } else {
            format!("{current} {snippet}")
        };
        self.textarea.update(cx, |state, cx| {
            state.set_value(next, window, cx);
        });
        self.refresh_suggestion(cx);
        self.focus(window, cx);
        cx.notify();
    }

    fn on_text_changed(&mut self, cx: &mut Context<Self>) {
        self.history_index = None;
        self.completion_open = false;
        self.refresh_suggestion(cx);
        cx.notify();
    }

    fn refresh_suggestion(&mut self, cx: &gpui_kit::App) {
        let value = self.textarea.read(cx).value();
        self.suggestion = self
            .history
            .suggest(value.as_ref())
            .map(|full| SharedString::from(full.to_string()));
    }

    fn submit_current(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.completion_open {
            self.apply_selected_completion(window, cx);
            return;
        }
        if self.history_search_open {
            self.apply_selected_history_search(window, cx);
            return;
        }

        let raw = self.textarea.read(cx).value().to_string();
        let trimmed = raw.trim().to_string();
        self.textarea.update(cx, |state, cx| {
            state.set_value("", window, cx);
        });
        self.suggestion = None;
        self.history_index = None;
        self.completion_open = false;

        if trimmed.is_empty() {
            return;
        }

        if matches!(trimmed.as_str(), "clear" | "cls") {
            cx.emit(TerminalInputEvent::ClearBlocks);
            return;
        }

        self.history.push(&trimmed);
        let history_snapshot = self.history.clone();
        let core = Arc::clone(&self.core);
        let project_id = self.project_id;
        cx.background_spawn(async move {
            history_snapshot.save(&core, project_id);
        })
        .detach();

        cx.emit(TerminalInputEvent::Submit(trimmed));
        cx.notify();
    }

    fn accept_suggestion(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(suggestion) = self.suggestion.take() else {
            return false;
        };
        self.textarea.update(cx, |state, cx| {
            state.set_value(suggestion, window, cx);
        });
        cx.notify();
        true
    }

    fn navigate_history(&mut self, older: bool, window: &mut Window, cx: &mut Context<Self>) {
        let entries = self.history.entries();
        if entries.is_empty() {
            return;
        }
        let next_idx = match (self.history_index, older) {
            (None, true) => {
                self.draft_before_history = self.textarea.read(cx).value().to_string();
                Some(0)
            }
            (Some(idx), true) => Some((idx + 1).min(entries.len() - 1)),
            (Some(0), false) => None,
            (Some(idx), false) => Some(idx - 1),
            (None, false) => return,
        };

        self.history_index = next_idx;
        let next_text = match next_idx {
            Some(idx) => entries[idx].clone(),
            None => self.draft_before_history.clone(),
        };
        self.textarea.update(cx, |state, cx| {
            state.set_value(next_text, window, cx);
        });
        self.refresh_suggestion(cx);
        cx.notify();
    }

    fn request_completion(&mut self, cx: &mut Context<Self>) {
        let Some(terminal_id) = self.terminal_id else {
            return;
        };
        let line = self.textarea.read(cx).value().to_string();
        let cursor_utf8 = self.textarea.read(cx).cursor().min(line.len());
        let cursor_utf16 = line[..cursor_utf8].encode_utf16().count();
        let core = Arc::clone(&self.core);

        self._completion_task = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    core.complete_terminal(terminal_id, &line, cursor_utf16)
                })
                .await;

            diag::best_effort(
                "apply terminal completion",
                this.update(cx, |this, cx| match result {
                    Ok(completion) if !completion.matches.is_empty() => {
                        this.completion = Some(completion);
                        this.completion_index = 0;
                        this.completion_open = true;
                        cx.notify();
                    }
                    Ok(_) => {
                        this.completion = None;
                        this.completion_open = false;
                        cx.notify();
                    }
                    Err(error) => {
                        diag::best_effort("terminal completion", Err::<(), _>(error));
                    }
                }),
            );
        }));
    }

    fn apply_selected_completion(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(completion) = &self.completion else {
            return;
        };
        let Some(chosen) = completion.matches.get(self.completion_index) else {
            return;
        };

        let current = self.textarea.read(cx).value().to_string();
        let utf16_units: Vec<u16> = current.encode_utf16().collect();
        let start = completion.replacement_index.min(utf16_units.len());
        let end = (start + completion.replacement_length).min(utf16_units.len());

        let prefix = String::from_utf16_lossy(&utf16_units[..start]);
        let suffix = String::from_utf16_lossy(&utf16_units[end..]);
        let next = format!("{prefix}{}{suffix}", chosen.text);

        self.completion_open = false;
        self.completion = None;
        self.textarea.update(cx, |state, cx| {
            state.set_value(next, window, cx);
        });
        self.refresh_suggestion(cx);
        cx.notify();
    }

    fn apply_selected_history_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let matches = self.history.search(&self.history_search_query);
        if let Some(chosen) = matches.get(self.history_search_index) {
            let text = (*chosen).to_string();
            self.textarea.update(cx, |state, cx| {
                state.set_value(text, window, cx);
            });
        }
        self.history_search_open = false;
        self.history_search_query.clear();
        self.refresh_suggestion(cx);
        cx.notify();
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;

        if mods.control && key == "l" {
            cx.stop_propagation();
            cx.emit(TerminalInputEvent::ClearBlocks);
            return;
        }

        if mods.control && key == "r" {
            cx.stop_propagation();
            self.history_search_open = !self.history_search_open;
            self.history_search_query = self.textarea.read(cx).value().to_string();
            self.history_search_index = 0;
            self.completion_open = false;
            cx.notify();
            return;
        }

        if mods.control && key == "c" && self.textarea.read(cx).value().is_empty() {
            cx.stop_propagation();
            cx.emit(TerminalInputEvent::Interrupt);
            return;
        }

        if self.history_search_open {
            match key {
                "escape" => {
                    cx.stop_propagation();
                    self.history_search_open = false;
                    cx.notify();
                }
                "up" => {
                    cx.stop_propagation();
                    self.history_search_index = self.history_search_index.saturating_sub(1);
                    cx.notify();
                }
                "down" => {
                    cx.stop_propagation();
                    let count = self.history.search(&self.history_search_query).len();
                    if count > 0 {
                        self.history_search_index = (self.history_search_index + 1).min(count - 1);
                    }
                    cx.notify();
                }
                "enter" => {
                    cx.stop_propagation();
                    self.apply_selected_history_search(window, cx);
                }
                _ => {}
            }
            return;
        }

        if self.completion_open {
            let count = self
                .completion
                .as_ref()
                .map(|c| c.matches.len())
                .unwrap_or(0);
            match key {
                "escape" => {
                    cx.stop_propagation();
                    self.completion_open = false;
                    cx.notify();
                }
                "up" => {
                    cx.stop_propagation();
                    self.completion_index = self.completion_index.saturating_sub(1);
                    cx.notify();
                }
                "down" | "tab" => {
                    cx.stop_propagation();
                    if count > 0 {
                        self.completion_index = (self.completion_index + 1) % count;
                    }
                    cx.notify();
                }
                "enter" => {
                    cx.stop_propagation();
                    self.apply_selected_completion(window, cx);
                }
                _ => {}
            }
            return;
        }

        match key {
            "tab" => {
                cx.stop_propagation();
                if !self.accept_suggestion(window, cx) {
                    self.request_completion(cx);
                }
            }
            "right" if self.suggestion.is_some() => {
                let value = self.textarea.read(cx).value();
                if self.textarea.read(cx).cursor() >= value.len() {
                    cx.stop_propagation();
                    self.accept_suggestion(window, cx);
                }
            }
            "up" => {
                let value = self.textarea.read(cx).value();
                if !value.contains('\n') {
                    cx.stop_propagation();
                    self.navigate_history(true, window, cx);
                }
            }
            "down" if self.history_index.is_some() => {
                let value = self.textarea.read(cx).value();
                if !value.contains('\n') {
                    cx.stop_propagation();
                    self.navigate_history(false, window, cx);
                }
            }
            _ => {}
        }
    }

    fn render_completion_popover(
        &self,
        tokens: &OxideTokens,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        if !self.completion_open {
            return None;
        }
        let completion = self.completion.as_ref()?;
        if completion.matches.is_empty() {
            return None;
        }

        let mut rows = Vec::new();
        for (idx, item) in completion.matches.iter().enumerate().take(12) {
            let selected = idx == self.completion_index;
            let bg = if selected {
                tokens.selection_bg
            } else {
                tokens.surface
            };
            rows.push(
                h_flex()
                    .id(("term-comp", idx))
                    .w_full()
                    .px_2()
                    .py_1()
                    .rounded(px(6.0))
                    .bg(bg)
                    .justify_between()
                    .items_center()
                    .gap_2()
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.completion_index = idx;
                        this.apply_selected_completion(window, cx);
                    }))
                    .child(
                        div()
                            .text_xs()
                            .font_family(tokens.appearance.terminal.family.clone())
                            .text_color(tokens.fg)
                            .truncate()
                            .child(item.label.clone()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(tokens.fg_faint)
                            .child(item.detail.clone()),
                    ),
            );
        }

        Some(
            v_flex()
                .w_full()
                .max_h(px(220.0))
                .overflow_y_hidden()
                .rounded(px(8.0))
                .border_1()
                .border_color(tokens.border_focused)
                .bg(tokens.surface)
                .p_1()
                .gap(px(2.0))
                .children(rows),
        )
    }

    fn render_history_popover(
        &self,
        tokens: &OxideTokens,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        if !self.history_search_open {
            return None;
        }
        let matches = self.history.search(&self.history_search_query);
        let rows = matches.into_iter().enumerate().take(10).map(|(idx, cmd)| {
            let selected = idx == self.history_search_index;
            let cmd_owned = cmd.to_string();
            h_flex()
                .id(("term-hist", idx))
                .w_full()
                .px_2()
                .py_1()
                .rounded(px(6.0))
                .bg(if selected {
                    tokens.selection_bg
                } else {
                    tokens.surface
                })
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.history_search_index = idx;
                    this.apply_selected_history_search(window, cx);
                }))
                .child(
                    div()
                        .text_xs()
                        .font_family(tokens.appearance.terminal.family.clone())
                        .text_color(tokens.fg)
                        .truncate()
                        .child(cmd_owned),
                )
        });

        Some(
            v_flex()
                .w_full()
                .max_h(px(220.0))
                .rounded(px(8.0))
                .border_1()
                .border_color(tokens.border_focused)
                .bg(tokens.surface)
                .p_1p5()
                .gap_1()
                .child(
                    div()
                        .text_xs()
                        .text_color(tokens.fg_muted)
                        .px_1()
                        .child("History search (Enter to select, Esc to cancel)"),
                )
                .children(rows),
        )
    }
}

impl Render for TerminalInput {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = OxideTokens::global(cx).clone();
        let value = self.textarea.read(cx).value();
        let ghost_suffix = self
            .suggestion
            .as_ref()
            .and_then(|s| s.strip_prefix(value.as_ref()))
            .filter(|rest| !rest.is_empty())
            .map(str::to_string);

        v_flex()
            .w_full()
            .gap_1p5()
            .capture_key_down(cx.listener(Self::handle_key_down))
            .children(self.render_completion_popover(&tokens, cx))
            .children(self.render_history_popover(&tokens, cx))
            .child(
                v_flex()
                    .w_full()
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(tokens.control_border)
                    .bg(tokens.surface)
                    .px_2p5()
                    .py_1p5()
                    .gap_1()
                    .child(
                        h_flex()
                            .w_full()
                            .items_start()
                            .gap_2()
                            .child(
                                div()
                                    .pt(px(5.0))
                                    .text_xs()
                                    .font_family(tokens.appearance.terminal.family.clone())
                                    .text_color(tokens.accent_text)
                                    .child("$"),
                            )
                            .child(
                                div().flex_1().min_w_0().child(
                                    Textarea::new(&self.textarea)
                                        .bordered(false)
                                        .appearance(false),
                                ),
                            )
                            .child(
                                Button::new("terminal-submit")
                                    .primary()
                                    .xsmall()
                                    .icon(OxideIcon::Play.lucide())
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.submit_current(window, cx);
                                    })),
                            ),
                    )
                    .when_some(ghost_suffix, |this, suffix| {
                        this.child(
                            h_flex().px_4().gap_1().items_center().child(
                                div()
                                    .text_xs()
                                    .font_family(tokens.appearance.terminal.family.clone())
                                    .text_color(tokens.fg_faint)
                                    .truncate()
                                    .child(format!("Tab: {value}{suffix}")),
                            ),
                        )
                    }),
            )
    }
}
