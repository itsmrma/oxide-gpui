use std::path::Path;

/// Supported language mode choices shown in the status bar language picker.
pub const SUPPORTED_LANGUAGES: &[(&str, &str)] = &[
    ("text", "Plain Text"),
    ("rust", "Rust"),
    ("typescript", "TypeScript"),
    ("tsx", "TypeScript React"),
    ("javascript", "JavaScript"),
    ("python", "Python"),
    ("c", "C"),
    ("cpp", "C++"),
    ("bash", "Shell Script"),
    ("toml", "TOML"),
    ("yaml", "YAML"),
    ("json", "JSON"),
    ("html", "HTML"),
    ("css", "CSS"),
    ("markdown", "Markdown"),
    ("go", "Go"),
    ("sql", "SQL"),
    ("diff", "Diff"),
];

/// Detects the `gpui-kit` tree-sitter highlighter language identifier from a file path.
pub fn detect_language(path: &str) -> &'static str {
    let file_name = Path::new(path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("");
    let lower_name = file_name.to_ascii_lowercase();
    match lower_name.as_str() {
        "cargo.lock" => return "toml",
        "makefile" | "gnumakefile" => return "make",
        ".bashrc" | ".zshrc" | ".profile" | ".bash_profile" => return "bash",
        _ => {}
    }

    let ext = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);

    match ext.as_deref() {
        Some("rs") => "rust",
        Some("py" | "pyi" | "pyw") => "python",
        Some("ts" | "mts" | "cts") => "typescript",
        Some("tsx") => "tsx",
        Some("js" | "jsx" | "mjs" | "cjs") => "javascript",
        Some("c" | "h") => "c",
        Some("cpp" | "cc" | "cxx" | "hpp" | "hh" | "hxx") => "cpp",
        Some("sh" | "bash" | "zsh") => "bash",
        Some("toml") => "toml",
        Some("yaml" | "yml") => "yaml",
        Some("json" | "jsonc") => "json",
        Some("html" | "htm") => "html",
        Some("css" | "scss") => "css",
        Some("md" | "markdown" | "mdx") => "markdown",
        Some("go") => "go",
        Some("sql") => "sql",
        Some("diff" | "patch") => "diff",
        _ => "text",
    }
}

/// Maps a highlighter language name to an `oxide-core` LSP server language id, if supported.
pub fn lsp_language_for_highlighter(language: &str) -> Option<&'static str> {
    match language {
        "python" => Some("python"),
        "rust" => Some("rust"),
        "c" | "cpp" => Some("cpp"),
        "typescript" | "tsx" | "javascript" => Some("typescript"),
        _ => None,
    }
}

/// Returns the LSP `textDocument.languageId` string for a highlighter language.
pub fn lsp_document_language_id(language: &str) -> &'static str {
    match language {
        "rust" => "rust",
        "python" => "python",
        "typescript" => "typescript",
        "tsx" => "typescriptreact",
        "javascript" => "javascript",
        "c" => "c",
        "cpp" => "cpp",
        "bash" => "shellscript",
        "toml" => "toml",
        "yaml" => "yaml",
        "json" => "json",
        "html" => "html",
        "css" => "css",
        "markdown" => "markdown",
        "go" => "go",
        "sql" => "sql",
        "diff" => "diff",
        _ => "plaintext",
    }
}

/// Returns a human-readable display label for a highlighter language identifier.
pub fn language_display_name(language: &str) -> &'static str {
    SUPPORTED_LANGUAGES
        .iter()
        .find(|(id, _)| *id == language)
        .map(|(_, label)| *label)
        .unwrap_or("Plain Text")
}
