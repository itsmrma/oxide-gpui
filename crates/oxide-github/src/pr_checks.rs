use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, ClickEvent, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use oxide_core::{
    CheckState, MergeState, PullRequestCheck, PullRequestDetail, PullRequestPhase, ReviewDecision,
};
use oxide_theme::{OxideIcon, OxideTokens, PillVariant, StatusPill};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadinessSeverity {
    Pass,
    Pending,
    Warn,
    Fail,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadinessItem {
    pub label: String,
    pub detail: String,
    pub severity: ReadinessSeverity,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeReadinessReport {
    pub can_merge_now: bool,
    pub can_auto_merge: bool,
    pub items: Vec<ReadinessItem>,
}

/// Deduplicates checks by name, keeping the latest check per name (or preferring
/// `required == true` if duplicated).
pub fn deduplicate_checks(checks: &[PullRequestCheck]) -> Vec<PullRequestCheck> {
    let mut index_by_name: HashMap<String, usize> = HashMap::new();
    let mut out: Vec<PullRequestCheck> = Vec::new();
    for check in checks {
        if let Some(&idx) = index_by_name.get(&check.name) {
            let mut merged = check.clone();
            if out[idx].required {
                merged.required = true;
            }
            out[idx] = merged;
        } else {
            index_by_name.insert(check.name.clone(), out.len());
            out.push(check.clone());
        }
    }
    out
}

/// Returns `true` when any deduplicated check is still pending.
pub fn has_pending_checks(checks: &[PullRequestCheck]) -> bool {
    deduplicate_checks(checks)
        .iter()
        .any(|c| c.state == CheckState::Pending)
}

/// Evaluates merge readiness for a pull request into a structured checklist.
pub fn evaluate_merge_readiness(detail: &PullRequestDetail) -> MergeReadinessReport {
    let mut items = Vec::new();

    if detail.phase == PullRequestPhase::Draft {
        items.push(ReadinessItem {
            label: "Draft pull request".to_string(),
            detail: "Mark ready for review before merging.".to_string(),
            severity: ReadinessSeverity::Warn,
        });
    }

    match detail.review_decision {
        Some(ReviewDecision::Approved) => items.push(ReadinessItem {
            label: "Reviews".to_string(),
            detail: "Changes approved".to_string(),
            severity: ReadinessSeverity::Pass,
        }),
        Some(ReviewDecision::ChangesRequested) => items.push(ReadinessItem {
            label: "Reviews".to_string(),
            detail: "Changes requested".to_string(),
            severity: ReadinessSeverity::Fail,
        }),
        Some(ReviewDecision::ReviewRequired) => items.push(ReadinessItem {
            label: "Reviews".to_string(),
            detail: "Review required".to_string(),
            severity: ReadinessSeverity::Warn,
        }),
        None => {}
    }

    let checks = deduplicate_checks(&detail.checks);
    if !checks.is_empty() {
        let has_required = checks.iter().any(|c| c.required);
        let relevant: Vec<&PullRequestCheck> = checks
            .iter()
            .filter(|c| !has_required || c.required)
            .collect();
        let failed = relevant
            .iter()
            .filter(|c| c.state == CheckState::Failure)
            .count();
        let pending = relevant
            .iter()
            .filter(|c| c.state == CheckState::Pending)
            .count();
        if failed > 0 {
            items.push(ReadinessItem {
                label: "Checks".to_string(),
                detail: format!("{failed} failing"),
                severity: ReadinessSeverity::Fail,
            });
        } else if pending > 0 {
            items.push(ReadinessItem {
                label: "Checks".to_string(),
                detail: format!("{pending} in progress"),
                severity: ReadinessSeverity::Pending,
            });
        } else {
            items.push(ReadinessItem {
                label: "Checks".to_string(),
                detail: "All checks passed".to_string(),
                severity: ReadinessSeverity::Pass,
            });
        }
    }

    let (merge_detail, merge_sev) = match detail.merge_state {
        MergeState::Clean => (
            "No conflicts with base branch".to_string(),
            ReadinessSeverity::Pass,
        ),
        MergeState::Conflicting => (
            "Merge conflicts must be resolved".to_string(),
            ReadinessSeverity::Fail,
        ),
        MergeState::Behind => (
            "Branch is behind base branch".to_string(),
            ReadinessSeverity::Warn,
        ),
        MergeState::Blocked => (
            "Merging is blocked by branch protection".to_string(),
            ReadinessSeverity::Warn,
        ),
        MergeState::Unstable => (
            "Optional checks are failing".to_string(),
            ReadinessSeverity::Warn,
        ),
        MergeState::Unknown => (
            "Mergeability is being calculated".to_string(),
            ReadinessSeverity::Pending,
        ),
    };
    items.push(ReadinessItem {
        label: "Mergeable".to_string(),
        detail: merge_detail,
        severity: merge_sev,
    });

    let is_open_ready = detail.phase == PullRequestPhase::Open;
    let can_merge_now =
        is_open_ready && matches!(detail.merge_state, MergeState::Clean | MergeState::Unstable);
    let can_auto_merge = is_open_ready
        && !can_merge_now
        && detail.merge_state != MergeState::Conflicting
        && detail.review_decision != Some(ReviewDecision::ChangesRequested);

    MergeReadinessReport {
        can_merge_now,
        can_auto_merge,
        items,
    }
}

/// Renders the `MergeStatus` checklist card, including `"Update branch"` when `MergeState::Behind`.
pub fn render_merge_status_card(
    detail: &PullRequestDetail,
    updating_branch: bool,
    on_update_branch: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let tokens = OxideTokens::global(cx);
    let report = evaluate_merge_readiness(detail);
    let mut card = v_flex()
        .w_full()
        .p_3()
        .gap_2()
        .rounded(px(8.0))
        .border_1()
        .border_color(tokens.border)
        .bg(tokens.surface);

    card = card.child(
        h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_xs()
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .text_color(tokens.fg)
                    .child("Merge status"),
            )
            .when(detail.merge_state == MergeState::Behind, |row| {
                row.child(
                    Button::new("pr-update-branch")
                        .outline()
                        .xsmall()
                        .label("Update branch")
                        .loading(updating_branch)
                        .on_click(on_update_branch),
                )
            }),
    );

    for item in report.items {
        let (icon, color) = match item.severity {
            ReadinessSeverity::Pass => (OxideIcon::CircleCheck, tokens.success),
            ReadinessSeverity::Pending => (OxideIcon::Refresh, tokens.warning),
            ReadinessSeverity::Warn => (OxideIcon::Warning, tokens.warning),
            ReadinessSeverity::Fail => (OxideIcon::CircleX, tokens.error),
        };
        card = card.child(
            h_flex()
                .gap_2()
                .items_center()
                .child(icon.icon().small().text_color(color))
                .child(
                    div()
                        .text_xs()
                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                        .text_color(tokens.fg)
                        .child(item.label),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(tokens.fg_muted)
                        .child(item.detail),
                ),
        );
    }

    card.into_any_element()
}

pub type OpenCheckHandler = Rc<dyn Fn(String, &mut Window, &mut App) + 'static>;

/// Renders the proportional checks bar and expandable check details list.
pub fn render_checks_card(
    checks_raw: &[PullRequestCheck],
    expanded: bool,
    on_toggle_expand: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_open_check: &OpenCheckHandler,
    cx: &App,
) -> AnyElement {
    let tokens = OxideTokens::global(cx);
    let checks = deduplicate_checks(checks_raw);
    if checks.is_empty() {
        return div().into_any_element();
    }

    let mut pass = 0usize;
    let mut fail = 0usize;
    let mut pending = 0usize;
    let mut neutral = 0usize;
    for c in &checks {
        match c.state {
            CheckState::Success => pass += 1,
            CheckState::Failure => fail += 1,
            CheckState::Pending => pending += 1,
            CheckState::Neutral | CheckState::Skipped => neutral += 1,
        }
    }
    let total = checks.len().max(1) as f32;

    let mut bar = h_flex()
        .w_full()
        .h(px(6.0))
        .rounded_full()
        .overflow_hidden()
        .bg(tokens.element);

    if pass > 0 {
        bar = bar.child(
            div()
                .h_full()
                .flex_grow_1()
                .w(px((pass as f32 / total) * 100.0))
                .bg(tokens.success),
        );
    }
    if pending > 0 {
        bar = bar.child(
            div()
                .h_full()
                .flex_grow_1()
                .w(px((pending as f32 / total) * 100.0))
                .bg(tokens.warning),
        );
    }
    if fail > 0 {
        bar = bar.child(
            div()
                .h_full()
                .flex_grow_1()
                .w(px((fail as f32 / total) * 100.0))
                .bg(tokens.error),
        );
    }
    if neutral > 0 {
        bar = bar.child(
            div()
                .h_full()
                .flex_grow_1()
                .w(px((neutral as f32 / total) * 100.0))
                .bg(tokens.fg_faint),
        );
    }

    let summary = format!(
        "{} checks ({} passed, {} pending, {} failed)",
        checks.len(),
        pass,
        pending,
        fail
    );

    let mut card = v_flex()
        .w_full()
        .p_3()
        .gap_2()
        .rounded(px(8.0))
        .border_1()
        .border_color(tokens.border)
        .bg(tokens.surface)
        .child(
            h_flex()
                .id("pr-checks-header")
                .w_full()
                .items_center()
                .justify_between()
                .cursor_pointer()
                .on_click(on_toggle_expand)
                .child(
                    h_flex()
                        .gap_1p5()
                        .items_center()
                        .child(
                            if expanded {
                                OxideIcon::ChevronDown
                            } else {
                                OxideIcon::ChevronRight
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
                                .child(summary),
                        ),
                )
                .when(pending > 0, |row| {
                    row.child(StatusPill::new("Polling 6s").variant(PillVariant::Warning))
                }),
        )
        .child(bar);

    if expanded {
        let mut list = v_flex().gap_1().pt_1();
        for (idx, check) in checks.iter().enumerate() {
            let (icon, color) = match check.state {
                CheckState::Success => (OxideIcon::CircleCheck, tokens.success),
                CheckState::Failure => (OxideIcon::CircleX, tokens.error),
                CheckState::Pending => (OxideIcon::Refresh, tokens.warning),
                CheckState::Neutral | CheckState::Skipped => (OxideIcon::Info, tokens.fg_faint),
            };
            let mut row = h_flex()
                .w_full()
                .px_2()
                .py_1()
                .gap_2()
                .items_center()
                .rounded(px(6.0))
                .hover(|s| s.bg(tokens.elevated))
                .child(icon.icon().xsmall().text_color(color))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_xs()
                        .text_color(tokens.fg)
                        .truncate()
                        .child(SharedString::from(check.name.clone())),
                );

            if check.required {
                row = row.child(StatusPill::new("Required").variant(PillVariant::Neutral));
            }
            if let Some(url) = &check.url {
                let url_owned = url.clone();
                let open_cb = on_open_check.clone();
                row = row.child(
                    Button::new(SharedString::from(format!("check-link-{idx}")))
                        .ghost()
                        .xsmall()
                        .icon(OxideIcon::ExternalLink.lucide())
                        .tooltip("View check details")
                        .on_click(move |_, window, cx| {
                            open_cb(url_owned.clone(), window, cx);
                        }),
                );
            }
            list = list.child(row);
        }
        card = card.child(list);
    }

    card.into_any_element()
}

trait FluentWhenExt: Sized {
    fn when(self, cond: bool, f: impl FnOnce(Self) -> Self) -> Self {
        if cond { f(self) } else { self }
    }
}
impl<T> FluentWhenExt for T {}
