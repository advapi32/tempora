//! Color inputs: a field that opens a picker, the hex and `rgba()` formats it reads and
//! writes, and the tiles Settings shows for each theme.

use eframe::egui::{
    Align, Color32, CornerRadius, FontId, Id, Mesh, Painter, Pos2, Rect, Response, Sense, Shape,
    Stroke, StrokeKind, Ui, WidgetInfo, WidgetType, ecolor::Hsva, pos2, vec2,
};

use super::super::theme::{ThemeColors, Tokens};
use super::{anchored_popover, focus_ring, text_field};

const PICKER_WIDTH: f32 = 240.0;
const SQUARE_HEIGHT: f32 = 150.0;
const SLIDER_HEIGHT: f32 = 14.0;
const FIELD_WIDTH: f32 = 148.0;

fn color(rgba: [u8; 4]) -> Color32 {
    let [r, g, b, a] = rgba;
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

/// `#RRGGBB`, or `#RRGGBBAA` when the color is not opaque.
pub(in crate::dashboard) fn format_hex([r, g, b, a]: [u8; 4]) -> String {
    if a == 255 {
        format!("#{r:02X}{g:02X}{b:02X}")
    } else {
        format!("#{r:02X}{g:02X}{b:02X}{a:02X}")
    }
}

/// CSS `rgba(r, g, b, a)` with alpha from 0 to 1. Three decimals tell every 8-bit alpha
/// apart, so editing a channel keeps the alpha.
pub(in crate::dashboard) fn format_rgba([r, g, b, a]: [u8; 4]) -> String {
    let alpha = format!("{:.3}", f32::from(a) / 255.0);
    let alpha = alpha.trim_end_matches('0').trim_end_matches('.');
    format!("rgba({r}, {g}, {b}, {alpha})")
}

/// Reads a hex color (`#RGB`, `#RGBA`, `#RRGGBB` or `#RRGGBBAA`, the `#` optional) or a CSS
/// color function (`rgb(…)` or `rgba(…)`, or just the numbers), with channels from 0 to 255
/// and alpha from 0 to 1 or as a percentage. Commas, spaces and CSS's `/` before alpha all
/// separate values.
pub(in crate::dashboard) fn parse_color(text: &str) -> Option<[u8; 4]> {
    let text = text.trim();
    let digits = text.strip_prefix('#').unwrap_or(text);
    if matches!(digits.len(), 3 | 4 | 6 | 8) && digits.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        let value = |index: usize, width: usize| {
            let part = &digits[index * width..index * width + width];
            let value = u8::from_str_radix(part, 16).ok()?;
            Some(if width == 1 { value * 17 } else { value })
        };
        let width = if digits.len() <= 4 { 1 } else { 2 };
        let alpha = if digits.len().is_multiple_of(3) {
            255
        } else {
            value(3, width)?
        };
        return Some([value(0, width)?, value(1, width)?, value(2, width)?, alpha]);
    }
    let lower = text.to_ascii_lowercase();
    let inner = ["rgba(", "rgb("]
        .iter()
        .find_map(|prefix| lower.strip_prefix(prefix))
        .map_or(Some(lower.as_str()), |rest| rest.strip_suffix(')'))?;
    let parts: Vec<&str> = inner
        .split(|character: char| character == ',' || character == '/' || character.is_whitespace())
        .filter(|part| !part.is_empty())
        .collect();
    if !matches!(parts.len(), 3 | 4) {
        return None;
    }
    let channel = |part: &str| part.parse::<u8>().ok();
    let alpha = match parts.get(3) {
        None => 255,
        Some(part) => {
            let (number, scale) = match part.strip_suffix('%') {
                Some(number) => (number, 100.0),
                None => (*part, 1.0),
            };
            let value: f32 = number.parse().ok()?;
            if !(0.0..=scale).contains(&value) {
                return None;
            }
            (value / scale * 255.0).round() as u8
        }
    };
    Some([
        channel(parts[0])?,
        channel(parts[1])?,
        channel(parts[2])?,
        alpha,
    ])
}

