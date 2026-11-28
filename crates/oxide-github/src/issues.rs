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
use oxide_core::{Core, GithubAvailability, IssueSummary, IssuesState};
use oxide_theme::{
    AvatarBadge, EmptyState, ErrorBanner, LoadingSkeleton, OxideIcon, OxideTokens, SkeletonKind,
};

use crate::GithubSurfaceEvent;
use crate::issue_create::IssueCreate;
use crate::issue_detail::IssueDetailView;
use crate::setup::{GithubSetup, NonGitEmptyState};
use crate::shared::{
    NonGitReason, classify_git_error, format_relative_time, open_link_with_callback,
    render_issue_state_icon, render_label_chip,
};

enum IssuesRoute {
    List,
    Detail {
        stack: Vec<u32>,
        view: Entity<IssueDetailView>,
    },
    Create {
        view: Entity<IssueCreate>,
    },
}

/// Top-level GitHub Issues surface (`List`, `Detail` with nav stack, `Create`, `GithubSetup`).
pub struct IssuesSurface {
    core: Arc<Core>,
    project_id: u32,
    focus: FocusHandle,
    visible: bool,
    issues_state: Option<IssuesState>,
    non_git: Option<(NonGitReason, String)>,
    issues: Vec<IssueSummary>,
    loading: bool,
    error: Option<SharedString>,
    closed: bool,
    mine: bool,
    search_input: Entity<InputState>,
    search_debounce: Option<Task<()>>,
    route: IssuesRoute,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<GithubSurfaceEvent> for IssuesSurface {}

impl Focusable for IssuesSurface {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl IssuesSurface {
    pub fn new(
        core: Arc<Core>,
        project_id: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        let search_input = cx.new(|cx| InputState::new(window, cx).placeholder("Search issues..."));
        let search_sub = cx.subscribe_in(&search_input, window, |this, _, event, _, cx| {
            if let InputEvent::Change = event {
                this.schedule_search(cx);
            }
        });

        let mut surface = Self {
            core,
            project_id,
            focus,
            visible: true,
            issues_state: None,
            non_git: None,
            issues: Vec::new(),
            loading: true,
            error: None,
            closed: false,
            mine: false,
            search_input,
            search_debounce: None,
            route: IssuesRoute::List,
            _subscriptions: vec![search_sub],
        };
        surface.refresh(cx);
        surface
    }

    pub fn reset_to_list(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.route = IssuesRoute::List;
        self.refresh(cx);
    }

    pub fn set_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        self.visible = visible;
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
        let closed = self.closed;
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
                    let list = core.list_issues(project_id, closed, mine, &search)?;
                    Ok::<_, oxide_core::Error>((state, list))
                })
                .await;

