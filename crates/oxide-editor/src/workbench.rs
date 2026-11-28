use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants as _};
use gpui_kit::component::input::{Editor, EditorState, InputEvent, Position, TabSize};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Anchor, App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Task, Window, div, px, relative,
};
use oxide_core::{Core, LanguageTool, LockExt as _, diag};
use oxide_theme::{
    AppStore, EmptyState, ErrorBanner, LoadingSkeleton, OxideIcon, OxideTokens, PANEL_BAR_HEIGHT,
    STATUS_BAR_HEIGHT, SkeletonKind, storage_keys,
};

use crate::language::{language_display_name, lsp_language_for_highlighter};
use crate::language_popover::{
    LspServerStatus, render_language_popover, render_language_support_notice,
};
use crate::lsp::{
    DID_CHANGE_DEBOUNCE, LspManager, LspRequestSender, OxideLspProvider, PendingRequests,
    path_to_file_uri,
};
use crate::problems::{ProblemCounts, ProblemEntry, render_problems_drawer};
use crate::quick_open::{OnQuickOpenPick, QuickOpenState};
use crate::settings::CodeEditorSettings;
use crate::tabs::{OpenTabOutcome, TabManager};
use crate::{EditorEvent, ExternalLinkRequest};

struct TabEditor {
    state: Entity<EditorState>,
    lsp_sender: Arc<Mutex<Option<LspRequestSender>>>,
    _subscription: Subscription,
    _debounce_task: Task<()>,
}

/// Code editing workbench for a single Project.
pub struct CodeWorkbench {
    core: Arc<Core>,
    project_id: u32,
    project_root: String,
    focus_handle: FocusHandle,
    settings: CodeEditorSettings,
    tabs: TabManager,
    editors: HashMap<String, TabEditor>,
    lsp: LspManager,
    lsp_init_ids: HashMap<String, Option<u64>>,
    lsp_statuses: HashMap<String, LspServerStatus>,
    language_tools: Vec<LanguageTool>,
    dismissed_notices: HashSet<String>,
    installing_language: Option<String>,
    install_log: Option<SharedString>,
    problems_open: bool,
    quick_open: Entity<QuickOpenState>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<EditorEvent> for CodeWorkbench {}

impl Focusable for CodeWorkbench {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Drop for CodeWorkbench {
    fn drop(&mut self) {
        self.lsp.shutdown_all();
    }
}

impl CodeWorkbench {
    pub fn new(
        core: Arc<Core>,
        project_id: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        let project_root = core.checkout_path(project_id).unwrap_or_default();
        let settings = CodeEditorSettings::load(&core);
        let language_tools = core.language_tools();
        let mut dismissed_notices = HashSet::new();
        for tool in &language_tools {
            if AppStore::get_json::<bool>(&core, &storage_keys::language_dismissed(&tool.language))
                .unwrap_or(false)
            {
                dismissed_notices.insert(tool.language.clone());
            }
        }

        let self_weak = cx.weak_entity();
        let on_pick: OnQuickOpenPick = Rc::new(move |path, window, cx| {
            diag::best_effort(
                "quick open file",
                self_weak.update(cx, |workbench, cx| {
                    workbench.open_file(&path, false, window, cx);
                }),
            );
        });
        let quick_open =
            cx.new(|cx| QuickOpenState::new(Arc::clone(&core), project_id, on_pick, window, cx));

        let mut lsp = LspManager::new(Arc::clone(&core), project_root.clone());
        let weak_for_diag = cx.weak_entity();
        let weak_for_status = cx.weak_entity();
        lsp.set_handlers(
            Rc::new(move |rel_path, diags, cx| {
                diag::best_effort(
                    "lsp diagnostics update",
                    weak_for_diag.update(cx, |this, cx| {
                        if let Some(tab_editor) = this.editors.get(&rel_path) {
                            tab_editor.state.update(cx, |state, cx| {
                                let text = state.text().clone();
                                if let Some(set) = state.diagnostics_mut() {
                                    set.reset(&text);
                                    set.extend(diags);
                                }
                                cx.notify();
                            });
                        }
                        cx.notify();
                    }),
                );
            }),
            Rc::new(move |lsp_lang, status, cx| {
                diag::best_effort(
                    "lsp status update",
                    weak_for_status.update(cx, |this, cx| {
                        this.lsp_statuses.insert(lsp_lang.clone(), status.clone());
                        this.sync_lsp_senders(&lsp_lang, cx);
                        if status == LspServerStatus::Running {
                            this.send_did_open_for_language(&lsp_lang, cx);
                        }
                        cx.notify();
                    }),
                );
            }),
        );

        Self {
            core,
            project_id,
            project_root,
            focus_handle,
            settings,
            tabs: TabManager::new(),
            editors: HashMap::new(),
            lsp,
            lsp_init_ids: HashMap::new(),
            lsp_statuses: HashMap::new(),
            language_tools,
            dismissed_notices,
            installing_language: None,
            install_log: None,
            problems_open: false,
            quick_open,
            _subscriptions: Vec::new(),
        }
    }

