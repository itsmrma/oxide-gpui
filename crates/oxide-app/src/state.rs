use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use gpui_kit::SharedString;
use oxide_core::{Core, ProjectSummary, diag};
use oxide_theme::{AppStore, SurfaceKind, storage_keys};
use serde::{Deserialize, Serialize};

use crate::layout::{SplitHalf, SplitLayout};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SidebarView {
    Terminals,
    Files(u32),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalTabMeta {
    pub id: u32,
    pub name: String,
    #[serde(default)]
    pub custom_name: bool,
    #[serde(skip)]
    pub running_program: Option<SharedString>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectTerminals {
    pub tabs: Vec<TerminalTabMeta>,
    pub selected_id: Option<u32>,
    pub next_id: u32,
}

impl ProjectTerminals {
    pub fn ensure_next_id(&mut self) {
        let max_id = self.tabs.iter().map(|t| t.id).max().unwrap_or(0);
        if self.next_id <= max_id {
            self.next_id = max_id + 1;
        }
        if self.next_id == 0 {
            self.next_id = 1;
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionSnapshot {
    #[serde(default)]
    pub terminals: HashMap<u32, ProjectTerminals>,
    #[serde(default)]
    pub code: Vec<u32>,
    #[serde(default)]
    pub last_half: HashMap<u32, SplitHalf>,
}

pub struct WorkbenchState {
    pub core: Arc<Core>,
    pub projects: Vec<ProjectSummary>,
    pub selected_project: Option<u32>,
    pub expanded_projects: HashSet<u32>,
    pub sidebar_view: SidebarView,
    pub terminals: HashMap<u32, ProjectTerminals>,
    pub split_layouts: HashMap<u32, SplitLayout>,
    pub last_half: HashMap<u32, SplitHalf>,
    pub code_open_projects: HashSet<u32>,
    pub sidebar_visible: bool,
    pub preferred_sidebar_width: Option<f32>,
    pub tools_visible: bool,
    pub preferred_tools_width: Option<f32>,
    pub active_surface: SurfaceKind,
    pub surface_reset_keys: HashMap<SurfaceKind, u64>,
    pub show_settings: bool,
    pub open_error: Option<SharedString>,
}

impl WorkbenchState {
    pub fn load(core: Arc<Core>) -> Self {
        let projects = core.list_projects().unwrap_or_default();
        let last_sel = core.last_selection().ok().flatten();
        let selected_project = last_sel
            .filter(|id| projects.iter().any(|p| p.id == *id && p.open && !p.hidden))
            .or_else(|| projects.iter().find(|p| p.open && !p.hidden).map(|p| p.id));

        let mut expanded_projects = HashSet::new();
        if let Some(id) = selected_project {
            expanded_projects.insert(id);
        }

        let restore = AppStore::restore_session_enabled(&core);
        let snapshot = if restore {
            AppStore::get_json::<SessionSnapshot>(&core, storage_keys::SESSION).unwrap_or_default()
        } else {
            SessionSnapshot::default()
        };

        let mut terminals = HashMap::new();
        for (pid, mut group) in snapshot.terminals {
            if projects.iter().any(|p| p.id == pid && p.open && !p.hidden) {
                group.ensure_next_id();
                if group
                    .selected_id
                    .is_none_or(|sid| !group.tabs.iter().any(|t| t.id == sid))
                {
                    group.selected_id = group.tabs.first().map(|t| t.id);
                }
                terminals.insert(pid, group);
            }
        }

        let split_layouts =
            AppStore::get_json::<HashMap<u32, SplitLayout>>(&core, storage_keys::SPLIT_LAYOUTS)
                .unwrap_or_default();
        let preferred_sidebar_width =
            AppStore::get_json::<f32>(&core, &storage_keys::panel_size("sidebar"));
        let preferred_tools_width =
            AppStore::get_json::<f32>(&core, &storage_keys::panel_size("tools"));

        let code_open_projects: HashSet<u32> = snapshot.code.into_iter().collect();

        Self {
            core,
            projects,
            selected_project,
            expanded_projects,
            sidebar_view: SidebarView::Terminals,
            terminals,
            split_layouts,
            last_half: snapshot.last_half,
            code_open_projects,
            sidebar_visible: true,
            preferred_sidebar_width,
            tools_visible: false,
            preferred_tools_width,
            active_surface: SurfaceKind::Issues,
            surface_reset_keys: HashMap::new(),
            show_settings: false,
            open_error: None,
        }
    }

    pub fn open_projects(&self) -> Vec<&ProjectSummary> {
        self.projects
            .iter()
            .filter(|p| p.open && !p.hidden)
            .collect()
    }

    pub fn active_project(&self) -> Option<&ProjectSummary> {
        let id = self.selected_project?;
        self.projects.iter().find(|p| p.id == id)
    }

    pub fn select_project(&mut self, project_id: u32) {
        self.selected_project = Some(project_id);
        self.expanded_projects.insert(project_id);
        self.show_settings = false;
        diag::best_effort(
            "remember_selection",
            self.core.remember_selection(project_id),
        );
    }

    pub fn toggle_project_expanded(&mut self, project_id: u32) {
        if self.expanded_projects.contains(&project_id) {
            self.expanded_projects.remove(&project_id);
        } else {
            self.expanded_projects.insert(project_id);
        }
    }

    pub fn open_terminal_tab(&mut self, project_id: u32) -> u32 {
        let group = self.terminals.entry(project_id).or_default();
        group.ensure_next_id();
        let id = group.next_id;
        group.next_id += 1;
        group.tabs.push(TerminalTabMeta {
            id,
            name: format!("Terminal {id}"),
            custom_name: false,
            running_program: None,
        });
        group.selected_id = Some(id);
        self.expanded_projects.insert(project_id);
        self.last_half.insert(project_id, SplitHalf::Terminal);
        self.restore_split(project_id);
        self.save_session();
        id
    }

    pub fn close_terminal_tab(&mut self, project_id: u32, tab_id: u32) {
        let Some(group) = self.terminals.get_mut(&project_id) else {
            return;
        };
        if let Some(pos) = group.tabs.iter().position(|t| t.id == tab_id) {
            group.tabs.remove(pos);
            if group.selected_id == Some(tab_id) {
                group.selected_id = group
                    .tabs
                    .get(pos)
                    .or_else(|| pos.checked_sub(1).and_then(|i| group.tabs.get(i)))
                    .map(|t| t.id);
            }
        }
        AppStore::delete(
            &self.core,
            &storage_keys::terminal_session(&format!("{project_id}:{tab_id}")),
        );
        self.save_session();
    }

    pub fn cycle_terminal(&mut self, project_id: u32, delta: isize) {
        let Some(group) = self.terminals.get_mut(&project_id) else {
            return;
        };
        if group.tabs.is_empty() {
            return;
        }
        let current_ix = group
            .selected_id
            .and_then(|sid| group.tabs.iter().position(|t| t.id == sid))
            .unwrap_or(0) as isize;
        let len = group.tabs.len() as isize;
        let next_ix = (current_ix + delta).rem_euclid(len) as usize;
        group.selected_id = Some(group.tabs[next_ix].id);
        self.save_session();
    }

    pub fn close_project(&mut self, project_id: u32) {
        diag::best_effort(
            "close_project",
            self.core.set_project_open(project_id, false),
        );
        if let Some(p) = self.projects.iter_mut().find(|p| p.id == project_id) {
            p.open = false;
        }
        self.terminals.remove(&project_id);
        self.code_open_projects.remove(&project_id);
        self.split_layouts.remove(&project_id);
        self.last_half.remove(&project_id);
        self.expanded_projects.remove(&project_id);
        AppStore::delete_prefix(
            &self.core,
            &format!("{}{project_id}:", storage_keys::TERMINAL_SESSION_PREFIX),
        );
        AppStore::set_json(&self.core, storage_keys::SPLIT_LAYOUTS, &self.split_layouts);
        if self.sidebar_view == SidebarView::Files(project_id) {
            self.sidebar_view = SidebarView::Terminals;
        }
        if self.selected_project == Some(project_id) {
            self.selected_project = self.open_projects().first().map(|p| p.id);
        }
        self.save_session();
    }

    pub fn restore_split(&mut self, project_id: u32) {
        let layout = self.split_layouts.entry(project_id).or_default();
        if layout.maximized.is_some() {
            layout.maximized = None;
            AppStore::set_json(&self.core, storage_keys::SPLIT_LAYOUTS, &self.split_layouts);
        }
    }

    pub fn toggle_maximize_half(&mut self, project_id: u32, half: SplitHalf) {
        let layout = self.split_layouts.entry(project_id).or_default();
        layout.maximized = if layout.maximized == Some(half) {
            None
        } else {
            Some(half)
        };
        AppStore::set_json(&self.core, storage_keys::SPLIT_LAYOUTS, &self.split_layouts);
    }

    pub fn save_session(&self) {
        if !AppStore::restore_session_enabled(&self.core) {
            return;
        }
        let snapshot = SessionSnapshot {
            terminals: self.terminals.clone(),
            code: self.code_open_projects.iter().copied().collect(),
            last_half: self.last_half.clone(),
        };
        AppStore::set_json(&self.core, storage_keys::SESSION, &snapshot);
    }
}
