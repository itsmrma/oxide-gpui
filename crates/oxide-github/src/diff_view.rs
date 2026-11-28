use std::sync::Arc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::diff::{Diff, DiffFile, DiffMode, DiffState};
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::{
    App, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, SharedString,
    Styled as _, Window, div, px,
};
use oxide_core::{Core, diag};
use oxide_theme::{EmptyState, ErrorBanner, OxideIcon, OxideTokens};

use crate::shared::open_link_with_callback;

type UnlistedLinkHandler = Box<dyn Fn(oxide_theme::ExternalLinkRequest, &mut App) + 'static>;

/// Pull request diff viewer backed by `gpui_kit::component::diff::Diff`.
pub struct PrDiffView {
    core: Arc<Core>,
    diff_state: Entity<DiffState>,
    mode: DiffMode,
    pr_number: u32,
    pr_url: String,
    additions: u32,
    deletions: u32,
    changed_files: u32,
    error: Option<SharedString>,
    on_unlisted_link: Option<UnlistedLinkHandler>,
}

impl PrDiffView {
    pub fn new(
        core: Arc<Core>,
        pr_number: u32,
        pr_url: String,
        additions: u32,
        deletions: u32,
        changed_files: u32,
        cx: &mut Context<Self>,
    ) -> Self {
        let diff_state = cx.new(|cx| DiffState::new(Vec::<DiffFile>::new(), cx));
        Self {
            core,
            diff_state,
            mode: DiffMode::Unified,
            pr_number,
            pr_url,
            additions,
            deletions,
            changed_files,
            error: None,
            on_unlisted_link: None,
        }
    }

    pub fn set_on_unlisted_link(
        &mut self,
        handler: impl Fn(oxide_theme::ExternalLinkRequest, &mut App) + 'static,
    ) {
        self.on_unlisted_link = Some(Box::new(handler));
    }

    pub fn update_stats(
        &mut self,
        pr_number: u32,
        pr_url: String,
        additions: u32,
        deletions: u32,
        changed_files: u32,
        cx: &mut Context<Self>,
    ) {
        self.pr_number = pr_number;
        self.pr_url = pr_url;
        self.additions = additions;
        self.deletions = deletions;
        self.changed_files = changed_files;
        cx.notify();
    }

    fn set_mode(&mut self, mode: DiffMode, cx: &mut Context<Self>) {
        self.mode = mode;
        self.diff_state.update(cx, |state, cx| {
            state.set_mode(mode, cx);
        });
        cx.notify();
    }

    fn open_files_on_github(&mut self, cx: &mut Context<Self>) {
        let url = format!("{}/files", self.pr_url.trim_end_matches('/'));
        let weak = cx.entity().downgrade();
        let weak2 = weak.clone();
        open_link_with_callback(
            Arc::clone(&self.core),
            url,
            cx,
            move |req, cx| {
                diag::best_effort(
                    "pr diff unlisted link",
                    weak.update(cx, |this, cx| {
                        if let Some(cb) = &this.on_unlisted_link {
                            cb(req, cx);
                        }
                    }),
                );
            },
            move |err, cx| {
                diag::best_effort(
                    "pr diff link error",
                    weak2.update(cx, |this, cx| {
                        this.error = Some(err.into());
                        cx.notify();
                    }),
                );
            },
        );
    }
}

impl Render for PrDiffView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = OxideTokens::global(cx);
        let has_files = !self.diff_state.read(cx).files().is_empty();
        let is_split = self.mode == DiffMode::Split;

        let toolbar = h_flex()
            .w_full()
            .px_3()
            .py_2()
            .gap_2()
            .items_center()
            .justify_between()
            .border_b_1()
            .border_color(tokens.border)
            .bg(tokens.surface)
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .text_color(tokens.fg)
                            .child(format!("{} files changed", self.changed_files)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(tokens.success)
                            .child(format!("+{}", self.additions)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(tokens.error)
                            .child(format!("-{}", self.deletions)),
                    ),
            )
            .child(
                h_flex()
                    .gap_1()
                    .items_center()
                    .child(
                        Button::new("diff-mode-unified")
                            .xsmall()
                            .when(!is_split, |b| b.primary())
                            .when(is_split, |b| b.ghost())
                            .label("Unified")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.set_mode(DiffMode::Unified, cx);
                            })),
                    )
                    .child(
                        Button::new("diff-mode-split")
                            .xsmall()
                            .when(is_split, |b| b.primary())
                            .when(!is_split, |b| b.ghost())
                            .label("Split")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.set_mode(DiffMode::Split, cx);
                            })),
                    )
                    .child(
                        Button::new("diff-open-github")
                            .ghost()
                            .xsmall()
                            .icon(OxideIcon::ExternalLink.lucide())
                            .tooltip(format!("View #{} files on GitHub", self.pr_number))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.open_files_on_github(cx);
                            })),
                    ),
            );

        let mut root = v_flex().size_full().child(toolbar);

        if let Some(err) = &self.error {
            root = root.child(ErrorBanner::new("pr-diff-error", err.clone()).on_dismiss(
                cx.listener(|this, _, _, cx| {
                    this.error = None;
                    cx.notify();
                }),
            ));
        }

        if has_files {
            root = root.child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(Diff::new(&self.diff_state).h_full()),
            );
        } else {
            root = root.child(
                div().flex_1().min_h(px(200.0)).child(
                    EmptyState::new(format!("{} changed files", self.changed_files))
                        .icon(OxideIcon::Code)
                        .description(format!(
                            "+{} additions, -{} deletions in pull request #{}.",
                            self.additions, self.deletions, self.pr_number
                        ))
                        .action(
                            Button::new("diff-empty-open-gh")
                                .outline()
                                .small()
                                .icon(OxideIcon::ExternalLink.lucide())
                                .label("View diff on GitHub")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.open_files_on_github(cx);
                                })),
                        ),
                ),
            );
        }

        root
    }
}

trait ButtonFluentExt: Sized {
    fn when(self, cond: bool, f: impl FnOnce(Self) -> Self) -> Self {
        if cond { f(self) } else { self }
    }
}
impl ButtonFluentExt for Button {}
