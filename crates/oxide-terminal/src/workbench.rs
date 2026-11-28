use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use alacritty_terminal::term::TermMode;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, Entity, EventEmitter, ExternalPaths, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, Render, ScrollHandle,
    SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Task, Window, div,
    px,
};
use oxide_core::{Core, LockExt as _, diag};
use oxide_theme::{
    Divider, ErrorBanner, FileDragPayload, OxideIcon, OxideTokens, PillVariant, StatusPill,
};

use crate::agent_icons::{agent_display_name, agent_icon, detect_cli_agent, program_name};
use crate::blocks::{
    CommandBlock, MAX_LIVE_BLOCKS, Osc633Event, Osc633Parser, RestoredBlockData, encode_key_event,
    format_duration, quote_path_for_shell, readable_cwd,
};
use crate::grid_element::{TerminalEventProxy, TerminalGridElement};
use crate::input::{TerminalInput, TerminalInputEvent};
use crate::session::{load_session, save_session};

static NEXT_BLOCK_ID: AtomicU64 = AtomicU64::new(1);

/// Events emitted by [`TerminalWorkbench`] to the parent shell.
#[derive(Debug, Clone)]
pub enum TerminalEvent {
    RunningChanged {
        project_id: u32,
        tab_id: u32,
        program: Option<SharedString>,
    },
    RequestNewTerminal {
        project_id: u32,
    },
    RequestCloseTerminal {
        project_id: u32,
        tab_id: u32,
    },
    FocusGained,
}

enum PtyUpdate {
    Bytes(Vec<u8>),
    PtyWrite(String),
}

/// Native GPUI block-based PTY terminal surface.
pub struct TerminalWorkbench {
    core: Arc<Core>,
    project_id: u32,
    tab_id: u32,
    terminal_id: Option<u32>,
    shell_name: SharedString,
    cwd: SharedString,
    blocks: Vec<CommandBlock>,
    restored_count: usize,
    pending_restore_cwd: Option<String>,
    pending_command: Option<String>,
    is_alt_screen: bool,
    running_bar_visible: bool,
    error_banner: Option<SharedString>,
    cols: usize,
    rows: usize,
    input: Entity<TerminalInput>,
    focus_handle: FocusHandle,
    scroll_handle: ScrollHandle,
    pty_write_tx: async_channel::Sender<String>,
    wakeup_tx: async_channel::Sender<()>,
    _subscriptions: Vec<Subscription>,
    _pty_task: Option<Task<()>>,
    _running_timer: Option<Task<()>>,
}

impl EventEmitter<TerminalEvent> for TerminalWorkbench {}

impl Focusable for TerminalWorkbench {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl TerminalWorkbench {
    pub fn new(
        core: Arc<Core>,
        project_id: u32,
        tab_id: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        let (wakeup_tx, wakeup_rx) = async_channel::bounded::<()>(1);
        let (pty_write_tx, pty_write_rx) = async_channel::unbounded::<String>();

        let input = cx.new(|cx| TerminalInput::new(&core, project_id, false, window, cx));

        let mut subscriptions = Vec::new();
        subscriptions.push(cx.subscribe_in(
            &input,
            window,
            |this, _, event: &TerminalInputEvent, _window, cx| match event {
                TerminalInputEvent::Submit(command) => {
                    this.run_command(command, cx);
                }
                TerminalInputEvent::ClearBlocks => {
                    this.clear_blocks(cx);
                }
                TerminalInputEvent::Interrupt => {
                    this.interrupt_running(cx);
                }
                TerminalInputEvent::FocusGained => {
                    cx.emit(TerminalEvent::FocusGained);
                }
            },
        ));

        subscriptions.push(cx.on_focus(&focus_handle, window, |_, _, cx| {
            cx.emit(TerminalEvent::FocusGained);
        }));

        let mut workbench = Self {
            core,
            project_id,
            tab_id,
            terminal_id: None,
            shell_name: SharedString::from("shell"),
            cwd: SharedString::from("~"),
            blocks: Vec::new(),
            restored_count: 0,
            pending_restore_cwd: None,
            pending_command: None,
            is_alt_screen: false,
            running_bar_visible: false,
            error_banner: None,
            cols: 80,
            rows: 24,
            input,
            focus_handle,
            scroll_handle: ScrollHandle::new(),
            pty_write_tx,
            wakeup_tx,
            _subscriptions: subscriptions,
            _pty_task: None,
            _running_timer: None,
        };

        workbench.start_session(wakeup_rx, pty_write_rx, cx);
        workbench
    }

