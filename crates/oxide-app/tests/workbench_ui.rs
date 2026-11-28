#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "headless GPUI UI integration tests"
)]

use std::sync::Arc;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AppContext as _, Bounds, Focusable as _, TestAppContext, WindowBounds, WindowOptions, px, size,
};
use oxide_app_lib::OxideWorkbench;
use oxide_app_lib::actions::bind_all_shortcuts;
use oxide_core::Core;
use oxide_settings::NativeUpdater;
use oxide_theme::{AppearanceSettings, ShortcutOverrides, apply_oxide_theme};

fn init_test_workbench(
    cx: &mut TestAppContext,
    width: f32,
) -> (
    tempfile::TempDir,
    Arc<Core>,
    gpui_kit::AnyWindowHandle,
    gpui_kit::Entity<OxideWorkbench>,
) {
    let tmp = tempfile::tempdir().unwrap();
    let core = Arc::new(Core::open(tmp.path().join(".oxide")).unwrap());
    let updater = NativeUpdater::new(Arc::clone(&core));

    cx.update(|cx| {
        gpui_kit::init(cx);
        apply_oxide_theme(&AppearanceSettings::default(), cx);
        bind_all_shortcuts(&ShortcutOverrides::default(), cx);
    });

    let win_core = Arc::clone(&core);
    let (handle, workbench) = cx.update(|cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    Default::default(),
                    size(px(width), px(800.0)),
                ))),
                ..Default::default()
            },
            cx,
            |window, cx| cx.new(|cx| OxideWorkbench::new(win_core, updater, window, cx)),
        )
        .expect("open test window")
    });

    (tmp, core, handle, workbench)
}

#[gpui_kit::test]
fn workbench_project_files_split_dock_and_quit_prompt(cx: &mut TestAppContext) {
    let (tmp, core, handle, workbench) = init_test_workbench(cx, 1280.0);
    let repo_dir = tmp.path().join("demo-repo");
    std::fs::create_dir_all(&repo_dir).unwrap();
    std::fs::write(repo_dir.join("main.rs"), "fn main() {}\n").unwrap();

    // Open a Project and verify Sidebar + active selection.
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        workbench.update(cx, |wb, cx| {
            wb.focus_handle(cx).focus(window, cx);
            wb.open_project_for_test(&repo_dir.to_string_lossy(), cx);
        });
        window.render_frame(cx);

        let wb = workbench.read(cx);
        assert_eq!(wb.state().open_projects().len(), 1);
        assert!(wb.state().selected_project.is_some());

        // Toggle sidebar & tools dock via keyboard shortcuts and titlebar controls.
        let toggle_sidebar_key = if cfg!(target_os = "macos") {
            "cmd-shift-b"
        } else {
            "ctrl-shift-b"
        };
        window.press(toggle_sidebar_key, cx);
        assert!(!workbench.read(cx).state().sidebar_visible);

        window.click("titlebar-show-sidebar", cx);
        window.click("titlebar-toggle-tools", cx);
        assert!(workbench.read(cx).state().sidebar_visible);
        assert!(workbench.read(cx).state().tools_visible);

        // Open Settings and Project Palette via actions.
        window.click("sidebar-settings", cx);
        assert!(workbench.read(cx).state().show_settings);

        window.click("sidebar-settings", cx);
        window.click("open-project-btn", cx);

        // Open a file -> Code half becomes active.
        workbench.update(cx, |wb, cx| {
            wb.open_file_in_active_project("main.rs", window, cx);
        });
        window.render_frame(cx);
        let pid = workbench.read(cx).state().selected_project.unwrap();
        assert!(workbench.read(cx).state().code_open_projects.contains(&pid));

        // Dirty editor triggers QuitDialog instead of exiting immediately.
        core.set_editor_dirty(format!("{pid}:main.rs"), true);
        let quit_key = if cfg!(target_os = "macos") {
            "cmd-q"
        } else {
            "ctrl-q"
        };
        window.press(quit_key, cx);
        assert!(window.try_find("quit-discard").is_some());
    })
    .unwrap();
}
