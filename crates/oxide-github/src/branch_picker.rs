use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::{Selectable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::{
    Anchor, App, ElementId, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    RenderOnce, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use oxide_theme::{OxideIcon, OxideTokens};

type SelectBranchHandler = Rc<dyn Fn(String, &mut Window, &mut App) + 'static>;

/// Searchable popover branch picker for selecting `head` or `base` branches.
#[derive(IntoElement)]
pub struct BranchPicker {
    id: ElementId,
    label: SharedString,
    selected: SharedString,
    branches: Vec<String>,
    search_input: Entity<InputState>,
    on_select: Option<SelectBranchHandler>,
}

impl BranchPicker {
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        selected: impl Into<SharedString>,
        branches: Vec<String>,
        search_input: Entity<InputState>,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            selected: selected.into(),
            branches,
            search_input,
            on_select: None,
        }
    }

    pub fn on_select(mut self, handler: impl Fn(String, &mut Window, &mut App) + 'static) -> Self {
        self.on_select = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for BranchPicker {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let fg_muted = OxideTokens::global(cx).fg_muted;
        let search_input = self.search_input;
        let branches = self.branches;
        let selected = self.selected.clone();
        let on_select = self.on_select;
        let id = self.id;

        v_flex()
            .gap_1()
            .child(
                div()
                    .text_xs()
                    .font_weight(gpui_kit::FontWeight::MEDIUM)
                    .text_color(fg_muted)
                    .child(self.label),
            )
            .child(
                Popover::new(id.clone())
                    .anchor(Anchor::BottomLeft)
                    .trigger(
                        Button::new((id.clone(), "trigger"))
                            .outline()
                            .small()
                            .icon(OxideIcon::GitBranch.lucide())
                            .label(if self.selected.is_empty() {
                                SharedString::from("Select branch...")
                            } else {
                                self.selected
                            }),
                    )
                    .content(move |_, _, cx| {
                        let tokens = OxideTokens::global(cx);
                        let pop_entity = cx.entity();
                        let query = search_input.read(cx).value().trim().to_ascii_lowercase();
                        let mut col = v_flex().p_2().gap_1p5().w(px(240.0));
                        col = col.child(Input::new(&search_input).small());

                        let mut list = v_flex()
                            .id((id.clone(), "list"))
                            .max_h(px(200.0))
                            .overflow_y_scroll()
                            .gap_0p5();

                        let mut count = 0usize;
                        for (idx, branch) in branches.iter().enumerate() {
                            if !query.is_empty() && !branch.to_ascii_lowercase().contains(&query) {
                                continue;
                            }
                            count += 1;
                            let b_owned = branch.clone();
                            let is_sel = selected.as_ref() == branch.as_str();
                            let on_sel = on_select.clone();
                            let pop = pop_entity.clone();
                            list = list.child(
                                Button::new((id.clone(), SharedString::from(format!("opt-{idx}"))))
                                    .ghost()
                                    .xsmall()
                                    .selected(is_sel)
                                    .label(b_owned.clone())
                                    .on_click(move |_, window, cx| {
                                        if let Some(cb) = &on_sel {
                                            cb(b_owned.clone(), window, cx);
                                        }
                                        pop.update(cx, |s, cx| s.dismiss(window, cx));
                                    }),
                            );
                        }

                        if count == 0 {
                            list = list.child(
                                h_flex().p_2().justify_center().child(
                                    div()
                                        .text_xs()
                                        .text_color(tokens.fg_faint)
                                        .child("No matching branches"),
                                ),
                            );
                        }

                        col.child(list)
                    }),
            )
    }
}
