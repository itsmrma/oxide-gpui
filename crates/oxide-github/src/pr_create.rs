use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::{
    App, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
    div,
};
use oxide_core::{Core, PullRequest, PullRequestDraft, PullRequestInput};
use oxide_theme::{LoadingSkeleton, OxideIcon, OxideTokens, PillVariant, SkeletonKind, StatusPill};

use crate::branch_picker::BranchPicker;
use crate::markdown::MarkdownEditor;
use crate::shared::render_rich_error_card;

type CreatedHandler = Rc<dyn Fn(PullRequest, &mut Window, &mut App) + 'static>;
type CancelHandler = Rc<dyn Fn(&mut Window, &mut App) + 'static>;

/// Pull Request creation view with `BranchPicker` (head/base), auto-draft prefill,
/// ahead-commit counter, draft checkbox, and rich error card.
pub struct PullRequestCreate {
    core: Arc<Core>,
    project_id: u32,
    loading: bool,
    submitting: bool,
    error: Option<SharedString>,
    draft_info: Option<PullRequestDraft>,
    base_branches: Vec<String>,
    head: String,
    base: String,
    commits_beyond: Option<u32>,
    is_draft: bool,
    title_input: Entity<InputState>,
    body_editor: Entity<MarkdownEditor>,
    head_search: Entity<InputState>,
    base_search: Entity<InputState>,
    on_created: Option<CreatedHandler>,
    on_cancel: Option<CancelHandler>,
}

impl PullRequestCreate {
    pub fn new(
        core: Arc<Core>,
        project_id: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let title_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Pull request title"));
        let head_search =
            cx.new(|cx| InputState::new(window, cx).placeholder("Filter local branches..."));
        let base_search =
            cx.new(|cx| InputState::new(window, cx).placeholder("Filter base branches..."));
        let body_editor = cx.new(|cx| {
            MarkdownEditor::new(
                Arc::clone(&core),
                project_id,
                "Describe your changes...",
                "Create pull request",
                window,
                cx,
            )
        });
        let weak = cx.entity().downgrade();
        body_editor.update(cx, |ed, _| {
            let w = weak.clone();
            ed.set_on_submit(move |_, window, cx| {
                oxide_core::diag::best_effort(
                    "github ui update",
                    w.update(cx, |this, cx| this.submit(window, cx)),
                );
            });
        });

        let mut view = Self {
            core,
            project_id,
            loading: true,
            submitting: false,
            error: None,
            draft_info: None,
            base_branches: Vec::new(),
            head: String::new(),
            base: String::new(),
            commits_beyond: None,
            is_draft: false,
            title_input,
            body_editor,
            head_search,
            base_search,
            on_created: None,
            on_cancel: None,
        };
        view.load_draft(None, window, cx);
        view
    }

    pub fn set_on_created(
        &mut self,
        handler: impl Fn(PullRequest, &mut Window, &mut App) + 'static,
    ) {
        self.on_created = Some(Rc::new(handler));
    }

    pub fn set_on_cancel(&mut self, handler: impl Fn(&mut Window, &mut App) + 'static) {
        self.on_cancel = Some(Rc::new(handler));
    }

    fn load_draft(&mut self, head: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.loading = true;
        self.error = None;
        cx.notify();

        let core = Arc::clone(&self.core);
        let project_id = self.project_id;
        let weak = cx.entity().downgrade();
        let executor = cx.background_executor().clone();
        cx.spawn_in(window, async move |_, cx| {
            let (draft_res, bases_res) = executor
                .spawn(async move {
                    let draft = core.pull_request_draft(project_id, head.as_deref());
                    let bases = core.pull_request_base_branches(project_id).ok();
                    (draft, bases)
                })
                .await;
            oxide_core::diag::best_effort(
                "github ui update",
                cx.update(|window, cx| {
                    oxide_core::diag::best_effort(
                        "github ui update",
                        weak.update(cx, |this, cx| {
                            this.loading = false;
                            if let Some(bases) = bases_res {
                                this.base_branches = bases;
                            }
                            match draft_res {
                                Ok(draft) => {
                                    this.head = draft.head.clone();
                                    this.base = draft.base.clone();
                                    this.commits_beyond = draft.commits_beyond;
                                    let title = draft.title.clone();
                                    let body = draft.body.clone();
                                    this.title_input
                                        .update(cx, |input, cx| input.set_value(title, window, cx));
                                    this.body_editor
                                        .update(cx, |ed, cx| ed.set_value(&body, window, cx));
                                    this.draft_info = Some(draft);
                                }
                                Err(err) => {
                                    this.error = Some(err.to_string().into());
                                }
                            }
                            cx.notify();
                        }),
                    );
                }),
            );
        })
        .detach();
    }

