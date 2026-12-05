//! The Sessions card: one row per session of the day. The quick switches between sessions and
//! the breaks get no rows; the lane shows them.

use std::collections::HashMap;

use chrono_tz::Tz;
use eframe::egui::{self, Align, Color32, FontId, Id, Response, Ui};
use tempora::model::Category;

use crate::dashboard::format;
use crate::dashboard::screens::pointer_anchor;
use crate::dashboard::theme::Tokens;

use super::card::{self, FULL_ROW};
use super::*;

/// Where the card leaves the session under the pointer, for the lane to outline next frame.
pub(super) fn session_preview_id() -> Id {
    Id::new("day-session-preview")
}

/// Columns for a row `width` wide: time, icon, title, mix bar, duration. A narrow card
/// tightens the time and the bar so the title keeps its room.
fn columns(width: f32) -> [Option<f32>; 5] {
    if width < 640.0 {
        [Some(112.0), Some(32.0), None, Some(72.0), Some(64.0)]
    } else {
        [Some(132.0), Some(32.0), None, Some(120.0), Some(64.0)]
    }
}
const GAP: f32 = 16.0;
/// Rows outside the lane window keep this much of their opacity.
const OUTSIDE_OPACITY: f32 = 0.4;

/// What the Sessions card needs besides its rows.
pub(super) struct SessionsContext<'a> {
    pub palette: &'a HashMap<String, eframe::egui::Color32>,
    pub categories: &'a HashMap<String, Category>,
    /// The lane window; rows outside it are dimmed.
    pub window: (i64, i64),
    /// The session the lane is zoomed to.
    pub selected: Option<(i64, i64)>,
    pub zone: Tz,
    pub online: bool,
}

/// The card at its natural height. Returns its action.
pub(super) fn sessions_card(
    ui: &mut Ui,
    sessions: &[Session],
    context: &SessionsContext,
    viewport_bottom: f32,
) -> Option<DayAction> {
    let mut hovered = None;
    let meta = match sessions.len() {
        1 => "1 session".to_owned(),
        count => format!("{count} sessions"),
    };
    let action = card::day_card(
        ui,
        "Sessions",
        &meta,
        Some("Switches away under 2 minutes are folded into the session around them."),
        |ui| {
            let mut action = None;
            crate::dashboard::screens::fitted_list(
                viewport_bottom,
                ui,
                "sessions",
                card::CARD_BOTTOM,
                |ui| {
                    // Newest first, so today's current session is at the top, as in App detail.
                    for (index, session) in sessions.iter().rev().enumerate() {
                        let outside = session.end_ms <= context.window.0
                            || session.start_ms >= context.window.1;
                        let next = ui
                            .scope(|ui| {
                                if outside {
                                    ui.multiply_opacity(OUTSIDE_OPACITY);
                                }
                                session_row(ui, index, session, context, &mut hovered)
                            })
                            .inner;
                        if next.is_some() {
                            action = next;
                        }
                    }
                },
            );
            action
        },
    );
    ui.data_mut(|data| match hovered {
        Some(span) => {
            data.insert_temp(session_preview_id(), span);
        }
        None => data.remove::<(i64, i64)>(session_preview_id()),
    });
    action
}

