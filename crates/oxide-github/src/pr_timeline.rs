use std::rc::Rc;

use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Hsla, IntoElement, ParentElement as _, SharedString, Styled as _, Window, div,
    px,
};
use oxide_core::{CheckState, ReactionContent, ReviewState, TimelineItem};
use oxide_theme::{AvatarBadge, OxideIcon, OxideTokens, PillVariant, StatusPill};

use crate::markdown::{CommentTools, MarkdownEditor};
use crate::reactions::ReactionsBar;
use crate::shared::format_relative_time;

pub type TimelineRenderMarkdownFn = Rc<dyn Fn(&str, &str, &App) -> AnyElement + 'static>;
pub type TimelineEditCommentFn = Rc<dyn Fn(String, String, &mut Window, &mut App) + 'static>;
pub type TimelineDeleteCommentFn = Rc<dyn Fn(String, &mut Window, &mut App) + 'static>;
pub type TimelineToggleReactionFn =
    Rc<dyn Fn(String, ReactionContent, bool, &mut Window, &mut App) + 'static>;

pub struct PrTimelineCallbacks {
    pub render_markdown: TimelineRenderMarkdownFn,
    pub on_edit_comment: TimelineEditCommentFn,
    pub on_delete_comment: TimelineDeleteCommentFn,
    pub on_toggle_reaction: TimelineToggleReactionFn,
}

