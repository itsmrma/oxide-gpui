use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::progress::Progress;
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::{
    Anchor, AnyElement, App, AppContext as _, Context, Entity, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, Subscription, Window, div, px,
};
use oxide_core::{
    Core, IssueCloseReason, IssueDetail, IssueEdit, PullRequestCandidates, ReactionContent,
    TimelineItem,
};
use oxide_theme::{
    AvatarBadge, Divider, ErrorBanner, ExternalLinkRequest, LoadingSkeleton, OxideIcon,
    OxideTokens, PillVariant, SkeletonKind, StatusPill,
};

use crate::markdown::{CommentTools, GithubImageCache, MarkdownEditor, MarkdownView};
use crate::reactions::ReactionsBar;
use crate::shared::{
    format_relative_time, open_link_with_callback, render_label_chip, render_linked_issue_row,
    render_open_on_github_button, render_section_header,
};

type BackHandler = Rc<dyn Fn(&mut Window, &mut App) + 'static>;
type NavigateHandler = Rc<dyn Fn(u32, &mut Window, &mut App) + 'static>;
type UnlistedLinkHandler = Rc<dyn Fn(ExternalLinkRequest, &mut App) + 'static>;

/// Detailed issue view with navigation stack support, inline editing, linked issues,
/// people/labels popovers, timeline, comment composer, and close/reopen footer.
pub struct IssueDetailView {
    core: Arc<Core>,
    project_id: u32,
    number: u32,
    parent_number: Option<u32>,
    detail: Option<IssueDetail>,
    candidates: Option<PullRequestCandidates>,
    loading: bool,
    busy: bool,
    error: Option<SharedString>,
    description_collapsed: bool,
    editing_title: bool,
    title_input: Entity<InputState>,
    editing_body: bool,
    body_editor: Entity<MarkdownEditor>,
    editing_comment_id: Option<String>,
    comment_edit_editor: Entity<MarkdownEditor>,
    composer: Entity<MarkdownEditor>,
    image_cache: GithubImageCache,
    on_back: Option<BackHandler>,
    on_navigate_issue: Option<NavigateHandler>,
    on_unlisted_link: Option<UnlistedLinkHandler>,
    _subscriptions: Vec<Subscription>,
}

impl IssueDetailView {
    pub fn new(
        core: Arc<Core>,
        project_id: u32,
        number: u32,
        parent_number: Option<u32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let title_input = cx.new(|cx| InputState::new(window, cx).placeholder("Issue title"));
        let body_editor = cx.new(|cx| {
            MarkdownEditor::new(
                Arc::clone(&core),
                project_id,
                "Describe the issue...",
                "Save",
                window,
                cx,
            )
        });
        let comment_edit_editor = cx.new(|cx| {
            MarkdownEditor::new(
                Arc::clone(&core),
                project_id,
                "Edit comment...",
                "Update comment",
                window,
                cx,
            )
        });
        let composer = cx.new(|cx| {
            MarkdownEditor::new(
                Arc::clone(&core),
                project_id,
                "Leave a comment...",
                "Comment",
                window,
                cx,
            )
        });

        let weak = cx.entity().downgrade();
        body_editor.update(cx, |ed, cx| {
            ed.set_show_cancel(true, cx);
            let w1 = weak.clone();
            ed.set_on_submit(move |body, _, cx| {
                oxide_core::diag::best_effort(
                    "github ui update",
                    w1.update(cx, |this, cx| this.save_body_edit(body, cx)),
                );
            });
            let w2 = weak.clone();
            ed.set_on_cancel(move |_, cx| {
                oxide_core::diag::best_effort(
                    "github ui update",
                    w2.update(cx, |this, cx| {
                        this.editing_body = false;
                        cx.notify();
                    }),
                );
            });
        });

        comment_edit_editor.update(cx, |ed, cx| {
            ed.set_show_cancel(true, cx);
            let w1 = weak.clone();
            ed.set_on_submit(move |body, _, cx| {
                oxide_core::diag::best_effort(
                    "github ui update",
                    w1.update(cx, |this, cx| this.save_comment_edit(body, cx)),
                );
            });
            let w2 = weak.clone();
            ed.set_on_cancel(move |_, cx| {
                oxide_core::diag::best_effort(
                    "github ui update",
                    w2.update(cx, |this, cx| {
                        this.editing_comment_id = None;
                        cx.notify();
                    }),
                );
            });
        });

        composer.update(cx, |ed, _| {
            let w = weak.clone();
            ed.set_on_submit(move |body, window, cx| {
                oxide_core::diag::best_effort(
                    "github ui update",
                    w.update(cx, |this, cx| this.submit_comment(body, window, cx)),
                );
            });
        });

        let title_sub = cx.subscribe_in(&title_input, window, |this, _, event, _, cx| {
            if let InputEvent::PressEnter { .. } = event {
                this.save_title_edit(cx);
            }
        });

        let mut view = Self {
            core,
            project_id,
            number,
            parent_number,
            detail: None,
            candidates: None,
            loading: true,
            busy: false,
            error: None,
            description_collapsed: false,
            editing_title: false,
            title_input,
            editing_body: false,
            body_editor,
            editing_comment_id: None,
            comment_edit_editor,
            composer,
            image_cache: GithubImageCache::default(),
            on_back: None,
            on_navigate_issue: None,
            on_unlisted_link: None,
            _subscriptions: vec![title_sub],
        };
        view.load(cx);
        view
    }

