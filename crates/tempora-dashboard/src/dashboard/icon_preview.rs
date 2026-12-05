//! The gallery's icon colors section: every recorded app with the color its icon gives it,
//! and the busiest recent day's Timeline drawn with those colors, to judge icon-derived
//! colors on real apps before the Timeline uses them.
//!
//! Loading reads the recorder's database and extracts icons on a background thread, only
//! when asked, so the gallery's tests never touch either.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use chrono::{Local, NaiveDate};
use eframe::egui::{self, Color32, Rect, RichText, Sense, Ui, pos2, vec2};
use tempora::model::Category;
use tempora::storage::TimelineKind;

use super::icon_color::{self, DayShade, IconColor};
use super::theme::Tokens;
use super::widgets::{self, Button, ButtonKind};
use super::{format, icons, worker::Worker};

/// How many days back to look for the busiest one.
const DAYS_SEARCHED: u32 = 14;

#[derive(Default)]
pub(super) struct IconPreview {
    state: Arc<Mutex<State>>,
}

#[derive(Default)]
struct State {
    started: bool,
    /// How many apps there are to load, once the list is read.
    total: Option<usize>,
    apps: Vec<PreviewApp>,
    error: Option<String>,
    /// The busiest recent day, once the icons are in: `None` while loading, then the day
    /// (or `None` when no day had any app in front), or why it couldn't be read.
    day: Option<Result<Option<PreviewDay>, String>>,
}

struct PreviewDay {
    date: NaiveDate,
    /// The day's focus blocks: start, end (Unix ms) and app key.
    blocks: Vec<(i64, i64, String)>,
    /// The day's apps, most used first: key, name and time in front.
    apps: Vec<(String, String, i64)>,
}

struct PreviewApp {
    key: String,
    name: String,
    category: Category,
    has_icon: bool,
    color: Option<IconColor>,
}

impl IconPreview {
    fn start(&self, ctx: &egui::Context) {
        let state = Arc::clone(&self.state);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let zone = iana_time_zone::get_timezone()
                .ok()
                .and_then(|zone| zone.parse().ok())
                .unwrap_or(chrono_tz::UTC);
            let mut worker = Worker::new(zone);
            let apps = match worker.apps() {
                Ok(apps) => apps,
                Err(error) => {
                    if let Ok(mut state) = state.lock() {
                        state.error = Some(error);
                    }
                    ctx.request_repaint();
                    return;
                }
            };
            if let Ok(mut state) = state.lock() {
                state.total = Some(apps.len());
            }
            for app in apps {
                let image = worker.icon(&app.key);
                let color = image.as_ref().and_then(icon_color::dominant);
                let has_icon = image.is_some();
                icons::store(&ctx, app.key.clone(), image);
                if let Ok(mut state) = state.lock() {
                    state.apps.push(PreviewApp {
                        key: app.key,
                        name: app.name,
                        category: app.category,
                        has_icon,
                        color,
                    });
                }
                ctx.request_repaint();
            }
            let day = worker
                .busiest_day(Local::now().date_naive(), DAYS_SEARCHED)
                .map(|day| day.map(|(date, report)| preview_day(date, report)));
            if let Ok(mut state) = state.lock() {
                state.day = Some(day);
            }
            ctx.request_repaint();
        });
    }

    pub(super) fn show(&self, ui: &mut Ui) {
        widgets::card(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 12.0;
            widgets::section_header(
                ui,
                "Icon colors",
                Some("Each recorded app's Timeline color, taken from its icon. Preview only."),
                |ui| {
                    let started = self.state.lock().is_ok_and(|state| state.started);
                    if !started
                        && ui
                            .add(Button::new("Load my apps", ButtonKind::Secondary))
                            .clicked()
                    {
                        if let Ok(mut state) = self.state.lock() {
                            state.started = true;
                        }
                        self.start(ui.ctx());
                    }
                },
            );
            let Ok(state) = self.state.lock() else {
                return;
            };
            body(ui, &state);
        });
    }
}

