use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::{
    App, ClickEvent, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use oxide_core::IssueTemplateFile;
use oxide_theme::{OxideIcon, OxideTokens};

/// Parsed `.github/ISSUE_TEMPLATE` configuration (`config.yml` / `config.yaml`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssueTemplateConfig {
    pub blank_issues_enabled: bool,
    pub contact_links: Vec<ContactLink>,
}

impl Default for IssueTemplateConfig {
    fn default() -> Self {
        Self {
            blank_issues_enabled: true,
            contact_links: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContactLink {
    pub name: String,
    pub url: String,
    pub about: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IssueTemplateKind {
    Form { fields: Vec<IssueFormField> },
    Markdown { body: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedIssueTemplate {
    pub file_name: String,
    pub name: String,
    pub description: String,
    pub title: String,
    pub labels: Vec<String>,
    pub assignees: Vec<String>,
    pub kind: IssueTemplateKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IssueFormFieldKind {
    Markdown {
        value: String,
    },
    Input {
        value: String,
        placeholder: String,
    },
    Textarea {
        value: String,
        placeholder: String,
    },
    Dropdown {
        options: Vec<String>,
        multiple: bool,
    },
    Checkboxes {
        options: Vec<CheckboxOption>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckboxOption {
    pub label: String,
    pub required: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssueFormField {
    pub id: String,
    pub label: String,
    pub description: String,
    pub required: bool,
    pub kind: IssueFormFieldKind,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParsedTemplatesBundle {
    pub config: IssueTemplateConfig,
    pub templates: Vec<ParsedIssueTemplate>,
}

/// Parses all `.github/ISSUE_TEMPLATE` files (`config.yml`, `.yml`/`.yaml` forms, `.md` front-matter).
pub fn parse_issue_templates(files: &[IssueTemplateFile]) -> ParsedTemplatesBundle {
    let mut bundle = ParsedTemplatesBundle::default();
    for file in files {
        let lower = file.name.to_ascii_lowercase();
        if lower == "config.yml" || lower == "config.yaml" {
            bundle.config = parse_config_yaml(&file.content);
        } else if lower.ends_with(".yml") || lower.ends_with(".yaml") {
            if let Some(tpl) = parse_yaml_form_template(&file.name, &file.content) {
                bundle.templates.push(tpl);
            }
        } else if lower.ends_with(".md")
            && let Some(tpl) = parse_markdown_template(&file.name, &file.content)
        {
            bundle.templates.push(tpl);
        }
    }
    bundle
}

/// Formats structured form field values into a GitHub Markdown issue body.
pub fn format_form_body(fields: &[IssueFormField], values: &HashMap<String, String>) -> String {
    let mut sections = Vec::new();
    for field in fields {
        if matches!(field.kind, IssueFormFieldKind::Markdown { .. }) {
            continue;
        }
        let val = values
            .get(&field.id)
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .unwrap_or("_No response_");
        let heading = if field.label.trim().is_empty() {
            &field.id
        } else {
            &field.label
        };
        sections.push(format!("### {heading}\n\n{val}"));
    }
    sections.join("\n\n")
}

fn unquote(raw: &str) -> String {
    let s = raw.trim();
    if s.len() >= 2
        && ((s.starts_with('"') && s.ends_with('"')) || (s.starts_with('\'') && s.ends_with('\'')))
    {
        s[1..s.len() - 1].to_string()
    } else {
        s.to_string()
    }
}

fn parse_inline_string_list(raw: &str) -> Vec<String> {
    let s = raw.trim();
    if let Some(inner) = s.strip_prefix('[').and_then(|r| r.strip_suffix(']')) {
        return inner
            .split(',')
            .map(unquote)
            .filter(|item| !item.is_empty())
            .collect();
    }
    if s.is_empty() {
        Vec::new()
    } else {
        vec![unquote(s)]
    }
}

fn parse_config_yaml(content: &str) -> IssueTemplateConfig {
    let mut config = IssueTemplateConfig::default();
    let lines: Vec<&str> = content.lines().collect();
    let mut i = 0;
    let mut in_links = false;
    let mut current_link: Option<ContactLink> = None;

    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();
        i += 1;
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        if indent == 0 {
            if let Some(link) = current_link.take()
                && !link.name.is_empty()
                && !link.url.is_empty()
            {
                config.contact_links.push(link);
            }
            in_links = false;
            if let Some((k, v)) = trimmed.split_once(':') {
                match k.trim() {
                    "blank_issues_enabled" => {
                        config.blank_issues_enabled =
                            !matches!(v.trim(), "false" | "False" | "FALSE");
                    }
                    "contact_links" => {
                        in_links = true;
                    }
                    _ => {}
                }
            }
        } else if in_links {
            if let Some(rest) = trimmed.strip_prefix("- ") {
                if let Some(link) = current_link.take()
                    && !link.name.is_empty()
                    && !link.url.is_empty()
                {
                    config.contact_links.push(link);
                }
                let mut link = ContactLink {
                    name: String::new(),
                    url: String::new(),
                    about: String::new(),
                };
                if let Some((k, v)) = rest.split_once(':') {
                    assign_contact_field(&mut link, k.trim(), &unquote(v));
                }
                current_link = Some(link);
            } else if let Some(link) = current_link.as_mut()
                && let Some((k, v)) = trimmed.split_once(':')
            {
                assign_contact_field(link, k.trim(), &unquote(v));
            }
        }
    }
    if let Some(link) = current_link
        && !link.name.is_empty()
        && !link.url.is_empty()
    {
        config.contact_links.push(link);
    }
    config
}

fn assign_contact_field(link: &mut ContactLink, key: &str, val: &str) {
    match key {
        "name" => link.name = val.to_string(),
        "url" => link.url = val.to_string(),
        "about" => link.about = val.to_string(),
        _ => {}
    }
}

pub fn parse_markdown_template(file_name: &str, content: &str) -> Option<ParsedIssueTemplate> {
    let trimmed = content.trim_start_matches('\u{feff}');
    let rest = trimmed.strip_prefix("---")?;
    let rest = rest
        .strip_prefix('\n')
        .or_else(|| rest.strip_prefix("\r\n"))?;
    let end_idx = rest.find("\n---")?;
    let front = &rest[..end_idx];
    let after = &rest[end_idx + 4..];
    let body = after.trim_start_matches(['\r', '\n']).to_string();

    let mut name = String::new();
    let mut description = String::new();
    let mut title = String::new();
    let mut labels = Vec::new();
    let mut assignees = Vec::new();
    let mut current_list: Option<&str> = None;

    for line in front.lines() {
        let trimmed_line = line.trim();
        if trimmed_line.is_empty() || trimmed_line.starts_with('#') {
            continue;
        }
        if let Some(item) = trimmed_line.strip_prefix("- ") {
            match current_list {
                Some("labels") => labels.push(unquote(item)),
                Some("assignees") => assignees.push(unquote(item)),
                _ => {}
            }
            continue;
        }
        current_list = None;
        if let Some((k, v)) = trimmed_line.split_once(':') {
            let key = k.trim();
            let val = v.trim();
            match key {
                "name" => name = unquote(val),
                "about" | "description" => description = unquote(val),
                "title" => title = unquote(val),
                "labels" => {
                    if val.is_empty() {
                        current_list = Some("labels");
                    } else {
                        labels = parse_inline_string_list(val);
                    }
                }
                "assignees" => {
                    if val.is_empty() {
                        current_list = Some("assignees");
                    } else {
                        assignees = parse_inline_string_list(val);
                    }
                }
                _ => {}
            }
        }
    }

    if name.is_empty() {
        name = file_name.trim_end_matches(".md").to_string();
    }

    Some(ParsedIssueTemplate {
        file_name: file_name.to_string(),
        name,
        description,
        title,
        labels,
        assignees,
        kind: IssueTemplateKind::Markdown { body },
    })
}

#[derive(Default)]
struct RawFormField {
    field_type: String,
    id: String,
    label: String,
    description: String,
    placeholder: String,
    value: String,
    required: bool,
    multiple: bool,
    options: Vec<String>,
    checkboxes: Vec<CheckboxOption>,
}

impl RawFormField {
    fn into_field(self, index: usize) -> Option<IssueFormField> {
        let id = if self.id.is_empty() {
            format!("field_{index}")
        } else {
            self.id
        };
        let kind = match self.field_type.as_str() {
            "markdown" => IssueFormFieldKind::Markdown { value: self.value },
            "input" => IssueFormFieldKind::Input {
                value: self.value,
                placeholder: self.placeholder,
            },
            "textarea" => IssueFormFieldKind::Textarea {
                value: self.value,
                placeholder: self.placeholder,
            },
            "dropdown" => IssueFormFieldKind::Dropdown {
                options: self.options,
                multiple: self.multiple,
            },
            "checkboxes" => IssueFormFieldKind::Checkboxes {
                options: self.checkboxes,
            },
            _ => return None,
        };
        Some(IssueFormField {
            id,
            label: self.label,
            description: self.description,
            required: self.required,
            kind,
        })
    }
}

pub fn parse_yaml_form_template(file_name: &str, content: &str) -> Option<ParsedIssueTemplate> {
    let lines: Vec<&str> = content.lines().collect();
    let mut name = String::new();
    let mut description = String::new();
    let mut title = String::new();
    let mut labels = Vec::new();
    let mut assignees = Vec::new();
    let mut fields: Vec<IssueFormField> = Vec::new();

    let mut top_list: Option<&str> = None;
    let mut in_body = false;
    let mut current_field: Option<RawFormField> = None;
    let mut section: &str = ""; // "attributes" | "validations" | ""
    let mut attr_list: &str = ""; // "options" | ""

    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();
        i += 1;

        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = line.len() - line.trim_start().len();

        if indent == 0 {
            if let Some(raw) = current_field.take()
                && let Some(f) = raw.into_field(fields.len())
            {
                fields.push(f);
            }
            in_body = false;
            top_list = None;
            section = "";
            attr_list = "";

            if let Some((k, v)) = trimmed.split_once(':') {
                let key = k.trim();
                let val = v.trim();
                match key {
                    "name" => name = unquote(val),
                    "description" => description = unquote(val),
                    "title" => title = unquote(val),
                    "labels" => {
                        if val.is_empty() {
                            top_list = Some("labels");
                        } else {
                            labels = parse_inline_string_list(val);
                        }
                    }
                    "assignees" => {
                        if val.is_empty() {
                            top_list = Some("assignees");
                        } else {
                            assignees = parse_inline_string_list(val);
                        }
                    }
                    "body" => in_body = true,
                    _ => {}
                }
            }
            continue;
        }

        if !in_body {
            if let Some(item) = trimmed.strip_prefix("- ") {
                match top_list {
                    Some("labels") => labels.push(unquote(item)),
                    Some("assignees") => assignees.push(unquote(item)),
                    _ => {}
                }
            }
            continue;
        }

        // Inside `body:`
        if let Some(rest) = trimmed.strip_prefix("- type:") {
            if let Some(raw) = current_field.take()
                && let Some(f) = raw.into_field(fields.len())
            {
                fields.push(f);
            }
            current_field = Some(RawFormField {
                field_type: unquote(rest),
                ..Default::default()
            });
            section = "";
            attr_list = "";
            continue;
        }

        let Some(field) = current_field.as_mut() else {
            continue;
        };

        if let Some(item) = trimmed.strip_prefix("- ") {
            if section == "attributes" && attr_list == "options" {
                if field.field_type == "checkboxes" {
                    if let Some((k, v)) = item.split_once(':') {
                        if k.trim() == "label" {
                            field.checkboxes.push(CheckboxOption {
                                label: unquote(v),
                                required: false,
                            });
                        }
                    } else {
                        field.checkboxes.push(CheckboxOption {
                            label: unquote(item),
                            required: false,
                        });
                    }
                } else {
                    field.options.push(unquote(item));
                }
            }
            continue;
        }

        if section == "attributes"
            && attr_list == "options"
            && field.field_type == "checkboxes"
            && let Some((k, v)) = trimmed.split_once(':')
            && k.trim() == "required"
        {
            if let Some(last) = field.checkboxes.last_mut() {
                last.required = matches!(v.trim(), "true" | "True" | "TRUE");
            }
            continue;
        }

        let Some((k, v)) = trimmed.split_once(':') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim();

        match key {
            "id" if section.is_empty() => field.id = unquote(val),
            "attributes" => {
                section = "attributes";
                attr_list = "";
            }
            "validations" => {
                section = "validations";
                attr_list = "";
            }
            _ if section == "attributes" => {
                attr_list = "";
                match key {
                    "label" => field.label = unquote(val),
                    "description" => field.description = unquote(val),
                    "placeholder" => field.placeholder = unquote(val),
                    "multiple" => field.multiple = matches!(val, "true" | "True" | "TRUE"),
                    "options" => {
                        if val.is_empty() {
                            attr_list = "options";
                        } else {
                            field.options = parse_inline_string_list(val);
                        }
                    }
                    "value" => {
                        if val == "|" || val == ">" {
                            let block_indent = indent;
                            let mut block_lines = Vec::new();
                            while i < lines.len() {
                                let next = lines[i];
                                let next_trimmed = next.trim();
                                let next_indent = next.len() - next.trim_start().len();
                                if !next_trimmed.is_empty() && next_indent <= block_indent {
                                    break;
                                }
                                block_lines.push(next.trim_start());
                                i += 1;
                            }
                            field.value = block_lines.join("\n").trim_end().to_string();
                        } else {
                            field.value = unquote(val);
                        }
                    }
                    _ => {}
                }
            }
            _ if section == "validations" && key == "required" => {
                field.required = matches!(val, "true" | "True" | "TRUE");
            }
            _ => {}
        }
    }

    if let Some(raw) = current_field
        && let Some(f) = raw.into_field(fields.len())
    {
        fields.push(f);
    }

    if name.is_empty() {
        return None;
    }

    Some(ParsedIssueTemplate {
        file_name: file_name.to_string(),
        name,
        description,
        title,
        labels,
        assignees,
        kind: IssueTemplateKind::Form { fields },
    })
}

type ChooseTemplateHandler = Rc<dyn Fn(usize, &mut Window, &mut App) + 'static>;
type BlankHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;
type LinkHandler = Rc<dyn Fn(String, &mut Window, &mut App) + 'static>;

/// Template chooser view displayed when creating a new issue in a repo with `.github/ISSUE_TEMPLATE`.
#[derive(IntoElement)]
pub struct IssueTemplateChooser {
    bundle: ParsedTemplatesBundle,
    on_select_template: Option<ChooseTemplateHandler>,
    on_blank: Option<BlankHandler>,
    on_contact_link: Option<LinkHandler>,
}

impl IssueTemplateChooser {
    pub fn new(bundle: ParsedTemplatesBundle) -> Self {
        Self {
            bundle,
            on_select_template: None,
            on_blank: None,
            on_contact_link: None,
        }
    }

    pub fn on_select_template(
        mut self,
        handler: impl Fn(usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_select_template = Some(Rc::new(handler));
        self
    }

    pub fn on_blank(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_blank = Some(Rc::new(handler));
        self
    }

    pub fn on_contact_link(
        mut self,
        handler: impl Fn(String, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_contact_link = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for IssueTemplateChooser {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = OxideTokens::global(cx);
        let mut root = v_flex().w_full().gap_2p5().p_4();

        root = root.child(
            div()
                .text_sm()
                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                .text_color(tokens.fg)
                .child("Choose an issue template"),
        );

        for (idx, tpl) in self.bundle.templates.iter().enumerate() {
            let on_select = self.on_select_template.clone();
            let card = h_flex()
                .id(SharedString::from(format!("tpl-{idx}")))
                .w_full()
                .p_3()
                .gap_3()
                .items_center()
                .justify_between()
                .rounded(px(8.0))
                .border_1()
                .border_color(tokens.border)
                .bg(tokens.surface)
                .hover(|s| s.bg(tokens.elevated).border_color(tokens.border_focused))
                .cursor_pointer()
                .on_click(move |_, window, cx| {
                    if let Some(cb) = &on_select {
                        cb(idx, window, cx);
                    }
                })
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_0p5()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                .text_color(tokens.fg)
                                .child(SharedString::from(tpl.name.clone())),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(tokens.fg_muted)
                                .child(SharedString::from(tpl.description.clone())),
                        ),
                )
                .child(
                    Button::new(SharedString::from(format!("tpl-btn-{idx}")))
                        .outline()
                        .xsmall()
                        .label("Get started"),
                );
            root = root.child(card);
        }

        if self.bundle.config.blank_issues_enabled {
            let on_blank = self.on_blank.clone();
            root = root.child(
                h_flex()
                    .w_full()
                    .pt_2()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_xs()
                            .text_color(tokens.fg_muted)
                            .child("Don't see your issue here?"),
                    )
                    .child(
                        Button::new("tpl-blank-issue")
                            .ghost()
                            .xsmall()
                            .label("Open a blank issue")
                            .on_click(move |ev, window, cx| {
                                if let Some(cb) = &on_blank {
                                    cb(ev, window, cx);
                                }
                            }),
                    ),
            );
        }

        for (idx, link) in self.bundle.config.contact_links.iter().enumerate() {
            let url = link.url.clone();
            let on_link = self.on_contact_link.clone();
            root = root.child(
                h_flex()
                    .id(SharedString::from(format!("contact-link-{idx}")))
                    .w_full()
                    .p_2p5()
                    .gap_2()
                    .items_center()
                    .justify_between()
                    .rounded(px(6.0))
                    .border_1()
                    .border_color(tokens.border)
                    .hover(|s| s.bg(tokens.surface))
                    .cursor_pointer()
                    .on_click(move |_, window, cx| {
                        if let Some(cb) = &on_link {
                            cb(url.clone(), window, cx);
                        }
                    })
                    .child(
                        v_flex()
                            .gap_0p5()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(gpui_kit::FontWeight::MEDIUM)
                                    .text_color(tokens.accent_text)
                                    .child(SharedString::from(link.name.clone())),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(tokens.fg_muted)
                                    .child(SharedString::from(link.about.clone())),
                            ),
                    )
                    .child(
                        OxideIcon::ExternalLink
                            .icon()
                            .small()
                            .text_color(tokens.fg_muted),
                    ),
            );
        }

        root
    }
}
