use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::{
    AppContext as _, Context, ElementId, Entity, IntoElement, KeyDownEvent, Keystroke,
    ParentElement as _, SharedString, Styled as _, Subscription, Window, div,
};
use oxide_core::Core;
use oxide_theme::{
    AppStore, KeyCap, OxideIcon, OxideTokens, SHORTCUT_SPECS, ShortcutActionId, ShortcutCategory,
    ShortcutOverrides, ShortcutSpec, storage_keys,
};

use crate::SettingsEvent;
use crate::settings_view::SettingsView;
use crate::ui_helpers::{group_title, setting_card};

const CATEGORIES: [ShortcutCategory; 4] = [
    ShortcutCategory::Navigation,
    ShortcutCategory::ProjectsAndTerminals,
    ShortcutCategory::SurfacesAndPanels,
    ShortcutCategory::Code,
];

pub struct ShortcutsSectionState {
    core: Arc<Core>,
    overrides: ShortcutOverrides,
    search_input: Entity<InputState>,
    query: String,
    recording_id: Option<ShortcutActionId>,
}

impl ShortcutsSectionState {
    pub fn new(
        core: Arc<Core>,
        window: &mut Window,
        cx: &mut Context<SettingsView>,
        subscriptions: &mut Vec<Subscription>,
    ) -> Self {
        let overrides = AppStore::get_json::<ShortcutOverrides>(&core, storage_keys::SHORTCUTS)
            .unwrap_or_default();
        let search_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Search shortcuts…"));

        subscriptions.push(cx.subscribe_in(
            &search_input,
            window,
            |view, state, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    view.shortcuts.query = state.read(cx).value().to_string();
                    cx.notify();
                }
            },
        ));

        Self {
            core,
            overrides,
            search_input,
            query: String::new(),
            recording_id: None,
        }
    }

    pub fn is_recording(&self) -> bool {
        self.recording_id.is_some()
    }

    pub fn handle_recording_key_down(
        &mut self,
        event: &KeyDownEvent,
        cx: &mut Context<SettingsView>,
    ) -> bool {
        let Some(action_id) = self.recording_id else {
            return false;
        };

        let ks = &event.keystroke;
        let has_mods =
            ks.modifiers.control || ks.modifiers.platform || ks.modifiers.alt || ks.modifiers.shift;

        if ks.key == "escape" && !has_mods {
            self.recording_id = None;
            cx.notify();
            return true;
        }

        if (ks.key == "backspace" || ks.key == "delete") && !has_mods {
            self.set_binding(action_id, String::new(), cx);
            self.recording_id = None;
            return true;
        }

        if let Some(combo) = keystroke_to_binding(ks) {
            self.set_binding(action_id, combo, cx);
            self.recording_id = None;
        }
        true
    }

    fn set_binding(
        &mut self,
        id: ShortcutActionId,
        binding: String,
        cx: &mut Context<SettingsView>,
    ) {
        self.overrides.set(id, binding);
        self.persist(cx);
    }

    fn reset_all(&mut self, cx: &mut Context<SettingsView>) {
        self.recording_id = None;
        self.overrides.reset_all();
        self.persist(cx);
    }

    fn persist(&mut self, cx: &mut Context<SettingsView>) {
        let core = Arc::clone(&self.core);
        let snapshot = self.overrides.clone();
        cx.background_executor()
            .spawn(async move {
                AppStore::set_json(&core, storage_keys::SHORTCUTS, &snapshot);
            })
            .detach();
        cx.emit(SettingsEvent::ShortcutsUpdated(self.overrides.clone()));
        cx.notify();
    }

    pub fn render(&self, cx: &mut Context<SettingsView>) -> impl IntoElement {
        let tokens = OxideTokens::global(cx);
        let has_customizations = !self.overrides.0.is_empty();
        let duplicates = self.overrides.find_duplicates();
        let normalized_query = self.query.trim().to_ascii_lowercase();

        let labels_by_id: HashMap<ShortcutActionId, &'static str> = SHORTCUT_SPECS
            .iter()
            .map(|spec| (spec.id, spec.label))
            .collect();

        let filtered: Vec<&'static ShortcutSpec> = SHORTCUT_SPECS
            .iter()
            .filter(|spec| {
                if normalized_query.is_empty() {
                    return true;
                }
                let formatted =
                    ShortcutOverrides::format_display(self.overrides.effective(spec.id))
                        .to_ascii_lowercase();
                spec.label.to_ascii_lowercase().contains(&normalized_query)
                    || spec
                        .category
                        .label()
                        .to_ascii_lowercase()
                        .contains(&normalized_query)
                    || formatted.contains(&normalized_query)
            })
            .collect();

        let mut root = v_flex().gap_3().w_full().child(
            h_flex()
                .w_full()
                .gap_2()
                .items_center()
                .justify_between()
                .child(
                    div().flex_1().child(
                        Input::new(&self.search_input)
                            .small()
                            .prefix(OxideIcon::Search.icon().small()),
                    ),
                )
                .child(
                    Button::new("shortcuts-reset-all")
                        .outline()
                        .small()
                        .disabled(!has_customizations)
                        .label("Reset all shortcuts")
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.shortcuts.reset_all(cx);
                        })),
                ),
        );

        for category in CATEGORIES {
            let actions: Vec<&'static ShortcutSpec> = filtered
                .iter()
                .copied()
                .filter(|spec| spec.category == category)
                .collect();
            if actions.is_empty() {
                continue;
            }

            let mut card = setting_card(cx);
            for (idx, &spec) in actions.iter().enumerate() {
                let binding = self.overrides.effective(spec.id);
                let is_recording = self.recording_id == Some(spec.id);
                let is_custom = self.overrides.is_customized(spec.id);
                let dupe_ids = duplicates.get(&spec.id).cloned().unwrap_or_default();
                let terminal_conflict = !binding.is_empty()
                    && ShortcutOverrides::is_terminal_control_binding(binding)
                    && (is_custom || !spec.code_scoped);

                let mut label_col = v_flex().gap_1().flex_1().min_w_0().child(
                    div()
                        .text_sm()
                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                        .text_color(tokens.fg)
                        .child(spec.label),
                );

                if !dupe_ids.is_empty() || terminal_conflict {
                    let mut warnings = v_flex().gap_0p5();
                    if !dupe_ids.is_empty() {
                        let names: Vec<&str> = dupe_ids
                            .iter()
                            .filter_map(|id| labels_by_id.get(id).copied())
                            .collect();
                        warnings = warnings.child(
                            div()
                                .text_xs()
                                .text_color(tokens.warning)
                                .child(format!("Also assigned to {}", names.join(", "))),
                        );
                    }
                    if terminal_conflict {
                        warnings = warnings.child(
                            div()
                                .text_xs()
                                .text_color(tokens.warning)
                                .child("Conflicts with Terminal control key"),
                        );
                    }
                    label_col = label_col.child(warnings);
                }

                let action_id = spec.id;
                let mut record_btn =
                    Button::new(ElementId::from(format!("shortcut-{idx}-{}", spec.label)))
                        .small()
                        .on_click(cx.listener(move |view, _, window, cx| {
                            view.shortcuts.recording_id =
                                if view.shortcuts.recording_id == Some(action_id) {
                                    None
                                } else {
                                    Some(action_id)
                                };
                            view.focus_handle.focus(window, cx);
                            cx.notify();
                        }));

                if is_recording {
                    record_btn = record_btn.primary().label("Press keys…");
                } else {
                    record_btn = record_btn.outline();
                    let display = ShortcutOverrides::format_display(binding);
                    if binding.trim().is_empty() {
                        record_btn = record_btn.label("Unassigned");
                    } else {
                        record_btn = record_btn.child(KeyCap::new(SharedString::from(display)));
                    }
                }

                let mut controls = h_flex().gap_2().items_center().child(record_btn);
                if is_custom {
                    controls = controls.child(
                        Button::new(ElementId::from(format!(
                            "shortcut-reset-{idx}-{}",
                            spec.label
                        )))
                        .ghost()
                        .small()
                        .label("Reset")
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.shortcuts.recording_id = None;
                            view.shortcuts.set_binding(
                                action_id,
                                spec.default_binding.to_string(),
                                cx,
                            );
                        })),
                    );
                }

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
                row = row.child(label_col).child(controls);
                card = card.child(row);
            }

            root = root.child(group_title(category.label(), cx)).child(card);
        }

        if filtered.is_empty() {
            root = root.child(
                div()
                    .text_xs()
                    .text_color(tokens.fg_muted)
                    .py_4()
                    .child(format!("No shortcuts match \"{}\".", self.query)),
            );
        }

        root
    }
}

