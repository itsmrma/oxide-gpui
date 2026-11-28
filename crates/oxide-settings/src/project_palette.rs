use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, ElementId, Entity, EventEmitter, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, PathPromptOptions,
    Render, SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Task, Window,
    div, px,
};
use oxide_core::{Core, GithubRepository, ProjectSummary};
use oxide_theme::{OxideIcon, OxideTokens};

use crate::ProjectPaletteEvent;

const GITHUB_SEARCH_DELAY: Duration = Duration::from_millis(200);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteActionId {
    AddFolder,
    NewProject,
    CloneUrl,
    CloneGithub,
}

#[derive(Debug, Clone, Copy)]
pub struct PaletteAction {
    pub id: PaletteActionId,
    pub label: &'static str,
}

pub const PALETTE_ACTIONS: [PaletteAction; 4] = [
    PaletteAction {
        id: PaletteActionId::AddFolder,
        label: "Add a local folder as a Project",
    },
    PaletteAction {
        id: PaletteActionId::NewProject,
        label: "Create a new Project (git init)",
    },
    PaletteAction {
        id: PaletteActionId::CloneUrl,
        label: "Clone a repository from a Git URL",
    },
    PaletteAction {
        id: PaletteActionId::CloneGithub,
        label: "Clone one of your GitHub repositories",
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FormKind {
    NewProject,
    CloneUrl,
    CloneGithub,
}

#[derive(Debug, Clone)]
struct FormStep {
    label: &'static str,
    initial: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Stage {
    Search,
    Github,
    Form {
        form: FormKind,
        repo: Option<String>,
    },
}

fn steps_for(form: FormKind, default_parent: &str) -> Vec<FormStep> {
    let parent = FormStep {
        label: "Parent folder",
        initial: default_parent.to_string(),
    };
    match form {
        FormKind::NewProject => vec![
            FormStep {
                label: "Project name",
                initial: String::new(),
            },
            parent,
        ],
        FormKind::CloneUrl => vec![
            FormStep {
                label: "Git URL",
                initial: String::new(),
            },
            parent,
        ],
        FormKind::CloneGithub => vec![parent],
    }
}

/// Lower is better; `None` when `query` is not found (prefix -> substring -> subsequence).
fn fuzzy_score(text: &str, query: &str) -> Option<u8> {
    let haystack = text.to_ascii_lowercase();
    if haystack.starts_with(query) {
        return Some(0);
    }
    if haystack.contains(query) {
        return Some(1);
    }
    let mut rest = haystack.as_str();
    for ch in query.chars() {
        let pos = rest.find(ch)?;
        rest = &rest[pos + ch.len_utf8()..];
    }
    Some(2)
}

/// Visible, present Projects matching `query`, best matches first (name before path).
pub fn match_projects(projects: &[ProjectSummary], query: &str) -> Vec<ProjectSummary> {
    let q = query.trim().to_ascii_lowercase();
    let candidates: Vec<&ProjectSummary> = projects
        .iter()
        .filter(|p| !p.hidden && !p.missing)
        .collect();
    if q.is_empty() {
        return candidates.into_iter().cloned().collect();
    }
    let mut ranked: Vec<(u8, usize, &ProjectSummary)> = candidates
        .into_iter()
        .enumerate()
        .filter_map(|(idx, project)| {
            let by_name = fuzzy_score(&project.name, &q);
            let by_path = fuzzy_score(&project.path, &q).map(|s| 10 + s);
            let rank = by_name.or(by_path)?;
            Some((rank, idx, project))
        })
        .collect();
    ranked.sort_by_key(|(rank, idx, _)| (*rank, *idx));
    ranked.into_iter().map(|(_, _, p)| p.clone()).collect()
}

pub fn match_actions(query: &str) -> Vec<PaletteAction> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return PALETTE_ACTIONS.to_vec();
    }
    PALETTE_ACTIONS
        .iter()
        .copied()
        .filter(|a| fuzzy_score(a.label, &q).is_some())
        .collect()
}

pub fn move_highlight(current: usize, count: usize, delta: isize) -> usize {
    if count == 0 {
        return 0;
    }
    let len = count as isize;
    ((current as isize + delta).rem_euclid(len)) as usize
}

pub struct ProjectPalette {
    core: Arc<Core>,
    stage: Stage,
    step: usize,
    values: Vec<String>,
    query: String,
    highlight: usize,
    projects: Vec<ProjectSummary>,
    repositories: Vec<GithubRepository>,
    searching_github: bool,
    busy: bool,
    error: Option<String>,
    default_parent: String,
    input: Entity<InputState>,
    focus_handle: FocusHandle,
    github_task: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl ProjectPalette {
    pub fn new(core: Arc<Core>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Project name"));
        let projects = core.list_projects().unwrap_or_default();
        let default_parent = "~/Developer".to_string();

        let mut subscriptions = Vec::new();
        subscriptions.push(cx.subscribe_in(
            &input,
            window,
            |this, state, event: &InputEvent, window, cx| match event {
                InputEvent::Change => {
                    let val = state.read(cx).value().to_string();
                    this.on_input_change(&val, cx);
                }
                InputEvent::PressEnter { .. } => {
                    this.confirm(window, cx);
                }
                _ => {}
            },
        ));

        Self {
            core,
            stage: Stage::Search,
            step: 0,
            values: Vec::new(),
            query: String::new(),
            highlight: 0,
            projects,
            repositories: Vec::new(),
            searching_github: false,
            busy: false,
            error: None,
            default_parent,
            input,
            focus_handle: cx.focus_handle(),
            github_task: None,
            _subscriptions: subscriptions,
        }
    }

    pub fn reset_and_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stage = Stage::Search;
        self.step = 0;
        self.values.clear();
        self.query.clear();
        self.highlight = 0;
        self.repositories.clear();
        self.searching_github = false;
        self.busy = false;
        self.error = None;
        self.github_task = None;

        self.input.update(cx, |state, cx| {
            state.set_value("", window, cx);
            state.focus(window, cx);
        });

        let core = Arc::clone(&self.core);
        cx.spawn(async move |weak, cx| {
            let projects = cx
                .background_executor()
                .spawn(async move { core.list_projects().unwrap_or_default() })
                .await;
            if weak
                .update(cx, |this, cx| {
                    this.projects = projects;
                    cx.notify();
                })
                .is_err()
            {}
        })
        .detach();

        cx.notify();
    }

    fn on_input_change(&mut self, value: &str, cx: &mut Context<Self>) {
        match &self.stage {
            Stage::Form { .. } => {
                if self.values.len() <= self.step {
                    self.values.resize(self.step + 1, String::new());
                }
                self.values[self.step] = value.to_string();
            }
            Stage::Search => {
                self.query = value.to_string();
                self.highlight = 0;
            }
            Stage::Github => {
                self.query = value.to_string();
                self.highlight = 0;
                self.schedule_github_search(cx);
            }
        }
        cx.notify();
    }

    fn schedule_github_search(&mut self, cx: &mut Context<Self>) {
        let query = self.query.clone();
        let core = Arc::clone(&self.core);
        self.searching_github = true;
        self.error = None;
        cx.notify();

        self.github_task = Some(cx.spawn(async move |weak, cx| {
            cx.background_executor().timer(GITHUB_SEARCH_DELAY).await;
            let result = cx
                .background_executor()
                .spawn(async move { core.search_github_repositories(&query) })
                .await;
            if weak
                .update(cx, |this, cx| {
                    this.searching_github = false;
                    match result {
                        Ok(repos) => {
                            this.repositories = repos;
                            this.error = None;
                        }
                        Err(err) => {
                            this.repositories.clear();
                            this.error = Some(err.to_string());
                        }
                    }
                    cx.notify();
                })
                .is_err()
            {}
        }));
    }

    fn go_to(&mut self, stage: Stage, window: &mut Window, cx: &mut Context<Self>) {
        self.step = 0;
        self.values.clear();
        self.query.clear();
        self.highlight = 0;
        self.error = None;
        self.github_task = None;

        let initial_text = match &stage {
            Stage::Form { form, .. } => steps_for(*form, &self.default_parent)
                .first()
                .map(|s| s.initial.clone())
                .unwrap_or_default(),
            _ => String::new(),
        };

        self.input.update(cx, |state, cx| {
            state.set_value(initial_text, window, cx);
            state.focus(window, cx);
        });

        let is_github = matches!(stage, Stage::Github);
        self.stage = stage;
        if is_github {
            self.schedule_github_search(cx);
        }
        cx.notify();
    }

    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match &self.stage {
            Stage::Search => {
                cx.emit(ProjectPaletteEvent::Close);
            }
            Stage::Form { form, .. } if self.step > 0 => {
                self.step -= 1;
                self.error = None;
                let step_val = self.values.get(self.step).cloned().unwrap_or_else(|| {
                    steps_for(*form, &self.default_parent)
                        .get(self.step)
                        .map(|s| s.initial.clone())
                        .unwrap_or_default()
                });
                self.input.update(cx, |state, cx| {
                    state.set_value(step_val, window, cx);
                    state.focus(window, cx);
                });
                cx.notify();
            }
            Stage::Form {
                form: FormKind::CloneGithub,
                ..
            } => {
                self.go_to(Stage::Github, window, cx);
            }
            _ => {
                self.go_to(Stage::Search, window, cx);
            }
        }
    }

    fn filtered_rows(&self) -> (Vec<ProjectSummary>, Vec<PaletteAction>) {
        if self.stage != Stage::Search {
            return (Vec::new(), Vec::new());
        }
        let projects = match_projects(&self.projects, &self.query);
        let mut actions = match_actions(&self.query);
        if projects.is_empty() && !self.query.trim().is_empty() {
            for action in PALETTE_ACTIONS {
                if !actions.iter().any(|a| a.id == action.id) {
                    actions.push(action);
                }
            }
        }
        (projects, actions)
    }

    fn row_count(&self) -> usize {
        match &self.stage {
            Stage::Search => {
                let (p, a) = self.filtered_rows();
                p.len() + a.len()
            }
            Stage::Github => self.repositories.len(),
            Stage::Form { .. } => 0,
        }
    }

    fn choose_project(&mut self, project: ProjectSummary, cx: &mut Context<Self>) {
        let core = Arc::clone(&self.core);
        let id = project.id;
        cx.background_executor()
            .spawn(async move {
                oxide_core::diag::best_effort("open project", core.set_project_open(id, true));
            })
            .detach();
        cx.emit(ProjectPaletteEvent::ProjectOpened(project));
        cx.emit(ProjectPaletteEvent::Close);
    }

    fn choose_action(
        &mut self,
        action: PaletteActionId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            PaletteActionId::AddFolder => {
                self.busy = true;
                self.error = None;
                cx.notify();
                let rx = cx.prompt_for_paths(PathPromptOptions {
                    files: false,
                    directories: true,
                    multiple: false,
                    prompt: Some(SharedString::from("Choose a Project folder")),
                });
                let core = Arc::clone(&self.core);
                cx.spawn(async move |weak, cx| {
                    let picked = rx.await.ok().and_then(|res| res.ok()).flatten();
                    if let Some(paths) = picked
                        && let Some(path) = paths.into_iter().next()
                    {
                        let path_str = path.to_string_lossy().into_owned();
                        let res = cx
                            .background_executor()
                            .spawn(async move { core.add_project(&path_str) })
                            .await;
                        if weak
                            .update(cx, |this, cx| {
                                this.busy = false;
                                match res {
                                    Ok(project) => {
                                        cx.emit(ProjectPaletteEvent::ProjectOpened(project));
                                        cx.emit(ProjectPaletteEvent::Close);
                                    }
                                    Err(err) => {
                                        this.error = Some(err.to_string());
                                    }
                                }
                                cx.notify();
                            })
                            .is_err()
                        {}
                    } else if weak
                        .update(cx, |this, cx| {
                            this.busy = false;
                            cx.notify();
                        })
                        .is_err()
                    {
                    }
                })
                .detach();
            }
            PaletteActionId::NewProject => self.go_to(
                Stage::Form {
                    form: FormKind::NewProject,
                    repo: None,
                },
                window,
                cx,
            ),
            PaletteActionId::CloneUrl => self.go_to(
                Stage::Form {
                    form: FormKind::CloneUrl,
                    repo: None,
                },
                window,
                cx,
            ),
            PaletteActionId::CloneGithub => self.go_to(Stage::Github, window, cx),
        }
    }

    fn choose_repository(
        &mut self,
        repo: &GithubRepository,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.go_to(
            Stage::Form {
                form: FormKind::CloneGithub,
                repo: Some(repo.name_with_owner.clone()),
            },
            window,
            cx,
        );
    }

    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        match self.stage.clone() {
            Stage::Search => {
                let (projects, actions) = self.filtered_rows();
                let count = projects.len() + actions.len();
                let active = self.highlight.min(count.saturating_sub(1));
                if let Some(project) = projects.get(active).cloned() {
                    self.choose_project(project, cx);
                } else if let Some(action) = actions.get(active.saturating_sub(projects.len())) {
                    self.choose_action(action.id, window, cx);
                }
            }
            Stage::Github => {
                let active = self
                    .highlight
                    .min(self.repositories.len().saturating_sub(1));
                if let Some(repo) = self.repositories.get(active).cloned() {
                    self.choose_repository(&repo, window, cx);
                }
            }
            Stage::Form { form, repo } => {
                let steps = steps_for(form, &self.default_parent);
                let typed = self.input.read(cx).value().trim().to_string();
                if typed.is_empty() {
                    return;
                }
                if self.values.len() <= self.step {
                    self.values.resize(steps.len(), String::new());
                }
                self.values[self.step] = typed;
                let all: Vec<String> = steps
                    .iter()
                    .enumerate()
                    .map(|(i, s)| {
                        self.values
                            .get(i)
                            .map(|v| v.trim().to_string())
                            .filter(|v| !v.is_empty())
                            .unwrap_or_else(|| s.initial.clone())
                    })
                    .collect();

                if self.step + 1 < steps.len() {
                    self.step += 1;
                    self.error = None;
                    let next_val = all.get(self.step).cloned().unwrap_or_default();
                    self.input.update(cx, |state, cx| {
                        state.set_value(next_val, window, cx);
                        state.focus(window, cx);
                    });
                    cx.notify();
                } else {
                    self.submit_form(form, repo, all, cx);
                }
            }
        }
    }

    fn submit_form(
        &mut self,
        form: FormKind,
        repo: Option<String>,
        all: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        self.busy = true;
        self.error = None;
        cx.notify();

        let core = Arc::clone(&self.core);
        cx.spawn(async move |weak, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    match form {
                        FormKind::NewProject => core.create_project(&all[1], &all[0]),
                        FormKind::CloneUrl => core.clone_project(&all[0], &all[1]),
                        FormKind::CloneGithub => {
                            core.clone_github_repository(repo.as_deref().unwrap_or(""), &all[0])
                        }
                    }
                })
                .await;
            if weak
                .update(cx, |this, cx| {
                    this.busy = false;
                    match res {
                        Ok(project) => {
                            cx.emit(ProjectPaletteEvent::ProjectOpened(project));
                            cx.emit(ProjectPaletteEvent::Close);
                        }
                        Err(err) => {
                            this.error = Some(err.to_string());
                        }
                    }
                    cx.notify();
                })
                .is_err()
            {}
        })
        .detach();
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" => {
                cx.stop_propagation();
                self.back(window, cx);
            }
            "down" => {
                let count = self.row_count();
                if count > 0 {
                    cx.stop_propagation();
                    self.highlight = move_highlight(self.highlight, count, 1);
                    cx.notify();
                }
            }
            "up" => {
                let count = self.row_count();
                if count > 0 {
                    cx.stop_propagation();
                    self.highlight = move_highlight(self.highlight, count, -1);
                    cx.notify();
                }
            }
            "enter" => {
                cx.stop_propagation();
                self.confirm(window, cx);
            }
            _ => {}
        }
    }
}