fn body(ui: &mut Ui, state: &State) {
    let colors = Tokens::get(ui);
    let muted = |text: String| {
        RichText::new(text)
            .size(Tokens::SECONDARY)
            .color(colors.fg_muted)
    };
    if let Some(error) = &state.error {
        ui.label(muted(format!("Couldn't read the recorded apps: {error}")));
        return;
    }
    if !state.started {
        ui.label(muted(
            "Reads the recorded apps and their icons from this PC.".into(),
        ));
        return;
    }
    let mut colored: Vec<&PreviewApp> = state
        .apps
        .iter()
        .filter(|app| app.color.is_some())
        .collect();
    colored.sort_by(|a, b| hue(a).total_cmp(&hue(b)));
    let grey = state
        .apps
        .iter()
        .filter(|app| app.has_icon && app.color.is_none())
        .count();
    let missing = state.apps.iter().filter(|app| !app.has_icon).count();
    let progress = match state.total {
        Some(total) if state.apps.len() < total => {
            format!("Loading {} of {total}… ", state.apps.len())
        }
        None => "Reading the app list… ".into(),
        _ => String::new(),
    };
    ui.label(muted(format!(
        "{progress}{} with an icon color, {grey} with a grey icon (they'd keep a palette color), {missing} without an icon.",
        colored.len()
    )));
    match &state.day {
        None if state.total.is_some_and(|total| state.apps.len() >= total) => {
            ui.label(muted(format!(
                "Finding the busiest of the last {DAYS_SEARCHED} days…"
            )));
        }
        None => {}
        Some(Err(error)) => {
            ui.label(muted(format!("Couldn't read the days: {error}")));
        }
        Some(Ok(None)) => {
            ui.label(muted(format!(
                "No app was in front in the last {DAYS_SEARCHED} days."
            )));
        }
        Some(Ok(Some(day))) => {
            let icons: HashMap<&str, Option<IconColor>> = state
                .apps
                .iter()
                .map(|app| (app.key.as_str(), app.color))
                .collect();
            day_preview(ui, day, &icons);
        }
    }
    ui.add_space(8.0);
    // Every icon color side by side, in hue order: crowded stretches are the hues that
    // would be hard to tell apart on a day that has several of them.
    hue_strip(ui, &colored);
    for app in colored
        .iter()
        .copied()
        .chain(state.apps.iter().filter(|app| app.color.is_none()))
    {
        app_row(ui, app);
    }
}

fn preview_day(date: NaiveDate, report: tempora::storage::Report) -> PreviewDay {
    let blocks = report
        .timeline
        .into_iter()
        .filter_map(|entry| match entry.kind {
            TimelineKind::Focus(key) => Some((entry.start_ms, entry.end_ms, key)),
            _ => None,
        })
        .collect();
    let mut apps: Vec<(String, String, i64)> = report
        .apps
        .into_iter()
        .filter(|app| app.totals.focused_ms > 0)
        .map(|app| (app.key, app.name, app.totals.focused_ms))
        .collect();
    apps.sort_by_key(|app| std::cmp::Reverse(app.2));
    PreviewDay { date, blocks, apps }
}

