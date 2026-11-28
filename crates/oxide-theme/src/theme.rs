use std::rc::Rc;

use gpui_kit::component::highlighter::HighlightThemeStyle;
use gpui_kit::component::{Theme, ThemeConfig, ThemeConfigColors};
use gpui_kit::{App, SharedString, px};

use crate::tokens::{AppearanceSettings, OxideMode, OxideTokens};

/// Applies Oxide Titanium Dark or Light theme + font configuration to GPUI Component
/// and installs [`OxideTokens`] as a global.
pub fn apply_oxide_theme(settings: &AppearanceSettings, cx: &mut App) {
    let normalized = settings.clone().normalized();
    let tokens = OxideTokens::from_appearance(&normalized);
    let config = Rc::new(build_theme_config(&normalized));

    Theme::update(cx, |theme| {
        theme.apply_config(&config);
        theme.font_size = px(normalized.ui.size as f32);
        theme.font_family = normalized.ui.family.clone();
        theme.mono_font_size = px(normalized.code.size as f32);
        theme.mono_font_family = normalized.code.family.clone();
        theme.radius = px(6.0);
        theme.radius_lg = px(8.0);
        theme.shadow = false;
    });

    cx.set_global(tokens);
}

fn s(value: &str) -> Option<SharedString> {
    if value.is_empty() {
        None
    } else {
        Some(SharedString::from(value.to_string()))
    }
}

pub fn build_theme_config(settings: &AppearanceSettings) -> ThemeConfig {
    let mut config = ThemeConfig::default();
    config.is_default = true;
    config.name = SharedString::from(match settings.mode {
        OxideMode::Dark => "Oxide Titanium Dark",
        OxideMode::Light => "Oxide Titanium Light",
    });
    config.mode = settings.mode.to_theme_mode();
    config.font_size = Some(settings.ui.size as f32);
    config.font_family = Some(settings.ui.family.clone());
    config.mono_font_family = Some(settings.code.family.clone());
    config.mono_font_size = Some(settings.code.size as f32);
    config.radius = Some(6);
    config.radius_lg = Some(8);
    config.shadow = Some(false);

    match settings.mode {
        OxideMode::Dark => {
            config.colors = dark_colors();
            config.highlight = Some(dark_highlight());
        }
        OxideMode::Light => {
            config.colors = light_colors();
            config.highlight = Some(light_highlight());
        }
    }
    config
}

fn dark_colors() -> ThemeConfigColors {
    let mut c = ThemeConfigColors::default();
    c.background = s("#1C1C1E");
    c.foreground = s("#E8E6E1");
    c.border = s("#333335");
    c.input = s("#48484A");
    c.ring = s("#58A6FF");
    c.accent = s("#343436");
    c.accent_foreground = s("#E8E6E1");
    c.muted = s("#242426");
    c.muted_foreground = s("#B3B1AB");
    c.primary = s("#1F6AD5");
    c.primary_hover = s("#2472DF");
    c.primary_active = s("#1A5DBB");
    c.primary_foreground = s("#FFFFFF");
    c.secondary = s("#2C2C2E");
    c.secondary_hover = s("#343436");
    c.secondary_active = s("#3A3A3C");
    c.secondary_foreground = s("#E8E6E1");
    c.button = s("#2C2C2E");
    c.button_hover = s("#343436");
    c.button_active = s("#3A3A3C");
    c.button_foreground = s("#E8E6E1");
    c.button_primary = s("#1F6AD5");
    c.button_primary_hover = s("#2472DF");
    c.button_primary_active = s("#1A5DBB");
    c.button_primary_foreground = s("#FFFFFF");
    c.button_danger = s("#C93B32");
    c.button_danger_hover = s("#B3322A");
    c.button_danger_active = s("#9C2B24");
    c.button_danger_foreground = s("#FFFFFF");
    c.danger = s("#C93B32");
    c.danger_hover = s("#B3322A");
    c.danger_active = s("#9C2B24");
    c.danger_foreground = s("#FFFFFF");
    c.success = s("#5FCB8F");
    c.success_foreground = s("#FFFFFF");
    c.warning = s("#E8B84F");
    c.warning_foreground = s("#1C1C1E");
    c.info = s("#58A6FF");
    c.info_foreground = s("#FFFFFF");
    c.link = s("#58A6FF");
    c.link_hover = s("#78B8FF");
    c.link_active = s("#58A6FF");
    c.caret = s("#E8E6E1");
    c.selection = s("#2A4A78");
    c.popover = s("#242426");
    c.popover_foreground = s("#E8E6E1");
    c.group_box = s("#242426");
    c.group_box_foreground = s("#E8E6E1");
    c.sidebar = s("#242426");
    c.sidebar_border = s("#333335");
    c.sidebar_foreground = s("#E8E6E1");
    c.sidebar_accent = s("#3A3A3C");
    c.sidebar_accent_foreground = s("#FFFFFF");
    c.sidebar_primary = s("#1F6AD5");
    c.sidebar_primary_foreground = s("#FFFFFF");
    c.title_bar = s("#242426");
    c.title_bar_border = s("#333335");
    c.status_bar = s("#242426");
    c.status_bar_border = s("#333335");
    c.tab_bar = s("#242426");
    c.tab_bar_segmented = s("#242426");
    c.tab = s("#00000000");
    c.tab_foreground = s("#B3B1AB");
    c.tab_active = s("#1C1C1E");
    c.tab_active_foreground = s("#FFFFFF");
    c.list = s("#242426");
    c.list_even = s("#242426");
    c.list_head = s("#242426");
    c.list_hover = s("#343436");
    c.list_active = s("#3A3A3C");
    c.list_active_border = s("#48484A");
    c.list_highlight_foreground = s("#58A6FF");
    c.table = s("#1C1C1E");
    c.table_even = s("#242426");
    c.table_head = s("#242426");
    c.table_head_foreground = s("#B3B1AB");
    c.table_hover = s("#2C2C2E");
    c.table_active = s("#3A3A3C");
    c.table_active_border = s("#48484A");
    c.table_row_border = s("#333335");
    c.switch = s("#3A3A3C");
    c.switch_thumb = s("#E8E6E1");
    c.skeleton = s("#2C2C2E");
    c.scrollbar = s("#00000000");
    c.scrollbar_thumb = s("#48484A");
    c.scrollbar_thumb_hover = s("#636366");
    c.drag_border = s("#58A6FF");
    c.drop_target = s("#1F6AD533");
    c.overlay = s("#00000088");
    c
}

