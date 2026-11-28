//! Native GPUI application shell for Oxide.

pub mod actions;
pub mod layout;
mod shell_path;
mod sidebar;
pub mod state;
mod system;
mod titlebar;
mod workbench;

use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::component::TitleBar;
use gpui_kit::{AppContext as _, Bounds, WindowBounds, WindowOptions, px, size};
use oxide_core::{Core, diag};
use oxide_settings::NativeUpdater;
use oxide_theme::{
    AppStore, AppearanceSettings, ShortcutOverrides, WINDOW_DEFAULT_HEIGHT, WINDOW_DEFAULT_WIDTH,
    WINDOW_MIN_HEIGHT, WINDOW_MIN_WIDTH, apply_oxide_theme, storage_keys,
};

pub use workbench::OxideWorkbench;

fn oxide_home() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(".oxide")
}

pub fn run() {
    if cfg!(target_os = "macos") {
        shell_path::inherit_login_shell_path();
    }

    let core = match Core::open(oxide_home()) {
        Ok(core) => Arc::new(core),
        Err(error) => {
            eprintln!("failed to open Oxide home: {error}");
            return;
        }
    };
    core.set_system(Arc::new(system::HostSystem::new()));

    let app_core = Arc::clone(&core);
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            let appearance =
                AppStore::get_json::<AppearanceSettings>(&core, storage_keys::APPEARANCE)
                    .unwrap_or_default();
            apply_oxide_theme(&appearance, cx);

            let shortcuts = AppStore::get_json::<ShortcutOverrides>(&core, storage_keys::SHORTCUTS)
                .unwrap_or_default();
            actions::bind_all_shortcuts(&shortcuts, cx);

            let updater = NativeUpdater::new(Arc::clone(&core));
            updater.start_background_checks(cx);

            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(WINDOW_DEFAULT_WIDTH), px(WINDOW_DEFAULT_HEIGHT)),
                    cx,
                ))),
                window_min_size: Some(size(px(WINDOW_MIN_WIDTH), px(WINDOW_MIN_HEIGHT))),
                ..TitleBar::window_options()
            };

            let window_core = Arc::clone(&core);
            let window_updater = Arc::clone(&updater);
            diag::best_effort(
                "open_window",
                gpui_kit::open_window(options, cx, move |window, cx| {
                    cx.new(|cx| {
                        OxideWorkbench::new(
                            Arc::clone(&window_core),
                            Arc::clone(&window_updater),
                            window,
                            cx,
                        )
                    })
                }),
            );
        });

    app_core.quit();
}