    pub fn set_on_back(&mut self, handler: impl Fn(&mut Window, &mut App) + 'static) {
        self.on_back = Some(Rc::new(handler));
    }

    pub fn set_on_navigate_issue(
        &mut self,
        handler: impl Fn(u32, &mut Window, &mut App) + 'static,
    ) {
        self.on_navigate_issue = Some(Rc::new(handler));
    }

    pub fn set_on_unlisted_link(
        &mut self,
        handler: impl Fn(ExternalLinkRequest, &mut App) + 'static,
    ) {
        self.on_unlisted_link = Some(Rc::new(handler));
    }

    pub fn load(&mut self, cx: &mut Context<Self>) {
        self.loading = self.detail.is_none();
        self.error = None;
        cx.notify();

        let core = Arc::clone(&self.core);
        let project_id = self.project_id;
        let number = self.number;
        let weak = cx.entity().downgrade();
        let executor = cx.background_executor().clone();
        cx.spawn(async move |_, cx| {
            let (detail_res, cand_res) = executor
                .spawn(async move {
                    let detail = core.issue_detail(project_id, number);
                    let candidates = core.pull_request_candidates(project_id).ok();
                    (detail, candidates)
                })
                .await;
            oxide_core::diag::best_effort(
                "github ui update",
                weak.update(cx, |this, cx| {
                    this.loading = false;
                    this.busy = false;
                    match detail_res {
                        Ok(detail) => {
                            this.image_cache.seed_signed_images(&detail.signed_images);
                            let participants = detail.participants.clone();
                            this.composer.update(cx, |ed, cx| {
                                ed.set_participants(participants, cx);
                                ed.set_submitting(false, cx);
                            });
                            this.detail = Some(detail);
                        }
                        Err(err) => {
                            this.error = Some(err.to_string().into());
                        }
                    }
                    if let Some(cand) = cand_res {
                        this.candidates = Some(cand);
                    }
                    cx.notify();
                }),
            );
        })
        .detach();
    }

    fn save_title_edit(&mut self, cx: &mut Context<Self>) {
        let new_title = self.title_input.read(cx).value().trim().to_string();
        if new_title.is_empty() {
            return;
        }
        self.editing_title = false;
        let edit = IssueEdit {
            title: Some(new_title),
            ..Default::default()
        };
        self.apply_edit(edit, cx);
    }

    fn save_body_edit(&mut self, body: String, cx: &mut Context<Self>) {
        self.editing_body = false;
        let edit = IssueEdit {
            body: Some(body),
            ..Default::default()
        };
        self.apply_edit(edit, cx);
    }

    fn apply_edit(&mut self, edit: IssueEdit, cx: &mut Context<Self>) {
        self.busy = true;
        self.error = None;
        cx.notify();
        let core = Arc::clone(&self.core);
        let project_id = self.project_id;
        let number = self.number;
        let weak = cx.entity().downgrade();
        let executor = cx.background_executor().clone();
        cx.spawn(async move |_, cx| {
            let res = executor
                .spawn(async move { core.edit_issue(project_id, number, &edit) })
                .await;
            oxide_core::diag::best_effort(
                "github ui update",
                weak.update(cx, |this, cx| match res {
                    Ok(()) => this.load(cx),
                    Err(err) => {
                        this.busy = false;
                        this.error = Some(err.to_string().into());
                        cx.notify();
                    }
                }),
            );
        })
        .detach();
    }

    fn submit_comment(&mut self, body: String, window: &mut Window, cx: &mut Context<Self>) {
        self.composer
            .update(cx, |ed, cx| ed.set_submitting(true, cx));
        let core = Arc::clone(&self.core);
        let project_id = self.project_id;
        let number = self.number;
        let weak = cx.entity().downgrade();
        let executor = cx.background_executor().clone();
        cx.spawn_in(window, async move |_, cx| {
            let res = executor
                .spawn(async move { core.comment_issue(project_id, number, &body) })
                .await;
            oxide_core::diag::best_effort(
                "github ui update",
                cx.update(|window, cx| {
                    oxide_core::diag::best_effort(
                        "github ui update",
                        weak.update(cx, |this, cx| {
                            this.composer
                                .update(cx, |ed, cx| ed.set_submitting(false, cx));
                            match res {
                                Ok(()) => {
                                    this.composer.update(cx, |ed, cx| ed.clear(window, cx));
                                    this.load(cx);
                                }
                                Err(err) => {
                                    this.error = Some(err.to_string().into());
                                    cx.notify();
                                }
                            }
                        }),
                    );
                }),
            );
        })
        .detach();
    }

