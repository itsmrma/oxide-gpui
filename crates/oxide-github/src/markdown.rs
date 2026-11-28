use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dialog::AlertDialog;
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::text::TextView;
use gpui_kit::component::{Disableable as _, Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::{
    Anchor, AnyElement, App, AppContext as _, ClickEvent, Context, ElementId, Entity, ImageSource,
    IntoElement, ParentElement as _, Render, RenderOnce, SharedString, SharedUri, Styled as _,
    Subscription, Window, div, px,
};
use oxide_core::{Core, LockExt as _, SignedImage};
use oxide_theme::{ExternalLinkRequest, OxideIcon, OxideTokens};

use crate::shared::open_link_with_callback;

/// Shared cache of GitHub image URLs -> resolved `data:` URLs (or `None` while in-flight / failed).
#[derive(Clone, Default)]
pub struct GithubImageCache {
    entries: Arc<Mutex<HashMap<String, Option<String>>>>,
    pending: Arc<Mutex<HashSet<String>>>,
}

impl GithubImageCache {
    pub fn seed_signed_images(&self, signed_images: &[SignedImage]) {
        if signed_images.is_empty() {
            return;
        }
        let mut entries = self.entries.lock_recover();
        for img in signed_images {
            entries
                .entry(img.asset_id.clone())
                .or_insert_with(|| Some(img.signed_url.clone()));
        }
    }

    pub fn resolve_or_fetch(
        &self,
        core: &Arc<Core>,
        project_id: u32,
        url: &str,
        cx: &mut App,
        on_loaded: impl Fn(&mut App) + Send + Sync + 'static,
    ) -> Option<String> {
        {
            let entries = self.entries.lock_recover();
            if let Some(cached) = entries.get(url) {
                return cached.clone();
            }
        }
        {
            let mut pending = self.pending.lock_recover();
            if !pending.insert(url.to_string()) {
                return None;
            }
        }

        let core = Arc::clone(core);
        let url_owned = url.to_string();
        let entries = Arc::clone(&self.entries);
        let pending = Arc::clone(&self.pending);
        let executor = cx.background_executor().clone();
        cx.spawn(async move |cx| {
            let url_bg = url_owned.clone();
            let fetched = executor
                .spawn(async move { core.fetch_github_image(project_id, &url_bg) })
                .await;
            let resolved = fetched.ok();
            entries.lock_recover().insert(url_owned.clone(), resolved);
            pending.lock_recover().remove(&url_owned);
            cx.update(|cx| on_loaded(cx));
        })
        .detach();

        None
    }
}

type UnlistedLinkHandler = Arc<dyn Fn(ExternalLinkRequest, &mut App) + Send + Sync + 'static>;
type LinkErrorHandler = Arc<dyn Fn(String, &mut App) + Send + Sync + 'static>;
type ImageLoadedHandler = Arc<dyn Fn(&mut App) + Send + Sync + 'static>;
type SubmitHandler = Rc<dyn Fn(String, &mut Window, &mut App) + 'static>;
type CancelHandler = Rc<dyn Fn(&mut Window, &mut App) + 'static>;
type EditCommentHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;
type DeleteCommentHandler = Rc<dyn Fn(&mut Window, &mut App) + 'static>;

/// Renders GitHub-flavored Markdown via `TextView::markdown`, routing external links through
/// `core.open_link` and resolving GitHub images asynchronously.
#[derive(IntoElement)]
pub struct MarkdownView {
    id: ElementId,
    body: SharedString,
    core: Arc<Core>,
    project_id: u32,
    image_cache: GithubImageCache,
    on_unlisted_link: Option<UnlistedLinkHandler>,
    on_link_error: Option<LinkErrorHandler>,
    on_image_loaded: Option<ImageLoadedHandler>,
}

impl MarkdownView {
    pub fn new(
        id: impl Into<ElementId>,
        body: impl Into<SharedString>,
        core: Arc<Core>,
        project_id: u32,
    ) -> Self {
        Self {
            id: id.into(),
            body: body.into(),
            core,
            project_id,
            image_cache: GithubImageCache::default(),
            on_unlisted_link: None,
            on_link_error: None,
            on_image_loaded: None,
        }
    }

    pub fn image_cache(mut self, cache: GithubImageCache) -> Self {
        self.image_cache = cache;
        self
    }

    pub fn on_unlisted_link(
        mut self,
        handler: impl Fn(ExternalLinkRequest, &mut App) + Send + Sync + 'static,
    ) -> Self {
        self.on_unlisted_link = Some(Arc::new(handler));
        self
    }

    pub fn on_link_error(
        mut self,
        handler: impl Fn(String, &mut App) + Send + Sync + 'static,
    ) -> Self {
        self.on_link_error = Some(Arc::new(handler));
        self
    }

    pub fn on_image_loaded(mut self, handler: impl Fn(&mut App) + Send + Sync + 'static) -> Self {
        self.on_image_loaded = Some(Arc::new(handler));
        self
    }
}

impl RenderOnce for MarkdownView {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = OxideTokens::global(cx);
        if self.body.trim().is_empty() {
            return div()
                .text_xs()
                .italic()
                .text_color(tokens.fg_faint)
                .child("No description provided.")
                .into_any_element();
        }

        // Pre-warm any GitHub image URLs found in the markdown body so they resolve in background.
        for url in extract_markdown_image_urls(&self.body) {
            if url.starts_with("https://") {
                let on_loaded = self.on_image_loaded.clone();
                let _ = self.image_cache.resolve_or_fetch(
                    &self.core,
                    self.project_id,
                    &url,
                    cx,
                    move |cx| {
                        if let Some(cb) = &on_loaded {
                            cb(cx);
                        }
                    },
                );
            }
        }

        let core = Arc::clone(&self.core);
        let on_unlisted = self.on_unlisted_link;
        let on_error = self.on_link_error;
        let entries = Arc::clone(&self.image_cache.entries);

        TextView::markdown(self.id, self.body)
            .selectable(true)
            .image_source(move |uri: &SharedUri| {
                let key = uri.as_ref();
                if let Some(Some(data_url)) = entries.lock_recover().get(key) {
                    ImageSource::from(SharedUri::from(data_url.clone()))
                } else {
                    ImageSource::from(uri.clone())
                }
            })
            .on_link_click(move |url, _, _, cx| {
                let on_unlisted = on_unlisted.clone();
                let on_error = on_error.clone();
                open_link_with_callback(
                    Arc::clone(&core),
                    url.to_string(),
                    cx,
                    move |req, cx| {
                        if let Some(cb) = &on_unlisted {
                            cb(req, cx);
                        }
                    },
                    move |err, cx| {
                        if let Some(cb) = &on_error {
                            cb(err, cx);
                        }
                    },
                );
            })
            .into_any_element()
    }
}

