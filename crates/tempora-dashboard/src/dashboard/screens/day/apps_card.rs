//! The Apps card: the day's apps of a minute or more with their focused time and share of the
//! day, the rest folded into one row.

use std::collections::HashMap;

use eframe::egui::{Align, FontId, Ui};

use crate::dashboard::format;
use crate::dashboard::theme::Tokens;

use super::card::{self, FOLD_ROW, FULL_ROW};
use super::*;

/// The most apps of a minute or more shown as full rows; the rest fold in with the apps under
/// a minute.
const TOP: usize = 10;
/// Columns for a row `width` wide: icon, name, bar, time, share. A narrow card tightens the
/// bar so the name keeps its room.
fn columns(width: f32) -> [Option<f32>; 5] {
    let bar = if width < 480.0 { 72.0 } else { 120.0 };
    [Some(28.0), None, Some(bar), Some(56.0), Some(44.0)]
}
const GAP: f32 = 14.0;

/// The card. Beside a taller card ending at `reach`, it uses the room for more rows instead
/// of folding apps away. Returns its action.
pub(super) fn apps_card(
    ui: &mut Ui,
    vm: &DayVm,
    palette: &HashMap<String, eframe::egui::Color32>,
    viewport_bottom: f32,
    online: bool,
    reach: Option<f32>,
) -> Option<DayAction> {
    let (focused, unfocused): (Vec<&DayApp>, Vec<&DayApp>) =
        vm.apps.iter().partition(|app| app.focused_ms > 0);
    let meta = format!(
        "{} total · {}",
        format::duration(vm.focused_ms),
        match focused.len() {
            1 => "1 app".to_owned(),
            count => format!("{count} apps"),
        }
    );
    let tip = (!unfocused.is_empty()).then(|| {
        let names: Vec<&str> = unfocused.iter().map(|app| app.name.as_str()).collect();
        format!(
            "Also running in the background, never in front: {}",
            names.join(", ")
        )
    });
    card::day_card(ui, "Apps", &meta, tip.as_deref(), |ui| {
        let mut action = None;
        crate::dashboard::screens::fitted_list(
            viewport_bottom,
            ui,
            "day-apps",
            card::CARD_BOTTOM,
            |ui| {
                let top = focused.first().map_or(1, |app| app.focused_ms.max(1));
                // Every app of a minute or more, up to `TOP`, is a row; the rest fold into one.
                // A single leftover app is shown as itself rather than folded alone.
                let minute = focused
                    .iter()
                    .filter(|app| app.focused_ms >= MINUTE)
                    .count();
                let mut cut = minute.min(TOP);
                if focused.len() - cut == 1 {
                    cut = focused.len();
                }
                // Beside a taller Sessions card, every app is listed while they all fit
                // above its bottom edge: the room shows more apps rather than staying empty.
                let room = reach.map_or(0.0, |bottom| {
                    bottom - widgets::TITLED_TABLE_BOTTOM - 1.0 - ui.cursor().top()
                });
                if focused.len() as f32 * FULL_ROW <= room {
                    cut = focused.len();
                }
                let (shown, rest) = focused.split_at(cut);
                for app in shown {
                    let next = app_row(ui, app, vm.focused_ms, top, palette, online);
                    action = next.or(action.take());
                }
                if rest.is_empty() {
                    return;
                }
                if more_row(ui, rest, vm.focused_ms, top) {
                    for app in rest {
                        let next = app_row(ui, app, vm.focused_ms, top, palette, online);
                        action = next.or(action.take());
                    }
                }
            },
        );
        action
    })
}

fn app_row(
    ui: &mut Ui,
    app: &DayApp,
    total: i64,
    top: i64,
    palette: &HashMap<String, eframe::egui::Color32>,
    online: bool,
) -> Option<DayAction> {
    let colors = Tokens::get(ui);
    let share = format::percent(app.focused_ms, total);
    let duration = format::duration(app.focused_ms);
    let label = format!(
        "{}, {duration} focused{}. Open details. Right-click for options.",
        app.name,
        share
            .map(|share| format!(", {share}% of the day"))
            .unwrap_or_default()
    );
    let (response, inner) = card::list_row(
        ui,
        ui.id().with(("day-app", &app.key)),
        FULL_ROW,
        &label,
        true,
        false,
    );
    let cells = card::cells(inner, &columns(inner.width()), GAP);
    let y = inner.center().y;
    card::icon(ui, cells[0], Some(&app.key), &app.name, app.category);
    card::text(
        ui,
        cells[1],
        y,
        &app.name,
        FontId::proportional(Tokens::BODY),
        colors.fg,
        Align::Min,
    );
    // The bar is in the app's category color, as on the lane, turning to the app's own color
    // while the row is hovered.
    let hover = crate::dashboard::widgets::motion::hover(ui.ctx(), &response);
    let color = colors
        .category(app.category)
        .lerp_to_gamma(app_color(Some(&app.key), palette), hover);
    card::bar(ui, cells[2], &[(color, app.focused_ms as f32 / top as f32)]);
    card::text(
        ui,
        cells[3],
        y,
        &duration,
        Tokens::mono_medium(Tokens::SECONDARY),
        colors.fg,
        Align::Max,
    );
    card::text(
        ui,
        cells[4],
        y,
        &share.map_or_else(String::new, |share| format!("{share}%")),
        FontId::proportional(Tokens::SECONDARY),
        colors.fg_subtle,
        Align::Max,
    );
    row_action(ui, &response, &app.key, online)
}

/// The collapsed "N more apps" row with their combined time. Returns whether it is open.
fn more_row(ui: &mut Ui, rest: &[&DayApp], total: i64, top: i64) -> bool {
    let colors = Tokens::get(ui);
    let id = ui.id().with("day-apps-more");
    let mut expanded = ui
        .ctx()
        .data_mut(|data| data.get_temp::<bool>(id))
        .unwrap_or(false);
    let ms: i64 = rest.iter().map(|app| app.focused_ms).sum();
    let title = if rest.iter().any(|app| app.focused_ms >= MINUTE) {
        format!("{} more apps", rest.len())
    } else {
        format!("{} apps under 1 min", rest.len())
    };
    let label = format!(
        "{title}, {}. {}",
        format::duration(ms),
        if expanded { "Collapse." } else { "Expand." }
    );
    let (response, inner) = card::list_row(ui, id.with("row"), FOLD_ROW, &label, true, false);
    let cells = card::cells(inner, &columns(inner.width()), GAP);
    let y = inner.center().y;
    card::chevron(ui, cells[0], expanded);
    card::text(
        ui,
        cells[1],
        y,
        &title,
        FontId::proportional(Tokens::SECONDARY),
        colors.fg_muted,
        Align::Min,
    );
    card::bar(ui, cells[2], &[(Tokens::APP_OTHER, ms as f32 / top as f32)]);
    card::text(
        ui,
        cells[3],
        y,
        &format::duration(ms),
        Tokens::mono(Tokens::SECONDARY),
        colors.fg_muted,
        Align::Max,
    );
    card::text(
        ui,
        cells[4],
        y,
        &format::percent(ms, total).map_or_else(String::new, |share| format!("{share}%")),
        FontId::proportional(Tokens::SECONDARY),
        colors.fg_subtle,
        Align::Max,
    );
    if response.clicked() {
        expanded = !expanded;
        ui.ctx().data_mut(|data| data.insert_temp(id, expanded));
    }
    expanded
}