/// Renders one `TimelineItem` in a Pull Request's unified timeline.
pub fn render_pr_timeline_item(
    idx: usize,
    item: &TimelineItem,
    viewer: &str,
    editing_comment_id: Option<&str>,
    comment_edit_editor: AnyElement,
    callbacks: &PrTimelineCallbacks,
    cx: &App,
) -> AnyElement {
    let tokens = OxideTokens::global(cx);
    match item {
        TimelineItem::Comment(comment) => {
            let is_author = !viewer.is_empty() && comment.author == viewer;
            let is_editing = editing_comment_id == Some(comment.id.as_str());
            let cid = comment.id.clone();
            let cbody = comment.body.clone();

            let mut header = h_flex()
                .w_full()
                .px_3()
                .py_1p5()
                .items_center()
                .justify_between()
                .border_b_1()
                .border_color(tokens.border)
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(AvatarBadge::new(comment.author.clone()).size_px(18.0))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                .text_color(tokens.fg)
                                .child(SharedString::from(comment.author.clone())),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(tokens.fg_muted)
                                .child(format_relative_time(&comment.created_at)),
                        ),
                );

            if is_author && !comment.id.is_empty() && !is_editing {
                let cid_edit = cid.clone();
                let cbody_edit = cbody;
                let cid_del = cid.clone();
                let on_edit = callbacks.on_edit_comment.clone();
                let on_del = callbacks.on_delete_comment.clone();
                header = header.child(
                    CommentTools::new(SharedString::from(format!("pr-comment-tools-{idx}")))
                        .on_edit(move |_, window, cx| {
                            on_edit(cid_edit.clone(), cbody_edit.clone(), window, cx);
                        })
                        .on_delete(move |window, cx| {
                            on_del(cid_del.clone(), window, cx);
                        }),
                );
            }

            let mut card = v_flex()
                .w_full()
                .rounded(px(8.0))
                .border_1()
                .border_color(tokens.border)
                .bg(tokens.surface)
                .child(header);

            if is_editing {
                card = card.child(div().p_2().child(comment_edit_editor));
            } else {
                card = card.child(div().p_3().child((callbacks.render_markdown)(
                    &format!("pr-comment-md-{idx}"),
                    &comment.body,
                    cx,
                )));
                if let Some(reactions) = &comment.reactions {
                    let on_react = callbacks.on_toggle_reaction.clone();
                    card = card.child(
                        div().px_3().pb_2().child(
                            ReactionsBar::new(
                                SharedString::from(format!("pr-comment-react-{idx}")),
                                reactions.clone(),
                            )
                            .can_react(!cid.is_empty())
                            .on_toggle(
                                move |content, add, window, cx| {
                                    on_react(cid.clone(), content, add, window, cx);
                                },
                            ),
                        ),
                    );
                }
            }
            card.into_any_element()
        }
        TimelineItem::Review(review) => {
            let (pill_label, pill_variant) = match review.state {
                ReviewState::Approved => ("Approved", PillVariant::Success),
                ReviewState::ChangesRequested => ("Changes requested", PillVariant::Danger),
                ReviewState::Commented => ("Reviewed", PillVariant::Neutral),
                ReviewState::Dismissed => ("Dismissed", PillVariant::Neutral),
                ReviewState::Requested => ("Requested", PillVariant::Warning),
            };
            let rid = review.id.clone();
            let mut card = v_flex()
                .w_full()
                .rounded(px(8.0))
                .border_1()
                .border_color(tokens.border)
                .bg(tokens.surface)
                .child(
                    h_flex()
                        .w_full()
                        .px_3()
                        .py_1p5()
                        .gap_2()
                        .items_center()
                        .justify_between()
                        .border_b_1()
                        .border_color(tokens.border)
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .child(AvatarBadge::new(review.author.clone()).size_px(18.0))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                        .text_color(tokens.fg)
                                        .child(SharedString::from(review.author.clone())),
                                )
                                .child(StatusPill::new(pill_label).variant(pill_variant)),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(tokens.fg_muted)
                                .child(format_relative_time(&review.created_at)),
                        ),
                );

            if !review.body.trim().is_empty() {
                card = card.child(div().p_3().child((callbacks.render_markdown)(
                    &format!("pr-review-md-{idx}"),
                    &review.body,
                    cx,
                )));
            }
            if let Some(reactions) = &review.reactions {
                let on_react = callbacks.on_toggle_reaction.clone();
                card = card.child(
                    div().px_3().pb_2().child(
                        ReactionsBar::new(
                            SharedString::from(format!("pr-review-react-{idx}")),
                            reactions.clone(),
                        )
                        .can_react(!rid.is_empty())
                        .on_toggle(move |content, add, window, cx| {
                            on_react(rid.clone(), content, add, window, cx);
                        }),
                    ),
                );
            }
            card.into_any_element()
        }
        TimelineItem::Commit(commit) => {
            let status_el: Option<AnyElement> = commit.status.map(|st| {
                let (ic, col) = match st {
                    CheckState::Success => (OxideIcon::CircleCheck, tokens.success),
                    CheckState::Failure => (OxideIcon::CircleX, tokens.error),
                    CheckState::Pending => (OxideIcon::Refresh, tokens.warning),
                    CheckState::Neutral | CheckState::Skipped => (OxideIcon::Info, tokens.fg_faint),
                };
                ic.icon().xsmall().text_color(col).into_any_element()
            });

            let mut row = h_flex()
                .w_full()
                .px_2()
                .py_1()
                .gap_2()
                .items_center()
                .child(
                    OxideIcon::GitCommit
                        .icon()
                        .xsmall()
                        .text_color(tokens.fg_muted),
                )
                .child(
                    div()
                        .font_family(tokens.appearance.code.family.clone())
                        .text_xs()
                        .text_color(tokens.accent_text)
                        .child(SharedString::from(commit.abbreviated_oid.clone())),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_xs()
                        .text_color(tokens.fg)
                        .truncate()
                        .child(SharedString::from(commit.headline.clone())),
                );

            if commit.verified {
                row = row.child(StatusPill::new("Verified").variant(PillVariant::Success));
            }
            if let Some(st_el) = status_el {
                row = row.child(st_el);
            }
            row.child(
                div()
                    .text_xs()
                    .text_color(tokens.fg_faint)
                    .whitespace_nowrap()
                    .child(format_relative_time(&commit.committed_at)),
            )
            .into_any_element()
        }
        TimelineItem::ForcePush(ev) => event_row(
            OxideIcon::GitBranch,
            tokens.warning,
            format!(
                "{} force-pushed {} ({} → {})",
                ev.actor, ev.branch, ev.before, ev.after
            ),
            &ev.created_at,
            cx,
        ),
        TimelineItem::Assigned(ev) => event_row(
            OxideIcon::User,
            tokens.fg_muted,
            format!("{} assigned {}", ev.actor, ev.login),
            &ev.created_at,
            cx,
        ),
        TimelineItem::Unassigned(ev) => event_row(
            OxideIcon::User,
            tokens.fg_muted,
            format!("{} unassigned {}", ev.actor, ev.login),
            &ev.created_at,
            cx,
        ),
        TimelineItem::Labeled(ev) => event_row(
            OxideIcon::Tag,
            tokens.fg_muted,
            format!("{} added label {}", ev.actor, ev.label.name),
            &ev.created_at,
            cx,
        ),
        TimelineItem::Unlabeled(ev) => event_row(
            OxideIcon::Tag,
            tokens.fg_muted,
            format!("{} removed label {}", ev.actor, ev.label.name),
            &ev.created_at,
            cx,
        ),
        TimelineItem::ReviewRequested(ev) => event_row(
            OxideIcon::Eye,
            tokens.fg_muted,
            format!("{} requested review from {}", ev.actor, ev.login),
            &ev.created_at,
            cx,
        ),
        TimelineItem::ReviewRequestRemoved(ev) => event_row(
            OxideIcon::Eye,
            tokens.fg_muted,
            format!("{} removed review request for {}", ev.actor, ev.login),
            &ev.created_at,
            cx,
        ),
        TimelineItem::Closed(ev) => event_row(
            OxideIcon::CircleX,
            tokens.error,
            format!("{} closed this pull request", ev.actor),
            &ev.created_at,
            cx,
        ),
        TimelineItem::Reopened(ev) => event_row(
            OxideIcon::PullRequest,
            tokens.success,
            format!("{} reopened this pull request", ev.actor),
            &ev.created_at,
            cx,
        ),
        TimelineItem::Merged(ev) => event_row(
            OxideIcon::GitMerge,
            tokens.hint,
            format!("{} merged commit {} into {}", ev.actor, ev.commit, ev.base),
            &ev.created_at,
            cx,
        ),
        TimelineItem::ConvertedToDraft(ev) => event_row(
            OxideIcon::Pencil,
            tokens.fg_muted,
            format!("{} marked this pull request as draft", ev.actor),
            &ev.created_at,
            cx,
        ),
        TimelineItem::ReadyForReview(ev) => event_row(
            OxideIcon::Check,
            tokens.success,
            format!("{} marked this pull request as ready for review", ev.actor),
            &ev.created_at,
            cx,
        ),
        TimelineItem::Renamed(ev) => event_row(
            OxideIcon::Pencil,
            tokens.fg_muted,
            format!(
                "{} changed the title from \"{}\" to \"{}\"",
                ev.actor, ev.from, ev.to
            ),
            &ev.created_at,
            cx,
        ),
        TimelineItem::HeadRefDeleted(ev) => event_row(
            OxideIcon::Trash,
            tokens.fg_faint,
            format!("{} deleted the head branch", ev.actor),
            &ev.created_at,
            cx,
        ),
        TimelineItem::HeadRefRestored(ev) => event_row(
            OxideIcon::Refresh,
            tokens.fg_muted,
            format!("{} restored the head branch", ev.actor),
            &ev.created_at,
            cx,
        ),
        TimelineItem::CrossReferenced(ev) => event_row(
            OxideIcon::GitBranch,
            tokens.accent_text,
            format!("{} mentioned this in #{} {}", ev.actor, ev.number, ev.title),
            &ev.created_at,
            cx,
        ),
    }
}

fn event_row(icon: OxideIcon, color: Hsla, text: String, created_at: &str, cx: &App) -> AnyElement {
    let tokens = OxideTokens::global(cx);
    h_flex()
        .w_full()
        .px_2()
        .py_1()
        .gap_2()
        .items_center()
        .child(icon.icon().xsmall().text_color(color))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_xs()
                .text_color(tokens.fg_muted)
                .child(text),
        )
        .child(
            div()
                .text_xs()
                .text_color(tokens.fg_faint)
                .whitespace_nowrap()
                .child(format_relative_time(created_at)),
        )
        .into_any_element()
}

/// Silence unused import when `MarkdownEditor` is referenced via `AnyElement`.
#[allow(dead_code)]
fn _editor_marker(_: &MarkdownEditor) {}