    fn save_comment_edit(&mut self, body: String, cx: &mut Context<Self>) {
        let Some(comment_id) = self.editing_comment_id.take() else {
            return;
        };
        self.busy = true;
        cx.notify();
        let core = Arc::clone(&self.core);
        let project_id = self.project_id;
        let weak = cx.entity().downgrade();
        let executor = cx.background_executor().clone();
        cx.spawn(async move |_, cx| {
            let res = executor
                .spawn(async move { core.edit_comment(project_id, &comment_id, &body) })
                .await;
            oxide_core::diag::best_effort(
                "github ui update",
                weak.update(cx, |this, cx| match res {
                    Ok(()) => this.load(cx),
                    Err(err) => {
                        this.busy = false;
                        this.error = Some(err.to_string().into());
                        cx.notify();
                    }
                }),
            );
        })
        .detach();
    }

    fn delete_comment(&mut self, comment_id: String, cx: &mut Context<Self>) {
        self.busy = true;
        cx.notify();
        let core = Arc::clone(&self.core);
        let project_id = self.project_id;
        let weak = cx.entity().downgrade();
        let executor = cx.background_executor().clone();
        cx.spawn(async move |_, cx| {
            let res = executor
                .spawn(async move { core.delete_comment(project_id, &comment_id) })
                .await;
            oxide_core::diag::best_effort(
                "github ui update",
                weak.update(cx, |this, cx| match res {
                    Ok(()) => this.load(cx),
                    Err(err) => {
                        this.busy = false;
                        this.error = Some(err.to_string().into());
                        cx.notify();
                    }
                }),
            );
        })
        .detach();
    }

    fn toggle_reaction(
        &mut self,
        subject_id: String,
        content: ReactionContent,
        add: bool,
        cx: &mut Context<Self>,
    ) {
        let core = Arc::clone(&self.core);
        let project_id = self.project_id;
        let weak = cx.entity().downgrade();
        let executor = cx.background_executor().clone();
        cx.spawn(async move |_, cx| {
            let res = executor
                .spawn(async move { core.toggle_reaction(project_id, &subject_id, content, add) })
                .await;
            oxide_core::diag::best_effort(
                "github ui update",
                weak.update(cx, |this, cx| match res {
                    Ok(()) => this.load(cx),
                    Err(err) => {
                        this.error = Some(err.to_string().into());
                        cx.notify();
                    }
                }),
            );
        })
        .detach();
    }

    fn close_issue(
        &mut self,
        reason: IssueCloseReason,
        with_comment: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let comment = if with_comment {
            self.composer.read(cx).value(cx)
        } else {
            String::new()
        };
        self.busy = true;
        cx.notify();
        let core = Arc::clone(&self.core);
        let project_id = self.project_id;
        let number = self.number;
        let weak = cx.entity().downgrade();
        let executor = cx.background_executor().clone();
        cx.spawn_in(window, async move |_, cx| {
            let res = executor
                .spawn(async move { core.close_issue(project_id, number, reason, &comment) })
                .await;
            oxide_core::diag::best_effort(
                "github ui update",
                cx.update(|window, cx| {
                    oxide_core::diag::best_effort(
                        "github ui update",
                        weak.update(cx, |this, cx| match res {
                            Ok(()) => {
                                if with_comment {
                                    this.composer.update(cx, |ed, cx| ed.clear(window, cx));
                                }
                                this.load(cx);
                            }
                            Err(err) => {
                                this.busy = false;
                                this.error = Some(err.to_string().into());
                                cx.notify();
                            }
                        }),
                    );
                }),
            );
        })
        .detach();
    }

    fn reopen_issue(&mut self, cx: &mut Context<Self>) {
        self.busy = true;
        cx.notify();
        let core = Arc::clone(&self.core);
        let project_id = self.project_id;
        let number = self.number;
        let weak = cx.entity().downgrade();
        let executor = cx.background_executor().clone();
        cx.spawn(async move |_, cx| {
            let res = executor
                .spawn(async move { core.reopen_issue(project_id, number) })
                .await;
            oxide_core::diag::best_effort(
                "github ui update",
                weak.update(cx, |this, cx| match res {
                    Ok(()) => this.load(cx),
                    Err(err) => {
                        this.busy = false;
                        this.error = Some(err.to_string().into());
                        cx.notify();
                    }
                }),
            );
        })
        .detach();
    }