            oxide_core::diag::best_effort(
                "github ui update",
                weak.update(cx, |this, cx| {
                    this.loading = false;
                    match result {
                        Ok((state, list)) => {
                            this.issues_state = Some(state);
                            this.issues = list;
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
        let closed = self.closed;
        let mine = self.mine;
        let search = self.search_input.read(cx).value().to_string();
        let weak = cx.entity().downgrade();
        let executor = cx.background_executor().clone();

        cx.spawn(async move |_, cx| {
            let res = executor
                .spawn(async move { core.list_issues(project_id, closed, mine, &search) })
                .await;
            oxide_core::diag::best_effort(
                "github ui update",
                weak.update(cx, |this, cx| {
                    this.loading = false;
                    match res {
                        Ok(list) => this.issues = list,
                        Err(err) => this.error = Some(err.to_string().into()),
                    }
                    cx.notify();
                }),
            );
        })
        .detach();
    }

    fn open_issue(&mut self, number: u32, push: bool, window: &mut Window, cx: &mut Context<Self>) {
        let mut stack = match &self.route {
            IssuesRoute::Detail { stack, .. } if push => stack.clone(),
            _ => Vec::new(),
        };
        if stack.last() != Some(&number) {
            stack.push(number);
        }
        let parent_number = stack
            .len()
            .checked_sub(2)
            .and_then(|i| stack.get(i).copied());
        let view = self.build_detail_view(number, parent_number, window, cx);
        self.route = IssuesRoute::Detail { stack, view };
        cx.notify();
    }

    fn pop_issue(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next_stack = match &self.route {
            IssuesRoute::Detail { stack, .. } if stack.len() > 1 => {
                let mut s = stack.clone();
                s.pop();
                Some(s)
            }
            _ => None,
        };
        if let Some(stack) = next_stack
            && let Some(&number) = stack.last()
        {
            let parent_number = stack
                .len()
                .checked_sub(2)
                .and_then(|i| stack.get(i).copied());
            let view = self.build_detail_view(number, parent_number, window, cx);
            self.route = IssuesRoute::Detail { stack, view };
            cx.notify();
            return;
        }
        self.route = IssuesRoute::List;
        self.load_list(cx);
    }

    fn build_detail_view(
        &self,
        number: u32,
        parent_number: Option<u32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<IssueDetailView> {
        let weak = cx.entity().downgrade();
        cx.new(|cx| {
            let mut view = IssueDetailView::new(
                Arc::clone(&self.core),
                self.project_id,
                number,
                parent_number,
                window,
                cx,
            );
            let w_back = weak.clone();
            view.set_on_back(move |window, cx| {
                oxide_core::diag::best_effort(
                    "github ui update",
                    w_back.update(cx, |this, cx| this.pop_issue(window, cx)),
                );
            });
            let w_nav = weak.clone();
            view.set_on_navigate_issue(move |target, window, cx| {
                oxide_core::diag::best_effort(
                    "github ui update",
                    w_nav.update(cx, |this, cx| this.open_issue(target, true, window, cx)),
                );
            });
            let w_link = weak;
            view.set_on_unlisted_link(move |req, cx| {
                oxide_core::diag::best_effort(
                    "github ui update",
                    w_link.update(cx, |_, cx| {
                        cx.emit(GithubSurfaceEvent::ExternalLink(req));
                    }),
                );
            });
            view
        })
    }

    fn open_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let weak = cx.entity().downgrade();
        let view = cx.new(|cx| {
            let mut create = IssueCreate::new(Arc::clone(&self.core), self.project_id, window, cx);
            let w_created = weak.clone();
            create.set_on_created(move |summary, window, cx| {
                oxide_core::diag::best_effort(
                    "github ui update",
                    w_created.update(cx, |this, cx| {
                        this.open_issue(summary.number, false, window, cx);
                    }),
                );
            });
            let w_cancel = weak.clone();
            create.set_on_cancel(move |window, cx| {
                oxide_core::diag::best_effort(
                    "github ui update",
                    w_cancel.update(cx, |this, cx| this.reset_to_list(window, cx)),
                );
            });
            let w_link = weak;
            create.set_on_unlisted_link(move |req, cx| {
                oxide_core::diag::best_effort(
                    "github ui update",
                    w_link.update(cx, |_, cx| {
                        cx.emit(GithubSurfaceEvent::ExternalLink(req));
                    }),
                );
            });
            create
        });
        self.route = IssuesRoute::Create { view };
        cx.notify();
    }

    fn render_issue_row(&self, issue: &IssueSummary, cx: &Context<Self>) -> impl IntoElement {
        let tokens = OxideTokens::global(cx);
        let number = issue.number;

        let mut badges = h_flex().gap_1p5().items_center().flex_wrap();
        if issue.blocked_by_count > 0 {
            badges = badges.child(
                div()
                    .px_1p5()
                    .py(px(1.0))
                    .rounded_full()
                    .bg(tokens.warning.opacity(0.14))
                    .text_color(tokens.warning)
                    .text_xs()
                    .child(format!("Blocked ({})", issue.blocked_by_count)),
            );
        }
        if issue.sub_issues_total > 0 {
            badges = badges.child(
                div()
                    .px_1p5()
                    .py(px(1.0))
                    .rounded_full()
                    .bg(tokens.element)
                    .text_color(tokens.fg_muted)
                    .text_xs()
                    .child(format!(
                        "{}/{} sub-issues",
                        issue.sub_issues_completed, issue.sub_issues_total
                    )),
            );
        }
        if let Some(parent) = &issue.parent {
            badges = badges.child(
                div()
                    .px_1p5()
                    .py(px(1.0))
                    .rounded_full()
                    .bg(tokens.element)
                    .text_color(tokens.fg_muted)
                    .text_xs()
                    .child(format!("Parent #{}", parent.number)),
            );
        }
        for label in issue.labels.iter().take(4) {
            badges = badges.child(render_label_chip(label, cx));
        }

        let mut avatars = h_flex().gap_1().items_center();
        for login in issue.assignees.iter().take(3) {
            avatars = avatars.child(AvatarBadge::new(login.clone()).size_px(18.0));
        }

        v_flex()
            .id(SharedString::from(format!("issue-row-{number}")))
            .w_full()
            .px_3()
            .py_2p5()
            .gap_1p5()
            .border_b_1()
            .border_color(tokens.border)
            .hover(|s| s.bg(tokens.surface))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, window, cx| {
                this.open_issue(number, false, window, cx);
            }))
            .child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .items_center()
                    .child(render_issue_state_icon(
                        &issue.state,
                        &issue.state_reason,
                        cx,
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .font_weight(gpui_kit::FontWeight::MEDIUM)
                            .text_color(tokens.fg)
                            .truncate()
                            .child(SharedString::from(issue.title.clone())),
                    )
                    .child(avatars),
            )
            .child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .items_center()
                    .justify_between()
                    .child(div().text_xs().text_color(tokens.fg_muted).child(format!(
                        "#{} · {} · {}",
                        issue.number,
                        issue.author,
                        format_relative_time(&issue.created_at)
                    )))
                    .when(issue.comments_count > 0, |row| {
                        row.child(
                            div()
                                .text_xs()
                                .text_color(tokens.fg_faint)
                                .child(format!("{} comments", issue.comments_count)),
                        )
                    }),
            )
            .when(
                issue.blocked_by_count > 0
                    || issue.sub_issues_total > 0
                    || issue.parent.is_some()
                    || !issue.labels.is_empty(),
                |col| col.child(badges),
            )
    }
}

impl Render for IssuesSurface {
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

