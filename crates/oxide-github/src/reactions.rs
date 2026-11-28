use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::{Sizable as _, h_flex};
use gpui_kit::{
    Anchor, App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, px,
};
use oxide_core::{ReactionContent, ReactionGroup};
use oxide_theme::{OxideIcon, OxideTokens};

/// All 8 GitHub reaction options in display order.
pub const ALL_REACTIONS: [ReactionContent; 8] = [
    ReactionContent::ThumbsUp,
    ReactionContent::ThumbsDown,
    ReactionContent::Laugh,
    ReactionContent::Hooray,
    ReactionContent::Confused,
    ReactionContent::Heart,
    ReactionContent::Rocket,
    ReactionContent::Eyes,
];

pub fn reaction_emoji(content: ReactionContent) -> &'static str {
    match content {
        ReactionContent::ThumbsUp => "👍",
        ReactionContent::ThumbsDown => "👎",
        ReactionContent::Laugh => "😄",
        ReactionContent::Hooray => "🎉",
        ReactionContent::Confused => "😕",
        ReactionContent::Heart => "❤️",
        ReactionContent::Rocket => "🚀",
        ReactionContent::Eyes => "👀",
    }
}

pub fn reaction_label(content: ReactionContent) -> &'static str {
    match content {
        ReactionContent::ThumbsUp => "Thumbs up",
        ReactionContent::ThumbsDown => "Thumbs down",
        ReactionContent::Laugh => "Laugh",
        ReactionContent::Hooray => "Hooray",
        ReactionContent::Confused => "Confused",
        ReactionContent::Heart => "Heart",
        ReactionContent::Rocket => "Rocket",
        ReactionContent::Eyes => "Eyes",
    }
}

type ToggleHandler = Rc<dyn Fn(ReactionContent, bool, &mut Window, &mut App) + 'static>;

/// Renders existing reaction pills and a `+` picker popover for toggling any of the 8 reactions.
#[derive(IntoElement)]
pub struct ReactionsBar {
    id: ElementId,
    reactions: Vec<ReactionGroup>,
    can_react: bool,
    on_toggle: Option<ToggleHandler>,
}

impl ReactionsBar {
    pub fn new(id: impl Into<ElementId>, reactions: Vec<ReactionGroup>) -> Self {
        Self {
            id: id.into(),
            reactions,
            can_react: true,
            on_toggle: None,
        }
    }

    pub fn can_react(mut self, can_react: bool) -> Self {
        self.can_react = can_react;
        self
    }

    pub fn on_toggle(
        mut self,
        handler: impl Fn(ReactionContent, bool, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_toggle = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for ReactionsBar {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = OxideTokens::global(cx);
        let mut row = h_flex().gap_1().items_center().flex_wrap();

        for (idx, group) in self.reactions.iter().enumerate() {
            let content = group.content;
            let add = !group.viewer_has_reacted;
            let on_toggle = self.on_toggle.clone();
            let can_react = self.can_react && on_toggle.is_some();

            let (bg, border, fg) = if group.viewer_has_reacted {
                (
                    tokens.accent.opacity(0.16),
                    tokens.accent.opacity(0.45),
                    tokens.accent_text,
                )
            } else {
                (tokens.surface, tokens.border, tokens.fg_muted)
            };

            let mut pill = h_flex()
                .id(SharedString::from(format!("{}-{idx}", self.id)))
                .px_1p5()
                .py(px(1.0))
                .gap_1()
                .items_center()
                .rounded_full()
                .border_1()
                .border_color(border)
                .bg(bg)
                .text_xs()
                .text_color(fg)
                .child(reaction_emoji(content))
                .child(group.count.to_string());

            if can_react {
                pill = pill
                    .cursor_pointer()
                    .hover(|s| s.bg(tokens.elevated).border_color(tokens.border_focused));
                if let Some(handler) = on_toggle {
                    pill = pill.on_click(move |_, window, cx| {
                        handler(content, add, window, cx);
                    });
                }
            }

            row = row.child(pill);
        }

        if self.can_react
            && let Some(on_toggle) = self.on_toggle
        {
            let existing = self.reactions;
            let picker = Popover::new((self.id.clone(), "picker"))
                .anchor(Anchor::BottomLeft)
                .trigger(
                    Button::new((self.id.clone(), "picker-btn"))
                        .ghost()
                        .xsmall()
                        .icon(OxideIcon::Smile.lucide())
                        .tooltip("Add reaction"),
                )
                .content(move |_, _, cx| {
                    let pop_entity = cx.entity();
                    let mut grid = h_flex().gap_1().p_1();
                    for content in ALL_REACTIONS {
                        let viewer_has = existing
                            .iter()
                            .any(|g| g.content == content && g.viewer_has_reacted);
                        let add = !viewer_has;
                        let handler = on_toggle.clone();
                        let state = pop_entity.clone();
                        let btn_id: SharedString =
                            format!("react-{}", reaction_label(content)).into();
                        let mut btn = Button::new(btn_id)
                            .ghost()
                            .xsmall()
                            .label(reaction_emoji(content))
                            .tooltip(reaction_label(content));
                        if viewer_has {
                            btn = btn.outline();
                        }
                        btn = btn.on_click(move |_, window, cx| {
                            handler(content, add, window, cx);
                            state.update(cx, |s, cx| s.dismiss(window, cx));
                        });
                        grid = grid.child(btn);
                    }
                    grid
                });
            row = row.child(picker);
        }

        row
    }
}