impl Focusable for ProjectPalette {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EventEmitter<ProjectPaletteEvent> for ProjectPalette {}

impl Render for ProjectPalette {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = OxideTokens::global(cx);
        let title = match &self.stage {
            Stage::Search => "Search Projects, or add one".to_string(),
            Stage::Github => "Search your GitHub repositories".to_string(),
            Stage::Form {
                form: FormKind::CloneGithub,
                repo,
            } => format!("Clone {}", repo.as_deref().unwrap_or("")),
            Stage::Form {
                form: FormKind::NewProject,
                ..
            } => "Create a new Project".to_string(),
            Stage::Form {
                form: FormKind::CloneUrl,
                ..
            } => "Clone from a Git URL".to_string(),
        };

        let steps = match &self.stage {
            Stage::Form { form, .. } => steps_for(*form, &self.default_parent),
            _ => Vec::new(),
        };
        let current_step = steps.get(self.step).cloned();

        let mut header = h_flex().w_full().items_center().justify_between().child(
            div()
                .text_sm()
                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                .text_color(tokens.fg_bright)
                .child(title),
        );
        if steps.len() > 1 {
            header = header.child(div().text_xs().text_color(tokens.fg_muted).child(format!(
                "{} / {}",
                self.step + 1,
                steps.len()
            )));
        }

