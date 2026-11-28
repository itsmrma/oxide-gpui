use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::popover::Popover;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::{
    Anchor, AnyElement, App, AppContext as _, Context, Entity, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, Task, Window, div, px,
};
use oxide_core::{
    Core, MergeMethod, PullRequestCandidates, PullRequestDetail, PullRequestEdit, PullRequestPhase,
    ReactionContent, ReviewState,
};
use oxide_theme::{
    AvatarBadge, Divider, ErrorBanner, ExternalLinkRequest, LoadingSkeleton, OxideIcon,
    OxideTokens, PillVariant, SkeletonKind, StatusPill,
};

use crate::diff_view::PrDiffView;
use crate::markdown::{GithubImageCache, MarkdownEditor, MarkdownView};
use crate::pr_checks::{
    evaluate_merge_readiness, has_pending_checks, render_checks_card, render_merge_status_card,
};
use crate::pr_timeline::{PrTimelineCallbacks, render_pr_timeline_item};
use crate::reactions::ReactionsBar;
use crate::shared::{
    format_relative_time, open_link_with_callback, render_label_chip, render_open_on_github_button,
};

type BackHandler = Rc<dyn Fn(&mut Window, &mut App) + 'static>;
type UnlistedHandler = Rc<dyn Fn(ExternalLinkRequest, &mut App) + 'static>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PrSubTab {
    Conversation,
    Diff,
}

/// Pull Request detail & review surface (`PullRequestReview`).
pub struct PullRequestReview {
    core: Arc<Core>,
    project_id: u32,
    number: u32,
    visible: bool,
    detail: Option<PullRequestDetail>,
    candidates: Option<PullRequestCandidates>,
    loading: bool,
    busy: bool,
    updating_branch: bool,
    error: Option<SharedString>,
    sub_tab: PrSubTab,
    description_collapsed: bool,
    checks_expanded: bool,
    selected_merge_method: Option<MergeMethod>,
    delete_branch: bool,
    editing_comment_id: Option<String>,
    comment_edit_editor: Entity<MarkdownEditor>,
    composer: Entity<MarkdownEditor>,
    diff_view: Entity<PrDiffView>,
    image_cache: GithubImageCache,
    poll_task: Option<Task<()>>,
    on_back: Option<BackHandler>,
    on_unlisted_link: Option<UnlistedHandler>,
}

impl PullRequestReview {
    pub fn new(
        core: Arc<Core>,
        project_id: u32,
        number: u32,
        visible: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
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
        let diff_view =
            cx.new(|cx| PrDiffView::new(Arc::clone(&core), number, String::new(), 0, 0, 0, cx));

        let weak = cx.entity().downgrade();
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

        diff_view.update(cx, |dv, _| {
            let w = weak.clone();
            dv.set_on_unlisted_link(move |req, cx| {
                oxide_core::diag::best_effort(
                    "github ui update",
                    w.update(cx, |this, cx| {
                        if let Some(cb) = &this.on_unlisted_link {
                            cb(req, cx);
                        }
                    }),
                );
            });
        });

        let mut view = Self {
            core,
            project_id,
            number,
            visible,
            detail: None,
            candidates: None,
            loading: true,
            busy: false,
            updating_branch: false,
            error: None,
            sub_tab: PrSubTab::Conversation,
            description_collapsed: true,
            checks_expanded: false,
            selected_merge_method: None,
            delete_branch: false,
            editing_comment_id: None,
            comment_edit_editor,
            composer,
            diff_view,
            image_cache: GithubImageCache::default(),
            poll_task: None,
            on_back: None,
            on_unlisted_link: None,
        };
        view.load(false, cx);
        view
    }