    pub fn has_open_tabs(&self) -> bool {
        !self.tabs.is_empty()
    }

    pub fn reload_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings = CodeEditorSettings::load(&self.core);
        for tab_editor in self.editors.values() {
            let settings = self.settings.clone();
            tab_editor.state.update(cx, |state, cx| {
                apply_settings_to_editor(state, &settings, window, cx);
            });
        }
        cx.notify();
    }

    pub fn open_quick_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.quick_open.update(cx, |qo, cx| {
            qo.show(window, cx);
        });
        cx.notify();
    }

    pub fn open_file(
        &mut self,
        path: &str,
        preview: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let was_empty = self.tabs.is_empty();
        let outcome = self.tabs.open_tab(path.to_string(), preview);

        match outcome {
            OpenTabOutcome::Existing { .. } => {
                if let Some(tab_editor) = self.editors.get(path) {
                    tab_editor.state.focus_handle(cx).focus(window, cx);
                }
                cx.notify();
                return;
            }
            OpenTabOutcome::ReplacedPreview { replaced_path, .. } => {
                self.cleanup_closed_tab(&replaced_path, cx);
            }
            OpenTabOutcome::Inserted { .. } => {}
        }

        if was_empty {
            cx.emit(EditorEvent::OpenTabsChanged {
                project_id: self.project_id,
                has_open_tabs: true,
            });
        }

        self.create_tab_editor(path, window, cx);
        self.load_file_contents(path.to_string(), window, cx);
        cx.notify();
    }

