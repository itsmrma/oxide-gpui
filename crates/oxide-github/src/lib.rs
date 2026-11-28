//! Native GPUI GitHub Issues and Pull Requests surfaces.

mod branch_picker;
mod diff_view;
mod issue_create;
mod issue_detail;
mod issue_templates;
mod issues;
mod markdown;
mod pr_checks;
mod pr_create;
mod pr_detail;
mod pr_timeline;
mod pull_requests;
mod reactions;
mod setup;
mod shared;

pub use issues::IssuesSurface;
pub use pull_requests::PullRequestPanel;
pub use setup::GithubSetup;

use oxide_theme::ExternalLinkRequest;

/// Events emitted by [`IssuesSurface`] and [`PullRequestPanel`] to the parent workbench.
#[derive(Debug, Clone)]
pub enum GithubSurfaceEvent {
    ExternalLink(ExternalLinkRequest),
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use oxide_core::{
        CheckState, IssueTemplateFile, MergeMethod, MergeState, PullRequest, PullRequestCheck,
        PullRequestDetail, PullRequestPhase, ReviewDecision,
    };

    use crate::issue_templates::{IssueTemplateKind, format_form_body, parse_issue_templates};
    use crate::pr_checks::{
        ReadinessSeverity, deduplicate_checks, evaluate_merge_readiness, has_pending_checks,
    };
    use crate::shared::{format_relative_time_at, parse_iso8601_utc_seconds};

    #[test]
    fn parses_yaml_form_markdown_and_config_templates() {
        let files = vec![
            IssueTemplateFile {
                name: "config.yml".into(),
                content: "blank_issues_enabled: false\ncontact_links:\n  - name: Docs\n    url: https://example.com\n    about: Read the docs\n".into(),
            },
            IssueTemplateFile {
                name: "bug_report.yml".into(),
                content: r#"
name: Bug Report
description: Report a bug
title: "[Bug]: "
labels: [bug, triage]
assignees:
  - octocat
body:
  - type: markdown
    attributes:
      value: |
        Thanks for reporting!
  - type: input
    id: version
    attributes:
      label: Version
      placeholder: "1.0.0"
    validations:
      required: true
  - type: textarea
    id: steps
    attributes:
      label: Steps to reproduce
  - type: dropdown
    id: os
    attributes:
      label: OS
      options:
        - macOS
        - Linux
        - Windows
"#.into(),
            },
            IssueTemplateFile {
                name: "feature.md".into(),
                content: "---\nname: Feature Request\nabout: Suggest an idea\ntitle: \"feat: \"\nlabels: enhancement\n---\n\nDescribe your feature.\n".into(),
            },
        ];

        let bundle = parse_issue_templates(&files);
        assert!(!bundle.config.blank_issues_enabled);
        assert_eq!(bundle.config.contact_links.len(), 1);
        assert_eq!(bundle.config.contact_links[0].name, "Docs");
        assert_eq!(bundle.templates.len(), 2);

        let bug = &bundle.templates[0];
        assert_eq!(bug.name, "Bug Report");
        assert_eq!(bug.labels, vec!["bug", "triage"]);
        assert_eq!(bug.assignees, vec!["octocat"]);
        match &bug.kind {
            IssueTemplateKind::Form { fields } => {
                assert_eq!(fields.len(), 4);
                assert_eq!(fields[1].id, "version");
                assert!(fields[1].required);
                let mut vals = HashMap::new();
                vals.insert("version".into(), "1.0.1".into());
                vals.insert("os".into(), "Linux".into());
                let body = format_form_body(fields, &vals);
                assert!(body.contains("### Version\n\n1.0.1"));
                assert!(body.contains("### Steps to reproduce\n\n_No response_"));
                assert!(body.contains("### OS\n\nLinux"));
            }
            IssueTemplateKind::Markdown { .. } => panic!("expected form template"),
        }

        let feat = &bundle.templates[1];
        assert_eq!(feat.name, "Feature Request");
        assert_eq!(feat.labels, vec!["enhancement"]);
        match &feat.kind {
            IssueTemplateKind::Markdown { body } => {
                assert_eq!(body.trim(), "Describe your feature.");
            }
            IssueTemplateKind::Form { .. } => panic!("expected markdown template"),
        }
    }

