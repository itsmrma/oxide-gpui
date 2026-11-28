use oxide_core::Core;
use oxide_theme::{AppStore, storage_keys};
use serde::{Deserialize, Serialize};

use crate::blocks::{
    CommandBlock, MAX_HISTORY_ENTRIES, MAX_PERSISTED_BLOCKS, MAX_PERSISTED_TAIL_BYTES,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedBlock {
    pub command: String,
    pub cwd: String,
    pub exit_code: Option<i32>,
    pub duration_ms: Option<u64>,
    pub tail: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedTerminalSession {
    pub cwd: Option<String>,
    pub blocks: Vec<PersistedBlock>,
}

pub fn session_context(project_id: u32, tab_id: u32) -> String {
    format!("{project_id}:{tab_id}")
}

pub fn history_context(project_id: u32) -> String {
    format!("{project_id}")
}

pub fn load_session(core: &Core, project_id: u32, tab_id: u32) -> Option<PersistedTerminalSession> {
    if !AppStore::restore_session_enabled(core) {
        return None;
    }
    let key = storage_keys::terminal_session(&session_context(project_id, tab_id));
    AppStore::get_json::<PersistedTerminalSession>(core, &key)
}

pub fn save_session(core: &Core, project_id: u32, tab_id: u32, cwd: &str, blocks: &[CommandBlock]) {
    if !AppStore::restore_session_enabled(core) {
        return;
    }
    let start = blocks.len().saturating_sub(MAX_PERSISTED_BLOCKS);
    let persisted_blocks = blocks[start..]
        .iter()
        .map(|block| {
            let tail_start = block
                .raw_tail
                .len()
                .saturating_sub(MAX_PERSISTED_TAIL_BYTES);
            let tail = String::from_utf8_lossy(&block.raw_tail[tail_start..]).into_owned();
            PersistedBlock {
                command: block.command.to_string(),
                cwd: block.cwd.to_string(),
                exit_code: block.exit_code,
                duration_ms: block.duration_ms,
                tail,
            }
        })
        .collect();

    let payload = PersistedTerminalSession {
        cwd: if cwd.is_empty() {
            None
        } else {
            Some(cwd.to_string())
        },
        blocks: persisted_blocks,
    };
    let key = storage_keys::terminal_session(&session_context(project_id, tab_id));
    AppStore::set_json(core, &key, &payload);
}

#[derive(Debug, Clone, Default)]
pub struct TerminalHistory {
    entries: Vec<String>,
}

impl TerminalHistory {
    pub fn load(core: &Core, project_id: u32) -> Self {
        let key = storage_keys::terminal_history(&history_context(project_id));
        let mut entries = AppStore::get_json::<Vec<String>>(core, &key).unwrap_or_default();
        if entries.len() > MAX_HISTORY_ENTRIES {
            entries.truncate(MAX_HISTORY_ENTRIES);
        }
        Self { entries }
    }

    pub fn save(&self, core: &Core, project_id: u32) {
        let key = storage_keys::terminal_history(&history_context(project_id));
        AppStore::set_json(core, &key, &self.entries);
    }

    pub fn push(&mut self, command: &str) {
        let trimmed = command.trim();
        if trimmed.is_empty() {
            return;
        }
        self.entries.retain(|existing| existing != trimmed);
        self.entries.insert(0, trimmed.to_string());
        if self.entries.len() > MAX_HISTORY_ENTRIES {
            self.entries.truncate(MAX_HISTORY_ENTRIES);
        }
    }

    pub fn entries(&self) -> &[String] {
        &self.entries
    }

    /// Returns the most recent command starting with `prefix` (and longer than `prefix`).
    pub fn suggest(&self, prefix: &str) -> Option<&str> {
        if prefix.is_empty() || prefix.contains('\n') {
            return None;
        }
        self.entries
            .iter()
            .find(|entry| entry.len() > prefix.len() && entry.starts_with(prefix))
            .map(String::as_str)
    }

    /// Searches history entries containing `query` (case-insensitive).
    pub fn search(&self, query: &str) -> Vec<&str> {
        let needle = query.trim().to_ascii_lowercase();
        self.entries
            .iter()
            .filter(|entry| needle.is_empty() || entry.to_ascii_lowercase().contains(&needle))
            .take(50)
            .map(String::as_str)
            .collect()
    }
}