/// Extracts `![alt](https://...)` URLs from markdown text for pre-fetching.
fn extract_markdown_image_urls(markdown: &str) -> Vec<String> {
    let mut urls = Vec::new();
    let mut rest = markdown;
    while let Some(idx) = rest.find("![") {
        rest = &rest[idx + 2..];
        let Some(close_alt) = rest.find("](") else {
            continue;
        };
        let after_paren = &rest[close_alt + 2..];
        if let Some(close_paren) = after_paren.find(')') {
            let candidate = after_paren[..close_paren]
                .split_whitespace()
                .next()
                .unwrap_or_default();
            if candidate.starts_with("https://") {
                urls.push(candidate.to_string());
            }
        }
    }
    urls
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EditorTab {
    Write,
    Preview,
}

/// Rich Markdown editor with Write/Preview tabs, formatting toolbar, `@mention` insertion,
/// and `Mod+Enter` submit.
pub struct MarkdownEditor {
    core: Arc<Core>,
    project_id: u32,
    textarea: Entity<TextareaState>,
    tab: EditorTab,
    participants: Vec<String>,
    submit_label: SharedString,
    submitting: bool,
    show_cancel: bool,
    on_submit: Option<SubmitHandler>,
    on_cancel: Option<CancelHandler>,
    _subscriptions: Vec<Subscription>,
}

impl MarkdownEditor {
    pub fn new(
        core: Arc<Core>,
        project_id: u32,
        placeholder: impl Into<SharedString>,
        submit_label: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let placeholder: SharedString = placeholder.into();
        let textarea = cx.new(|cx| TextareaState::new(window, cx).placeholder(placeholder));
        let sub = cx.subscribe_in(&textarea, window, |this, state, event, window, cx| {
            if let InputEvent::PressEnter {
                secondary: true, ..
            } = event
            {
                let text = state.read(cx).value().to_string();
                if !text.trim().is_empty()
                    && !this.submitting
                    && let Some(cb) = &this.on_submit
                {
                    cb(text, window, cx);
                }
            }
        });

        Self {
            core,
            project_id,
            textarea,
            tab: EditorTab::Write,
            participants: Vec::new(),
            submit_label: submit_label.into(),
            submitting: false,
            show_cancel: false,
            on_submit: None,
            on_cancel: None,
            _subscriptions: vec![sub],
        }
    }

    pub fn set_value(&mut self, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        let val = value.to_string();
        self.textarea.update(cx, |state, cx| {
            state.set_value(val, window, cx);
        });
        cx.notify();
    }

    pub fn value(&self, cx: &App) -> String {
        self.textarea.read(cx).value().to_string()
    }

    pub fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.set_value("", window, cx);
        self.tab = EditorTab::Write;
    }

    pub fn set_participants(&mut self, participants: Vec<String>, cx: &mut Context<Self>) {
        self.participants = participants;
        cx.notify();
    }

    pub fn set_submitting(&mut self, submitting: bool, cx: &mut Context<Self>) {
        self.submitting = submitting;
        cx.notify();
    }

    pub fn set_show_cancel(&mut self, show: bool, cx: &mut Context<Self>) {
        self.show_cancel = show;
        cx.notify();
    }

    pub fn set_on_submit(&mut self, handler: impl Fn(String, &mut Window, &mut App) + 'static) {
        self.on_submit = Some(Rc::new(handler));
    }

    pub fn set_on_cancel(&mut self, handler: impl Fn(&mut Window, &mut App) + 'static) {
        self.on_cancel = Some(Rc::new(handler));
    }

    fn insert_snippet(&mut self, snippet: &str, window: &mut Window, cx: &mut Context<Self>) {
        let snippet = snippet.to_string();
        self.textarea.update(cx, |state, cx| {
            state.insert(snippet, window, cx);
        });
        cx.notify();
    }
}