    pub fn save_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(path) = self.tabs.active_tab().map(|t| t.path.clone()) {
            self.save_file(&path, window, cx);
        }
    }

    pub fn save_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dirty_paths: Vec<String> = self
            .tabs
            .tabs()
            .iter()
            .filter(|t| t.dirty && !t.binary && !t.truncated)
            .map(|t| t.path.clone())
            .collect();
        for path in dirty_paths {
            self.save_file(&path, window, cx);
        }
    }

    fn create_tab_editor(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        let lang = self
            .tabs
            .get(path)
            .map(|t| t.language.clone())
            .unwrap_or_else(|| SharedString::from("text"));
        let settings = self.settings.clone();
        let lsp_sender: Arc<Mutex<Option<LspRequestSender>>> = Arc::new(Mutex::new(None));
        if let Some(lsp_lang) = lsp_language_for_highlighter(&lang) {
            *lsp_sender.lock_recover() = self.lsp.server_handle_for(lsp_lang);
        }

        let provider = Rc::new(OxideLspProvider {
            project_root: self.project_root.clone(),
            relative_path: path.to_string(),
            lsp_language: lsp_language_for_highlighter(&lang)
                .unwrap_or("")
                .to_string(),
            sender: Arc::clone(&lsp_sender),
        });

        let editor_state = cx.new(|cx| {
            let mut state = EditorState::new(window, cx)
                .language(lang.clone())
                .line_number(settings.line_numbers)
                .soft_wrap(settings.word_wrap)
                .auto_close(true)
                .smart_indent(settings.auto_indent)
                .tab_size(TabSize {
                    tab_size: settings.tab_size,
                    hard_tabs: !settings.insert_spaces,
                })
                .searchable(true);
            let lsp = state.lsp_mut();
            lsp.completion_provider = Some(provider.clone());
            lsp.hover_provider = Some(provider.clone());
            lsp.definition_provider = Some(provider);
            state
        });

        let path_owned = path.to_string();
        let sub = cx.subscribe_in(
            &editor_state,
            window,
            move |this, state, event: &InputEvent, _, cx| {
                if let InputEvent::Change = event {
                    let current_text = state.read(cx).value().to_string();
                    this.handle_editor_change(&path_owned, current_text, cx);
                }
            },
        );

        self.editors.insert(
            path.to_string(),
            TabEditor {
                state: editor_state,
                lsp_sender,
                _subscription: sub,
                _debounce_task: Task::ready(()),
            },
        );
    }

    fn handle_editor_change(&mut self, path: &str, current_text: String, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(path) else {
            return;
        };
        if tab.loading || tab.binary || tab.truncated {
            return;
        }
        let is_dirty = current_text != tab.saved_snapshot;
        let was_dirty = tab.dirty;
        let was_preview = tab.preview;

        self.tabs.mark_dirty(path, is_dirty);

        if is_dirty != was_dirty {
            self.core
                .set_editor_dirty(format!("{}:{path}", self.project_id), is_dirty);
            cx.emit(EditorEvent::DirtyCountChanged {
                project_id: self.project_id,
                dirty_count: self.tabs.dirty_count(),
            });
        }

        if let Some(lang) = self.tabs.get(path).map(|t| t.language.clone())
            && let Some(lsp_lang) = lsp_language_for_highlighter(&lang)
        {
            let lsp_lang = lsp_lang.to_string();
            let path_owned = path.to_string();
            let task = cx.spawn(async move |this, cx| {
                cx.background_executor().timer(DID_CHANGE_DEBOUNCE).await;
                diag::best_effort(
                    "lsp did_change",
                    this.update(cx, |this, cx| {
                        this.lsp.did_change(&lsp_lang, &path_owned, &current_text);
                        cx.notify();
                    }),
                );
            });
            if let Some(tab_editor) = self.editors.get_mut(path) {
                tab_editor._debounce_task = task;
            }
        }

        if is_dirty != was_dirty || was_preview {
            cx.notify();
        }
    }

    fn load_file_contents(&mut self, path: String, window: &mut Window, cx: &mut Context<Self>) {
        let core = Arc::clone(&self.core);
        let project_id = self.project_id;
        let path_bg = path.clone();

        if let Some(tab) = self.tabs.get_mut(&path) {
            tab.loading = true;
            tab.error = None;
            tab.binary = false;
            tab.truncated = false;
        }
        cx.notify();

        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { core.read_file(project_id, &path_bg) })
                .await;

            diag::best_effort(
                "load file contents",
                this.update_in(cx, |this, window, cx| {
                    let Some(tab) = this.tabs.get_mut(&path) else {
                        return;
                    };
                    tab.loading = false;
                    match result {
                        Ok(content) => {
                            if content.binary {
                                tab.binary = true;
                                tab.error = Some(SharedString::from(
                                    "Binary files cannot be edited in the Code workspace.",
                                ));
                            } else if content.truncated {
                                tab.truncated = true;
                                tab.error = Some(SharedString::from(
                                    "Files larger than 1 MiB cannot be edited safely here.",
                                ));
                            } else {
                                tab.saved_snapshot = content.content.clone();
                                tab.dirty = false;
                                tab.error = None;
                                let lang = tab.language.clone();
                                if let Some(tab_editor) = this.editors.get(&path) {
                                    tab_editor.state.update(cx, |state, cx| {
                                        state.set_value(&content.content, window, cx);
                                        state.set_highlighter(lang.clone(), cx);
                                        state.focus_handle(cx).focus(window, cx);
                                    });
                                }
                                if let Some(lsp_lang) = lsp_language_for_highlighter(&lang) {
                                    this.maybe_start_lsp(lsp_lang, cx);
                                    this.lsp.did_open(lsp_lang, &path, &content.content, &lang);
                                }
                            }
                        }
                        Err(err) => {
                            tab.error = Some(SharedString::from(err.to_string()));
                        }
                    }
                    cx.notify();
                }),
            );
        })
        .detach();
    }

    fn save_file(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(path) else {
            return;
        };
        if tab.binary || tab.truncated || tab.loading {
            return;
        }
        let Some(tab_editor) = self.editors.get(path) else {
            return;
        };
        let content = tab_editor.state.read(cx).value().to_string();
        let expected = tab.saved_snapshot.clone();
        let lang = tab.language.clone();
        let core = Arc::clone(&self.core);
        let project_id = self.project_id;
        let path_owned = path.to_string();
        let path_bg = path_owned.clone();
        let content_bg = content.clone();

        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { core.write_file(project_id, &path_bg, &expected, &content_bg) })
                .await;

            diag::best_effort(
                "save file",
                this.update_in(cx, |this, _, cx| {
                    match result {
                        Ok(()) => {
                            if let Some(tab) = this.tabs.get_mut(&path_owned) {
                                tab.saved_snapshot = content.clone();
                                tab.dirty = false;
                                tab.error = None;
                            }
                            this.core.set_editor_dirty(
                                format!("{}:{path_owned}", this.project_id),
                                false,
                            );
                            cx.emit(EditorEvent::DirtyCountChanged {
                                project_id: this.project_id,
                                dirty_count: this.tabs.dirty_count(),
                            });
                            if let Some(lsp_lang) = lsp_language_for_highlighter(&lang) {
                                this.lsp.did_save(lsp_lang, &path_owned, &content);
                            }
                        }
                        Err(err) => {
                            if let Some(tab) = this.tabs.get_mut(&path_owned) {
                                tab.error = Some(SharedString::from(err.to_string()));
                            }
                        }
                    }
                    cx.notify();
                }),
            );
        })
        .detach();
    }

    fn request_close_tab(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(path) else {
            return;
        };
        if !tab.dirty {
            self.force_close_tab(path, cx);
            return;
        }

        let file_name = tab.name.clone();
        let path_for_save = path.to_string();
        let path_for_discard = path.to_string();
        let weak_save = cx.weak_entity();
        let weak_discard = cx.weak_entity();

        window.open_alert_dialog(cx, move |alert, _, _| {
            let path_for_save = path_for_save.clone();
            let path_for_discard = path_for_discard.clone();
            let weak_save = weak_save.clone();
            let weak_discard = weak_discard.clone();

            alert
                .confirm()
                .title(format!("Keep your changes to \"{file_name}\"?"))
                .description("Your changes will be lost if you don't save them.")
                .ok_text("Save")
                .ok_variant(ButtonVariant::Primary)
                .cancel_text("Don't Save")
                .on_ok(move |_, window, cx| {
                    diag::best_effort(
                        "save and close tab",
                        weak_save.update(cx, |this, cx| {
                            this.save_file(&path_for_save, window, cx);
                            this.force_close_tab(&path_for_save, cx);
                        }),
                    );
                    true
                })
                .on_cancel(move |_, _, cx| {
                    diag::best_effort(
                        "discard and close tab",
                        weak_discard.update(cx, |this, cx| {
                            this.force_close_tab(&path_for_discard, cx);
                        }),
                    );
                    true
                })
        });
    }

    fn force_close_tab(&mut self, path: &str, cx: &mut Context<Self>) {
        if self.tabs.close_tab(path).is_some() {
            self.cleanup_closed_tab(path, cx);
            if self.tabs.is_empty() {
                cx.emit(EditorEvent::OpenTabsChanged {
                    project_id: self.project_id,
                    has_open_tabs: false,
                });
            }
            cx.notify();
        }
    }

    fn cleanup_closed_tab(&mut self, path: &str, cx: &mut Context<Self>) {
        self.editors.remove(path);
        self.core
            .set_editor_dirty(format!("{}:{path}", self.project_id), false);
        cx.emit(EditorEvent::DirtyCountChanged {
            project_id: self.project_id,
            dirty_count: self.tabs.dirty_count(),
        });
        for lsp_lang in ["python", "rust", "cpp", "typescript"] {
            self.lsp.did_close(lsp_lang, path);
        }
    }

    fn maybe_start_lsp(&mut self, lsp_language: &str, cx: &mut Context<Self>) {
        let status = self
            .lsp_statuses
            .get(lsp_language)
            .cloned()
            .unwrap_or(LspServerStatus::Stopped);
        if matches!(status, LspServerStatus::Starting | LspServerStatus::Running) {
            return;
        }
        let is_installed = self
            .language_tools
            .iter()
            .find(|t| t.language == lsp_language)
            .is_some_and(|t| t.installed);
        if !is_installed {
            self.lsp_statuses
                .insert(lsp_language.to_string(), LspServerStatus::NotInstalled);
            return;
        }

        self.start_lsp_session(lsp_language.to_string(), cx);
    }

    fn start_lsp_session(&mut self, lsp_language: String, cx: &mut Context<Self>) {
        self.lsp_statuses
            .insert(lsp_language.clone(), LspServerStatus::Starting);
        let core = Arc::clone(&self.core);
        let project_id = self.project_id;
        let lang_bg = lsp_language.clone();

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { core.start_language_server(project_id, &lang_bg) })
                .await;

            diag::best_effort(
                "start lsp session",
                this.update(cx, |this, cx| match result {
                    Ok((summary, receiver)) => {
                        let (tx, rx) = async_channel::bounded::<String>(256);
                        std::thread::spawn(move || {
                            while let Ok(msg) = receiver.recv() {
                                if tx.send_blocking(msg).is_err() {
                                    break;
                                }
                            }
                        });
                        let pending: PendingRequests = Arc::new(Mutex::new(HashMap::new()));
                        let init_id = this
                            .lsp
                            .send_initialize(summary.id, &summary.initialization_options);
                        this.lsp_init_ids.insert(lsp_language.clone(), init_id);

                        let lang_loop = lsp_language.clone();
                        let reader_task = cx.spawn(async move |this, cx| {
                            while let Ok(raw) = rx.recv().await {
                                let should_continue = this
                                    .update(cx, |this, cx| {
                                        let init_id =
                                            this.lsp_init_ids.get(&lang_loop).copied().flatten();
                                        this.lsp
                                            .handle_server_message(&lang_loop, &raw, init_id, cx);
                                    })
                                    .is_ok();
                                if !should_continue {
                                    break;
                                }
                            }
                        });

                        this.lsp.install_session(
                            lsp_language.clone(),
                            summary.id,
                            pending,
                            reader_task,
                        );
                    }
                    Err(err) => {
                        let msg = err.to_string();
                        let status = if msg.contains("not installed") {
                            LspServerStatus::NotInstalled
                        } else {
                            LspServerStatus::Error(SharedString::from(msg))
                        };
                        this.lsp_statuses.insert(lsp_language, status);
                        cx.notify();
                    }
                }),
            );
        })
        .detach();
    }

    fn sync_lsp_senders(&self, lsp_language: &str, cx: &mut App) {
        let handle = self.lsp.server_handle_for(lsp_language);
        for tab in self.tabs.tabs() {
            if lsp_language_for_highlighter(&tab.language) == Some(lsp_language)
                && let Some(editor) = self.editors.get(&tab.path)
            {
                *editor.lsp_sender.lock_recover() = handle.clone();
                let _ = cx;
            }
        }
    }

    fn send_did_open_for_language(&mut self, lsp_language: &str, cx: &App) {
        let open_files: Vec<(String, String, String)> = self
            .tabs
            .tabs()
            .iter()
            .filter(|t| {
                !t.loading
                    && !t.binary
                    && !t.truncated
                    && lsp_language_for_highlighter(&t.language) == Some(lsp_language)
            })
            .filter_map(|t| {
                let text = self
                    .editors
                    .get(&t.path)?
                    .state
                    .read(cx)
                    .value()
                    .to_string();
                Some((t.path.clone(), text, t.language.to_string()))
            })
            .collect();

        for (path, text, lang) in open_files {
            self.lsp.did_open(lsp_language, &path, &text, &lang);
        }
    }

    fn install_language_support(&mut self, lsp_language: String, cx: &mut Context<Self>) {
        if self.installing_language.is_some() {
            return;
        }
        self.installing_language = Some(lsp_language.clone());
        self.install_log = Some(SharedString::from("Starting installation…"));
        cx.notify();

        let (tx, rx) = async_channel::bounded::<String>(64);
        let core = Arc::clone(&self.core);
        let lang_bg = lsp_language.clone();

        cx.spawn(async move |this, cx| {
            let install_task = cx.background_executor().spawn(async move {
                core.install_language_support(&lang_bg, |line| {
                    diag::best_effort("install language log send", tx.try_send(line.to_string()));
                })
            });

            loop {
                while let Ok(line) = rx.try_recv() {
                    diag::best_effort(
                        "install language log update",
                        this.update(cx, |this, cx| {
                            this.install_log = Some(SharedString::from(line));
                            cx.notify();
                        }),
                    );
                }
                if install_task.is_ready() {
                    break;
                }
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(80))
                    .await;
            }

            let result = install_task.await;
            diag::best_effort(
                "install language finish",
                this.update(cx, |this, cx| {
                    this.installing_language = None;
                    this.language_tools = this.core.language_tools();
                    match result {
                        Ok(_) => {
                            this.install_log = None;
                            this.start_lsp_session(lsp_language, cx);
                        }
                        Err(err) => {
                            this.lsp_statuses.insert(
                                lsp_language,
                                LspServerStatus::Error(SharedString::from(err.to_string())),
                            );
                        }
                    }
                    cx.notify();
                }),
            );
        })
        .detach();
    }

    fn dismiss_language_notice(&mut self, lsp_language: String, cx: &mut Context<Self>) {
        self.dismissed_notices.insert(lsp_language.clone());
        let core = Arc::clone(&self.core);
        cx.background_executor()
            .spawn(async move {
                AppStore::set_json(
                    &core,
                    &storage_keys::language_dismissed(&lsp_language),
                    &true,
                );
            })
            .detach();
        cx.notify();
    }

    fn set_active_language(&mut self, lang_id: &'static str, cx: &mut Context<Self>) {
        let Some(path) = self.tabs.active_tab().map(|t| t.path.clone()) else {
            return;
        };
        if let Some(tab) = self.tabs.get_mut(&path) {
            tab.language = SharedString::from(lang_id);
        }
        if let Some(editor) = self.editors.get(&path) {
            editor.state.update(cx, |state, cx| {
                state.set_highlighter(lang_id, cx);
            });
        }
        if let Some(lsp_lang) = lsp_language_for_highlighter(lang_id) {
            self.maybe_start_lsp(lsp_lang, cx);
        }
        cx.notify();
    }

    fn jump_to_problem(
        &mut self,
        entry: &ProblemEntry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_file(&entry.path, false, window, cx);
        if let Some(editor) = self.editors.get(&entry.path) {
            let pos = Position::new(entry.line, entry.column);
            editor.state.update(cx, |state, cx| {
                state.set_cursor_position(pos, window, cx);
                state.focus_handle(cx).focus(window, cx);
            });
        }
    }

    fn render_tab_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = OxideTokens::global(cx);
        let active_ix = self.tabs.active_index();
        let all_tabs: Vec<(usize, String, SharedString, bool)> = self
            .tabs
            .tabs()
            .iter()
            .enumerate()
            .map(|(ix, t)| (ix, t.path.clone(), t.name.clone(), t.dirty))
            .collect();
        let self_for_menu = cx.entity();

        h_flex()
            .w_full()
            .h(px(PANEL_BAR_HEIGHT))
            .bg(tokens.surface)
            .border_b_1()
            .border_color(tokens.border)
            .items_center()
            .child(
                h_flex()
                    .id("editor-tabs-scroll")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_x_scroll()
                    .items_center()
                    .children(self.tabs.tabs().iter().enumerate().map(|(ix, tab)| {
                        let is_active = active_ix == Some(ix);
                        let path_select = tab.path.clone();
                        let path_close = tab.path.clone();
                        let self_select = cx.entity();
                        let self_close = cx.entity();

                        h_flex()
                            .id(gpui_kit::ElementId::Name(SharedString::from(format!(
                                "editor-tab-{}",
                                tab.path
                            ))))
                            .h_full()
                            .px_3()
                            .gap_2()
                            .items_center()
                            .border_r_1()
                            .border_color(tokens.border)
                            .cursor_pointer()
                            .when(is_active, |s| s.bg(tokens.bg))
                            .when(!is_active, |s| s.hover(|h| h.bg(tokens.elevated)))
                            .on_click(move |ev, window, cx| {
                                self_select.update(cx, |this, cx| {
                                    this.tabs.select(ix);
                                    if ev.click_count() >= 2 {
                                        this.tabs.promote_tab(&path_select);
                                    }
                                    if let Some(editor) = this.editors.get(&path_select) {
                                        editor.state.focus_handle(cx).focus(window, cx);
                                    }
                                    cx.notify();
                                });
                            })
                            .child(
                                div()
                                    .text_xs()
                                    .whitespace_nowrap()
                                    .when(tab.preview, |s| s.italic())
                                    .text_color(if is_active {
                                        tokens.fg_bright
                                    } else {
                                        tokens.fg_muted
                                    })
                                    .child(tab.name.clone()),
                            )
                            .when(tab.dirty, |row| {
                                row.child(div().size(px(6.0)).rounded_full().bg(tokens.accent_text))
                            })
                            .child(
                                Button::new(gpui_kit::ElementId::Name(SharedString::from(
                                    format!("close-tab-{}", tab.path),
                                )))
                                .ghost()
                                .xsmall()
                                .icon(OxideIcon::Close.lucide())
                                .on_click(
                                    move |_, window, cx| {
                                        cx.stop_propagation();
                                        self_close.update(cx, |this, cx| {
                                            this.request_close_tab(&path_close, window, cx);
                                        });
                                    },
                                ),
                            )
                    })),
            )
            .child(
                h_flex().px_1p5().gap_1().items_center().child(
                    Button::new("all-open-files-btn")
                        .ghost()
                        .xsmall()
                        .icon(OxideIcon::ChevronDown.lucide())
                        .tooltip("All open files")
                        .dropdown_menu_with_anchor(Anchor::TopRight, move |mut menu, _, _| {
                            for (ix, path, name, dirty) in &all_tabs {
                                let label = if *dirty {
                                    format!("● {name} — {path}")
                                } else {
                                    format!("{name} — {path}")
                                };
                                let self_pick = self_for_menu.clone();
                                let ix = *ix;
                                let checked = active_ix == Some(ix);
                                menu =
                                    menu.item(PopupMenuItem::new(label).checked(checked).on_click(
                                        move |_, _, cx| {
                                            self_pick.update(cx, |this, cx| {
                                                this.tabs.select(ix);
                                                cx.notify();
                                            });
                                        },
                                    ));
                            }
                            menu
                        }),
                ),
            )
    }

    fn render_status_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = OxideTokens::global(cx);
        let problems = self.lsp.all_problems();
        let counts = ProblemCounts::from_entries(&problems);

        let (line, col, active_lang) = if let Some(tab) = self.tabs.active_tab() {
            let pos = self
                .editors
                .get(&tab.path)
                .map(|e| e.state.read(cx).cursor_position())
                .unwrap_or_default();
            (pos.line + 1, pos.character + 1, tab.language.clone())
        } else {
            (1, 1, SharedString::from("text"))
        };

        let lsp_lang = lsp_language_for_highlighter(&active_lang);
        let lsp_status = lsp_lang
            .and_then(|l| self.lsp_statuses.get(l).cloned())
            .unwrap_or(LspServerStatus::Stopped);
        let tool = lsp_lang.and_then(|l| {
            self.language_tools
                .iter()
                .find(|t| t.language == l)
                .cloned()
        });

        let self_install = cx.entity();
        let self_restart = cx.entity();
        let self_lang = cx.entity();

        h_flex()
            .w_full()
            .h(px(STATUS_BAR_HEIGHT))
            .px_2p5()
            .bg(tokens.surface)
            .border_t_1()
            .border_color(tokens.border)
            .items_center()
            .justify_between()
            .child(
                h_flex().gap_2().items_center().child(
                    Button::new("status-problems-toggle")
                        .ghost()
                        .xsmall()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.problems_open = !this.problems_open;
                            cx.notify();
                        }))
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .child(
                                    h_flex()
                                        .gap_1()
                                        .items_center()
                                        .child(OxideIcon::CircleX.icon().xsmall().text_color(
                                            if counts.errors > 0 {
                                                tokens.error
                                            } else {
                                                tokens.fg_muted
                                            },
                                        ))
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(tokens.fg_muted)
                                                .child(counts.errors.to_string()),
                                        ),
                                )
                                .child(
                                    h_flex()
                                        .gap_1()
                                        .items_center()
                                        .child(OxideIcon::Warning.icon().xsmall().text_color(
                                            if counts.warnings > 0 {
                                                tokens.warning
                                            } else {
                                                tokens.fg_muted
                                            },
                                        ))
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(tokens.fg_muted)
                                                .child(counts.warnings.to_string()),
                                        ),
                                ),
                        ),
                ),
            )
            .child(
                h_flex()
                    .gap_3()
                    .items_center()
                    .when(self.has_open_tabs(), |row| {
                        row.child(
                            div()
                                .text_xs()
                                .text_color(tokens.fg_muted)
                                .child(format!("Ln {line}, Col {col}")),
                        )
                    })
                    .child(render_language_popover(
                        active_lang,
                        lsp_status,
                        tool,
                        self.installing_language.is_some(),
                        self.install_log.clone(),
                        Rc::new(move |lang, _, cx| {
                            self_install.update(cx, |this, cx| {
                                this.install_language_support(lang, cx);
                            });
                        }),
                        Rc::new(move |lang, _, cx| {
                            self_restart.update(cx, |this, cx| {
                                this.lsp.stop_server(&lang, cx);
                                this.start_lsp_session(lang, cx);
                            });
                        }),
                        Rc::new(move |lang_id, _, cx| {
                            self_lang.update(cx, |this, cx| {
                                this.set_active_language(lang_id, cx);
                            });
                        }),
                        cx,
                    )),
            )
    }
}