fn light_colors() -> ThemeConfigColors {
    let mut c = ThemeConfigColors::default();
    c.background = s("#FBFBFA");
    c.foreground = s("#2C2C2E");
    c.border = s("#DEDDD8");
    c.input = s("#C7C6C1");
    c.ring = s("#0969DA");
    c.accent = s("#E9E8E4");
    c.accent_foreground = s("#2C2C2E");
    c.muted = s("#F2F1EE");
    c.muted_foreground = s("#5F5E5A");
    c.primary = s("#0969DA");
    c.primary_hover = s("#0860C7");
    c.primary_active = s("#0757B5");
    c.primary_foreground = s("#FFFFFF");
    c.secondary = s("#F2F1EE");
    c.secondary_hover = s("#E9E8E4");
    c.secondary_active = s("#DEDDD8");
    c.secondary_foreground = s("#2C2C2E");
    c.button = s("#F2F1EE");
    c.button_hover = s("#E9E8E4");
    c.button_active = s("#DEDDD8");
    c.button_foreground = s("#2C2C2E");
    c.button_primary = s("#0969DA");
    c.button_primary_hover = s("#0860C7");
    c.button_primary_active = s("#0757B5");
    c.button_primary_foreground = s("#FFFFFF");
    c.button_danger = s("#C4281F");
    c.button_danger_hover = s("#A5201A");
    c.button_danger_active = s("#8E1B16");
    c.button_danger_foreground = s("#FFFFFF");
    c.danger = s("#C4281F");
    c.danger_hover = s("#A5201A");
    c.danger_active = s("#8E1B16");
    c.danger_foreground = s("#FFFFFF");
    c.success = s("#15703C");
    c.success_foreground = s("#FFFFFF");
    c.warning = s("#8A5A00");
    c.warning_foreground = s("#FFFFFF");
    c.info = s("#0969DA");
    c.info_foreground = s("#FFFFFF");
    c.link = s("#0860C7");
    c.link_hover = s("#0757B5");
    c.link_active = s("#0757B5");
    c.caret = s("#1C1C1E");
    c.selection = s("#BCD6F5");
    c.popover = s("#F2F1EE");
    c.popover_foreground = s("#2C2C2E");
    c.group_box = s("#F2F1EE");
    c.group_box_foreground = s("#2C2C2E");
    c.sidebar = s("#F2F1EE");
    c.sidebar_border = s("#DEDDD8");
    c.sidebar_foreground = s("#2C2C2E");
    c.sidebar_accent = s("#DEDDD8");
    c.sidebar_accent_foreground = s("#1C1C1E");
    c.sidebar_primary = s("#0969DA");
    c.sidebar_primary_foreground = s("#FFFFFF");
    c.title_bar = s("#F2F1EE");
    c.title_bar_border = s("#DEDDD8");
    c.status_bar = s("#F2F1EE");
    c.status_bar_border = s("#DEDDD8");
    c.tab_bar = s("#F2F1EE");
    c.tab_bar_segmented = s("#F2F1EE");
    c.tab = s("#00000000");
    c.tab_foreground = s("#5F5E5A");
    c.tab_active = s("#FBFBFA");
    c.tab_active_foreground = s("#1C1C1E");
    c.list = s("#F2F1EE");
    c.list_even = s("#F2F1EE");
    c.list_head = s("#F2F1EE");
    c.list_hover = s("#E9E8E4");
    c.list_active = s("#DEDDD8");
    c.list_active_border = s("#BDBCB7");
    c.list_highlight_foreground = s("#0860C7");
    c.table = s("#FBFBFA");
    c.table_even = s("#F2F1EE");
    c.table_head = s("#F2F1EE");
    c.table_head_foreground = s("#5F5E5A");
    c.table_hover = s("#E9E8E4");
    c.table_active = s("#DEDDD8");
    c.table_active_border = s("#BDBCB7");
    c.table_row_border = s("#DEDDD8");
    c.switch = s("#DEDDD8");
    c.switch_thumb = s("#FFFFFF");
    c.skeleton = s("#E9E8E4");
    c.scrollbar = s("#00000000");
    c.scrollbar_thumb = s("#C7C6C1");
    c.scrollbar_thumb_hover = s("#9A9892");
    c.drag_border = s("#0969DA");
    c.drop_target = s("#0969DA26");
    c.overlay = s("#0F172A3D");
    c
}

