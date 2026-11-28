use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::skeleton::Skeleton;
use gpui_kit::component::{ActiveTheme as _, Sizable as _, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, Hsla, IntoElement, ParentElement as _, RenderOnce,
    SharedString, Styled as _, Window, div, px,
};

use crate::icons::OxideIcon;
use crate::tokens::OxideTokens;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PillVariant {
    #[default]
    Neutral,
    Accent,
    Success,
    Danger,
    Warning,
    Hint,
}

#[derive(IntoElement)]
pub struct StatusPill {
    label: SharedString,
    variant: PillVariant,
}

impl StatusPill {
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            variant: PillVariant::Neutral,
        }
    }

    pub fn variant(mut self, variant: PillVariant) -> Self {
        self.variant = variant;
        self
    }
}

impl RenderOnce for StatusPill {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = OxideTokens::global(cx);
        let (bg, fg, border) = match self.variant {
            PillVariant::Neutral => (tokens.element, tokens.fg_muted, tokens.border),
            PillVariant::Accent => (
                tokens.accent.opacity(0.16),
                tokens.accent_text,
                tokens.accent.opacity(0.32),
            ),
            PillVariant::Success => (
                tokens.success.opacity(0.14),
                tokens.success,
                tokens.success.opacity(0.32),
            ),
            PillVariant::Danger => (
                tokens.error.opacity(0.14),
                tokens.error,
                tokens.error.opacity(0.32),
            ),
            PillVariant::Warning => (
                tokens.warning.opacity(0.14),
                tokens.warning,
                tokens.warning.opacity(0.32),
            ),
            PillVariant::Hint => (
                tokens.hint.opacity(0.14),
                tokens.hint,
                tokens.hint.opacity(0.32),
            ),
        };

        div()
            .px_2()
            .py(px(1.0))
            .rounded_full()
            .border_1()
            .border_color(border)
            .bg(bg)
            .text_color(fg)
            .text_xs()
            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
            .whitespace_nowrap()
            .child(self.label)
    }
}

#[derive(IntoElement)]
pub struct EmptyState {
    icon: Option<OxideIcon>,
    title: SharedString,
    description: Option<SharedString>,
    action: Option<AnyElement>,
}

impl EmptyState {
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self {
            icon: None,
            title: title.into(),
            description: None,
            action: None,
        }
    }

    pub fn icon(mut self, icon: OxideIcon) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.action = Some(action.into_any_element());
        self
    }
}

impl RenderOnce for EmptyState {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = OxideTokens::global(cx);
        let mut root = v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap_2()
            .p_6();

        if let Some(icon) = self.icon {
            root = root.child(icon.icon().large().text_color(tokens.fg_faint));
        }

        root = root.child(
            div()
                .text_sm()
                .font_weight(gpui_kit::FontWeight::MEDIUM)
                .text_color(tokens.fg)
                .child(self.title),
        );

        if let Some(desc) = self.description {
            root = root.child(
                div()
                    .text_xs()
                    .text_color(tokens.fg_muted)
                    .max_w(px(340.0))
                    .text_center()
                    .child(desc),
            );
        }

        if let Some(action) = self.action {
            root = root.child(div().pt_1().child(action));
        }

        root
    }
}

#[derive(IntoElement)]
pub struct KeyCap {
    label: SharedString,
}

impl KeyCap {
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
        }
    }
}

impl RenderOnce for KeyCap {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = OxideTokens::global(cx);
        div()
            .px_1p5()
            .py(px(1.0))
            .rounded(px(4.0))
            .bg(tokens.elevated)
            .border_1()
            .border_color(tokens.control_border)
            .text_color(tokens.fg_muted)
            .text_xs()
            .font_family(tokens.appearance.code.family.clone())
            .child(self.label)
    }
}

type DismissHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

#[derive(IntoElement)]
pub struct ErrorBanner {
    id: ElementId,
    message: SharedString,
    on_dismiss: Option<DismissHandler>,
}

