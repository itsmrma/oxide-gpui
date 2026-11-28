<p align="center">
  <img width="128" height="128" alt="Oxide logo" src="assets/icons/oxide-app-icon.svg" />
</p>

<h1 align="center">Oxide</h1>

<p align="center">
  <strong>A native GPU-accelerated terminal app that knows your GitHub Projects.</strong><br />
  Open a Project, open as many clean terminals as you like in its folder, and run whatever you want in them.
</p>

<p align="center">
  <a href="LICENSE"><img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-blue.svg" /></a>
  <img alt="Platforms: macOS (Apple Silicon), Windows and Linux (x64 and arm64)" src="https://img.shields.io/badge/platform-macOS%20%7C%20Windows%20%7C%20Linux-lightgrey.svg" />
  <img alt="Built with Rust and GPUI (gpui-kit)" src="https://img.shields.io/badge/built%20with-Rust%20%2B%20GPUI-orange.svg" />
  <img alt="Status: pre-release" src="https://img.shields.io/badge/status-pre--release-yellow.svg" />
</p>

<p align="center">
  <a href="#features">Features</a> ·
  <a href="#quick-start">Quick start</a> ·
  <a href="#how-it-works">How it works</a> ·
  <a href="#build-and-run-locally">Build &amp; run locally</a> ·
  <a href="#faq">FAQ</a> ·
  <a href="CONTRIBUTING.md">Contributing</a>
</p>

<!-- The invisible site markers in this README delimit content that the Oxide website
     (getoxide/website) extracts during its content sync. Do not remove or rename a marker. -->

## What is Oxide?

<!-- site:definition -->

Oxide is a free, open-source native desktop terminal app built in Rust with **GPUI** (`gpui-kit`) that knows your GitHub Projects: open a Project, open as many clean terminals as you like in its folder, and run whatever you want in them, with the Project's GitHub Issues, pull requests and files at hand.

<!-- /site:definition -->

Oxide does not know about agents. A terminal is a plain shell that Oxide does not interpret, so if you want an agent you type `claude`, `codex` or anything else in it, like any other command. No Oxide launch flags, prompts, statuses or permissions are involved ([ADR-0018](docs/adr/0018-projects-and-plain-terminals.md)).

> [!NOTE]
> **Oxide is pre-release software.** Built natively in Rust with GPU-accelerated rendering (Metal on macOS, Vulkan on Linux via Wayland/X11, DirectX 11 on Windows). No WebView, Electron, or Node.js runtime is required.

## Features

<!-- site:features -->

### Projects and plain terminals

- **Open Projects.** The sidebar lists the Projects you opened and, under each, its terminals. A **New terminal** control on a Project opens a fresh shell already in its folder. Close a Project and its terminals end with it.
- **Many terminals.** Run a server, an agent and a test watcher side by side. The selected terminal fills the centre; switching keeps each one's scrollback, working directory and running process.
- **Native GPU command blocks.** Powered by `alacritty_terminal` and `portable-pty` with OSC 633 command blocks (command, output, exit status, duration), fullscreen alternate-screen TUI support, inline ghost autosuggestions, Tab shell completion, and VSync-paced rendering (0 FPS when idle).

### GitHub & Code at hand