/// Converts a GPUI [`Keystroke`] into a canonical Oxide shortcut binding (e.g. `"Mod+Shift+O"`),
/// returning `None` if only modifier keys were pressed.
pub fn keystroke_to_binding(ks: &Keystroke) -> Option<String> {
    let key = normalize_key_name(&ks.key)?;
    let mut parts: Vec<String> = Vec::new();
    let is_mac = cfg!(target_os = "macos");

    if ks.modifiers.platform {
        parts.push(if is_mac { "Mod" } else { "Meta" }.to_string());
    }
    if ks.modifiers.control {
        parts.push(if is_mac { "Ctrl" } else { "Mod" }.to_string());
    }
    if ks.modifiers.alt {
        parts.push("Alt".to_string());
    }
    if ks.modifiers.shift {
        parts.push("Shift".to_string());
    }

    // Require at least one non-shift modifier for printable keys, or allow function/special keys.
    let has_primary_mod = ks.modifiers.platform || ks.modifiers.control || ks.modifiers.alt;
    if !has_primary_mod && !is_special_unmodified_key(&key) {
        return None;
    }

    parts.push(key);
    Some(parts.join("+"))
}

fn is_special_unmodified_key(key: &str) -> bool {
    matches!(key, "PageUp" | "PageDown" | "Enter" | "Escape")
        || (key.starts_with('F') && key[1..].parse::<u8>().is_ok_and(|n| (1..=12).contains(&n)))
}