impl Render for CodeWorkbench {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = OxideTokens::global(cx);
        let bg = tokens.bg;
        let code_font = tokens.appearance.code.family.clone();
        let code_size = tokens.appearance.code.size as f32;
        let active_tab = self.tabs.active_tab().cloned();
        let active_lsp_lang = active_tab
            .as_ref()
            .and_then(|t| lsp_language_for_highlighter(&t.language));
        let show_notice = active_lsp_lang.and_then(|lsp_lang| {
            let status = self
                .lsp_statuses
                .get(lsp_lang)
                .cloned()
                .unwrap_or(LspServerStatus::Stopped);
            if status == LspServerStatus::NotInstalled && !self.dismissed_notices.contains(lsp_lang)
            {
                Some(lsp_lang.to_string())
            } else {
                None
            }
        });

        let problems = if self.problems_open {
            self.lsp.all_problems()
        } else {
            Vec::new()
        };

        let self_for_problems = cx.entity();
        let self_for_problems_close = cx.entity();
        let self_for_qo_pick = cx.entity();
        let self_for_qo_dismiss = cx.entity();
        let qo_open = self.quick_open.read(cx).is_open();

        v_flex()
            .track_focus(&self.focus_handle)
            .relative()
            .size_full()
            .bg(bg)
            .when(self.has_open_tabs(), |root| {
                root.child(self.render_tab_bar(cx))
            })
            .when_some(show_notice, |root, lsp_lang| {
                let tool = self.language_tools.iter().find(|t| t.language == lsp_lang);
                let installing = self.installing_language.as_deref() == Some(lsp_lang.as_str());
                let self_install = cx.entity();
                let self_dismiss = cx.entity();
                let lang_for_install = lsp_lang.clone();
                let lang_for_dismiss = lsp_lang.clone();
                root.child(render_language_support_notice(
                    &lsp_lang,
                    tool,
                    installing,
                    self.install_log.as_deref(),
                    Rc::new(move |_, cx| {
                        self_install.update(cx, |this, cx| {
                            this.install_language_support(lang_for_install.clone(), cx);
                        });
                    }),
                    Rc::new(move |_, cx| {
                        self_dismiss.update(cx, |this, cx| {
                            this.dismiss_language_notice(lang_for_dismiss.clone(), cx);
                        });
                    }),
                    cx,
                ))
            })
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .when(active_tab.is_none(), |area| {
                        area.child(
                            EmptyState::new("Your Project, open for editing.")
                                .icon(OxideIcon::Code)
                                .description(
                                    "Open a file from the Files panel or search with Quick Open.",
                                )
                                .action(
                                    Button::new("welcome-find-file")
                                        .primary()
                                        .small()
                                        .icon(OxideIcon::Search.lucide())
                                        .label("Find file")
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.open_quick_open(window, cx);
                                        })),
                                ),
                        )
                    })
                    .when_some(active_tab, |area, tab| {
                        let tab_path = tab.path.clone();
                        let reload_path = tab.path.clone();
                        let self_reload = cx.entity();

                        area.child(
                            v_flex()
                                .size_full()
                                .when_some(tab.error.clone(), |col, err| {
                                    col.child(
                                        h_flex()
                                            .w_full()
                                            .items_center()
                                            .child(div().flex_1().min_w_0().child(
                                                ErrorBanner::new(
                                                    gpui_kit::ElementId::Name(SharedString::from(
                                                        format!("editor-err-{tab_path}"),
                                                    )),
                                                    err,
                                                ),
                                            ))
                                            .child(
                                                div().pr_2().child(
                                                    Button::new("editor-reload-disk")
                                                        .outline()
                                                        .xsmall()
                                                        .label("Reload from disk")
                                                        .on_click(move |_, window, cx| {
                                                            self_reload.update(cx, |this, cx| {
                                                                this.load_file_contents(
                                                                    reload_path.clone(),
                                                                    window,
                                                                    cx,
                                                                );
                                                            });
                                                        }),
                                                ),
                                            ),
                                    )
                                })
                                .child(
                                    div()
                                        .flex_1()
                                        .min_h_0()
                                        .w_full()
                                        .when(tab.loading, |box_| {
                                            box_.child(LoadingSkeleton::new(SkeletonKind::Code))
                                        })
                                        .when(
                                            !tab.loading && !tab.binary && !tab.truncated,
                                            |box_| {
                                                box_.when_some(
                                                    self.editors.get(&tab.path),
                                                    |box_, editor| {
                                                        let _ =
                                                            language_display_name(&tab.language);
                                                        box_.child(
                                                            Editor::new(&editor.state)
                                                                .size_full()
                                                                .appearance(false)
                                                                .bordered(false)
                                                                .font_family(code_font.clone())
                                                                .text_size(px(code_size))
                                                                .line_height(relative(
                                                                    self.settings.line_height,
                                                                )),
                                                        )
                                                    },
                                                )
                                            },
                                        ),
                                ),
                        )
                    }),
            )
            .when(self.problems_open, |root| {
                let on_select: crate::problems::OnProblemSelect =
                    Rc::new(move |entry, window, cx| {
                        self_for_problems.update(cx, |this, cx| {
                            this.jump_to_problem(entry, window, cx);
                        });
                    });
                let on_close: crate::problems::OnProblemsClose = Rc::new(move |_, cx| {
                    self_for_problems_close.update(cx, |this, cx| {
                        this.problems_open = false;
                        cx.notify();
                    });
                });
                root.child(render_problems_drawer(&problems, &on_select, on_close, cx))
            })
            .child(self.render_status_bar(cx))
            .when(qo_open, |root| {
                let qo_entity = self.quick_open.clone();
                let qo = self.quick_open.read(cx);
                let on_pick: OnQuickOpenPick = Rc::new(move |path, window, cx| {
                    self_for_qo_pick.update(cx, |this, cx| {
                        this.open_file(&path, false, window, cx);
                    });
                });
                root.child(qo.render_overlay(
                    &qo_entity,
                    &on_pick,
                    Rc::new(move |_, cx| {
                        self_for_qo_dismiss.update(cx, |this, cx| {
                            this.quick_open.update(cx, |qo, cx| qo.hide(cx));
                        });
                    }),
                    cx,
                ))
            })
    }
}

fn apply_settings_to_editor(
    state: &mut EditorState,
    settings: &CodeEditorSettings,
    window: &mut Window,
    cx: &mut Context<EditorState>,
) {
    state.set_line_number(settings.line_numbers, window, cx);
    state.set_soft_wrap(settings.word_wrap, window, cx);
    state.set_smart_indent(settings.auto_indent, window, cx);
    state.set_tab_size(
        TabSize {
            tab_size: settings.tab_size,
            hard_tabs: !settings.insert_spaces,
        },
        cx,
    );
}

#[allow(dead_code)]
fn _assert_external_link_type(_: ExternalLinkRequest) {
    let _ = path_to_file_uri("", "");
    diag::best_effort("noop", Ok::<(), oxide_core::Error>(()));
}
