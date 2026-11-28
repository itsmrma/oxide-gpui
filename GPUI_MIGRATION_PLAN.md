# Oxide GPUI Migration Plan

## Wave 0 — Branch & Architectural Contracts (Sequential)
- [x] Create `feat/gpui-rewrite` branch off `main`
- [x] Author `GPUI_ARCH.md`
- [x] Author `GPUI_MIGRATION_PLAN.md`

## Wave 1 — Foundation & Workspace Restructure (Sequential)
- [x] Add `app_state` KV helpers (`get_app_state`, `set_app_state`, `delete_app_state`, `delete_app_state_prefix`, `list_app_state_prefix`) + tests to `crates/oxide-core`
- [x] Configure root `Cargo.toml` with 8 workspace crates and pre-declared `gpui-kit = "0.11.0"`, `alacritty_terminal`, `async-channel`, `lsp-types`, `reqwest`, `semver`, `url`
- [x] Scaffold `crates/oxide-theme`, `crates/oxide-terminal`, `crates/oxide-editor`, `crates/oxide-github`, `crates/oxide-settings`
- [x] Decouple `crates/oxide-app` from Tauri (`Cargo.toml`, `lib.rs`, `main.rs`, `system.rs`)
- [x] **Wave 1 Gate**: `cargo check --workspace --all-targets && cargo clippy --workspace --all-targets -- -D warnings && cargo test -p oxide-platform -p oxide-core`

## Wave 2 — App Shell, Theme, Keybindings & Core State Wiring (Sequential)
- [x] Implement `crates/oxide-theme` (`tokens.rs`, `theme.rs`, `components.rs`, `icons.rs`, `storage.rs`, `shortcuts.rs`, `events.rs`)
- [x] Implement `crates/oxide-app` shell (`actions.rs`, `layout.rs`, `state.rs`, `titlebar.rs`, `sidebar.rs`, `workbench.rs`)
- [x] **Wave 2 Gate**: `cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`

## Wave 3 — UI Surfaces (Parallel in Disjoint Crates + Integration Gate)
- [x] **Worker A (`crates/oxide-terminal`)**: `alacritty_terminal` VT grid element, OSC 633 command blocks, adaptive VSync coalescing, composer/history/completion, CLI agent icons, drag-drop, session restore, unit tests
- [x] **Worker B (`crates/oxide-editor`)**: `gpui-kit` `Editor` code workspace, preview/dirty tabs, optimistic save & unsaved dialog, QuickOpen, Problems drawer, LSP stdio bridge, `LanguagePopover`, `FilesPanel` tree, unit tests
- [x] **Worker C (`crates/oxide-github`)**: `IssuesSurface` (list, detail stack, YAML/MD templates, create, timeline, reactions, close/reopen), `PullRequestPanel` (browser, unified review, checks, merge footer, create, diff view), `MarkdownView`/`MarkdownEditor`, `GithubSetup`, unit tests
- [x] **Worker D (`crates/oxide-settings`)**: `SettingsView` (Appearance, Terminal, Code, Session, Shortcuts, GitHub, Updates), `ProjectPalette`, native `reqwest` updater & `UpdateButton`, unit tests
- [x] Wire all 4 surface crates into `crates/oxide-app` workbench, overlays, and cross-feature events
- [x] Add headless GPUI UI integration tests in `crates/oxide-app/tests/workbench_ui.rs`
- [x] **Wave 3 Gate**: `cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`

## Wave 4 — Cleanup, Optimization Audit, Release Build & Fork PR (Sequential)
- [x] Remove obsolete `web/`, Tauri configs, `capabilities/`, `build.rs`, and Tauri/Specta deps
- [x] Update `AGENTS.md`, `tools/checks/platform-layer-baseline.json`, `tools/check.mjs`, `tools/ci/policy.mjs`
- [x] Run code-quality, visual-fidelity, and performance audit (no raw hex outside `oxide-theme`, no `.unwrap()`/`.expect()`/`panic!()`, no `.detach()`, no polling loops)
- [x] Verify `cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace && cargo build --release`
- [x] Verify `node tools/checks/platform-layer.mjs && node tools/checks/process-builders.mjs`
- [x] Commit, push `feat/gpui-rewrite`, and open PR against `itsmrma/oxide-gpui` `main` (do not wait for CI)
