use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{ActiveTheme as _, Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::{
    AnyElement, AppContext as _, Context, Entity, FocusHandle, Focusable, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, Styled as _, Subscription, Window, div,
    prelude::FluentBuilder as _, px,
};
use oxide_core::{Core, diag};
use oxide_editor::{CodeWorkbench, EditorEvent, FilesPanel, FilesPanelEvent};
use oxide_github::{GithubSurfaceEvent, IssuesSurface, PullRequestPanel};
use oxide_settings::{
    NativeUpdater, ProjectPalette, ProjectPaletteEvent, SettingsEvent, SettingsView, UpdateButton,
    UpdateButtonEvent,
};
use oxide_terminal::{TerminalEvent, TerminalWorkbench};
use oxide_theme::{
    EmptyState, ExternalLinkRequest, FileDragPayload, OxideIcon, OxideTokens, PANEL_BAR_HEIGHT,
    SurfaceKind, apply_oxide_theme,
};

use crate::actions::{
    CloseTerminal, CloseWindow, NewTerminal, NextTerminal, OpenFiles, OpenIssues,
    OpenProjectPalette, OpenPullRequests, OpenSettings, PreviousTerminal, QuitApp, SaveAllFiles,
    SaveFile, ToggleMaximizeHalf, ToggleSidebar, ToggleTools, bind_all_shortcuts,
};
use crate::layout::{SplitHalf, SplitLayout, SplitMode, compute_panel_layout, resolve_split_mode};
use crate::sidebar::{SidebarCallbacks, render_sidebar};
use crate::state::{SidebarView, WorkbenchState};
use crate::titlebar::{TitlebarProps, render_titlebar};

pub struct OxideWorkbench {
    state: WorkbenchState,
    updater: Arc<NativeUpdater>,
    update_button: Entity<UpdateButton>,
    settings_view: Option<Entity<SettingsView>>,
    palette: Option<Entity<ProjectPalette>>,
    palette_open: bool,
    terminal_views: HashMap<(u32, u32), Entity<TerminalWorkbench>>,
    code_views: HashMap<u32, Entity<CodeWorkbench>>,
    files_panels: HashMap<u32, Entity<FilesPanel>>,
    issues_surfaces: HashMap<u32, Entity<IssuesSurface>>,
    pr_surfaces: HashMap<u32, Entity<PullRequestPanel>>,
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl OxideWorkbench {
    pub fn new(
        core: Arc<Core>,
        updater: Arc<NativeUpdater>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let state = WorkbenchState::load(Arc::clone(&core));
        let focus_handle = cx.focus_handle().tab_stop(true);
        let update_button = cx.new(|cx| UpdateButton::new(core, Arc::clone(&updater), window, cx));
        let sub = cx.subscribe_in(
            &update_button,
            window,
            |this, _, event: &UpdateButtonEvent, window, cx| match event {
                UpdateButtonEvent::ExternalLink(req) => this.confirm_external_link(req, window, cx),
                UpdateButtonEvent::RequestRestart => this.request_quit(window, cx),
            },
        );
        Self {
            state,
            updater,
            update_button,
            settings_view: None,
            palette: None,
            palette_open: false,
            terminal_views: HashMap::new(),
            code_views: HashMap::new(),
            files_panels: HashMap::new(),
            issues_surfaces: HashMap::new(),
            pr_surfaces: HashMap::new(),
            focus_handle,
            _subscriptions: vec![sub],
        }
    }

    pub fn state(&self) -> &WorkbenchState {
        &self.state
    }

    pub fn open_project_for_test(&mut self, path: &str, cx: &mut Context<Self>) {
        match self.state.core.add_project(path) {
            Ok(project) => {
                self.state.projects = self.state.core.list_projects().unwrap_or_default();
                self.state.select_project(project.id);
                cx.notify();
            }
            Err(error) => {
                self.state.open_error = Some(error.to_string().into());
                cx.notify();
            }
        }
    }

    pub fn open_file_in_active_project(
        &mut self,
        path: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(pid) = self.state.selected_project {
            self.open_file_for_project(pid, path, false, window, cx);
        }
    }

    fn open_file_for_project(
        &mut self,
        project_id: u32,
        path: &str,
        preview: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.state.select_project(project_id);
        self.state.code_open_projects.insert(project_id);
        self.state.last_half.insert(project_id, SplitHalf::Code);
        self.state.restore_split(project_id);
        let code = self.ensure_code_view(project_id, window, cx);
        let path_owned = path.to_string();
        code.update(cx, |cw, cx| cw.open_file(&path_owned, preview, window, cx));
        self.state.save_session();
        cx.notify();
    }

    fn toggle_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.state.show_settings = !self.state.show_settings;
        if self.state.show_settings {
            self.ensure_settings_view(window, cx);
        }
        cx.notify();
    }

    fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.state.sidebar_visible = !self.state.sidebar_visible;
        cx.notify();
    }

    fn toggle_tools(&mut self, cx: &mut Context<Self>) {
        self.state.tools_visible = !self.state.tools_visible;
        self.sync_surface_visibility(cx);
        cx.notify();
    }

    fn open_surface(&mut self, surface: SurfaceKind, window: &mut Window, cx: &mut Context<Self>) {
        self.state.show_settings = false;
        let reset = self.state.tools_visible && self.state.active_surface == surface;
        if reset {
            let counter = self.state.surface_reset_keys.entry(surface).or_insert(0);
            *counter += 1;
        }
        self.state.active_surface = surface;
        self.state.tools_visible = true;
        if let Some(pid) = self.state.selected_project {
            match surface {
                SurfaceKind::Issues => {
                    let issues = self.ensure_issues_surface(pid, window, cx);
                    if reset {
                        issues.update(cx, |s, cx| s.reset_to_list(window, cx));
                    }
                }
                SurfaceKind::PullRequests => {
                    let prs = self.ensure_pr_surface(pid, window, cx);
                    if reset {
                        prs.update(cx, |s, cx| s.reset_to_list(window, cx));
                    }
                }
            }
        }
        self.sync_surface_visibility(cx);
        cx.notify();
    }

    fn sync_surface_visibility(&self, cx: &mut gpui_kit::App) {
        let active_pid = self.state.selected_project;
        let dock_open = self.state.tools_visible && !self.state.show_settings;
        for (&pid, entity) in &self.issues_surfaces {
            let visible = dock_open
                && active_pid == Some(pid)
                && self.state.active_surface == SurfaceKind::Issues;
            entity.update(cx, |s, cx| s.set_visible(visible, cx));
        }
        for (&pid, entity) in &self.pr_surfaces {
            let visible = dock_open
                && active_pid == Some(pid)
                && self.state.active_surface == SurfaceKind::PullRequests;
            entity.update(cx, |s, cx| s.set_visible(visible, cx));
        }
    }

    fn open_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let palette = if let Some(existing) = &self.palette {
            existing.clone()
        } else {
            let core = Arc::clone(&self.state.core);
            let created = cx.new(|cx| ProjectPalette::new(core, window, cx));
            let sub = cx.subscribe_in(
                &created,
                window,
                |this, _, event: &ProjectPaletteEvent, window, cx| match event {
                    ProjectPaletteEvent::Close => {
                        this.palette_open = false;
                        this.focus_handle.focus(window, cx);
                        cx.notify();
                    }
                    ProjectPaletteEvent::ProjectOpened(project) => {
                        this.palette_open = false;
                        this.state.projects = this.state.core.list_projects().unwrap_or_default();
                        this.state.select_project(project.id);
                        this.sync_surface_visibility(cx);
                        cx.notify();
                    }
                    ProjectPaletteEvent::ExternalLink(req) => {
                        this.confirm_external_link(req, window, cx);
                    }
                },
            );
            self._subscriptions.push(sub);
            self.palette = Some(created.clone());
            created
        };
        palette.update(cx, |p, cx| p.reset_and_focus(window, cx));
        self.palette_open = true;
        cx.notify();
    }

    fn ensure_settings_view(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<SettingsView> {
        if let Some(existing) = &self.settings_view {
            return existing.clone();
        }
        let core = Arc::clone(&self.state.core);
        let updater = Arc::clone(&self.updater);
        let view = cx.new(|cx| SettingsView::new(core, updater, window, cx));
        let sub = cx.subscribe_in(
            &view,
            window,
            |this, _, event: &SettingsEvent, window, cx| match event {
                SettingsEvent::Close => {
                    this.state.show_settings = false;
                    cx.notify();
                }
                SettingsEvent::AppearanceUpdated(appearance) => {
                    apply_oxide_theme(appearance, cx);
                    cx.notify();
                }
                SettingsEvent::ShortcutsUpdated(overrides) => {
                    bind_all_shortcuts(overrides, cx);
                    cx.notify();
                }
                SettingsEvent::CodeSettingsUpdated => {
                    let code_views: Vec<_> = this.code_views.values().cloned().collect();
                    for cv in code_views {
                        cv.update(cx, |code, cx| code.reload_settings(window, cx));
                    }
                }
                SettingsEvent::SessionRestoreChanged(_) => {}
                SettingsEvent::ExternalLink(req) => {
                    this.confirm_external_link(req, window, cx);
                }
                SettingsEvent::RequestRestartForUpdate => {
                    this.request_quit(window, cx);
                }
            },
        );
        self._subscriptions.push(sub);
        self.settings_view = Some(view.clone());
        view
    }

    fn ensure_terminal_view(
        &mut self,
        project_id: u32,
        tab_id: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<TerminalWorkbench> {
        if let Some(existing) = self.terminal_views.get(&(project_id, tab_id)) {
            return existing.clone();
        }
        let core = Arc::clone(&self.state.core);
        let view = cx.new(|cx| TerminalWorkbench::new(core, project_id, tab_id, window, cx));
        let sub = cx.subscribe_in(
            &view,
            window,
            |this, _, event: &TerminalEvent, _, cx| match event {
                TerminalEvent::RunningChanged {
                    project_id,
                    tab_id,
                    program,
                } => {
                    if let Some(group) = this.state.terminals.get_mut(project_id)
                        && let Some(tab) = group.tabs.iter_mut().find(|t| t.id == *tab_id)
                    {
                        tab.running_program = program.clone();
                        cx.notify();
                    }
                }
                TerminalEvent::RequestNewTerminal { project_id } => {
                    this.state.open_terminal_tab(*project_id);
                    cx.notify();
                }
                TerminalEvent::RequestCloseTerminal { project_id, tab_id } => {
                    this.close_terminal_with_view(*project_id, *tab_id, cx);
                }
                TerminalEvent::FocusGained => {
                    if let Some(pid) = this.state.selected_project {
                        this.state.last_half.insert(pid, SplitHalf::Terminal);
                    }
                }
            },
        );
        self._subscriptions.push(sub);
        self.terminal_views
            .insert((project_id, tab_id), view.clone());
        view
    }

    fn ensure_code_view(
        &mut self,
        project_id: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<CodeWorkbench> {
        if let Some(existing) = self.code_views.get(&project_id) {
            return existing.clone();
        }
        let core = Arc::clone(&self.state.core);
        let view = cx.new(|cx| CodeWorkbench::new(core, project_id, window, cx));
        let sub =
            cx.subscribe_in(
                &view,
                window,
                |this, _, event: &EditorEvent, window, cx| match event {
                    EditorEvent::OpenTabsChanged {
                        project_id,
                        has_open_tabs,
                    } => {
                        if *has_open_tabs {
                            this.state.code_open_projects.insert(*project_id);
                        } else {
                            this.state.code_open_projects.remove(project_id);
                        }
                        this.state.save_session();
                        cx.notify();
                    }
                    EditorEvent::DirtyCountChanged { .. } => {
                        cx.notify();
                    }
                    EditorEvent::ExternalLink(req) => {
                        this.confirm_external_link(req, window, cx);
                    }
                },
            );
        self._subscriptions.push(sub);
        self.code_views.insert(project_id, view.clone());
        view
    }

    fn ensure_files_panel(
        &mut self,
        project_id: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<FilesPanel>> {
        if let Some(existing) = self.files_panels.get(&project_id) {
            return Some(existing.clone());
        }
        let root = self
            .state
            .projects
            .iter()
            .find(|p| p.id == project_id)
            .map(|p| p.path.clone())?;
        let core = Arc::clone(&self.state.core);
        let panel = cx.new(|cx| FilesPanel::new(core, project_id, root, window, cx));
        let sub = cx.subscribe_in(
            &panel,
            window,
            |this, _, event: &FilesPanelEvent, window, cx| match event {
                FilesPanelEvent::OpenFile(req) => {
                    this.open_file_for_project(req.project_id, &req.path, req.preview, window, cx);
                }
                FilesPanelEvent::RevealInFinder(pid) => {
                    if let Err(error) = this.state.core.reveal_in_finder(*pid) {
                        this.state.open_error = Some(error.to_string().into());
                        cx.notify();
                    }
                }
                FilesPanelEvent::Error(msg) => {
                    this.state.open_error = Some(msg.clone());
                    cx.notify();
                }
            },
        );
        self._subscriptions.push(sub);
        self.files_panels.insert(project_id, panel.clone());
        Some(panel)
    }

    fn ensure_issues_surface(
        &mut self,
        project_id: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<IssuesSurface> {
        if let Some(existing) = self.issues_surfaces.get(&project_id) {
            return existing.clone();
        }
        let core = Arc::clone(&self.state.core);
        let surface = cx.new(|cx| IssuesSurface::new(core, project_id, window, cx));
        let sub = cx.subscribe_in(
            &surface,
            window,
            |this, _, event: &GithubSurfaceEvent, window, cx| match event {
                GithubSurfaceEvent::ExternalLink(req) => {
                    this.confirm_external_link(req, window, cx);
                }
            },
        );
        self._subscriptions.push(sub);
        self.issues_surfaces.insert(project_id, surface.clone());
        surface
    }

    fn ensure_pr_surface(
        &mut self,
        project_id: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<PullRequestPanel> {
        if let Some(existing) = self.pr_surfaces.get(&project_id) {
            return existing.clone();
        }
        let core = Arc::clone(&self.state.core);
        let surface = cx.new(|cx| PullRequestPanel::new(core, project_id, window, cx));
        let sub = cx.subscribe_in(
            &surface,
            window,
            |this, _, event: &GithubSurfaceEvent, window, cx| match event {
                GithubSurfaceEvent::ExternalLink(req) => {
                    this.confirm_external_link(req, window, cx);
                }
            },
        );
        self._subscriptions.push(sub);
        self.pr_surfaces.insert(project_id, surface.clone());
        surface
    }

    fn close_terminal_with_view(&mut self, project_id: u32, tab_id: u32, cx: &mut Context<Self>) {
        if let Some(view) = self.terminal_views.remove(&(project_id, tab_id)) {
            view.update(cx, |tw, _| tw.close_session());
        }
        self.state.close_terminal_tab(project_id, tab_id);
        cx.notify();
    }

    fn close_project_with_views(&mut self, project_id: u32, cx: &mut Context<Self>) {
        let term_keys: Vec<_> = self
            .terminal_views
            .keys()
            .copied()
            .filter(|(pid, _)| *pid == project_id)
            .collect();
        for key in term_keys {
            if let Some(view) = self.terminal_views.remove(&key) {
                view.update(cx, |tw, _| tw.close_session());
            }
        }
        self.code_views.remove(&project_id);
        self.files_panels.remove(&project_id);
        self.issues_surfaces.remove(&project_id);
        self.pr_surfaces.remove(&project_id);
        self.state.close_project(project_id);
        self.sync_surface_visibility(cx);
        cx.notify();
    }

    fn confirm_external_link(
        &self,
        req: &ExternalLinkRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let core = Arc::clone(&self.state.core);
        let url = req.url.clone();
        let host = req.host.clone();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let core_ok = Arc::clone(&core);
            let url_ok = url.clone();
            alert
                .title(format!("Open {host}?"))
                .description(format!("Oxide will open {url} in your default browser."))
                .confirm()
                .ok_text(format!("Open {host}"))
                .on_ok(move |_, _, _| {
                    diag::best_effort("open_confirmed_link", core_ok.open_confirmed_link(&url_ok));
                    true
                })
        });
    }

    fn request_quit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dirty = self.state.core.dirty_editor_count();
        if dirty == 0 {
            self.state.core.quit();
            cx.quit();
            return;
        }
        let core = Arc::clone(&self.state.core);
        let code_views: Vec<_> = self.code_views.values().cloned().collect();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let core_discard = Arc::clone(&core);
            let core_save = Arc::clone(&core);
            let code_views_save = code_views.clone();
            alert
                .title(format!("Discard unsaved changes in {dirty} file(s)?"))
                .description("Unsaved edits will be lost if you quit without saving.")
                .confirm()
                .ok_text("Discard & quit")
                .footer(
                    gpui_kit::component::dialog::DialogFooter::new()
                        .gap_2()
                        .child(
                            gpui_kit::component::dialog::DialogClose::new()
                                .child(Button::new("quit-cancel").outline().label("Cancel")),
                        )
                        .child(
                            Button::new("quit-save-all")
                                .primary()
                                .label("Save all & quit")
                                .on_click(move |_, window, cx| {
                                    for cv in &code_views_save {
                                        cv.update(cx, |code, cx| code.save_all(window, cx));
                                    }
                                    core_save.quit();
                                    cx.quit();
                                }),
                        )
                        .child(
                            Button::new("quit-discard")
                                .danger()
                                .label("Discard & quit")
                                .on_click(move |_, _, cx| {
                                    core_discard.quit();
                                    cx.quit();
                                }),
                        ),
                )
        });
    }

    fn render_centre(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let tokens = OxideTokens::global(cx).clone();
        if self.state.show_settings {
            let settings = self.ensure_settings_view(window, cx);
            return div()
                .id("centre-settings")
                .flex_1()
                .min_w_0()
                .h_full()
                .bg(tokens.bg)
                .child(settings)
                .into_any_element();
        }

        let Some(project) = self.state.active_project().cloned() else {
            return div()
                .id("centre-empty")
                .flex_1()
                .min_w_0()
                .h_full()
                .bg(tokens.bg)
                .child(EmptyState::new("Open a Project to begin.").icon(OxideIcon::Project))
                .into_any_element();
        };

        let pid = project.id;
        let selected_tid = self.state.terminals.get(&pid).and_then(|g| g.selected_id);
        let has_terminal = selected_tid.is_some();
        let has_code = self.state.code_open_projects.contains(&pid)
            || self
                .code_views
                .get(&pid)
                .is_some_and(|cv| cv.read(cx).has_open_tabs());
        let split = self
            .state
            .split_layouts
            .get(&pid)
            .copied()
            .unwrap_or_default();
        let last_half = self
            .state
            .last_half
            .get(&pid)
            .copied()
            .unwrap_or(SplitHalf::Terminal);
        let win_w = f32::from(window.viewport_size().width);
        let panel = compute_panel_layout(
            win_w,
            self.state.sidebar_visible,
            self.state.preferred_sidebar_width,
            self.state.tools_visible,
            self.state.preferred_tools_width,
        );
        let mode = resolve_split_mode(has_code, has_terminal, panel.centre_width, split, last_half);

        let show_terminal = mode != SplitMode::Code;
        let show_code = mode != SplitMode::Terminal;

        let mut row = h_flex().flex_1().min_w_0().h_full().items_stretch();

        if show_terminal {
            let term_view = selected_tid.map(|tid| self.ensure_terminal_view(pid, tid, window, cx));
            let term_content = if let Some(tv) = term_view.clone() {
                tv.into_any_element()
            } else {
                EmptyState::new(format!("No terminal open in {}.", project.name))
                    .icon(OxideIcon::Terminal)
                    .action(
                        Button::new("empty-new-terminal")
                            .primary()
                            .small()
                            .icon(OxideIcon::Add.lucide())
                            .label("New terminal")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.state.open_terminal_tab(pid);
                                cx.notify();
                            })),
                    )
                    .into_any_element()
            };

            let term_for_drop = term_view;
            row = row.child(
                v_flex()
                    .id("centre-terminal-half")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .bg(tokens.bg)
                    .on_drop(
                        cx.listener(move |_, payload: &FileDragPayload, window, cx| {
                            if let Some(tv) = &term_for_drop {
                                let path = payload.relative_path.clone();
                                tv.update(cx, |tw, cx| tw.insert_paths(&[path], window, cx));
                            }
                        }),
                    )
                    .when(has_code, |el| {
                        el.child(self.render_half_header(
                            "Terminal",
                            SplitHalf::Terminal,
                            split,
                            pid,
                            cx,
                        ))
                    })
                    .child(div().flex_1().min_h_0().child(term_content)),
            );
        }

        if show_code {
            let code_view = self.ensure_code_view(pid, window, cx);
            row = row.child(
                v_flex()
                    .id("centre-code-half")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .bg(tokens.bg)
                    .when(show_terminal, |el| {
                        el.border_l_1().border_color(cx.theme().border)
                    })
                    .child(self.render_half_header("Code", SplitHalf::Code, split, pid, cx))
                    .child(div().flex_1().min_h_0().child(code_view)),
            );
        }

        row.into_any_element()
    }

    fn render_half_header(
        &self,
        title: &'static str,
        half: SplitHalf,
        split: SplitLayout,
        project_id: u32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let is_max = split.maximized == Some(half);
        h_flex()
            .h(px(PANEL_BAR_HEIGHT))
            .px_3()
            .border_b_1()
            .border_color(cx.theme().border)
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_xs()
                    .font_weight(gpui_kit::FontWeight::MEDIUM)
                    .text_color(cx.theme().muted_foreground)
                    .child(title),
            )
            .child(
                Button::new(("half-max", half as usize))
                    .ghost()
                    .xsmall()
                    .icon(if is_max {
                        OxideIcon::Restore.lucide()
                    } else {
                        OxideIcon::Maximize.lucide()
                    })
                    .tooltip(if is_max { "Restore" } else { "Maximize" })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.state.toggle_maximize_half(project_id, half);
                        cx.notify();
                    })),
            )
    }

    fn render_right_dock(
        &mut self,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let active_ix = match self.state.active_surface {
            SurfaceKind::Issues => 0,
            SurfaceKind::PullRequests => 1,
        };
        let body = if let Some(pid) = self.state.selected_project {
            match self.state.active_surface {
                SurfaceKind::Issues => self
                    .ensure_issues_surface(pid, window, cx)
                    .into_any_element(),
                SurfaceKind::PullRequests => {
                    self.ensure_pr_surface(pid, window, cx).into_any_element()
                }
            }
        } else {
            EmptyState::new("Open a Project to use its tools.")
                .icon(OxideIcon::Issues)
                .into_any_element()
        };

        v_flex()
            .id("workspace-tools")
            .w(px(width))
            .h_full()
            .flex_none()
            .bg(cx.theme().background)
            .border_l_1()
            .border_color(cx.theme().border)
            .child(
                div()
                    .h(px(PANEL_BAR_HEIGHT))
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .bg(cx.theme().tab_bar)
                    .child(
                        TabBar::new("tools-tabs")
                            .selected_index(active_ix)
                            .on_click(cx.listener(|this, ix: &usize, window, cx| {
                                let next = if *ix == 0 {
                                    SurfaceKind::Issues
                                } else {
                                    SurfaceKind::PullRequests
                                };
                                this.open_surface(next, window, cx);
                            }))
                            .child(Tab::new().label("Issues"))
                            .child(Tab::new().label("Pull request")),
                    ),
            )
            .child(div().flex_1().min_h_0().child(body))
            .into_any_element()
    }
}

