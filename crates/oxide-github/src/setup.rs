use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::{
    App, ClickEvent, IntoElement, ParentElement as _, RenderOnce, SharedString, Styled as _,
    Window, div, px,
};
use oxide_core::{GithubAvailability, IssuesState};
use oxide_theme::{EmptyState, OxideIcon, OxideTokens};

use crate::shared::NonGitReason;

type ActionHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// Reusable recovery view shown when the GitHub CLI (`gh`) is missing or logged out.
#[derive(IntoElement)]
pub struct GithubSetup {
    availability: GithubAvailability,
    guidance: Option<SharedString>,
    on_retry: Option<ActionHandler>,
    on_install_link: Option<ActionHandler>,
}

impl GithubSetup {
    pub fn new(state: &IssuesState) -> Self {
        Self {
            availability: state.availability,
            guidance: state.guidance.clone().map(SharedString::from),
            on_retry: None,
            on_install_link: None,
        }
    }

    pub fn from_availability(availability: GithubAvailability, guidance: Option<String>) -> Self {
        Self {
            availability,
            guidance: guidance.map(SharedString::from),
            on_retry: None,
            on_install_link: None,
        }
    }

    pub fn on_retry(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_retry = Some(Rc::new(handler));
        self
    }

    pub fn on_install_link(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_install_link = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for GithubSetup {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = OxideTokens::global(cx);
        let (title, default_desc, command_hint) = match self.availability {
            GithubAvailability::Missing => (
                "Install GitHub CLI",
                "Oxide uses the GitHub CLI (gh) for Issues and Pull Requests.",
                "brew install gh && gh auth login",
            ),
            GithubAvailability::LoggedOut => (
                "Sign in to GitHub CLI",
                "Authenticate your GitHub CLI session in a terminal, then check again.",
                "gh auth login",
            ),
            GithubAvailability::Ready => (
                "GitHub CLI Ready",
                "GitHub CLI is configured and ready.",
                "",
            ),
        };

        let description = self
            .guidance
            .unwrap_or_else(|| SharedString::from(default_desc));

        let mut actions = h_flex().gap_2().items_center().justify_center();
        if let Some(on_install) = self.on_install_link
            && self.availability == GithubAvailability::Missing
        {
            actions = actions.child(
                Button::new("gh-install-link")
                    .outline()
                    .small()
                    .icon(OxideIcon::ExternalLink.lucide())
                    .label("cli.github.com")
                    .on_click(move |ev, window, cx| on_install(ev, window, cx)),
            );
        }
        if let Some(on_retry) = self.on_retry {
            actions = actions.child(
                Button::new("gh-setup-retry")
                    .primary()
                    .small()
                    .icon(OxideIcon::Refresh.lucide())
                    .label("Check again")
                    .on_click(move |ev, window, cx| on_retry(ev, window, cx)),
            );
        }

        let mut body = v_flex().items_center().gap_2().child(
            div()
                .text_xs()
                .text_color(tokens.fg_muted)
                .max_w(px(340.0))
                .text_center()
                .child(description),
        );

        if !command_hint.is_empty() {
            body = body.child(
                div()
                    .px_2p5()
                    .py_1()
                    .rounded(px(6.0))
                    .bg(tokens.surface)
                    .border_1()
                    .border_color(tokens.border)
                    .font_family(tokens.appearance.code.family.clone())
                    .text_xs()
                    .text_color(tokens.fg)
                    .child(command_hint),
            );
        }

        body = body.child(div().pt_1().child(actions));

        EmptyState::new(title).icon(OxideIcon::Lock).action(body)
    }
}

/// Empty state for folders that are not a Git repository or have no GitHub remote.
#[derive(IntoElement)]
pub struct NonGitEmptyState {
    reason: NonGitReason,
    detail: Option<SharedString>,
    on_retry: Option<ActionHandler>,
}

impl NonGitEmptyState {
    pub fn new(reason: NonGitReason) -> Self {
        Self {
            reason,
            detail: None,
            on_retry: None,
        }
    }

    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub fn on_retry(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_retry = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for NonGitEmptyState {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (title, default_desc, icon) = match self.reason {
            NonGitReason::NotGit => (
                "Not a Git repository",
                "Initialize a Git repository with a GitHub remote to browse Issues and Pull Requests.",
                OxideIcon::Folder,
            ),
            NonGitReason::NoRemote => (
                "No GitHub remote",
                "Add a GitHub remote (e.g. origin) to connect this repository to GitHub.",
                OxideIcon::GitBranch,
            ),
        };

        let mut empty = EmptyState::new(title).icon(icon).description(
            self.detail
                .unwrap_or_else(|| SharedString::from(default_desc)),
        );

        if let Some(on_retry) = self.on_retry {
            empty = empty.action(
                Button::new("non-git-retry")
                    .outline()
                    .small()
                    .icon(OxideIcon::Refresh.lucide())
                    .label("Retry")
                    .on_click(move |ev, window, cx| on_retry(ev, window, cx)),
            );
        }

        empty
    }
}