/// A checkerboard under translucent colors.
fn checker(painter: &Painter, rect: Rect) {
    const CELL: f32 = 5.0;
    painter.rect_filled(rect, 0, Color32::from_gray(204));
    let painter = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
    let (columns, rows) = (
        (rect.width() / CELL).ceil() as usize,
        (rect.height() / CELL).ceil() as usize,
    );
    for row in 0..rows {
        for column in (row % 2..columns).step_by(2) {
            let min = rect.min + vec2(column as f32 * CELL, row as f32 * CELL);
            painter.rect_filled(
                Rect::from_min_size(min, vec2(CELL, CELL)),
                0,
                Color32::from_gray(255),
            );
        }
    }
}

/// A swatch of `rgba`, over a checkerboard when it is translucent.
fn swatch(painter: &Painter, rect: Rect, rgba: [u8; 4], border: Color32) {
    if rgba[3] < 255 {
        checker(painter, rect);
    }
    painter.rect_filled(rect, 3, color(rgba));
    painter.rect_stroke(rect, 3, Stroke::new(1.0, border), StrokeKind::Inside);
}

/// The picker's hue, saturation and brightness for `rgba`. They come from the color channels
/// alone, so a fully transparent color keeps its hue for when its alpha is raised.
fn to_hsva([r, g, b, a]: [u8; 4]) -> Hsva {
    Hsva {
        a: f32::from(a) / 255.0,
        ..Hsva::from_srgba_unmultiplied([r, g, b, 255])
    }
}

fn from_hsva(hsva: Hsva) -> [u8; 4] {
    let [r, g, b, _] = Hsva { a: 1.0, ..hsva }.to_srgba_unmultiplied();
    [r, g, b, (hsva.a.clamp(0.0, 1.0) * 255.0).round() as u8]
}