impl Focusable for OxideWorkbench {
    fn focus_handle(&self, _: &gpui_kit::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for OxideWorkbench {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let win_w = f32::from(window.viewport_size().width);
        let dock_open = self.state.tools_visible && !self.state.show_settings;
        let layout = compute_panel_layout(
            win_w,
            self.state.sidebar_visible,
            self.state.preferred_sidebar_width,
            dock_open,
            self.state.preferred_tools_width,
        );

        let entity = cx.entity();
        let update_btn = self.update_button.clone().into_any_element();
        let titlebar = render_titlebar(
            TitlebarProps {
                sidebar_visible: layout.sidebar_visible,
                tools_visible: dock_open,
                open_error: self.state.open_error.clone(),
                update_button: Some(update_btn),
            },
            {
                let entity = entity.clone();
                move |_, cx| {
                    entity.update(cx, |this, cx| this.toggle_sidebar(cx));
                }
            },
            {
                let entity = entity.clone();
                move |_, cx| {
                    entity.update(cx, |this, cx| this.toggle_tools(cx));
                }
            },
            window,
            cx,
        );

        let files_panel_el = match self.state.sidebar_view {
            SidebarView::Files(pid) => self
                .ensure_files_panel(pid, window, cx)
                .map(|p| p.into_any_element()),
            SidebarView::Terminals => None,
        };

        let sidebar_el = if layout.sidebar_visible {
            let cb: SidebarCallbacks<Self> = SidebarCallbacks {
                on_open_palette: Box::new(|this, window, cx| {
                    this.open_palette(window, cx);
                }),
                on_select_project: Box::new(|this, pid, _, cx| {
                    if this.state.selected_project == Some(pid) {
                        this.state.toggle_project_expanded(pid);
                    } else {
                        this.state.select_project(pid);
                        this.sync_surface_visibility(cx);
                    }
                    cx.notify();
                }),
                on_open_files: Box::new(|this, pid, _, cx| {
                    this.state.select_project(pid);
                    this.state.sidebar_view = SidebarView::Files(pid);
                    this.sync_surface_visibility(cx);
                    cx.notify();
                }),
                on_new_terminal: Box::new(|this, pid, _, cx| {
                    this.state.select_project(pid);
                    this.state.open_terminal_tab(pid);
                    this.sync_surface_visibility(cx);
                    cx.notify();
                }),
                on_close_project: Box::new(|this, pid, _, cx| {
                    this.close_project_with_views(pid, cx);
                }),
                on_select_terminal: Box::new(|this, pid, tid, _, cx| {
                    this.state.select_project(pid);
                    if let Some(group) = this.state.terminals.get_mut(&pid) {
                        group.selected_id = Some(tid);
                        this.state.save_session();
                    }
                    this.sync_surface_visibility(cx);
                    cx.notify();
                }),
                on_close_terminal: Box::new(|this, pid, tid, _, cx| {
                    this.close_terminal_with_view(pid, tid, cx);
                }),
                on_back_to_terminals: Box::new(|this, _, cx| {
                    this.state.sidebar_view = SidebarView::Terminals;
                    cx.notify();
                }),
                on_toggle_settings: Box::new(|this, window, cx| {
                    this.toggle_settings(window, cx);
                }),
            };
            Some(render_sidebar(
                &self.state,
                layout.sidebar_width,
                files_panel_el,
                cb,
                &entity,
                window,
                cx,
            ))
        } else {
            None
        };

        let centre_el = self.render_centre(window, cx);
        let right_dock_el = if layout.tools_visible {
            Some(self.render_right_dock(layout.tools_width, window, cx))
        } else {
            None
        };

        let palette_overlay = if self.palette_open {
            self.palette.as_ref().map(|p| p.clone().into_any_element())
        } else {
            None
        };

        div()
            .id("oxide-workbench")
            .relative()
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .on_action(
                cx.listener(|this, _: &OpenSettings, window, cx| this.toggle_settings(window, cx)),
            )
            .on_action(cx.listener(|this, _: &ToggleSidebar, _, cx| this.toggle_sidebar(cx)))
            .on_action(cx.listener(|this, _: &ToggleTools, _, cx| this.toggle_tools(cx)))
            .on_action(cx.listener(|this, _: &OpenProjectPalette, window, cx| {
                this.open_palette(window, cx);
            }))
            .on_action(cx.listener(|this, _: &NewTerminal, _, cx| {
                if let Some(pid) = this.state.selected_project {
                    this.state.open_terminal_tab(pid);
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &CloseTerminal, _, cx| {
                if let Some(pid) = this.state.selected_project
                    && let Some(tid) = this.state.terminals.get(&pid).and_then(|g| g.selected_id)
                {
                    this.close_terminal_with_view(pid, tid, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &PreviousTerminal, _, cx| {
                if let Some(pid) = this.state.selected_project {
                    this.state.cycle_terminal(pid, -1);
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &NextTerminal, _, cx| {
                if let Some(pid) = this.state.selected_project {
                    this.state.cycle_terminal(pid, 1);
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &OpenFiles, _, cx| {
                if let Some(pid) = this.state.selected_project {
                    this.state.sidebar_visible = true;
                    this.state.sidebar_view = SidebarView::Files(pid);
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &OpenIssues, window, cx| {
                this.open_surface(SurfaceKind::Issues, window, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenPullRequests, window, cx| {
                this.open_surface(SurfaceKind::PullRequests, window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleMaximizeHalf, _, cx| {
                if let Some(pid) = this.state.selected_project {
                    let half = this
                        .state
                        .last_half
                        .get(&pid)
                        .copied()
                        .unwrap_or(SplitHalf::Terminal);
                    this.state.toggle_maximize_half(pid, half);
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &SaveFile, window, cx| {
                if let Some(pid) = this.state.selected_project
                    && let Some(cv) = this.code_views.get(&pid)
                {
                    cv.update(cx, |code, cx| code.save_active(window, cx));
                }
            }))
            .on_action(cx.listener(|this, _: &SaveAllFiles, window, cx| {
                if let Some(pid) = this.state.selected_project
                    && let Some(cv) = this.code_views.get(&pid)
                {
                    cv.update(cx, |code, cx| code.save_all(window, cx));
                }
            }))
            .on_action(cx.listener(|this, _: &QuitApp, window, cx| this.request_quit(window, cx)))
            .on_action(
                cx.listener(|this, _: &CloseWindow, window, cx| this.request_quit(window, cx)),
            )
            .child(titlebar)
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .when_some(sidebar_el, |el, s| el.child(s))
                    .child(centre_el)
                    .when_some(right_dock_el, |el, d| el.child(d)),
            )
            .when_some(palette_overlay, |el, overlay| el.child(overlay))
    }
}
