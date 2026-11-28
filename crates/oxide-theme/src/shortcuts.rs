use std::collections::HashMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ShortcutActionId {
    OpenSettings,
    OpenProjectPalette,
    ToggleSidebar,
    ToggleTools,
    NewTerminal,
    CloseTerminal,
    PreviousTerminal,
    NextTerminal,
    OpenFiles,
    OpenIssues,
    OpenPullRequests,
    ToggleMaximizeHalf,
    SaveFile,
    SaveAllFiles,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortcutCategory {
    Navigation,
    ProjectsAndTerminals,
    SurfacesAndPanels,
    Code,
}

impl ShortcutCategory {
    pub fn label(self) -> &'static str {
        match self {
            Self::Navigation => "Navigation",
            Self::ProjectsAndTerminals => "Projects & Terminals",
            Self::SurfacesAndPanels => "Surfaces & Panels",
            Self::Code => "Code",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ShortcutSpec {
    pub id: ShortcutActionId,
    pub category: ShortcutCategory,
    pub label: &'static str,
    pub default_binding: &'static str,
    pub code_scoped: bool,
}

pub const SHORTCUT_SPECS: [ShortcutSpec; 14] = [
    ShortcutSpec {
        id: ShortcutActionId::OpenSettings,
        category: ShortcutCategory::Navigation,
        label: "Open Settings",
        default_binding: "Mod+,",
        code_scoped: false,
    },
    ShortcutSpec {
        id: ShortcutActionId::OpenProjectPalette,
        category: ShortcutCategory::Navigation,
        label: "Open Project palette",
        default_binding: "Mod+Shift+O",
        code_scoped: false,
    },
    ShortcutSpec {
        id: ShortcutActionId::ToggleSidebar,
        category: ShortcutCategory::Navigation,
        label: "Toggle sidebar",
        default_binding: "Mod+Shift+B",
        code_scoped: false,
    },
    ShortcutSpec {
        id: ShortcutActionId::ToggleTools,
        category: ShortcutCategory::Navigation,
        label: "Toggle right dock",
        default_binding: "Mod+\\",
        code_scoped: false,
    },
    ShortcutSpec {
        id: ShortcutActionId::NewTerminal,
        category: ShortcutCategory::ProjectsAndTerminals,
        label: "New terminal",
        default_binding: "Mod+Shift+T",
        code_scoped: false,
    },
    ShortcutSpec {
        id: ShortcutActionId::CloseTerminal,
        category: ShortcutCategory::ProjectsAndTerminals,
        label: "Close terminal",
        default_binding: "Mod+Shift+W",
        code_scoped: false,
    },
    ShortcutSpec {
        id: ShortcutActionId::PreviousTerminal,
        category: ShortcutCategory::ProjectsAndTerminals,
        label: "Previous terminal",
        default_binding: "Mod+PageUp",
        code_scoped: false,
    },
    ShortcutSpec {
        id: ShortcutActionId::NextTerminal,
        category: ShortcutCategory::ProjectsAndTerminals,
        label: "Next terminal",
        default_binding: "Mod+PageDown",
        code_scoped: false,
    },
    ShortcutSpec {
        id: ShortcutActionId::OpenFiles,
        category: ShortcutCategory::SurfacesAndPanels,
        label: "Open Files view",
        default_binding: "Mod+Shift+E",
        code_scoped: false,
    },
    ShortcutSpec {
        id: ShortcutActionId::OpenIssues,
        category: ShortcutCategory::SurfacesAndPanels,
        label: "Open Issues Surface",
        default_binding: "Mod+Shift+I",
        code_scoped: false,
    },
    ShortcutSpec {
        id: ShortcutActionId::OpenPullRequests,
        category: ShortcutCategory::SurfacesAndPanels,
        label: "Open Pull request Surface",
        default_binding: "Mod+Shift+G",
        code_scoped: false,
    },
    ShortcutSpec {
        id: ShortcutActionId::ToggleMaximizeHalf,
        category: ShortcutCategory::SurfacesAndPanels,
        label: "Maximize / Restore active centre half",
        default_binding: "Mod+Shift+Enter",
        code_scoped: false,
    },
    ShortcutSpec {
        id: ShortcutActionId::SaveFile,
        category: ShortcutCategory::Code,
        label: "Save file",
        default_binding: "Mod+S",
        code_scoped: true,
    },
    ShortcutSpec {
        id: ShortcutActionId::SaveAllFiles,
        category: ShortcutCategory::Code,
        label: "Save all files",
        default_binding: "Mod+Shift+S",
        code_scoped: true,
    },
];

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShortcutOverrides(pub HashMap<ShortcutActionId, String>);

impl ShortcutOverrides {
    pub fn effective(&self, id: ShortcutActionId) -> &str {
        if let Some(custom) = self.0.get(&id) {
            custom.as_str()
        } else {
            default_binding(id)
        }
    }

    pub fn is_customized(&self, id: ShortcutActionId) -> bool {
        self.0
            .get(&id)
            .is_some_and(|value| value != default_binding(id))
    }

    pub fn set(&mut self, id: ShortcutActionId, binding: String) {
        if binding == default_binding(id) {
            self.0.remove(&id);
        } else {
            self.0.insert(id, binding);
        }
    }

    pub fn reset(&mut self, id: ShortcutActionId) {
        self.0.remove(&id);
    }

    pub fn reset_all(&mut self) {
        self.0.clear();
    }

    /// Converts `"Mod+Shift+O"` into GPUI keybinding syntax (`"cmd-shift-o"` on macOS, `"ctrl-shift-o"` elsewhere).
    pub fn to_gpui_keystroke(binding: &str) -> Option<String> {
        let trimmed = binding.trim();
        if trimmed.is_empty() {
            return None;
        }
        let is_mac = cfg!(target_os = "macos");
        let mut parts = Vec::new();
        for token in trimmed.split('+') {
            let mapped = match token {
                "Mod" => {
                    if is_mac {
                        "cmd"
                    } else {
                        "ctrl"
                    }
                }
                "Ctrl" => "ctrl",
                "Meta" => "cmd",
                "Alt" => "alt",
                "Shift" => "shift",
                "PageUp" => "pageup",
                "PageDown" => "pagedown",
                "Enter" => "enter",
                "Escape" => "escape",
                other => return Some(finish_keystroke(&parts, other)),
            };
            parts.push(mapped);
        }
        None
    }

    /// Formats `"Mod+Shift+O"` for UI display (`⇧⌘O` on macOS, `Ctrl+Shift+O` on Win/Linux).
    pub fn format_display(binding: &str) -> String {
        if binding.trim().is_empty() {
            return "Unassigned".to_string();
        }
        let is_mac = cfg!(target_os = "macos");
        if !is_mac {
            return binding.replace("Mod", "Ctrl");
        }
        let mut out = String::new();
        for token in binding.split('+') {
            match token {
                "Ctrl" => out.push('⌃'),
                "Alt" => out.push('⌥'),
                "Shift" => out.push('⇧'),
                "Mod" | "Meta" => out.push('⌘'),
                "PageUp" => out.push_str("PgUp"),
                "PageDown" => out.push_str("PgDn"),
                "Enter" => out.push('↵'),
                "Escape" => out.push_str("Esc"),
                other => out.push_str(other),
            }
        }
        out
    }

    /// Returns true if a normalized binding is a bare `Escape` or bare `Ctrl+<a-z>`,
    /// which are reserved for the PTY when a Terminal has focus unless explicitly overridden.
    pub fn is_terminal_control_binding(binding: &str) -> bool {
        let resolved = if cfg!(target_os = "macos") {
            binding.replace("Mod", "Meta")
        } else {
            binding.replace("Mod", "Ctrl")
        };
        if resolved.eq_ignore_ascii_case("Escape") {
            return true;
        }
        let parts: Vec<&str> = resolved.split('+').collect();
        parts.len() == 2
            && parts[0].eq_ignore_ascii_case("Ctrl")
            && parts[1].len() == 1
            && parts[1]
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic())
    }

    /// Finds duplicate non-empty bindings across all 14 actions.
    pub fn find_duplicates(&self) -> HashMap<ShortcutActionId, Vec<ShortcutActionId>> {
        let mut by_binding: HashMap<String, Vec<ShortcutActionId>> = HashMap::new();
        for spec in SHORTCUT_SPECS {
            let b = self.effective(spec.id).trim();
            if !b.is_empty() {
                by_binding.entry(b.to_string()).or_default().push(spec.id);
            }
        }
        let mut dupes = HashMap::new();
        for ids in by_binding.into_values() {
            if ids.len() > 1 {
                for &id in &ids {
                    let others: Vec<_> = ids.iter().copied().filter(|&x| x != id).collect();
                    dupes.insert(id, others);
                }
            }
        }
        dupes
    }
}

fn finish_keystroke(parts: &[&str], key: &str) -> String {
    let lower = key.to_ascii_lowercase();
    if parts.is_empty() {
        lower
    } else {
        format!("{}-{lower}", parts.join("-"))
    }
}

pub fn default_binding(id: ShortcutActionId) -> &'static str {
    for spec in SHORTCUT_SPECS {
        if spec.id == id {
            return spec.default_binding;
        }
    }
    ""
}