/// A 36-high field showing a color's swatch and hex value. Clicking it opens a picker with a
/// saturation and brightness square, hue and alpha sliders, and hex and `rgba()` fields.
/// The caller keeps whether the picker is open, so the dashboard can close it like its other
/// popovers.
pub(in crate::dashboard) fn color_field(
    ui: &mut Ui,
    id: Id,
    label: &str,
    rgba: &mut [u8; 4],
    open: bool,
) -> ColorFieldOutput {
    let colors = Tokens::get(ui);
    let size = vec2(FIELD_WIDTH, Tokens::CONTROL_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let hex = format_hex(*rgba);
    response.widget_info(|| {
        WidgetInfo::labeled(
            WidgetType::Button,
            ui.is_enabled(),
            format!("{label}, {hex}"),
        )
    });
    let hover = if open {
        1.0
    } else {
        super::motion::hover(ui.ctx(), &response)
    };
    let fill = colors.control.lerp_to_gamma(colors.control_hover, hover);
    let painter = ui.painter();
    painter.rect(
        rect,
        Tokens::CONTROL_RADIUS,
        fill,
        Stroke::new(1.0, colors.border),
        StrokeKind::Inside,
    );
    let swatch_rect =
        Rect::from_center_size(pos2(rect.left() + 20.0, rect.center().y), vec2(18.0, 18.0));
    swatch(painter, swatch_rect, *rgba, colors.border);
    let text = painter.layout_no_wrap(hex, Tokens::mono(Tokens::SECONDARY), colors.fg);
    painter.galley(
        pos2(
            swatch_rect.right() + Tokens::CONTROL_GAP,
            rect.center().y - text.size().y / 2.0,
        ),
        text,
        colors.fg,
    );
    focus_ring(ui, &response, Tokens::CONTROL_RADIUS);
    picker_popover(ui, id, &response, Align::Max, rgba, open)
}

/// A chip of `width` showing a color's swatch and its name, for grids of colors. Clicking it
/// opens the same picker as `color_field`; hovering it shows `hint` and the hex value.
pub(in crate::dashboard) fn color_chip(
    ui: &mut Ui,
    id: Id,
    label: &str,
    hint: &str,
    rgba: &mut [u8; 4],
    open: bool,
    width: f32,
) -> ColorFieldOutput {
    let colors = Tokens::get(ui);
    let (rect, response) =
        ui.allocate_exact_size(vec2(width, Tokens::SMALL_HEIGHT), Sense::click());
    let hex = format_hex(*rgba);
    response.widget_info(|| {
        WidgetInfo::labeled(
            WidgetType::Button,
            ui.is_enabled(),
            format!("{label}, {hex}"),
        )
    });
    let response = response.on_hover_text(if hint.is_empty() {
        hex.clone()
    } else {
        format!("{hint} {hex}")
    });
    let hover = if open {
        1.0
    } else {
        super::motion::hover(ui.ctx(), &response)
    };
    let fill = colors.control.lerp_to_gamma(colors.control_hover, hover);
    let painter = ui.painter();
    painter.rect(
        rect,
        Tokens::CONTROL_RADIUS,
        fill,
        Stroke::new(1.0, colors.border),
        StrokeKind::Inside,
    );
    let swatch_rect =
        Rect::from_center_size(pos2(rect.left() + 17.0, rect.center().y), vec2(14.0, 14.0));
    swatch(painter, swatch_rect, *rgba, colors.border);
    let left = swatch_rect.right() + Tokens::CONTROL_GAP;
    let mut job = eframe::egui::text::LayoutJob::simple_singleline(
        label.to_owned(),
        eframe::egui::FontId::proportional(Tokens::SECONDARY),
        colors.fg,
    );
    job.wrap.max_width = (rect.right() - 10.0 - left).max(0.0);
    job.wrap.max_rows = 1;
    let text = painter.layout_job(job);
    painter.galley(
        pos2(left, rect.center().y - text.size().y / 2.0),
        text,
        colors.fg,
    );
    focus_ring(ui, &response, Tokens::CONTROL_RADIUS);
    picker_popover(ui, id, &response, Align::Min, rgba, open)
}

/// Toggles the picker on a click of its field and shows it under the field while open.
fn picker_popover(
    ui: &Ui,
    id: Id,
    field: &Response,
    align: Align,
    rgba: &mut [u8; 4],
    open: bool,
) -> ColorFieldOutput {
    let mut open = open ^ field.clicked();
    let mut changed = false;
    if open {
        let ctx = ui.ctx().clone();
        let output = anchored_popover(&ctx, id.with("popover"), field.rect, align, |ui| {
            picker(ui, id, rgba)
        });
        changed = output.inner;
        open &= !output.dismissed;
    }
    ColorFieldOutput { changed, open }
}

pub(in crate::dashboard) struct ColorFieldOutput {
    pub changed: bool,
    /// Whether the picker should stay open: false once it is dismissed.
    pub open: bool,
}

/// The hue, saturation and brightness the picker shows, kept while it is open so the hue
/// survives a grey or black, which have none of their own.
#[derive(Clone, Copy)]
struct PickerState {
    hsva: Hsva,
    rgba: [u8; 4],
}

fn picker(ui: &mut Ui, id: Id, rgba: &mut [u8; 4]) -> bool {
    let state_id = id.with("state");
    let mut state = ui
        .data(|data| data.get_temp::<PickerState>(state_id))
        .filter(|state| state.rgba == *rgba)
        .unwrap_or(PickerState {
            hsva: to_hsva(*rgba),
            rgba: *rgba,
        });
    ui.set_width(PICKER_WIDTH);
    ui.spacing_mut().item_spacing.y = 10.0;
    let mut moved = saturation_value(ui, &mut state.hsva);
    moved |= slider(ui, &mut state.hsva, Channel::Hue);
    moved |= slider(ui, &mut state.hsva, Channel::Alpha);
    let mut changed = false;
    if moved {
        state.rgba = from_hsva(state.hsva);
        changed = state.rgba != *rgba;
        *rgba = state.rgba;
    }
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = Tokens::CONTROL_GAP;
        let width = (PICKER_WIDTH - Tokens::CONTROL_GAP) / 2.0;
        for (field, format) in [
            ("hex", format_hex as fn([u8; 4]) -> String),
            ("rgba", format_rgba),
        ] {
            if let Some(typed) = text_color(ui, id.with(field), *rgba, format, width) {
                changed |= typed != *rgba;
                *rgba = typed;
                state = PickerState {
                    hsva: to_hsva(typed),
                    rgba: typed,
                };
            }
        }
    });
    ui.data_mut(|data| data.insert_temp(state_id, state));
    changed
}

