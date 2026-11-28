//! Oxide Titanium theme, design tokens, reusable UI helpers, shortcuts, storage, and events.

pub mod components;
pub mod events;
pub mod icons;
pub mod shortcuts;
pub mod storage;
pub mod theme;
pub mod tokens;

pub use components::{
    AvatarBadge, Divider, EmptyState, ErrorBanner, KeyCap, LoadingSkeleton, PillVariant,
    SkeletonKind, StatusPill,
};
pub use events::{
    AppearanceChanged, CodeEditorSettingsChanged, EditorDirtyChanged, ExternalLinkRequest,
    FileDragPayload, LanguageToolsChanged, OpenFileRequest, ShortcutsChanged, SurfaceKind,
};
pub use icons::OxideIcon;
pub use shortcuts::{
    SHORTCUT_SPECS, ShortcutActionId, ShortcutCategory, ShortcutOverrides, ShortcutSpec,
};
pub use storage::{AppStore, keys as storage_keys};
pub use theme::apply_oxide_theme;
pub use tokens::{
    AnsiPalette, AppearanceSettings, CENTRE_MIN, FontRole, FontSpec, HALF_MIN, NARROW_CENTRE,
    OxideMode, OxideTokens, PANEL_BAR_HEIGHT, SIDEBAR_COMPACT, SIDEBAR_COMPACT_WINDOW,
    SIDEBAR_DEFAULT, SIDEBAR_MAX, SIDEBAR_MIN, STATUS_BAR_HEIGHT, TITLEBAR_HEIGHT, TOOLS_FIT,
    TOOLS_MAX, TOOLS_MIN, WINDOW_DEFAULT_HEIGHT, WINDOW_DEFAULT_WIDTH, WINDOW_MIN_HEIGHT,
    WINDOW_MIN_WIDTH,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appearance_settings_clamp_size_and_weight() {
        let settings = AppearanceSettings {
            mode: OxideMode::Light,
            ui: FontSpec {
                family: "Inter".into(),
                size: 99,
                weight: 560,
            },
            ..Default::default()
        }
        .normalized();
        assert_eq!(settings.ui.size, 32);
        assert_eq!(settings.ui.weight, 600);
        assert!(!settings.mode.is_dark());
    }

    #[test]
    fn shortcuts_detect_duplicates_and_terminal_conflicts() {
        let mut overrides = ShortcutOverrides::default();
        overrides.set(ShortcutActionId::NewTerminal, "Mod+,".to_string());
        let dupes = overrides.find_duplicates();
        assert!(dupes.contains_key(&ShortcutActionId::NewTerminal));
        assert!(dupes.contains_key(&ShortcutActionId::OpenSettings));

        assert!(ShortcutOverrides::is_terminal_control_binding("Ctrl+C"));
        assert!(ShortcutOverrides::is_terminal_control_binding("Escape"));
        assert!(!ShortcutOverrides::is_terminal_control_binding(
            "Ctrl+Shift+T"
        ));
    }

    #[test]
    fn shortcuts_convert_to_gpui_keystroke() {
        let ks = ShortcutOverrides::to_gpui_keystroke("Mod+Shift+O");
        assert!(ks == Some("cmd-shift-o".to_string()) || ks == Some("ctrl-shift-o".to_string()));
        assert_eq!(ShortcutOverrides::to_gpui_keystroke(""), None);
    }
}
