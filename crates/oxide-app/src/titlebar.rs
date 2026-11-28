use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Selectable as _, Sizable as _, TitleBar, h_flex};
use gpui_kit::{
    AnyElement, App, IntoElement, ParentElement as _, SharedString, Styled as _, Window, div,
};
use oxide_theme::{OxideIcon, OxideTokens};

pub struct TitlebarProps {
    pub sidebar_visible: bool,
    pub tools_visible: bool,
    pub open_error: Option<SharedString>,
    pub update_button: Option<AnyElement>,
}

pub fn render_titlebar(
    props: TitlebarProps,
    on_show_sidebar: impl Fn(&mut Window, &mut App) + 'static,
    on_toggle_tools: impl Fn(&mut Window, &mut App) + 'static,
    _window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let tokens = OxideTokens::global(cx);
    let mut left = h_flex().gap_1().items_center();
    if !props.sidebar_visible {
        left = left.child(
            Button::new("titlebar-show-sidebar")
                .ghost()
                .xsmall()
                .icon(OxideIcon::Sidebar.lucide())
                .tooltip("Show sidebar")
                .on_click(move |_, window, cx| on_show_sidebar(window, cx)),
        );
    }

    let mut right = h_flex().gap_1p5().items_center();
    if let Some(error) = props.open_error {
        right = right.child(
            div()
                .px_2()
                .py_0p5()
                .rounded_sm()
                .bg(tokens.error.opacity(0.14))
                .text_color(tokens.error)
                .text_xs()
                .max_w_80()
                .truncate()
                .child(error),
        );
    }
    if let Some(update_btn) = props.update_button {
        right = right.child(update_btn);
    }
    right = right.child(
        Button::new("titlebar-toggle-tools")
            .ghost()
            .xsmall()
            .selected(props.tools_visible)
            .icon(OxideIcon::Sidebar.lucide())
            .tooltip("Toggle tools panel")
            .on_click(move |_, window, cx| on_toggle_tools(window, cx)),
    );

    TitleBar::new()
        .bg(cx.theme().title_bar)
        .border_b_1()
        .border_color(cx.theme().title_bar_border)
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .pr_2()
                .child(left)
                .child(right),
        )
        .into_any_element()
}