        if let Some(state) = &self.issues_state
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
                                        "issues install link",
                                        weak.update(cx, |_, cx| {
                                            cx.emit(GithubSurfaceEvent::ExternalLink(req));
                                        }),
                                    );
                                },
                                move |err, cx| {
                                    oxide_core::diag::best_effort(
                                        "issues install link error",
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
            IssuesRoute::Detail { view, .. } => div()
                .track_focus(&self.focus)
                .size_full()
                .child(view.clone())
                .into_any_element(),
            IssuesRoute::Create { view } => div()
                .track_focus(&self.focus)
                .size_full()
                .child(view.clone())
                .into_any_element(),
            IssuesRoute::List => {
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
                        Button::new("issues-open-toggle")
                            .ghost()
                            .xsmall()
                            .selected(!self.closed)
                            .label("Open")
                            .on_click(cx.listener(|this, _, _, cx| {
                                if this.closed {
                                    this.closed = false;
                                    this.load_list(cx);
                                }
                            })),
                    )
                    .child(
                        Button::new("issues-closed-toggle")
                            .ghost()
                            .xsmall()
                            .selected(self.closed)
                            .label("Closed")
                            .on_click(cx.listener(|this, _, _, cx| {
                                if !this.closed {
                                    this.closed = true;
                                    this.load_list(cx);
                                }
                            })),
                    )
                    .child(
                        Button::new("issues-mine-toggle")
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
                        Button::new("issues-refresh")
                            .ghost()
                            .xsmall()
                            .icon(OxideIcon::Refresh.lucide())
                            .loading(self.loading)
                            .tooltip("Refresh issues")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.load_list(cx);
                            })),
                    )
                    .child(
                        Button::new("issues-new")
                            .primary()
                            .xsmall()
                            .icon(OxideIcon::Add.lucide())
                            .label("New issue")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_create(window, cx);
                            })),
                    );

                let mut root = v_flex().track_focus(&self.focus).size_full().child(toolbar);

                if let Some(err) = &self.error {
                    root = root.child(
                        ErrorBanner::new("issues-list-error", err.clone()).on_dismiss(cx.listener(
                            |this, _, _, cx| {
                                this.error = None;
                                cx.notify();
                            },
                        )),
                    );
                }

                if self.loading && self.issues.is_empty() {
                    return root
                        .child(LoadingSkeleton::new(SkeletonKind::List))
                        .into_any_element();
                }

                if self.issues.is_empty() {
                    return root
                        .child(
                            EmptyState::new(if self.closed {
                                "No closed issues"
                            } else {
                                "No open issues"
                            })
                            .icon(OxideIcon::Issues)
                            .description("Create an issue or adjust your search filter."),
                        )
                        .into_any_element();
                }

                let mut list = v_flex()
                    .id("issues-list-scroll")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scroll();
                for issue in &self.issues {
                    list = list.child(self.render_issue_row(issue, cx));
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