impl Render for MarkdownEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = OxideTokens::global(cx);
        let selected_idx = match self.tab {
            EditorTab::Write => 0,
            EditorTab::Preview => 1,
        };
        let is_write = self.tab == EditorTab::Write;
        let current_text = self.textarea.read(cx).value();
        let is_empty = current_text.trim().is_empty();
        let participants = self.participants.clone();

        let header = h_flex()
            .w_full()
            .px_2()
            .py_1()
            .items_center()
            .justify_between()
            .border_b_1()
            .border_color(tokens.border)
            .bg(tokens.surface)
            .child(
                TabBar::new("md-editor-tabs")
                    .segmented()
                    .xsmall()
                    .selected_index(selected_idx)
                    .child(Tab::new().label("Write"))
                    .child(Tab::new().label("Preview"))
                    .on_click(cx.listener(|this, idx: &usize, _, cx| {
                        this.tab = if *idx == 0 {
                            EditorTab::Write
                        } else {
                            EditorTab::Preview
                        };
                        cx.notify();
                    })),
            )
            .when(is_write, |row| {
                let mut tools = h_flex()
                    .gap_0p5()
                    .items_center()
                    .child(
                        Button::new("md-bold")
                            .ghost()
                            .xsmall()
                            .label("B")
                            .tooltip("Bold")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.insert_snippet("**bold**", window, cx);
                            })),
                    )
                    .child(
                        Button::new("md-italic")
                            .ghost()
                            .xsmall()
                            .label("I")
                            .tooltip("Italic")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.insert_snippet("*italic*", window, cx);
                            })),
                    )
                    .child(
                        Button::new("md-code")
                            .ghost()
                            .xsmall()
                            .icon(OxideIcon::Code.lucide())
                            .tooltip("Inline code")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.insert_snippet("`code`", window, cx);
                            })),
                    )
                    .child(
                        Button::new("md-link")
                            .ghost()
                            .xsmall()
                            .icon(OxideIcon::ExternalLink.lucide())
                            .tooltip("Link")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.insert_snippet("[text](https://)", window, cx);
                            })),
                    )
                    .child(
                        Button::new("md-list")
                            .ghost()
                            .xsmall()
                            .label("• List")
                            .tooltip("Bullet list")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.insert_snippet("\n- ", window, cx);
                            })),
                    );

                if !participants.is_empty() {
                    let entity = cx.entity();
                    tools = tools.child(
                        Popover::new("md-mention-popover")
                            .anchor(Anchor::BottomRight)
                            .trigger(
                                Button::new("md-mention-btn")
                                    .ghost()
                                    .xsmall()
                                    .label("@")
                                    .tooltip("Mention participant"),
                            )
                            .content(move |_, _, cx| {
                                let pop_entity = cx.entity();
                                let mut list = v_flex().p_1().gap_0p5().max_h(px(180.0));
                                for login in &participants {
                                    let login_str = login.clone();
                                    let entity = entity.clone();
                                    let pop = pop_entity.clone();
                                    list =
                                        list.child(
                                            Button::new(SharedString::from(format!(
                                                "mention-{login_str}"
                                            )))
                                            .ghost()
                                            .xsmall()
                                            .label(format!("@{login_str}"))
                                            .on_click(move |_, window, cx| {
                                                let snippet = format!("@{login_str} ");
                                                entity.update(cx, |this, cx| {
                                                    this.insert_snippet(&snippet, window, cx);
                                                });
                                                pop.update(cx, |s, cx| s.dismiss(window, cx));
                                            }),
                                        );
                                }
                                list
                            }),
                    );
                }
                row.child(tools)
            });

        let body: AnyElement = if is_write {
            Textarea::new(&self.textarea)
                .appearance(false)
                .bordered(false)
                .h(px(110.0))
                .into_any_element()
        } else {
            div()
                .p_3()
                .min_h(px(110.0))
                .child(MarkdownView::new(
                    "md-editor-preview",
                    current_text,
                    Arc::clone(&self.core),
                    self.project_id,
                ))
                .into_any_element()
        };

        let submit_label = self.submit_label.clone();
        let footer = h_flex()
            .w_full()
            .px_2()
            .py_1p5()
            .items_center()
            .justify_between()
            .border_t_1()
            .border_color(tokens.border)
            .child(
                div()
                    .text_xs()
                    .text_color(tokens.fg_faint)
                    .child("Mod+Enter to submit"),
            )
            .child(
                h_flex()
                    .gap_1p5()
                    .items_center()
                    .when(self.show_cancel, |row| {
                        row.child(
                            Button::new("md-editor-cancel")
                                .ghost()
                                .small()
                                .label("Cancel")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    if let Some(cb) = &this.on_cancel {
                                        cb(window, cx);
                                    }
                                })),
                        )
                    })
                    .child(
                        Button::new("md-editor-submit")
                            .primary()
                            .small()
                            .label(submit_label)
                            .loading(self.submitting)
                            .disabled(is_empty || self.submitting)
                            .on_click(cx.listener(|this, _, window, cx| {
                                let text = this.value(cx);
                                if !text.trim().is_empty()
                                    && !this.submitting
                                    && let Some(cb) = &this.on_submit
                                {
                                    cb(text, window, cx);
                                }
                            })),
                    ),
            );

        v_flex()
            .w_full()
            .rounded(px(8.0))
            .border_1()
            .border_color(tokens.control_border)
            .bg(tokens.bg)
            .overflow_hidden()
            .child(header)
            .child(body)
            .child(footer)
    }
}

