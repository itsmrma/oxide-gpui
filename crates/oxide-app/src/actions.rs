use gpui_kit::{App, KeyBinding, Menu, MenuItem, OsAction};
use oxide_theme::{SHORTCUT_SPECS, ShortcutActionId, ShortcutOverrides};

gpui_kit::actions!(
    oxide,
    [
        OpenSettings,
        OpenProjectPalette,
        ToggleSidebar,
        ToggleTools,
        NewTerminal,
        CloseTerminal,
        PreviousTerminal,
        NextTerminal,
        OpenFiles,
        OpenIssues,
        OpenPullRequests,
        ToggleMaximizeHalf,
        SaveFile,
        SaveAllFiles,
        QuitApp,
        CloseWindow,
        Undo,
        Redo,
        Cut,
        Copy,
        Paste,
        SelectAll,
    ]
);

pub fn bind_all_shortcuts(overrides: &ShortcutOverrides, cx: &mut App) {
    let mut bindings = Vec::with_capacity(SHORTCUT_SPECS.len() + 2);
    for spec in SHORTCUT_SPECS {
        let effective = overrides.effective(spec.id);
        let Some(keystroke_owned) = ShortcutOverrides::to_gpui_keystroke(effective) else {
            continue;
        };
        let keystroke: &'static str = Box::leak(keystroke_owned.into_boxed_str());
        let context = if spec.code_scoped {
            Some("OxideCode")
        } else {
            None
        };
        match spec.id {
            ShortcutActionId::OpenSettings => {
                bindings.push(KeyBinding::new(keystroke, OpenSettings, context));
            }
            ShortcutActionId::OpenProjectPalette => {
                bindings.push(KeyBinding::new(keystroke, OpenProjectPalette, context));
            }
            ShortcutActionId::ToggleSidebar => {
                bindings.push(KeyBinding::new(keystroke, ToggleSidebar, context));
            }
            ShortcutActionId::ToggleTools => {
                bindings.push(KeyBinding::new(keystroke, ToggleTools, context));
            }
            ShortcutActionId::NewTerminal => {
                bindings.push(KeyBinding::new(keystroke, NewTerminal, context));
            }
            ShortcutActionId::CloseTerminal => {
                bindings.push(KeyBinding::new(keystroke, CloseTerminal, context));
            }
            ShortcutActionId::PreviousTerminal => {
                bindings.push(KeyBinding::new(keystroke, PreviousTerminal, context));
            }
            ShortcutActionId::NextTerminal => {
                bindings.push(KeyBinding::new(keystroke, NextTerminal, context));
            }
            ShortcutActionId::OpenFiles => {
                bindings.push(KeyBinding::new(keystroke, OpenFiles, context));
            }
            ShortcutActionId::OpenIssues => {
                bindings.push(KeyBinding::new(keystroke, OpenIssues, context));
            }
            ShortcutActionId::OpenPullRequests => {
                bindings.push(KeyBinding::new(keystroke, OpenPullRequests, context));
            }
            ShortcutActionId::ToggleMaximizeHalf => {
                bindings.push(KeyBinding::new(keystroke, ToggleMaximizeHalf, context));
            }
            ShortcutActionId::SaveFile => {
                bindings.push(KeyBinding::new(keystroke, SaveFile, context));
            }
            ShortcutActionId::SaveAllFiles => {
                bindings.push(KeyBinding::new(keystroke, SaveAllFiles, context));
            }
        }
    }

    let quit_key = if cfg!(target_os = "macos") {
        "cmd-q"
    } else {
        "ctrl-q"
    };
    bindings.push(KeyBinding::new(quit_key, QuitApp, None));

    cx.bind_keys(bindings);
    install_menus(cx);
}

pub fn install_menus(cx: &mut App) {
    cx.set_menus(vec![
        Menu {
            name: "Oxide".into(),
            items: vec![
                MenuItem::action("Settings…", OpenSettings),
                MenuItem::separator(),
                MenuItem::action("Quit Oxide", QuitApp),
            ],
            disabled: false,
        },
        Menu {
            name: "Edit".into(),
            items: vec![
                MenuItem::os_action("Undo", Undo, OsAction::Undo),
                MenuItem::os_action("Redo", Redo, OsAction::Redo),
                MenuItem::separator(),
                MenuItem::os_action("Cut", Cut, OsAction::Cut),
                MenuItem::os_action("Copy", Copy, OsAction::Copy),
                MenuItem::os_action("Paste", Paste, OsAction::Paste),
                MenuItem::os_action("Select All", SelectAll, OsAction::SelectAll),
            ],
            disabled: false,
        },
        Menu {
            name: "View".into(),
            items: vec![
                MenuItem::action("Toggle Sidebar", ToggleSidebar),
                MenuItem::action("Toggle Tools Dock", ToggleTools),
                MenuItem::separator(),
                MenuItem::action("Open Project Palette…", OpenProjectPalette),
                MenuItem::action("Files", OpenFiles),
                MenuItem::action("Issues", OpenIssues),
                MenuItem::action("Pull Requests", OpenPullRequests),
            ],
            disabled: false,
        },
    ]);
}
