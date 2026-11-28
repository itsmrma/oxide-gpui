use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::progress::Progress;
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::{
    App, ClipboardItem, ElementId, IntoElement, ParentElement as _, SharedString, Styled as _,
    Window, div, px,
};
use oxide_core::{AvailableUpdate, InstallChannel, InstallLocation, UpdateOperation, UpdateState};
use oxide_theme::{OxideIcon, OxideTokens};

/// Returns the package manager update command for `.deb` / `.rpm` installs, or `None` for in-app / dev.
pub fn package_manager_command(channel: InstallChannel) -> Option<&'static str> {
    match channel {
        InstallChannel::Apt => Some("sudo apt update && sudo apt upgrade"),
        InstallChannel::Dnf => Some("sudo dnf upgrade"),
        InstallChannel::InApp | InstallChannel::Development => None,
    }
}

fn percent(downloaded: u64, total: Option<u64>) -> Option<u32> {
    let total = total?;
    if total == 0 {
        return None;
    }
    Some(((downloaded.saturating_mul(100)) / total).min(100) as u32)
}

pub type FlowAction = std::rc::Rc<dyn Fn(&mut Window, &mut App)>;
pub type FlowMessageAction = std::rc::Rc<dyn Fn(&str, &mut Window, &mut App)>;

#[derive(Clone)]
pub struct UpdateFlowCallbacks {
    pub on_install: FlowAction,
    pub on_restart: FlowAction,
    pub on_release_notes: FlowMessageAction,
    pub on_later: Option<FlowAction>,
    pub on_copy_error: FlowMessageAction,
}