    fn open_url(&mut self, url: String, cx: &mut Context<Self>) {
        let weak = cx.entity().downgrade();
        let weak2 = weak.clone();
        open_link_with_callback(
            Arc::clone(&self.core),
            url,
            cx,
            move |req, cx| {
                oxide_core::diag::best_effort(
                    "github ui update",
                    weak.update(cx, |this, cx| {
                        if let Some(cb) = &this.on_unlisted_link {
                            cb(req, cx);
                        }
                    }),
                );
            },
            move |err, cx| {
                oxide_core::diag::best_effort(
                    "github ui update",
                    weak2.update(cx, |this, cx| {
                        this.error = Some(err.into());
                        cx.notify();
                    }),
                );
            },
        );
    }

    fn render_markdown(&self, id: &str, body: &str, cx: &Context<Self>) -> AnyElement {
        let weak = cx.entity().downgrade();
        let w_unlisted = weak.clone();
        let w_err = weak.clone();
        let w_img = weak;
        MarkdownView::new(
            SharedString::from(id.to_string()),
            body.to_string(),
            Arc::clone(&self.core),
            self.project_id,
        )
        .image_cache(self.image_cache.clone())
        .on_unlisted_link(move |req, cx| {
            oxide_core::diag::best_effort(
                "github ui update",
                w_unlisted.update(cx, |this, cx| {
                    if let Some(cb) = &this.on_unlisted_link {
                        cb(req, cx);
                    }
                }),
            );
        })
        .on_link_error(move |err, cx| {
            oxide_core::diag::best_effort(
                "github ui update",
                w_err.update(cx, |this, cx| {
                    this.error = Some(err.into());
                    cx.notify();
                }),
            );
        })
        .on_image_loaded(move |cx| {
            oxide_core::diag::best_effort(
                "github ui update",
                w_img.update(cx, |_, cx| cx.notify()),
            );
        })
        .into_any_element()
    }

    fn render_timeline_item(
        &self,
        idx: usize,
        item: &TimelineItem,
        viewer: &str,
        cx: &Context<Self>,
    ) -> AnyElement {
        let tokens = OxideTokens::global(cx);
        match item {
            TimelineItem::Comment(comment) => {
                let is_author = !viewer.is_empty() && comment.author == viewer;
                let is_editing = self.editing_comment_id.as_deref() == Some(comment.id.as_str());
                let comment_id = comment.id.clone();
                let comment_body = comment.body.clone();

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
                            )
                            .when(is_author && !comment.id.is_empty() && !is_editing, |row| {
                                let cid_edit = comment_id.clone();
                                let cbody_edit = comment_body.clone();
                                let cid_del = comment_id.clone();
                                row.child(
                                    CommentTools::new(SharedString::from(format!(
                                        "issue-comment-tools-{idx}"
                                    )))
                                    .on_edit(cx.listener(move |this, _, window, cx| {
                                        this.editing_comment_id = Some(cid_edit.clone());
                                        this.comment_edit_editor.update(cx, |ed, cx| {
                                            ed.set_value(&cbody_edit, window, cx);
                                        });
                                        cx.notify();
                                    }))
                                    .on_delete({
                                        let weak_del = cx.entity().downgrade();
                                        move |_, cx| {
                                            oxide_core::diag::best_effort(
                                                "github ui update",
                                                weak_del.update(cx, |this, cx| {
                                                    this.delete_comment(cid_del.clone(), cx);
                                                }),
                                            );
                                        }
                                    }),
                                )
                            }),
                    );

                if is_editing {
                    card = card.child(div().p_2().child(self.comment_edit_editor.clone()));
                } else {
                    card = card.child(div().p_3().child(self.render_markdown(
                        &format!("issue-comment-body-{idx}"),
                        &comment.body,
                        cx,
                    )));
                    if let Some(reactions) = &comment.reactions {
                        let cid = comment.id.clone();
                        let weak_react = cx.entity().downgrade();
                        card = card.child(
                            div().px_3().pb_2().child(
                                ReactionsBar::new(
                                    SharedString::from(format!("issue-comment-react-{idx}")),
                                    reactions.clone(),
                                )
                                .can_react(!cid.is_empty())
                                .on_toggle(
                                    move |content, add, _, cx| {
                                        oxide_core::diag::best_effort(
                                            "github ui update",
                                            weak_react.update(cx, |this, cx| {
                                                this.toggle_reaction(cid.clone(), content, add, cx);
                                            }),
                                        );
                                    },
                                ),
                            ),
                        );
                    }
                }
                card.into_any_element()
            }
            TimelineItem::Closed(ev) => render_event_line(
                OxideIcon::CircleCheck,
                tokens.hint,
                format!(
                    "{} closed this as {}",
                    ev.actor,
                    ev.state_reason.to_lowercase()
                ),
                &ev.created_at,
                cx,
            ),
            TimelineItem::Reopened(ev) => render_event_line(
                OxideIcon::Issues,
                tokens.success,
                format!("{} reopened this", ev.actor),
                &ev.created_at,
                cx,
            ),
            TimelineItem::Assigned(ev) => render_event_line(
                OxideIcon::User,
                tokens.fg_muted,
                format!("{} assigned {}", ev.actor, ev.login),
                &ev.created_at,
                cx,
            ),
            TimelineItem::Unassigned(ev) => render_event_line(
                OxideIcon::User,
                tokens.fg_muted,
                format!("{} unassigned {}", ev.actor, ev.login),
                &ev.created_at,
                cx,
            ),
            TimelineItem::Labeled(ev) => render_event_line(
                OxideIcon::Tag,
                tokens.fg_muted,
                format!("{} added label {}", ev.actor, ev.label.name),
                &ev.created_at,
                cx,
            ),
            TimelineItem::Unlabeled(ev) => render_event_line(
                OxideIcon::Tag,
                tokens.fg_muted,
                format!("{} removed label {}", ev.actor, ev.label.name),
                &ev.created_at,
                cx,
            ),
            TimelineItem::Renamed(ev) => render_event_line(
                OxideIcon::Pencil,
                tokens.fg_muted,
                format!(
                    "{} changed the title from \"{}\" to \"{}\"",
                    ev.actor, ev.from, ev.to
                ),
                &ev.created_at,
                cx,
            ),
            TimelineItem::CrossReferenced(ev) => render_event_line(
                OxideIcon::GitBranch,
                tokens.accent_text,
                format!("{} mentioned this in #{} {}", ev.actor, ev.number, ev.title),
                &ev.created_at,
                cx,
            ),
            _ => div().into_any_element(),
        }
    }
}

