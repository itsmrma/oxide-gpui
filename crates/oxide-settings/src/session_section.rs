use std::sync::Arc;

use gpui_kit::component::switch::Switch;
use gpui_kit::{Context, IntoElement, ParentElement as _, SharedString};
use oxide_core::Core;
use oxide_theme::AppStore;

use crate::SettingsEvent;
use crate::settings_view::SettingsView;
use crate::ui_helpers::{setting_card, setting_row};

pub struct SessionSectionState {
    core: Arc<Core>,
    restore_session: bool,
}

impl SessionSectionState {
    pub fn new(core: Arc<Core>) -> Self {
        let restore_session = AppStore::restore_session_enabled(&core);
        Self {
            core,
            restore_session,
        }
    }

    fn set_restore(&mut self, enabled: bool, cx: &mut Context<SettingsView>) {
        self.restore_session = enabled;
        let core = Arc::clone(&self.core);
        cx.background_executor()
            .spawn(async move {
                AppStore::set_restore_session_enabled(&core, enabled);
            })
            .detach();
        cx.emit(SettingsEvent::SessionRestoreChanged(enabled));
        cx.notify();
    }

    pub fn render(&self, cx: &mut Context<SettingsView>) -> impl IntoElement {
        let mut card = setting_card(cx);
        card = card.child(setting_row(
            "Restore Terminals and files at launch",
            Some(SharedString::from(
                "Reopens each Project's Terminals with their folder and recent output, and the files open in Code. Programs that were running start again from a fresh shell. Turning this off forgets the saved session.",
            )),
            Switch::new("restore-session-switch")
                .checked(self.restore_session)
                .accessibility_label("Restore Terminals and files at launch")
                .on_change(cx.listener(|view, checked: &bool, _, cx| {
                    view.session.set_restore(*checked, cx);
                })),
            false,
            cx,
        ));
        card
    }
}
