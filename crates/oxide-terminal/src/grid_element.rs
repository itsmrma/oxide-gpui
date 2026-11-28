use std::rc::Rc;
use std::sync::{Arc, Mutex};

use alacritty_terminal::Term;
use alacritty_terminal::event::{Event as AlacrittyEvent, EventListener};
use alacritty_terminal::grid::Dimensions as _;
use alacritty_terminal::index::{Column, Line, Point as TermPoint, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::TermMode;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::color::Colors;
use alacritty_terminal::term::test::TermSize;
use alacritty_terminal::vte::ansi::{Color, CursorShape, NamedColor, Rgb};
use gpui_kit::{
    App, Bounds, DefiniteLength, Element, ElementId, Font, FontFeatures, FontStyle, FontWeight,
    GlobalElementId, Hitbox, HitboxBehavior, Hsla, InspectorElementId, LayoutId, Length,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, SharedString, Style,
    TextAlign, TextRun, Window, fill, point, px, size,
};
use oxide_core::{LockExt as _, diag};
use oxide_theme::{AnsiPalette, OxideTokens};

/// Event proxy forwarding `alacritty_terminal` PTY writes and wakeups to the terminal session.
#[derive(Clone)]
pub struct TerminalEventProxy {
    pty_write_tx: async_channel::Sender<String>,
    wakeup_tx: async_channel::Sender<()>,
}

impl TerminalEventProxy {
    pub fn new(
        pty_write_tx: async_channel::Sender<String>,
        wakeup_tx: async_channel::Sender<()>,
    ) -> Self {
        Self {
            pty_write_tx,
            wakeup_tx,
        }
    }
}

impl EventListener for TerminalEventProxy {
    fn send_event(&self, event: AlacrittyEvent) {
        match event {
            AlacrittyEvent::PtyWrite(text) => {
                diag::best_effort("pty write send", self.pty_write_tx.try_send(text));
                if self.wakeup_tx.try_send(()).is_err() {}
            }
            AlacrittyEvent::Wakeup if self.wakeup_tx.try_send(()).is_err() => {}
            AlacrittyEvent::Wakeup => {}
            _ => {}
        }
    }
}

/// Callback invoked when the grid's measured cell dimensions change.
pub type ResizeCallback = Rc<dyn Fn(u16, u16, &mut App) + 'static>;
/// Callback invoked when the user clicks the grid (e.g. to focus or copy selection).
pub type ClickCallback = Rc<dyn Fn(&mut Window, &mut App) + 'static>;

/// Custom GPUI `Element` rendering an `alacritty_terminal::Term` grid with `paint_quad` and `shape_line`.
pub struct TerminalGridElement {
    id: ElementId,
    term: Arc<Mutex<Term<TerminalEventProxy>>>,
    fixed_rows: Option<usize>,
    fill_viewport: bool,
    show_cursor: bool,
    failed_tint: bool,
    on_resize: Option<ResizeCallback>,
    on_focus: Option<ClickCallback>,
}

impl TerminalGridElement {
    pub fn new(id: impl Into<ElementId>, term: Arc<Mutex<Term<TerminalEventProxy>>>) -> Self {
        Self {
            id: id.into(),
            term,
            fixed_rows: None,
            fill_viewport: false,
            show_cursor: false,
            failed_tint: false,
            on_resize: None,
            on_focus: None,
        }
    }

    pub fn fixed_rows(mut self, rows: usize) -> Self {
        self.fixed_rows = Some(rows.max(1));
        self
    }

    pub fn fill_viewport(mut self, fill: bool) -> Self {
        self.fill_viewport = fill;
        self
    }

    pub fn show_cursor(mut self, show: bool) -> Self {
        self.show_cursor = show;
        self
    }

    pub fn failed_tint(mut self, failed: bool) -> Self {
        self.failed_tint = failed;
        self
    }

    pub fn on_resize(mut self, cb: impl Fn(u16, u16, &mut App) + 'static) -> Self {
        self.on_resize = Some(Rc::new(cb));
        self
    }

    pub fn on_focus(mut self, cb: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_focus = Some(Rc::new(cb));
        self
    }
}

pub struct GridLayoutState {
    font: Font,
    font_size: Pixels,
    cell_width: Pixels,
    line_height: Pixels,
}

pub struct GridPrepaintState {
    hitbox: Hitbox,
    cols: usize,
    rows: usize,
}

impl Element for TerminalGridElement {
    type RequestLayoutState = GridLayoutState;
    type PrepaintState = GridPrepaintState;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let tokens = OxideTokens::global(cx);
        let term_spec = &tokens.appearance.terminal;
        let font_size = px(term_spec.size as f32);
        let line_height = px((term_spec.size as f32 * 1.45).round());
        let font = Font {
            family: term_spec.family.clone(),
            features: FontFeatures::disable_ligatures(),
            fallbacks: None,
            weight: font_weight_from_u16(term_spec.weight),
            style: FontStyle::Normal,
        };

        let sample_run = TextRun {
            len: 1,
            font: font.clone(),
            color: tokens.ansi.output_foreground,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let shaped_sample = window.text_system().shape_line(
            SharedString::from("M"),
            font_size,
            &[sample_run],
            None,
        );
        let cell_width = shaped_sample.width.max(px(6.0));

        let mut style = Style::default();
        style.size.width = Length::Definite(DefiniteLength::Fraction(1.0));
        if self.fill_viewport {
            style.size.height = Length::Definite(DefiniteLength::Fraction(1.0));
            style.flex_grow = 1.0;
        } else {
            let rows = self.fixed_rows.unwrap_or(1).max(1);
            style.size.height = Length::from(line_height * rows as f32);
        }

        let layout_id = window.request_layout(style, [], cx);
        (
            layout_id,
            GridLayoutState {
                font,
                font_size,
                cell_width,
                line_height,
            },
        )
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);

        let cols = ((f32::from(bounds.size.width) / f32::from(layout.cell_width)).floor() as usize)
            .clamp(20, 400);
        let rows = if self.fill_viewport {
            ((f32::from(bounds.size.height) / f32::from(layout.line_height)).floor() as usize)
                .clamp(4, 200)
        } else {
            self.fixed_rows.unwrap_or(1).max(1)
        };

        let resize_target = {
            let mut term = self.term.lock_recover();
            let current_cols = term.grid().columns();
            let current_rows = term.grid().screen_lines();
            if current_cols != cols || (self.fill_viewport && current_rows != rows) {
                let target_rows = if self.fill_viewport {
                    rows
                } else {
                    current_rows.max(rows)
                };
                term.resize(TermSize::new(cols, target_rows));
                Some((target_rows as u16, cols as u16))
            } else {
                None
            }
        };
        if let Some((target_rows, target_cols)) = resize_target
            && let Some(cb) = &self.on_resize
        {
            cb(target_rows, target_cols, cx);
        }

        GridPrepaintState { hitbox, cols, rows }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let tokens = OxideTokens::global(cx);
        let palette = tokens.ansi;
        let default_bg = if self.failed_tint {
            palette.failed_background
        } else {
            palette.background
        };

        // Paint block background.
        window.paint_quad(fill(bounds, default_bg));

        let cell_width = layout.cell_width;
        let line_height = layout.line_height;
        let font = layout.font.clone();
        let font_size = layout.font_size;

        let mut rows_cells: Vec<Vec<RenderedCell>> = Vec::with_capacity(prepaint.rows);
        let cursor_info;
        let mode;

        {
            let term = self.term.lock_recover();
            let content = term.renderable_content();
            let display_offset = content.display_offset as i32;
            let selection = content.selection;
            let colors = content.colors;
            cursor_info = content.cursor;
            mode = content.mode;

            let max_rows = prepaint.rows;
            rows_cells.resize_with(max_rows, Vec::new);

            for indexed in content.display_iter {
                let vp_row = indexed.point.line.0 + display_offset;
                if vp_row < 0 || (vp_row as usize) >= max_rows {
                    continue;
                }
                let col = indexed.point.column.0;
                if col >= prepaint.cols {
                    continue;
                }

                let cell = indexed.cell;
                if cell.flags.contains(Flags::WIDE_CHAR_SPACER)
                    || cell.flags.contains(Flags::LEADING_WIDE_CHAR_SPACER)
                {
                    continue;
                }

                let is_selected = selection.is_some_and(|sel| {
                    sel.contains_cell(&indexed, cursor_info.point, cursor_info.shape)
                });

                let mut fg = resolve_color(cell.fg, colors, &palette, true);
                let mut bg = resolve_color(cell.bg, colors, &palette, false);

                if cell.flags.contains(Flags::INVERSE) {
                    std::mem::swap(&mut fg, &mut bg);
                }
                if cell.flags.contains(Flags::DIM) {
                    fg = fg.opacity(0.65);
                }
                if cell.flags.contains(Flags::HIDDEN) {
                    fg = bg;
                }

                let explicit_bg = if is_selected {
                    Some(palette.selection)
                } else if bg != palette.background || cell.flags.contains(Flags::INVERSE) {
                    Some(bg)
                } else {
                    None
                };

                rows_cells[vp_row as usize].push(RenderedCell {
                    col,
                    ch: cell.c,
                    fg,
                    explicit_bg,
                    bold: cell.flags.contains(Flags::BOLD),
                    italic: cell.flags.contains(Flags::ITALIC),
                    underline: cell.flags.intersects(Flags::ALL_UNDERLINES),
                    strikeout: cell.flags.contains(Flags::STRIKEOUT),
                    wide: cell.flags.contains(Flags::WIDE_CHAR),
                });
            }
        }

        // Paint cell backgrounds, text runs, and decorations row by row.
        for (row_idx, row) in rows_cells.iter().enumerate() {
            let y = bounds.origin.y + line_height * row_idx as f32;

            // 1. Cell backgrounds & selection highlights.
            for cell in row {
                if let Some(bg) = cell.explicit_bg {
                    let width_cells = if cell.wide { 2.0 } else { 1.0 };
                    let rect = Bounds::new(
                        point(bounds.origin.x + cell_width * cell.col as f32, y),
                        size(cell_width * width_cells, line_height),
                    );
                    window.paint_quad(fill(rect, bg));
                }
            }

            // 2. Group contiguous cells into shaped text runs.
            let mut line_text = String::new();
            let mut runs: Vec<TextRun> = Vec::new();
            let mut expected_col = 0usize;

            for cell in row {
                while expected_col < cell.col {
                    push_styled_char(
                        &mut line_text,
                        &mut runs,
                        ' ',
                        &font,
                        palette.output_foreground,
                        false,
                        false,
                    );
                    expected_col += 1;
                }
                let ch = if cell.ch == '\0' { ' ' } else { cell.ch };
                push_styled_char(
                    &mut line_text,
                    &mut runs,
                    ch,
                    &font,
                    cell.fg,
                    cell.bold,
                    cell.italic,
                );
                expected_col += if cell.wide { 2 } else { 1 };
            }

            if !line_text.is_empty() && line_text.chars().any(|c| c != ' ') {
                let shaped = window.text_system().shape_line(
                    SharedString::from(line_text),
                    font_size,
                    &runs,
                    None,
                );
                diag::best_effort(
                    "paint terminal line",
                    shaped.paint(
                        point(bounds.origin.x, y),
                        line_height,
                        TextAlign::Left,
                        None,
                        window,
                        cx,
                    ),
                );
            }

            // 3. Underlines and strikeouts.
            for cell in row {
                let width_cells = if cell.wide { 2.0 } else { 1.0 };
                let x = bounds.origin.x + cell_width * cell.col as f32;
                let w = cell_width * width_cells;
                if cell.underline {
                    let rect = Bounds::new(point(x, y + line_height - px(2.0)), size(w, px(1.0)));
                    window.paint_quad(fill(rect, cell.fg));
                }
                if cell.strikeout {
                    let rect = Bounds::new(point(x, y + line_height * 0.5), size(w, px(1.0)));
                    window.paint_quad(fill(rect, cell.fg));
                }
            }
        }

        // 4. Cursor rendering.
        if (self.show_cursor || mode.contains(TermMode::ALT_SCREEN))
            && cursor_info.shape != CursorShape::Hidden
        {
            let cur_row = cursor_info.point.line.0;
            let cur_col = cursor_info.point.column.0;
            if cur_row >= 0 && (cur_row as usize) < prepaint.rows && cur_col < prepaint.cols {
                let x = bounds.origin.x + cell_width * cur_col as f32;
                let y = bounds.origin.y + line_height * cur_row as f32;
                let cursor_rect = match cursor_info.shape {
                    CursorShape::Beam => Bounds::new(point(x, y), size(px(2.0), line_height)),
                    CursorShape::Underline => Bounds::new(
                        point(x, y + line_height - px(2.0)),
                        size(cell_width, px(2.0)),
                    ),
                    CursorShape::Block | CursorShape::HollowBlock => {
                        Bounds::new(point(x, y), size(cell_width, line_height))
                    }
                    CursorShape::Hidden => Bounds::default(),
                };
                if cursor_info.shape == CursorShape::HollowBlock {
                    window.paint_quad(gpui_kit::outline(
                        cursor_rect,
                        palette.cursor,
                        gpui_kit::BorderStyle::Solid,
                    ));
                } else {
                    window.paint_quad(fill(cursor_rect, palette.cursor.opacity(0.65)));
                }
            }
        }

        // 5. Mouse selection and focus handling.
        let cols = prepaint.cols;
        let rows = prepaint.rows;
        let hitbox = prepaint.hitbox.clone();
        let term_down = Arc::clone(&self.term);
        let on_focus = self.on_focus.clone();
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if phase.bubble() && event.button == MouseButton::Left && hitbox.is_hovered(window) {
                if let Some(cb) = &on_focus {
                    cb(window, cx);
                }
                let point = pixel_to_term_point(
                    event.position,
                    bounds,
                    cell_width,
                    line_height,
                    cols,
                    rows,
                );
                let side = pixel_to_side(event.position, bounds, cell_width);
                let ty = match event.click_count {
                    2 => SelectionType::Semantic,
                    3 => SelectionType::Lines,
                    _ => SelectionType::Simple,
                };
                let mut term = term_down.lock_recover();
                term.selection = Some(Selection::new(ty, point, side));
                cx.stop_propagation();
            }
        });

        let hitbox_move = prepaint.hitbox.clone();
        let term_move = Arc::clone(&self.term);
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, _cx| {
            if phase.bubble()
                && event.pressed_button == Some(MouseButton::Left)
                && hitbox_move.is_hovered(window)
            {
                let point = pixel_to_term_point(
                    event.position,
                    bounds,
                    cell_width,
                    line_height,
                    cols,
                    rows,
                );
                let side = pixel_to_side(event.position, bounds, cell_width);
                let mut term = term_move.lock_recover();
                if let Some(selection) = term.selection.as_mut() {
                    selection.update(point, side);
                }
            }
        });

        let term_up = Arc::clone(&self.term);
        window.on_mouse_event(move |event: &MouseUpEvent, phase, _window, cx| {
            if phase.bubble() && event.button == MouseButton::Left {
                let term = term_up.lock_recover();
                if let Some(selected) = term.selection_to_string()
                    && !selected.is_empty()
                {
                    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(selected));
                }
            }
        });
    }
}

