# Oxide GPUI Architecture & Design Contract

This document is the authoritative architectural, visual, and engineering contract for the native GPUI rewrite of Oxide on `longbridge/gpui-kit` (`0.11.0`). Every crate and sub-agent must adhere to these rules without exception.

---

## 1. Workspace Crate Layout & Dependency Graph

Oxide uses an 8-crate acyclic workspace:

```text
oxide-platform   (OS primitives, process registry, PTY OS helpers; ONLY crate with OS #[cfg])
       ▲
oxide-core       (Projects, SQLite DB, PTY sessions, files, Git, GitHub CLI, LSP, updates; zero UI/Tauri)
       ▲
oxide-theme      (Oxide Titanium tokens, gpui-kit Theme mapping, shared UI helpers, shortcuts, storage, events)
   ▲   ▲   ▲   ▲
   │   │   │   └──────── oxide-settings  (SettingsView, ProjectPalette, UpdateButton & native updater)
   │   │   └──────────── oxide-github    (IssuesSurface, PullRequestPanel, Markdown, Diff, Reactions)
   │   └──────────────── oxide-editor    (CodeWorkbench, FilesPanel, LSP bridge, QuickOpen, Problems)
   └──────────────────── oxide-terminal  (TerminalWorkbench, alacritty_terminal grid, OSC 633 blocks, composer)
       ▲
oxide-app        (Binary + shell: TitleBar, Sidebar, Centre split, RightDock, Overlays, Actions, Menus)
```

### Dependency & `gpui-kit` Authority Rules
- **`gpui-kit = "0.11.0"` is the sole GPUI authority.** Never add `gpui`, `gpui-pre`, `gpui-base`, `gpui-component`, `gpui_platform`, or `gpui-kit-assets` directly to any `Cargo.toml`.
- Import everything through `gpui_kit::*`, `gpui_kit::component::*`, `gpui_kit::base::*`, and `gpui_kit::assets::Assets`.
- **Never invent an API.** Always verify exact signatures in `~/.cargo/registry/src/index.crates.io-*/gpui-component-0.11.0/src/` (and `gpui-base-0.11.0/src/`).
- **Minimal Feature Flags** (pre-declared in root `Cargo.toml`):
  - `gpui-kit = { version = "0.11.0", default-features = false, features = ["component", "assets", "tree-sitter", "tree-sitter-rust", "tree-sitter-typescript", "tree-sitter-tsx", "tree-sitter-javascript", "tree-sitter-python", "tree-sitter-c", "tree-sitter-cpp", "tree-sitter-bash", "tree-sitter-toml", "tree-sitter-yaml", "tree-sitter-html", "tree-sitter-css", "tree-sitter-markdown", "tree-sitter-markdown-inline", "tree-sitter-diff", "tree-sitter-go", "tree-sitter-sql"] }`
  - *Linux X11/Wayland caveat*: `default-features = false` omits `gpui-kit`'s default `x11` feature so Linux environments without `libxkbcommon-x11` link cleanly with Wayland; add `"x11"` to `gpui-kit` features on systems with `libxkbcommon-x11-dev` if X11 support is required.
  - `dev-dependencies`: `gpui-kit = { workspace = true, features = ["test-support"] }`.
- **Application Bootstrap Order**:
  1. On macOS (`if cfg!(target_os = "macos")`), call `shell_path::inherit_login_shell_path()` while single-threaded.
  2. `gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(|cx| { ... })`.
  3. Call `gpui_kit::init(cx)` first.
  4. Apply `oxide_theme::apply_oxide_theme(&appearance, cx)` via `Theme::update(cx, ...)`.
  5. Bind keys (`cx.bind_keys(...)`) before `cx.set_menus(...)`.
  6. Open main window via `gpui_kit::open_window(options, cx, |window, cx| ...)` — `open_window` mounts `Root` automatically; never mount a second `Root`.

---

## 2. Non-Bundled Surface Choices & Rationale

