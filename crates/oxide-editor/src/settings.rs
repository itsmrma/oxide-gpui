use oxide_core::Core;
use oxide_theme::{AppStore, storage_keys};
use serde::{Deserialize, Serialize};

/// Whitespace rendering mode in the code editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WhitespaceMode {
    #[default]
    None,
    Boundary,
    Selection,
    Trailing,
    All,
}

/// Cursor shape in the code editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EditorCursorStyle {
    #[default]
    Line,
    Block,
    Underline,
    LineThin,
    BlockOutline,
    UnderlineThin,
}

/// Cursor blinking animation style in the code editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EditorCursorBlinking {
    #[default]
    Blink,
    Smooth,
    Phase,
    Expand,
    Solid,
}

/// Persisted Code editor preferences stored under `oxide_theme::storage_keys::CODE_EDITOR`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CodeEditorSettings {
    pub tab_size: usize,
    pub insert_spaces: bool,
    pub word_wrap: bool,
    pub line_numbers: bool,
    pub minimap: bool,
    pub sticky_scroll: bool,
    pub render_whitespace: WhitespaceMode,
    pub bracket_pair_colorization: bool,
    pub font_ligatures: bool,
    pub line_height: f32,
    pub auto_indent: bool,
    pub format_on_paste: bool,
    pub smooth_scrolling: bool,
    pub scroll_beyond_last_line: bool,
    pub cursor_style: EditorCursorStyle,
    pub cursor_blinking: EditorCursorBlinking,
}

impl Default for CodeEditorSettings {
    fn default() -> Self {
        Self {
            tab_size: 4,
            insert_spaces: true,
            word_wrap: false,
            line_numbers: true,
            minimap: false,
            sticky_scroll: false,
            render_whitespace: WhitespaceMode::None,
            bracket_pair_colorization: true,
            font_ligatures: false,
            line_height: 1.5,
            auto_indent: true,
            format_on_paste: false,
            smooth_scrolling: true,
            scroll_beyond_last_line: true,
            cursor_style: EditorCursorStyle::Line,
            cursor_blinking: EditorCursorBlinking::Blink,
        }
    }
}

impl CodeEditorSettings {
    /// Loads settings from `Core`'s SQLite `app_state`, falling back to defaults.
    pub fn load(core: &Core) -> Self {
        AppStore::get_json::<Self>(core, storage_keys::CODE_EDITOR)
            .unwrap_or_default()
            .normalized()
    }

    /// Saves settings to `Core`'s SQLite `app_state`.
    pub fn save(&self, core: &Core) {
        AppStore::set_json(core, storage_keys::CODE_EDITOR, &self.clone().normalized());
    }

    /// Clamps numeric fields to safe ranges.
    pub fn normalized(mut self) -> Self {
        self.tab_size = self.tab_size.clamp(1, 8);
        self.line_height = if self.line_height.is_finite() {
            self.line_height.clamp(1.0, 2.5)
        } else {
            1.5
        };
        self
    }
}
