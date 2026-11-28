use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Selectable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::{
    App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Task, Window, div, px,
};
use oxide_core::{Core, GithubAvailability, IssuesState, PullRequest};
use oxide_theme::{
    EmptyState, ErrorBanner, LoadingSkeleton, OxideIcon, OxideTokens, PillVariant, SkeletonKind,
    StatusPill,
};

use crate::GithubSurfaceEvent;
use crate::pr_create::PullRequestCreate;
use crate::pr_detail::PullRequestReview;
use crate::setup::{GithubSetup, NonGitEmptyState};
use crate::shared::{
    NonGitReason, classify_git_error, format_relative_time, open_link_with_callback,
};

enum PrRoute {
    Browser,
    Review { view: Entity<PullRequestReview> },
    Create { view: Entity<PullRequestCreate> },
}

/// Top-level Pull Requests surface (`PullRequestPanel`).
pub struct PullRequestPanel {
    core: Arc<Core>,
    project_id: u32,
    focus: FocusHandle,
    visible: bool,
    gh_state: Option<IssuesState>,
    non_git: Option<(NonGitReason, String)>,
    pull_requests: Vec<PullRequest>,
    loading: bool,
    error: Option<SharedString>,
    mine: bool,
    search_input: Entity<InputState>,
    search_debounce: Option<Task<()>>,
    route: PrRoute,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<GithubSurfaceEvent> for PullRequestPanel {}

impl Focusable for PullRequestPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl PullRequestPanel {
    pub fn new(
        core: Arc<Core>,
        project_id: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        let search_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Search pull requests..."));
        let search_sub = cx.subscribe_in(&search_input, window, |this, _, event, _, cx| {
            if let InputEvent::Change = event {
                this.schedule_search(cx);
            }
        });

        let mut panel = Self {
            core,
            project_id,
            focus,
            visible: true,
            gh_state: None,
            non_git: None,
            pull_requests: Vec::new(),
            loading: true,
            error: None,
            mine: false,
            search_input,
            search_debounce: None,
            route: PrRoute::Browser,
            _subscriptions: vec![search_sub],
        };
        panel.refresh(cx);
        panel
    }

    pub fn reset_to_list(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.route = PrRoute::Browser;
        self.refresh(cx);
    }

    pub fn set_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        self.visible = visible;
        if let PrRoute::Review { view } = &self.route {
            view.update(cx, |review, cx| {
                review.set_visible(visible, cx);
            });
        }
        cx.notify();
    }

    fn schedule_search(&mut self, cx: &mut Context<Self>) {
        let weak = cx.entity().downgrade();
        let executor = cx.background_executor().clone();
        self.search_debounce = Some(cx.spawn(async move |_, cx| {
            executor.timer(Duration::from_millis(250)).await;
            oxide_core::diag::best_effort(
                "github ui update",
                weak.update(cx, |this, cx| {
                    this.load_list(cx);
                }),
            );
        }));
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.loading = true;
        self.error = None;
        self.non_git = None;
        cx.notify();

        let core = Arc::clone(&self.core);
        let project_id = self.project_id;
        let mine = self.mine;
        let search = self.search_input.read(cx).value().to_string();
        let weak = cx.entity().downgrade();
        let executor = cx.background_executor().clone();

        cx.spawn(async move |_, cx| {
            let result = executor
                .spawn(async move {
                    let state = core.issues_state(project_id)?;
                    if state.availability != GithubAvailability::Ready {
                        return Ok((state, Vec::new()));
                    }
                    let list = core.list_pull_requests(project_id, mine, &search)?;
                    Ok::<_, oxide_core::Error>((state, list))
                })
                .await;

            oxide_core::diag::best_effort(
                "github ui update",
                weak.update(cx, |this, cx| {
                    this.loading = false;
                    match result {
                        Ok((state, list)) => {
                            this.gh_state = Some(state);
                            this.pull_requests = list;
                        }
                        Err(err) => {
                            let msg = err.to_string();
                            if let Some(reason) = classify_git_error(&msg) {
                                this.non_git = Some((reason, msg));
                            } else {
                                this.error = Some(msg.into());
                            }
                        }
                    }
                    cx.notify();
                }),
            );
        })
        .detach();
    }