    pub fn insert_paths(&mut self, paths: &[String], window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| {
            input.insert_paths(paths, window, cx);
        });
    }

    pub fn is_terminal_focused(&self, window: &Window) -> bool {
        self.focus_handle.is_focused(window)
    }

    pub fn close_session(&mut self) {
        self.persist_session_sync();
        if let Some(id) = self.terminal_id.take() {
            let core = Arc::clone(&self.core);
            std::thread::spawn(move || {
                diag::best_effort("close terminal", core.close_terminal(id));
            });
        }
    }

    fn is_powershell(&self) -> bool {
        let lower = self.shell_name.as_ref().to_ascii_lowercase();
        lower.contains("powershell") || lower == "pwsh"
    }

    fn make_proxy(&self) -> TerminalEventProxy {
        TerminalEventProxy::new(self.pty_write_tx.clone(), self.wakeup_tx.clone())
    }

    fn start_session(
        &mut self,
        wakeup_rx: async_channel::Receiver<()>,
        pty_write_rx: async_channel::Receiver<String>,
        cx: &mut Context<Self>,
    ) {
        let core = Arc::clone(&self.core);
        let project_id = self.project_id;
        let tab_id = self.tab_id;
        let cols = self.cols;
        let rows = self.rows;
        let proxy = self.make_proxy();
        let wakeup_tx = self.wakeup_tx.clone();

        self._pty_task = Some(cx.spawn(async move |this, cx| {
            let init_result = cx
                .background_spawn(async move {
                    let restored = load_session(&core, project_id, tab_id);
                    let summary = core.start_block_terminal(project_id)?;
                    let rx = core.subscribe_terminal(summary.id)?;
                    Ok::<_, oxide_core::Error>((restored, summary, rx))
                })
                .await;

            let (restored, summary, pty_rx) = match init_result {
                Ok(data) => data,
                Err(error) => {
                    diag::best_effort(
                        "show terminal init error",
                        this.update(cx, |this, cx| {
                            this.error_banner = Some(SharedString::from(error.to_string()));
                            cx.notify();
                        }),
                    );
                    return;
                }
            };

            let (update_tx, update_rx) = async_channel::unbounded::<PtyUpdate>();

            // Background PTY reader thread: coalesces wakeups via bounded(1) channel.
            let wakeup_for_reader = wakeup_tx.clone();
            let update_tx_reader = update_tx.clone();
            std::thread::spawn(move || {
                while let Ok(chunk) = pty_rx.recv() {
                    if update_tx_reader
                        .send_blocking(PtyUpdate::Bytes(chunk))
                        .is_err()
                    {
                        break;
                    }
                    if wakeup_for_reader.try_send(()).is_err() {}
                }
            });

            let wakeup_for_writer = wakeup_tx.clone();
            let update_tx_writer = update_tx;
            cx.background_spawn(async move {
                while let Ok(text) = pty_write_rx.recv().await {
                    if update_tx_writer
                        .send(PtyUpdate::PtyWrite(text))
                        .await
                        .is_err()
                    {
                        break;
                    }
                    if wakeup_for_writer.try_send(()).is_err() {}
                }
            })
            .detach();

            diag::best_effort(
                "initialize terminal session",
                this.update(cx, |this, cx| {
                    this.terminal_id = Some(summary.id);
                    this.shell_name = SharedString::from(summary.shell.clone());
                    this.cwd = SharedString::from(summary.cwd.clone());
                    let is_ps = this.is_powershell();
                    this.input.update(cx, |input, _| {
                        input.set_terminal_id(Some(summary.id), is_ps);
                    });

                    if let Some(session) = restored {
                        if let Some(restored_cwd) = session.cwd
                            && restored_cwd != summary.cwd
                        {
                            this.pending_restore_cwd = Some(restored_cwd);
                        }
                        for b in session.blocks {
                            let id = NEXT_BLOCK_ID.fetch_add(1, Ordering::Relaxed);
                            let block = CommandBlock::from_restored(
                                id,
                                RestoredBlockData {
                                    command: &b.command,
                                    cwd: &b.cwd,
                                    exit_code: b.exit_code,
                                    duration_ms: b.duration_ms,
                                    tail_bytes: b.tail.as_bytes(),
                                },
                                cols,
                                rows,
                                proxy.clone(),
                            );
                            this.blocks.push(block);
                        }
                        this.restored_count = this.blocks.len();
                    }

                    cx.notify();
                }),
            );

            // Adaptive VSync frame coalescing loop (0 FPS when idle).
            let mut parser = Osc633Parser::default();
            while wakeup_rx.recv().await.is_ok() {
                let mut combined_bytes = Vec::new();
                let mut pty_writes = Vec::new();

                while let Ok(update) = update_rx.try_recv() {
                    match update {
                        PtyUpdate::Bytes(bytes) => combined_bytes.extend_from_slice(&bytes),
                        PtyUpdate::PtyWrite(text) => pty_writes.push(text),
                    }
                }

                let parsed = if combined_bytes.is_empty() {
                    None
                } else {
                    Some(parser.push(&combined_bytes))
                };

                let updated = this.update(cx, |this, cx| {
                    if let Some(parsed) = parsed {
                        if parsed.dsr_probe_seen {
                            this.write_raw_to_pty(b"\x1b[1;1R", cx);
                        }
                        if !parsed.display_bytes.is_empty() {
                            this.append_display_bytes(&parsed.display_bytes);
                        }
                        for event in parsed.events {
                            this.handle_osc633_event(event, cx);
                        }
                    }
                    for text in pty_writes {
                        this.write_raw_to_pty(text.as_bytes(), cx);
                    }
                    cx.notify();
                });

                if updated.is_err() {
                    break;
                }
            }
        }));
    }

