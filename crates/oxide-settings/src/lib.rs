//! Native GPUI Settings view, Project palette, and in-app updater.

mod appearance_section;
mod code_section;
pub mod code_settings;
mod github_section;
pub mod project_palette;
mod session_section;
mod settings_view;
mod shortcuts_section;
mod terminal_section;
mod ui_helpers;
pub mod update_button;
mod update_flow;
pub mod updates;
mod updates_section;

use gpui_kit::SharedString;
use oxide_core::ProjectSummary;
use oxide_theme::{AppearanceSettings, ExternalLinkRequest, ShortcutOverrides};

pub use code_settings::CodeEditorSettings;
pub use project_palette::ProjectPalette;
pub use settings_view::SettingsView;
pub use update_button::UpdateButton;
pub use update_flow::package_manager_command;
pub use updates::{NativeUpdater, UpdateFeed, parse_update_feed_json};

pub enum SettingsEvent {
    Close,
    AppearanceUpdated(AppearanceSettings),
    ShortcutsUpdated(ShortcutOverrides),
    CodeSettingsUpdated,
    SessionRestoreChanged(bool),
    ExternalLink(ExternalLinkRequest),
    RequestRestartForUpdate,
}

pub enum ProjectPaletteEvent {
    Close,
    ProjectOpened(ProjectSummary),
    ExternalLink(ExternalLinkRequest),
}

pub enum UpdateButtonEvent {
    ExternalLink(ExternalLinkRequest),
    RequestRestart,
}

pub(crate) fn external_link_request(url: &str) -> ExternalLinkRequest {
    let host = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .and_then(|rest| rest.split('/').next())
        .unwrap_or("");
    ExternalLinkRequest {
        url: SharedString::from(url.to_string()),
        host: SharedString::from(host.to_string()),
    }
}
