use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::list::ListItem;
use gpui_kit::component::menu::PopupMenuItem;
use gpui_kit::component::tree::{Tree, TreeEntry, TreeEvent, TreeItem, TreeState};
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, ClipboardItem, Context, ElementId, Entity, EventEmitter, FocusHandle,
    Focusable, InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Task, Window, div, px,
};
use oxide_core::{Core, FileEntry, diag};
use oxide_theme::{
    EmptyState, ErrorBanner, FileDragPayload, LoadingSkeleton, OpenFileRequest, OxideIcon,
    OxideTokens, PANEL_BAR_HEIGHT, SkeletonKind,
};

use crate::FilesPanelEvent;

/// Tree-backed Files view for a Project checkout.
pub struct FilesPanel {
    core: Arc<Core>,
    project_id: u32,
    project_root: String,
    focus_handle: FocusHandle,
    tree_state: Entity<TreeState>,
    children_cache: HashMap<String, Vec<FileEntry>>,
    expanded_dirs: HashSet<String>,
    loading: bool,
    error: Option<SharedString>,
    creating_file: bool,
    new_file_input: Entity<InputState>,
    load_task: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<FilesPanelEvent> for FilesPanel {}

impl Focusable for FilesPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl FilesPanel {
    pub fn new(
        core: Arc<Core>,
        project_id: u32,
        project_root: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        let tree_state = cx.new(|cx| TreeState::new(cx));
        let new_file_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("path/to/new_file.rs"));

        let tree_sub =
            cx.subscribe_in(
                &tree_state,
                window,
                |this, _, event: &TreeEvent, _, cx| match event {
                    TreeEvent::Expanded(id) => {
                        let path = id.to_string();
                        this.expanded_dirs.insert(path.clone());
                        if !this.children_cache.contains_key(&path) {
                            this.load_directory(path, cx);
                        }
                    }
                    TreeEvent::Collapsed(id) => {
                        this.expanded_dirs.remove(id.as_ref());
                    }
                },
            );