    #[test]
    fn deduplicates_checks_and_evaluates_merge_readiness() {
        let checks = vec![
            PullRequestCheck {
                name: "ci/build".into(),
                state: CheckState::Pending,
                url: None,
                required: true,
            },
            PullRequestCheck {
                name: "ci/lint".into(),
                state: CheckState::Success,
                url: Some("https://github.com/org/repo/actions/runs/1".into()),
                required: false,
            },
            PullRequestCheck {
                name: "ci/build".into(),
                state: CheckState::Success,
                url: Some("https://github.com/org/repo/actions/runs/2".into()),
                required: false,
            },
        ];

        let deduped = deduplicate_checks(&checks);
        assert_eq!(deduped.len(), 2);
        assert_eq!(deduped[0].name, "ci/build");
        assert_eq!(deduped[0].state, CheckState::Success);
        assert!(deduped[0].required);
        assert!(!has_pending_checks(&deduped));

        let detail = PullRequestDetail {
            pull_request: PullRequest {
                number: 42,
                title: "Test PR".into(),
                url: "https://github.com/org/repo/pull/42".into(),
                draft: false,
                base: "main".into(),
                head: "feat/test".into(),
                cross_repository: false,
                author: "alice".into(),
                created_at: "2026-01-01T00:00:00Z".into(),
            },
            phase: PullRequestPhase::Open,
            body: String::new(),
            head_sha: "abc123".into(),
            checks: deduped,
            merge_state: MergeState::Clean,
            review_decision: Some(ReviewDecision::Approved),
            reviewers: Vec::new(),
            assignees: Vec::new(),
            labels: Vec::new(),
            additions: 10,
            deletions: 2,
            viewer: "alice".into(),
            merge_methods: vec![MergeMethod::Squash],
            default_merge_method: Some(MergeMethod::Squash),
            delete_branch_on_merge: true,
            changed_files: 1,
            node_id: "PR_1".into(),
            participants: Vec::new(),
            timeline: Vec::new(),
            timeline_truncated: false,
            reactions: Vec::new(),
            signed_images: Vec::new(),
        };

        let report = evaluate_merge_readiness(&detail);
        assert!(report.can_merge_now);
        assert!(!report.can_auto_merge);
        assert!(
            report
                .items
                .iter()
                .all(|item| item.severity == ReadinessSeverity::Pass)
        );

        let mut behind = detail;
        behind.merge_state = MergeState::Behind;
        let behind_report = evaluate_merge_readiness(&behind);
        assert!(!behind_report.can_merge_now);
        assert!(behind_report.can_auto_merge);
    }

    #[test]
    fn formats_relative_time_accurately() {
        let base = parse_iso8601_utc_seconds("2026-03-15T12:00:00Z").expect("valid timestamp");
        assert_eq!(
            format_relative_time_at("2026-03-15T11:59:30Z", base),
            "just now"
        );
        assert_eq!(
            format_relative_time_at("2026-03-15T11:55:00Z", base),
            "5m ago"
        );
        assert_eq!(
            format_relative_time_at("2026-03-15T09:00:00Z", base),
            "3h ago"
        );
        assert_eq!(
            format_relative_time_at("2026-03-13T12:00:00Z", base),
            "2d ago"
        );
        assert_eq!(
            format_relative_time_at("2026-01-10T12:00:00Z", base),
            "2mo ago"
        );
        assert_eq!(
            format_relative_time_at("2024-03-15T12:00:00Z", base),
            "2y ago"
        );
    }
}