/// The day's focus drawn three ways: with today's palette, with plain icon colors, and with
/// icon colors after the same-day rule, then which color each app got and why.
fn day_preview(ui: &mut Ui, day: &PreviewDay, icons: &HashMap<&str, Option<IconColor>>) {
    let colors = Tokens::get(ui);
    let used = day.apps.iter().filter(|(.., ms)| *ms >= 60_000).count();
    ui.label(
        RichText::new(format!(
            "Busiest of the last {DAYS_SEARCHED} days: {} · {used} apps in front for a minute or more",
            day.date.format("%a %-d %b")
        ))
        .font(Tokens::medium(Tokens::BODY))
        .color(colors.fg),
    );
    let icon_of = |key: &str| icons.get(key).copied().flatten().map(|color| color.tone());
    // Today the first five apps seen get the palette and the rest are grey. The real slots
    // carry over from earlier days, so this is close, not exact.
    let mut first_seen: Vec<&str> = Vec::new();
    for (.., key) in &day.blocks {
        if !first_seen.contains(&key.as_str()) {
            first_seen.push(key);
        }
    }
    let palette_today: HashMap<&str, Color32> = first_seen
        .iter()
        .enumerate()
        .map(|(slot, key)| {
            let color = Tokens::APP_PALETTE
                .get(slot)
                .copied()
                .unwrap_or(Tokens::APP_OTHER);
            (*key, color)
        })
        .collect();
    let plain: HashMap<&str, Color32> = day
        .apps
        .iter()
        .map(|(key, ..)| {
            let color = icon_of(key).map_or(Tokens::APP_OTHER, icon_color::lane_color);
            (key.as_str(), color)
        })
        .collect();
    let ruled = icon_color::day_colors(
        &day.apps
            .iter()
            .map(|(key, ..)| icon_of(key))
            .collect::<Vec<_>>(),
        &[],
        &Tokens::APP_PALETTE,
        Tokens::APP_OTHER,
    );
    let shaded: HashMap<&str, Color32> = day
        .apps
        .iter()
        .zip(&ruled)
        .map(|((key, ..), (color, _))| (key.as_str(), *color))
        .collect();
    let names: HashMap<&str, &str> = day
        .apps
        .iter()
        .map(|(key, name, _)| (key.as_str(), name.as_str()))
        .collect();
    for (label, lane) in [
        ("Palette (today)", &palette_today),
        ("Icon colors", &plain),
        ("Icon colors, same-day rule", &shaded),
    ] {
        lane_row(ui, label, day, lane, &names);
    }
    ui.add_space(4.0);
    // Apps in front for under a minute are slivers on the lane: counted, not listed.
    let (listed, brief): (Vec<_>, Vec<_>) = day
        .apps
        .iter()
        .zip(&ruled)
        .partition(|((.., ms), _)| *ms >= 60_000);
    for ((key, name, ms), (color, shade)) in listed {
        let why = match shade {
            DayShade::Icon => "its icon's color",
            DayShade::Darker => "a darker shade: a more-used app took its color",
            DayShade::Lighter => "a lighter shade: a more-used app took its color",
            DayShade::Nudged => "a nearby hue: every shade of its own was taken",
            DayShade::Palette if icon_of(key).is_none() => "a palette color: its icon is grey",
            DayShade::Palette => "a palette color: nothing near its hue was left",
            DayShade::Other => "grey: nothing left that stands apart",
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            widgets::icon_tile(ui, Some(key), name, Category::Other, 20.0);
            swatch(ui, *color, "On the Timeline");
            ui.label(
                RichText::new(format!("{name} · {}", format::duration(*ms)))
                    .size(Tokens::SECONDARY)
                    .color(colors.fg),
            );
            let tone = if matches!(shade, DayShade::Icon) {
                colors.fg_muted
            } else {
                colors.warn
            };
            ui.label(RichText::new(why).size(Tokens::SECONDARY).color(tone));
        });
    }
    if !brief.is_empty() {
        let grey = brief
            .iter()
            .filter(|(_, (_, shade))| *shade == DayShade::Other)
            .count();
        ui.label(
            RichText::new(format!(
                "{} more apps in front for under a minute, {grey} of them grey.",
                brief.len()
            ))
            .size(Tokens::SECONDARY)
            .color(colors.fg_muted),
        );
    }
}

