use serde::Serialize;
use serde::de::DeserializeOwned;

use oxide_core::{Core, diag};

pub mod keys {
    pub const APPEARANCE: &str = "oxide:appearance:v1";
    pub const CODE_EDITOR: &str = "oxide:code-editor:v1";
    pub const SPLIT_LAYOUTS: &str = "oxide:split-layouts:v1";
    pub const RESTORE_SESSION: &str = "oxide:restore-session:v1";
    pub const SESSION: &str = "oxide:session:v1";
    pub const SHORTCUTS: &str = "oxide:shortcuts:v1";

    pub fn panel_size(panel: &str) -> String {
        format!("oxide.layout.{panel}")
    }

    pub fn code_tabs(context: &str) -> String {
        format!("oxide:code-tabs:{context}")
    }

    pub fn terminal_history(context: &str) -> String {
        format!("oxide:terminal-history:{context}")
    }

    pub fn terminal_session(context: &str) -> String {
        format!("oxide:terminal-session:{context}")
    }

    pub const TERMINAL_SESSION_PREFIX: &str = "oxide:terminal-session:";

    pub fn language_dismissed(language: &str) -> String {
        format!("oxide:language-dismissed:{language}")
    }
}

/// Typed, best-effort persistence helpers backed by `oxide_core::Core`'s SQLite `app_state`.
pub struct AppStore;

impl AppStore {
    pub fn get_json<T: DeserializeOwned>(core: &Core, key: &str) -> Option<T> {
        let raw = match core.get_app_state(key) {
            Ok(Some(raw)) => raw,
            Ok(None) => return None,
            Err(error) => {
                diag::best_effort("app_state read", Err::<(), _>(error));
                return None;
            }
        };
        serde_json::from_str(&raw).ok()
    }

    pub fn set_json<T: Serialize>(core: &Core, key: &str, value: &T) {
        let encoded = match serde_json::to_string(value) {
            Ok(encoded) => encoded,
            Err(error) => {
                diag::best_effort("app_state encode", Err::<(), _>(error));
                return;
            }
        };
        diag::best_effort("app_state write", core.set_app_state(key, &encoded));
    }

    pub fn delete(core: &Core, key: &str) {
        diag::best_effort("app_state delete", core.delete_app_state(key));
    }

    pub fn delete_prefix(core: &Core, prefix: &str) {
        diag::best_effort(
            "app_state delete prefix",
            core.delete_app_state_prefix(prefix),
        );
    }

    pub fn restore_session_enabled(core: &Core) -> bool {
        Self::get_json::<bool>(core, keys::RESTORE_SESSION).unwrap_or(true)
    }

    pub fn set_restore_session_enabled(core: &Core, enabled: bool) {
        Self::set_json(core, keys::RESTORE_SESSION, &enabled);
        if !enabled {
            Self::delete(core, keys::SESSION);
            Self::delete_prefix(core, keys::TERMINAL_SESSION_PREFIX);
        }
    }
}
