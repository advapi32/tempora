//! Shared pieces of the Sessions and Apps cards: the card with its header, and the list rows
//! both use, so the two read as one pair.

use std::sync::Arc;

use eframe::egui::{
    self, Align, Color32, CornerRadius, FontId, Galley, Id, Layout, Rect, Response, Sense, Stroke,
    StrokeKind, Ui, UiBuilder, WidgetInfo, WidgetType, pos2,
    text::{LayoutJob, TextWrapping},
    vec2,
};

use crate::dashboard::theme::{Tokens, snap};
use crate::dashboard::widgets;

/// Height of a full row: a session or an app.
pub(super) const FULL_ROW: f32 = 48.0;
/// Height of a collapsed row: quick switches, the apps folded together, breaks.
pub(super) const FOLD_ROW: f32 = 36.0;
/// Space between a row's edge and its content, as in the Overview's tables.
const ROW_PAD: f32 = 12.0;
/// The cards' bottom padding: the Overview's titled table cards'.
pub(super) const CARD_BOTTOM: f32 = widgets::TITLED_TABLE_BOTTOM;

/// A card of the bottom row: the title with meta text on the right, a divider and the list,
/// at its natural height. Returns what `list` returned.
pub(super) fn day_card<R>(
    ui: &mut Ui,
    title: &str,
    meta: &str,
    meta_tip: Option<&str>,
    list: impl FnOnce(&mut Ui) -> R,
) -> R {
    let colors = Tokens::get(ui);
    // The same card as the Overview's Top apps: border, radius and padding.
    widgets::table_card(ui, true, |ui| {
        let width = ui.available_width();
        ui.set_min_width(width);
        ui.spacing_mut().item_spacing.y = 0.0;
        header(ui, title, meta, meta_tip);
        ui.add_space(12.0);
        // Drawn like a table header's rule, on a whole pixel, so both cards' look the same.
        let (line, _) = ui.allocate_exact_size(vec2(width, 1.0), Sense::hover());
        ui.painter().hline(
            line.x_range(),
            snap(ui, line.center().y),
            Stroke::new(1.0, colors.border),
        );
        list(ui)
    })
    .inner
}

/// Title on the left, meta text on the right on the same baseline.
fn header(ui: &mut Ui, title: &str, meta: &str, meta_tip: Option<&str>) {
    let colors = Tokens::get(ui);
    let width = ui.available_width();
    let title = ui.painter().layout_no_wrap(
        title.to_owned(),
        Tokens::semibold(Tokens::SECTION),
        colors.fg,
    );
    let meta = text_galley(
        ui,
        meta,
        FontId::proportional(Tokens::CAPTION),
        colors.fg_subtle,
        width - title.size().x - 16.0,
    );
    let (rect, _) = ui.allocate_exact_size(
        vec2(width, title.size().y.max(meta.size().y)),
        Sense::hover(),
    );
    let line = rect.top() + baseline(&title);
    let meta_at = snap(
        ui,
        pos2(rect.right() - meta.size().x, line - baseline(&meta)),
    );
    let meta_rect = Rect::from_min_size(meta_at, meta.size());
    ui.painter()
        .galley(snap(ui, rect.left_top()), title, colors.fg);
    ui.painter().galley(meta_at, meta, colors.fg_subtle);
    if let Some(tip) = meta_tip {
        ui.interact(meta_rect, ui.id().with("card-meta"), Sense::hover())
            .on_hover_text(tip);
    }
}

/// The first line's baseline, from the galley's top.
fn baseline(galley: &Galley) -> f32 {
    galley.rows.first().map_or(galley.size().y, |row| {
        row.pos.y
            + row
                .row
                .glyphs
                .first()
                .map_or(row.row.size.y * 0.8, |glyph| glyph.pos.y)
    })
}

/// One line of text cut to `max_width` with an ellipsis.
pub(super) fn text_galley(
    ui: &Ui,
    text: &str,
    font: FontId,
    color: Color32,
    max_width: f32,
) -> Arc<Galley> {
    let mut job = LayoutJob::single_section(text.to_owned(), egui::TextFormat::simple(font, color));
    job.wrap = TextWrapping::truncate_at_width(max_width.max(1.0));
    ui.painter().layout_job(job)
}

/// Paints one line of text in `cell`, centred on `y`, left or right aligned. Returns where.
pub(super) fn text(
    ui: &Ui,
    cell: Rect,
    y: f32,
    text: &str,
    font: FontId,
    color: Color32,
    align: Align,
) -> Rect {
    let galley = text_galley(ui, text, font, color, cell.width());
    let x = match align {
        Align::Max => cell.right() - galley.size().x,
        _ => cell.left(),
    };
    let at = snap(ui, pos2(x, y - galley.size().y / 2.0));
    let rect = Rect::from_min_size(at, galley.size());
    ui.painter().galley(at, galley, color);
    rect
}