struct RenderedCell {
    col: usize,
    ch: char,
    fg: Hsla,
    explicit_bg: Option<Hsla>,
    bold: bool,
    italic: bool,
    underline: bool,
    strikeout: bool,
    wide: bool,
}

fn push_styled_char(
    text: &mut String,
    runs: &mut Vec<TextRun>,
    ch: char,
    base_font: &Font,
    color: Hsla,
    bold: bool,
    italic: bool,
) {
    let char_len = ch.len_utf8();
    text.push(ch);

    let weight = if bold {
        FontWeight::BOLD
    } else {
        base_font.weight
    };
    let style = if italic {
        FontStyle::Italic
    } else {
        FontStyle::Normal
    };

    if let Some(last) = runs.last_mut()
        && last.color == color
        && last.font.weight == weight
        && last.font.style == style
    {
        last.len += char_len;
        return;
    }

    let mut font = base_font.clone();
    font.weight = weight;
    font.style = style;
    runs.push(TextRun {
        len: char_len,
        font,
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    });
}

fn pixel_to_term_point(
    pos: Point<Pixels>,
    bounds: Bounds<Pixels>,
    cell_width: Pixels,
    line_height: Pixels,
    cols: usize,
    rows: usize,
) -> TermPoint {
    let rel_x = (f32::from(pos.x - bounds.origin.x)).max(0.0);
    let rel_y = (f32::from(pos.y - bounds.origin.y)).max(0.0);
    let col = ((rel_x / f32::from(cell_width)).floor() as usize).min(cols.saturating_sub(1));
    let row = ((rel_y / f32::from(line_height)).floor() as usize).min(rows.saturating_sub(1));
    TermPoint::new(Line(row as i32), Column(col))
}