- **Issues.** List, read, search, filter, react to, comment on, close/reopen, and create GitHub Issues (including `.github/ISSUE_TEMPLATE` YAML forms and Markdown templates) through the [GitHub CLI](https://cli.github.com).
- **Pull requests.** List, read, create, review, check CI status, and merge pull requests, or turn on auto-merge while checks run, with native diff and Markdown rendering.
- **Files & Code workspace.** Browse the Project's folder from the Files button on its sidebar row (and drag files into any terminal), or open files in the built-in Code workspace beside the terminals: `gpui-kit` `Editor` with tree-sitter syntax highlighting, Quick Open, Problems drawer, and language servers for Rust, TypeScript/JavaScript, Python and C/C++, installed on first use only when you press Install.

<!-- /site:features -->

### Requirements

`git` is required. The [GitHub CLI](https://cli.github.com) (`gh`, logged in) is optional and enables the Pull requests and Issues surfaces. Anything else you run in a terminal, an agent CLI included, is installed and logged in the way it is outside Oxide.

## Quick start

<!-- site:quick-start -->

1. Launch Oxide and click **Open a Project**: pick a folder, create one with `git init`, or clone a repository (from a URL, or one of your GitHub repositories through `gh`).
2. Click **New terminal** on the Project. You get a shell in its folder. Run whatever you want, `claude` or `codex` included.
3. Open as many terminals as you like and switch between them in the sidebar.
4. Use the Files button on the Project row for its **Files**, and the right dock for **Issues** and **Pull request**.

<!-- /site:quick-start -->

## How it works

Oxide is a pure-Rust, in-process 8-crate workspace with zero WebView/IPC overhead:

```mermaid
flowchart LR
  App["oxide-app<br/>GPUI shell, layout & actions"] --> Theme["oxide-theme<br/>Oxide Titanium tokens, shortcuts & UI"]
  App --> Terminal["oxide-terminal<br/>alacritty_terminal + OSC 633"]
  App --> Editor["oxide-editor<br/>Code workspace, Files & LSP"]
  App --> GitHub["oxide-github<br/>Issues, PRs & Markdown"]
  App --> Settings["oxide-settings<br/>Settings, Palette & Updater"]
  Terminal & Editor & GitHub & Settings --> Theme
  Theme --> Core["oxide-core<br/>Projects, SQLite, PTY, Git, gh, LSP"]
  Core --> Platform["oxide-platform<br/>OS primitives & process registry"]
```

- `crates/oxide-platform`: the only crate with OS-specific code, plus the process, lock and diagnostics primitives ([ADR-0019](docs/adr/0019-platform-layer.md)).
- `crates/oxide-core`: Projects, SQLite storage (`oxide.db`), PTY sessions, files, Git, GitHub CLI (`gh`), language servers, and update tracking.
- `crates/oxide-theme`: Oxide Titanium Dark & Light design tokens, `gpui-kit` theme mapping, reusable UI primitives, SQLite-backed `AppStore`, and keyboard shortcuts with strict Terminal priority.
- `crates/oxide-terminal`: native GPU terminal grid (`alacritty_terminal`), OSC 633 command blocks, frame-coalesced PTY streaming, and multi-line composer.
- `crates/oxide-editor`: `gpui-kit` `Editor` code workspace, `FilesPanel` tree, Quick Open, Problems drawer, and LSP JSON-RPC bridge.
- `crates/oxide-github`: GitHub Issues and Pull Requests surfaces, Markdown editor/viewer, reactions, and `Diff` view.
- `crates/oxide-settings`: Settings view (Appearance, Terminal, Code, Session, Shortcuts, GitHub, Updates), Project palette, and native `reqwest` updater.
- `crates/oxide-app`: the native GPUI application binary, window chrome, sidebar, split centre, right dock, and headless UI integration tests.
- `assets/`: the app icon masters and the Oxide Titanium palette ([assets/README.md](assets/README.md)).

The domain language (Project, Terminal, Surface…) is defined in [GLOSSARY.md](GLOSSARY.md), and architecture decisions are recorded in [docs/adr/](docs/adr/), [GPUI_ARCH.md](GPUI_ARCH.md), and [GPUI_MIGRATION_PLAN.md](GPUI_MIGRATION_PLAN.md).

## Build and run locally

### Prerequisites

- **[rustup](https://rustup.rs):** the Rust toolchain is pinned in [`rust-toolchain.toml`](rust-toolchain.toml) and installed automatically.
- **macOS (Apple Silicon):** Xcode Command Line Tools (`xcode-select --install`).
- **Windows (x64 / arm64):** [Microsoft C++ Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) with the **Desktop development with C++** workload.
- **Linux (x64 / arm64):** Vulkan drivers and Wayland/font development libraries (`pkg-config`, `fontconfig`, `freetype2`, `wayland`, `xkbcommon`). On Fedora/RHEL or Debian/Ubuntu, install the equivalent dev packages (e.g. `libxkbcommon-devel`, `wayland-devel`, `fontconfig-devel`, `freetype-devel` on Fedora; `libxkbcommon-dev`, `libwayland-dev`, `libfontconfig-dev`, `libfreetype-dev` on Debian/Ubuntu).
  > Note: `gpui-kit` is configured with `default-features = false` (Wayland enabled, `x11` omitted) so systems without `libxkbcommon-x11` link cleanly. If you run an X11-only session, add `"x11"` to `gpui-kit` features in [`Cargo.toml`](Cargo.toml) and install `libxkbcommon-x11-dev` / `libxkbcommon-x11-devel`.

### Run the app

```sh
git clone https://github.com/itsmrma/oxide-gpui.git
cd oxide-gpui

# Run in debug mode (fast incremental build)
cargo run -p oxide-app

# Or build and run with release optimizations (recommended for daily use)
cargo run --release -p oxide-app
```

### Tests and checks

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace -- --test-threads=4
node tools/checks/platform-layer.mjs
node tools/checks/process-builders.mjs
```

## FAQ

<!-- site:faq -->

**What is Oxide?**
Oxide is a free, open-source native desktop terminal app that knows your GitHub Projects: open a Project, open as many clean terminals as you like in its folder, and run whatever you want in them, with the Project's Issues, pull requests and files at hand.

Oxide is not a coding agent and does not drive one: a terminal is a plain shell. Oxide is not affiliated with Oxide Computer Company.

**Do I need an API key?**
No. Oxide has no account and no key. Whatever you run in a terminal uses its own login, exactly as it does anywhere else.

**Does Oxide send my code anywhere?**
Oxide has no telemetry and no server. It talks to GitHub only through your own `gh` login, when you open Issues or Pull request.

**Can I run Claude Code or Codex in it?**
Yes: type `claude` or `codex` in a terminal like any other command. Oxide adds nothing around it.

**Is it free?**
Yes. Oxide is open source under the [MIT License](LICENSE).

<!-- /site:faq -->

## Contributing

Contributions are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md) for the branch model and pull request conventions.

- [GLOSSARY.md](GLOSSARY.md): the domain language
- [GPUI_ARCH.md](GPUI_ARCH.md): native GPUI architecture & Oxide Titanium design contract
- [docs/adr/](docs/adr/): architecture decisions
- [AGENTS.md](AGENTS.md): instructions for coding agents working on Oxide
- [SUPPORT.md](SUPPORT.md): where to ask questions and report bugs

Please follow the [Code of Conduct](CODE_OF_CONDUCT.md). Report security vulnerabilities privately, as described in [SECURITY.md](SECURITY.md).

## License

Oxide is released under the [MIT License](LICENSE). Claude Code, Codex and Antigravity are trademarks of their respective owners; Oxide is an independent project, not affiliated with or endorsed by Anthropic, OpenAI or Google. It is also not affiliated with Oxide Computer Company.
