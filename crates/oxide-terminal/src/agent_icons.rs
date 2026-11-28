use gpui_kit::assets::IconName as LucideIcon;

/// All 22 recognized CLI agents that may run inside a terminal block.
const CLI_AGENTS: &[(&str, &str)] = &[
    ("claude", "Claude Code"),
    ("codex", "Codex"),
    ("gemini", "Gemini CLI"),
    ("aider", "Aider"),
    ("goose", "Goose"),
    ("opencode", "OpenCode"),
    ("amp", "Amp"),
    ("copilot", "GitHub Copilot"),
    ("cursor", "Cursor CLI"),
    ("cline", "Cline"),
    ("roo", "Roo Code"),
    ("kiro", "Kiro"),
    ("qwen", "Qwen Code"),
    ("kimi", "Kimi CLI"),
    ("crush", "Crush"),
    ("droid", "Droid"),
    ("forge", "Forge"),
    ("plandex", "Plandex"),
    ("mentat", "Mentat"),
    ("sweep", "Sweep"),
    ("devin", "Devin"),
    ("vibe", "Mistral Vibe"),
];

/// Wrappers and runners that precede the actual program name.
const COMMAND_WRAPPERS: &[&str] = &[
    "env", "sudo", "doas", "time", "nohup", "nice", "npx", "bunx", "pnpx", "uvx", "pipx",
];

/// Extracts the primary program name from a shell command string.
pub fn program_name(command: &str) -> Option<String> {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return None;
    }

    let mut tokens = split_shell_words(trimmed).into_iter();
    while let Some(token) = tokens.next() {
        // Skip leading environment variable assignments like `FOO=bar`.
        if is_env_assignment(&token) {
            continue;
        }
        let base = basename(&token);
        let normalized = strip_exe_suffix(&base).to_ascii_lowercase();
        if normalized.is_empty() {
            continue;
        }
        if COMMAND_WRAPPERS.contains(&normalized.as_str()) {
            // Skip flags on wrappers (e.g., `npx -y claude`).
            for next in tokens.by_ref() {
                if next.starts_with('-') || is_env_assignment(&next) {
                    continue;
                }
                let next_base = basename(&next);
                let next_norm = strip_exe_suffix(&next_base).to_ascii_lowercase();
                if !next_norm.is_empty() {
                    return Some(strip_exe_suffix(&next_base));
                }
            }
            return Some(strip_exe_suffix(&base));
        }
        return Some(strip_exe_suffix(&base));
    }

    None
}

/// Detects whether a command invokes one of the 22 supported CLI agents.
pub fn detect_cli_agent(command: &str) -> Option<&'static str> {
    let program = program_name(command)?;
    let lower = program.to_ascii_lowercase();
    for &(id, _) in CLI_AGENTS {
        if lower == id || lower == format!("{id}-cli") || lower == format!("{id}_cli") {
            return Some(id);
        }
    }

    // Check `python -m <agent>` or `node <agent>` patterns.
    let words = split_shell_words(command);
    for window in words.windows(2) {
        if window[0] == "-m" {
            let mod_name = window[1].to_ascii_lowercase();
            for &(id, _) in CLI_AGENTS {
                if mod_name == id {
                    return Some(id);
                }
            }
        }
    }

    None
}

/// Human-friendly display name for a detected CLI agent id.
pub fn agent_display_name(agent: &str) -> &'static str {
    CLI_AGENTS
        .iter()
        .find(|&&(id, _)| id == agent)
        .map(|&(_, label)| label)
        .unwrap_or("CLI Agent")
}

/// Lucide icon representing the active CLI agent or default terminal shell.
pub fn agent_icon(agent: Option<&str>) -> LucideIcon {
    match agent {
        Some("claude" | "gemini" | "kimi" | "qwen" | "vibe") => LucideIcon::Sparkles,
        Some("codex" | "copilot" | "cursor" | "cline" | "roo" | "kiro") => LucideIcon::Bot,
        Some(
            "aider" | "goose" | "opencode" | "amp" | "crush" | "droid" | "forge" | "plandex"
            | "mentat" | "sweep" | "devin",
        ) => LucideIcon::Cpu,
        _ => LucideIcon::SquareTerminal,
    }
}

fn is_env_assignment(token: &str) -> bool {
    let Some((name, _)) = token.split_once('=') else {
        return false;
    };
    !name.is_empty()
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && !name.as_bytes()[0].is_ascii_digit()
}

fn basename(path: &str) -> String {
    path.rsplit(['/', '\\']).next().unwrap_or(path).to_string()
}

fn strip_exe_suffix(name: &str) -> String {
    name.strip_suffix(".exe")
        .or_else(|| name.strip_suffix(".EXE"))
        .or_else(|| name.strip_suffix(".cmd"))
        .or_else(|| name.strip_suffix(".bat"))
        .unwrap_or(name)
        .to_string()
}

fn split_shell_words(input: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut escaped = false;

    for ch in input.chars() {
        if escaped {
            current.push(ch);
            escaped = false;
            continue;
        }
        if ch == '\\' && quote != Some('\'') {
            escaped = true;
            continue;
        }
        if Some(ch) == quote {
            quote = None;
            continue;
        }
        if quote.is_none() && (ch == '\'' || ch == '"') {
            quote = Some(ch);
            continue;
        }
        if quote.is_none() && ch.is_whitespace() {
            if !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
            continue;
        }
        if quote.is_none() && matches!(ch, ';' | '|' | '&') {
            if !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
            break;
        }
        current.push(ch);
    }

    if !current.is_empty() {
        words.push(current);
    }
    words
}
