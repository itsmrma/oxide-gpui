use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui_kit::component::highlighter::Diagnostic;
use gpui_kit::component::input::{
    CompletionProvider, DefinitionProvider, HoverProvider, Rope, RopeExt as _,
};
use gpui_kit::{App, Result, SharedString, Task, Window};
use lsp_types::{
    CompletionContext, CompletionParams, CompletionResponse, DidChangeTextDocumentParams,
    DidCloseTextDocumentParams, DidOpenTextDocumentParams, DidSaveTextDocumentParams,
    GotoDefinitionParams, GotoDefinitionResponse, Hover, HoverParams, InitializeParams,
    InitializedParams, Location, LocationLink, Position, PublishDiagnosticsParams,
    TextDocumentContentChangeEvent, TextDocumentIdentifier, TextDocumentItem,
    TextDocumentPositionParams, Uri, VersionedTextDocumentIdentifier, WorkspaceFolder,
};
use oxide_core::{Core, LockExt as _, diag};
use serde_json::Value;

use crate::language::lsp_document_language_id;
use crate::language_popover::LspServerStatus;
use crate::problems::ProblemEntry;

/// Parsed JSON-RPC 2.0 message from a language server.
#[derive(Debug, Clone, PartialEq)]
pub enum JsonRpcMessage {
    Response {
        id: u64,
        result: Option<Value>,
        error: Option<Value>,
    },
    Notification {
        method: String,
        params: Option<Value>,
    },
    Request {
        id: Value,
        method: String,
        params: Option<Value>,
    },
}

/// Encodes a JSON-RPC 2.0 request payload.
pub fn encode_jsonrpc_request(
    id: u64,
    method: &str,
    params: &Value,
) -> std::result::Result<String, serde_json::Error> {
    serde_json::to_string(&serde_json::json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": method,
        "params": params,
    }))
}

/// Encodes a JSON-RPC 2.0 notification payload.
pub fn encode_jsonrpc_notification(
    method: &str,
    params: &Value,
) -> std::result::Result<String, serde_json::Error> {
    serde_json::to_string(&serde_json::json!({
        "jsonrpc": "2.0",
        "method": method,
        "params": params,
    }))
}

/// Frames a JSON-RPC payload with the LSP `Content-Length` header.
pub fn frame_lsp_message(body: &str) -> String {
    format!("Content-Length: {}\r\n\r\n{}", body.len(), body)
}

/// Parses a raw JSON-RPC 2.0 message string into a typed [`JsonRpcMessage`].
pub fn parse_jsonrpc_message(raw: &str) -> Option<JsonRpcMessage> {
    let value: Value = serde_json::from_str(raw).ok()?;
    let obj = value.as_object()?;
    let method = obj
        .get("method")
        .and_then(|v| v.as_str())
        .map(str::to_string);
    let id = obj.get("id").cloned();

    match (id, method) {
        (Some(id_val), Some(method)) => Some(JsonRpcMessage::Request {
            id: id_val,
            method,
            params: obj.get("params").cloned(),
        }),
        (Some(id_val), None) => {
            let id = id_val.as_u64()?;
            Some(JsonRpcMessage::Response {
                id,
                result: obj.get("result").cloned(),
                error: obj.get("error").cloned(),
            })
        }
        (None, Some(method)) => Some(JsonRpcMessage::Notification {
            method,
            params: obj.get("params").cloned(),
        }),
        (None, None) => None,
    }
}

/// Converts a project root and relative path into an LSP `file://` [`Uri`].
pub fn path_to_file_uri(root: &str, relative_path: &str) -> Option<Uri> {
    let root_path = Path::new(root);
    let full = if relative_path.is_empty() {
        root_path.to_path_buf()
    } else {
        root_path.join(relative_path)
    };
    let canonical_or_joined = full.canonicalize().unwrap_or(full);
    let url = url::Url::from_file_path(canonical_or_joined).ok()?;
    url.as_str().parse::<Uri>().ok()
}

/// Converts an LSP `file://` [`Uri`] back to a `/`-separated path relative to `root`.
pub fn file_uri_to_relative_path(root: &str, uri: &Uri) -> Option<String> {
    let parsed = url::Url::parse(uri.as_str()).ok()?;
    let file_path = parsed.to_file_path().ok()?;
    let root_path = PathBuf::from(root);
    let canonical_root = root_path.canonicalize().unwrap_or(root_path);
    let rel = file_path
        .strip_prefix(&canonical_root)
        .or_else(|_| file_path.strip_prefix(Path::new(root)))
        .ok()?;
    Some(rel.to_string_lossy().replace('\\', "/"))
}