fn normalize_key_name(raw: &str) -> Option<String> {
    let lower = raw.trim().to_ascii_lowercase();
    if lower.is_empty()
        || matches!(
            lower.as_str(),
            "control" | "ctrl" | "shift" | "alt" | "meta" | "super" | "cmd" | "platform"
        )
    {
        return None;
    }
    let normalized = match lower.as_str() {
        "pageup" | "page_up" => "PageUp".to_string(),
        "pagedown" | "page_down" => "PageDown".to_string(),
        "enter" | "return" => "Enter".to_string(),
        "escape" | "esc" => "Escape".to_string(),
        "space" | " " => "Space".to_string(),
        s if s.len() == 1 && s.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) => {
            s.to_ascii_uppercase()
        }
        other => other.to_string(),
    };
    Some(normalized)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::Modifiers;

    #[test]
    fn keystroke_records_mod_shift_o() {
        let ks = Keystroke {
            modifiers: Modifiers {
                control: !cfg!(target_os = "macos"),
                platform: cfg!(target_os = "macos"),
                shift: true,
                alt: false,
                function: false,
            },
            key: "o".to_string(),
            key_char: None,
        };
        assert_eq!(keystroke_to_binding(&ks), Some("Mod+Shift+O".to_string()));
    }

    #[test]
    fn bare_modifier_or_plain_letter_is_ignored() {
        let shift_only = Keystroke {
            modifiers: Modifiers {
                shift: true,
                ..Default::default()
            },
            key: "shift".to_string(),
            key_char: None,
        };
        assert_eq!(keystroke_to_binding(&shift_only), None);

        let plain_a = Keystroke {
            modifiers: Modifiers::default(),
            key: "a".to_string(),
            key_char: None,
        };
        assert_eq!(keystroke_to_binding(&plain_a), None);
    }

    #[test]
    fn detects_duplicates_and_terminal_conflicts() {
        let mut overrides = ShortcutOverrides::default();
        overrides.set(ShortcutActionId::NewTerminal, "Mod+,".to_string());
        let dupes = overrides.find_duplicates();
        assert!(dupes.contains_key(&ShortcutActionId::NewTerminal));
        assert!(dupes.contains_key(&ShortcutActionId::OpenSettings));

        assert!(ShortcutOverrides::is_terminal_control_binding("Ctrl+C"));
        assert!(ShortcutOverrides::is_terminal_control_binding("Escape"));
        assert!(!ShortcutOverrides::is_terminal_control_binding(
            "Mod+Shift+O"
        ));
    }
}
