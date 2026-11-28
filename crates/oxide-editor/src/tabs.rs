use std::path::Path;

use gpui_kit::SharedString;

use crate::language::detect_language;

/// Metadata for an open file tab in `CodeWorkbench`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorTabMeta {
    pub path: String,
    pub name: SharedString,
    pub preview: bool,
    pub dirty: bool,
    pub language: SharedString,
    pub saved_snapshot: String,
    pub loading: bool,
    pub binary: bool,
    pub truncated: bool,
    pub error: Option<SharedString>,
}

impl EditorTabMeta {
    pub fn new(path: String, preview: bool) -> Self {
        let name = Path::new(&path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&path)
            .to_string();
        let language = detect_language(&path);
        Self {
            path,
            name: SharedString::from(name),
            preview,
            dirty: false,
            language: SharedString::from(language),
            saved_snapshot: String::new(),
            loading: true,
            binary: false,
            truncated: false,
            error: None,
        }
    }
}

/// Result of opening a tab in [`TabManager`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenTabOutcome {
    /// Tab was already open (may have been promoted from preview to kept).
    Existing { index: usize, promoted: bool },
    /// Replaced an existing clean preview tab in place.
    ReplacedPreview { index: usize, replaced_path: String },
    /// Inserted a new tab at `index`.
    Inserted { index: usize },
}

/// Pure, unit-testable tab strip state with preview-tab semantics.
#[derive(Debug, Default)]
pub struct TabManager {
    tabs: Vec<EditorTabMeta>,
    active_index: Option<usize>,
}

impl TabManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn tabs(&self) -> &[EditorTabMeta] {
        &self.tabs
    }

    pub fn is_empty(&self) -> bool {
        self.tabs.is_empty()
    }

    pub fn active_index(&self) -> Option<usize> {
        self.active_index
    }

    pub fn active_tab(&self) -> Option<&EditorTabMeta> {
        self.active_index.and_then(|ix| self.tabs.get(ix))
    }

    pub fn active_tab_mut(&mut self) -> Option<&mut EditorTabMeta> {
        self.active_index.and_then(|ix| self.tabs.get_mut(ix))
    }

    pub fn index_of(&self, path: &str) -> Option<usize> {
        self.tabs.iter().position(|t| t.path == path)
    }

    pub fn get(&self, path: &str) -> Option<&EditorTabMeta> {
        self.tabs.iter().find(|t| t.path == path)
    }

    pub fn get_mut(&mut self, path: &str) -> Option<&mut EditorTabMeta> {
        self.tabs.iter_mut().find(|t| t.path == path)
    }

    pub fn dirty_count(&self) -> usize {
        self.tabs.iter().filter(|t| t.dirty).count()
    }

    pub fn select(&mut self, index: usize) -> bool {
        if index < self.tabs.len() {
            self.active_index = Some(index);
            true
        } else {
            false
        }
    }

    /// Opens `path` with preview semantics:
    /// - If already open: selects it and promotes to kept if `!preview`.
    /// - If `preview` and a non-dirty preview tab exists: replaces that preview tab in place.
    /// - Otherwise appends a new tab and selects it.
    pub fn open_tab(&mut self, path: String, preview: bool) -> OpenTabOutcome {
        if let Some(ix) = self.index_of(&path) {
            self.active_index = Some(ix);
            let mut promoted = false;
            if !preview && self.tabs[ix].preview {
                self.tabs[ix].preview = false;
                promoted = true;
            }
            return OpenTabOutcome::Existing {
                index: ix,
                promoted,
            };
        }

        if preview && let Some(preview_ix) = self.tabs.iter().position(|t| t.preview && !t.dirty) {
            let replaced_path = std::mem::replace(&mut self.tabs[preview_ix].path, path.clone());
            self.tabs[preview_ix] = EditorTabMeta::new(path, true);
            self.active_index = Some(preview_ix);
            return OpenTabOutcome::ReplacedPreview {
                index: preview_ix,
                replaced_path,
            };
        }

        let ix = self.tabs.len();
        self.tabs.push(EditorTabMeta::new(path, preview));
        self.active_index = Some(ix);
        OpenTabOutcome::Inserted { index: ix }
    }

    /// Promotes a preview tab to a kept tab.
    pub fn promote_tab(&mut self, path: &str) -> bool {
        if let Some(tab) = self.get_mut(path)
            && tab.preview
        {
            tab.preview = false;
            return true;
        }
        false
    }

    /// Updates dirty state; marking a tab dirty automatically promotes it from preview.
    pub fn mark_dirty(&mut self, path: &str, dirty: bool) {
        if let Some(tab) = self.get_mut(path) {
            tab.dirty = dirty;
            if dirty {
                tab.preview = false;
            }
        }
    }

    /// Closes the tab at `path` and returns the removed metadata if it existed.
    pub fn close_tab(&mut self, path: &str) -> Option<EditorTabMeta> {
        let ix = self.index_of(path)?;
        let removed = self.tabs.remove(ix);
        if self.tabs.is_empty() {
            self.active_index = None;
        } else if let Some(active) = self.active_index {
            if active == ix {
                self.active_index = Some(ix.min(self.tabs.len() - 1));
            } else if active > ix {
                self.active_index = Some(active - 1);
            }
        }
        Some(removed)
    }
}
