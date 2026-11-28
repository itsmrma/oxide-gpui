use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Colorize as _, Sizable as _, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, ClickEvent, Hsla, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use oxide_core::{Core, Error, LinkedIssue, PullRequestLabel};
use oxide_theme::{AvatarBadge, ExternalLinkRequest, OxideIcon, OxideTokens};

/// Classification of local Git repository / remote issues for empty-state recovery.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NonGitReason {
    NotGit,
    NoRemote,
}

/// Inspects an `oxide_core::Error` message to see if it indicates a non-git folder or missing remote.
pub fn classify_git_error(message: &str) -> Option<NonGitReason> {
    let lower = message.to_ascii_lowercase();
    if lower.contains("not a git repository") || lower.contains("not a git repo") {
        Some(NonGitReason::NotGit)
    } else if lower.contains("no remote")
        || lower.contains("no github remote")
        || lower.contains("could not determine base repo")
        || lower.contains("no git remotes")
        || lower.contains("none of the git remotes")
    {
        Some(NonGitReason::NoRemote)
    } else {
        None
    }
}

/// Formats an ISO-8601 UTC timestamp (e.g. `"2026-03-15T10:30:00Z"`) as a compact relative time.
pub fn format_relative_time(iso: &str) -> String {
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    format_relative_time_at(iso, now_secs)
}

/// Pure relative-time formatter with an injected current Unix timestamp (seconds) for deterministic tests.
pub fn format_relative_time_at(iso: &str, now_secs: i64) -> String {
    let Some(ts) = parse_iso8601_utc_seconds(iso) else {
        return iso.split('T').next().unwrap_or(iso).to_string();
    };
    let diff = now_secs.saturating_sub(ts);
    if diff < 60 {
        "just now".to_string()
    } else if diff < 3600 {
        format!("{}m ago", diff / 60)
    } else if diff < 86_400 {
        format!("{}h ago", diff / 3600)
    } else if diff < 30 * 86_400 {
        format!("{}d ago", diff / 86_400)
    } else if diff < 365 * 86_400 {
        format!("{}mo ago", diff / (30 * 86_400))
    } else {
        format!("{}y ago", diff / (365 * 86_400))
    }
}

/// Parses `"YYYY-MM-DDTHH:MM:SSZ"` (or with fractional seconds / offset) into Unix epoch seconds.
pub fn parse_iso8601_utc_seconds(iso: &str) -> Option<i64> {
    let trimmed = iso.trim();
    let (date_part, rest) = trimmed.split_once('T')?;
    let mut date_iter = date_part.split('-');
    let year: i64 = date_iter.next()?.parse().ok()?;
    let month: i64 = date_iter.next()?.parse().ok()?;
    let day: i64 = date_iter.next()?.parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }

    let time_part = rest.trim_end_matches('Z').split(['.', '+', '-']).next()?;
    let mut time_iter = time_part.split(':');
    let hour: i64 = time_iter.next()?.parse().ok()?;
    let min: i64 = time_iter.next()?.parse().ok()?;
    let sec: i64 = time_iter.next().unwrap_or("0").parse().ok()?;
    if !(0..=23).contains(&hour) || !(0..=59).contains(&min) || !(0..=60).contains(&sec) {
        return None;
    }

    let days = days_from_civil(year, month, day);
    Some(days * 86_400 + hour * 3600 + min * 60 + sec)
}