    fn append_display_bytes(&mut self, bytes: &[u8]) {
        if let Some(active) = self.blocks.last_mut().filter(|b| b.running) {
            active.append_output(bytes);
            self.is_alt_screen = active.alt_screen;
        }
    }

    fn handle_osc633_event(&mut self, event: Osc633Event, cx: &mut Context<Self>) {
        match event {
            Osc633Event::Start { token } => {
                let command = self
                    .pending_command
                    .take()
                    .unwrap_or_else(|| "command".to_string());
                let id = NEXT_BLOCK_ID.fetch_add(1, Ordering::Relaxed);
                let block = CommandBlock::new(
                    id,
                    token,
                    command.clone(),
                    self.cwd.clone(),
                    self.cols,
                    self.rows,
                    self.make_proxy(),
                );
                self.blocks.push(block);
                if self.blocks.len() > MAX_LIVE_BLOCKS {
                    let remove_count = self.blocks.len() - MAX_LIVE_BLOCKS;
                    self.blocks.drain(..remove_count);
                    self.restored_count = self.restored_count.saturating_sub(remove_count);
                }
                self.schedule_running_bar(cx);
                let prog = program_name(&command).map(SharedString::from);
                cx.emit(TerminalEvent::RunningChanged {
                    project_id: self.project_id,
                    tab_id: self.tab_id,
                    program: prog,
                });
                self.scroll_handle.scroll_to_bottom();
            }
            Osc633Event::End {
                token,
                exit_code,
                cwd,
            } => {
                if let Some(block) = self
                    .blocks
                    .iter_mut()
                    .rev()
                    .find(|b| b.running && b.token == token)
                {
                    block.finish(exit_code, Some(&cwd));
                }
                if !cwd.is_empty() {
                    self.cwd = SharedString::from(cwd);
                }
                self.is_alt_screen = false;
                self.running_bar_visible = false;
                self._running_timer = None;
                cx.emit(TerminalEvent::RunningChanged {
                    project_id: self.project_id,
                    tab_id: self.tab_id,
                    program: None,
                });
                self.persist_session_async(cx);
            }
            Osc633Event::Prompt { cwd } => {
                if !cwd.is_empty() {
                    self.cwd = SharedString::from(cwd);
                }
                if let Some(target_cwd) = self.pending_restore_cwd.take() {
                    let quoted = quote_path_for_shell(&target_cwd, self.is_powershell());
                    let cmd = if self.is_powershell() {
                        format!("Set-Location -LiteralPath {quoted}\r")
                    } else {
                        format!(" cd {quoted}\n")
                    };
                    self.write_raw_to_pty(cmd.as_bytes(), cx);
                }
            }
            Osc633Event::Closed => {
                for block in &mut self.blocks {
                    if block.running {
                        block.finish(None, None);
                    }
                }
                self.is_alt_screen = false;
                self.running_bar_visible = false;
                self._running_timer = None;
                cx.emit(TerminalEvent::RunningChanged {
                    project_id: self.project_id,
                    tab_id: self.tab_id,
                    program: None,
                });
            }
        }
    }

