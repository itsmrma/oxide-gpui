use oxide_core::Core;
use oxide_theme::{AppStore, storage_keys};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WordWrap {
    #[default]
    Off,
    On,
    WordWrapColumn,
    Bounded,
}

impl WordWrap {
    pub const ALL: [Self; 4] = [Self::Off, Self::On, Self::WordWrapColumn, Self::Bounded];

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::On => "On",
            Self::WordWrapColumn => "At column",
            Self::Bounded => "Bounded",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LineNumbers {
    #[default]
    On,
    Off,
    Relative,
}

impl LineNumbers {
    pub const ALL: [Self; 3] = [Self::On, Self::Off, Self::Relative];

    pub fn label(self) -> &'static str {
        match self {
            Self::On => "On",
            Self::Off => "Off",
            Self::Relative => "Relative",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RenderWhitespace {
    None,
    Boundary,
    #[default]
    Selection,
    Trailing,
    All,
}

impl RenderWhitespace {
    pub const ALL: [Self; 5] = [
        Self::None,
        Self::Boundary,
        Self::Selection,
        Self::Trailing,
        Self::All,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Boundary => "Boundary",
            Self::Selection => "Selection",
            Self::Trailing => "Trailing",
            Self::All => "All",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AutoIndent {
    None,
    Keep,
    Brackets,
    Advanced,
    #[default]
    Full,
}

impl AutoIndent {
    pub const ALL: [Self; 5] = [
        Self::None,
        Self::Keep,
        Self::Brackets,
        Self::Advanced,
        Self::Full,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Keep => "Keep",
            Self::Brackets => "Brackets",
            Self::Advanced => "Advanced",
            Self::Full => "Full",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CursorStyle {
    #[default]
    Line,
    Block,
    Underline,
    LineThin,
    BlockOutline,
    UnderlineThin,
}

impl CursorStyle {
    pub const ALL: [Self; 6] = [
        Self::Line,
        Self::Block,
        Self::Underline,
        Self::LineThin,
        Self::BlockOutline,
        Self::UnderlineThin,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Line => "Line",
            Self::Block => "Block",
            Self::Underline => "Underline",
            Self::LineThin => "Thin line",
            Self::BlockOutline => "Block outline",
            Self::UnderlineThin => "Thin underline",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CursorBlinking {
    #[default]
    Blink,
    Smooth,
    Phase,
    Expand,
    Solid,
}

impl CursorBlinking {
    pub const ALL: [Self; 5] = [
        Self::Blink,
        Self::Smooth,
        Self::Phase,
        Self::Expand,
        Self::Solid,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Blink => "Blink",
            Self::Smooth => "Smooth",
            Self::Phase => "Phase",
            Self::Expand => "Expand",
            Self::Solid => "Solid",
        }
    }
}

pub const TAB_SIZE_OPTIONS: [u8; 3] = [2, 4, 8];
pub const LINE_HEIGHT_OPTIONS: [u16; 7] = [0, 12, 14, 15, 16, 18, 20];

/// All 16 Code editor preferences persisted under [`storage_keys::CODE_EDITOR`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeEditorSettings {
    #[serde(default = "default_tab_size")]
    pub tab_size: u8,
    #[serde(default = "default_true")]
    pub insert_spaces: bool,
    #[serde(default)]
    pub word_wrap: WordWrap,
    #[serde(default)]
    pub line_numbers: LineNumbers,
    #[serde(default)]
    pub minimap: bool,
    #[serde(default = "default_true")]
    pub sticky_scroll: bool,
    #[serde(default)]
    pub render_whitespace: RenderWhitespace,
    #[serde(default = "default_true")]
    pub bracket_pair_colorization: bool,
    #[serde(default)]
    pub font_ligatures: bool,
    #[serde(default)]
    pub auto_indent: AutoIndent,
    #[serde(default = "default_true")]
    pub format_on_paste: bool,
    #[serde(default = "default_true")]
    pub smooth_scrolling: bool,
    #[serde(default)]
    pub scroll_beyond_last_line: bool,
    #[serde(default)]
    pub cursor_style: CursorStyle,
    #[serde(default)]
    pub cursor_blinking: CursorBlinking,
    #[serde(default)]
    pub line_height: f32,
}

fn default_tab_size() -> u8 {
    4
}

fn default_true() -> bool {
    true
}

impl Default for CodeEditorSettings {
    fn default() -> Self {
        Self {
            tab_size: 4,
            insert_spaces: true,
            word_wrap: WordWrap::Off,
            line_numbers: LineNumbers::On,
            minimap: false,
            sticky_scroll: true,
            render_whitespace: RenderWhitespace::Selection,
            bracket_pair_colorization: true,
            font_ligatures: false,
            auto_indent: AutoIndent::Full,
            format_on_paste: true,
            smooth_scrolling: true,
            scroll_beyond_last_line: false,
            cursor_style: CursorStyle::Line,
            cursor_blinking: CursorBlinking::Blink,
            line_height: 0.0,
        }
    }
}

impl CodeEditorSettings {
    pub fn normalized(mut self) -> Self {
        if !TAB_SIZE_OPTIONS.contains(&self.tab_size) {
            self.tab_size = 4;
        }
        if self.line_height != 0.0
            && (!self.line_height.is_finite() || self.line_height < 1.0 || self.line_height > 4.0)
        {
            self.line_height = 0.0;
        }
        self
    }

    pub fn line_height_tenths(&self) -> u16 {
        if self.line_height <= 0.0 {
            0
        } else {
            (self.line_height * 10.0).round() as u16
        }
    }

    pub fn set_line_height_tenths(&mut self, tenths: u16) {
        self.line_height = if tenths == 0 {
            0.0
        } else {
            f32::from(tenths) / 10.0
        };
    }

    pub fn load(core: &Core) -> Self {
        AppStore::get_json::<Self>(core, storage_keys::CODE_EDITOR)
            .map(Self::normalized)
            .unwrap_or_default()
    }

    pub fn save(&self, core: &Core) -> Self {
        let normalized = self.clone().normalized();
        AppStore::set_json(core, storage_keys::CODE_EDITOR, &normalized);
        normalized
    }

    pub fn reset(core: &Core) -> Self {
        let defaults = Self::default();
        AppStore::set_json(core, storage_keys::CODE_EDITOR, &defaults);
        defaults
    }
}

pub fn line_height_label(tenths: u16) -> String {
    if tenths == 0 {
        "Default".to_string()
    } else {
        format!("{:.1}×", f32::from(tenths) / 10.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_settings_normalize_invalid_values() {
        let raw = CodeEditorSettings {
            tab_size: 99,
            line_height: 10.0,
            ..Default::default()
        }
        .normalized();
        assert_eq!(raw.tab_size, 4);
        assert_eq!(raw.line_height, 0.0);
    }

    #[test]
    fn code_settings_line_height_roundtrip() {
        let mut settings = CodeEditorSettings::default();
        settings.set_line_height_tenths(15);
        assert_eq!(settings.line_height_tenths(), 15);
        assert_eq!(line_height_label(15), "1.5×");
        assert_eq!(line_height_label(0), "Default");
    }
}
