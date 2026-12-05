//! How the lane draws: block colors and dimming, the highlight, and block tooltips.

use std::collections::HashMap;

use chrono_tz::Tz;
use eframe::egui;

use crate::dashboard::format;
use crate::dashboard::theme::Tokens;
use crate::dashboard::widgets::{self, LaneStyle};

use super::*;

/// "{start}–{end} · N switches: brave 3m, vesktop 1m, Spotify <1m", naming at most four apps.
pub(super) fn run_description(run: &SliverRun, zone: Tz) -> String {
    let mut names: Vec<String> = run
        .apps
        .iter()
        .take(RUN_APPS_SHOWN)
        .map(|(name, ms)| format!("{name} {}", format::duration(*ms)))
        .collect();
    let more = run.apps.len().saturating_sub(RUN_APPS_SHOWN);
    if more > 0 {
        names.push(format!("+{more} more"));
    }
    format!(
        "{}–{} · {} switches: {}",
        format::local(run.start_ms, zone, "%H:%M"),
        format::local(run.end_ms, zone, "%H:%M"),
        run.switches,
        names.join(", ")
    )
}

/// The brief times away inside a stretch, like "briefly away 2×: Brave 40s, Desktop 10s",
/// or `None` for a stretch without any.
pub(super) fn away_summary(stretch: &Stretch) -> Option<String> {
    if stretch.breaks == 0 {
        return None;
    }
    let mut names: Vec<String> = stretch
        .away
        .iter()
        .take(RUN_APPS_SHOWN)
        .map(|(name, ms)| format!("{name} {}", format::duration(*ms)))
        .collect();
    let more = stretch.away.len().saturating_sub(RUN_APPS_SHOWN);
    if more > 0 {
        names.push(format!("+{more} more"));
    }
    Some(format!(
        "briefly away {}×: {}",
        stretch.breaks,
        names.join(", ")
    ))
}

/// Every app used in a stretch with its time there, most first: its own apps and what took
/// over during brief times away alike, as the session tooltips list them.
fn apps_in(stretch: &Stretch) -> Vec<(String, i64)> {
    let mut apps: Vec<(String, i64)> = stretch
        .apps
        .iter()
        .map(|(block, ms)| (block.label().to_owned(), *ms))
        .collect();
    for (name, ms) in &stretch.away {
        match apps.iter_mut().find(|(seen, _)| seen == name) {
            Some(app) => app.1 += ms,
            None => apps.push((name.clone(), *ms)),
        }
    }
    apps.sort_by_key(|(_, ms)| std::cmp::Reverse(*ms));
    apps
}

/// Each app's color in a tooltip, by the name it shows ("Desktop" for the desktop).
pub(super) type ColorOf<'a> = &'a dyn Fn(&str) -> egui::Color32;

/// Tooltip rows for apps by time, most first: at most four, and how many more there are.
fn tip_apps(apps: &[(String, i64)], color_of: ColorOf) -> (Vec<widgets::LaneTipApp>, usize) {
    let rows = apps
        .iter()
        .take(RUN_APPS_SHOWN)
        .map(|(name, ms)| widgets::LaneTipApp {
            color: color_of(name),
            name: name.clone(),
            ms: *ms,
        })
        .collect();
    (rows, apps.len().saturating_sub(RUN_APPS_SHOWN))
}

/// Tooltip for an app's stretch (the lane with an app highlighted): the app in its color,
/// when and how long, any other apps used during it, and what a click does.
pub(super) fn stretch_tip(
    stretch: &Stretch,
    highlight: Option<&str>,
    zone: Tz,
    color_of: ColorOf,
) -> widgets::LaneTip {
    let block = stretch.first;
    let apps = apps_in(stretch);
    // A stretch of one app needs no list: the title already names it.
    let (apps, more_apps) = if apps.len() > 1 {
        tip_apps(&apps, color_of)
    } else {
        (Vec::new(), 0)
    };
    widgets::LaneTip {
        title: block.label().to_owned(),
        title_color: (block.kind == BlockKind::App).then(|| color_of(block.label())),
        lines: vec![format!(
            "{} · {}",
            span_label(stretch.start_ms, stretch.end_ms, zone, "%H:%M"),
            format::duration(stretch.own_ms)
        )],
        apps,
        more_apps,
        hint: block.key.as_deref().map(|key| {
            if highlight == Some(key) {
                "Click to stop highlighting · Right-click for options".to_owned()
            } else {
                "Click to highlight · Right-click for options".to_owned()
            }
        }),
    }
}