/// Shared map of pending JSON-RPC requests awaiting responses.
pub type PendingRequests = Arc<Mutex<HashMap<u64, async_channel::Sender<Result<Option<Value>>>>>>;

struct ServerSession {
    server_id: u32,
    pending: PendingRequests,
    open_versions: HashMap<String, i32>,
    _reader_task: Task<()>,
}

/// Callback invoked when diagnostics for a file are updated by an LSP server.
pub type DiagnosticsHandler = Rc<dyn Fn(String, Vec<Diagnostic>, &mut App)>;

/// Callback invoked when a language server's runtime status changes.
pub type StatusHandler = Rc<dyn Fn(String, LspServerStatus, &mut App)>;

/// Coordinates LSP sessions for `python`, `rust`, `cpp`, and `typescript` in a project.
pub struct LspManager {
    core: Arc<Core>,
    project_root: String,
    next_id: Arc<AtomicU64>,
    sessions: HashMap<String, ServerSession>,
    diagnostics: HashMap<String, Vec<Diagnostic>>,
    on_diagnostics: Option<DiagnosticsHandler>,
    on_status: Option<StatusHandler>,
}

impl LspManager {
    pub fn new(core: Arc<Core>, project_root: String) -> Self {
        Self {
            core,
            project_root,
            next_id: Arc::new(AtomicU64::new(1)),
            sessions: HashMap::new(),
            diagnostics: HashMap::new(),
            on_diagnostics: None,
            on_status: None,
        }
    }

    pub fn set_handlers(&mut self, on_diagnostics: DiagnosticsHandler, on_status: StatusHandler) {
        self.on_diagnostics = Some(on_diagnostics);
        self.on_status = Some(on_status);
    }

    pub fn status(&self, lsp_language: &str) -> LspServerStatus {
        self.sessions
            .get(lsp_language)
            .map(|_| LspServerStatus::Running)
            .unwrap_or(LspServerStatus::Stopped)
    }

    pub fn diagnostics_for(&self, relative_path: &str) -> &[Diagnostic] {
        self.diagnostics
            .get(relative_path)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    pub fn all_problems(&self) -> Vec<ProblemEntry> {
        let mut out = Vec::new();
        for (path, diags) in &self.diagnostics {
            for d in diags {
                out.push(ProblemEntry {
                    path: path.clone(),
                    line: d.range.start.line,
                    column: d.range.start.character,
                    severity: d.severity,
                    message: d.message.clone(),
                    source: d.source.clone(),
                });
            }
        }
        out.sort_by(|a, b| {
            a.path
                .cmp(&b.path)
                .then_with(|| a.line.cmp(&b.line))
                .then_with(|| a.column.cmp(&b.column))
        });
        out
    }

    pub fn install_session(
        &mut self,
        lsp_language: String,
        server_id: u32,
        pending: PendingRequests,
        reader_task: Task<()>,
    ) {
        if let Some(old) = self.sessions.remove(&lsp_language) {
            self.core.stop_language_server(old.server_id);
        }
        self.sessions.insert(
            lsp_language,
            ServerSession {
                server_id,
                pending,
                open_versions: HashMap::new(),
                _reader_task: reader_task,
            },
        );
    }

    pub fn set_status(&mut self, lsp_language: &str, status: LspServerStatus, cx: &mut App) {
        if let Some(handler) = &self.on_status {
            handler(lsp_language.to_string(), status, cx);
        }
    }

    pub fn stop_server(&mut self, lsp_language: &str, cx: &mut App) {
        if let Some(session) = self.sessions.remove(lsp_language) {
            self.core.stop_language_server(session.server_id);
        }
        if let Some(handler) = &self.on_status {
            handler(lsp_language.to_string(), LspServerStatus::Stopped, cx);
        }
    }

    pub fn shutdown_all(&mut self) {
        for (_, session) in self.sessions.drain() {
            self.core.stop_language_server(session.server_id);
        }
    }

    pub fn send_initialize(&self, server_id: u32, init_options_json: &str) -> Option<u64> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let root_uri = path_to_file_uri(&self.project_root, "")?;
        let init_options: Value = serde_json::from_str(init_options_json)
            .unwrap_or_else(|_| Value::Object(Default::default()));
        #[allow(deprecated)]
        let params = InitializeParams {
            process_id: Some(std::process::id()),
            root_path: Some(self.project_root.clone()),
            root_uri: Some(root_uri.clone()),
            initialization_options: Some(init_options),
            capabilities: lsp_types::ClientCapabilities::default(),
            workspace_folders: Some(vec![WorkspaceFolder {
                uri: root_uri,
                name: Path::new(&self.project_root)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("workspace")
                    .to_string(),
            }]),
            ..Default::default()
        };
        let payload = encode_jsonrpc_request(
            id,
            "initialize",
            &serde_json::to_value(params).unwrap_or(Value::Null),
        )
        .ok()?;
        diag::best_effort(
            "lsp initialize",
            self.core.language_server_message(server_id, &payload),
        );
        Some(id)
    }