/// A row of the list: full width, `height` tall, a hover fill. Returns its response and the
/// rect its content goes in.
pub(super) fn list_row(
    ui: &mut Ui,
    id: Id,
    height: f32,
    label: &str,
    clickable: bool,
    selected: bool,
) -> (Response, Rect) {
    let colors = Tokens::get(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let sense = if clickable {
        Sense::click()
    } else {
        Sense::hover()
    };
    let response = ui.interact(rect, id, sense);
    response.widget_info(|| {
        WidgetInfo::labeled(
            if clickable {
                WidgetType::Button
            } else {
                WidgetType::Label
            },
            ui.is_enabled(),
            label,
        )
    });
    // Highlights float 3 px inside the row, as in the Overview's tables.
    let highlight = snap(ui, rect.shrink2(vec2(0.0, 3.0)));
    if selected {
        ui.painter()
            .rect_filled(highlight, Tokens::CONTROL_RADIUS, colors.muted);
    } else if clickable && response.hovered() {
        ui.painter()
            .rect_filled(highlight, Tokens::CONTROL_RADIUS, colors.hover);
    }
    if response.has_focus() {
        widgets::paint_focus_ring(ui, highlight, Tokens::CONTROL_RADIUS);
    }
    (response, rect.shrink2(vec2(ROW_PAD, 0.0)))
}

/// Splits a row's content into columns: fixed widths, and `None` for the one that takes the rest.
pub(super) fn cells(inner: Rect, widths: &[Option<f32>], gap: f32) -> Vec<Rect> {
    let fixed: f32 = widths.iter().flatten().sum();
    let flex = (inner.width() - fixed - gap * (widths.len() - 1) as f32).max(0.0);
    let mut x = inner.left();
    widths
        .iter()
        .map(|width| {
            let width = width.unwrap_or(flex);
            let cell = Rect::from_x_y_ranges(x..=x + width, inner.y_range());
            x += width + gap;
            cell
        })
        .collect()
}

/// A child `Ui` laid out left to right in `cell`, for widgets that allocate.
pub(super) fn cell_ui(ui: &mut Ui, cell: Rect) -> Ui {
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(cell)
            .layout(Layout::left_to_right(Align::Center)),
    );
    child.set_clip_rect(cell.intersect(ui.clip_rect()));
    child
}

/// The app's icon tile, centred in `cell`.
pub(super) fn icon(
    ui: &mut Ui,
    cell: Rect,
    key: Option<&str>,
    name: &str,
    category: tempora::model::Category,
) {
    let size = cell.width().min(cell.height());
    let tile = Rect::from_center_size(cell.center(), vec2(size, size));
    let mut child = cell_ui(ui, tile);
    widgets::icon_tile(&mut child, key, name, category, size);
}

/// A chevron centred in `cell`, pointing down when `open`.
pub(super) fn chevron(ui: &Ui, cell: Rect, open: bool) {
    let colors = Tokens::get(ui);
    let glyph = if open {
        egui_phosphor::regular::CARET_DOWN
    } else {
        egui_phosphor::regular::CARET_RIGHT
    };
    ui.painter().text(
        snap(ui, cell.center()),
        egui::Align2::CENTER_CENTER,
        glyph,
        Tokens::icon(14.0),
        colors.fg_muted,
    );
}

/// A bordered tag whose left edge is at `left`, centred on `y`. Returns its width.
pub(super) fn tag(ui: &Ui, left: f32, y: f32, label: &str) -> f32 {
    let colors = Tokens::get(ui);
    let galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        Tokens::medium(Tokens::MICRO),
        colors.fg_muted,
    );
    let rect = snap(
        ui,
        Rect::from_min_size(pos2(left, y - 10.0), vec2(galley.size().x + 14.0, 20.0)),
    );
    ui.painter().rect(
        rect,
        Tokens::TAG_RADIUS,
        Color32::TRANSPARENT,
        Stroke::new(1.0, colors.border),
        StrokeKind::Inside,
    );
    ui.painter().galley(
        snap(ui, rect.center() - galley.size() / 2.0),
        galley,
        colors.fg_muted,
    );
    rect.width()
}

/// Width a tag with `label` takes.
pub(super) fn tag_width(ui: &Ui, label: &str) -> f32 {
    ui.painter()
        .layout_no_wrap(
            label.to_owned(),
            Tokens::medium(Tokens::MICRO),
            Color32::WHITE,
        )
        .size()
        .x
        + 14.0
}

/// A 6 px bar across `cell`: segments of time, most first, on a muted track.
pub(super) fn bar(ui: &Ui, cell: Rect, segments: &[(Color32, f32)]) {
    let colors = Tokens::get(ui);
    let rect = snap(
        ui,
        Rect::from_center_size(cell.center(), vec2(cell.width(), 6.0)),
    );
    ui.painter().rect_filled(rect, 3, colors.muted);
    let last = segments.len().saturating_sub(1);
    let mut x = rect.left();
    for (index, (color, share)) in segments.iter().enumerate() {
        let right = (x + rect.width() * share.clamp(0.0, 1.0)).min(rect.right());
        let part = Rect::from_min_max(pos2(x, rect.top()), pos2(right, rect.bottom()));
        // A sliver of card between neighbours keeps them apart.
        let shown = if index < last && part.width() > 3.0 {
            part.with_max_x(part.right() - 1.0)
        } else {
            part
        };
        if shown.width() >= 0.5 {
            let round = |end: bool| if end { 3 } else { 0 };
            let radius = CornerRadius {
                nw: round(index == 0),
                sw: round(index == 0),
                ne: round(index == last || right >= rect.right() - 0.5),
                se: round(index == last || right >= rect.right() - 0.5),
            };
            ui.painter().rect_filled(shown, radius, *color);
        }
        x = right;
    }
}