/// Inline Edit & Delete tools for a comment authored by the signed-in viewer.
#[derive(IntoElement)]
pub struct CommentTools {
    id: ElementId,
    on_edit: Option<EditCommentHandler>,
    on_delete: Option<DeleteCommentHandler>,
}

impl CommentTools {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            on_edit: None,
            on_delete: None,
        }
    }

    pub fn on_edit(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_edit = Some(Rc::new(handler));
        self
    }

    pub fn on_delete(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_delete = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for CommentTools {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let mut row = h_flex().gap_0p5().items_center();

        if let Some(on_edit) = self.on_edit {
            row = row.child(
                Button::new((self.id.clone(), "edit"))
                    .ghost()
                    .xsmall()
                    .icon(OxideIcon::Pencil.lucide())
                    .tooltip("Edit comment")
                    .on_click(move |ev, window, cx| on_edit(ev, window, cx)),
            );
        }

        if let Some(on_delete) = self.on_delete {
            row = row.child(
                Button::new((self.id.clone(), "delete"))
                    .ghost()
                    .xsmall()
                    .icon(OxideIcon::Trash.lucide())
                    .tooltip("Delete comment")
                    .on_click(move |_, window, cx| {
                        let on_delete = on_delete.clone();
                        window.open_alert_dialog(cx, move |alert: AlertDialog, _, _| {
                            let on_delete = on_delete.clone();
                            alert
                                .confirm()
                                .title("Delete comment?")
                                .description(
                                    "This comment will be permanently removed from GitHub.",
                                )
                                .ok_text("Delete")
                                .ok_variant(gpui_kit::component::button::ButtonVariant::Danger)
                                .on_ok(move |_, window, cx| {
                                    on_delete(window, cx);
                                    true
                                })
                        });
                    }),
            );
        }

        row
    }
}

trait FluentWhenExt: Sized {
    fn when(self, cond: bool, f: impl FnOnce(Self) -> Self) -> Self {
        if cond { f(self) } else { self }
    }
}
impl<T> FluentWhenExt for T {}