fn session_row(
    ui: &mut Ui,
    index: usize,
    session: &Session,
    context: &SessionsContext,
    hovered: &mut Option<(i64, i64)>,
) -> Option<DayAction> {
    let colors = Tokens::get(ui);
    let app = session.app();
    let range = span_label(session.start_ms, session.end_ms, context.zone, "%H:%M");
    let length = format::duration(session.end_ms - session.start_ms);
    // A mixed session names its second app after the first, quieter: what the session was
    // mostly about reads first.
    let second = session.apps.get(1).filter(|_| session.mixed);
    let title = match second {
        Some(second) => format!("{} + {}", app.name, second.name),
        None => app.name.clone(),
    };
    let detail = session_detail(session);
    let category = app
        .key
        .as_ref()
        .and_then(|key| context.categories.get(key))
        .copied()
        .unwrap_or(Category::Other);
    // The session's time per app, most first, in the apps' colors: shown in the bar while the
    // row is hovered, and always in the bar's tooltip.
    let total: i64 = session.apps.iter().map(|app| app.ms).sum::<i64>().max(1);
    let segments: Vec<(Color32, f32)> = session
        .apps
        .iter()
        .map(|app| {
            let color = match &app.key {
                Some(key) => app_color(Some(key), context.palette),
                None => colors.fg_subtle,
            };
            (color, app.ms as f32 / total as f32)
        })
        .collect();
    // Otherwise the bar shows the session's time per category, in the lane's colors.
    let mut by_category: Vec<(Option<Category>, i64)> = Vec::new();
    for part in &session.apps {
        let category = part.key.as_ref().map(|key| {
            context
                .categories
                .get(key)
                .copied()
                .unwrap_or(Category::Other)
        });
        match by_category.iter_mut().find(|(seen, _)| *seen == category) {
            Some(entry) => entry.1 += part.ms,
            None => by_category.push((category, part.ms)),
        }
    }
    by_category.sort_by_key(|(_, ms)| std::cmp::Reverse(*ms));
    let category_segments: Vec<(Color32, f32)> = by_category
        .iter()
        .map(|(category, ms)| {
            let color = category.map_or(colors.fg_subtle, |category| colors.category(category));
            (color, *ms as f32 / total as f32)
        })
        .collect();
    let label = format!(
        "{title}{}, {range}, {length}. {detail}. Zoom the lane to it.{}",
        if session.mixed { " (mixed)" } else { "" },
        if !session.mixed && app.key.is_some() {
            " Right-click for options."
        } else {
            ""
        }
    );
    let (response, inner) = card::list_row(
        ui,
        ui.id().with(("session", index)),
        FULL_ROW,
        &label,
        true,
        context.selected == Some(session.span()),
    );
    let cells = card::cells(inner, &columns(inner.width()), GAP);
    let y = inner.center().y;
    card::text(
        ui,
        cells[0],
        y,
        &range,
        Tokens::mono(Tokens::SECONDARY),
        colors.fg_muted,
        Align::Min,
    );
    card::icon(ui, cells[1], app.key.as_deref(), &app.name, category);
    let name_rect = card::text(
        ui,
        cells[2],
        y,
        &app.name,
        Tokens::medium(Tokens::BODY),
        colors.fg,
        Align::Min,
    );
    if let Some(second) = second {
        let rest = cells[2].with_min_x((name_rect.right() + 6.0).min(cells[2].right()));
        if rest.width() >= 24.0 {
            card::text(
                ui,
                rest,
                y,
                &format!("· {}", second.name),
                FontId::proportional(Tokens::BODY),
                colors.fg_muted,
                Align::Min,
            );
        }
    }
    let shown = if response.hovered() {
        &segments
    } else {
        &category_segments
    };
    card::bar(ui, cells[3], &fold_slivers(shown, colors.fg_subtle));
    // Over the bar, its breakdown follows the pointer.
    let bar_area =
        egui::Rect::from_center_size(cells[3].center(), egui::vec2(cells[3].width(), 20.0));
    if response.hovered() && ui.rect_contains_pointer(bar_area) {
        egui::Tooltip::always_open(
            ui.ctx().clone(),
            ui.layer_id(),
            response.id.with("mix"),
            egui::PopupAnchor::Pointer,
        )
        .gap(14.0)
        .show(|ui| mix_tip(ui, session, &segments));
    }
    card::text(
        ui,
        cells[4],
        y,
        &length,
        Tokens::mono_medium(Tokens::SECONDARY),
        colors.fg,
        Align::Max,
    );
    if response.hovered() {
        *hovered = Some(session.span());
    }
    if response.clicked() {
        return Some(DayAction::Session(session.span()));
    }
    match (&app.key, session.mixed) {
        (Some(key), false) => row_action(ui, &response, key, context.online)
            .filter(|action| !matches!(action, DayAction::OpenApp(_))),
        _ => None,
    }
}

/// Bar segments under this share of a session fold into one tail, so a few seconds in
/// another app don't paint a confetti of slivers at the bar's end.
const SLIVER_SHARE: f32 = 0.05;

/// `segments` with those under `SLIVER_SHARE` folded into one `tail` colored segment at the
/// end. A single small segment keeps its own color.
fn fold_slivers(segments: &[(Color32, f32)], tail: Color32) -> Vec<(Color32, f32)> {
    let (kept, small): (Vec<_>, Vec<_>) = segments
        .iter()
        .partition(|(_, share)| *share >= SLIVER_SHARE);
    if small.len() < 2 {
        return segments.to_vec();
    }
    kept.into_iter()
        .copied()
        .chain(std::iter::once((
            tail,
            small.iter().map(|(_, share)| share).sum(),
        )))
        .collect()
}