fn pixel_to_side(pos: Point<Pixels>, bounds: Bounds<Pixels>, cell_width: Pixels) -> Side {
    let rel_x = (f32::from(pos.x - bounds.origin.x)).max(0.0);
    let within_cell = (rel_x / f32::from(cell_width)).fract();
    if within_cell < 0.5 {
        Side::Left
    } else {
        Side::Right
    }
}

fn font_weight_from_u16(weight: u16) -> FontWeight {
    match weight {
        500 => FontWeight::MEDIUM,
        600 => FontWeight::SEMIBOLD,
        700 => FontWeight::BOLD,
        _ => FontWeight::NORMAL,
    }
}

fn rgb_to_hsla(rgb: Rgb) -> Hsla {
    let rgba_u32 = ((rgb.r as u32) << 24) | ((rgb.g as u32) << 16) | ((rgb.b as u32) << 8) | 0xff;
    Hsla::from(gpui_kit::rgba(rgba_u32))
}

/// Resolves an `alacritty_terminal` color against the Oxide Titanium ANSI palette.
pub fn resolve_color(color: Color, colors: &Colors, palette: &AnsiPalette, is_fg: bool) -> Hsla {
    match color {
        Color::Spec(rgb) => rgb_to_hsla(rgb),
        Color::Named(named) => {
            if let Some(override_rgb) = colors[named] {
                return rgb_to_hsla(override_rgb);
            }
            match named {
                NamedColor::Black => palette.normal[0],
                NamedColor::Red => palette.normal[1],
                NamedColor::Green => palette.normal[2],
                NamedColor::Yellow => palette.normal[3],
                NamedColor::Blue => palette.normal[4],
                NamedColor::Magenta => palette.normal[5],
                NamedColor::Cyan => palette.normal[6],
                NamedColor::White => palette.normal[7],
                NamedColor::BrightBlack => palette.bright[0],
                NamedColor::BrightRed => palette.bright[1],
                NamedColor::BrightGreen => palette.bright[2],
                NamedColor::BrightYellow => palette.bright[3],
                NamedColor::BrightBlue => palette.bright[4],
                NamedColor::BrightMagenta => palette.bright[5],
                NamedColor::BrightCyan => palette.bright[6],
                NamedColor::BrightWhite => palette.bright[7],
                NamedColor::Foreground
                | NamedColor::BrightForeground
                | NamedColor::DimForeground => {
                    if is_fg {
                        palette.output_foreground
                    } else {
                        palette.foreground
                    }
                }
                NamedColor::Background => palette.background,
                NamedColor::Cursor => palette.cursor,
                NamedColor::DimBlack => palette.normal[0].opacity(0.65),
                NamedColor::DimRed => palette.normal[1].opacity(0.65),
                NamedColor::DimGreen => palette.normal[2].opacity(0.65),
                NamedColor::DimYellow => palette.normal[3].opacity(0.65),
                NamedColor::DimBlue => palette.normal[4].opacity(0.65),
                NamedColor::DimMagenta => palette.normal[5].opacity(0.65),
                NamedColor::DimCyan => palette.normal[6].opacity(0.65),
                NamedColor::DimWhite => palette.normal[7].opacity(0.65),
            }
        }
        Color::Indexed(idx) => {
            if let Some(override_rgb) = colors[idx as usize] {
                return rgb_to_hsla(override_rgb);
            }
            match idx {
                0..=7 => palette.normal[idx as usize],
                8..=15 => palette.bright[(idx - 8) as usize],
                16..=231 => {
                    let n = idx - 16;
                    let r_idx = n / 36;
                    let g_idx = (n % 36) / 6;
                    let b_idx = n % 6;
                    let to_u8 = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
                    rgb_to_hsla(Rgb {
                        r: to_u8(r_idx),
                        g: to_u8(g_idx),
                        b: to_u8(b_idx),
                    })
                }
                232..=255 => {
                    let level = 8 + (idx - 232) * 10;
                    rgb_to_hsla(Rgb {
                        r: level,
                        g: level,
                        b: level,
                    })
                }
            }
        }
    }
}