    pub fn send_initialized(&self, server_id: u32) {
        if let Ok(params) = serde_json::to_value(InitializedParams {})
            && let Ok(payload) = encode_jsonrpc_notification("initialized", &params)
        {
            diag::best_effort(
                "lsp initialized",
                self.core.language_server_message(server_id, &payload),
            );
        }
    }

    pub fn did_open(
        &mut self,
        lsp_language: &str,
        relative_path: &str,
        text: &str,
        highlighter_lang: &str,
    ) {
        let Some(session) = self.sessions.get_mut(lsp_language) else {
            return;
        };
        let Some(uri) = path_to_file_uri(&self.project_root, relative_path) else {
            return;
        };
        let version = 1;
        session
            .open_versions
            .insert(relative_path.to_string(), version);
        let params = DidOpenTextDocumentParams {
            text_document: TextDocumentItem {
                uri,
                language_id: lsp_document_language_id(highlighter_lang).to_string(),
                version,
                text: text.to_string(),
            },
        };
        if let Ok(val) = serde_json::to_value(params)
            && let Ok(payload) = encode_jsonrpc_notification("textDocument/didOpen", &val)
        {
            diag::best_effort(
                "lsp didOpen",
                self.core
                    .language_server_message(session.server_id, &payload),
            );
        }
    }

    pub fn did_change(&mut self, lsp_language: &str, relative_path: &str, text: &str) {
        let Some(session) = self.sessions.get_mut(lsp_language) else {
            return;
        };
        let Some(uri) = path_to_file_uri(&self.project_root, relative_path) else {
            return;
        };
        let version = session
            .open_versions
            .entry(relative_path.to_string())
            .and_modify(|v| *v += 1)
            .or_insert(1);
        let params = DidChangeTextDocumentParams {
            text_document: VersionedTextDocumentIdentifier {
                uri,
                version: *version,
            },
            content_changes: vec![TextDocumentContentChangeEvent {
                range: None,
                range_length: None,
                text: text.to_string(),
            }],
        };
        if let Ok(val) = serde_json::to_value(params)
            && let Ok(payload) = encode_jsonrpc_notification("textDocument/didChange", &val)
        {
            diag::best_effort(
                "lsp didChange",
                self.core
                    .language_server_message(session.server_id, &payload),
            );
        }
    }

    pub fn did_save(&self, lsp_language: &str, relative_path: &str, text: &str) {
        let Some(session) = self.sessions.get(lsp_language) else {
            return;
        };
        let Some(uri) = path_to_file_uri(&self.project_root, relative_path) else {
            return;
        };
        let params = DidSaveTextDocumentParams {
            text_document: TextDocumentIdentifier { uri },
            text: Some(text.to_string()),
        };
        if let Ok(val) = serde_json::to_value(params)
            && let Ok(payload) = encode_jsonrpc_notification("textDocument/didSave", &val)
        {
            diag::best_effort(
                "lsp didSave",
                self.core
                    .language_server_message(session.server_id, &payload),
            );
        }
    }

    pub fn did_close(&mut self, lsp_language: &str, relative_path: &str) {
        let Some(session) = self.sessions.get_mut(lsp_language) else {
            return;
        };
        session.open_versions.remove(relative_path);
        let Some(uri) = path_to_file_uri(&self.project_root, relative_path) else {
            return;
        };
        let params = DidCloseTextDocumentParams {
            text_document: TextDocumentIdentifier { uri },
        };
        if let Ok(val) = serde_json::to_value(params)
            && let Ok(payload) = encode_jsonrpc_notification("textDocument/didClose", &val)
        {
            diag::best_effort(
                "lsp didClose",
                self.core
                    .language_server_message(session.server_id, &payload),
            );
        }
    }