impl ErrorBanner {
    pub fn new(id: impl Into<ElementId>, message: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            message: message.into(),
            on_dismiss: None,
        }
    }

    pub fn on_dismiss(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_dismiss = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for ErrorBanner {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = OxideTokens::global(cx);
        let mut row = h_flex()
            .w_full()
            .px_3()
            .py_1p5()
            .gap_2()
            .items_center()
            .justify_between()
            .bg(tokens.error.opacity(0.14))
            .border_b_1()
            .border_color(tokens.error.opacity(0.32))
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .min_w_0()
                    .flex_1()
                    .child(
                        OxideIcon::CircleAlert
                            .icon()
                            .small()
                            .text_color(tokens.error),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(tokens.fg)
                            .truncate()
                            .child(self.message),
                    ),
            );

        if let Some(on_dismiss) = self.on_dismiss {
            row = row.child(
                Button::new((self.id, "dismiss"))
                    .ghost()
                    .xsmall()
                    .icon(OxideIcon::Close.lucide())
                    .on_click(move |ev, window, cx| on_dismiss(ev, window, cx)),
            );
        }

        row
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkeletonKind {
    List,
    Detail,
    Tree,
    Code,
}

#[derive(IntoElement)]
pub struct LoadingSkeleton {
    kind: SkeletonKind,
}

impl LoadingSkeleton {
    pub fn new(kind: SkeletonKind) -> Self {
        Self { kind }
    }
}

impl RenderOnce for LoadingSkeleton {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        match self.kind {
            SkeletonKind::List => v_flex()
                .gap_3()
                .p_3()
                .child(Skeleton::new().h_5().w_3_4())
                .child(Skeleton::new().h_4().w_full().secondary())
                .child(Skeleton::new().h_5().w_2_3())
                .child(Skeleton::new().h_4().w_5_6().secondary()),
            SkeletonKind::Detail => v_flex()
                .gap_3()
                .p_4()
                .child(Skeleton::new().h_6().w_2_3())
                .child(Skeleton::new().h_4().w_1_3().secondary())
                .child(Skeleton::new().h_24().w_full())
                .child(Skeleton::new().h_16().w_full().secondary()),
            SkeletonKind::Tree => v_flex()
                .gap_2()
                .p_2()
                .child(Skeleton::new().h_4().w_5_6())
                .child(Skeleton::new().h_4().w_3_4().secondary())
                .child(Skeleton::new().h_4().w_4_5())
                .child(Skeleton::new().h_4().w_2_3().secondary()),
            SkeletonKind::Code => v_flex()
                .gap_2()
                .p_4()
                .child(Skeleton::new().h_4().w_1_2())
                .child(Skeleton::new().h_4().w_3_4().secondary())
                .child(Skeleton::new().h_4().w_2_3())
                .child(Skeleton::new().h_4().w_5_6().secondary()),
        }
    }
}

#[derive(IntoElement)]
pub struct AvatarBadge {
    login: SharedString,
    size_px: f32,
}

impl AvatarBadge {
    pub fn new(login: impl Into<SharedString>) -> Self {
        Self {
            login: login.into(),
            size_px: 20.0,
        }
    }

    pub fn size_px(mut self, size_px: f32) -> Self {
        self.size_px = size_px;
        self
    }
}

impl RenderOnce for AvatarBadge {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = OxideTokens::global(cx);
        let initial: SharedString = self
            .login
            .chars()
            .next()
            .map(|c| c.to_ascii_uppercase().to_string())
            .unwrap_or_else(|| "?".to_string())
            .into();
        let tint = avatar_tint(&self.login, tokens);

        div()
            .size(px(self.size_px))
            .rounded_full()
            .bg(tint.opacity(0.2))
            .border_1()
            .border_color(tint.opacity(0.45))
            .flex()
            .items_center()
            .justify_center()
            .text_xs()
            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
            .text_color(tint)
            .child(initial)
    }
}

fn avatar_tint(login: &str, tokens: &OxideTokens) -> Hsla {
    let hash = login
        .bytes()
        .fold(0u32, |acc, b| acc.wrapping_mul(31).wrapping_add(b as u32));
    match hash % 5 {
        0 => tokens.accent_text,
        1 => tokens.success,
        2 => tokens.hint,
        3 => tokens.warning,
        _ => tokens.error,
    }
}

#[derive(IntoElement)]
pub struct Divider;

impl RenderOnce for Divider {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        div().w_full().h(px(1.0)).bg(cx.theme().border)
    }
}