fn dark_highlight() -> HighlightThemeStyle {
    serde_json::from_str(
        r##"{
            "editor.background": "#1C1C1E",
            "editor.foreground": "#E8E6E1",
            "editor.active_line.background": "#242426",
            "editor.line_number": "#7A7974",
            "editor.active_line_number": "#B3B1AB",
            "editor.invisible": "#333335",
            "syntax": {
                "comment": { "color": "#9A9892", "font_style": "italic" },
                "comment_doc": { "color": "#9A9892", "font_style": "italic" },
                "keyword": { "color": "#C9A8F0" },
                "string": { "color": "#A8D5A2" },
                "string.escape": { "color": "#A8D5A2" },
                "string.regex": { "color": "#A8D5A2" },
                "string.special": { "color": "#A8D5A2" },
                "number": { "color": "#E6B673" },
                "boolean": { "color": "#E6B673" },
                "constant": { "color": "#E6B673" },
                "type": { "color": "#8FC1E8" },
                "constructor": { "color": "#8FC1E8" },
                "function": { "color": "#E8E6E1" },
                "variable": { "color": "#E8E6E1" },
                "property": { "color": "#E8E6E1" },
                "operator": { "color": "#B3B1AB" }
            }
        }"##,
    )
    .unwrap_or_default()
}

fn light_highlight() -> HighlightThemeStyle {
    serde_json::from_str(
        r##"{
            "editor.background": "#FBFBFA",
            "editor.foreground": "#2C2C2E",
            "editor.active_line.background": "#F2F1EE",
            "editor.line_number": "#8A8883",
            "editor.active_line_number": "#5F5E5A",
            "editor.invisible": "#DEDDD8",
            "syntax": {
                "comment": { "color": "#62615C", "font_style": "italic" },
                "comment_doc": { "color": "#62615C", "font_style": "italic" },
                "keyword": { "color": "#7148C0" },
                "string": { "color": "#15703C" },
                "string.escape": { "color": "#15703C" },
                "string.regex": { "color": "#15703C" },
                "string.special": { "color": "#15703C" },
                "number": { "color": "#8A5A00" },
                "boolean": { "color": "#8A5A00" },
                "constant": { "color": "#8A5A00" },
                "type": { "color": "#1F5FA8" },
                "constructor": { "color": "#1F5FA8" },
                "function": { "color": "#2C2C2E" },
                "variable": { "color": "#2C2C2E" },
                "property": { "color": "#2C2C2E" },
                "operator": { "color": "#5F5E5A" }
            }
        }"##,
    )
    .unwrap_or_default()
}
