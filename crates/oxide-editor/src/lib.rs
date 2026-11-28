//! Native GPUI Code workspace, file tree, and LSP client bridge.

pub mod files_panel;
pub mod language;
pub mod language_popover;
pub mod lsp;
pub mod problems;
pub mod quick_open;
pub mod settings;
pub mod tabs;
pub mod workbench;

pub use files_panel::FilesPanel;
pub use settings::{CodeEditorSettings, EditorCursorBlinking, EditorCursorStyle, WhitespaceMode};
pub use workbench::CodeWorkbench;

use gpui_kit::SharedString;
use oxide_theme::{ExternalLinkRequest, OpenFileRequest};

/// Events emitted by [`CodeWorkbench`] to the parent shell.
#[derive(Debug, Clone)]
pub enum EditorEvent {
    OpenTabsChanged {
        project_id: u32,
        has_open_tabs: bool,
    },
    DirtyCountChanged {
        project_id: u32,
        dirty_count: usize,
    },
    ExternalLink(ExternalLinkRequest),
}

/// Events emitted by [`FilesPanel`] to the parent shell.
#[derive(Debug, Clone)]
pub enum FilesPanelEvent {
    OpenFile(OpenFileRequest),
    RevealInFinder(u32),
    Error(SharedString),
}

#[cfg(test)]
mod tests {
    use crate::language::{detect_language, lsp_language_for_highlighter};
    use crate::lsp::{
        JsonRpcMessage, encode_jsonrpc_notification, encode_jsonrpc_request,
        file_uri_to_relative_path, frame_lsp_message, parse_jsonrpc_message, path_to_file_uri,
    };
    use crate::tabs::{OpenTabOutcome, TabManager};

    #[test]
    fn tab_preview_promotion_and_close_semantics() {
        let mut mgr = TabManager::new();
        assert!(mgr.is_empty());

        // Single-click opens preview tab.
        assert_eq!(
            mgr.open_tab("src/a.rs".into(), true),
            OpenTabOutcome::Inserted { index: 0 }
        );
        assert_eq!(mgr.tabs().len(), 1);
        assert!(mgr.tabs()[0].preview);
        assert_eq!(mgr.active_index(), Some(0));

        // Another single-click replaces clean preview tab in place.
        assert_eq!(
            mgr.open_tab("src/b.rs".into(), true),
            OpenTabOutcome::ReplacedPreview {
                index: 0,
                replaced_path: "src/a.rs".into(),
            }
        );
        assert_eq!(mgr.tabs().len(), 1);
        assert_eq!(mgr.tabs()[0].path, "src/b.rs");
        assert!(mgr.tabs()[0].preview);

        // Double-click promotes existing preview tab to kept.
        assert_eq!(
            mgr.open_tab("src/b.rs".into(), false),
            OpenTabOutcome::Existing {
                index: 0,
                promoted: true,
            }
        );
        assert!(!mgr.tabs()[0].preview);

        // Next single-click opens a new preview tab without replacing kept tab.
        assert_eq!(
            mgr.open_tab("src/c.rs".into(), true),
            OpenTabOutcome::Inserted { index: 1 }
        );
        assert_eq!(mgr.tabs().len(), 2);
        assert_eq!(mgr.active_index(), Some(1));

        // Marking dirty promotes preview tab.
        mgr.mark_dirty("src/c.rs", true);
        assert!(!mgr.tabs()[1].preview);
        assert_eq!(mgr.dirty_count(), 1);

        // Closing active tab selects previous neighbor.
        let closed = mgr.close_tab("src/c.rs");
        assert!(closed.is_some());
        assert_eq!(mgr.tabs().len(), 1);
        assert_eq!(mgr.active_index(), Some(0));
    }

    #[test]
    fn language_detection_from_extension_and_filename() {
        assert_eq!(detect_language("src/main.rs"), "rust");
        assert_eq!(detect_language("app/index.tsx"), "tsx");
        assert_eq!(detect_language("app/util.ts"), "typescript");
        assert_eq!(detect_language("scripts/run.py"), "python");
        assert_eq!(detect_language("include/header.hpp"), "cpp");
        assert_eq!(detect_language("Cargo.toml"), "toml");
        assert_eq!(detect_language("Cargo.lock"), "toml");
        assert_eq!(detect_language("Makefile"), "make");
        assert_eq!(detect_language("notes.unknown"), "text");

        assert_eq!(lsp_language_for_highlighter("rust"), Some("rust"));
        assert_eq!(lsp_language_for_highlighter("tsx"), Some("typescript"));
        assert_eq!(lsp_language_for_highlighter("c"), Some("cpp"));
        assert_eq!(lsp_language_for_highlighter("markdown"), None);
    }

    #[test]
    fn lsp_jsonrpc_framing_and_uri_helpers() {
        let req = encode_jsonrpc_request(7, "textDocument/hover", &serde_json::json!({"a": 1}));
        assert!(req.is_ok());
        if let Ok(body) = req {
            let framed = frame_lsp_message(&body);
            assert!(framed.starts_with(&format!("Content-Length: {}\r\n\r\n", body.len())));
            let parsed = parse_jsonrpc_message(&body);
            assert_eq!(
                parsed,
                Some(JsonRpcMessage::Request {
                    id: serde_json::json!(7),
                    method: "textDocument/hover".into(),
                    params: Some(serde_json::json!({"a": 1})),
                })
            );
        }

        let notif = encode_jsonrpc_notification("initialized", &serde_json::json!({}));
        assert!(notif.is_ok());
        if let Ok(body) = notif {
            let parsed = parse_jsonrpc_message(&body);
            assert_eq!(
                parsed,
                Some(JsonRpcMessage::Notification {
                    method: "initialized".into(),
                    params: Some(serde_json::json!({})),
                })
            );
        }

        let root = std::env::temp_dir().to_string_lossy().into_owned();
        let uri = path_to_file_uri(&root, "src/lib.rs");
        assert!(uri.is_some());
        if let Some(uri) = uri {
            let rel = file_uri_to_relative_path(&root, &uri);
            assert_eq!(rel.as_deref(), Some("src/lib.rs"));
        }
    }
}
