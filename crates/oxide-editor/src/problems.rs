use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::highlighter::DiagnosticSeverity;
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use oxide_theme::{OxideIcon, OxideTokens};
use std::path::Path;
use std::rc::Rc;

/// A single diagnostic entry displayed in the collapsible Problems drawer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProblemEntry {
    pub path: String,
    pub line: u32,
    pub column: u32,
    pub severity: DiagnosticSeverity,
    pub message: SharedString,
    pub source: Option<SharedString>,
}

/// Counts of diagnostics by severity.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ProblemCounts {
    pub errors: usize,
    pub warnings: usize,
}

impl ProblemCounts {
    pub fn from_entries(entries: &[ProblemEntry]) -> Self {
        let mut counts = Self::default();
        for entry in entries {
            match entry.severity {
                DiagnosticSeverity::Error => counts.errors += 1,
                DiagnosticSeverity::Warning => counts.warnings += 1,
                DiagnosticSeverity::Info | DiagnosticSeverity::Hint => {}
            }
        }
        counts
    }
}

/// Callback invoked when a diagnostic row is clicked.
pub type OnProblemSelect = Rc<dyn Fn(&ProblemEntry, &mut Window, &mut App)>;

/// Callback invoked to close the Problems drawer.
pub type OnProblemsClose = Rc<dyn Fn(&mut Window, &mut App)>;

/// Renders the collapsible Problems drawer above the status bar.
pub fn render_problems_drawer(
    entries: &[ProblemEntry],
    on_select: &OnProblemSelect,
    on_close: OnProblemsClose,
    cx: &App,
) -> impl IntoElement {
    let tokens = OxideTokens::global(cx);
    let counts = ProblemCounts::from_entries(entries);

    v_flex()
        .w_full()
        .h(px(180.0))
        .bg(tokens.surface)
        .border_t_1()
        .border_color(tokens.border)
        .child(
            h_flex()
                .w_full()
                .h(px(28.0))
                .px_3()
                .items_center()
                .justify_between()
                .border_b_1()
                .border_color(tokens.border)
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                .text_color(tokens.fg)
                                .child("Problems"),
                        )
                        .child(div().text_xs().text_color(tokens.fg_muted).child(format!(
                            "{} errors, {} warnings",
                            counts.errors, counts.warnings
                        ))),
                )
                .child(
                    Button::new("problems-close")
                        .ghost()
                        .xsmall()
                        .icon(OxideIcon::Close.lucide())
                        .on_click(move |_, window, cx| on_close(window, cx)),
                ),
        )
        .child(
            v_flex()
                .id("problems-scroll-list")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p_1()
                .when(entries.is_empty(), |this| {
                    this.child(
                        div()
                            .px_3()
                            .py_4()
                            .text_xs()
                            .text_color(tokens.fg_muted)
                            .child("No problems detected in open files."),
                    )
                })
                .children(entries.iter().enumerate().map(|(ix, entry)| {
                    let entry_clone = entry.clone();
                    let on_select = Rc::clone(on_select);
                    let (icon, icon_color) = match entry.severity {
                        DiagnosticSeverity::Error => (OxideIcon::CircleX, tokens.error),
                        DiagnosticSeverity::Warning => (OxideIcon::Warning, tokens.warning),
                        DiagnosticSeverity::Info | DiagnosticSeverity::Hint => {
                            (OxideIcon::Info, tokens.accent_text)
                        }
                    };
                    let file_name = Path::new(&entry.path)
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or(&entry.path)
                        .to_string();
                    let row_id = ElementId::Name(
                        format!(
                            "problem-{ix}-{}:{}:{}",
                            entry.path, entry.line, entry.column
                        )
                        .into(),
                    );
                    h_flex()
                        .id(row_id)
                        .w_full()
                        .px_2()
                        .py_1()
                        .gap_2()
                        .items_center()
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .hover(|s| s.bg(tokens.elevated))
                        .on_click(move |_, window, cx| {
                            on_select(&entry_clone, window, cx);
                        })
                        .child(icon.icon().xsmall().text_color(icon_color))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_xs()
                                .text_color(tokens.fg)
                                .truncate()
                                .child(entry.message.clone()),
                        )
                        .when_some(entry.source.clone(), |this, source| {
                            this.child(div().text_xs().text_color(tokens.fg_faint).child(source))
                        })
                        .child(
                            div()
                                .text_xs()
                                .text_color(tokens.fg_muted)
                                .whitespace_nowrap()
                                .child(format!(
                                    "{file_name}:{}:{}",
                                    entry.line + 1,
                                    entry.column + 1
                                )),
                        )
                })),
        )
}

use gpui_kit::prelude::FluentBuilder as _;
