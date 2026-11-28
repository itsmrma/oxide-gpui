use gpui_kit::component::{Colorize as _, ThemeMode};
use gpui_kit::{Global, Hsla, SharedString, hsla};
use serde::{Deserialize, Serialize};

/// Window and panel geometry constants matching the original Oxide layout.
pub const WINDOW_DEFAULT_WIDTH: f32 = 1280.0;
pub const WINDOW_DEFAULT_HEIGHT: f32 = 800.0;
pub const WINDOW_MIN_WIDTH: f32 = 1064.0;
pub const WINDOW_MIN_HEIGHT: f32 = 560.0;

pub const TITLEBAR_HEIGHT: f32 = 34.0;
pub const PANEL_BAR_HEIGHT: f32 = 36.0;
pub const STATUS_BAR_HEIGHT: f32 = 26.0;

pub const SIDEBAR_DEFAULT: f32 = 240.0;
pub const SIDEBAR_COMPACT: f32 = 208.0;
pub const SIDEBAR_COMPACT_WINDOW: f32 = 1100.0;
pub const SIDEBAR_MIN: f32 = 160.0;
pub const SIDEBAR_MAX: f32 = 400.0;

pub const CENTRE_MIN: f32 = 360.0;
pub const HALF_MIN: f32 = 360.0;
pub const NARROW_CENTRE: f32 = HALF_MIN * 2.0;

pub const TOOLS_MIN: f32 = 320.0;
pub const TOOLS_FIT: f32 = 496.0;
pub const TOOLS_MAX: f32 = 800.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OxideMode {
    #[default]
    Dark,
    Light,
}

impl OxideMode {
    pub fn is_dark(self) -> bool {
        matches!(self, Self::Dark)
    }