    pub fn handle_server_message(
        &mut self,
        lsp_language: &str,
        raw: &str,
        init_request_id: Option<u64>,
        cx: &mut App,
    ) {
        let Some(msg) = parse_jsonrpc_message(raw) else {
            return;
        };
        match msg {
            JsonRpcMessage::Response { id, result, error } => {
                if init_request_id == Some(id) {
                    if let Some(session) = self.sessions.get(lsp_language) {
                        let server_id = session.server_id;
                        if let Some(err) = error {
                            self.set_status(
                                lsp_language,
                                LspServerStatus::Error(SharedString::from(err.to_string())),
                                cx,
                            );
                        } else {
                            self.send_initialized(server_id);
                            self.set_status(lsp_language, LspServerStatus::Running, cx);
                        }
                    }
                    return;
                }
                let sender = self
                    .sessions
                    .get(lsp_language)
                    .and_then(|s| s.pending.lock_recover().remove(&id));
                if let Some(tx) = sender {
                    let outcome = if let Some(err) = error {
                        Err(std::io::Error::other(format!("LSP error: {err}")).into())
                    } else {
                        Ok(result)
                    };
                    diag::best_effort("lsp response send", tx.try_send(outcome));
                }
            }
            JsonRpcMessage::Notification { method, params } => {
                if method == "$/oxide/serverExited" {
                    self.set_status(lsp_language, LspServerStatus::Stopped, cx);
                    return;
                }
                if method == "textDocument/publishDiagnostics"
                    && let Some(params) = params
                    && let Ok(parsed) = serde_json::from_value::<PublishDiagnosticsParams>(params)
                    && let Some(rel_path) =
                        file_uri_to_relative_path(&self.project_root, &parsed.uri)
                {
                    let diags: Vec<Diagnostic> = parsed
                        .diagnostics
                        .into_iter()
                        .map(Diagnostic::from)
                        .collect();
                    self.diagnostics.insert(rel_path.clone(), diags.clone());
                    if let Some(handler) = &self.on_diagnostics {
                        handler(rel_path, diags, cx);
                    }
                }
            }
            JsonRpcMessage::Request { .. } => {}
        }
    }

    /// Sends a JSON-RPC request to the active server for `lsp_language` and returns a receiver.
    pub fn request(
        &self,
        lsp_language: &str,
        method: &str,
        params: &Value,
    ) -> Option<async_channel::Receiver<Result<Option<Value>>>> {
        let session = self.sessions.get(lsp_language)?;
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = async_channel::bounded(1);
        session.pending.lock_recover().insert(id, tx);
        let payload = match encode_jsonrpc_request(id, method, params) {
            Ok(p) => p,
            Err(err) => {
                session.pending.lock_recover().remove(&id);
                diag::best_effort("encode lsp request", Err::<(), _>(err));
                return None;
            }
        };
        if let Err(err) = self
            .core
            .language_server_message(session.server_id, &payload)
        {
            session.pending.lock_recover().remove(&id);
            diag::best_effort("send lsp request", Err::<(), _>(err));
            return None;
        }
        Some(rx)
    }

    pub fn server_handle_for(&self, lsp_language: &str) -> Option<LspRequestSender> {
        let session = self.sessions.get(lsp_language)?;
        Some(LspRequestSender {
            core: Arc::clone(&self.core),
            server_id: session.server_id,
            next_id: Arc::clone(&self.next_id),
            pending: Arc::clone(&session.pending),
        })
    }
}

/// Lightweight cloneable handle for sending LSP requests from `EditorState` providers.
#[derive(Clone)]
pub struct LspRequestSender {
    core: Arc<Core>,
    server_id: u32,
    next_id: Arc<AtomicU64>,
    pending: PendingRequests,
}

impl LspRequestSender {
    async fn call(self, method: &str, params: &Value) -> Result<Option<Value>> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = async_channel::bounded(1);
        self.pending.lock_recover().insert(id, tx);
        let payload = encode_jsonrpc_request(id, method, params)?;
        if let Err(err) = self.core.language_server_message(self.server_id, &payload) {
            self.pending.lock_recover().remove(&id);
            return Err(std::io::Error::other(err.to_string()).into());
        }
        rx.recv()
            .await
            .map_err(|_| std::io::Error::other("LSP response channel closed"))?
    }
}