    fn load_list(&mut self, cx: &mut Context<Self>) {
        self.loading = true;
        self.error = None;
        cx.notify();

        let core = Arc::clone(&self.core);
        let project_id = self.project_id;
        let mine = self.mine;
        let search = self.search_input.read(cx).value().to_string();
        let weak = cx.entity().downgrade();
        let executor = cx.background_executor().clone();

        cx.spawn(async move |_, cx| {
            let res = executor
                .spawn(async move { core.list_pull_requests(project_id, mine, &search) })
                .await;
            oxide_core::diag::best_effort(
                "github ui update",
                weak.update(cx, |this, cx| {
                    this.loading = false;
                    match res {
                        Ok(list) => this.pull_requests = list,
                        Err(err) => this.error = Some(err.to_string().into()),
                    }
                    cx.notify();
                }),
            );
        })
        .detach();
    }

    fn open_pr(&mut self, number: u32, window: &mut Window, cx: &mut Context<Self>) {
        let weak = cx.entity().downgrade();
        let visible = self.visible;
        let view = cx.new(|cx| {
            let mut review = PullRequestReview::new(
                Arc::clone(&self.core),
                self.project_id,
                number,
                visible,
                window,
                cx,
            );
            let w_back = weak.clone();
            review.set_on_back(move |window, cx| {
                oxide_core::diag::best_effort(
                    "github ui update",
                    w_back.update(cx, |this, cx| this.reset_to_list(window, cx)),
                );
            });
            let w_link = weak;
            review.set_on_unlisted_link(move |req, cx| {
                oxide_core::diag::best_effort(
                    "github ui update",
                    w_link.update(cx, |_, cx| {
                        cx.emit(GithubSurfaceEvent::ExternalLink(req));
                    }),
                );
            });
            review
        });
        self.route = PrRoute::Review { view };
        cx.notify();
    }

    fn open_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let weak = cx.entity().downgrade();
        let view = cx.new(|cx| {
            let mut create =
                PullRequestCreate::new(Arc::clone(&self.core), self.project_id, window, cx);
            let w_created = weak.clone();
            create.set_on_created(move |pr, window, cx| {
                oxide_core::diag::best_effort(
                    "github ui update",
                    w_created.update(cx, |this, cx| {
                        this.open_pr(pr.number, window, cx);
                    }),
                );
            });
            let w_cancel = weak;
            create.set_on_cancel(move |window, cx| {
                oxide_core::diag::best_effort(
                    "github ui update",
                    w_cancel.update(cx, |this, cx| this.reset_to_list(window, cx)),
                );
            });
            create
        });
        self.route = PrRoute::Create { view };
        cx.notify();
    }

    fn render_pr_row(&self, pr: &PullRequest, cx: &Context<Self>) -> impl IntoElement {
        let tokens = OxideTokens::global(cx);
        let number = pr.number;
        let icon_color = if pr.draft {
            tokens.fg_muted
        } else {
            tokens.success
        };

        v_flex()
            .id(SharedString::from(format!("pr-row-{number}")))
            .w_full()
            .px_3()
            .py_2p5()
            .gap_1p5()
            .border_b_1()
            .border_color(tokens.border)
            .hover(|s| s.bg(tokens.surface))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, window, cx| {
                this.open_pr(number, window, cx);
            }))
            .child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .items_center()
                    .child(OxideIcon::PullRequest.icon().small().text_color(icon_color))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .font_weight(gpui_kit::FontWeight::MEDIUM)
                            .text_color(tokens.fg)
                            .truncate()
                            .child(SharedString::from(pr.title.clone())),
                    )
                    .when(pr.draft, |row| {
                        row.child(StatusPill::new("Draft").variant(PillVariant::Neutral))
                    }),
            )
            .child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .items_center()
                    .justify_between()
                    .child(div().text_xs().text_color(tokens.fg_muted).child(format!(
                        "#{} · {} · {}",
                        pr.number,
                        pr.author,
                        format_relative_time(&pr.created_at)
                    )))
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
                            .text_color(tokens.fg_muted)
                            .child(format!("{} → {}", pr.head, pr.base)),
                    ),
            )
    }
}