        let input_sub = cx.subscribe_in(
            &new_file_input,
            window,
            |this, state, event: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    let path = state.read(cx).value().trim().to_string();
                    if !path.is_empty() {
                        this.submit_new_file(path, window, cx);
                    }
                }
            },
        );

        let mut panel = Self {
            core,
            project_id,
            project_root,
            focus_handle,
            tree_state,
            children_cache: HashMap::new(),
            expanded_dirs: HashSet::new(),
            loading: true,
            error: None,
            creating_file: false,
            new_file_input,
            load_task: Task::ready(()),
            _subscriptions: vec![tree_sub, input_sub],
        };
        panel.refresh(window, cx);
        panel
    }

    pub fn refresh(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.loading = true;
        self.error = None;
        self.children_cache.clear();
        cx.notify();

        let core = Arc::clone(&self.core);
        let project_id = self.project_id;
        let expanded: Vec<String> = self.expanded_dirs.iter().cloned().collect();

        self.load_task = cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let root = core.list_dir(project_id, "")?;
                    let mut extra = Vec::new();
                    for dir in expanded {
                        if let Ok(children) = core.list_dir(project_id, &dir) {
                            extra.push((dir, children));
                        }
                    }
                    Ok::<_, oxide_core::Error>((root, extra))
                })
                .await;

            diag::best_effort(
                "files refresh update",
                this.update(cx, |this, cx| {
                    this.loading = false;
                    match result {
                        Ok((root_entries, extra)) => {
                            this.children_cache.insert(String::new(), root_entries);
                            for (dir, children) in extra {
                                this.children_cache.insert(dir, children);
                            }
                            this.rebuild_tree(cx);
                        }
                        Err(err) => {
                            let msg: SharedString = err.to_string().into();
                            this.error = Some(msg.clone());
                            cx.emit(FilesPanelEvent::Error(msg));
                        }
                    }
                    cx.notify();
                }),
            );
        });
    }

    fn load_directory(&mut self, dir_path: String, cx: &mut Context<Self>) {
        let core = Arc::clone(&self.core);
        let project_id = self.project_id;

        cx.spawn(async move |this, cx| {
            let dir_for_bg = dir_path.clone();
            let result = cx
                .background_executor()
                .spawn(async move { core.list_dir(project_id, &dir_for_bg) })
                .await;

            diag::best_effort(
                "files load_directory update",
                this.update(cx, |this, cx| {
                    match result {
                        Ok(entries) => {
                            this.children_cache.insert(dir_path, entries);
                            this.rebuild_tree(cx);
                        }
                        Err(err) => {
                            let msg: SharedString = err.to_string().into();
                            this.error = Some(msg.clone());
                            cx.emit(FilesPanelEvent::Error(msg));
                        }
                    }
                    cx.notify();
                }),
            );
        })
        .detach();
    }

    fn rebuild_tree(&mut self, cx: &mut Context<Self>) {
        let root_entries = self.children_cache.get("").cloned().unwrap_or_default();
        let items: Vec<TreeItem> = root_entries
            .into_iter()
            .map(|entry| self.build_tree_item(&entry))
            .collect();
        self.tree_state.update(cx, |state, cx| {
            state.set_items(items, cx);
        });
    }

    fn build_tree_item(&self, entry: &FileEntry) -> TreeItem {
        let item = TreeItem::new(entry.path.clone(), entry.name.clone());
        if !entry.is_dir {
            return item;
        }
        let expanded = self.expanded_dirs.contains(&entry.path);
        let children = match self.children_cache.get(&entry.path) {
            Some(entries) if !entries.is_empty() => entries
                .iter()
                .map(|child| self.build_tree_item(child))
                .collect(),
            Some(_) => Vec::new(),
            None => vec![
                TreeItem::new(format!("__placeholder__:{}", entry.path), "Loading…").disabled(true),
            ],
        };
        item.expanded(expanded).children(children)
    }

    fn start_new_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.creating_file = true;
        self.new_file_input.update(cx, |input, cx| {
            input.set_value("", window, cx);
            input.focus_handle(cx).focus(window, cx);
        });
        cx.notify();
    }

    fn submit_new_file(
        &mut self,
        relative_path: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let core = Arc::clone(&self.core);
        let project_id = self.project_id;
        let path_for_bg = relative_path.clone();

        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { core.create_file(project_id, &path_for_bg) })
                .await;

            diag::best_effort(
                "files create_file update",
                this.update_in(cx, |this, window, cx| {
                    match result {
                        Ok(()) => {
                            this.creating_file = false;
                            this.refresh(window, cx);
                            cx.emit(FilesPanelEvent::OpenFile(OpenFileRequest {
                                project_id,
                                path: relative_path,
                                preview: false,
                            }));
                        }
                        Err(err) => {
                            let msg: SharedString = err.to_string().into();
                            this.error = Some(msg.clone());
                            cx.emit(FilesPanelEvent::Error(msg));
                        }
                    }
                    cx.notify();
                }),
            );
        })
        .detach();
    }

    fn open_entry(&self, path: String, preview: bool, cx: &mut Context<Self>) {
        if path.starts_with("__placeholder__:") {
            return;
        }
        cx.emit(FilesPanelEvent::OpenFile(OpenFileRequest {
            project_id: self.project_id,
            path,
            preview,
        }));
    }
}