/// `gpui_kit` LSP provider backed by `oxide_core`'s language server bridge.
pub struct OxideLspProvider {
    pub project_root: String,
    pub relative_path: String,
    pub lsp_language: String,
    pub sender: Arc<Mutex<Option<LspRequestSender>>>,
}

impl OxideLspProvider {
    fn uri(&self) -> Option<Uri> {
        path_to_file_uri(&self.project_root, &self.relative_path)
    }

    fn current_sender(&self) -> Option<LspRequestSender> {
        self.sender.lock_recover().clone()
    }
}

impl CompletionProvider for OxideLspProvider {
    fn completions(
        &self,
        text: &Rope,
        offset: usize,
        trigger: CompletionContext,
        _: &mut Window,
        cx: &mut App,
    ) -> Task<Result<CompletionResponse>> {
        let Some(sender) = self.current_sender() else {
            return Task::ready(Ok(CompletionResponse::Array(Vec::new())));
        };
        let Some(uri) = self.uri() else {
            return Task::ready(Ok(CompletionResponse::Array(Vec::new())));
        };
        let position: Position = text.offset_to_position(offset);
        let params = CompletionParams {
            text_document_position: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier { uri },
                position,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
            context: Some(trigger),
        };
        let val = serde_json::to_value(params).unwrap_or(Value::Null);
        cx.background_executor().spawn(async move {
            let Some(raw) = sender.call("textDocument/completion", &val).await? else {
                return Ok(CompletionResponse::Array(Vec::new()));
            };
            if raw.is_null() {
                return Ok(CompletionResponse::Array(Vec::new()));
            }
            Ok(serde_json::from_value(raw)?)
        })
    }

    fn is_completion_trigger(&self, _offset: usize, new_text: &str, _cx: &mut App) -> bool {
        new_text == "." || new_text == ":" || new_text == "/"
    }
}

impl HoverProvider for OxideLspProvider {
    fn hover(
        &self,
        text: &Rope,
        offset: usize,
        _: &mut Window,
        cx: &mut App,
    ) -> Task<Result<Option<Hover>>> {
        let Some(sender) = self.current_sender() else {
            return Task::ready(Ok(None));
        };
        let Some(uri) = self.uri() else {
            return Task::ready(Ok(None));
        };
        let position: Position = text.offset_to_position(offset);
        let params = HoverParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier { uri },
                position,
            },
            work_done_progress_params: Default::default(),
        };
        let val = serde_json::to_value(params).unwrap_or(Value::Null);
        cx.background_executor().spawn(async move {
            let Some(raw) = sender.call("textDocument/hover", &val).await? else {
                return Ok(None);
            };
            if raw.is_null() {
                return Ok(None);
            }
            Ok(serde_json::from_value(raw)?)
        })
    }
}

impl DefinitionProvider for OxideLspProvider {
    fn definitions(
        &self,
        text: &Rope,
        offset: usize,
        _: &mut Window,
        cx: &mut App,
    ) -> Task<Result<Vec<LocationLink>>> {
        let Some(sender) = self.current_sender() else {
            return Task::ready(Ok(Vec::new()));
        };
        let Some(uri) = self.uri() else {
            return Task::ready(Ok(Vec::new()));
        };
        let position: Position = text.offset_to_position(offset);
        let params = GotoDefinitionParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier { uri },
                position,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        };
        let val = serde_json::to_value(params).unwrap_or(Value::Null);
        cx.background_executor().spawn(async move {
            let Some(raw) = sender.call("textDocument/definition", &val).await? else {
                return Ok(Vec::new());
            };
            if raw.is_null() {
                return Ok(Vec::new());
            }
            let response: GotoDefinitionResponse = serde_json::from_value(raw)?;
            Ok(match response {
                GotoDefinitionResponse::Scalar(loc) => vec![location_to_link(loc)],
                GotoDefinitionResponse::Array(locs) => {
                    locs.into_iter().map(location_to_link).collect()
                }
                GotoDefinitionResponse::Link(links) => links,
            })
        })
    }
}

fn location_to_link(loc: Location) -> LocationLink {
    LocationLink {
        origin_selection_range: None,
        target_uri: loc.uri,
        target_range: loc.range,
        target_selection_range: loc.range,
    }
}

/// Debounce interval for `textDocument/didChange` notifications.
pub const DID_CHANGE_DEBOUNCE: Duration = Duration::from_millis(200);