/// A text field holding `rgba` in `format`. While it has focus it keeps what was typed;
/// a valid color is returned as soon as it parses.
fn text_color(
    ui: &mut Ui,
    id: Id,
    rgba: [u8; 4],
    format: fn([u8; 4]) -> String,
    width: f32,
) -> Option<[u8; 4]> {
    let draft_id = id.with("draft");
    let focused = ui.memory(|memory| memory.has_focus(id));
    let mut text = ui
        .data(|data| data.get_temp::<String>(draft_id))
        .filter(|_| focused)
        .unwrap_or_else(|| format(rgba));
    let response = text_field(ui, id, &mut text, "", width);
    let parsed = response.changed().then(|| parse_color(&text)).flatten();
    if response.has_focus() {
        ui.data_mut(|data| data.insert_temp(draft_id, text));
    } else {
        ui.data_mut(|data| data.remove::<String>(draft_id));
    }
    parsed
}

fn saturation_value(ui: &mut Ui, hsva: &mut Hsva) -> bool {
    const STEPS: u32 = 24;
    let colors = Tokens::get(ui);
    let (rect, response) =
        ui.allocate_exact_size(vec2(PICKER_WIDTH, SQUARE_HEIGHT), Sense::click_and_drag());
    let mut changed = false;
    if let Some(pointer) = response.interact_pointer_pos() {
        hsva.s = ((pointer.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
        hsva.v = 1.0 - ((pointer.y - rect.top()) / rect.height()).clamp(0.0, 1.0);
        changed = true;
    }
    let mut mesh = Mesh::default();
    for row in 0..=STEPS {
        for column in 0..=STEPS {
            let (x, y) = (column as f32 / STEPS as f32, row as f32 / STEPS as f32);
            mesh.colored_vertex(
                rect.min + vec2(x * rect.width(), y * rect.height()),
                Color32::from(Hsva::new(hsva.h, x, 1.0 - y, 1.0)),
            );
        }
    }
    add_grid(&mut mesh, STEPS, STEPS);
    let painter = ui.painter();
    painter.add(Shape::mesh(mesh));
    painter.rect_stroke(rect, 0, Stroke::new(1.0, colors.border), StrokeKind::Inside);
    let marker = pos2(
        rect.left() + hsva.s * rect.width(),
        rect.top() + (1.0 - hsva.v) * rect.height(),
    );
    handle(painter, marker);
    changed
}

#[derive(Clone, Copy, PartialEq)]
enum Channel {
    Hue,
    Alpha,
}

fn slider(ui: &mut Ui, hsva: &mut Hsva, channel: Channel) -> bool {
    const STEPS: u32 = 36;
    let colors = Tokens::get(ui);
    let (rect, response) =
        ui.allocate_exact_size(vec2(PICKER_WIDTH, SLIDER_HEIGHT), Sense::click_and_drag());
    let mut changed = false;
    if let Some(pointer) = response.interact_pointer_pos() {
        let value = ((pointer.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
        match channel {
            Channel::Hue => hsva.h = value,
            Channel::Alpha => hsva.a = value,
        }
        changed = true;
    }
    let painter = ui.painter();
    if channel == Channel::Alpha {
        checker(painter, rect);
    }
    let mut mesh = Mesh::default();
    for column in 0..=STEPS {
        let x = column as f32 / STEPS as f32;
        let fill = match channel {
            Channel::Hue => Color32::from(Hsva::new(x, 1.0, 1.0, 1.0)),
            Channel::Alpha => Color32::from(Hsva { a: x, ..*hsva }),
        };
        for y in [rect.top(), rect.bottom()] {
            mesh.colored_vertex(pos2(rect.left() + x * rect.width(), y), fill);
        }
    }
    for column in 0..STEPS {
        let index = column * 2;
        mesh.add_triangle(index, index + 1, index + 2);
        mesh.add_triangle(index + 1, index + 3, index + 2);
    }
    painter.add(Shape::mesh(mesh));
    painter.rect_stroke(rect, 0, Stroke::new(1.0, colors.border), StrokeKind::Inside);
    let value = match channel {
        Channel::Hue => hsva.h,
        Channel::Alpha => hsva.a,
    };
    handle(
        painter,
        pos2(rect.left() + value * rect.width(), rect.center().y),
    );
    changed
}

/// Two triangles per cell of a grid of `(columns + 1) × (rows + 1)` vertices, row by row.
fn add_grid(mesh: &mut Mesh, columns: u32, rows: u32) {
    let stride = columns + 1;
    for row in 0..rows {
        for column in 0..columns {
            let index = row * stride + column;
            mesh.add_triangle(index, index + 1, index + stride);
            mesh.add_triangle(index + 1, index + stride + 1, index + stride);
        }
    }
}

/// A ring that shows on any color: white with a dark outline.
fn handle(painter: &Painter, center: Pos2) {
    painter.circle_stroke(
        center,
        6.0,
        Stroke::new(3.0, Color32::from_black_alpha(140)),
    );
    painter.circle_stroke(center, 6.0, Stroke::new(1.5, Color32::WHITE));
}

const TILE_WIDTH: f32 = 112.0;
const PREVIEW_HEIGHT: f32 = 64.0;
const TILE_RADIUS: u8 = 8;

/// A theme choice: a small preview of the theme's colors with its name below. `previews`
/// holds one theme, or two shown side by side for a choice that switches between them.
pub(in crate::dashboard) fn theme_tile(
    ui: &mut Ui,
    id: Id,
    label: &str,
    previews: &[ThemeColors],
    selected: bool,
) -> Response {
    let colors = Tokens::get(ui);
    let label_font = if selected {
        Tokens::medium(Tokens::SECONDARY)
    } else {
        FontId::proportional(Tokens::SECONDARY)
    };
    let text = ui.painter().layout_no_wrap(
        label.to_owned(),
        label_font,
        if selected { colors.fg } else { colors.fg_muted },
    );
    let height = PREVIEW_HEIGHT + 6.0 + text.size().y;
    let (rect, _) = ui.allocate_exact_size(vec2(TILE_WIDTH, height), Sense::hover());
    let response = ui.interact(rect, id, Sense::click());
    response.widget_info(|| {
        WidgetInfo::selected(WidgetType::RadioButton, ui.is_enabled(), selected, label)
    });
    let preview = Rect::from_min_size(rect.min, vec2(TILE_WIDTH, PREVIEW_HEIGHT));
    let painter = ui.painter();
    let part = preview.width() / previews.len().max(1) as f32;
    for (index, theme) in previews.iter().enumerate() {
        let clip = Rect::from_min_size(
            preview.min + vec2(part * index as f32, 0.0),
            vec2(part, preview.height()),
        );
        paint_preview(&painter.with_clip_rect(clip), preview, theme);
    }
    let ring = if selected {
        Stroke::new(2.0, colors.fg)
    } else {
        let hover = super::motion::hover(ui.ctx(), &response);
        Stroke::new(1.0, colors.border.lerp_to_gamma(colors.fg_subtle, hover))
    };
    painter.rect_stroke(preview, TILE_RADIUS, ring, StrokeKind::Inside);
    let text_color = if selected { colors.fg } else { colors.fg_muted };
    painter.galley(
        pos2(preview.left(), preview.bottom() + 6.0),
        text,
        text_color,
    );
    focus_ring(ui, &response, TILE_RADIUS);
    response
}

/// A card on the theme's background, with a title, a line of secondary text and an accent
/// button.
fn paint_preview(painter: &Painter, preview: Rect, theme: &ThemeColors) {
    painter.rect_filled(preview, TILE_RADIUS, color(theme.background));
    let card = Rect::from_min_max(
        preview.min + vec2(12.0, 12.0),
        preview.max - vec2(12.0, 0.0),
    );
    painter.rect(
        card,
        CornerRadius {
            nw: 6,
            ne: 6,
            sw: 0,
            se: 0,
        },
        color(theme.surface),
        Stroke::new(1.0, color(theme.border)),
        StrokeKind::Inside,
    );
    let left = card.left() + 9.0;
    let bar = |y: f32, width: f32, height: f32, fill: [u8; 4]| {
        painter.rect_filled(
            Rect::from_min_size(pos2(left, y), vec2(width, height)),
            height / 2.0,
            color(fill),
        );
    };
    bar(card.top() + 10.0, card.width() * 0.45, 5.0, theme.text);
    bar(
        card.top() + 20.0,
        card.width() * 0.7,
        4.0,
        theme.secondary_text,
    );
    bar(card.top() + 32.0, 26.0, 9.0, theme.accent);
}

/// Equal-width color chips in rows, so they line up in columns. `open` is the title whose
/// picker is open; returns the titles whose colors changed.
pub(in crate::dashboard) fn color_grid(
    ui: &mut Ui,
    open: &mut Option<&'static str>,
    prefix: &str,
    items: Vec<(&'static str, &'static str, &mut [u8; 4])>,
) -> Vec<&'static str> {
    const MIN_CHIP: f32 = 150.0;
    let gap = Tokens::CONTROL_GAP;
    let width = ui.available_width();
    let columns = (((width + gap) / (MIN_CHIP + gap)).floor() as usize).clamp(1, 5);
    let chip = ((width - gap * (columns - 1) as f32) / columns as f32).floor();
    let mut changed = Vec::new();
    let mut items = items.into_iter().peekable();
    while items.peek().is_some() {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (title, hint, rgba) in items.by_ref().take(columns) {
                let was_open = *open == Some(title);
                let field = color_chip(
                    ui,
                    Id::new((prefix, title)),
                    title,
                    hint,
                    rgba,
                    was_open,
                    chip,
                );
                if field.changed {
                    changed.push(title);
                }
                if field.open != was_open {
                    *open = field.open.then_some(title);
                }
            }
        });
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_and_css_colors_parse() {
        for (text, expected) in [
            ("#1a2b3c", [0x1a, 0x2b, 0x3c, 255]),
            ("1A2B3C", [0x1a, 0x2b, 0x3c, 255]),
            ("#1a2b3c80", [0x1a, 0x2b, 0x3c, 0x80]),
            ("#abc", [0xaa, 0xbb, 0xcc, 255]),
            ("#abc8", [0xaa, 0xbb, 0xcc, 0x88]),
            ("rgb(10, 20, 30)", [10, 20, 30, 255]),
            ("rgba(10, 20, 30, 0.5)", [10, 20, 30, 128]),
            ("RGBA(10,20,30,50%)", [10, 20, 30, 128]),
            ("rgb(10 20 30 / 0.25)", [10, 20, 30, 64]),
            ("10, 20, 30, 1", [10, 20, 30, 255]),
            ("  #FFF  ", [255, 255, 255, 255]),
        ] {
            assert_eq!(parse_color(text), Some(expected), "{text}");
        }
        for text in [
            "",
            "#12345",
            "#ggg",
            "rgb(256, 0, 0)",
            "rgba(1, 2, 3, 1.5)",
            "rgba(1, 2, 3, 101%)",
            "rgb(1, 2)",
            "rgb(1, 2, 3",
            "1, 2, 3, 4, 5",
        ] {
            assert_eq!(parse_color(text), None, "{text}");
        }
    }

    #[test]
    fn formatted_colors_read_back() {
        for rgba in [
            [0, 0, 0, 255],
            [18, 52, 86, 255],
            [255, 128, 1, 128],
            [9, 9, 11, 0],
        ] {
            assert_eq!(parse_color(&format_hex(rgba)), Some(rgba));
            let css = parse_color(&format_rgba(rgba)).unwrap();
            assert_eq!(&css[..3], &rgba[..3]);
            assert!(css[3].abs_diff(rgba[3]) <= 1, "{css:?} {rgba:?}");
        }
        assert_eq!(format_hex([0x1a, 0x2b, 0x3c, 255]), "#1A2B3C");
        assert_eq!(format_rgba([1, 2, 3, 255]), "rgba(1, 2, 3, 1)");
        assert_eq!(format_rgba([1, 2, 3, 128]), "rgba(1, 2, 3, 0.502)");
        for alpha in 0..=255 {
            let rgba = [17, 34, 51, alpha];
            assert_eq!(parse_color(&format_rgba(rgba)), Some(rgba), "alpha {alpha}");
        }
    }

    #[test]
    fn a_transparent_color_keeps_its_hue_when_its_alpha_is_raised() {
        let mut hsva = to_hsva([255, 0, 0, 0]);
        hsva.a = 1.0;
        assert_eq!(from_hsva(hsva), [255, 0, 0, 255]);
        for rgba in [
            [17, 34, 51, 1],
            [255, 255, 255, 0],
            [9, 9, 11, 255],
            [200, 100, 50, 128],
        ] {
            let back = from_hsva(to_hsva(rgba));
            for (a, b) in back.iter().zip(&rgba) {
                assert!(a.abs_diff(*b) <= 1, "{rgba:?} came back as {back:?}");
            }
        }
    }
}