/// Howard Hinnant's civil-from-epoch-days algorithm (UTC).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = year - if month <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m = month + if month > 2 { -3 } else { 9 };
    let doy = (153 * m + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Parses a GitHub 6-digit hex label color (without `#`) into an `Hsla`, falling back to theme muted fg.
pub fn label_color(hex_without_hash: &str, cx: &App) -> Hsla {
    let trimmed = hex_without_hash.trim().trim_start_matches('#');
    if (trimmed.len() == 6 || trimmed.len() == 8)
        && let Ok(parsed) = Hsla::parse_hex(&format!("#{trimmed}"))
    {
        return parsed;
    }
    OxideTokens::global(cx).fg_muted
}

/// Renders a GitHub label chip with subtle tinted background and border.
pub fn render_label_chip(label: &PullRequestLabel, cx: &App) -> AnyElement {
    let color = label_color(&label.color, cx);
    div()
        .px_1p5()
        .py(px(1.0))
        .rounded_full()
        .border_1()
        .border_color(color.opacity(0.45))
        .bg(color.opacity(0.16))
        .text_color(color)
        .text_xs()
        .font_weight(gpui_kit::FontWeight::MEDIUM)
        .whitespace_nowrap()
        .child(SharedString::from(label.name.clone()))
        .into_any_element()
}

/// Renders a compact section header with title and optional right-hand accessory.
pub fn render_section_header(
    title: impl Into<SharedString>,
    right: Option<AnyElement>,
    cx: &App,
) -> AnyElement {
    let tokens = OxideTokens::global(cx);
    h_flex()
        .w_full()
        .items_center()
        .justify_between()
        .gap_2()
        .child(
            div()
                .text_xs()
                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                .text_color(tokens.fg_muted)
                .child(title.into()),
        )
        .when_some(right, |row, el| row.child(el))
        .into_any_element()
}

/// Renders an issue state icon (`OPEN`, `CLOSED` + `COMPLETED`/`NOT_PLANNED`).
pub fn render_issue_state_icon(state: &str, state_reason: &str, cx: &App) -> AnyElement {
    let tokens = OxideTokens::global(cx);
    if state.eq_ignore_ascii_case("OPEN") {
        OxideIcon::Issues
            .icon()
            .small()
            .text_color(tokens.success)
            .into_any_element()
    } else if state_reason.eq_ignore_ascii_case("NOT_PLANNED") {
        OxideIcon::CircleX
            .icon()
            .small()
            .text_color(tokens.fg_muted)
            .into_any_element()
    } else {
        OxideIcon::CircleCheck
            .icon()
            .small()
            .text_color(tokens.hint)
            .into_any_element()
    }
}

/// Renders a clickable row for a [`LinkedIssue`] (parent, sub-issue, or blocker).
pub fn render_linked_issue_row(
    id: impl Into<gpui_kit::ElementId>,
    issue: &LinkedIssue,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let tokens = OxideTokens::global(cx);
    let mut row = h_flex()
        .id(id.into())
        .w_full()
        .px_2p5()
        .py_1p5()
        .gap_2()
        .items_center()
        .rounded(px(6.0))
        .border_1()
        .border_color(tokens.border)
        .bg(tokens.surface)
        .hover(|s| s.bg(tokens.elevated).border_color(tokens.border_focused))
        .cursor_pointer()
        .on_click(on_click)
        .child(render_issue_state_icon(
            &issue.state,
            &issue.state_reason,
            cx,
        ))
        .child(
            div()
                .text_xs()
                .text_color(tokens.fg_muted)
                .whitespace_nowrap()
                .child(format!("#{}", issue.number)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_xs()
                .text_color(tokens.fg)
                .truncate()
                .child(SharedString::from(issue.title.clone())),
        );

    if issue.blocked_by_count > 0 {
        row = row.child(
            div()
                .px_1p5()
                .py(px(1.0))
                .rounded_full()
                .bg(tokens.warning.opacity(0.14))
                .text_color(tokens.warning)
                .text_xs()
                .whitespace_nowrap()
                .child(format!("Blocked ({})", issue.blocked_by_count)),
        );
    }

    if !issue.assignees.is_empty() {
        let mut avatars = h_flex().gap_1().items_center();
        for login in issue.assignees.iter().take(3) {
            avatars = avatars.child(AvatarBadge::new(login.clone()).size_px(18.0));
        }
        row = row.child(avatars);
    }

    if issue.cross_repository {
        row = row.child(
            OxideIcon::ExternalLink
                .icon()
                .xsmall()
                .text_color(tokens.fg_faint),
        );
    }

    row.into_any_element()
}

/// Renders a small "Open on GitHub" ghost button.
pub fn render_open_on_github_button(
    id: impl Into<gpui_kit::ElementId>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Button {
    Button::new(id.into())
        .ghost()
        .xsmall()
        .icon(OxideIcon::ExternalLink.lucide())
        .tooltip("Open on GitHub")
        .on_click(on_click)
}

/// Opens a URL via `core.open_link` in a background task, invoking `on_unlisted` if the host
/// requires confirmation (`Error::UnlistedLinkHost`) or `on_error` for other failures.
pub fn open_link_with_callback(
    core: Arc<Core>,
    url: String,
    cx: &mut App,
    on_unlisted: impl FnOnce(ExternalLinkRequest, &mut App) + 'static,
    on_error: impl FnOnce(String, &mut App) + 'static,
) {
    let executor = cx.background_executor().clone();
    cx.spawn(async move |cx| {
        let url_clone = url.clone();
        let result = executor
            .spawn(async move { core.open_link(&url_clone) })
            .await;
        if let Err(err) = result {
            cx.update(|cx| match err {
                Error::UnlistedLinkHost { host } => {
                    on_unlisted(
                        ExternalLinkRequest {
                            url: url.into(),
                            host: host.into(),
                        },
                        cx,
                    );
                }
                other => on_error(other.to_string(), cx),
            });
        }
    })
    .detach();
}

/// Renders a small card showing an error message with optional retry action.
pub fn render_rich_error_card(
    title: impl Into<SharedString>,
    message: impl Into<SharedString>,
    cx: &App,
) -> AnyElement {
    let tokens = OxideTokens::global(cx);
    v_flex()
        .w_full()
        .p_3()
        .gap_1()
        .rounded(px(8.0))
        .border_1()
        .border_color(tokens.error.opacity(0.4))
        .bg(tokens.error.opacity(0.1))
        .child(
            h_flex()
                .gap_1p5()
                .items_center()
                .child(
                    OxideIcon::CircleAlert
                        .icon()
                        .small()
                        .text_color(tokens.error),
                )
                .child(
                    div()
                        .text_xs()
                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                        .text_color(tokens.error)
                        .child(title.into()),
                ),
        )
        .child(div().text_xs().text_color(tokens.fg).child(message.into()))
        .into_any_element()
}

/// Helper to build a user-friendly `FluentBuilder`-like conditional wrapper without extra imports.
trait WhenExt: Sized {
    fn when_some<T>(self, opt: Option<T>, f: impl FnOnce(Self, T) -> Self) -> Self {
        match opt {
            Some(val) => f(self, val),
            None => self,
        }
    }
}

impl<T> WhenExt for T {}
