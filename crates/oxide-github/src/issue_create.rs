use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::{Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::{
    Anchor, App, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
    div, px,
};
use oxide_core::{Core, IssueSummary, PullRequestCandidates};
use oxide_theme::{
    ErrorBanner, ExternalLinkRequest, LoadingSkeleton, OxideIcon, OxideTokens, SkeletonKind,
};

use crate::issue_templates::{
    IssueFormField, IssueFormFieldKind, IssueTemplateChooser, IssueTemplateKind,
    ParsedIssueTemplate, ParsedTemplatesBundle, format_form_body, parse_issue_templates,
};
use crate::markdown::{MarkdownEditor, MarkdownView};
use crate::shared::open_link_with_callback;

type CreatedHandler = Rc<dyn Fn(IssueSummary, &mut Window, &mut App) + 'static>;
type CancelHandler = Rc<dyn Fn(&mut Window, &mut App) + 'static>;
type UnlistedHandler = Rc<dyn Fn(ExternalLinkRequest, &mut App) + 'static>;

enum FormFieldControl {
    SingleLine(Entity<InputState>),
    MultiLine(Entity<TextareaState>),
    Dropdown {
        options: Vec<String>,
        selected: String,
    },
    Checkboxes {
        options: Vec<String>,
        checked: HashSet<usize>,
    },
}

/// Issue creation flow supporting `.github/ISSUE_TEMPLATE` chooser, YAML forms,
/// Markdown templates, and blank issues.
pub struct IssueCreate {
    core: Arc<Core>,
    project_id: u32,
    loading: bool,
    submitting: bool,
    error: Option<SharedString>,
    bundle: ParsedTemplatesBundle,
    candidates: Option<PullRequestCandidates>,
    show_chooser: bool,
    selected_template: Option<ParsedIssueTemplate>,
    title_input: Entity<InputState>,
    body_editor: Entity<MarkdownEditor>,
    form_controls: HashMap<String, FormFieldControl>,
    selected_assignees: HashSet<String>,
    selected_labels: HashSet<String>,
    on_created: Option<CreatedHandler>,
    on_cancel: Option<CancelHandler>,
    on_unlisted_link: Option<UnlistedHandler>,
}

impl IssueCreate {
    pub fn new(
        core: Arc<Core>,
        project_id: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let title_input = cx.new(|cx| InputState::new(window, cx).placeholder("Issue title"));
        let body_editor = cx.new(|cx| {
            MarkdownEditor::new(
                Arc::clone(&core),
                project_id,
                "Describe the issue...",
                "Create issue",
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
            bundle: ParsedTemplatesBundle::default(),
            candidates: None,
            show_chooser: false,
            selected_template: None,
            title_input,
            body_editor,
            form_controls: HashMap::new(),
            selected_assignees: HashSet::new(),
            selected_labels: HashSet::new(),
            on_created: None,
            on_cancel: None,
            on_unlisted_link: None,
        };
        view.load(cx);
        view
    }

    pub fn set_on_created(
        &mut self,
        handler: impl Fn(IssueSummary, &mut Window, &mut App) + 'static,
    ) {
        self.on_created = Some(Rc::new(handler));
    }

    pub fn set_on_cancel(&mut self, handler: impl Fn(&mut Window, &mut App) + 'static) {
        self.on_cancel = Some(Rc::new(handler));
    }

    pub fn set_on_unlisted_link(
        &mut self,
        handler: impl Fn(ExternalLinkRequest, &mut App) + 'static,
    ) {
        self.on_unlisted_link = Some(Rc::new(handler));
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        self.loading = true;
        self.error = None;
        cx.notify();

        let core = Arc::clone(&self.core);
        let project_id = self.project_id;
        let weak = cx.entity().downgrade();
        let executor = cx.background_executor().clone();
        cx.spawn(async move |_, cx| {
            let (tpl_res, cand_res) = executor
                .spawn(async move {
                    let tpls = core.issue_templates(project_id);
                    let cands = core.pull_request_candidates(project_id).ok();
                    (tpls, cands)
                })
                .await;
            oxide_core::diag::best_effort(
                "github ui update",
                weak.update(cx, |this, cx| {
                    this.loading = false;
                    if let Some(cand) = cand_res {
                        this.candidates = Some(cand);
                    }
                    match tpl_res {
                        Ok(files) => {
                            this.bundle = parse_issue_templates(&files);
                            this.show_chooser = !this.bundle.templates.is_empty();
                        }
                        Err(err) => {
                            this.error = Some(err.to_string().into());
                        }
                    }
                    cx.notify();
                }),
            );
        })
        .detach();
    }

    fn select_template(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tpl) = self.bundle.templates.get(index).cloned() else {
            return;
        };
        self.show_chooser = false;
        self.selected_labels = tpl.labels.iter().cloned().collect();
        self.selected_assignees = tpl.assignees.iter().cloned().collect();
        let prefill_title = tpl.title.clone();
        self.title_input.update(cx, |input, cx| {
            input.set_value(prefill_title, window, cx);
        });
        self.form_controls.clear();

        match &tpl.kind {
            IssueTemplateKind::Markdown { body } => {
                let body_str = body.clone();
                self.body_editor.update(cx, |ed, cx| {
                    ed.set_value(&body_str, window, cx);
                });
            }
            IssueTemplateKind::Form { fields } => {
                for field in fields {
                    match &field.kind {
                        IssueFormFieldKind::Input { value, placeholder } => {
                            let val = value.clone();
                            let ph = placeholder.clone();
                            let input = cx.new(|cx| {
                                let mut s = InputState::new(window, cx).placeholder(ph);
                                if !val.is_empty() {
                                    s.set_value(val, window, cx);
                                }
                                s
                            });
                            self.form_controls
                                .insert(field.id.clone(), FormFieldControl::SingleLine(input));
                        }
                        IssueFormFieldKind::Textarea { value, placeholder } => {
                            let val = value.clone();
                            let ph = placeholder.clone();
                            let ta = cx.new(|cx| {
                                let mut s = TextareaState::new(window, cx).placeholder(ph);
                                if !val.is_empty() {
                                    s.set_value(val, window, cx);
                                }
                                s
                            });
                            self.form_controls
                                .insert(field.id.clone(), FormFieldControl::MultiLine(ta));
                        }
                        IssueFormFieldKind::Dropdown { options, .. } => {
                            let first = options.first().cloned().unwrap_or_default();
                            self.form_controls.insert(
                                field.id.clone(),
                                FormFieldControl::Dropdown {
                                    options: options.clone(),
                                    selected: first,
                                },
                            );
                        }
                        IssueFormFieldKind::Checkboxes { options } => {
                            self.form_controls.insert(
                                field.id.clone(),
                                FormFieldControl::Checkboxes {
                                    options: options.iter().map(|o| o.label.clone()).collect(),
                                    checked: HashSet::new(),
                                },
                            );
                        }
                        IssueFormFieldKind::Markdown { .. } => {}
                    }
                }
            }
        }

        self.selected_template = Some(tpl);
        cx.notify();
    }

    fn select_blank(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_chooser = false;
        self.selected_template = None;
        self.form_controls.clear();
        self.selected_labels.clear();
        self.selected_assignees.clear();
        self.title_input
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.body_editor.update(cx, |ed, cx| ed.clear(window, cx));
        cx.notify();
    }

    fn collect_form_body(&self, fields: &[IssueFormField], cx: &App) -> String {
        let mut values = HashMap::new();
        for field in fields {
            let Some(ctrl) = self.form_controls.get(&field.id) else {
                continue;
            };
            let val = match ctrl {
                FormFieldControl::SingleLine(input) => input.read(cx).value().to_string(),
                FormFieldControl::MultiLine(ta) => ta.read(cx).value().to_string(),
                FormFieldControl::Dropdown { selected, .. } => selected.clone(),
                FormFieldControl::Checkboxes { options, checked } => options
                    .iter()
                    .enumerate()
                    .map(|(i, label)| {
                        let mark = if checked.contains(&i) { "x" } else { " " };
                        format!("- [{mark}] {label}")
                    })
                    .collect::<Vec<_>>()
                    .join("\n"),
            };
            values.insert(field.id.clone(), val);
        }
        format_form_body(fields, &values)
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let title = self.title_input.read(cx).value().trim().to_string();
        if title.is_empty() {
            self.error = Some("Write an issue title.".into());
            cx.notify();
            return;
        }
        let body = match &self.selected_template {
            Some(ParsedIssueTemplate {
                kind: IssueTemplateKind::Form { fields },
                ..
            }) => self.collect_form_body(fields, cx),
            _ => self.body_editor.read(cx).value(cx),
        };
        let assignees: Vec<String> = self.selected_assignees.iter().cloned().collect();
        let labels: Vec<String> = self.selected_labels.iter().cloned().collect();

        self.submitting = true;
        self.error = None;
        cx.notify();

        let core = Arc::clone(&self.core);
        let project_id = self.project_id;
        let weak = cx.entity().downgrade();
        let executor = cx.background_executor().clone();
        cx.spawn_in(window, async move |_, cx| {
            let res =
                executor
                    .spawn(async move {
                        core.create_issue(project_id, &title, &body, &assignees, &labels)
                    })
                    .await;
            oxide_core::diag::best_effort(
                "github ui update",
                cx.update(|window, cx| {
                    oxide_core::diag::best_effort(
                        "github ui update",
                        weak.update(cx, |this, cx| {
                            this.submitting = false;
                            match res {
                                Ok(summary) => {
                                    if let Some(cb) = &this.on_created {
                                        cb(summary, window, cx);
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

impl Render for IssueCreate {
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
                Button::new("issue-create-back")
                    .ghost()
                    .xsmall()
                    .icon(OxideIcon::ArrowLeft.lucide())
                    .label("Issues")
                    .on_click(cx.listener(|this, _, window, cx| {
                        if let Some(cb) = &this.on_cancel {
                            cb(window, cx);
                        }
                    })),
            )
            .when(
                !self.show_chooser && !self.bundle.templates.is_empty(),
                |row| {
                    row.child(
                        Button::new("issue-change-tpl")
                            .ghost()
                            .xsmall()
                            .label("Templates")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_chooser = true;
                                cx.notify();
                            })),
                    )
                },
            );

        let mut root = v_flex().size_full().child(top_bar);

        if let Some(err) = &self.error {
            root = root.child(
                ErrorBanner::new("issue-create-error", err.clone()).on_dismiss(cx.listener(
                    |this, _, _, cx| {
                        this.error = None;
                        cx.notify();
                    },
                )),
            );
        }

        if self.loading {
            return root.child(LoadingSkeleton::new(SkeletonKind::Detail));
        }

        if self.show_chooser {
            let weak = cx.entity().downgrade();
            let weak2 = weak.clone();
            let weak3 = weak.clone();
            let weak4 = weak;
            return root.child(
                div()
                    .id("issue-tpl-chooser-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(
                        IssueTemplateChooser::new(self.bundle.clone())
                            .on_select_template(move |idx, window, cx| {
                                oxide_core::diag::best_effort(
                                    "github ui update",
                                    weak2.update(cx, |this, cx| {
                                        this.select_template(idx, window, cx);
                                    }),
                                );
                            })
                            .on_blank(move |_, window, cx| {
                                oxide_core::diag::best_effort(
                                    "github ui update",
                                    weak3.update(cx, |this, cx| {
                                        this.select_blank(window, cx);
                                    }),
                                );
                            })
                            .on_contact_link(move |url, _, cx| {
                                oxide_core::diag::best_effort(
                                    "github ui update",
                                    weak4.update(cx, |this, cx| {
                                        let weak_cb = cx.entity().downgrade();
                                        let weak_err = weak_cb.clone();
                                        open_link_with_callback(
                                            Arc::clone(&this.core),
                                            url,
                                            cx,
                                            move |req, cx| {
                                                oxide_core::diag::best_effort(
                                                    "github ui update",
                                                    weak_cb.update(cx, |this, cx| {
                                                        if let Some(cb) = &this.on_unlisted_link {
                                                            cb(req, cx);
                                                        }
                                                    }),
                                                );
                                            },
                                            move |err, cx| {
                                                oxide_core::diag::best_effort(
                                                    "github ui update",
                                                    weak_err.update(cx, |this, cx| {
                                                        this.error = Some(err.into());
                                                        cx.notify();
                                                    }),
                                                );
                                            },
                                        );
                                    }),
                                );
                            }),
                    ),
            );
        }

        let mut form = v_flex()
            .id("issue-create-scroll")
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .p_3()
            .gap_3();

        if let Some(tpl) = &self.selected_template {
            form = form.child(
                div()
                    .text_xs()
                    .text_color(tokens.fg_muted)
                    .child(format!("Template: {}", tpl.name)),
            );
        }

        form = form.child(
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

        // Assignees & Labels pickers
        let candidates = self.candidates.clone();
        let entity = cx.entity();
        let assignees_pop = Popover::new("create-issue-assignees")
            .anchor(Anchor::BottomLeft)
            .trigger(
                Button::new("create-issue-assignees-btn")
                    .outline()
                    .xsmall()
                    .icon(OxideIcon::User.lucide())
                    .label(if self.selected_assignees.is_empty() {
                        "Assignees".to_string()
                    } else {
                        format!("Assignees ({})", self.selected_assignees.len())
                    }),
            )
            .content({
                let candidates = candidates.clone();
                let selected = self.selected_assignees.clone();
                let entity = entity.clone();
                move |_, _, _| {
                    let mut list = v_flex().p_2().gap_1().w(px(220.0)).max_h(px(200.0));
                    if let Some(cand) = &candidates {
                        for (idx, login) in cand.users.iter().enumerate() {
                            let checked = selected.contains(login);
                            let login_owned = login.clone();
                            let entity = entity.clone();
                            list = list.child(
                                Checkbox::new(SharedString::from(format!("ci-assign-{idx}")))
                                    .small()
                                    .checked(checked)
                                    .label(login_owned.clone())
                                    .on_click(move |val, _, cx| {
                                        entity.update(cx, |this, cx| {
                                            if *val {
                                                this.selected_assignees.insert(login_owned.clone());
                                            } else {
                                                this.selected_assignees.remove(&login_owned);
                                            }
                                            cx.notify();
                                        });
                                    }),
                            );
                        }
                    }
                    list
                }
            });

        let labels_pop = Popover::new("create-issue-labels")
            .anchor(Anchor::BottomLeft)
            .trigger(
                Button::new("create-issue-labels-btn")
                    .outline()
                    .xsmall()
                    .icon(OxideIcon::Tag.lucide())
                    .label(if self.selected_labels.is_empty() {
                        "Labels".to_string()
                    } else {
                        format!("Labels ({})", self.selected_labels.len())
                    }),
            )
            .content({
                let selected = self.selected_labels.clone();
                let entity = entity;
                move |_, _, _| {
                    let mut list = v_flex().p_2().gap_1().w(px(220.0)).max_h(px(200.0));
                    if let Some(cand) = &candidates {
                        for (idx, label) in cand.labels.iter().enumerate() {
                            let checked = selected.contains(&label.name);
                            let name_owned = label.name.clone();
                            let entity = entity.clone();
                            list = list.child(
                                Checkbox::new(SharedString::from(format!("ci-label-{idx}")))
                                    .small()
                                    .checked(checked)
                                    .label(name_owned.clone())
                                    .on_click(move |val, _, cx| {
                                        entity.update(cx, |this, cx| {
                                            if *val {
                                                this.selected_labels.insert(name_owned.clone());
                                            } else {
                                                this.selected_labels.remove(&name_owned);
                                            }
                                            cx.notify();
                                        });
                                    }),
                            );
                        }
                    }
                    list
                }
            });

        form = form.child(
            h_flex()
                .gap_2()
                .items_center()
                .child(assignees_pop)
                .child(labels_pop),
        );

        // Structured form fields or MarkdownEditor
        let is_structured = matches!(
            &self.selected_template,
            Some(ParsedIssueTemplate {
                kind: IssueTemplateKind::Form { .. },
                ..
            })
        );

        if let Some(ParsedIssueTemplate {
            kind: IssueTemplateKind::Form { fields },
            ..
        }) = &self.selected_template
        {
            for (idx, field) in fields.iter().enumerate() {
                if let IssueFormFieldKind::Markdown { value } = &field.kind {
                    form = form.child(MarkdownView::new(
                        SharedString::from(format!("tpl-md-{idx}")),
                        value.clone(),
                        Arc::clone(&self.core),
                        self.project_id,
                    ));
                    continue;
                }

                let mut field_box = v_flex().gap_1().child(
                    div()
                        .text_xs()
                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                        .text_color(tokens.fg)
                        .child(if field.required {
                            format!("{} *", field.label)
                        } else {
                            field.label.clone()
                        }),
                );
                if !field.description.is_empty() {
                    field_box = field_box.child(
                        div()
                            .text_xs()
                            .text_color(tokens.fg_muted)
                            .child(field.description.clone()),
                    );
                }

                if let Some(ctrl) = self.form_controls.get(&field.id) {
                    match ctrl {
                        FormFieldControl::SingleLine(input) => {
                            field_box = field_box.child(Input::new(input).small());
                        }
                        FormFieldControl::MultiLine(ta) => {
                            field_box = field_box.child(Textarea::new(ta).h(px(90.0)));
                        }
                        FormFieldControl::Dropdown { options, selected } => {
                            let fid = field.id.clone();
                            let opts = options.clone();
                            let entity = cx.entity();
                            field_box = field_box.child(
                                Popover::new(SharedString::from(format!("dd-{fid}")))
                                    .anchor(Anchor::BottomLeft)
                                    .trigger(
                                        Button::new(SharedString::from(format!("dd-btn-{fid}")))
                                            .outline()
                                            .small()
                                            .label(if selected.is_empty() {
                                                "Select...".to_string()
                                            } else {
                                                selected.clone()
                                            }),
                                    )
                                    .content(move |_, _, cx| {
                                        let pop_entity = cx.entity();
                                        let mut menu = v_flex().p_1().gap_0p5();
                                        for (oidx, opt) in opts.iter().enumerate() {
                                            let opt_val = opt.clone();
                                            let fid = fid.clone();
                                            let entity = entity.clone();
                                            let pop = pop_entity.clone();
                                            menu = menu.child(
                                                Button::new(SharedString::from(format!(
                                                    "dd-opt-{fid}-{oidx}"
                                                )))
                                                .ghost()
                                                .xsmall()
                                                .label(opt_val.clone())
                                                .on_click(move |_, window, cx| {
                                                    entity.update(cx, |this, cx| {
                                                        if let Some(FormFieldControl::Dropdown {
                                                            selected,
                                                            ..
                                                        }) = this.form_controls.get_mut(&fid)
                                                        {
                                                            *selected = opt_val.clone();
                                                        }
                                                        cx.notify();
                                                    });
                                                    pop.update(cx, |s, cx| s.dismiss(window, cx));
                                                }),
                                            );
                                        }
                                        menu
                                    }),
                            );
                        }
                        FormFieldControl::Checkboxes { options, checked } => {
                            for (cidx, opt) in options.iter().enumerate() {
                                let fid = field.id.clone();
                                let is_checked = checked.contains(&cidx);
                                field_box = field_box.child(
                                    Checkbox::new(SharedString::from(format!("cb-{fid}-{cidx}")))
                                        .small()
                                        .checked(is_checked)
                                        .label(opt.clone())
                                        .on_click(cx.listener(move |this, val, _, cx| {
                                            if let Some(FormFieldControl::Checkboxes {
                                                checked,
                                                ..
                                            }) = this.form_controls.get_mut(&fid)
                                            {
                                                if *val {
                                                    checked.insert(cidx);
                                                } else {
                                                    checked.remove(&cidx);
                                                }
                                            }
                                            cx.notify();
                                        })),
                                );
                            }
                        }
                    }
                }
                form = form.child(field_box);
            }
        } else {
            form = form.child(self.body_editor.clone());
        }

        if is_structured {
            form = form.child(
                h_flex().w_full().justify_end().child(
                    Button::new("issue-create-submit")
                        .primary()
                        .small()
                        .label("Submit new issue")
                        .loading(self.submitting)
                        .disabled(self.submitting)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.submit(window, cx);
                        })),
                ),
            );
        }

        root.child(form)
    }
}

trait FluentWhenExt: Sized {
    fn when(self, cond: bool, f: impl FnOnce(Self) -> Self) -> Self {
        if cond { f(self) } else { self }
    }
}
impl<T> FluentWhenExt for T {}