    fn update_commits_beyond(&mut self, cx: &mut Context<Self>) {
        if self.head.is_empty() || self.base.is_empty() {
            return;
        }
        let core = Arc::clone(&self.core);
        let project_id = self.project_id;
        let head = self.head.clone();
        let base = self.base.clone();
        let weak = cx.entity().downgrade();
        let executor = cx.background_executor().clone();
        cx.spawn(async move |_, cx| {
            let res = executor
                .spawn(async move { core.pull_request_commits_beyond(project_id, &head, &base) })
                .await;
            oxide_core::diag::best_effort(
                "github ui update",
                weak.update(cx, |this, cx| {
                    if let Ok(beyond) = res {
                        this.commits_beyond = beyond;
                        cx.notify();
                    }
                }),
            );
        })
        .detach();
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let title = self.title_input.read(cx).value().trim().to_string();
        if title.is_empty() {
            self.error = Some("Write a pull request title.".into());
            cx.notify();
            return;
        }
        let input = PullRequestInput {
            title,
            body: self.body_editor.read(cx).value(cx),
            base: self.base.clone(),
            head: self.head.clone(),
            draft: self.is_draft,
        };

        self.submitting = true;
        self.error = None;
        cx.notify();

        let core = Arc::clone(&self.core);
        let project_id = self.project_id;
        let weak = cx.entity().downgrade();
        let executor = cx.background_executor().clone();
        cx.spawn_in(window, async move |_, cx| {
            let res = executor
                .spawn(async move { core.create_pull_request(project_id, &input) })
                .await;
            oxide_core::diag::best_effort(
                "github ui update",
                cx.update(|window, cx| {
                    oxide_core::diag::best_effort(
                        "github ui update",
                        weak.update(cx, |this, cx| {
                            this.submitting = false;
                            match res {
                                Ok(pr) => {
                                    if let Some(cb) = &this.on_created {
                                        cb(pr, window, cx);
                                    }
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
}

impl Render for PullRequestCreate {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = OxideTokens::global(cx);
        let top_bar = h_flex()
            .w_full()
            .px_3()
            .py_2()
            .items_center()
            .justify_between()
            .border_b_1()
            .border_color(tokens.border)
            .child(
                Button::new("pr-create-back")
                    .ghost()
                    .xsmall()
                    .icon(OxideIcon::ArrowLeft.lucide())
                    .label("Pull requests")
                    .on_click(cx.listener(|this, _, window, cx| {
                        if let Some(cb) = &this.on_cancel {
                            cb(window, cx);
                        }
                    })),
            );

        let root = v_flex().size_full().child(top_bar);

        if self.loading && self.draft_info.is_none() {
            return root.child(LoadingSkeleton::new(SkeletonKind::Detail));
        }

        let heads = self
            .draft_info
            .as_ref()
            .map(|d| d.heads.clone())
            .unwrap_or_default();
        let protected = self.draft_info.as_ref().is_some_and(|d| d.protected);

        let ahead_badge: SharedString = match self.commits_beyond {
            Some(0) => "0 commits ahead".into(),
            Some(1) => "1 commit ahead".into(),
            Some(n) => format!("{n} commits ahead").into(),
            None => "Unknown ahead count".into(),
        };
        let ahead_variant = match self.commits_beyond {
            Some(0) => PillVariant::Warning,
            Some(_) => PillVariant::Accent,
            None => PillVariant::Neutral,
        };

        let mut body = v_flex()
            .id("pr-create-scroll")
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .p_3()
            .gap_3();

        if let Some(err) = &self.error {
            body = body.child(render_rich_error_card(
                "Could not create pull request",
                err.clone(),
                cx,
            ));
        }

        if protected {
            body = body.child(render_rich_error_card(
                "Protected branch",
                format!(
                    "`{}` is a main branch. Switch to or select a feature branch to open a pull request.",
                    self.head
                ),
                cx,
            ));
        }

        let weak_base = cx.entity().downgrade();
        let weak_head = weak_base.clone();
        body = body.child(
            h_flex()
                .w_full()
                .gap_3()
                .items_end()
                .flex_wrap()
                .child(
                    BranchPicker::new(
                        "pr-base-picker",
                        "Base",
                        self.base.clone(),
                        self.base_branches.clone(),
                        self.base_search.clone(),
                    )
                    .on_select(move |branch, _, cx| {
                        oxide_core::diag::best_effort(
                            "github ui update",
                            weak_base.update(cx, |this, cx| {
                                this.base = branch;
                                this.update_commits_beyond(cx);
                                cx.notify();
                            }),
                        );
                    }),
                )
                .child(
                    div()
                        .pb_1p5()
                        .text_xs()
                        .text_color(tokens.fg_muted)
                        .child("←"),
                )
                .child(
                    BranchPicker::new(
                        "pr-head-picker",
                        "Compare (head)",
                        self.head.clone(),
                        heads,
                        self.head_search.clone(),
                    )
                    .on_select(move |branch, window, cx| {
                        oxide_core::diag::best_effort(
                            "github ui update",
                            weak_head.update(cx, |this, cx| {
                                this.load_draft(Some(branch), window, cx);
                            }),
                        );
                    }),
                )
                .child(
                    div()
                        .pb_1()
                        .child(StatusPill::new(ahead_badge).variant(ahead_variant)),
                ),
        );

        body = body.child(
            v_flex()
                .gap_1()
                .child(
                    div()
                        .text_xs()
                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                        .text_color(tokens.fg)
                        .child("Title"),
                )
                .child(Input::new(&self.title_input).small()),
        );

        body = body.child(self.body_editor.clone());

        let can_submit = !self.submitting && !protected && self.commits_beyond != Some(0);
        body = body.child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .child(
                    Checkbox::new("pr-create-draft-checkbox")
                        .small()
                        .checked(self.is_draft)
                        .label("Create as draft pull request")
                        .on_click(cx.listener(|this, val, _, cx| {
                            this.is_draft = *val;
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("pr-create-submit")
                        .primary()
                        .small()
                        .label(if self.is_draft {
                            "Create draft pull request"
                        } else {
                            "Create pull request"
                        })
                        .loading(self.submitting)
                        .disabled(!can_submit)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.submit(window, cx);
                        })),
                ),
        );

        root.child(body)
    }
}