fn render_event_line(
    icon: OxideIcon,
    color: gpui_kit::Hsla,
    text: String,
    created_at: &str,
    cx: &App,
) -> AnyElement {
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

impl Render for IssueDetailView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = OxideTokens::global(cx);
        let back_label: SharedString = match self.parent_number {
            Some(parent) => format!("Back to #{parent}").into(),
            None => "Issues".into(),
        };

        let top_bar = h_flex()
            .w_full()
            .px_3()
            .py_2()
            .gap_2()
            .items_center()
            .justify_between()
            .border_b_1()
            .border_color(tokens.border)
            .child(
                Button::new("issue-detail-back")
                    .ghost()
                    .xsmall()
                    .icon(OxideIcon::ArrowLeft.lucide())
                    .label(back_label)
                    .on_click(cx.listener(|this, _, window, cx| {
                        if let Some(cb) = &this.on_back {
                            cb(window, cx);
                        }
                    })),
            )
            .child(
                h_flex()
                    .gap_1()
                    .items_center()
                    .child(
                        Button::new("issue-detail-refresh")
                            .ghost()
                            .xsmall()
                            .icon(OxideIcon::Refresh.lucide())
                            .loading(self.loading || self.busy)
                            .tooltip("Refresh issue")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.load(cx);
                            })),
                    )
                    .when_some(self.detail.as_ref().map(|d| d.url.clone()), |row, url| {
                        row.child(render_open_on_github_button(
                            "issue-detail-gh",
                            cx.listener(move |this, _, _, cx| {
                                this.open_url(url.clone(), cx);
                            }),
                        ))
                    }),
            );

        let mut root = v_flex().size_full().child(top_bar);

        if let Some(err) = &self.error {
            root = root.child(
                ErrorBanner::new("issue-detail-error", err.clone()).on_dismiss(cx.listener(
                    |this, _, _, cx| {
                        this.error = None;
                        cx.notify();
                    },
                )),
            );
        }

        if self.loading && self.detail.is_none() {
            return root.child(LoadingSkeleton::new(SkeletonKind::Detail));
        }

        let Some(detail) = self.detail.clone() else {
            return root;
        };

        let is_open = detail.state.eq_ignore_ascii_case("OPEN");
        let state_pill = if is_open {
            StatusPill::new("Open").variant(PillVariant::Success)
        } else if detail.state_reason.eq_ignore_ascii_case("NOT_PLANNED") {
            StatusPill::new("Closed · Not planned").variant(PillVariant::Neutral)
        } else {
            StatusPill::new("Closed").variant(PillVariant::Hint)
        };

        let mut scroll_body = v_flex()
            .id("issue-detail-scroll")
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .p_3()
            .gap_3();

        // Hero title + metadata
        let title_row: AnyElement = if self.editing_title {
            h_flex()
                .w_full()
                .gap_2()
                .items_center()
                .child(div().flex_1().child(Input::new(&self.title_input).small()))
                .child(
                    Button::new("issue-title-save")
                        .primary()
                        .xsmall()
                        .label("Save")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.save_title_edit(cx);
                        })),
                )
                .child(
                    Button::new("issue-title-cancel")
                        .ghost()
                        .xsmall()
                        .label("Cancel")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.editing_title = false;
                            cx.notify();
                        })),
                )
                .into_any_element()
        } else {
            let current_title = detail.title.clone();
            h_flex()
                .w_full()
                .gap_2()
                .items_start()
                .justify_between()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_base()
                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                        .text_color(tokens.fg_bright)
                        .child(format!("{} #{}", detail.title, detail.number)),
                )
                .child(
                    Button::new("issue-title-edit-btn")
                        .ghost()
                        .xsmall()
                        .icon(OxideIcon::Pencil.lucide())
                        .tooltip("Edit title")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.editing_title = true;
                            this.title_input.update(cx, |input, cx| {
                                input.set_value(current_title.clone(), window, cx);
                            });
                            cx.notify();
                        })),
                )
                .into_any_element()
        };

        scroll_body = scroll_body.child(
            v_flex().w_full().gap_1p5().child(title_row).child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .flex_wrap()
                    .child(state_pill)
                    .child(div().text_xs().text_color(tokens.fg_muted).child(format!(
                        "{} opened {}",
                        detail.author,
                        format_relative_time(&detail.created_at)
                    ))),
            ),
        );

        // People & Labels bar with Popover pickers
        let candidates = self.candidates.clone();
        let current_assignees: HashSet<String> = detail.assignees.iter().cloned().collect();
        let current_labels: HashSet<String> =
            detail.labels.iter().map(|l| l.name.clone()).collect();
        let entity = cx.entity();

        let assignees_popover = Popover::new("issue-assignees-popover")
            .anchor(Anchor::BottomLeft)
            .trigger(
                Button::new("issue-assignees-btn")
                    .outline()
                    .xsmall()
                    .icon(OxideIcon::User.lucide())
                    .label(if detail.assignees.is_empty() {
                        "Assignees".to_string()
                    } else {
                        format!("Assignees ({})", detail.assignees.len())
                    }),
            )
            .content({
                let candidates = candidates.clone();
                let current = current_assignees;
                let entity = entity.clone();
                move |_, _, _| {
                    let mut list = v_flex().p_2().gap_1().w(px(220.0)).max_h(px(220.0));
                    if let Some(cand) = &candidates {
                        for (idx, login) in cand.users.iter().enumerate() {
                            let is_sel = current.contains(login);
                            let login_owned = login.clone();
                            let entity = entity.clone();
                            list = list.child(
                                Checkbox::new(SharedString::from(format!("assign-{idx}")))
                                    .small()
                                    .checked(is_sel)
                                    .label(login_owned.clone())
                                    .on_click(move |checked, _, cx| {
                                        let mut edit = IssueEdit::default();
                                        if *checked {
                                            edit.add_assignees.push(login_owned.clone());
                                        } else {
                                            edit.remove_assignees.push(login_owned.clone());
                                        }
                                        entity.update(cx, |this, cx| this.apply_edit(edit, cx));
                                    }),
                            );
                        }
                    } else {
                        list = list.child(div().text_xs().child("Loading users..."));
                    }
                    list
                }
            });

        let labels_popover = Popover::new("issue-labels-popover")
            .anchor(Anchor::BottomLeft)
            .trigger(
                Button::new("issue-labels-btn")
                    .outline()
                    .xsmall()
                    .icon(OxideIcon::Tag.lucide())
                    .label(if detail.labels.is_empty() {
                        "Labels".to_string()
                    } else {
                        format!("Labels ({})", detail.labels.len())
                    }),
            )
            .content({
                let current = current_labels;
                let entity = entity;
                move |_, _, _| {
                    let mut list = v_flex().p_2().gap_1().w(px(220.0)).max_h(px(220.0));
                    if let Some(cand) = &candidates {
                        for (idx, label) in cand.labels.iter().enumerate() {
                            let is_sel = current.contains(&label.name);
                            let name_owned = label.name.clone();
                            let entity = entity.clone();
                            list = list.child(
                                Checkbox::new(SharedString::from(format!("label-{idx}")))
                                    .small()
                                    .checked(is_sel)
                                    .label(name_owned.clone())
                                    .on_click(move |checked, _, cx| {
                                        let mut edit = IssueEdit::default();
                                        if *checked {
                                            edit.add_labels.push(name_owned.clone());
                                        } else {
                                            edit.remove_labels.push(name_owned.clone());
                                        }
                                        entity.update(cx, |this, cx| this.apply_edit(edit, cx));
                                    }),
                            );
                        }
                    } else {
                        list = list.child(div().text_xs().child("Loading labels..."));
                    }
                    list
                }
            });

        let mut meta_bar = h_flex()
            .w_full()
            .gap_2()
            .items_center()
            .flex_wrap()
            .child(assignees_popover)
            .child(labels_popover);

        for label in &detail.labels {
            meta_bar = meta_bar.child(render_label_chip(label, cx));
        }
        for login in &detail.assignees {
            meta_bar = meta_bar.child(
                h_flex()
                    .gap_1()
                    .items_center()
                    .child(AvatarBadge::new(login.clone()).size_px(18.0))
                    .child(
                        div()
                            .text_xs()
                            .text_color(tokens.fg_muted)
                            .child(login.clone()),
                    ),
            );
        }
        scroll_body = scroll_body.child(meta_bar);

        // Collapsible description card
        let desc_header = h_flex()
            .w_full()
            .px_3()
            .py_1p5()
            .items_center()
            .justify_between()
            .border_b_1()
            .border_color(tokens.border)
            .child(
                h_flex()
                    .gap_1p5()
                    .items_center()
                    .cursor_pointer()
                    .id("issue-desc-toggle")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.description_collapsed = !this.description_collapsed;
                        cx.notify();
                    }))
                    .child(
                        if self.description_collapsed {
                            OxideIcon::ChevronRight
                        } else {
                            OxideIcon::ChevronDown
                        }
                        .icon()
                        .xsmall()
                        .text_color(tokens.fg_muted),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .text_color(tokens.fg)
                            .child("Description"),
                    ),
            )
            .child(
                Button::new("issue-desc-edit-btn")
                    .ghost()
                    .xsmall()
                    .icon(OxideIcon::Pencil.lucide())
                    .tooltip("Edit description")
                    .on_click(cx.listener({
                        let body_text = detail.body.clone();
                        move |this, _, window, cx| {
                            this.description_collapsed = false;
                            this.editing_body = true;
                            this.body_editor.update(cx, |ed, cx| {
                                ed.set_value(&body_text, window, cx);
                            });
                            cx.notify();
                        }
                    })),
            );

        let mut desc_card = v_flex()
            .w_full()
            .rounded(px(8.0))
            .border_1()
            .border_color(tokens.border)
            .bg(tokens.surface)
            .child(desc_header);

        if !self.description_collapsed {
            if self.editing_body {
                desc_card = desc_card.child(div().p_2().child(self.body_editor.clone()));
            } else {
                desc_card = desc_card
                    .child(div().p_3().child(self.render_markdown(
                        "issue-description-md",
                        &detail.body,
                        cx,
                    )))
                    .child(
                        div().px_3().pb_2().child(
                            ReactionsBar::new("issue-desc-reactions", detail.reactions.clone())
                                .can_react(!detail.node_id.is_empty())
                                .on_toggle({
                                    let nid = detail.node_id.clone();
                                    let weak_react = cx.entity().downgrade();
                                    move |content, add, _, cx| {
                                        oxide_core::diag::best_effort(
                                            "github ui update",
                                            weak_react.update(cx, |this, cx| {
                                                this.toggle_reaction(nid.clone(), content, add, cx);
                                            }),
                                        );
                                    }
                                }),
                        ),
                    );
            }
        }
        scroll_body = scroll_body.child(desc_card);

        // Linked issues: Parent, Sub-issues + progress bar, Blocked by, Blocking
        if let Some(parent) = &detail.parent {
            let p_num = parent.number;
            let p_url = parent.url.clone();
            let cross = parent.cross_repository;
            scroll_body = scroll_body.child(
                v_flex()
                    .gap_1p5()
                    .child(render_section_header("Parent issue", None, cx))
                    .child(render_linked_issue_row(
                        "issue-parent-row",
                        parent,
                        cx.listener(move |this, _, window, cx| {
                            if cross {
                                this.open_url(p_url.clone(), cx);
                            } else if let Some(cb) = &this.on_navigate_issue {
                                cb(p_num, window, cx);
                            }
                        }),
                        cx,
                    )),
            );
        }

        if detail.sub_issues_total > 0 || !detail.sub_issues.is_empty() {
            let pct = if detail.sub_issues_total > 0 {
                (detail.sub_issues_completed as f32 / detail.sub_issues_total as f32) * 100.0
            } else {
                0.0
            };
            let mut sub_section = v_flex()
                .gap_1p5()
                .child(render_section_header(
                    format!(
                        "Sub-issues ({}/{})",
                        detail.sub_issues_completed, detail.sub_issues_total
                    ),
                    None,
                    cx,
                ))
                .child(Progress::new("issue-sub-progress").xsmall().value(pct));

            for (idx, sub) in detail.sub_issues.iter().enumerate() {
                let s_num = sub.number;
                let s_url = sub.url.clone();
                let cross = sub.cross_repository;
                sub_section = sub_section.child(render_linked_issue_row(
                    SharedString::from(format!("issue-sub-{idx}")),
                    sub,
                    cx.listener(move |this, _, window, cx| {
                        if cross {
                            this.open_url(s_url.clone(), cx);
                        } else if let Some(cb) = &this.on_navigate_issue {
                            cb(s_num, window, cx);
                        }
                    }),
                    cx,
                ));
            }
            scroll_body = scroll_body.child(sub_section);
        }

        if !detail.blocked_by.is_empty() {
            let mut blocked_section = v_flex().gap_1p5().child(render_section_header(
                format!("Blocked by ({})", detail.blocked_by.len()),
                None,
                cx,
            ));
            for (idx, blk) in detail.blocked_by.iter().enumerate() {
                let b_num = blk.number;
                let b_url = blk.url.clone();
                let cross = blk.cross_repository;
                blocked_section = blocked_section.child(render_linked_issue_row(
                    SharedString::from(format!("issue-blocked-by-{idx}")),
                    blk,
                    cx.listener(move |this, _, window, cx| {
                        if cross {
                            this.open_url(b_url.clone(), cx);
                        } else if let Some(cb) = &this.on_navigate_issue {
                            cb(b_num, window, cx);
                        }
                    }),
                    cx,
                ));
            }
            scroll_body = scroll_body.child(blocked_section);
        }

        if !detail.blocking.is_empty() {
            let mut blocking_section = v_flex().gap_1p5().child(render_section_header(
                format!("Blocking ({})", detail.blocking.len()),
                None,
                cx,
            ));
            for (idx, blk) in detail.blocking.iter().enumerate() {
                let b_num = blk.number;
                let b_url = blk.url.clone();
                let cross = blk.cross_repository;
                blocking_section = blocking_section.child(render_linked_issue_row(
                    SharedString::from(format!("issue-blocking-{idx}")),
                    blk,
                    cx.listener(move |this, _, window, cx| {
                        if cross {
                            this.open_url(b_url.clone(), cx);
                        } else if let Some(cb) = &this.on_navigate_issue {
                            cb(b_num, window, cx);
                        }
                    }),
                    cx,
                ));
            }
            scroll_body = scroll_body.child(blocking_section);
        }

        // Timeline
        scroll_body = scroll_body.child(Divider);
        for (idx, item) in detail.timeline.iter().enumerate() {
            scroll_body =
                scroll_body.child(self.render_timeline_item(idx, item, &detail.viewer, cx));
        }

        // Comment composer
        scroll_body = scroll_body.child(self.composer.clone());

        root = root.child(scroll_body);

        // Sticky Close / Reopen footer
        let has_composer_text = !self.composer.read(cx).value(cx).trim().is_empty();
        let footer = h_flex()
            .w_full()
            .px_3()
            .py_2()
            .gap_2()
            .items_center()
            .justify_end()
            .border_t_1()
            .border_color(tokens.border)
            .bg(tokens.surface)
            .when(is_open, |row| {
                row.when(has_composer_text, |r| {
                    r.child(
                        Button::new("issue-close-with-comment")
                            .outline()
                            .small()
                            .label("Close with comment")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.close_issue(IssueCloseReason::Completed, true, window, cx);
                            })),
                    )
                })
                .child(
                    Button::new("issue-close-not-planned")
                        .ghost()
                        .small()
                        .label("Close as not planned")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.close_issue(IssueCloseReason::NotPlanned, false, window, cx);
                        })),
                )
                .child(
                    Button::new("issue-close-completed")
                        .outline()
                        .small()
                        .icon(OxideIcon::CircleCheck.lucide())
                        .label("Close issue")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.close_issue(IssueCloseReason::Completed, false, window, cx);
                        })),
                )
            })
            .when(!is_open, |row| {
                row.child(
                    Button::new("issue-reopen")
                        .outline()
                        .small()
                        .icon(OxideIcon::Issues.lucide())
                        .label("Reopen issue")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.reopen_issue(cx);
                        })),
                )
            });

        root.child(footer)
    }
}

trait FluentWhenExt: Sized {
    fn when(self, cond: bool, f: impl FnOnce(Self) -> Self) -> Self {
        if cond { f(self) } else { self }
    }
    fn when_some<T>(self, opt: Option<T>, f: impl FnOnce(Self, T) -> Self) -> Self {
        match opt {
            Some(v) => f(self, v),
            None => self,
        }
    }
}
impl<T> FluentWhenExt for T {}