| Surface / Capability | Selected Crate / Primitive | Rationale |
|---|---|---|
| **Terminal Emulator** | `alacritty_terminal = "0.26.0"` + `oxide-core` `portable-pty` | Industry-standard, battle-tested VT100/xterm-256color/truecolor/alt-screen state machine in pure Rust; pairs cleanly with `oxide-core`'s existing PTY & OSC 633 block protocol. Rendered via a custom GPUI `Element` (`paint_quad` + `shape_line`) for zero-copy, native-refresh-rate GPU rendering. |
| **Code Editor** | `gpui_kit::component::input::{Editor, EditorState}` | Native GPUI rope-backed editor with built-in `tree-sitter` highlighting, line numbers, search, diagnostics, completion/hover/definition provider hooks, and LSP integration. |
| **Diff Viewer** | `gpui_kit::component::diff::{Diff, DiffState, DiffFile}` | Built-in virtualized unified/split Git diff viewer with hunk folding and syntax highlighting. |
| **Markdown** | `gpui_kit::component::text::TextView::markdown` | Built-in GPUI rich-text Markdown renderer with tables, task lists, and syntax-highlighted code blocks. |
| **In-App Updates** | `reqwest` (already in workspace) + `oxide_core::updates` | Eliminates `tauri-plugin-updater` while preserving `oxide-core`'s exact `UpdatePlan`, `UpdateTracker`, and `STABLE_FEED`/`PRERELEASE_FEED` state machine. |
| **Folder Picker** | GPUI native `cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, .. })` | Replaces `tauri-plugin-dialog` with zero extra dependencies. |
| **Client Persistence** | `oxide_core::Core::{get_app_state, set_app_state, delete_app_state, delete_app_state_prefix}` | Reuses the existing SQLite `app_state(key, value)` table in `~/.oxide/oxide.db` with zero schema migration, replacing browser `localStorage`. |

---

## 3. Exact Visual Design Tokens (Oxide Titanium)

Raw hex literals are **forbidden outside `crates/oxide-theme`**. All UI crates read colors from `cx.theme()` and `oxide_theme::OxideTokens::global(cx)`.

### 3.1 Core Palette (Dark & Light)

| Semantic Role | CSS Token | Oxide Dark | Oxide Light |
|---|---|---|---|
| Canvas / Base bg | `--bg` | `#1C1C1E` | `#FBFBFA` |
| Surface bg | `--bg2` | `#242426` | `#F2F1EE` |
| Elevated surface | `--bg3` | `#2C2C2E` | `#E9E8E4` |
| Element bg | `--bg4` | `#3A3A3C` | `#DEDDD8` |
| Border hairline | `--line` | `#333335` | `#DEDDD8` |
| Border focused | `--line-strong` | `#48484A` | `#BDBCB7` |
| Control border | `--gh-border` | `#48484A` | `#C7C6C1` |
| Button bg | `--gh-btn` | `#2C2C2E` | `#F2F1EE` |
| Button hover | `--gh-btn-hover` | `#343436` | `#E9E8E4` |
| Button active | `--gh-btn-active` | `#3A3A3C` | `#DEDDD8` |
| Primary text | `--fg` | `#E8E6E1` | `#2C2C2E` |
| Bright text | `--fg-bright` | `#FFFFFF` | `#1C1C1E` |
| Muted text | `--dim` | `#B3B1AB` | `#5F5E5A` |
| Faint / disabled | `--faint` | `#9A9892` | `#62615C` |
| Accent fill | `--acc` | `#1F6AD5` | `#0969DA` |
| Accent hover | `--acc-hover` | `#2472DF` | `#0860C7` |
| Accent pressed | `--acc-pressed` | `#1A5DBB` | `#0757B5` |
| Accent text / ring | `--acc2` / `focus.ring` | `#58A6FF` | `#0860C7` / `#0969DA` |
| Accent foreground | `--acc-fg` | `#FFFFFF` | `#FFFFFF` |
| Success | `--green` | `#5FCB8F` | `#15703C` |
| Error | `--red` | `#F27A72` | `#C4281F` |
| Warning | `--yellow` | `#E8B84F` | `#8A5A00` |
| Hint / Merged | `--purple` | `#B79CF0` | `#7148C0` |
| Danger fill | `--danger` | `#C93B32` | `#C4281F` |
| Danger hover | `--danger-hover` | `#B3322A` | `#A5201A` |
| Danger active | `--danger-active` | `#9C2B24` | `#8E1B16` |
| On-danger text | `--on-danger` | `#FFFFFF` | `#FFFFFF` |

### 3.2 Editor, Syntax & Terminal Palette

- **Editor**: selection `#2A4A78` (dark) / `#BCD6F5` (light), line number `#7A7974` / `#8A8883`, active line number `#B3B1AB` / `#5F5E5A`, active line bg `#242426` / `#F2F1EE`, cursor `#E8E6E1` / `#1C1C1E`, indent guide `#333335` / `#DEDDD8`.
- **Syntax**:
  - Dark: comment `#9A9892` (italic), keyword `#C9A8F0`, string `#A8D5A2`, number `#E6B673`, type `#8FC1E8`, identifier `#E8E6E1`, operator `#B3B1AB`.
  - Light: comment `#62615C` (italic), keyword `#7148C0`, string `#15703C`, number `#8A5A00`, type `#1F5FA8`, identifier `#2C2C2E`, operator `#5F5E5A`.
