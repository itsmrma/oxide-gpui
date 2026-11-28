use std::sync::Arc;

use gpui_kit::component::button::Button;
use gpui_kit::component::select::{SearchableVec, Select, SelectEvent, SelectState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::{
    Context, Entity, IntoElement, ParentElement as _, SharedString, Styled as _, Subscription,
    Window, div, px,
};
use oxide_core::Core;
use oxide_theme::OxideTokens;

use crate::SettingsEvent;
use crate::code_settings::{
    AutoIndent, CodeEditorSettings, CursorBlinking, CursorStyle, LINE_HEIGHT_OPTIONS, LineNumbers,
    RenderWhitespace, TAB_SIZE_OPTIONS, WordWrap, line_height_label,
};
use crate::settings_view::SettingsView;
use crate::ui_helpers::{SelectOption, build_select_state, group_title, setting_card, setting_row};

pub struct CodeSectionState {
    core: Arc<Core>,
    settings: CodeEditorSettings,
    tab_size: Entity<SelectState<SearchableVec<SelectOption<u8>>>>,
    word_wrap: Entity<SelectState<SearchableVec<SelectOption<WordWrap>>>>,
    line_numbers: Entity<SelectState<SearchableVec<SelectOption<LineNumbers>>>>,
    render_whitespace: Entity<SelectState<SearchableVec<SelectOption<RenderWhitespace>>>>,
    line_height: Entity<SelectState<SearchableVec<SelectOption<u16>>>>,
    auto_indent: Entity<SelectState<SearchableVec<SelectOption<AutoIndent>>>>,
    cursor_style: Entity<SelectState<SearchableVec<SelectOption<CursorStyle>>>>,
    cursor_blinking: Entity<SelectState<SearchableVec<SelectOption<CursorBlinking>>>>,
}

impl CodeSectionState {
    pub fn new(
        core: Arc<Core>,
        window: &mut Window,
        cx: &mut Context<SettingsView>,
        subscriptions: &mut Vec<Subscription>,
    ) -> Self {
        let settings = CodeEditorSettings::load(&core);

        let tab_size = build_select_state(
            TAB_SIZE_OPTIONS
                .iter()
                .map(|&s| SelectOption::new(s, format!("{s} spaces")))
                .collect(),
            &settings.tab_size,
            window,
            cx,
        );
        let word_wrap = build_select_state(
            WordWrap::ALL
                .iter()
                .map(|&w| SelectOption::new(w, w.label()))
                .collect(),
            &settings.word_wrap,
            window,
            cx,
        );
        let line_numbers = build_select_state(
            LineNumbers::ALL
                .iter()
                .map(|&l| SelectOption::new(l, l.label()))
                .collect(),
            &settings.line_numbers,
            window,
            cx,
        );
        let render_whitespace = build_select_state(
            RenderWhitespace::ALL
                .iter()
                .map(|&r| SelectOption::new(r, r.label()))
                .collect(),
            &settings.render_whitespace,
            window,
            cx,
        );
        let line_height = build_select_state(
            LINE_HEIGHT_OPTIONS
                .iter()
                .map(|&h| SelectOption::new(h, line_height_label(h)))
                .collect(),
            &settings.line_height_tenths(),
            window,
            cx,
        );
        let auto_indent = build_select_state(
            AutoIndent::ALL
                .iter()
                .map(|&a| SelectOption::new(a, a.label()))
                .collect(),
            &settings.auto_indent,
            window,
            cx,
        );
        let cursor_style = build_select_state(
            CursorStyle::ALL
                .iter()
                .map(|&c| SelectOption::new(c, c.label()))
                .collect(),
            &settings.cursor_style,
            window,
            cx,
        );
        let cursor_blinking = build_select_state(
            CursorBlinking::ALL
                .iter()
                .map(|&b| SelectOption::new(b, b.label()))
                .collect(),
            &settings.cursor_blinking,
            window,
            cx,
        );

        subscriptions.push(cx.subscribe_in(
            &tab_size,
            window,
            |view, _, ev: &SelectEvent<SearchableVec<SelectOption<u8>>>, _, cx| {
                if let SelectEvent::Confirm(Some(v)) = ev {
                    view.code.update_with(cx, |s| s.tab_size = *v);
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &word_wrap,
            window,
            |view, _, ev: &SelectEvent<SearchableVec<SelectOption<WordWrap>>>, _, cx| {
                if let SelectEvent::Confirm(Some(v)) = ev {
                    view.code.update_with(cx, |s| s.word_wrap = *v);
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &line_numbers,
            window,
            |view, _, ev: &SelectEvent<SearchableVec<SelectOption<LineNumbers>>>, _, cx| {
                if let SelectEvent::Confirm(Some(v)) = ev {
                    view.code.update_with(cx, |s| s.line_numbers = *v);
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &render_whitespace,
            window,
            |view, _, ev: &SelectEvent<SearchableVec<SelectOption<RenderWhitespace>>>, _, cx| {
                if let SelectEvent::Confirm(Some(v)) = ev {
                    view.code.update_with(cx, |s| s.render_whitespace = *v);
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &line_height,
            window,
            |view, _, ev: &SelectEvent<SearchableVec<SelectOption<u16>>>, _, cx| {
                if let SelectEvent::Confirm(Some(v)) = ev {
                    view.code.update_with(cx, |s| s.set_line_height_tenths(*v));
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &auto_indent,
            window,
            |view, _, ev: &SelectEvent<SearchableVec<SelectOption<AutoIndent>>>, _, cx| {
                if let SelectEvent::Confirm(Some(v)) = ev {
                    view.code.update_with(cx, |s| s.auto_indent = *v);
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &cursor_style,
            window,
            |view, _, ev: &SelectEvent<SearchableVec<SelectOption<CursorStyle>>>, _, cx| {
                if let SelectEvent::Confirm(Some(v)) = ev {
                    view.code.update_with(cx, |s| s.cursor_style = *v);
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &cursor_blinking,
            window,
            |view, _, ev: &SelectEvent<SearchableVec<SelectOption<CursorBlinking>>>, _, cx| {
                if let SelectEvent::Confirm(Some(v)) = ev {
                    view.code.update_with(cx, |s| s.cursor_blinking = *v);
                }
            },
        ));

        Self {
            core,
            settings,
            tab_size,
            word_wrap,
            line_numbers,
            render_whitespace,
            line_height,
            auto_indent,
            cursor_style,
            cursor_blinking,
        }
    }

    fn update_with(
        &mut self,
        cx: &mut Context<SettingsView>,
        mutate: impl FnOnce(&mut CodeEditorSettings),
    ) {
        let mut next = self.settings.clone();
        mutate(&mut next);
        self.settings = next.normalized();
        let core = Arc::clone(&self.core);
        let snapshot = self.settings.clone();
        cx.background_executor()
            .spawn(async move {
                let _ = snapshot.save(&core);
            })
            .detach();
        cx.emit(SettingsEvent::CodeSettingsUpdated);
        cx.notify();
    }

    fn restore_defaults(&mut self, window: &mut Window, cx: &mut Context<SettingsView>) {
        let defaults = CodeEditorSettings::default();
        self.settings = defaults.clone();
        let core = Arc::clone(&self.core);
        cx.background_executor()
            .spawn(async move {
                let _ = CodeEditorSettings::reset(&core);
            })
            .detach();

        self.tab_size.update(cx, |s, cx| {
            s.set_selected_value(&defaults.tab_size, window, cx)
        });
        self.word_wrap.update(cx, |s, cx| {
            s.set_selected_value(&defaults.word_wrap, window, cx)
        });
        self.line_numbers.update(cx, |s, cx| {
            s.set_selected_value(&defaults.line_numbers, window, cx)
        });
        self.render_whitespace.update(cx, |s, cx| {
            s.set_selected_value(&defaults.render_whitespace, window, cx)
        });
        let lh = defaults.line_height_tenths();
        self.line_height
            .update(cx, |s, cx| s.set_selected_value(&lh, window, cx));
        self.auto_indent.update(cx, |s, cx| {
            s.set_selected_value(&defaults.auto_indent, window, cx)
        });
        self.cursor_style.update(cx, |s, cx| {
            s.set_selected_value(&defaults.cursor_style, window, cx)
        });
        self.cursor_blinking.update(cx, |s, cx| {
            s.set_selected_value(&defaults.cursor_blinking, window, cx)
        });

        cx.emit(SettingsEvent::CodeSettingsUpdated);
        cx.notify();
    }

    pub fn render(&self, cx: &mut Context<SettingsView>) -> impl IntoElement {
        let tokens = OxideTokens::global(cx);
        let is_default = self.settings == CodeEditorSettings::default();

        // 1. Indentation
        let indent_card = setting_card(cx)
            .child(setting_row(
                "Tab size",
                Some(SharedString::from("Number of spaces a tab equals.")),
                div()
                    .w(px(140.0))
                    .child(Select::new(&self.tab_size).small()),
                false,
                cx,
            ))
            .child(setting_row(
                "Insert spaces",
                Some(SharedString::from(
                    "Insert spaces instead of tab characters when pressing Tab.",
                )),
                Switch::new("code-insert-spaces")
                    .checked(self.settings.insert_spaces)
                    .accessibility_label("Insert spaces")
                    .on_change(cx.listener(|view, checked: &bool, _, cx| {
                        view.code.update_with(cx, |s| s.insert_spaces = *checked);
                    })),
                true,
                cx,
            ));

        // 2. Display
        let display_card = setting_card(cx)
            .child(setting_row(
                "Word wrap",
                Some(SharedString::from(
                    "Controls how long lines wrap in the editor.",
                )),
                div()
                    .w(px(140.0))
                    .child(Select::new(&self.word_wrap).small()),
                false,
                cx,
            ))
            .child(setting_row(
                "Line numbers",
                None,
                div()
                    .w(px(140.0))
                    .child(Select::new(&self.line_numbers).small()),
                true,
                cx,
            ))
            .child(setting_row(
                "Minimap",
                Some(SharedString::from(
                    "Show a condensed code overview along the right edge.",
                )),
                Switch::new("code-minimap")
                    .checked(self.settings.minimap)
                    .accessibility_label("Minimap")
                    .on_change(cx.listener(|view, checked: &bool, _, cx| {
                        view.code.update_with(cx, |s| s.minimap = *checked);
                    })),
                true,
                cx,
            ))
            .child(setting_row(
                "Sticky scroll",
                Some(SharedString::from(
                    "Pin enclosing scopes at the top of the editor while scrolling.",
                )),
                Switch::new("code-sticky-scroll")
                    .checked(self.settings.sticky_scroll)
                    .accessibility_label("Sticky scroll")
                    .on_change(cx.listener(|view, checked: &bool, _, cx| {
                        view.code.update_with(cx, |s| s.sticky_scroll = *checked);
                    })),
                true,
                cx,
            ))
            .child(setting_row(
                "Render whitespace",
                None,
                div()
                    .w(px(140.0))
                    .child(Select::new(&self.render_whitespace).small()),
                true,
                cx,
            ))
            .child(setting_row(
                "Bracket pair colorization",
                None,
                Switch::new("code-bracket-pair-colorization")
                    .checked(self.settings.bracket_pair_colorization)
                    .accessibility_label("Bracket pair colorization")
                    .on_change(cx.listener(|view, checked: &bool, _, cx| {
                        view.code
                            .update_with(cx, |s| s.bracket_pair_colorization = *checked);
                    })),
                true,
                cx,
            ))
            .child(setting_row(
                "Font ligatures",
                Some(SharedString::from(
                    "Enable OpenType ligatures when supported by the code font.",
                )),
                Switch::new("code-font-ligatures")
                    .checked(self.settings.font_ligatures)
                    .accessibility_label("Font ligatures")
                    .on_change(cx.listener(|view, checked: &bool, _, cx| {
                        view.code.update_with(cx, |s| s.font_ligatures = *checked);
                    })),
                true,
                cx,
            ))
            .child(setting_row(
                "Line height",
                None,
                div()
                    .w(px(140.0))
                    .child(Select::new(&self.line_height).small()),
                true,
                cx,
            ));

        // 3. Editing & scrolling
        let editing_card = setting_card(cx)
            .child(setting_row(
                "Auto-indent",
                None,
                div()
                    .w(px(140.0))
                    .child(Select::new(&self.auto_indent).small()),
                false,
                cx,
            ))
            .child(setting_row(
                "Format on paste",
                None,
                Switch::new("code-format-on-paste")
                    .checked(self.settings.format_on_paste)
                    .accessibility_label("Format on paste")
                    .on_change(cx.listener(|view, checked: &bool, _, cx| {
                        view.code.update_with(cx, |s| s.format_on_paste = *checked);
                    })),
                true,
                cx,
            ))
            .child(setting_row(
                "Smooth scrolling",
                None,
                Switch::new("code-smooth-scrolling")
                    .checked(self.settings.smooth_scrolling)
                    .accessibility_label("Smooth scrolling")
                    .on_change(cx.listener(|view, checked: &bool, _, cx| {
                        view.code.update_with(cx, |s| s.smooth_scrolling = *checked);
                    })),
                true,
                cx,
            ))
            .child(setting_row(
                "Scroll beyond last line",
                None,
                Switch::new("code-scroll-beyond-last-line")
                    .checked(self.settings.scroll_beyond_last_line)
                    .accessibility_label("Scroll beyond last line")
                    .on_change(cx.listener(|view, checked: &bool, _, cx| {
                        view.code
                            .update_with(cx, |s| s.scroll_beyond_last_line = *checked);
                    })),
                true,
                cx,
            ));

        // 4. Cursor + Restore defaults
        let cursor_card = setting_card(cx)
            .child(setting_row(
                "Cursor style",
                None,
                div()
                    .w(px(140.0))
                    .child(Select::new(&self.cursor_style).small()),
                false,
                cx,
            ))
            .child(setting_row(
                "Cursor blinking",
                None,
                div()
                    .w(px(140.0))
                    .child(Select::new(&self.cursor_blinking).small()),
                true,
                cx,
            ))
            .child(
                h_flex()
                    .w_full()
                    .px_4()
                    .py_3()
                    .border_t_1()
                    .border_color(tokens.border)
                    .justify_end()
                    .child(
                        Button::new("code-restore-defaults")
                            .outline()
                            .small()
                            .disabled(is_default)
                            .label("Restore defaults")
                            .on_click(cx.listener(|view, _, window, cx| {
                                view.code.restore_defaults(window, cx);
                            })),
                    ),
            );

        v_flex()
            .gap_3()
            .w_full()
            .child(group_title("Indentation", cx))
            .child(indent_card)
            .child(group_title("Display", cx))
            .child(display_card)
            .child(group_title("Editing & scrolling", cx))
            .child(editing_card)
            .child(group_title("Cursor", cx))
            .child(cursor_card)
    }
}