    fn schedule_running_bar(&mut self, cx: &mut Context<Self>) {
        self.running_bar_visible = false;
        self._running_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(300))
                .await;
            diag::best_effort(
                "show running bar",
                this.update(cx, |this, cx| {
                    if this.blocks.last().is_some_and(|b| b.running) && !this.is_alt_screen {
                        this.running_bar_visible = true;
                        cx.notify();
                    }
                }),
            );
        }));
    }

    fn run_command(&mut self, command: &str, cx: &mut Context<Self>) {
        let Some(terminal_id) = self.terminal_id else {
            return;
        };
        let token = format!("blk-{}", NEXT_BLOCK_ID.fetch_add(1, Ordering::Relaxed));
        self.pending_command = Some(command.to_string());
        let cmd = command.to_string();
        let core = Arc::clone(&self.core);
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { core.run_terminal_block(terminal_id, &cmd, &token) })
                .await;
            if let Err(error) = result {
                diag::best_effort(
                    "show command error",
                    this.update(cx, |this, cx| {
                        this.error_banner = Some(SharedString::from(error.to_string()));
                        cx.notify();
                    }),
                );
            }
        })
        .detach();
    }

    fn write_raw_to_pty(&self, bytes: &[u8], cx: &mut Context<Self>) {
        let Some(terminal_id) = self.terminal_id else {
            return;
        };
        let core = Arc::clone(&self.core);
        let payload = bytes.to_vec();
        cx.background_spawn(async move {
            diag::best_effort("write terminal", core.write_terminal(terminal_id, &payload));
        })
        .detach();
    }

    fn interrupt_running(&mut self, cx: &mut Context<Self>) {
        let Some(terminal_id) = self.terminal_id else {
            return;
        };
        let core = Arc::clone(&self.core);
        cx.background_spawn(async move {
            diag::best_effort("interrupt terminal", core.interrupt_terminal(terminal_id));
        })
        .detach();
    }

    fn clear_blocks(&mut self, cx: &mut Context<Self>) {
        self.blocks.retain(|b| b.running);
        self.restored_count = 0;
        self.persist_session_async(cx);
        cx.notify();
    }

    fn persist_session_sync(&self) {
        save_session(
            &self.core,
            self.project_id,
            self.tab_id,
            self.cwd.as_ref(),
            &self.blocks,
        );
    }

    fn persist_session_async(&self, cx: &mut Context<Self>) {
        let core = Arc::clone(&self.core);
        let project_id = self.project_id;
        let tab_id = self.tab_id;
        let cwd = self.cwd.to_string();
        let snapshot: Vec<crate::session::PersistedBlock> = self
            .blocks
            .iter()
            .rev()
            .take(crate::blocks::MAX_PERSISTED_BLOCKS)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .map(|b| {
                let tail_start = b
                    .raw_tail
                    .len()
                    .saturating_sub(crate::blocks::MAX_PERSISTED_TAIL_BYTES);
                crate::session::PersistedBlock {
                    command: b.command.to_string(),
                    cwd: b.cwd.to_string(),
                    exit_code: b.exit_code,
                    duration_ms: b.duration_ms,
                    tail: String::from_utf8_lossy(&b.raw_tail[tail_start..]).into_owned(),
                }
            })
            .collect();

        cx.background_spawn(async move {
            if !oxide_theme::AppStore::restore_session_enabled(&core) {
                return;
            }
            let payload = crate::session::PersistedTerminalSession {
                cwd: if cwd.is_empty() { None } else { Some(cwd) },
                blocks: snapshot,
            };
            let key = oxide_theme::storage_keys::terminal_session(
                &crate::session::session_context(project_id, tab_id),
            );
            oxide_theme::AppStore::set_json(&core, &key, &payload);
        })
        .detach();
    }

    fn resize_pty(&self, rows: u16, cols: u16, cx: &mut Context<Self>) {
        let Some(terminal_id) = self.terminal_id else {
            return;
        };
        let core = Arc::clone(&self.core);
        cx.background_spawn(async move {
            diag::best_effort(
                "resize terminal",
                core.resize_terminal(terminal_id, rows, cols),
            );
        })
        .detach();
    }

    fn handle_grid_key_down(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(active) = self.blocks.last().filter(|b| b.running) else {
            return;
        };
        let app_cursor = active
            .term
            .lock_recover()
            .mode()
            .contains(TermMode::APP_CURSOR);
        if let Some(bytes) = encode_key_event(event, app_cursor) {
            cx.stop_propagation();
            self.write_raw_to_pty(&bytes, cx);
        }
    }

    fn render_header(&self, tokens: &OxideTokens, cx: &mut Context<Self>) -> impl IntoElement {
        let running_cmd = self
            .blocks
            .last()
            .filter(|b| b.running)
            .map(|b| b.command.as_ref());
        let active_agent = running_cmd.and_then(detect_cli_agent);
        let icon = agent_icon(active_agent);
        let cwd_text = readable_cwd(self.cwd.as_ref());

        h_flex()
            .w_full()
            .h(px(36.0))
            .px_3()
            .gap_2()
            .items_center()
            .justify_between()
            .bg(tokens.surface)
            .border_b_1()
            .border_color(tokens.border)
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .min_w_0()
                    .flex_1()
                    .child(gpui_kit::component::Icon::new(icon).small().text_color(
                        if active_agent.is_some() {
                            tokens.accent_text
                        } else {
                            tokens.fg_muted
                        },
                    ))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui_kit::FontWeight::MEDIUM)
                            .text_color(tokens.fg)
                            .child(self.shell_name.clone()),
                    )
                    .when_some(active_agent, |this, agent| {
                        this.child(
                            StatusPill::new(agent_display_name(agent)).variant(PillVariant::Accent),
                        )
                    })
                    .child(
                        div()
                            .text_xs()
                            .font_family(tokens.appearance.terminal.family.clone())
                            .text_color(tokens.fg_muted)
                            .truncate()
                            .child(cwd_text),
                    ),
            )
            .child(
                h_flex()
                    .gap_1()
                    .items_center()
                    .child(
                        Button::new("term-clear")
                            .ghost()
                            .xsmall()
                            .icon(OxideIcon::Trash.lucide())
                            .tooltip("Clear blocks (Ctrl+L)")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.clear_blocks(cx);
                            })),
                    )
                    .child(
                        Button::new("term-new")
                            .ghost()
                            .xsmall()
                            .icon(OxideIcon::Add.lucide())
                            .tooltip("New terminal")
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.emit(TerminalEvent::RequestNewTerminal {
                                    project_id: this.project_id,
                                });
                            })),
                    )
                    .child(
                        Button::new("term-close")
                            .ghost()
                            .xsmall()
                            .icon(OxideIcon::Close.lucide())
                            .tooltip("Close terminal")
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.emit(TerminalEvent::RequestCloseTerminal {
                                    project_id: this.project_id,
                                    tab_id: this.tab_id,
                                });
                            })),
                    ),
            )
    }

    fn render_running_bar(
        &self,
        tokens: &OxideTokens,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        if !self.running_bar_visible || self.is_alt_screen {
            return None;
        }
        let active = self.blocks.last().filter(|b| b.running)?;

        Some(
            h_flex()
                .w_full()
                .px_3()
                .py_1p5()
                .gap_2()
                .items_center()
                .justify_between()
                .bg(tokens.elevated)
                .border_t_1()
                .border_color(tokens.border)
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .min_w_0()
                        .flex_1()
                        .child(Spinner::new().xsmall().color(tokens.accent_text))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(gpui_kit::FontWeight::MEDIUM)
                                .text_color(tokens.fg)
                                .child("Running"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_family(tokens.appearance.terminal.family.clone())
                                .text_color(tokens.fg_muted)
                                .truncate()
                                .child(active.command.clone()),
                        ),
                )
                .child(
                    Button::new("term-interrupt")
                        .danger()
                        .xsmall()
                        .label("Interrupt")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.interrupt_running(cx);
                        })),
                ),
        )
    }

    fn render_block(
        &self,
        block: &CommandBlock,
        tokens: &OxideTokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let failed = block.is_failed();
        let bg = if failed {
            tokens.ansi.failed_background
        } else {
            tokens.bg
        };
        let border_color = if failed {
            tokens.error.opacity(0.35)
        } else {
            tokens.border
        };

        let content_rows = if block.alt_screen {
            self.rows
        } else {
            block.content_lines().min(36)
        };

        let focus_handle = self.focus_handle.clone();
        let entity = cx.entity();
        let grid = TerminalGridElement::new(("term-grid", block.id), Arc::clone(&block.term))
            .fixed_rows(content_rows)
            .show_cursor(block.running)
            .failed_tint(failed)
            .on_focus(move |window, cx| {
                focus_handle.focus(window, cx);
            })
            .on_resize(move |rows, cols, cx| {
                entity.update(cx, |this, cx| {
                    this.cols = cols as usize;
                    this.rows = rows as usize;
                    this.resize_pty(rows, cols, cx);
                });
            });

        v_flex()
            .id(("term-block", block.id))
            .w_full()
            .rounded(px(8.0))
            .border_1()
            .border_color(border_color)
            .bg(bg)
            .overflow_hidden()
            .child(
                h_flex()
                    .w_full()
                    .px_2p5()
                    .py_1()
                    .gap_2()
                    .items_center()
                    .justify_between()
                    .bg(if failed {
                        tokens.ansi.failed_background
                    } else {
                        tokens.surface
                    })
                    .border_b_1()
                    .border_color(border_color)
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .min_w_0()
                            .flex_1()
                            .child(
                                div()
                                    .text_xs()
                                    .font_family(tokens.appearance.terminal.family.clone())
                                    .text_color(tokens.accent_text)
                                    .child("$"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_family(tokens.appearance.terminal.family.clone())
                                    .text_color(tokens.fg)
                                    .truncate()
                                    .child(block.command.clone()),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .when_some(block.duration_ms, |this, ms| {
                                this.child(
                                    div()
                                        .text_xs()
                                        .text_color(tokens.fg_faint)
                                        .child(format_duration(ms)),
                                )
                            })
                            .when_some(block.exit_code, |this, code| {
                                let variant = if code == 0 {
                                    PillVariant::Success
                                } else {
                                    PillVariant::Danger
                                };
                                this.child(StatusPill::new(format!("exit {code}")).variant(variant))
                            }),
                    ),
            )
            .child(div().w_full().px_2().py_1p5().child(grid))
    }
}