pub fn render_update_install_flow(
    id_prefix: impl Into<SharedString>,
    state: &UpdateState,
    available: &AvailableUpdate,
    local_problem: Option<&str>,
    callbacks: UpdateFlowCallbacks,
    cx: &App,
) -> impl IntoElement {
    let prefix = id_prefix.into();
    let tokens = OxideTokens::global(cx);
    let shown_error = local_problem.or(state.error.as_deref());
    let command = package_manager_command(state.channel);

    let mut root = v_flex().gap_2().w_full();

    // Version comparison rows
    root = root.child(
        v_flex()
            .gap_1()
            .child(
                h_flex()
                    .justify_between()
                    .text_xs()
                    .child(div().text_color(tokens.fg_muted).child("Installed"))
                    .child(
                        div()
                            .text_color(tokens.fg)
                            .font_weight(gpui_kit::FontWeight::MEDIUM)
                            .child(state.current_version.clone()),
                    ),
            )
            .child(
                h_flex()
                    .justify_between()
                    .text_xs()
                    .child(div().text_color(tokens.fg_muted).child("New version"))
                    .child(
                        div()
                            .text_color(tokens.fg_bright)
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .child(available.version.clone()),
                    ),
            ),
    );

    // Release notes link button
    let notes_url = available.release_notes_url.clone();
    let on_notes = callbacks.on_release_notes.clone();
    root = root.child(
        h_flex().child(
            Button::new(ElementId::from(format!("{prefix}-notes")))
                .link()
                .xsmall()
                .label("Release notes")
                .icon(OxideIcon::ExternalLink.lucide())
                .on_click(move |_, window, cx| on_notes(&notes_url, window, cx)),
        ),
    );

    if let Some(error) = shown_error {
        root = root.child(
            div()
                .text_xs()
                .text_color(tokens.error)
                .bg(tokens.error.opacity(0.12))
                .border_1()
                .border_color(tokens.error.opacity(0.3))
                .rounded(px(6.0))
                .px_2()
                .py_1p5()
                .child(error.to_string()),
        );
    }

    if state.install_location == InstallLocation::MoveToApplications {
        root = root.child(
            div()
                .text_xs()
                .text_color(tokens.warning)
                .bg(tokens.warning.opacity(0.12))
                .border_1()
                .border_color(tokens.warning.opacity(0.3))
                .rounded(px(6.0))
                .px_2()
                .py_1p5()
                .child(
                    "Move Oxide to your Applications folder, then open it from there to update. Oxide is running from a disk image, Downloads or another place where an update would fail or land in the wrong spot.",
                ),
        );
    }

    if let Some(cmd) = command {
        let on_copy_err = callbacks.on_copy_error.clone();
        root = root.child(
            v_flex()
                .gap_1p5()
                .p_2()
                .rounded(px(6.0))
                .bg(tokens.elevated)
                .border_1()
                .border_color(tokens.border)
                .child(div().text_xs().text_color(tokens.fg_muted).child(
                    "Oxide was installed with your package manager, which also updates it. Run:",
                ))
                .child(
                    div()
                        .px_2()
                        .py_1()
                        .rounded(px(4.0))
                        .bg(tokens.bg)
                        .border_1()
                        .border_color(tokens.border)
                        .text_xs()
                        .font_family(tokens.appearance.code.family.clone())
                        .text_color(tokens.fg)
                        .child(cmd),
                )
                .child(
                    h_flex().justify_end().child(
                        Button::new(ElementId::from(format!("{prefix}-copy-cmd")))
                            .outline()
                            .xsmall()
                            .icon(OxideIcon::Copy.lucide())
                            .label("Copy")
                            .on_click(move |_, window, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(cmd.to_string()));
                                on_copy_err("", window, cx);
                            }),
                    ),
                ),
        );
    }

    match state.operation {
        UpdateOperation::Idle => {
            if state.channel == InstallChannel::InApp
                && state.install_location != InstallLocation::MoveToApplications
            {
                let label = if shown_error.is_some() {
                    "Try again"
                } else {
                    "Install update"
                };
                let on_install = callbacks.on_install.clone();
                root = root.child(
                    h_flex().justify_end().pt_1().child(
                        Button::new(ElementId::from(format!("{prefix}-install")))
                            .primary()
                            .small()
                            .label(label)
                            .on_click(move |_, window, cx| on_install(window, cx)),
                    ),
                );
            }
        }
        UpdateOperation::Downloading { downloaded, total } => {
            let pct = percent(downloaded, total);
            let status = match pct {
                Some(p) => format!("Downloading… {p}%"),
                None => "Downloading…".to_string(),
            };
            root = root.child(
                v_flex()
                    .gap_1()
                    .pt_1()
                    .child(
                        Progress::new(ElementId::from(format!("{prefix}-progress")))
                            .loading(pct.is_none())
                            .value(pct.unwrap_or(0) as f32),
                    )
                    .child(div().text_xs().text_color(tokens.fg_muted).child(status)),
            );
        }
        UpdateOperation::Installing => {
            root = root.child(
                div()
                    .text_xs()
                    .text_color(tokens.fg_muted)
                    .child("Verifying and installing…"),
            );
        }
        UpdateOperation::Installed { staged } => {
            let mut msg = format!(
                "{} is installed. Restart now to use it: running Terminal programs will end, and unsaved files are asked about as when you quit.",
                available.version
            );
            if staged {
                msg.push_str(" On Windows the update is applied when Oxide quits.");
            }
            let on_restart = callbacks.on_restart.clone();
            let mut actions = h_flex().gap_2().justify_end().pt_1();
            if let Some(on_later) = callbacks.on_later {
                actions = actions.child(
                    Button::new(ElementId::from(format!("{prefix}-later")))
                        .outline()
                        .small()
                        .label("Later")
                        .on_click(move |_, window, cx| on_later(window, cx)),
                );
            }
            actions = actions.child(
                Button::new(ElementId::from(format!("{prefix}-restart")))
                    .primary()
                    .small()
                    .label("Restart now")
                    .on_click(move |_, window, cx| on_restart(window, cx)),
            );
            root = root
                .child(div().text_xs().text_color(tokens.fg).child(msg))
                .child(actions);
        }
    }

    root
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_manager_command_maps_apt_and_dnf() {
        assert_eq!(
            package_manager_command(InstallChannel::Apt),
            Some("sudo apt update && sudo apt upgrade")
        );
        assert_eq!(
            package_manager_command(InstallChannel::Dnf),
            Some("sudo dnf upgrade")
        );
        assert_eq!(package_manager_command(InstallChannel::InApp), None);
        assert_eq!(package_manager_command(InstallChannel::Development), None);
    }
}