/// Most apps a mix tooltip lists before "+N more".
const TIP_APPS: usize = 4;

/// The mix bar's tooltip: each app's swatch, name and time, most first.
fn mix_tip(ui: &mut Ui, session: &Session, segments: &[(Color32, f32)]) {
    let colors = Tokens::get(ui);
    // Tooltip rows size to their text, not to the app's control height.
    ui.spacing_mut().interact_size.y = 0.0;
    ui.spacing_mut().item_spacing = egui::vec2(8.0, 4.0);
    for (app, (color, _)) in session.apps.iter().zip(segments).take(TIP_APPS) {
        ui.horizontal(|ui| {
            crate::dashboard::widgets::swatch(ui, *color, 8.0);
            ui.label(
                egui::RichText::new(&app.name)
                    .size(Tokens::SECONDARY)
                    .color(colors.fg),
            );
            ui.label(
                egui::RichText::new(format::duration(app.ms))
                    .font(Tokens::mono(Tokens::SECONDARY))
                    .color(colors.fg_muted),
            );
        });
    }
    let more = session.apps.len().saturating_sub(TIP_APPS);
    if more > 0 {
        ui.label(
            egui::RichText::new(format!("+{more} more"))
                .size(Tokens::CAPTION)
                .color(colors.fg_subtle),
        );
    }
}

/// The breakdown behind a session, for its accessible name: "Quake Live 22m · brief switches to
/// Vesktop, Brave" or "No interruptions"; for a mixed session, its top apps and switches.
pub(super) fn session_detail(session: &Session) -> String {
    let app = session.app();
    if session.mixed {
        let mut parts: Vec<String> = session
            .apps
            .iter()
            .take(3)
            .map(|app| format!("{} {}", app.name, format::duration(app.ms)))
            .collect();
        parts.push(format!("{} switches", session.switches));
        return parts.join(" · ");
    }
    let others = &session.apps[1..];
    let away = match others {
        [] => return "No interruptions".into(),
        [other] => format!(
            "{} brief switch{} to {}",
            session.switches,
            if session.switches == 1 { "" } else { "es" },
            other.name
        ),
        others => {
            let names: Vec<&str> = others.iter().take(3).map(|app| app.name.as_str()).collect();
            let more = others.len().saturating_sub(3);
            let more = if more > 0 {
                format!(" +{more}")
            } else {
                String::new()
            };
            format!("brief switches to {}{more}", names.join(", "))
        }
    };
    format!("{} {} · {away}", app.name, format::duration(app.ms))
}

/// What an app row does: a click opens the app, a right-click opens its menu at the pointer,
/// and F2 edits it while the recorder is online.
pub(super) fn row_action(ui: &Ui, row: &Response, key: &str, online: bool) -> Option<DayAction> {
    if row.clicked() {
        Some(DayAction::OpenApp(key.to_owned()))
    } else if row.secondary_clicked() {
        row.interact_pointer_pos()
            .map(|pos| DayAction::Menu(key.to_owned(), pointer_anchor(pos)))
    } else if online && row.has_focus() && ui.input(|input| input.key_pressed(egui::Key::F2)) {
        Some(DayAction::Edit(key.to_owned()))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slivers_fold_into_one_tail_but_a_lone_one_keeps_its_color() {
        let (red, blue, green, pink, tail) = (
            Color32::RED,
            Color32::BLUE,
            Color32::GREEN,
            Color32::from_rgb(255, 0, 255),
            Color32::GRAY,
        );
        let folded = fold_slivers(
            &[(red, 0.7), (blue, 0.24), (green, 0.04), (pink, 0.02)],
            tail,
        );
        assert_eq!(folded.len(), 3);
        assert_eq!(&folded[..2], [(red, 0.7), (blue, 0.24)]);
        assert_eq!(folded[2].0, tail);
        assert!((folded[2].1 - 0.06).abs() < 1e-6);
        // One small segment alone stays itself: a tail of one would only hide its color.
        let lone = [(red, 0.97), (green, 0.03)];
        assert_eq!(fold_slivers(&lone, tail), lone);
    }
}