impl Render for TerminalWorkbench {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = OxideTokens::global(cx).clone();
        let focus_handle = self.focus_handle.clone();

        let mut root = v_flex()
            .id(("terminal-workbench", self.tab_id as u64))
            .size_full()
            .bg(tokens.bg)
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_grid_key_down))
            .on_drop::<FileDragPayload>(cx.listener(
                |this, payload: &FileDragPayload, window, cx| {
                    this.insert_paths(std::slice::from_ref(&payload.absolute_path), window, cx);
                },
            ))
            .on_drop::<ExternalPaths>(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                let collected: Vec<String> = paths
                    .paths()
                    .iter()
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect();
                this.insert_paths(&collected, window, cx);
            }))
            .child(self.render_header(&tokens, cx));

        if let Some(error) = &self.error_banner {
            root = root.child(
                ErrorBanner::new("terminal-error", error.clone()).on_dismiss(cx.listener(
                    |this, _, _, cx| {
                        this.error_banner = None;
                        cx.notify();
                    },
                )),
            );
        }

        if self.is_alt_screen
            && let Some(active) = self.blocks.last()
        {
            let entity = cx.entity();
            let grid = TerminalGridElement::new(("term-alt", active.id), Arc::clone(&active.term))
                .fill_viewport(true)
                .show_cursor(true)
                .on_focus(move |window, cx| {
                    focus_handle.focus(window, cx);
                })
                .on_resize(move |rows, cols, cx| {
                    entity.update(cx, |this, cx| {
                        this.cols = cols as usize;
                        this.rows = rows as usize;
                        this.resize_pty(rows, cols, cx);
                    });
                });

            return root.child(div().flex_1().min_h_0().w_full().child(grid));
        }

        let mut body = v_flex()
            .id("terminal-blocks-scroll")
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll_handle)
            .p_3()
            .gap_2();

        for (idx, block) in self.blocks.iter().enumerate() {
            if self.restored_count > 0 && idx == self.restored_count {
                body = body.child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .gap_2()
                        .py_1()
                        .child(div().flex_1().child(Divider))
                        .child(
                            div()
                                .text_xs()
                                .text_color(tokens.fg_faint)
                                .child("Restored session"),
                        )
                        .child(div().flex_1().child(Divider)),
                );
            }
            body = body.child(self.render_block(block, &tokens, cx));
        }

        root.child(body)
            .children(self.render_running_bar(&tokens, cx))
            .child(
                div()
                    .w_full()
                    .px_3()
                    .pb_3()
                    .pt_1()
                    .child(self.input.clone()),
            )
    }
}