- **Terminal**:
  - Cursor `#58A6FF` / `#0969DA`, selection `#2A4A78` / `#BCD6F5`, failed block bg `#312526` / `#F6E6E4`, softened output fg `#C3C2BE` / `#515153`.
  - ANSI 16 Dark: `#2C2C2E`, `#F27A72`, `#5FCB8F`, `#E8B84F`, `#78A9F0`, `#C9A8F0`, `#7DD3D8`, `#E8E6E1`; bright `#8A8883`, `#FF9A92`, `#86E0AE`, `#F5CF7E`, `#9DC2F7`, `#DBC2F9`, `#A1E6EA`, `#FFFFFF`.
  - ANSI 16 Light: `#2C2C2E`, `#C4281F`, `#15703C`, `#8A5A00`, `#0969DA`, `#7148C0`, `#0B7285`, `#62615C`; bright `#62615C`, `#A5201A`, `#0F5A30`, `#6E4700`, `#0757B5`, `#5B38A0`, `#095C6B`, `#1C1C1E`.

### 3.3 Typography, Spacing, Radii & Layout Proportions

- **Fonts**: UI `Inter` (13px, weight 400, line-height 1.45), Code & Terminal `JetBrains Mono` (13px, weight 400, ligatures disabled). Configurable size `10..=32`, weight `400|500|600|700`.
- **Radii**: `6px` default controls (`radius`), `8px` cards/menus/dialogs (`radius_lg`), `10px` popovers/settings cards, `12px` modals/palette.
- **Window & Panel Geometry**:
  - Initial window: `1280×800`, min `1064×560`.
  - Titlebar: `34px` (macOS `84px` left inset for traffic lights; Windows `46px×34px` caption controls).
  - Panel bar / tab bar / sidebar footer: `36px`; Editor status bar: `26px`.
  - Sidebar: default `240px` (`208px` when width `<= 1100px`), min `160px`, max `min(400, width - toolsMin - 360)`.
  - Centre column: min `360px`; split half min `360px` (`NARROW_CENTRE = 720px`, below which centre collapses to active half). Never render an empty Code half when 0 files are open.
  - Right dock (Tools): default `clamp(496..600, width * 0.32)`, drag min `320px`, fit `496px`, max `min(800, width - sidebar - 360)`. Compact auto-collapse `< 1016px`.

---

## 4. State Ownership, Performance & Safety Rules

1. **Entity Granularity**: Each leaf surface (`TerminalWorkbench`, `CodeWorkbench`, `IssuesSurface`, `PullRequestPanel`, `SettingsView`, `ProjectPalette`, `UpdateButton`) owns its own `Entity<T>` and notifies only itself. Never notify the root `OxideWorkbench` for cursor moves, PTY chunks, or streaming logs.
2. **Subscriptions**: Store all `Subscription` handles in `_subscriptions: Vec<Subscription>` on closable/dynamic views. Never call `.detach()` on entity subscriptions.
3. **Adaptive VSync Pacing (0 FPS Idle)**: Never use polling `sleep` loops or hardcoded FPS timers for UI updates. Coalesce PTY chunks per display frame via a bounded `async_channel::bounded(1)` wakeup signal from the PTY reader thread to a foreground GPUI task.
4. **CPU & Async Discipline**: Offload all `oxide_core::Core` calls (SQLite, filesystem, Git, `gh`, LSP I/O, HTTP updates, font enumeration) to `cx.background_executor().spawn(...)`, applying results on the UI thread via `WeakEntity::update`.
5. **RAM Discipline**: Cap live terminal blocks at `24` (`256 KiB` output per block); cap persisted session blocks at `10` (`16 KiB` tail per block); cap terminal history at `300` entries. Prefer `SharedString` and `Arc`.
6. **Pure `render()`**: Zero sorting, filtering, parsing, disk I/O, or `cx.notify()` inside `render()`. Use `uniform_list()`, `v_virtual_list`, `Tree`, `List`, and `Diff` for large collections.
7. **Workspace Lints & ADRs (ADR-0015, 0016, 0018, 0019)**:
   - Zero `.unwrap()`, `.expect()`, `panic!()`, `todo!()`, `dead_code`, `unused_imports`, or discarded `Result`s (`diag::best_effort` or `?` only).
   - Always use `LockExt::lock_recover()` / `RwLockExt::{read_recover, write_recover}`.
   - Zero `std::process::Command::new` outside `oxide-platform`/`oxide-core` builders.
   - Zero OS `#[cfg(...)]` or OS binding crates outside `oxide-platform` (use `if cfg!(...)` runtime expressions).
   - Domain vocabulary: Projects and plain Terminals only (no Thread, Provider, Agent terminal, Worktree, or Project Services).