/// Tooltip for a run of quick switches: the span and the apps in it, in their colors.
pub(super) fn run_tip(run: &SliverRun, zone: Tz, color_of: ColorOf) -> widgets::LaneTip {
    let (apps, more_apps) = tip_apps(&run.apps, color_of);
    widgets::LaneTip {
        title: format!("{} quick switches", run.switches),
        title_color: None,
        lines: vec![span_label(run.start_ms, run.end_ms, zone, "%H:%M")],
        apps,
        more_apps,
        hint: None,
    }
}

/// An app's color on the day: its own, else grey.
pub(super) fn app_color(
    key: Option<&str>,
    palette: &HashMap<String, eframe::egui::Color32>,
) -> egui::Color32 {
    key.and_then(|key| palette.get(key))
        .copied()
        .unwrap_or(Tokens::APP_OTHER)
}

pub(super) fn style(
    kind: BlockKind,
    key: Option<&str>,
    palette: &HashMap<String, eframe::egui::Color32>,
) -> LaneStyle {
    match kind {
        BlockKind::App => LaneStyle::Solid(app_color(key, palette)),
        BlockKind::Desktop => LaneStyle::Neutral,
        BlockKind::Paused | BlockKind::Gap => LaneStyle::Gap,
    }
}

/// A block of the category lane: focus in its category's `color`, the rest as on any lane.
pub(super) fn category_style(kind: BlockKind, color: egui::Color32) -> LaneStyle {
    match kind {
        BlockKind::App => LaneStyle::Solid(color),
        BlockKind::Desktop => LaneStyle::Neutral,
        BlockKind::Paused | BlockKind::Gap => LaneStyle::Gap,
    }
}

/// A category stretch's label: its main app, with how many others shared it ("VALORANT +2"),
/// since the color already says the category.
pub(super) fn category_label(stretch: &Stretch) -> String {
    let main = stretch.dominant().label();
    match stretch.apps.len() {
        0 | 1 => main.to_owned(),
        apps => format!("{main} +{}", apps - 1),
    }
}

/// Tooltip for a category stretch: the category in its color, when, the apps used then in
/// their colors with their time, and what a click does (show its main app).
pub(super) fn category_tip(
    stretch: &Stretch,
    category: tempora::model::Category,
    category_color: egui::Color32,
    highlight: Option<&str>,
    zone: Tz,
    color_of: ColorOf,
) -> widgets::LaneTip {
    let main = stretch.dominant();
    let (apps, more_apps) = tip_apps(&apps_in(stretch), color_of);
    widgets::LaneTip {
        title: category.label().to_owned(),
        title_color: Some(category_color),
        lines: vec![span_label(stretch.start_ms, stretch.end_ms, zone, "%H:%M")],
        apps,
        more_apps,
        hint: main.key.as_deref().map(|key| {
            if highlight == Some(key) {
                "Click to stop highlighting · Right-click for options".to_owned()
            } else {
                format!("Click to show {} · Right-click for options", main.label())
            }
        }),
    }
}

/// A focus block whose app isn't the running lane's app. Blocks without an app, and every
/// block when there is no running lane app, are never dimmed.
pub(super) fn is_dimmed(block: &BlockVm, lane_key: Option<&str>) -> bool {
    match (block.key.as_deref(), lane_key) {
        (Some(key), Some(lane)) => key != lane,
        _ => false,
    }
}

/// The app to highlight: the one the view picked, if it had focus this day. An app that was only
/// open has nothing in front to show, so it is not highlighted.
pub(super) fn highlight_key(vm: &DayVm, picked: Option<&str>) -> Option<String> {
    let key = picked?;
    vm.apps
        .iter()
        .any(|app| app.key == key && app.focused_ms > 0)
        .then(|| key.to_owned())
}

/// The tooltip's last sentence for an app block: what a click does.
pub(super) fn click_hint(block: &BlockVm, highlight: Option<&str>) -> &'static str {
    match block.key.as_deref() {
        Some(key) if highlight == Some(key) => " Click to stop highlighting.",
        Some(_) => " Click to highlight.",
        None => "",
    }
}

pub(super) fn span_label(start_ms: i64, end_ms: i64, zone: Tz, pattern: &str) -> String {
    format!(
        "{} – {}",
        format::local(start_ms, zone, pattern),
        format::local(end_ms, zone, pattern)
    )
}
