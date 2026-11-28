use gpui_kit::component::select::{SearchableVec, SelectItem, SelectState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, AppContext as _, Entity, IntoElement, ParentElement as _, SharedString,
    Styled as _, Window, div, px,
};
use oxide_theme::OxideTokens;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectOption<V: Clone + PartialEq> {
    pub value: V,
    pub label: SharedString,
}

impl<V: Clone + PartialEq> SelectOption<V> {
    pub fn new(value: V, label: impl Into<SharedString>) -> Self {
        Self {
            value,
            label: label.into(),
        }
    }
}

impl<V: Clone + PartialEq + 'static> SelectItem for SelectOption<V> {
    type Value = V;

    fn title(&self) -> SharedString {
        self.label.clone()
    }

    fn value(&self) -> &Self::Value {
        &self.value
    }
}

pub fn build_select_state<V: Clone + PartialEq + 'static>(
    options: Vec<SelectOption<V>>,
    selected: &V,
    window: &mut Window,
    cx: &mut App,
) -> Entity<SelectState<SearchableVec<SelectOption<V>>>> {
    let selected_ix = options
        .iter()
        .position(|opt| &opt.value == selected)
        .map(gpui_kit::component::IndexPath::new);
    cx.new(|cx| SelectState::new(SearchableVec::new(options), selected_ix, window, cx))
}

pub fn group_title(label: impl Into<SharedString>, cx: &App) -> AnyElement {
    let tokens = OxideTokens::global(cx);
    div()
        .text_xs()
        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
        .text_color(tokens.fg_muted)
        .pt_2()
        .pb_1()
        .child(label.into())
        .into_any_element()
}

pub fn setting_card(cx: &App) -> gpui_kit::Div {
    let tokens = OxideTokens::global(cx);
    v_flex()
        .w_full()
        .bg(tokens.surface)
        .border_1()
        .border_color(tokens.border)
        .rounded(px(10.0))
        .overflow_hidden()
}

pub fn setting_row(
    label: impl Into<SharedString>,
    note: Option<SharedString>,
    control: impl IntoElement,
    with_top_border: bool,
    cx: &App,
) -> AnyElement {
    let tokens = OxideTokens::global(cx);
    let mut row = h_flex()
        .w_full()
        .px_4()
        .py_3()
        .gap_4()
        .items_center()
        .justify_between();

    if with_top_border {
        row = row.border_t_1().border_color(tokens.border);
    }

    let mut left = v_flex().gap_0p5().flex_1().min_w_0().child(
        div()
            .text_sm()
            .font_weight(gpui_kit::FontWeight::MEDIUM)
            .text_color(tokens.fg)
            .child(label.into()),
    );

    if let Some(note_text) = note {
        left = left.child(div().text_xs().text_color(tokens.fg_muted).child(note_text));
    }

    row.child(left)
        .child(
            h_flex()
                .gap_2()
                .items_center()
                .flex_shrink_0()
                .child(control),
        )
        .into_any_element()
}
