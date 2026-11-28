use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Selectable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::{
    AnyElement, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _, px,
};
use oxide_theme::{OxideIcon, OxideTokens, PANEL_BAR_HEIGHT, PillVariant, StatusPill};

use crate::state::{SidebarView, WorkbenchState};

type Cb0<W> = Box<dyn Fn(&mut W, &mut Window, &mut Context<W>)>;
type Cb1<W> = Box<dyn Fn(&mut W, u32, &mut Window, &mut Context<W>)>;
type Cb2<W> = Box<dyn Fn(&mut W, u32, u32, &mut Window, &mut Context<W>)>;

pub struct SidebarCallbacks<W> {
    pub on_open_palette: Cb0<W>,
    pub on_select_project: Cb1<W>,
    pub on_open_files: Cb1<W>,
    pub on_new_terminal: Cb1<W>,
    pub on_close_project: Cb1<W>,
    pub on_select_terminal: Cb2<W>,
    pub on_close_terminal: Cb2<W>,
    pub on_back_to_terminals: Cb0<W>,
    pub on_toggle_settings: Cb0<W>,
}

pub fn render_sidebar<W: 'static>(
    state: &WorkbenchState,
    width: f32,
    files_panel: Option<AnyElement>,
    cb: SidebarCallbacks<W>,
    _entity: &Entity<W>,
    _window: &mut Window,
    cx: &mut Context<W>,
) -> AnyElement {
    let tokens = OxideTokens::global(cx).clone();
    let sidebar_bg = cx.theme().sidebar;
    let sidebar_border = cx.theme().sidebar_border;

    let body: AnyElement = match state.sidebar_view {
        SidebarView::Files(project_id) => {
            let project_name: SharedString = state
                .projects
                .iter()
                .find(|p| p.id == project_id)
                .map(|p| p.name.clone().into())
                .unwrap_or_else(|| "Project".into());
            let on_back = cb.on_back_to_terminals;
            v_flex()
                .flex_1()
                .min_h_0()
                .child(
                    div()
                        .h(px(PANEL_BAR_HEIGHT))
                        .px_2()
                        .border_b_1()
                        .border_color(sidebar_border)
                        .flex()
                        .items_center()
                        .child(
                            Button::new("sidebar-files-back")
                                .ghost()
                                .small()
                                .icon(OxideIcon::ArrowLeft.lucide())
                                .label(format!("{project_name} · Terminals"))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    on_back(this, window, cx);
                                })),
                        ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .when_some(files_panel, |el, panel| el.child(panel)),
                )
                .into_any_element()
        }
        SidebarView::Terminals => {
            let on_palette = cb.on_open_palette;
            let on_select_project = cb.on_select_project;
            let on_open_files = cb.on_open_files;
            let on_new_terminal = cb.on_new_terminal;
            let on_close_project = cb.on_close_project;
            let on_select_terminal = cb.on_select_terminal;
            let on_close_terminal = cb.on_close_terminal;

            let open_projects = state.open_projects();
            let mut list = v_flex().flex_1().min_h_0().overflow_y_scrollbar().py_1();

            if open_projects.is_empty() {
                list = list.child(
                    div()
                        .px_3()
                        .py_4()
                        .text_xs()
                        .text_color(tokens.fg_muted)
                        .child("No open Projects"),
                );
            } else {
                let on_select_project = std::rc::Rc::new(on_select_project);
                let on_open_files = std::rc::Rc::new(on_open_files);
                let on_new_terminal = std::rc::Rc::new(on_new_terminal);
                let on_close_project = std::rc::Rc::new(on_close_project);
                let on_select_terminal = std::rc::Rc::new(on_select_terminal);
                let on_close_terminal = std::rc::Rc::new(on_close_terminal);

                for project in open_projects {
                    let pid = project.id;
                    let is_selected = state.selected_project == Some(pid);
                    let is_expanded = state.expanded_projects.contains(&pid);
                    let group = state.terminals.get(&pid);
                    let term_count = group.map(|g| g.tabs.len()).unwrap_or(0);

                    let sp = on_select_project.clone();
                    let of = on_open_files.clone();
                    let nt = on_new_terminal.clone();
                    let cp = on_close_project.clone();

                    let mut node = v_flex().w_full().px_2().pt_0p5();
                    let row = h_flex()
                        .id(("project-row", pid as usize))
                        .relative()
                        .w_full()
                        .px_2()
                        .py_1p5()
                        .gap_1p5()
                        .rounded(px(6.0))
                        .items_center()
                        .justify_between()
                        .when(is_selected, |el| el.bg(tokens.element))
                        .hover(|el| el.bg(tokens.btn_hover))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            sp(this, pid, window, cx);
                        }))
                        .when(is_selected, |el| {
                            el.child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .top(px(6.0))
                                    .bottom(px(6.0))
                                    .w(px(3.0))
                                    .rounded_full()
                                    .bg(tokens.accent),
                            )
                        })
                        .child(
                            h_flex()
                                .gap_1p5()
                                .items_center()
                                .min_w_0()
                                .flex_1()
                                .child(OxideIcon::Project.icon().small().text_color(
                                    if is_selected {
                                        tokens.fg_bright
                                    } else {
                                        tokens.fg_muted
                                    },
                                ))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(if is_selected {
                                            gpui_kit::FontWeight::MEDIUM
                                        } else {
                                            gpui_kit::FontWeight::NORMAL
                                        })
                                        .text_color(if project.missing {
                                            tokens.fg_faint
                                        } else if is_selected {
                                            tokens.fg_bright
                                        } else {
                                            tokens.fg
                                        })
                                        .truncate()
                                        .child(project.name.clone()),
                                )
                                .when(project.missing, |el| {
                                    el.child(
                                        StatusPill::new("missing").variant(PillVariant::Warning),
                                    )
                                })
                                .when(!is_expanded && term_count > 0, |el| {
                                    el.child(
                                        div()
                                            .text_xs()
                                            .text_color(tokens.fg_faint)
                                            .child(format!("{term_count}")),
                                    )
                                }),
                        )
                        .child(
                            h_flex()
                                .gap_0p5()
                                .items_center()
                                .when(!project.missing, |el| {
                                    el.child(
                                        Button::new(("project-files", pid as usize))
                                            .ghost()
                                            .xsmall()
                                            .icon(OxideIcon::Files.lucide())
                                            .tooltip("Open Files")
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                cx.stop_propagation();
                                                of(this, pid, window, cx);
                                            })),
                                    )
                                    .child(
                                        Button::new(("project-new-term", pid as usize))
                                            .ghost()
                                            .xsmall()
                                            .icon(OxideIcon::Add.lucide())
                                            .tooltip("New terminal")
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                cx.stop_propagation();
                                                nt(this, pid, window, cx);
                                            })),
                                    )
                                })
                                .child(
                                    Button::new(("project-close", pid as usize))
                                        .ghost()
                                        .xsmall()
                                        .icon(OxideIcon::Close.lucide())
                                        .tooltip("Close project")
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            cx.stop_propagation();
                                            cp(this, pid, window, cx);
                                        })),
                                ),
                        );

                    node = node.child(row);

                    if is_expanded
                        && let Some(group) = group
                        && !group.tabs.is_empty()
                    {
                        let mut term_list = v_flex()
                            .ml(px(14.0))
                            .pl_2()
                            .my_0p5()
                            .gap_0p5()
                            .border_l_1()
                            .border_color(tokens.border);

                        for tab in &group.tabs {
                            let tid = tab.id;
                            let active_tab = is_selected && group.selected_id == Some(tid);
                            let st = on_select_terminal.clone();
                            let ct = on_close_terminal.clone();
                            let label: SharedString = tab
                                .running_program
                                .as_ref()
                                .filter(|_| !tab.custom_name)
                                .cloned()
                                .unwrap_or_else(|| tab.name.clone().into());

                            term_list = term_list.child(
                                h_flex()
                                    .id(("terminal-row", (pid as usize) * 10000 + tid as usize))
                                    .w_full()
                                    .min_h(px(28.0))
                                    .px_2()
                                    .py_1()
                                    .gap_1p5()
                                    .rounded(px(6.0))
                                    .items_center()
                                    .justify_between()
                                    .when(active_tab, |el| el.bg(tokens.element))
                                    .hover(|el| el.bg(tokens.btn_hover))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        st(this, pid, tid, window, cx);
                                    }))
                                    .child(
                                        h_flex()
                                            .gap_1p5()
                                            .items_center()
                                            .min_w_0()
                                            .flex_1()
                                            .child(OxideIcon::Terminal.icon().xsmall().text_color(
                                                if active_tab {
                                                    tokens.fg_bright
                                                } else {
                                                    tokens.fg_muted
                                                },
                                            ))
                                            .when(tab.running_program.is_some(), |el| {
                                                el.child(
                                                    div()
                                                        .size(px(6.0))
                                                        .rounded_full()
                                                        .bg(tokens.accent_text),
                                                )
                                            })
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(if active_tab {
                                                        tokens.fg_bright
                                                    } else {
                                                        tokens.fg
                                                    })
                                                    .truncate()
                                                    .child(label),
                                            ),
                                    )
                                    .child(
                                        Button::new((
                                            "terminal-close",
                                            (pid as usize) * 10000 + tid as usize,
                                        ))
                                        .ghost()
                                        .xsmall()
                                        .icon(OxideIcon::Close.lucide())
                                        .on_click(
                                            cx.listener(move |this, _, window, cx| {
                                                cx.stop_propagation();
                                                ct(this, pid, tid, window, cx);
                                            }),
                                        ),
                                    ),
                            );
                        }
                        node = node.child(term_list);
                    }

                    list = list.child(node);
                }
            }

            v_flex()
                .flex_1()
                .min_h_0()
                .child(
                    div().p_2().child(
                        Button::new("open-project-btn")
                            .w_full()
                            .small()
                            .icon(OxideIcon::Add.lucide())
                            .label("Open a Project")
                            .on_click(cx.listener(move |this, _, window, cx| {
                                on_palette(this, window, cx);
                            })),
                    ),
                )
                .child(list)
                .into_any_element()
        }
    };

    let on_settings = cb.on_toggle_settings;
    v_flex()
        .id("workspace-sidebar")
        .w(px(width))
        .h_full()
        .flex_none()
        .bg(sidebar_bg)
        .border_r_1()
        .border_color(sidebar_border)
        .child(body)
        .child(
            div()
                .h(px(PANEL_BAR_HEIGHT))
                .px_2()
                .border_t_1()
                .border_color(sidebar_border)
                .flex()
                .items_center()
                .child(
                    Button::new("sidebar-settings")
                        .w_full()
                        .ghost()
                        .small()
                        .selected(state.show_settings)
                        .icon(OxideIcon::Settings.lucide())
                        .label("Settings")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            on_settings(this, window, cx);
                        })),
                ),
        )
        .into_any_element()
}

use gpui_kit::component::scroll::ScrollableElement as _;
