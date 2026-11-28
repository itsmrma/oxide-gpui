use std::sync::Arc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::{
    ClipboardItem, Context, ElementId, IntoElement, ParentElement as _, SharedString, Styled as _,
    div, px,
};
use oxide_core::desktop_tools::{DeveloperTool, developer_tools, install_developer_tool};
use oxide_core::{Core, GithubAccountStatus};
use oxide_theme::{OxideIcon, OxideTokens, PillVariant, StatusPill};

use crate::SettingsEvent;
use crate::external_link_request;
use crate::settings_view::SettingsView;
use crate::ui_helpers::{group_title, setting_card};

const SIGN_IN_CMD: &str = "gh auth login --web --git-protocol https";

pub struct GithubSectionState {
    core: Arc<Core>,
    tools: Option<Vec<DeveloperTool>>,
    account: Option<GithubAccountStatus>,
    installing: Option<String>,
    checking: bool,
    copied: bool,
    error: Option<String>,
}

impl GithubSectionState {
    pub fn new(core: Arc<Core>, cx: &mut Context<SettingsView>) -> Self {
        let mut state = Self {
            core,
            tools: None,
            account: None,
            installing: None,
            checking: false,
            copied: false,
            error: None,
        };
        state.recheck(cx);
        state
    }

    pub fn recheck(&mut self, cx: &mut Context<SettingsView>) {
        self.checking = true;
        self.error = None;
        cx.notify();

        let core = Arc::clone(&self.core);
        cx.spawn(async move |weak, cx| {
            let (tools, account) = cx
                .background_executor()
                .spawn(async move { (developer_tools(), core.github_account_status()) })
                .await;
            if weak
                .update(cx, |view, cx| {
                    view.github.tools = Some(tools);
                    view.github.account = Some(account);
                    view.github.checking = false;
                    cx.notify();
                })
                .is_err()
            {}
        })
        .detach();
    }