impl Render for PullRequestPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = OxideTokens::global(cx);

        if let Some((reason, detail)) = &self.non_git {
            return div()
                .track_focus(&self.focus)
                .size_full()
                .child(
                    NonGitEmptyState::new(*reason)
                        .detail(detail.clone())
                        .on_retry(cx.listener(|this, _, _, cx| {
                            this.refresh(cx);
                        })),
                )
                .into_any_element();
        }

        if let Some(state) = &self.gh_state
            && state.availability != GithubAvailability::Ready
        {
            return div()
                .track_focus(&self.focus)
                .size_full()
                .child(
                    GithubSetup::new(state)
                        .on_retry(cx.listener(|this, _, _, cx| {
                            this.refresh(cx);
                        }))
                        .on_install_link(cx.listener(|this, _, _, cx| {
                            let weak = cx.entity().downgrade();
                            let weak2 = weak.clone();
                            open_link_with_callback(
                                Arc::clone(&this.core),
                                "https://cli.github.com/".to_string(),
                                cx,
                                move |req, cx| {
                                    oxide_core::diag::best_effort(
                                        "pr install link",
                                        weak.update(cx, |_, cx| {
                                            cx.emit(GithubSurfaceEvent::ExternalLink(req));
                                        }),
                                    );
                                },
                                move |err, cx| {
                                    oxide_core::diag::best_effort(
                                        "pr install link error",
                                        weak2.update(cx, |this, cx| {
                                            this.error = Some(err.into());
                                            cx.notify();
                                        }),
                                    );
                                },
                            );
                        })),
                )
                .into_any_element();
        }

        match &self.route {
            PrRoute::Review { view } => div()
                .track_focus(&self.focus)
                .size_full()
                .child(view.clone())
                .into_any_element(),
            PrRoute::Create { view } => div()
                .track_focus(&self.focus)
                .size_full()
                .child(view.clone())
                .into_any_element(),
            PrRoute::Browser => {
                let toolbar = h_flex()
                    .w_full()
                    .px_3()
                    .py_2()
                    .gap_2()
                    .items_center()
                    .border_b_1()
                    .border_color(tokens.border)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&self.search_input).small()),
                    )
                    .child(
                        Button::new("prs-mine-toggle")
                            .ghost()
                            .xsmall()
                            .selected(self.mine)
                            .label("Mine")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.mine = !this.mine;
                                this.load_list(cx);
                            })),
                    )
                    .child(
                        Button::new("prs-refresh")
                            .ghost()
                            .xsmall()
                            .icon(OxideIcon::Refresh.lucide())
                            .loading(self.loading)
                            .tooltip("Refresh pull requests")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.load_list(cx);
                            })),
                    )
                    .child(
                        Button::new("prs-new")
                            .primary()
                            .xsmall()
                            .icon(OxideIcon::Add.lucide())
                            .label("New pull request")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_create(window, cx);
                            })),
                    );

                let mut root = v_flex().track_focus(&self.focus).size_full().child(toolbar);

                if let Some(err) = &self.error {
                    root = root.child(ErrorBanner::new("prs-list-error", err.clone()).on_dismiss(
                        cx.listener(|this, _, _, cx| {
                            this.error = None;
                            cx.notify();
                        }),
                    ));
                }

                if self.loading && self.pull_requests.is_empty() {
                    return root
                        .child(LoadingSkeleton::new(SkeletonKind::List))
                        .into_any_element();
                }

                if self.pull_requests.is_empty() {
                    return root
                        .child(
                            EmptyState::new("No open pull requests")
                                .icon(OxideIcon::PullRequest)
                                .description(
                                    "Open a new pull request from a feature branch or adjust your search.",
                                ),
                        )
                        .into_any_element();
                }

                let mut list = v_flex()
                    .id("prs-list-scroll")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scroll();
                for pr in &self.pull_requests {
                    list = list.child(self.render_pr_row(pr, cx));
                }

                root.child(list).into_any_element()
            }
        }
    }
}

trait FluentWhenExt: Sized {
    fn when(self, cond: bool, f: impl FnOnce(Self) -> Self) -> Self {
        if cond { f(self) } else { self }
    }
}
impl<T> FluentWhenExt for T {}