        let mut panel = v_flex()
            .id("project-palette-panel")
            .w(px(540.0))
            .max_h(px(460.0))
            .bg(tokens.surface)
            .border_1()
            .border_color(tokens.border_focused)
            .rounded(px(12.0))
            .p_3()
            .gap_2()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .on_mouse_down(gpui_kit::MouseButton::Left, |_, _, cx| {
                cx.stop_propagation();
            })
            .child(header)
            .child(
                Input::new(&self.input)
                    .small()
                    .prefix(OxideIcon::Search.icon().small()),
            );

        if let Some(step_meta) = current_step {
            panel = panel.child(div().text_xs().text_color(tokens.fg_muted).child(format!(
                "{} · Enter to continue · Esc to go back",
                step_meta.label
            )));
        }

        if self.busy {
            panel = panel.child(
                div()
                    .text_xs()
                    .text_color(tokens.fg_muted)
                    .child("Working…"),
            );
        }

        if let Some(error) = &self.error {
            panel = panel.child(
                div()
                    .text_xs()
                    .text_color(tokens.error)
                    .bg(tokens.error.opacity(0.12))
                    .border_1()
                    .border_color(tokens.error.opacity(0.3))
                    .rounded(px(6.0))
                    .px_2()
                    .py_1p5()
                    .child(error.clone()),
            );
        }

