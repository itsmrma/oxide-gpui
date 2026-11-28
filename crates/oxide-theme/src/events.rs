use gpui_kit::SharedString;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SurfaceKind {
    Issues,
    PullRequests,
}

/// Request from Files view or external surface to open a file in the active Project's Code workspace.
#[derive(Debug, Clone)]
pub struct OpenFileRequest {
    pub project_id: u32,
    pub path: String,
    pub preview: bool,
}

/// Drag payload when dragging a file row from Files view into a Terminal.
#[derive(Debug, Clone)]
pub struct FileDragPayload {
    pub project_id: u32,
    pub relative_path: String,
    pub absolute_path: String,
    pub is_dir: bool,
}

/// Request to confirm opening an external URL whose host is outside GitHub's allowlist.
#[derive(Debug, Clone)]
pub struct ExternalLinkRequest {
    pub url: SharedString,
    pub host: SharedString,
}

/// Emitted when Appearance settings (dark/light mode or font family/size/weight) change.
#[derive(Debug, Clone)]
pub struct AppearanceChanged;

/// Emitted when Code editor preferences change.
#[derive(Debug, Clone)]
pub struct CodeEditorSettingsChanged;

/// Emitted when keyboard shortcut overrides change.
#[derive(Debug, Clone)]
pub struct ShortcutsChanged;

/// Emitted when a language server is installed or reconfigured.
#[derive(Debug, Clone)]
pub struct LanguageToolsChanged;

/// Emitted when a Code workspace's dirty state changes for a project.
#[derive(Debug, Clone)]
pub struct EditorDirtyChanged {
    pub project_id: u32,
    pub dirty_count: usize,
}