    fn install(&mut self, tool_id: String, cx: &mut Context<SettingsView>) {
        self.installing = Some(tool_id.clone());
        self.error = None;
        cx.notify();

        cx.spawn(async move |weak, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { install_developer_tool(&tool_id) })
                .await;
            if weak
                .update(cx, |view, cx| {
                    view.github.installing = None;
                    match result {
                        Ok(()) => view.github.recheck(cx),
                        Err(err) => {
                            view.github.error = Some(err.to_string());
                            cx.notify();
                        }
                    }
                })
                .is_err()
            {}
        })
        .detach();
    }

    pub fn render(&self, cx: &mut Context<SettingsView>) -> impl IntoElement {
        let tokens = OxideTokens::global(cx);
        let gh_installed = self
            .tools
            .as_ref()
            .is_some_and(|list| list.iter().any(|t| t.id == "gh" && t.installed));
        let both_installed = self
            .tools
            .as_ref()
            .is_some_and(|list| list.len() == 2 && list.iter().all(|t| t.installed));

        let (pill_label, pill_variant, account_note) = if self.tools.is_some() && !gh_installed {
            (
                "Setup required",
                PillVariant::Neutral,
                "Install Git and the GitHub CLI below to connect your account.".to_string(),
            )
        } else if let Some(account) = &self.account {
            if account.authenticated {
                let host = account.host.as_deref().unwrap_or("github.com");
                let note = match &account.username {
                    Some(user) => format!("Signed in as @{user} on {host}."),
                    None => format!("Signed in on {host}."),
                };
                ("Connected", PillVariant::Success, note)
            } else {
                (
                    "Not signed in",
                    PillVariant::Warning,
                    "Run `gh auth login` in a terminal to sign in.".to_string(),
                )
            }
        } else {
            (
                "Checking…",
                PillVariant::Neutral,
                "Checking GitHub CLI authentication status…".to_string(),
            )
        };

        let mut account_controls = h_flex().gap_2().items_center();
        if gh_installed
            && self
                .account
                .as_ref()
                .is_some_and(|account| !account.authenticated)
        {
            account_controls = account_controls.child(
                Button::new("github-copy-signin")
                    .primary()
                    .small()
                    .label(if self.copied {
                        "Copied — run in terminal"
                    } else {
                        "Copy sign-in command"
                    })
                    .on_click(cx.listener(|view, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(SIGN_IN_CMD.to_string()));
                        view.github.copied = true;
                        cx.notify();
                    })),
            );
        }
        account_controls = account_controls.child(
            Button::new("github-recheck")
                .outline()
                .small()
                .disabled(self.checking || self.installing.is_some())
                .label(if self.checking {
                    "Checking…"
                } else {
                    "Recheck"
                })
                .on_click(cx.listener(|view, _, _, cx| {
                    view.github.recheck(cx);
                })),
        );

        let account_card = setting_card(cx).child(
            h_flex()
                .w_full()
                .px_4()
                .py_3()
                .gap_4()
                .items_center()
                .justify_between()
                .child(
                    v_flex()
                        .gap_1()
                        .flex_1()
                        .min_w_0()
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                                        .text_color(tokens.fg)
                                        .child("GitHub account"),
                                )
                                .child(StatusPill::new(pill_label).variant(pill_variant)),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(tokens.fg_muted)
                                .child(account_note),
                        ),
                )
                .child(account_controls),
        );

        let mut tools_card = setting_card(cx);
        match &self.tools {
            None if self.error.is_none() => {
                tools_card = tools_card.child(
                    div()
                        .px_4()
                        .py_3()
                        .text_xs()
                        .text_color(tokens.fg_muted)
                        .child("Checking installed tools…"),
                );
            }
            Some(tools) => {
                for (idx, tool) in tools.iter().enumerate() {
                    let note = if tool.id == "git" {
                        "Version control and local repositories."
                    } else {
                        "Pull requests, issues, and your GitHub account."
                    };
                    let mut left = v_flex()
                        .gap_0p5()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(gpui_kit::FontWeight::MEDIUM)
                                .text_color(tokens.fg)
                                .child(tool.name.clone()),
                        )
                        .child(div().text_xs().text_color(tokens.fg_muted).child(note));

                    if tool.installed
                        && let Some(path) = &tool.path
                    {
                        left = left.child(
                            div()
                                .text_xs()
                                .font_family(tokens.appearance.code.family.clone())
                                .text_color(tokens.fg_faint)
                                .truncate()
                                .child(path.clone()),
                        );
                    }

                    let control = if tool.installed {
                        StatusPill::new("Installed")
                            .variant(PillVariant::Success)
                            .into_any_element()
                    } else if tool.can_install {
                        let id = tool.id.clone();
                        let is_this = self.installing.as_deref() == Some(tool.id.as_str());
                        Button::new(ElementId::from(format!("install-tool-{}", tool.id)))
                            .outline()
                            .small()
                            .disabled(self.installing.is_some() || self.checking)
                            .label(if is_this {
                                "Installing…".to_string()
                            } else {
                                format!("Install {}", tool.name)
                            })
                            .on_click(cx.listener(move |view, _, _, cx| {
                                view.github.install(id.clone(), cx);
                            }))
                            .into_any_element()
                    } else {
                        let doc_url = tool.documentation.clone();
                        Button::new(ElementId::from(format!("tool-docs-{}", tool.id)))
                            .outline()
                            .small()
                            .disabled(self.installing.is_some())
                            .icon(OxideIcon::ExternalLink.lucide())
                            .label("Installation guide")
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.emit(SettingsEvent::ExternalLink(external_link_request(
                                    &doc_url,
                                )));
                            }))
                            .into_any_element()
                    };

                    let mut row = h_flex()
                        .w_full()
                        .px_4()
                        .py_3()
                        .gap_4()
                        .items_center()
                        .justify_between();
                    if idx > 0 {
                        row = row.border_t_1().border_color(tokens.border);
                    }
                    tools_card = tools_card.child(row.child(left).child(control));
                }
            }
            None => {}
        }

        let mut root = v_flex()
            .gap_3()
            .w_full()
            .child(account_card)
            .child(group_title("CLI tools", cx))
            .child(tools_card);

        if self.installing.is_some() {
            root = root.child(
                div()
                    .text_xs()
                    .text_color(tokens.fg_muted)
                    .child(
                        "Installing with your system package manager. The installer may ask for permission. This can take a few minutes.",
                    ),
            );
        }

        if !both_installed
            && self
                .tools
                .as_ref()
                .is_some_and(|list| list.iter().any(|t| !t.installed && !t.can_install))
        {
            root = root.child(
                div()
                    .text_xs()
                    .text_color(tokens.fg_muted)
                    .child(
                        "Use the official installer, then click Recheck. If the tool is still missing, restart Oxide to refresh its PATH.",
                    ),
            );
        }

        if let Some(error) = &self.error {
            root = root.child(
                div()
                    .text_xs()
                    .text_color(tokens.error)
                    .bg(tokens.error.opacity(0.12))
                    .border_1()
                    .border_color(tokens.error.opacity(0.3))
                    .rounded(px(6.0))
                    .px_3()
                    .py_2()
                    .child(SharedString::from(error.clone())),
            );
        }

        root
    }
}