/// One lane of the day: a label, then the focus blocks across the span from the first to
/// the last, each in `lane`'s color for its app.
fn lane_row(
    ui: &mut Ui,
    label: &str,
    day: &PreviewDay,
    lane: &HashMap<&str, Color32>,
    names: &HashMap<&str, &str>,
) {
    const LABEL: f32 = 180.0;
    const HEIGHT: f32 = 26.0;
    let colors = Tokens::get(ui);
    let (Some(start), Some(end)) = (
        day.blocks.iter().map(|(start, ..)| *start).min(),
        day.blocks.iter().map(|(_, end, _)| *end).max(),
    ) else {
        return;
    };
    let span = (end - start).max(1) as f32;
    ui.horizontal(|ui| {
        let (label_rect, _) = ui.allocate_exact_size(vec2(LABEL, HEIGHT), Sense::hover());
        ui.painter().text(
            label_rect.left_center(),
            egui::Align2::LEFT_CENTER,
            label,
            egui::FontId::proportional(Tokens::SECONDARY),
            colors.fg_muted,
        );
        let (track, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEIGHT), Sense::hover());
        ui.painter()
            .rect_filled(track, Tokens::CONTROL_RADIUS, colors.muted);
        for (index, (from, to, key)) in day.blocks.iter().enumerate() {
            let x = |ms: i64| track.left() + (ms - start) as f32 / span * track.width();
            let rect = Rect::from_min_max(
                pos2(x(*from), track.top()),
                pos2(x(*to).max(x(*from) + 1.0), track.bottom()),
            );
            let color = lane.get(key.as_str()).copied().unwrap_or(Tokens::APP_OTHER);
            ui.painter().rect_filled(rect, 0, color);
            let name = names.get(key.as_str()).copied().unwrap_or(key.as_str());
            ui.interact(rect, ui.id().with((label, index)), Sense::hover())
                .on_hover_text(name);
        }
    });
}

fn hue(app: &PreviewApp) -> f32 {
    app.color.map_or(0.0, |color| color.hue)
}

fn hue_strip(ui: &mut Ui, apps: &[&PreviewApp]) {
    if apps.is_empty() {
        return;
    }
    let width = ui.available_width();
    let (strip, _) = ui.allocate_exact_size(vec2(width, 28.0), Sense::hover());
    let block = strip.width() / apps.len() as f32;
    for (index, app) in apps.iter().enumerate() {
        let left = strip.left() + index as f32 * block;
        let rect = Rect::from_min_max(pos2(left, strip.top()), pos2(left + block, strip.bottom()));
        let response = ui.interact(rect, ui.id().with(("hue-strip", &app.key)), Sense::hover());
        ui.painter().rect_filled(
            rect.shrink2(vec2(0.5, 0.0)),
            0,
            icon_color::lane_color(
                app.color
                    .expect("only colored apps are in the strip")
                    .tone(),
            ),
        );
        response.on_hover_text(&app.name);
    }
}

fn app_row(ui: &mut Ui, app: &PreviewApp) {
    let colors = Tokens::get(ui);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        widgets::icon_tile(ui, Some(&app.key), &app.name, app.category, 28.0);
        let (name_rect, _) = ui.allocate_exact_size(vec2(180.0, 28.0), Sense::hover());
        ui.painter().with_clip_rect(name_rect).text(
            name_rect.left_center(),
            egui::Align2::LEFT_CENTER,
            &app.name,
            egui::FontId::proportional(Tokens::BODY),
            colors.fg,
        );
        let Some(color) = app.color else {
            let why = if app.has_icon {
                "Grey icon: keeps a palette color"
            } else {
                "No icon: keeps a palette color"
            };
            ui.label(
                RichText::new(why)
                    .size(Tokens::SECONDARY)
                    .color(colors.fg_muted),
            );
            return;
        };
        swatch(ui, color.raw, "As drawn in the icon");
        swatch(ui, icon_color::lane_color(color.tone()), "On the Timeline");
        // Whether two close hues clash depends on whether they share a day: the day preview
        // above shows that, so this list only says what each icon gave.
        let detail = format!(
            "{:.0}° · {:.0}% colorful",
            color.hue,
            color.colorful * 100.0
        );
        ui.label(
            RichText::new(detail)
                .size(Tokens::SECONDARY)
                .color(colors.fg_muted),
        );
    });
}

fn swatch(ui: &mut Ui, color: Color32, label: &str) {
    let colors = Tokens::get(ui);
    let (rect, response) = ui.allocate_exact_size(vec2(44.0, 20.0), Sense::hover());
    ui.painter().rect(
        rect,
        Tokens::CONTROL_RADIUS,
        color,
        egui::Stroke::new(1.0, colors.border),
        egui::StrokeKind::Inside,
    );
    response.on_hover_text(format!(
        "{label}: {}",
        widgets::format_hex(color.to_srgba_unmultiplied())
    ));
}