impl Render for FilesPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = OxideTokens::global(cx);
        let project_id = self.project_id;
        let project_root = self.project_root.clone();
        let panel_entity = cx.entity();
        let tree_entity = self.tree_state.clone();
        let is_empty = self.children_cache.get("").is_some_and(Vec::is_empty);

        v_flex()
            .track_focus(&self.focus_handle)
            .size_full()
            .bg(tokens.surface)
            .on_key_down(cx.listener(|this, ev: &gpui_kit::KeyDownEvent, _, cx| {
                if ev.keystroke.key == "enter"
                    && let Some(entry) = this.tree_state.read(cx).selected_entry().cloned()
                    && !entry.is_folder()
                {
                    this.open_entry(entry.item().id.to_string(), false, cx);
                }
            }))
            .child(
                h_flex()
                    .w_full()
                    .h(px(PANEL_BAR_HEIGHT))
                    .px_3()
                    .items_center()
                    .justify_between()
                    .border_b_1()
                    .border_color(tokens.border)
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .text_color(tokens.fg)
                            .child("Files"),
                    )
                    .child(
                        h_flex()
                            .gap_1()
                            .child(
                                Button::new("files-new-file")
                                    .ghost()
                                    .xsmall()
                                    .icon(OxideIcon::Add.lucide())
                                    .tooltip("New File")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.start_new_file(window, cx);
                                    })),
                            )
                            .child(
                                Button::new("files-refresh")
                                    .ghost()
                                    .xsmall()
                                    .icon(OxideIcon::Refresh.lucide())
                                    .tooltip("Refresh")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.refresh(window, cx);
                                    })),
                            ),
                    ),
            )
            .when_some(self.error.clone(), |this, err| {
                this.child(
                    ErrorBanner::new("files-error-banner", err).on_dismiss(cx.listener(
                        |this, _, _, cx| {
                            this.error = None;
                            cx.notify();
                        },
                    )),
                )
            })
            .when(self.creating_file, |this| {
                this.child(
                    h_flex()
                        .w_full()
                        .px_2()
                        .py_1p5()
                        .gap_1p5()
                        .items_center()
                        .border_b_1()
                        .border_color(tokens.border)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(Input::new(&self.new_file_input).xsmall()),
                        )
                        .child(
                            Button::new("files-new-cancel")
                                .ghost()
                                .xsmall()
                                .icon(OxideIcon::Close.lucide())
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.creating_file = false;
                                    cx.notify();
                                })),
                        ),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .when(self.loading && self.children_cache.is_empty(), |this| {
                        this.child(LoadingSkeleton::new(SkeletonKind::Tree))
                    })
                    .when(!self.loading && is_empty && self.error.is_none(), |this| {
                        this.child(
                            EmptyState::new("No files in this folder")
                                .icon(OxideIcon::Files)
                                .description("Create a file or refresh to inspect the checkout.")
                                .action(
                                    Button::new("files-empty-new")
                                        .outline()
                                        .small()
                                        .label("New File")
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.start_new_file(window, cx);
                                        })),
                                ),
                        )
                    })
                    .when(!is_empty, |this| {
                        let panel_for_render = panel_entity.clone();
                        let panel_for_menu = panel_entity.clone();
                        let root_for_render = project_root.clone();
                        let root_for_menu = project_root.clone();
                        let tree_for_menu = tree_entity.clone();

                        this.child(
                            Tree::new(
                                &self.tree_state,
                                move |ix, entry: &TreeEntry, selected, _, cx| {
                                    let tokens = OxideTokens::global(cx);
                                    let rel_path = entry.item().id.to_string();
                                    let is_dir = entry.is_folder();
                                    let is_expanded = entry.is_expanded();
                                    let abs_path = Path::new(&root_for_render)
                                        .join(&rel_path)
                                        .to_string_lossy()
                                        .into_owned();
                                    let panel_for_click = panel_for_render.clone();
                                    let path_for_click = rel_path.clone();
                                    let drag_payload = FileDragPayload {
                                        project_id,
                                        relative_path: rel_path.clone(),
                                        absolute_path: abs_path,
                                        is_dir,
                                    };
                                    let drag_label = entry.item().label.clone();

                                    let icon = if is_dir {
                                        if is_expanded {
                                            OxideIcon::FolderOpen
                                        } else {
                                            OxideIcon::Folder
                                        }
                                    } else {
                                        OxideIcon::File
                                    };

                                    ListItem::new(ElementId::Name(SharedString::from(format!(
                                        "file-row-{rel_path}"
                                    ))))
                                    .pl(px(8.0 + entry.depth() as f32 * 14.0))
                                    .pr_2()
                                    .py_1()
                                    .selected(selected)
                                    .on_click(move |ev, _, cx| {
                                        if !is_dir {
                                            let preview = ev.click_count() < 2;
                                            panel_for_click.update(cx, |panel, cx| {
                                                panel.open_entry(
                                                    path_for_click.clone(),
                                                    preview,
                                                    cx,
                                                );
                                            });
                                        }
                                    })
                                    .child(
                                        h_flex()
                                            .id(ElementId::Name(SharedString::from(format!(
                                                "file-drag-{rel_path}"
                                            ))))
                                            .w_full()
                                            .gap_1p5()
                                            .items_center()
                                            .min_w_0()
                                            .on_drag(drag_payload, move |_, _, _, cx| {
                                                let label = drag_label.clone();
                                                cx.new(|_| DragGhost { label })
                                            })
                                            .when(is_dir, |row| {
                                                let chevron = if is_expanded {
                                                    OxideIcon::ChevronDown
                                                } else {
                                                    OxideIcon::ChevronRight
                                                };
                                                row.child(
                                                    chevron
                                                        .icon()
                                                        .xsmall()
                                                        .text_color(tokens.fg_muted),
                                                )
                                            })
                                            .child(icon.icon().xsmall().text_color(if is_dir {
                                                tokens.accent_text
                                            } else {
                                                tokens.fg_muted
                                            }))
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .text_xs()
                                                    .text_color(tokens.fg)
                                                    .truncate()
                                                    .child(entry.item().label.clone()),
                                            ),
                                    )
                                    .when(ix == usize::MAX, |item| item)
                                },
                            )
                            .context_menu(
                                move |ix, entry, menu, _, _| {
                                    let rel_path = entry.item().id.to_string();
                                    let is_dir = entry.is_folder();
                                    let is_expanded = entry.is_expanded();
                                    let abs_path = Path::new(&root_for_menu)
                                        .join(&rel_path)
                                        .to_string_lossy()
                                        .into_owned();

                                    let menu = if is_dir {
                                        let tree_toggle = tree_for_menu.clone();
                                        let id = entry.item().id.clone();
                                        let label = if is_expanded { "Collapse" } else { "Expand" };
                                        menu.item(
                                            PopupMenuItem::new(label)
                                                .icon(OxideIcon::Folder.lucide())
                                                .on_click(move |_, _, cx| {
                                                    tree_toggle.update(cx, |_, cx| {
                                                        if is_expanded {
                                                            cx.emit(TreeEvent::Collapsed(
                                                                id.clone(),
                                                            ));
                                                        } else {
                                                            cx.emit(TreeEvent::Expanded(
                                                                id.clone(),
                                                            ));
                                                        }
                                                        let _ = ix;
                                                        cx.notify();
                                                    });
                                                }),
                                        )
                                    } else {
                                        let panel_open = panel_for_menu.clone();
                                        let path_open = rel_path;
                                        menu.item(
                                            PopupMenuItem::new("Open in Code")
                                                .icon(OxideIcon::Code.lucide())
                                                .on_click(move |_, _, cx| {
                                                    panel_open.update(cx, |panel, cx| {
                                                        panel.open_entry(
                                                            path_open.clone(),
                                                            false,
                                                            cx,
                                                        );
                                                    });
                                                }),
                                        )
                                    };

                                    let panel_reveal = panel_for_menu.clone();
                                    menu.separator()
                                        .item(
                                            PopupMenuItem::new("Copy path")
                                                .icon(OxideIcon::Copy.lucide())
                                                .on_click(move |_, _, cx| {
                                                    cx.write_to_clipboard(
                                                        ClipboardItem::new_string(abs_path.clone()),
                                                    );
                                                }),
                                        )
                                        .item(
                                            PopupMenuItem::new("Reveal in file manager")
                                                .icon(OxideIcon::ExternalLink.lucide())
                                                .on_click(move |_, _, cx| {
                                                    panel_reveal.update(cx, |_, cx| {
                                                        cx.emit(FilesPanelEvent::RevealInFinder(
                                                            project_id,
                                                        ));
                                                    });
                                                }),
                                        )
                                },
                            ),
                        )
                    }),
            )
    }
}

struct DragGhost {
    label: SharedString,
}

impl Render for DragGhost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = OxideTokens::global(cx);
        div()
            .px_2()
            .py_1()
            .rounded(px(6.0))
            .bg(tokens.elevated)
            .border_1()
            .border_color(tokens.border_focused)
            .text_xs()
            .text_color(tokens.fg)
            .child(self.label.clone())
    }
}