        match &self.stage {
            Stage::Search => {
                let (projects, actions) = self.filtered_rows();
                let count = projects.len() + actions.len();
                let active = self.highlight.min(count.saturating_sub(1));

                let mut list = v_flex()
                    .w_full()
                    .max_h(px(300.0))
                    .overflow_y_scrollbar()
                    .gap_0p5();
                for (i, project) in projects.iter().enumerate() {
                    let selected = i == active;
                    let proj_clone = project.clone();
                    list = list.child(
                        h_flex()
                            .id(ElementId::from(format!("palette-project-{}", project.id)))
                            .w_full()
                            .px_2p5()
                            .py_1p5()
                            .rounded(px(6.0))
                            .justify_between()
                            .items_center()
                            .cursor_pointer()
                            .bg(if selected {
                                tokens.elevated
                            } else {
                                tokens.surface.opacity(0.0)
                            })
                            .hover(|s| s.bg(tokens.elevated))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.choose_project(proj_clone.clone(), cx);
                            }))
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .child(
                                        OxideIcon::Project
                                            .icon()
                                            .small()
                                            .text_color(tokens.fg_muted),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(tokens.fg)
                                            .child(project.name.clone()),
                                    )
                                    .when(project.open, |row| {
                                        row.child(
                                            div()
                                                .text_xs()
                                                .text_color(tokens.accent_text)
                                                .child("open"),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(tokens.fg_faint)
                                    .truncate()
                                    .max_w(px(220.0))
                                    .child(project.path.clone()),
                            ),
                    );
                }

                if projects.is_empty() && !self.query.trim().is_empty() {
                    list = list.child(
                        div()
                            .px_2p5()
                            .py_1p5()
                            .text_xs()
                            .text_color(tokens.fg_muted)
                            .child("No matching Projects"),
                    );
                }

                for (i, action) in actions.iter().enumerate() {
                    let row_idx = projects.len() + i;
                    let selected = row_idx == active;
                    let action_id = action.id;
                    list = list.child(
                        h_flex()
                            .id(ElementId::from(format!("palette-action-{i}")))
                            .w_full()
                            .px_2p5()
                            .py_1p5()
                            .rounded(px(6.0))
                            .gap_2()
                            .items_center()
                            .cursor_pointer()
                            .bg(if selected {
                                tokens.elevated
                            } else {
                                tokens.surface.opacity(0.0)
                            })
                            .hover(|s| s.bg(tokens.elevated))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.choose_action(action_id, window, cx);
                            }))
                            .child(OxideIcon::Add.icon().small().text_color(tokens.accent_text))
                            .child(div().text_sm().text_color(tokens.fg).child(action.label)),
                    );
                }

                panel = panel.child(list);
            }
            Stage::Github => {
                let active = self
                    .highlight
                    .min(self.repositories.len().saturating_sub(1));
                let mut list = v_flex()
                    .w_full()
                    .max_h(px(300.0))
                    .overflow_y_scrollbar()
                    .gap_0p5();
                for (i, repo) in self.repositories.iter().enumerate() {
                    let selected = i == active;
                    let repo_clone = repo.clone();
                    list = list.child(
                        h_flex()
                            .id(ElementId::from(format!("palette-gh-{i}")))
                            .w_full()
                            .px_2p5()
                            .py_1p5()
                            .rounded(px(6.0))
                            .justify_between()
                            .items_center()
                            .cursor_pointer()
                            .bg(if selected {
                                tokens.elevated
                            } else {
                                tokens.surface.opacity(0.0)
                            })
                            .hover(|s| s.bg(tokens.elevated))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.choose_repository(&repo_clone, window, cx);
                            }))
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(tokens.fg)
                                    .child(repo.name_with_owner.clone()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(tokens.fg_faint)
                                    .truncate()
                                    .max_w(px(220.0))
                                    .child(repo.description.clone()),
                            ),
                    );
                }

                if self.repositories.is_empty() && self.error.is_none() {
                    list = list.child(
                        div()
                            .px_2p5()
                            .py_2()
                            .text_xs()
                            .text_color(tokens.fg_muted)
                            .child(if self.searching_github {
                                "Searching…"
                            } else {
                                "No repository found"
                            }),
                    );
                }

                panel = panel.child(list);
            }
            Stage::Form { .. } => {}
        }

        div()
            .id("project-palette-backdrop")
            .size_full()
            .bg(tokens.backdrop)
            .flex()
            .items_start()
            .justify_center()
            .pt(px(80.0))
            .on_mouse_down(
                gpui_kit::MouseButton::Left,
                cx.listener(|_, _, _, cx| {
                    cx.emit(ProjectPaletteEvent::Close);
                }),
            )
            .child(panel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_project(
        id: u32,
        name: &str,
        path: &str,
        hidden: bool,
        missing: bool,
    ) -> ProjectSummary {
        ProjectSummary {
            id,
            name: name.to_string(),
            path: path.to_string(),
            hidden,
            open: false,
            missing,
        }
    }

    #[test]
    fn fuzzy_ranking_prefers_prefix_over_substring_over_subsequence() {
        let projects = vec![
            sample_project(1, "my-oxide-fork", "/tmp/my-oxide-fork", false, false),
            sample_project(2, "o_x_i_d_e", "/tmp/o_x_i_d_e", false, false),
            sample_project(3, "oxide-gpui", "/tmp/oxide-gpui", false, false),
            sample_project(4, "hidden-oxide", "/tmp/hidden", true, false),
            sample_project(5, "missing-oxide", "/tmp/missing", false, true),
        ];

        let matched = match_projects(&projects, "oxide");
        let names: Vec<&str> = matched.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, vec!["oxide-gpui", "my-oxide-fork", "o_x_i_d_e"]);
    }

    #[test]
    fn move_highlight_wraps_both_directions() {
        assert_eq!(move_highlight(0, 4, -1), 3);
        assert_eq!(move_highlight(3, 4, 1), 0);
        assert_eq!(move_highlight(0, 0, 1), 0);
    }
}
