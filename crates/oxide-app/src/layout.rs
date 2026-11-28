use serde::{Deserialize, Serialize};

use oxide_theme::{
    CENTRE_MIN, NARROW_CENTRE, SIDEBAR_COMPACT, SIDEBAR_COMPACT_WINDOW, SIDEBAR_DEFAULT,
    SIDEBAR_MAX, SIDEBAR_MIN, TOOLS_FIT, TOOLS_MAX, TOOLS_MIN,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SplitHalf {
    Terminal,
    Code,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitMode {
    Terminal,
    Code,
    Split,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SplitLayout {
    pub divider: Option<f32>,
    pub maximized: Option<SplitHalf>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PanelLayout {
    pub sidebar_visible: bool,
    pub sidebar_width: f32,
    pub tools_visible: bool,
    pub tools_width: f32,
    pub centre_width: f32,
}

pub fn default_sidebar_width(window_width: f32) -> f32 {
    if window_width <= SIDEBAR_COMPACT_WINDOW {
        SIDEBAR_COMPACT
    } else {
        SIDEBAR_DEFAULT
    }
}

pub fn default_tools_width(window_width: f32) -> f32 {
    (window_width * 0.32).clamp(TOOLS_FIT, 600.0)
}

pub fn clamp_sidebar(width: f32, window_width: f32, tools_visible: bool) -> f32 {
    let tools_reserve = if tools_visible { TOOLS_MIN } else { 0.0 };
    let max = (window_width - tools_reserve - CENTRE_MIN).clamp(SIDEBAR_MIN, SIDEBAR_MAX);
    width.clamp(SIDEBAR_MIN, max)
}

pub fn clamp_tools(
    width: f32,
    window_width: f32,
    sidebar_width: f32,
    sidebar_visible: bool,
) -> f32 {
    let sidebar_reserve = if sidebar_visible { sidebar_width } else { 0.0 };
    let max = (window_width - sidebar_reserve - CENTRE_MIN).clamp(TOOLS_MIN, TOOLS_MAX);
    width.clamp(TOOLS_MIN, max)
}

pub fn compute_panel_layout(
    window_width: f32,
    mut sidebar_visible: bool,
    preferred_sidebar: Option<f32>,
    tools_visible: bool,
    preferred_tools: Option<f32>,
) -> PanelLayout {
    let compact_threshold = SIDEBAR_MIN + TOOLS_FIT + CENTRE_MIN;
    if window_width < compact_threshold && tools_visible {
        sidebar_visible = false;
    }

    let sidebar_width = if sidebar_visible {
        let base = preferred_sidebar.unwrap_or_else(|| default_sidebar_width(window_width));
        clamp_sidebar(base, window_width, tools_visible)
    } else {
        0.0
    };

    let tools_width = if tools_visible {
        let base = preferred_tools.unwrap_or_else(|| default_tools_width(window_width));
        clamp_tools(base, window_width, sidebar_width, sidebar_visible)
    } else {
        0.0
    };

    let centre_width = (window_width - sidebar_width - tools_width).max(0.0);
    PanelLayout {
        sidebar_visible,
        sidebar_width,
        tools_visible,
        tools_width,
        centre_width,
    }
}

pub fn resolve_split_mode(
    has_code: bool,
    has_terminal: bool,
    centre_width: f32,
    layout: SplitLayout,
    last_half: SplitHalf,
) -> SplitMode {
    if !has_code {
        return SplitMode::Terminal;
    }
    if !has_terminal {
        return SplitMode::Code;
    }
    if let Some(maximized) = layout.maximized {
        return match maximized {
            SplitHalf::Terminal => SplitMode::Terminal,
            SplitHalf::Code => SplitMode::Code,
        };
    }
    if centre_width > 0.0 && centre_width < NARROW_CENTRE {
        return match last_half {
            SplitHalf::Terminal => SplitMode::Terminal,
            SplitHalf::Code => SplitMode::Code,
        };
    }
    SplitMode::Split
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_mode_never_renders_empty_code_half() {
        assert_eq!(
            resolve_split_mode(false, true, 1000.0, SplitLayout::default(), SplitHalf::Code),
            SplitMode::Terminal
        );
        assert_eq!(
            resolve_split_mode(
                true,
                false,
                1000.0,
                SplitLayout::default(),
                SplitHalf::Terminal
            ),
            SplitMode::Code
        );
    }

    #[test]
    fn narrow_centre_collapses_split_to_last_half() {
        assert_eq!(
            resolve_split_mode(true, true, 700.0, SplitLayout::default(), SplitHalf::Code),
            SplitMode::Code
        );
        assert_eq!(
            resolve_split_mode(true, true, 900.0, SplitLayout::default(), SplitHalf::Code),
            SplitMode::Split
        );
    }

    #[test]
    fn compact_window_auto_hides_sidebar_when_tools_open() {
        let layout = compute_panel_layout(980.0, true, None, true, None);
        assert!(!layout.sidebar_visible);
        assert!(layout.tools_visible);
        assert!(layout.centre_width >= CENTRE_MIN - 1.0);
    }
}