    pub fn set_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        if self.visible != visible {
            self.visible = visible;
            self.sync_poll(cx);
        }
    }

    pub fn set_on_back(&mut self, handler: impl Fn(&mut Window, &mut App) + 'static) {
        self.on_back = Some(Rc::new(handler));
    }

    pub fn set_on_unlisted_link(
        &mut self,
        handler: impl Fn(ExternalLinkRequest, &mut App) + 'static,
    ) {
        self.on_unlisted_link = Some(Rc::new(handler));
    }

    pub fn load(&mut self, is_poll: bool, cx: &mut Context<Self>) {
        if !is_poll {
            self.loading = self.detail.is_none();
            self.error = None;
            cx.notify();
        }

        let core = Arc::clone(&self.core);
        let project_id = self.project_id;
        let number = self.number;
        let weak = cx.entity().downgrade();
        let executor = cx.background_executor().clone();
        cx.spawn(async move |_, cx| {
            let (detail_res, cand_res) = executor
                .spawn(async move {
                    let detail = if is_poll {
                        core.poll_pull_request_detail(project_id, number)
                    } else {
                        core.pull_request_detail(project_id, number)
                    };
                    let candidates = if is_poll {
                        None
                    } else {
                        core.pull_request_candidates(project_id).ok()
                    };
                    (detail, candidates)
                })
                .await;

            oxide_core::diag::best_effort(
                "github ui update",
                weak.update(cx, |this, cx| {
                    this.loading = false;
                    this.busy = false;
                    this.updating_branch = false;
                    match detail_res {
                        Ok(detail) => {
                            this.apply_detail(detail, cx);
                        }
                        Err(err) => {
                            if !is_poll {
                                this.error = Some(err.to_string().into());
                            }
                        }
                    }
                    if let Some(cand) = cand_res {
                        this.candidates = Some(cand);
                    }
                    this.sync_poll(cx);
                    cx.notify();
                }),
            );
        })
        .detach();
    }

    fn apply_detail(&mut self, detail: PullRequestDetail, cx: &mut Context<Self>) {
        self.image_cache.seed_signed_images(&detail.signed_images);
        let participants = detail.participants.clone();
        self.composer.update(cx, |ed, cx| {
            ed.set_participants(participants, cx);
            ed.set_submitting(false, cx);
        });
        if self.selected_merge_method.is_none()
            || !detail
                .merge_methods
                .contains(&self.selected_merge_method.unwrap_or(MergeMethod::Merge))
        {
            self.selected_merge_method = detail
                .default_merge_method
                .or_else(|| detail.merge_methods.first().copied());
        }
        self.diff_view.update(cx, |dv, cx| {
            dv.update_stats(
                detail.pull_request.number,
                detail.pull_request.url.clone(),
                detail.additions,
                detail.deletions,
                detail.changed_files,
                cx,
            );
        });
        self.detail = Some(detail);
    }

    fn sync_poll(&mut self, cx: &mut Context<Self>) {
        let should_poll = self.visible
            && self.detail.as_ref().is_some_and(|d| {
                matches!(d.phase, PullRequestPhase::Open | PullRequestPhase::Draft)
                    && has_pending_checks(&d.checks)
            });

        if !should_poll {
            self.poll_task = None;
            return;
        }
        if self.poll_task.is_some() {
            return;
        }

        let weak = cx.entity().downgrade();
        let executor = cx.background_executor().clone();
        self.poll_task = Some(cx.spawn(async move |_, cx| {
            executor.timer(Duration::from_secs(6)).await;
            oxide_core::diag::best_effort(
                "github ui update",
                weak.update(cx, |this, cx| {
                    this.poll_task = None;
                    this.load(true, cx);
                }),
            );
        }));
    }

    fn apply_edit(&mut self, edit: PullRequestEdit, cx: &mut Context<Self>) {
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
                .spawn(async move { core.edit_pull_request(project_id, number, &edit) })
                .await;
            oxide_core::diag::best_effort(
                "github ui update",
                weak.update(cx, |this, cx| match res {
                    Ok(()) => this.load(false, cx),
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

    fn set_draft(&mut self, draft: bool, cx: &mut Context<Self>) {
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
                .spawn(async move { core.set_pull_request_draft(project_id, number, draft) })
                .await;
            oxide_core::diag::best_effort(
                "github ui update",
                weak.update(cx, |this, cx| match res {
                    Ok(()) => this.load(false, cx),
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

    fn update_branch(&mut self, cx: &mut Context<Self>) {
        self.updating_branch = true;
        self.error = None;
        cx.notify();
        let core = Arc::clone(&self.core);
        let project_id = self.project_id;
        let number = self.number;
        let weak = cx.entity().downgrade();
        let executor = cx.background_executor().clone();
        cx.spawn(async move |_, cx| {
            let res = executor
                .spawn(async move { core.update_pull_request_branch(project_id, number) })
                .await;
            oxide_core::diag::best_effort(
                "github ui update",
                weak.update(cx, |this, cx| match res {
                    Ok(()) => this.load(false, cx),
                    Err(err) => {
                        this.updating_branch = false;
                        this.error = Some(err.to_string().into());
                        cx.notify();
                    }
                }),
            );
        })
        .detach();
    }

    fn merge_pr(&mut self, auto: bool, cx: &mut Context<Self>) {
        let Some(method) = self.selected_merge_method else {
            self.error = Some("No merge method is allowed for this repository.".into());
            cx.notify();
            return;
        };
        let delete_branch = self.delete_branch;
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
                .spawn(async move {
                    core.merge_pull_request(project_id, number, method, delete_branch, auto)
                })
                .await;
            oxide_core::diag::best_effort(
                "github ui update",
                weak.update(cx, |this, cx| match res {
                    Ok(()) => this.load(false, cx),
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

    fn close_pr(&mut self, cx: &mut Context<Self>) {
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
                .spawn(async move { core.close_pull_request(project_id, number) })
                .await;
            oxide_core::diag::best_effort(
                "github ui update",
                weak.update(cx, |this, cx| match res {
                    Ok(()) => this.load(false, cx),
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
                .spawn(async move { core.comment_pull_request(project_id, number, &body) })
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
                                    this.load(false, cx);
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
                    Ok(()) => this.load(false, cx),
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
                    Ok(()) => this.load(false, cx),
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
                    Ok(()) => this.load(false, cx),
                    Err(err) => {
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

    fn render_markdown_for(
        core: Arc<Core>,
        project_id: u32,
        image_cache: GithubImageCache,
        weak: gpui_kit::WeakEntity<Self>,
        id: &str,
        body: &str,
    ) -> AnyElement {
        let w_unlisted = weak.clone();
        let w_err = weak.clone();
        let w_img = weak;
        MarkdownView::new(
            SharedString::from(id.to_string()),
            body.to_string(),
            core,
            project_id,
        )
        .image_cache(image_cache)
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
}

fn merge_method_label(method: MergeMethod) -> &'static str {
    match method {
        MergeMethod::Merge => "Merge commit",
        MergeMethod::Squash => "Squash and merge",
        MergeMethod::Rebase => "Rebase and merge",
    }
}

impl Render for PullRequestReview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = OxideTokens::global(cx);
        let tab_idx = match self.sub_tab {
            PrSubTab::Conversation => 0,
            PrSubTab::Diff => 1,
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
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        Button::new("pr-detail-back")
                            .ghost()
                            .xsmall()
                            .icon(OxideIcon::ArrowLeft.lucide())
                            .label("Pull requests")
                            .on_click(cx.listener(|this, _, window, cx| {
                                if let Some(cb) = &this.on_back {
                                    cb(window, cx);
                                }
                            })),
                    )
                    .child(
                        TabBar::new("pr-detail-tabs")
                            .segmented()
                            .xsmall()
                            .selected_index(tab_idx)
                            .child(Tab::new().label("Conversation"))
                            .child(Tab::new().label("Diff"))
                            .on_click(cx.listener(|this, idx: &usize, _, cx| {
                                this.sub_tab = if *idx == 0 {
                                    PrSubTab::Conversation
                                } else {
                                    PrSubTab::Diff
                                };
                                cx.notify();
                            })),
                    ),
            )
            .child(
                h_flex()
                    .gap_1()
                    .items_center()
                    .child(
                        Button::new("pr-detail-refresh")
                            .ghost()
                            .xsmall()
                            .icon(OxideIcon::Refresh.lucide())
                            .loading(self.loading || self.busy)
                            .tooltip("Refresh pull request")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.load(false, cx);
                            })),
                    )
                    .when_some(
                        self.detail.as_ref().map(|d| d.pull_request.url.clone()),
                        |row, url| {
                            row.child(render_open_on_github_button(
                                "pr-detail-gh",
                                cx.listener(move |this, _, _, cx| {
                                    this.open_url(url.clone(), cx);
                                }),
                            ))
                        },
                    ),
            );

        let mut root = v_flex().size_full().child(top_bar);

        if let Some(err) = &self.error {
            root = root.child(ErrorBanner::new("pr-detail-error", err.clone()).on_dismiss(
                cx.listener(|this, _, _, cx| {
                    this.error = None;
                    cx.notify();
                }),
            ));
        }

        if self.loading && self.detail.is_none() {
            return root.child(LoadingSkeleton::new(SkeletonKind::Detail));
        }

        if self.sub_tab == PrSubTab::Diff {
            return root.child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(self.diff_view.clone()),
            );
        }

        let Some(detail) = self.detail.clone() else {
            return root;
        };

        let (phase_label, phase_variant) = match detail.phase {
            PullRequestPhase::Draft => ("Draft", PillVariant::Neutral),
            PullRequestPhase::Open => ("Open", PillVariant::Success),
            PullRequestPhase::Merged => ("Merged", PillVariant::Hint),
            PullRequestPhase::Closed => ("Closed", PillVariant::Danger),
        };

        let mut scroll_body = v_flex()
            .id("pr-detail-scroll")
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .p_3()
            .gap_3();

        // Hero + phase pill + diffstat + head -> base
        scroll_body = scroll_body.child(
            v_flex()
                .gap_1p5()
                .child(
                    div()
                        .text_base()
                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                        .text_color(tokens.fg_bright)
                        .child(format!(
                            "{} #{}",
                            detail.pull_request.title, detail.pull_request.number
                        )),
                )
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .flex_wrap()
                        .child(StatusPill::new(phase_label).variant(phase_variant))
                        .child(
                            div()
                                .px_1p5()
                                .py(px(1.0))
                                .rounded(px(4.0))
                                .bg(tokens.surface)
                                .border_1()
                                .border_color(tokens.border)
                                .font_family(tokens.appearance.code.family.clone())
                                .text_xs()
                                .text_color(tokens.fg)
                                .child(format!(
                                    "{} → {}",
                                    detail.pull_request.head, detail.pull_request.base
                                )),
                        )
                        .child(
                            h_flex()
                                .gap_1()
                                .items_center()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(tokens.success)
                                        .child(format!("+{}", detail.additions)),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(tokens.error)
                                        .child(format!("-{}", detail.deletions)),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(tokens.fg_muted)
                                        .child(format!("· {} files", detail.changed_files)),
                                ),
                        )
                        .child(div().text_xs().text_color(tokens.fg_muted).child(format!(
                            "{} opened {}",
                            detail.pull_request.author,
                            format_relative_time(&detail.pull_request.created_at)
                        ))),
                ),
        );

        // Collapsible description
        let weak_desc = cx.entity().downgrade();
        let desc_header = h_flex()
            .id("pr-desc-toggle")
            .w_full()
            .px_3()
            .py_1p5()
            .items_center()
            .justify_between()
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| {
                this.description_collapsed = !this.description_collapsed;
                cx.notify();
            }))
            .child(
                h_flex()
                    .gap_1p5()
                    .items_center()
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
            );

        let mut desc_card = v_flex()
            .w_full()
            .rounded(px(8.0))
            .border_1()
            .border_color(tokens.border)
            .bg(tokens.surface)
            .child(desc_header);

        if !self.description_collapsed {
            desc_card = desc_card
                .child(div().p_3().border_t_1().border_color(tokens.border).child(
                    Self::render_markdown_for(
                        Arc::clone(&self.core),
                        self.project_id,
                        self.image_cache.clone(),
                        weak_desc,
                        "pr-desc-md",
                        &detail.body,
                    ),
                ))
                .child(
                    div().px_3().pb_2().child(
                        ReactionsBar::new("pr-desc-reactions", detail.reactions.clone())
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
        scroll_body = scroll_body.child(desc_card);

        // MergeStatus checklist + Update branch
        if matches!(
            detail.phase,
            PullRequestPhase::Open | PullRequestPhase::Draft
        ) {
            scroll_body = scroll_body.child(render_merge_status_card(
                &detail,
                self.updating_branch,
                cx.listener(|this, _, _, cx| {
                    this.update_branch(cx);
                }),
                cx,
            ));
        }

        // Checks proportional bar + expandable details
        if !detail.checks.is_empty() {
            let weak_check = cx.entity().downgrade();
            let open_check: crate::pr_checks::OpenCheckHandler = Rc::new(move |url, _, cx| {
                oxide_core::diag::best_effort(
                    "pr check open url",
                    weak_check.update(cx, |this, cx| this.open_url(url, cx)),
                );
            });
            scroll_body = scroll_body.child(render_checks_card(
                &detail.checks,
                self.checks_expanded,
                cx.listener(|this, _, _, cx| {
                    this.checks_expanded = !this.checks_expanded;
                    cx.notify();
                }),
                &open_check,
                cx,
            ));
        }

        // PullRequestPeople: Reviewers, Assignees, Labels, Convert to draft
        let candidates = self.candidates.clone();
        let current_reviewers: HashSet<String> =
            detail.reviewers.iter().map(|r| r.login.clone()).collect();
        let current_assignees: HashSet<String> = detail.assignees.iter().cloned().collect();
        let current_labels: HashSet<String> =
            detail.labels.iter().map(|l| l.name.clone()).collect();
        let entity = cx.entity();

        let reviewers_pop = Popover::new("pr-reviewers-pop")
            .anchor(Anchor::BottomLeft)
            .trigger(
                Button::new("pr-reviewers-btn")
                    .outline()
                    .xsmall()
                    .icon(OxideIcon::Eye.lucide())
                    .label(if detail.reviewers.is_empty() {
                        "Reviewers".to_string()
                    } else {
                        format!("Reviewers ({})", detail.reviewers.len())
                    }),
            )
            .content({
                let candidates = candidates.clone();
                let current = current_reviewers;
                let entity = entity.clone();
                move |_, _, _| {
                    let mut list = v_flex().p_2().gap_1().w(px(220.0)).max_h(px(220.0));
                    if let Some(cand) = &candidates {
                        for (idx, login) in cand.users.iter().enumerate() {
                            let is_sel = current.contains(login);
                            let login_owned = login.clone();
                            let entity = entity.clone();
                            list = list.child(
                                Checkbox::new(SharedString::from(format!("pr-rev-{idx}")))
                                    .small()
                                    .checked(is_sel)
                                    .label(login_owned.clone())
                                    .on_click(move |checked, _, cx| {
                                        let mut edit = PullRequestEdit::default();
                                        if *checked {
                                            edit.add_reviewers.push(login_owned.clone());
                                        } else {
                                            edit.remove_reviewers.push(login_owned.clone());
                                        }
                                        entity.update(cx, |this, cx| this.apply_edit(edit, cx));
                                    }),
                            );
                        }
                    }
                    list
                }
            });

        let assignees_pop = Popover::new("pr-assignees-pop")
            .anchor(Anchor::BottomLeft)
            .trigger(
                Button::new("pr-assignees-btn")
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
                                Checkbox::new(SharedString::from(format!("pr-asgn-{idx}")))
                                    .small()
                                    .checked(is_sel)
                                    .label(login_owned.clone())
                                    .on_click(move |checked, _, cx| {
                                        let mut edit = PullRequestEdit::default();
                                        if *checked {
                                            edit.add_assignees.push(login_owned.clone());
                                        } else {
                                            edit.remove_assignees.push(login_owned.clone());
                                        }
                                        entity.update(cx, |this, cx| this.apply_edit(edit, cx));
                                    }),
                            );
                        }
                    }
                    list
                }
            });

        let labels_pop = Popover::new("pr-labels-pop")
            .anchor(Anchor::BottomLeft)
            .trigger(
                Button::new("pr-labels-btn")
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
                                Checkbox::new(SharedString::from(format!("pr-lbl-{idx}")))
                                    .small()
                                    .checked(is_sel)
                                    .label(name_owned.clone())
                                    .on_click(move |checked, _, cx| {
                                        let mut edit = PullRequestEdit::default();
                                        if *checked {
                                            edit.add_labels.push(name_owned.clone());
                                        } else {
                                            edit.remove_labels.push(name_owned.clone());
                                        }
                                        entity.update(cx, |this, cx| this.apply_edit(edit, cx));
                                    }),
                            );
                        }
                    }
                    list
                }
            });

        let mut people_bar = h_flex()
            .w_full()
            .gap_2()
            .items_center()
            .flex_wrap()
            .child(reviewers_pop)
            .child(assignees_pop)
            .child(labels_pop);

        if detail.phase == PullRequestPhase::Open {
            people_bar = people_bar.child(
                Button::new("pr-convert-draft")
                    .ghost()
                    .xsmall()
                    .label("Convert to draft")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.set_draft(true, cx);
                    })),
            );
        }

        for rev in &detail.reviewers {
            let (icon, color) = match rev.state {
                ReviewState::Approved => (OxideIcon::CircleCheck, tokens.success),
                ReviewState::ChangesRequested => (OxideIcon::CircleX, tokens.error),
                ReviewState::Requested => (OxideIcon::Eye, tokens.warning),
                ReviewState::Commented | ReviewState::Dismissed => {
                    (OxideIcon::Info, tokens.fg_muted)
                }
            };
            people_bar = people_bar.child(
                h_flex()
                    .gap_1()
                    .items_center()
                    .child(AvatarBadge::new(rev.login.clone()).size_px(18.0))
                    .child(icon.icon().xsmall().text_color(color)),
            );
        }
        for label in &detail.labels {
            people_bar = people_bar.child(render_label_chip(label, cx));
        }

        scroll_body = scroll_body.child(people_bar);

        // Unified Timeline
        scroll_body = scroll_body.child(Divider);
        let core_tl = Arc::clone(&self.core);
        let pid_tl = self.project_id;
        let cache_tl = self.image_cache.clone();
        let weak_tl = cx.entity().downgrade();
        let callbacks = PrTimelineCallbacks {
            render_markdown: Rc::new(move |id, body, _| {
                Self::render_markdown_for(
                    Arc::clone(&core_tl),
                    pid_tl,
                    cache_tl.clone(),
                    weak_tl.clone(),
                    id,
                    body,
                )
            }),
            on_edit_comment: Rc::new(|_, _, _, _| {}),
            on_delete_comment: Rc::new({
                let weak = cx.entity().downgrade();
                move |cid, _, cx| {
                    oxide_core::diag::best_effort(
                        "github ui update",
                        weak.update(cx, |this, cx| this.delete_comment(cid, cx)),
                    );
                }
            }),
            on_toggle_reaction: Rc::new({
                let weak = cx.entity().downgrade();
                move |sid, content, add, _, cx| {
                    oxide_core::diag::best_effort(
                        "pr timeline toggle reaction",
                        weak.update(cx, |this, cx| {
                            this.toggle_reaction(sid, content, add, cx);
                        }),
                    );
                }
            }),
        };
        let callbacks = PrTimelineCallbacks {
            on_edit_comment: Rc::new({
                let weak = cx.entity().downgrade();
                move |cid, body, window, cx| {
                    oxide_core::diag::best_effort(
                        "github ui update",
                        weak.update(cx, |this, cx| {
                            this.editing_comment_id = Some(cid);
                            this.comment_edit_editor.update(cx, |ed, cx| {
                                ed.set_value(&body, window, cx);
                            });
                            cx.notify();
                        }),
                    );
                }
            }),
            ..callbacks
        };

        for (idx, item) in detail.timeline.iter().enumerate() {
            scroll_body = scroll_body.child(render_pr_timeline_item(
                idx,
                item,
                &detail.viewer,
                self.editing_comment_id.as_deref(),
                self.comment_edit_editor.clone().into_any_element(),
                &callbacks,
                cx,
            ));
        }

        // Comment composer
        scroll_body = scroll_body.child(self.composer.clone());
        root = root.child(scroll_body);

        // MergeFooter
        if matches!(
            detail.phase,
            PullRequestPhase::Open | PullRequestPhase::Draft
        ) {
            let readiness = evaluate_merge_readiness(&detail);
            let method_label = self
                .selected_merge_method
                .map(merge_method_label)
                .unwrap_or("No merge method");
            let methods = detail.merge_methods.clone();
            let entity_footer = cx.entity();

            let footer = h_flex()
                .w_full()
                .px_3()
                .py_2()
                .gap_2()
                .items_center()
                .justify_between()
                .border_t_1()
                .border_color(tokens.border)
                .bg(tokens.surface)
                .child(h_flex().gap_2().items_center().when(
                    detail.phase == PullRequestPhase::Open && !methods.is_empty(),
                    |row| {
                        let row = row.child(
                            Popover::new("pr-merge-method-pop")
                                .anchor(Anchor::TopLeft)
                                .trigger(
                                    Button::new("pr-merge-method-btn")
                                        .outline()
                                        .small()
                                        .label(method_label),
                                )
                                .content(move |_, _, cx| {
                                    let pop_entity = cx.entity();
                                    let mut menu = v_flex().p_1().gap_0p5();
                                    for (idx, m) in methods.iter().enumerate() {
                                        let method = *m;
                                        let entity = entity_footer.clone();
                                        let pop = pop_entity.clone();
                                        menu = menu.child(
                                            Button::new(SharedString::from(format!(
                                                "merge-method-{idx}"
                                            )))
                                            .ghost()
                                            .xsmall()
                                            .label(merge_method_label(method))
                                            .on_click(move |_, window, cx| {
                                                entity.update(cx, |this, cx| {
                                                    this.selected_merge_method = Some(method);
                                                    cx.notify();
                                                });
                                                pop.update(cx, |s, cx| s.dismiss(window, cx));
                                            }),
                                        );
                                    }
                                    menu
                                }),
                        );
                        if !detail.delete_branch_on_merge {
                            row.child(
                                Checkbox::new("pr-delete-branch-cb")
                                    .small()
                                    .checked(self.delete_branch)
                                    .label("Delete branch")
                                    .on_click(cx.listener(|this, val, _, cx| {
                                        this.delete_branch = *val;
                                        cx.notify();
                                    })),
                            )
                        } else {
                            row
                        }
                    },
                ))
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(
                            Button::new("pr-close-btn")
                                .ghost()
                                .small()
                                .label("Close")
                                .disabled(self.busy)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.close_pr(cx);
                                })),
                        )
                        .when(detail.phase == PullRequestPhase::Draft, |row| {
                            row.child(
                                Button::new("pr-ready-btn")
                                    .primary()
                                    .small()
                                    .label("Ready for review")
                                    .loading(self.busy)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.set_draft(false, cx);
                                    })),
                            )
                        })
                        .when(detail.phase == PullRequestPhase::Open, |row| {
                            if readiness.can_merge_now {
                                row.child(
                                    Button::new("pr-merge-btn")
                                        .primary()
                                        .small()
                                        .icon(OxideIcon::GitMerge.lucide())
                                        .label("Merge")
                                        .loading(self.busy)
                                        .disabled(self.busy || self.selected_merge_method.is_none())
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.merge_pr(false, cx);
                                        })),
                                )
                            } else {
                                row.child(
                                    Button::new("pr-auto-merge-btn")
                                        .outline()
                                        .small()
                                        .icon(OxideIcon::GitMerge.lucide())
                                        .label("Enable auto-merge")
                                        .loading(self.busy)
                                        .disabled(
                                            self.busy
                                                || !readiness.can_auto_merge
                                                || self.selected_merge_method.is_none(),
                                        )
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.merge_pr(true, cx);
                                        })),
                                )
                            }
                        }),
                );
            root = root.child(footer);
        }

        root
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