    pub fn to_theme_mode(self) -> ThemeMode {
        match self {
            Self::Dark => ThemeMode::Dark,
            Self::Light => ThemeMode::Light,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FontRole {
    Ui,
    Code,
    Terminal,
    Surfaces,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FontSpec {
    pub family: SharedString,
    pub size: u16,
    pub weight: u16,
}

impl FontSpec {
    pub fn clamped(mut self) -> Self {
        self.size = self.size.clamp(10, 32);
        self.weight = match self.weight {
            400 | 500 | 600 | 700 => self.weight,
            w if w < 450 => 400,
            w if w < 550 => 500,
            w if w < 650 => 600,
            _ => 700,
        };
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppearanceSettings {
    pub mode: OxideMode,
    pub ui: FontSpec,
    pub code: FontSpec,
    pub terminal: FontSpec,
    pub surfaces: Option<FontSpec>,
    pub show_system_fonts: bool,
}

impl Default for AppearanceSettings {
    fn default() -> Self {
        Self {
            mode: OxideMode::Dark,
            ui: FontSpec {
                family: SharedString::from("Inter"),
                size: 13,
                weight: 400,
            },
            code: FontSpec {
                family: SharedString::from("JetBrains Mono"),
                size: 13,
                weight: 400,
            },
            terminal: FontSpec {
                family: SharedString::from("JetBrains Mono"),
                size: 13,
                weight: 400,
            },
            surfaces: None,
            show_system_fonts: false,
        }
    }
}

impl AppearanceSettings {
    pub fn normalized(mut self) -> Self {
        self.ui = self.ui.clamped();
        self.code = self.code.clamped();
        self.terminal = self.terminal.clamped();
        self.surfaces = self.surfaces.map(FontSpec::clamped);
        self
    }

    pub fn effective_surfaces(&self) -> &FontSpec {
        self.surfaces.as_ref().unwrap_or(&self.ui)
    }
}

/// 16-color ANSI palette + computed terminal surface colors.
#[derive(Debug, Clone, Copy)]
pub struct AnsiPalette {
    pub background: Hsla,
    pub foreground: Hsla,
    pub output_foreground: Hsla,
    pub cursor: Hsla,
    pub selection: Hsla,
    pub failed_background: Hsla,
    pub normal: [Hsla; 8],
    pub bright: [Hsla; 8],
}

/// Exact Oxide Titanium semantic color palette available as a GPUI Global.
#[derive(Debug, Clone)]
pub struct OxideTokens {
    pub appearance: AppearanceSettings,
    pub bg: Hsla,
    pub surface: Hsla,
    pub elevated: Hsla,
    pub element: Hsla,
    pub border: Hsla,
    pub border_focused: Hsla,
    pub control_border: Hsla,
    pub btn_bg: Hsla,
    pub btn_hover: Hsla,
    pub btn_active: Hsla,
    pub fg: Hsla,
    pub fg_bright: Hsla,
    pub fg_muted: Hsla,
    pub fg_faint: Hsla,
    pub accent: Hsla,
    pub accent_hover: Hsla,
    pub accent_pressed: Hsla,
    pub accent_text: Hsla,
    pub accent_fg: Hsla,
    pub focus_ring: Hsla,
    pub success: Hsla,
    pub error: Hsla,
    pub warning: Hsla,
    pub hint: Hsla,
    pub danger: Hsla,
    pub danger_hover: Hsla,
    pub danger_active: Hsla,
    pub on_danger: Hsla,
    pub selection_bg: Hsla,
    pub backdrop: Hsla,
    pub ansi: AnsiPalette,
}

impl Global for OxideTokens {}

impl OxideTokens {
    pub fn global(cx: &gpui_kit::App) -> &Self {
        cx.global::<Self>()
    }

    pub fn from_appearance(settings: &AppearanceSettings) -> Self {
        let settings = settings.clone().normalized();
        if settings.mode.is_dark() {
            Self::dark(settings)
        } else {
            Self::light(settings)
        }
    }

    fn dark(appearance: AppearanceSettings) -> Self {
        Self {
            appearance,
            bg: hex("#1C1C1E"),
            surface: hex("#242426"),
            elevated: hex("#2C2C2E"),
            element: hex("#3A3A3C"),
            border: hex("#333335"),
            border_focused: hex("#48484A"),
            control_border: hex("#48484A"),
            btn_bg: hex("#2C2C2E"),
            btn_hover: hex("#343436"),
            btn_active: hex("#3A3A3C"),
            fg: hex("#E8E6E1"),
            fg_bright: hex("#FFFFFF"),
            fg_muted: hex("#B3B1AB"),
            fg_faint: hex("#9A9892"),
            accent: hex("#1F6AD5"),
            accent_hover: hex("#2472DF"),
            accent_pressed: hex("#1A5DBB"),
            accent_text: hex("#58A6FF"),
            accent_fg: hex("#FFFFFF"),
            focus_ring: hex("#58A6FF"),
            success: hex("#5FCB8F"),
            error: hex("#F27A72"),
            warning: hex("#E8B84F"),
            hint: hex("#B79CF0"),
            danger: hex("#C93B32"),
            danger_hover: hex("#B3322A"),
            danger_active: hex("#9C2B24"),
            on_danger: hex("#FFFFFF"),
            selection_bg: hex("#2A4A78"),
            backdrop: hsla(0.0, 0.0, 0.0, 0.53),
            ansi: AnsiPalette {
                background: hex("#1C1C1E"),
                foreground: hex("#E8E6E1"),
                output_foreground: hex("#C3C2BE"),
                cursor: hex("#58A6FF"),
                selection: hex("#2A4A78"),
                failed_background: hex("#312526"),
                normal: [
                    hex("#2C2C2E"),
                    hex("#F27A72"),
                    hex("#5FCB8F"),
                    hex("#E8B84F"),
                    hex("#78A9F0"),
                    hex("#C9A8F0"),
                    hex("#7DD3D8"),
                    hex("#E8E6E1"),
                ],
                bright: [
                    hex("#8A8883"),
                    hex("#FF9A92"),
                    hex("#86E0AE"),
                    hex("#F5CF7E"),
                    hex("#9DC2F7"),
                    hex("#DBC2F9"),
                    hex("#A1E6EA"),
                    hex("#FFFFFF"),
                ],
            },
        }
    }

    fn light(appearance: AppearanceSettings) -> Self {
        Self {
            appearance,
            bg: hex("#FBFBFA"),
            surface: hex("#F2F1EE"),
            elevated: hex("#E9E8E4"),
            element: hex("#DEDDD8"),
            border: hex("#DEDDD8"),
            border_focused: hex("#BDBCB7"),
            control_border: hex("#C7C6C1"),
            btn_bg: hex("#F2F1EE"),
            btn_hover: hex("#E9E8E4"),
            btn_active: hex("#DEDDD8"),
            fg: hex("#2C2C2E"),
            fg_bright: hex("#1C1C1E"),
            fg_muted: hex("#5F5E5A"),
            fg_faint: hex("#62615C"),
            accent: hex("#0969DA"),
            accent_hover: hex("#0860C7"),
            accent_pressed: hex("#0757B5"),
            accent_text: hex("#0860C7"),
            accent_fg: hex("#FFFFFF"),
            focus_ring: hex("#0969DA"),
            success: hex("#15703C"),
            error: hex("#C4281F"),
            warning: hex("#8A5A00"),
            hint: hex("#7148C0"),
            danger: hex("#C4281F"),
            danger_hover: hex("#A5201A"),
            danger_active: hex("#8E1B16"),
            on_danger: hex("#FFFFFF"),
            selection_bg: hex("#BCD6F5"),
            backdrop: hsla(220.0 / 360.0, 0.32, 0.12, 0.24),
            ansi: AnsiPalette {
                background: hex("#FBFBFA"),
                foreground: hex("#2C2C2E"),
                output_foreground: hex("#515153"),
                cursor: hex("#0969DA"),
                selection: hex("#BCD6F5"),
                failed_background: hex("#F6E6E4"),
                normal: [
                    hex("#2C2C2E"),
                    hex("#C4281F"),
                    hex("#15703C"),
                    hex("#8A5A00"),
                    hex("#0969DA"),
                    hex("#7148C0"),
                    hex("#0B7285"),
                    hex("#62615C"),
                ],
                bright: [
                    hex("#62615C"),
                    hex("#A5201A"),
                    hex("#0F5A30"),
                    hex("#6E4700"),
                    hex("#0757B5"),
                    hex("#5B38A0"),
                    hex("#095C6B"),
                    hex("#1C1C1E"),
                ],
            },
        }
    }
}

pub fn hex(raw: &str) -> Hsla {
    Hsla::parse_hex(raw).unwrap_or_else(|_| hsla(0.0, 0.0, 0.5, 1.0))
}
