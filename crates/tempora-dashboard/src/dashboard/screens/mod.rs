mod app_detail;
mod day;
mod first_run;
mod library;
mod overview;
mod settings;

pub(super) use first_run::FirstRun;
pub(super) use overview::overview_subtitle;
pub(super) use settings::SettingsState;

use chrono::{Local, NaiveDate};
use eframe::egui::{self, Align, Ui};
use egui_phosphor::regular as icons;
use tempora::model::DateRange;

use super::nav::{Page, Period, Preset, period_range};
use super::widgets::{self, Button, Calendar, PickerAction, PickerInput};
use super::{Dashboard, format};

/// The one open popover. Each is drawn right after its anchor.
pub(super) enum Popup {
    Range(Calendar),
    Search(String),
    Categories,
    /// The app menu for a key, anchored at a button or at the pointer (zero-size rect).
    AppMenu(String, egui::Rect),
    More,
    AddApp(egui::Rect),
    /// The custom theme's colors, under Edit colors…, with the color whose picker is open.
    ThemeColors(Option<&'static str>),
    /// The category colors, under their Edit…, with the color whose picker is open.
    CategoryColors(Option<&'static str>),
}

/// A zero-size anchor at the pointer, for the app menu opened by a right-click.
pub(super) fn pointer_anchor(pos: egui::Pos2) -> egui::Rect {
    egui::Rect::from_min_size(pos, egui::Vec2::ZERO)
}

/// Height a list may take so its card ends at the bottom of the window, or `None` when
/// even a short list wouldn't fit (then the page scrolls and the list doesn't).
pub(super) fn fill_height(viewport_bottom: f32, ui: &Ui, after: f32) -> Option<f32> {
    const MIN_LIST: f32 = 120.0;
    // Card border, the page's bottom margin, rounding slack. `after` adds the card's
    // bottom padding and anything else below the list.
    let below = 1.0 + 24.0 + 2.0;
    let height = viewport_bottom - ui.cursor().top() - below - after;
    (height >= MIN_LIST).then_some(height)
}

/// A list that fills the window and scrolls inside its card, so there is never a page
/// scroll bar and a list scroll bar at the same time.
pub(super) fn fitted_list<R>(
    viewport_bottom: f32,
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    after: f32,
    content: impl FnOnce(&mut Ui) -> R,
) -> R {
    match fill_height(viewport_bottom, ui, after) {
        Some(height) => {
            let area = egui::ScrollArea::vertical()
                .id_salt(id)
                .max_height(height)
                .min_scrolled_height(height)
                .auto_shrink([false, true]);
            widgets::scroll(ui, area, content).inner
        }
        None => content(ui),
    }
}

impl Dashboard {
    pub(super) fn content(&mut self, ui: &mut Ui, wide: bool) {
        match self.nav.page().clone() {
            Page::Overview => self.overview(ui, wide),
            Page::Library => self.library(ui),
            Page::App(key) => self.app_detail(ui, &key, wide),
            Page::Day(date) => self.day_timeline(ui, date, wide),
            Page::Settings => self.settings_page(ui, wide),
        }
    }

    pub(super) fn today(&self) -> NaiveDate {
        Local::now().date_naive()
    }

    /// Opens the app menu for `key` at `anchor`, or closes it when it is already open for `key`.
    pub(super) fn toggle_app_menu(&mut self, key: String, anchor: egui::Rect) {
        self.popup = match &self.popup {
            Some(Popup::AppMenu(open, _)) if *open == key => None,
            _ => Some(Popup::AppMenu(key, anchor)),
        };
    }

    /// Edit app (F2), Select to group…, Open sessions | Stop tracking, Delete history…. Drawn once
    /// per frame by the dashboard, so every page can open it from a button or the pointer.
    pub(super) fn app_menu(&mut self, ctx: &egui::Context) {
        let Some(Popup::AppMenu(key, anchor)) = &self.popup else {
            return;
        };
        let (key, anchor) = (key.clone(), *anchor);
        // Buttons anchor the menu's right edge; a pointer anchor (zero width) opens it down and right.
        let align = if anchor.width() > 0.0 {
            Align::Max
        } else {
            Align::Min
        };
        let online = self.recorder_online() && !self.pending;
        let output = widgets::anchored_menu(ctx, egui::Id::new("app-menu"), anchor, align, |ui| {
            ui.set_width(232.0);
            let mut picked = None;
            ui.add_enabled_ui(online, |ui| {
                if widgets::menu_item_with_key(ui, "Edit app…", icons::PENCIL_SIMPLE, "F2")
                    .clicked()
                {
                    picked = Some(0);
                }
                if widgets::menu_item(ui, "Select to group…", icons::STACK, false).clicked() {
                    picked = Some(1);
                }
            });
            if widgets::menu_item(ui, "Open sessions", icons::ROWS, false).clicked() {
                picked = Some(2);
            }
            ui.separator();
            ui.add_enabled_ui(online, |ui| {
                if widgets::menu_item(ui, "Stop tracking this app", icons::PROHIBIT, false)
                    .on_hover_text("Keeps the existing history")
                    .clicked()
                {
                    picked = Some(3);
                }
                if widgets::menu_item(ui, "Delete history…", icons::TRASH, true).clicked() {
                    picked = Some(4);
                }
            });
            picked
        });
        match output.inner {
            Some(0) => self.open_edit(&key),
            Some(1) => self.open_group(&key),
            Some(2) => {
                self.popup = None;
                self.nav.drill(Page::App(key));
            }
            Some(3) => self.stop_tracking(&key),
            Some(_) => self.open_delete(Some(&key)),
            None if output.dismissed => self.popup = None,
            None => {}
        }
    }

    /// Fades what a page draws next while it is still the previous range's or day's. A quick
    /// load swaps the content before anything changes, so there is no flash; a slow one fades
    /// the old numbers back so they don't pass for the new ones. Call it every frame with
    /// whether the content is stale; `id` tells the page's faded areas apart.
    pub(super) fn dim_while_stale(ui: &mut Ui, id: &str, stale: bool) {
        const WAIT: f64 = 0.15;
        const FADE: f64 = 0.2;
        const STALE_OPACITY: f32 = 0.45;
        if !stale {
            return;
        }
        let ctx = ui.ctx().clone();
        let key = egui::Id::new(("stale-since", id));
        let now = ctx.input(|input| input.time);
        let frame = ctx.cumulative_frame_nr();
        let since = ctx
            .data(|data| data.get_temp::<(f64, u64)>(key))
            .filter(|(_, seen)| seen + 1 >= frame)
            .map_or(now, |(since, _)| since);
        ctx.data_mut(|data| data.insert_temp(key, (since, frame)));
        let waited = now - since;
        if waited < WAIT {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(WAIT - waited));
            return;
        }
        let faded = if widgets::motion::enabled(&ctx) {
            ((waited - WAIT) / FADE).min(1.0) as f32
        } else {
            1.0
        };
        if faded < 1.0 {
            ctx.request_repaint();
        }
        ui.multiply_opacity(widgets::motion::lerp(1.0, STALE_OPACITY, faded));
    }

    /// Loading and error states shared by report-backed pages.
    pub(super) fn report_status(&self, ui: &mut Ui) {
        let key = (self.nav.view.range, self.nav.view.exclude_idle);
        if let Some(error) = self.report.error(&key) {
            widgets::banner(
                ui,
                widgets::BannerKind::Error,
                "History unavailable",
                error,
                &[],
            );
        } else if self.report.loading(&key) && self.report.shown(&key).is_none() {
            ui.add_space(24.0);
            ui.vertical_centered(|ui| ui.spinner());
        }
    }

    /// Prev / range / next and, on Overview, the period control.
    pub(super) fn date_controls(&mut self, ui: &mut Ui, with_period: bool) {
        let today = self.today();
        let week_start = self.prefs.week_start;
        let previous = self.nav.adjacent(false, week_start, today);
        let next = self.nav.adjacent(true, week_start, today);
        let previous_button = Button::icon("Previous period", icons::CARET_LEFT);
        if ui
            .add_enabled(previous.is_some(), previous_button)
            .clicked()
            && let Some(range) = previous
        {
            let period = self.nav.view.period;
            self.nav.set_range(period, range);
        }
        self.range_control(ui);
        let next_button = Button::icon("Next period", icons::CARET_RIGHT);
        if ui.add_enabled(next.is_some(), next_button).clicked()
            && let Some(range) = next
        {
            let period = self.nav.view.period;
            self.nav.set_range(period, range);
        }
        if with_period {
            ui.add_space(4.0);
            let mut period = self.nav.view.period;
            let changed = widgets::segmented(
                ui,
                &mut period,
                &[
                    (Period::Week, "Week"),
                    (Period::Month, "Month"),
                    (Period::Custom, "Custom"),
                ],
            );
            if changed {
                let anchor = self.nav.view.range.end.min(today);
                match period {
                    Period::Custom => {
                        let range = self.nav.view.range;
                        self.popup = Some(Popup::Range(Calendar::new(range.start, range.end)));
                    }
                    _ => self
                        .nav
                        .set_range(period, period_range(period, anchor, week_start)),
                }
            }
        }
    }

    /// The range button and its presets + calendar popover.
    pub(super) fn range_control(&mut self, ui: &mut Ui) {
        self.range_control_styled(ui, false);
    }

    /// The range picker; `grouped` draws its button as a segment of a `button_group`.
    pub(super) fn range_control_styled(&mut self, ui: &mut Ui, grouped: bool) {
        let label = format::range_label(self.nav.view.range, self.nav.view.period);
        let button = widgets::range_button(ui, &label, grouped);
        if button.clicked() {
            self.popup = match self.popup {
                Some(Popup::Range(_)) => None,
                _ => {
                    let range = self.nav.view.range;
                    Some(Popup::Range(Calendar::new(range.start, range.end)))
                }
            };
        }
        if let Some(Popup::Range(calendar)) = &self.popup {
            let month = calendar.month;
            self.want_covered(month);
        }
        let history = self
            .extras()
            .and_then(|extras| extras.bounds)
            .and_then(|(first, last)| {
                format::dates_span(
                    format::local_date(first, self.zone),
                    format::local_date(last, self.zone),
                )
            })
            .map(|span| format!("History available {span}"));
        let covered_days = match &self.popup {
            Some(Popup::Range(calendar)) => self.covered.get(&calendar.month).cloned(),
            _ => None,
        };
        let Some(Popup::Range(calendar)) = &mut self.popup else {
            return;
        };
        let covered_check = covered_days.map(|days| move |date: NaiveDate| days.contains(&date));
        let today = Local::now().date_naive();
        let week_start = self.prefs.week_start;
        let current = self.nav.view.range;
        let resolved: Vec<_> = Preset::ALL
            .iter()
            .map(|preset| preset.resolve(today, week_start))
            .collect();
        let presets: Vec<_> = Preset::ALL
            .iter()
            .zip(&resolved)
            .map(|(preset, (_, range))| (preset.label(), *range == current))
            .collect();
        let output = widgets::anchored_popover(
            ui.ctx(),
            egui::Id::new("range-picker"),
            button.rect,
            Align::Min,
            |ui| {
                widgets::range_picker(
                    ui,
                    calendar,
                    &PickerInput {
                        presets: &presets,
                        history: history.as_deref(),
                        today,
                        week_start,
                        covered: covered_check
                            .as_ref()
                            .map(|check| check as &dyn Fn(NaiveDate) -> bool),
                    },
                )
            },
        );
        let close = match output.inner {
            Some(PickerAction::Preset(index)) => {
                let (period, range) = resolved[index];
                self.nav.set_range(period, range);
                true
            }
            Some(PickerAction::Apply) => {
                let (start, end) = calendar.selection();
                let range = DateRange { start, end };
                let period = [Period::Week, Period::Month]
                    .into_iter()
                    .find(|period| period_range(*period, start, week_start) == range)
                    .unwrap_or(Period::Custom);
                self.nav.set_range(period, range);
                true
            }
            Some(PickerAction::Cancel) => true,
            None => output.dismissed,
        };
        if close {
            self.popup = None;
            button.request_focus();
        }
    }
}

#[cfg(test)]
mod render_tests {
    use std::sync::Arc;

    use eframe::egui::{self, Context, FullOutput, Rect, Shape, Theme, pos2, vec2};
    use tempora::{
        model::{AppIdentity, Category, RecorderStatus, Settings},
        storage::{AppSummary, CategorySummary, DaySummary, Report, Totals},
    };

    use super::Popup;
    use crate::dashboard::Dashboard;
    use crate::dashboard::nav::Page;

    const HOUR: i64 = 3_600_000;

    fn frame(ctx: &Context, dashboard: &mut Dashboard, size: [f32; 2]) -> FullOutput {
        let input = || egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(size[0], size[1]))),
            ..egui::RawInput::default()
        };
        for _ in 0..2 {
            ctx.run_ui(input(), |ui| dashboard.draw_shell(ui))
                .textures_delta
                .clear();
        }
        let mut output = ctx.run_ui(input(), |ui| dashboard.draw_shell(ui));
        output.textures_delta.clear();
        output
    }

    fn texts(output: &FullOutput) -> Vec<String> {
        fn collect(shape: &Shape, out: &mut Vec<String>) {
            match shape {
                Shape::Text(text) => out.push(text.galley.text().to_owned()),
                Shape::Vec(shapes) => shapes.iter().for_each(|shape| collect(shape, out)),
                _ => {}
            }
        }
        let mut out = Vec::new();
        for clipped in &output.shapes {
            collect(&clipped.shape, &mut out);
        }
        out
    }

    fn text_rects(output: &FullOutput, label: &str) -> Vec<Rect> {
        fn collect(shape: &Shape, label: &str, out: &mut Vec<Rect>) {
            match shape {
                Shape::Text(text) if text.galley.text() == label => {
                    out.push(text.visual_bounding_rect());
                }
                Shape::Vec(shapes) => shapes.iter().for_each(|shape| collect(shape, label, out)),
                _ => {}
            }
        }
        let mut out = Vec::new();
        for clipped in &output.shapes {
            collect(&clipped.shape, label, &mut out);
        }
        out
    }

    /// Heights of the card frames whose top edge lines up with the "Focused time" label row.
    fn card_heights(output: &FullOutput, dashboard: &Dashboard) -> Vec<f32> {
        let _ = dashboard;
        let label_top = text_rects(output, "Focused time")[0].top();
        let mut heights = Vec::new();
        fn collect(shape: &Shape, top: f32, out: &mut Vec<f32>) {
            match shape {
                Shape::Rect(rect)
                    if rect.corner_radius.nw == crate::dashboard::theme::Tokens::CARD_RADIUS
                        && (rect.rect.top() - top).abs() < 24.0
                        && rect.rect.top() < top =>
                {
                    out.push(rect.rect.height());
                }
                Shape::Vec(shapes) => shapes.iter().for_each(|shape| collect(shape, top, out)),
                _ => {}
            }
        }
        for clipped in &output.shapes {
            collect(&clipped.shape, label_top, &mut heights);
        }
        heights
    }

    fn has(output: &FullOutput, needle: &str) -> bool {
        texts(output).iter().any(|text| text.contains(needle))
    }

    fn status(enabled: bool) -> RecorderStatus {
        RecorderStatus {
            settings: Settings {
                enabled,
                ..Settings::default()
            },
            candidates: vec![AppIdentity {
                key: r"exe:c:\apps\discord.exe".into(),
                name: "Discord".into(),
                category: Category::Communication,
            }],
            problem: None,
            recording: enabled,
            capabilities: Vec::new(),
        }
    }

    fn report(dashboard: &Dashboard) -> Report {
        let range = dashboard.nav.view.range;
        let totals = |focused| Totals {
            focused_ms: focused,
            running_ms: focused * 2,
            ..Totals::default()
        };
        let app = |key: &str, name: &str, category, focused| AppSummary {
            key: key.into(),
            name: name.into(),
            category,
            totals: totals(focused),
            last_seen_ms: 0,
            days: Vec::new(),
            sessions: Vec::new(),
        };
        Report {
            apps: vec![
                app(
                    "steam:1086940",
                    "A game with a deliberately very long name that must truncate",
                    Category::Games,
                    3 * HOUR,
                ),
                app(r"exe:c:\firefox.exe", "Firefox", Category::Browsers, HOUR),
            ],
            categories: vec![
                CategorySummary {
                    category: Category::Games,
                    totals: totals(3 * HOUR),
                },
                CategorySummary {
                    category: Category::Browsers,
                    totals: totals(HOUR),
                },
            ],
            days: (0..7)
                .map(|offset| DaySummary {
                    date: range.start + chrono::Days::new(offset),
                    categories: vec![CategorySummary {
                        category: Category::Games,
                        totals: totals(HOUR / 2),
                    }],
                    covered_ms: 1,
                })
                .collect(),
            timeline: Vec::new(),
            coverage: Some((0, 1)),
        }
    }

    #[test]
    fn first_run_shows_each_step_without_writing() {
        let ctx = Context::default();
        let mut dashboard = Dashboard::for_test(&ctx);
        dashboard.recorder = Some(status(false));
        for (step, expected) in [
            (0, "Welcome to Tempora"),
            (1, "Detected on this PC"),
            (2, "Start the recorder when I sign in"),
        ] {
            dashboard.first_run.step = step;
            let output = frame(&ctx, &mut dashboard, [1100.0, 720.0]);
            assert!(has(&output, expected), "step {step}: {:?}", texts(&output));
            assert!(has(&output, "Your history stays on this PC."));
            if step == 1 {
                assert!(has(&output, "Discord") && has(&output, "discord.exe"));
            }
        }
        assert!(!dashboard.pending, "nothing is sent before Finish");
    }

    #[test]
    fn overview_and_library_render_in_both_themes_and_layouts() {
        for theme in [Theme::Light, Theme::Dark] {
            for size in [[1100.0, 1600.0], [1440.0, 1600.0]] {
                let ctx = Context::default();
                let mut dashboard = Dashboard::for_test(&ctx);
                ctx.set_theme(theme);
                dashboard.recorder = Some(status(true));
                let key = (dashboard.nav.view.range, dashboard.nav.view.exclude_idle);
                let report = Arc::new(report(&dashboard));
                dashboard.report.finish(key, Ok(report));
                let output = frame(&ctx, &mut dashboard, size);
                for label in [
                    "Focused time by day",
                    "Top apps",
                    "Daily average",
                    "Firefox",
                    "75% of focused time",
                ] {
                    assert!(has(&output, label), "{label} in {theme:?} {size:?}");
                }
                let x = |label: &str| text_rects(&output, label)[0].left();
                assert!(
                    x("Chart") < x("Table"),
                    "segmented options read left to right"
                );
                let chart = text_rects(&output, "Chart")[0];
                let table = text_rects(&output, "Table")[0];
                assert!(
                    table.left() - chart.right() < 40.0,
                    "segmented stays compact"
                );
                let kpi_cards = card_heights(&output, &dashboard);
                let per_row = if size[0] - 64.0 >= 1280.0 { 4 } else { 2 };
                assert_eq!(kpi_cards.len(), per_row, "first KPI row: {kpi_cards:?}");
                assert!(
                    kpi_cards
                        .windows(2)
                        .all(|pair| (pair[0] - pair[1]).abs() < 0.5),
                    "equal KPI heights: {kpi_cards:?}"
                );
                dashboard.nav.section(Page::Library);
                let output = frame(&ctx, &mut dashboard, size);
                assert!(
                    has(&output, "Running time unions"),
                    "library in {theme:?} {size:?}"
                );
                assert!(
                    !has(&output, "Steam · App 1086940"),
                    "library rows show one line; the source is in the tooltip"
                );
                assert!(!has(&output, "Needs review"), "the review tab is gone");
                assert!(!has(&output, "Duplicate?"), "no duplicate tag");
                let origin = dashboard.nav.view.clone();
                dashboard.nav.drill(Page::App("steam:1086940".into()));
                let detail = frame(&ctx, &mut dashboard, size);
                for label in [
                    "Daily trend",
                    "Sessions",
                    "In the foreground",
                    "In front",
                    "Recognized from Steam library",
                    "Delete history…",
                ] {
                    assert!(
                        has(&detail, label),
                        "detail {label} in {theme:?} {size:?}: {:?}",
                        texts(&detail)
                    );
                }
                assert!(dashboard.nav.go_back());
                assert_eq!(dashboard.nav.view, origin, "Back restores the Library view");
                let name = text_rects(&output, "Firefox")[0];
                assert!(
                    text_rects(&output, "firefox.exe").is_empty(),
                    "a unique name gets one line and no source line"
                );
                let tile = text_rects(&output, "F")
                    .into_iter()
                    .filter(|letter| letter.right() < name.left())
                    .min_by(|a, b| (name.left() - a.right()).total_cmp(&(name.left() - b.right())))
                    .expect("Firefox tile letter");
                assert!(
                    (name.center().y - tile.center().y).abs() < 4.0,
                    "single name line centered on the tile: {:?} vs {:?}",
                    name.center(),
                    tile.center()
                );
            }
        }
    }

    #[test]
    fn the_daily_table_scrolls_sideways_to_every_category_at_the_narrowest_window() {
        let ctx = Context::default();
        let mut dashboard = Dashboard::for_test(&ctx);
        dashboard.recorder = Some(status(true));
        dashboard.nav.view.overview_table = true;
        let key = (dashboard.nav.view.range, dashboard.nav.view.exclude_idle);
        let mut report = report(&dashboard);
        let every = |ms| {
            Category::ALL
                .iter()
                .map(|category| CategorySummary {
                    category: *category,
                    totals: Totals {
                        focused_ms: ms,
                        running_ms: ms,
                        ..Totals::default()
                    },
                })
                .collect::<Vec<_>>()
        };
        report.categories = every(HOUR);
        for day in &mut report.days {
            day.categories = every(HOUR / 4);
        }
        dashboard.report.finish(key, Ok(Arc::new(report)));
        let size = [1100.0, 1600.0];
        let output = frame(&ctx, &mut dashboard, size);
        for category in Category::ALL {
            assert!(has(&output, category.label()), "{category:?} column");
        }
        let total = |output: &FullOutput| {
            text_rects(output, "Total")
                .into_iter()
                .max_by(|a, b| a.left().total_cmp(&b.left()))
                .expect("Total header")
        };
        let day = text_rects(&output, "Day")[0];
        let before = total(&output);
        assert!(
            before.right() > size[0] - 32.0,
            "nine categories outgrow the narrowest window: Total at {before:?}"
        );

        // A sideways wheel over the table, as from Shift and the wheel or a touchpad.
        let pointer = pos2(day.left() + 200.0, day.center().y + 40.0);
        let events = vec![
            egui::Event::PointerMoved(pointer),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(-2000.0, 0.0),
                phase: egui::TouchPhase::Move,
                modifiers: egui::Modifiers::NONE,
            },
        ];
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(size[0], size[1]))),
            events,
            ..egui::RawInput::default()
        };
        let _ = ctx.run_ui(input, |ui| dashboard.draw_shell(ui));
        let output = frame(&ctx, &mut dashboard, size);
        let after = total(&output);
        assert!(
            after.left() < before.left() && after.right() < size[0] - 32.0,
            "scrolling brings Total into view: {before:?} -> {after:?}"
        );
    }

    #[test]
    fn category_chips_wrap_into_balanced_rows_and_fit_one_row_on_a_wide_screen() {
        const MINUTE: i64 = 60_000;
        // A real week: all nine categories, durations from 2m to 8h 43m.
        let week = [
            (Category::Games, 523),
            (Category::Browsers, 472),
            (Category::Media, 21),
            (Category::Productivity, 75),
            (Category::Communication, 317),
            (Category::Development, 4),
            (Category::Creative, 2),
            (Category::Utilities, 5),
            (Category::Other, 21),
        ];
        for (width, expected_rows) in [(1100.0, Some(2)), (1440.0, None), (2560.0, Some(1))] {
            let ctx = Context::default();
            let mut dashboard = Dashboard::for_test(&ctx);
            dashboard.recorder = Some(status(true));
            let key = (dashboard.nav.view.range, dashboard.nav.view.exclude_idle);
            let mut report = report(&dashboard);
            report.categories = week
                .iter()
                .map(|(category, minutes)| CategorySummary {
                    category: *category,
                    totals: Totals {
                        focused_ms: minutes * MINUTE,
                        running_ms: minutes * MINUTE,
                        ..Totals::default()
                    },
                })
                .collect();
            dashboard.report.finish(key, Ok(Arc::new(report)));
            let output = frame(&ctx, &mut dashboard, [width, 1600.0]);
            // Each chip's label is the topmost text with its name.
            let mut rows: Vec<(f32, usize)> = Vec::new();
            for (category, _) in week {
                let top = text_rects(&output, category.label())
                    .into_iter()
                    .map(|rect| rect.center().y)
                    .fold(f32::INFINITY, f32::min);
                match rows.iter_mut().find(|(y, _)| (*y - top).abs() < 4.0) {
                    Some((_, count)) => *count += 1,
                    None => rows.push((top, 1)),
                }
            }
            let counts: Vec<usize> = rows.iter().map(|(_, count)| *count).collect();
            if let Some(expected) = expected_rows {
                assert_eq!(counts.len(), expected, "rows at {width}: {counts:?}");
            }
            if counts.len() > 1 {
                let (fewest, most) = (counts.iter().min(), counts.iter().max());
                assert!(
                    fewest.zip(most).is_some_and(|(f, m)| m - f <= 2 && *f > 1),
                    "balanced rows at {width}: {counts:?}"
                );
            }
        }
    }

    #[test]
    fn month_chart_shows_the_daily_total_in_each_slice_tooltip() {
        use crate::dashboard::widgets::{self, Segment, StackedBar};

        let ctx = Context::default();
        let _dashboard = Dashboard::for_test(&ctx);
        let bars: Vec<_> = (0..30)
            .map(|index| StackedBar {
                label: format!("day-{index}"),
                description: "2h 07m focused. Open timeline.".into(),
                total: Some("2h 07m".into()),
                segments: vec![
                    Segment {
                        color: egui::Color32::RED,
                        ms: 2 * HOUR,
                        dimmed: false,
                        name: "Games",
                    },
                    Segment {
                        color: egui::Color32::BLUE,
                        ms: 7 * 60_000,
                        dimmed: false,
                        name: "Browsers",
                    },
                ],
                today: false,
                future: false,
                slice_detail: Some("Sunday, Nov 1".into()),
            })
            .collect();
        let chart_frame = |events| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1100.0, 500.0))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    widgets::stacked_bars(ui, &bars, false, 160.0);
                },
            );
            output.textures_delta.clear();
            output
        };
        let output = chart_frame(vec![]);
        let label = text_rects(&output, "day-0")[0];
        let pointer = pos2(label.center().x, label.top() - 40.0);
        chart_frame(vec![egui::Event::PointerMoved(pointer)]);
        let output = chart_frame(vec![]);
        for label in ["Games", "2h", "Sunday, Nov 1 · 2h 07m total"] {
            assert!(!text_rects(&output, label).is_empty(), "{label}");
        }
    }

    #[test]
    fn grouped_app_shows_its_running_source_and_blocks_corrections_while_busy() {
        use crate::dashboard::AppInfo;
        use tempora::model::{CAPABILITY_RESET_APP, CAPABILITY_UNGROUP_APP, ControlRequest};

        let ctx = Context::default();
        let mut dashboard = Dashboard::for_test(&ctx);
        let key = "steam:1086940".to_owned();
        let source = r"exe:c:\games\a-copy.exe".to_owned();
        dashboard.recorder = Some(RecorderStatus {
            candidates: vec![AppIdentity {
                key: source.clone(),
                name: "Running copy".into(),
                category: Category::Games,
            }],
            capabilities: vec![CAPABILITY_UNGROUP_APP.into(), CAPABILITY_RESET_APP.into()],
            ..status(true)
        });
        let (send, jobs) = std::sync::mpsc::channel();
        dashboard.jobs = send;
        let report = report(&dashboard);
        let app = report.apps[0].clone();
        let key_report = (dashboard.nav.view.range, dashboard.nav.view.exclude_idle);
        dashboard.report.finish(key_report, Ok(Arc::new(report)));
        dashboard.infos.entry(key.clone()).or_default().finish(
            key.clone(),
            Ok(Arc::new(AppInfo {
                all_time: Some(app),
                sources: vec![key.clone(), source.clone()],
                automatic: Some(("Original game".into(), Category::Games)),
            })),
        );
        dashboard.nav.drill(Page::App(key.clone()));
        dashboard.pending = true;
        let output = frame(&ctx, &mut dashboard, [1100.0, 1600.0]);
        assert!(has(&output, "Includes 2 sources"), "{:?}", texts(&output));
        assert!(has(&output, "Running now"), "the grouped copy is running");
        let remove = text_rects(&output, "Remove from group");
        assert_eq!(remove.len(), 1, "only the copy can be removed");
        let reset = text_rects(&output, "Reset")[0].center();
        for at in [remove[0].center(), reset] {
            pointer_click(&ctx, &mut dashboard, at, egui::PointerButton::Primary);
        }
        assert!(
            jobs.try_recv().is_err(),
            "both commands wait for the recorder"
        );

        dashboard.pending = false;
        frame(&ctx, &mut dashboard, [1100.0, 1600.0]);
        pointer_click(&ctx, &mut dashboard, reset, egui::PointerButton::Primary);
        assert!(matches!(
            jobs.try_recv(),
            Ok(crate::dashboard::Job::Control(ControlRequest::ResetApp { key: reset_key }, _))
                if reset_key == key
        ));
    }

    #[test]
    fn day_page_shows_what_you_used_and_back_restores_the_range() {
        use tempora::storage::{Session, TimelineEntry, TimelineKind};
        for theme in [Theme::Light, Theme::Dark] {
            for size in [[1100.0, 1600.0], [1440.0, 1600.0]] {
                let ctx = Context::default();
                ctx.set_theme(theme);
                let mut dashboard = Dashboard::for_test(&ctx);
                dashboard.recorder = Some(status(true));
                let date = dashboard.nav.view.range.start;
                let base = crate::dashboard::format::day_start(date, dashboard.zone) + 20 * HOUR;
                let mut report = report(&dashboard);
                report.apps[0].sessions = vec![Session {
                    start_ms: base,
                    end_ms: base + 2 * HOUR,
                    totals: Totals {
                        running_ms: 2 * HOUR,
                        focused_ms: HOUR,
                        ..Totals::default()
                    },
                }];
                report.timeline = vec![
                    TimelineEntry {
                        start_ms: base,
                        end_ms: base + HOUR,
                        kind: TimelineKind::Focus("steam:1086940".into()),
                    },
                    TimelineEntry {
                        start_ms: base + HOUR,
                        end_ms: base + 2 * HOUR,
                        kind: TimelineKind::Paused,
                    },
                ];
                // An app with an entry but no focus: open all day, never in front.
                report.apps.push(tempora::storage::AppSummary {
                    key: r"exe:c:\idle.exe".into(),
                    name: "Idle Tool".into(),
                    category: Category::Other,
                    totals: Totals::default(),
                    last_seen_ms: base,
                    days: Vec::new(),
                    sessions: Vec::new(),
                });
                dashboard
                    .day_report
                    .finish((date, false), Ok(Arc::new(report)));
                let origin = dashboard.nav.view.clone();
                dashboard.nav.drill(Page::Day(date));
                let output = frame(&ctx, &mut dashboard, size);
                for label in [
                    "What you were using",
                    "Sessions",
                    "Apps",
                    "Longest session",
                    "Mostly",
                    "20:00 – 21:00",
                ] {
                    assert!(
                        has(&output, label),
                        "day {label} in {theme:?} {size:?}: {:?}",
                        texts(&output)
                    );
                }
                assert!(!has(&output, "When it was open"), "no running lane");
                assert!(!has(&output, "List"), "no list view toggle");
                assert_eq!(
                    texts(&output)
                        .iter()
                        .filter(|text| *text == "Timeline")
                        .count(),
                    1,
                    "only the navigation item says Timeline; the Day page has no Timeline toggle"
                );
                // The highlight chip adds one more copy of the app's name.
                let name = "A game with a deliberately very long name that must truncate";
                let copies =
                    |output: &FullOutput| texts(output).iter().filter(|text| *text == name).count();
                let plain = copies(&output);
                dashboard.nav.view.lane_app = Some("steam:1086940".into());
                let output = frame(&ctx, &mut dashboard, size);
                assert_eq!(
                    copies(&output),
                    plain + 1,
                    "an app in front is highlighted: {:?}",
                    texts(&output)
                );
                dashboard.nav.view.lane_app = Some(r"exe:c:\idle.exe".into());
                let output = frame(&ctx, &mut dashboard, size);
                assert_eq!(
                    copies(&output),
                    plain,
                    "an app that was only open is not highlighted"
                );
                dashboard.nav.view.lane_app = None;
                assert!(dashboard.nav.go_back());
                assert_eq!(dashboard.nav.view, origin, "Back returns to the same range");
            }
        }
    }

    /// Edit app picks the app's Timeline color: its picker opens over the dialog and answers
    /// there, and a new color alone saves without the recorder.
    #[test]
    fn edit_app_picks_a_timeline_color_over_the_dialog() {
        let ctx = Context::default();
        let mut dashboard = Dashboard::for_test(&ctx);
        let key = "steam:1086940".to_owned();
        let run = |dashboard: &mut Dashboard, events: Vec<egui::Event>| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1100.0, 900.0))),
                    events,
                    ..egui::RawInput::default()
                },
                |ui| {
                    dashboard.draw_shell(ui);
                    dashboard.draw_dialog(ui.ctx());
                },
            );
            output.textures_delta.clear();
            output
        };
        let click = |dashboard: &mut Dashboard, at: egui::Pos2| {
            let button = |pressed| egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            run(dashboard, vec![egui::Event::PointerMoved(at)]);
            run(dashboard, vec![button(true)]);
            run(dashboard, vec![button(false)])
        };
        dashboard.open_edit(&key);
        // A modal takes a few frames to settle in.
        run(&mut dashboard, vec![]);
        run(&mut dashboard, vec![]);
        let output = run(&mut dashboard, vec![]);
        assert!(has(&output, "Timeline color"), "{:?}", texts(&output));
        // Unpicked, the field shows the automatic grey.
        let field = text_rects(&output, "#71717A")[0].center();
        click(&mut dashboard, field);
        run(&mut dashboard, vec![]);
        let output = run(&mut dashboard, vec![]);
        let hexes = text_rects(&output, "#71717A");
        assert!(hexes.len() >= 2, "the picker opened: {:?}", texts(&output));
        // A click in the picker's square, above its hex field, picks a color.
        let square = pos2(hexes[1].left() + 60.0, hexes[1].top() - 130.0);
        click(&mut dashboard, square);
        let Some(crate::dashboard::dialogs::Dialog::Edit(draft)) = &dashboard.dialog else {
            panic!("the dialog stays open");
        };
        assert!(draft.color.is_some(), "the picker answers over the dialog");
    }

    /// Edit… opens the category colors in a popover, not a dialog. A chip there opens its
    /// picker, and picking keeps the color with the popover still open.
    #[test]
    fn category_colors_open_in_a_popover_and_pick_a_color() {
        use tempora::model::Category;
        let ctx = Context::default();
        let mut dashboard = Dashboard::for_test(&ctx);
        dashboard.recorder = Some(status(true));
        dashboard.nav.section(Page::Settings);
        let output = pointer_frame(&ctx, &mut dashboard, vec![]);
        // Only the category row has Edit colors… while Custom isn't the theme.
        let edit = text_rects(&output, "Edit colors…")[0].center();
        pointer_click(&ctx, &mut dashboard, edit, egui::PointerButton::Primary);
        let output = pointer_frame(&ctx, &mut dashboard, vec![]);
        assert!(dashboard.dialog.is_none(), "no modal over the page");
        assert!(matches!(dashboard.popup, Some(Popup::CategoryColors(None))));
        assert!(has(&output, "Category colors"), "{:?}", texts(&output));
        // The popover's chip, not anything else on the page.
        let games = *text_rects(&output, "Games").last().unwrap();
        assert!(games.top() > edit.y, "the popover opens under its button");
        pointer_click(
            &ctx,
            &mut dashboard,
            games.center(),
            egui::PointerButton::Primary,
        );
        pointer_frame(&ctx, &mut dashboard, vec![]);
        let output = pointer_frame(&ctx, &mut dashboard, vec![]);
        let theirs = crate::dashboard::widgets::format_hex(
            crate::dashboard::theme::Tokens::for_dark(true)
                .category(Category::Games)
                .to_srgba_unmultiplied(),
        );
        let hex = text_rects(&output, &theirs);
        assert!(!hex.is_empty(), "the picker opened: {:?}", texts(&output));
        pointer_click(
            &ctx,
            &mut dashboard,
            pos2(hex[0].left() + 60.0, hex[0].top() - 130.0),
            egui::PointerButton::Primary,
        );
        assert!(
            dashboard
                .prefs
                .category_colors
                .contains_key(&Category::Games),
            "the picked color is kept"
        );
        assert!(
            matches!(dashboard.popup, Some(Popup::CategoryColors(Some("Games")))),
            "a press in the picker keeps the popover and the picker open"
        );
    }

    /// Reset sits right beside Edit colors…, not across a gap.
    #[test]
    fn theme_reset_sits_beside_edit_colors() {
        use crate::dashboard::theme::ThemeChoice;
        let ctx = Context::default();
        let mut dashboard = Dashboard::for_test(&ctx);
        dashboard.recorder = Some(status(true));
        dashboard.nav.section(Page::Settings);
        dashboard.prefs.choose_theme(&ctx, ThemeChoice::Custom);
        let output = frame(&ctx, &mut dashboard, [1100.0, 2600.0]);
        let reset = text_rects(&output, "Reset")[0];
        let edit = text_rects(&output, "Edit colors…")[0];
        // Each button pads its label by 14 on either side; the rest is the gap between them.
        let gap =
            edit.left() - reset.right() - 2.0 * crate::dashboard::theme::Tokens::CONTROL_PADDING;
        assert!((2.0..=8.0).contains(&gap), "gap between the buttons: {gap}");
    }

    #[test]
    fn dialogs_show_their_previews_before_committing() {
        use crate::dashboard::{AppInfo, DeletePreview, dialogs::Dialog};
        let ctx = Context::default();
        let mut dashboard = Dashboard::for_test(&ctx);
        dashboard.recorder = Some(status(true));
        let report = report(&dashboard);
        let key = "steam:1086940".to_owned();
        let mut app = report.apps[0].clone();
        app.last_seen_ms = 1_000;
        dashboard.apps = report
            .apps
            .iter()
            .map(|app| AppIdentity {
                key: app.key.clone(),
                name: app.name.clone(),
                category: app.category,
            })
            .collect();
        dashboard.infos.entry(key.clone()).or_default().finish(
            key.clone(),
            Ok(Arc::new(AppInfo {
                all_time: Some(app),
                sources: vec![key.clone()],
                automatic: None,
            })),
        );
        let draw = |dashboard: &mut Dashboard| {
            let input = || egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1100.0, 900.0))),
                ..egui::RawInput::default()
            };
            let mut last = None;
            for _ in 0..3 {
                let mut output = ctx.run_ui(input(), |ui| {
                    dashboard.draw_shell(ui);
                    dashboard.draw_dialog(ui.ctx());
                });
                output.textures_delta.clear();
                last = Some(output);
            }
            last.unwrap()
        };

        dashboard.open_edit(&key);
        let output = draw(&mut dashboard);
        for label in ["Edit app", "Display name", "Save", "Productivity"] {
            assert!(has(&output, label), "edit {label}: {:?}", texts(&output));
        }
        assert!(matches!(&dashboard.dialog, Some(Dialog::Edit(draft)) if draft.prefilled));
        assert!(!has(&output, "What changes"), "no shifting preview box");

        // Grouping has no dialog: it opens the Library with the app ticked, and the bar
        // there groups the ticked apps under the most used one.
        dashboard.dialog = None;
        let range_key = (dashboard.nav.view.range, dashboard.nav.view.exclude_idle);
        dashboard
            .report
            .finish(range_key, Ok(Arc::new(report.clone())));
        dashboard.open_group(&key);
        assert!(dashboard.dialog.is_none());
        assert_eq!(dashboard.nav.page(), &Page::Library);
        assert_eq!(dashboard.selection, vec![key.clone()]);
        dashboard.selection.push(r"exe:c:\firefox.exe".into());
        let output = draw(&mut dashboard);
        for label in [
            "2 selected",
            "Group as A game with a deliberat…",
            "Stop tracking",
            "Delete history…",
            "Clear selection",
        ] {
            assert!(has(&output, label), "group {label}: {:?}", texts(&output));
        }

        dashboard.dialog = None;
        dashboard.open_delete(None);
        if let Some(Dialog::Delete(draft)) = &mut dashboard.dialog {
            let start = dashboard.nav.view.range.start;
            draft.preview = Some(Ok(DeletePreview {
                name: "All recorded activity".into(),
                first_ms: Some(0),
                last_ms: Some(1),
                sessions: 214,
                focused_ms: 4 * HOUR,
                days: Some(
                    (0..30)
                        .map(|offset| (start - chrono::Days::new(offset), HOUR))
                        .rev()
                        .collect(),
                ),
            }));
        }
        let output = draw(&mut dashboard);
        for label in [
            "Delete all recorded history?",
            "This permanently deletes all 214 sessions",
            "Delete 214 sessions",
        ] {
            assert!(has(&output, label), "delete {label}: {:?}", texts(&output));
        }
    }

    #[test]
    fn settings_shows_every_section_in_both_layouts() {
        for size in [[1100.0, 2600.0], [1440.0, 2600.0]] {
            let ctx = Context::default();
            let mut dashboard = Dashboard::for_test(&ctx);
            let mut recorder = status(true);
            recorder
                .settings
                .excluded
                .insert(r"exe:c:\apps\discord.exe".into());
            dashboard.settings = recorder.settings.clone();
            dashboard.recorder = Some(recorder);
            dashboard.nav.section(Page::Settings);
            let output = frame(&ctx, &mut dashboard, size);
            for label in [
                "Start at sign-in",
                "Theme",
                "Tidepool",
                "Porcelain",
                "Afterglow",
                "Midnight",
                "Custom",
                "Week starts on",
                "Idle threshold",
                "Excluded apps",
                "Discord",
                "Export sessions to CSV",
                "Back up database",
                "Delete all history…",
                "Recorder",
                "Closing this window doesn't stop recording.",
            ] {
                assert!(
                    has(&output, label),
                    "settings {label} at {size:?}: {:?}",
                    texts(&output)
                );
            }
        }
    }

    #[test]
    fn choosing_custom_shows_its_colors_started_from_the_theme_in_use() {
        use crate::dashboard::theme::ThemeChoice;
        let ctx = Context::default();
        let mut dashboard = Dashboard::for_test(&ctx);
        dashboard.recorder = Some(status(true));
        dashboard.nav.section(Page::Settings);
        dashboard.prefs.choose_theme(&ctx, ThemeChoice::Midnight);
        let output = frame(&ctx, &mut dashboard, [1100.0, 2600.0]);
        // Only the category row's Edit colors… until Custom is chosen.
        assert_eq!(
            text_rects(&output, "Edit colors…").len(),
            1,
            "{:?}",
            texts(&output)
        );

        dashboard.prefs.choose_theme(&ctx, ThemeChoice::Custom);
        let output = frame(&ctx, &mut dashboard, [1100.0, 2600.0]);
        for label in ["Edit colors…", "Reset"] {
            assert!(has(&output, label), "custom {label}: {:?}", texts(&output));
        }
        assert_eq!(
            text_rects(&output, "Edit colors…").len(),
            2,
            "the Theme and Category colors rows' buttons share their name"
        );
        // The chips start from Midnight's colors; their hex shows on hover.
        let started = dashboard.prefs.custom_theme.unwrap();
        assert_eq!(started.background, [0x0b, 0x10, 0x20, 255]);
        assert_eq!(started.accent, [0x8a, 0xa4, 0xff, 255]);

        // Another theme keeps the custom colors for when Custom is chosen again.
        let custom = dashboard.prefs.custom_theme;
        dashboard.prefs.choose_theme(&ctx, ThemeChoice::Paper);
        dashboard.prefs.choose_theme(&ctx, ThemeChoice::Custom);
        assert_eq!(dashboard.prefs.custom_theme, custom);
    }

    #[test]
    fn right_clicking_a_theme_copies_it_into_custom_and_reset_restores_dark() {
        use crate::dashboard::theme::{ThemeChoice, ThemeColors};
        let ctx = Context::default();
        let mut dashboard = Dashboard::for_test(&ctx);
        dashboard.recorder = Some(status(true));
        dashboard.nav.section(Page::Settings);
        dashboard.prefs.choose_theme(&ctx, ThemeChoice::Custom);
        let output = pointer_frame(&ctx, &mut dashboard, vec![]);
        // The tile's preview sits above its name.
        let afterglow = text_rects(&output, "Afterglow")[0].center_top() - vec2(0.0, 32.0);
        pointer_click(
            &ctx,
            &mut dashboard,
            afterglow,
            egui::PointerButton::Secondary,
        );
        let output = pointer_frame(&ctx, &mut dashboard, vec![]);
        assert_eq!(dashboard.prefs.appearance, ThemeChoice::Custom);
        assert_eq!(
            dashboard.prefs.custom_theme.map(|colors| colors.accent),
            Some([0xff, 0xad, 0x88, 255]),
            "Afterglow's colors were copied"
        );

        let reset = text_rects(&output, "Reset")[0].center();
        pointer_click(&ctx, &mut dashboard, reset, egui::PointerButton::Primary);
        assert_eq!(dashboard.prefs.custom_theme, Some(ThemeColors::DEFAULT));

        // Right-clicking does nothing while another theme is chosen.
        dashboard.prefs.choose_theme(&ctx, ThemeChoice::Midnight);
        pointer_frame(&ctx, &mut dashboard, vec![]);
        pointer_click(
            &ctx,
            &mut dashboard,
            afterglow,
            egui::PointerButton::Secondary,
        );
        assert_eq!(dashboard.prefs.appearance, ThemeChoice::Midnight);
        assert_eq!(dashboard.prefs.custom_theme, Some(ThemeColors::DEFAULT));
    }

    #[test]
    fn shift_f10_on_a_focused_theme_copies_it_into_custom() {
        use crate::dashboard::theme::ThemeChoice;
        let ctx = Context::default();
        let mut dashboard = Dashboard::for_test(&ctx);
        dashboard.recorder = Some(status(true));
        dashboard.nav.section(Page::Settings);
        dashboard.prefs.choose_theme(&ctx, ThemeChoice::Custom);
        pointer_frame(&ctx, &mut dashboard, vec![]);
        ctx.memory_mut(|memory| {
            memory.request_focus(super::settings::theme_tile_id(ThemeChoice::Paper));
        });
        pointer_frame(&ctx, &mut dashboard, vec![]);
        let key = |pressed| egui::Event::Key {
            key: egui::Key::F10,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::SHIFT,
        };
        pointer_frame(&ctx, &mut dashboard, vec![key(true), key(false)]);
        assert_eq!(dashboard.prefs.appearance, ThemeChoice::Custom);
        assert_eq!(
            dashboard.prefs.custom_theme,
            Some(ThemeChoice::Paper.colors(false, &dashboard.prefs.custom_colors(&ctx)))
        );
    }

    #[test]
    fn the_theme_description_keeps_its_height_when_custom_is_chosen() {
        use super::settings::{THEME_DETAIL, THEME_DETAIL_CUSTOM};
        use crate::dashboard::theme::ThemeChoice;
        let ctx = Context::default();
        let mut dashboard = Dashboard::for_test(&ctx);
        dashboard.recorder = Some(status(true));
        dashboard.nav.section(Page::Settings);
        let size = [1100.0, 2600.0];
        let height = |dashboard: &mut Dashboard, detail| {
            let output = frame(&ctx, dashboard, size);
            text_rects(&output, detail)[0].height()
        };
        let before = height(&mut dashboard, THEME_DETAIL);
        dashboard.prefs.choose_theme(&ctx, ThemeChoice::Custom);
        let custom = height(&mut dashboard, THEME_DETAIL_CUSTOM);
        assert!(before < 20.0, "one line at the narrowest window: {before}");
        assert_eq!(before, custom);
    }

    #[test]
    fn the_custom_tile_previews_the_colors_custom_starts_from() {
        use crate::dashboard::theme::ThemeChoice;
        let ctx = Context::default();
        let mut dashboard = Dashboard::for_test(&ctx);
        dashboard.prefs.choose_theme(&ctx, ThemeChoice::Paper);
        let paper = ThemeChoice::Paper.colors(false, &dashboard.prefs.custom_colors(&ctx));
        assert_eq!(dashboard.prefs.custom_theme, None);
        assert_eq!(dashboard.prefs.custom_colors(&ctx), paper);
        dashboard.prefs.choose_theme(&ctx, ThemeChoice::Custom);
        assert_eq!(dashboard.prefs.custom_theme, Some(paper));
    }

    #[test]
    fn back_closes_the_theme_colors_before_leaving_settings() {
        use crate::dashboard::theme::ThemeChoice;
        let ctx = Context::default();
        let mut dashboard = Dashboard::for_test(&ctx);
        dashboard.recorder = Some(status(true));
        dashboard.nav.section(Page::Overview);
        dashboard.nav.drill(Page::Settings);
        dashboard.prefs.choose_theme(&ctx, ThemeChoice::Tidepool);
        dashboard.prefs.choose_theme(&ctx, ThemeChoice::Custom);
        pointer_frame(&ctx, &mut dashboard, vec![]);
        dashboard.popup = Some(Popup::ThemeColors(None));

        let back = |pressed| egui::Event::PointerButton {
            pos: pos2(5.0, 5.0),
            button: egui::PointerButton::Extra1,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1100.0, 1600.0))),
                events: vec![back(true), back(false)],
                ..egui::RawInput::default()
            },
            |ui| {
                dashboard.history_navigation(ui.ctx());
                dashboard.draw_shell(ui);
            },
        );
        output.textures_delta.clear();
        assert!(
            dashboard.popup.is_none(),
            "Back closes the theme colors first"
        );
        assert_eq!(dashboard.nav.page(), &Page::Settings);
    }

    #[test]
    fn leaving_settings_dismisses_its_color_popovers_without_a_pointer_press() {
        use crate::dashboard::theme::ThemeChoice;
        let ctx = Context::default();
        let mut dashboard = Dashboard::for_test(&ctx);
        dashboard.recorder = Some(status(true));
        dashboard.prefs.choose_theme(&ctx, ThemeChoice::Custom);
        for popup in [
            Popup::ThemeColors(Some("Accent")),
            Popup::CategoryColors(None),
        ] {
            dashboard.nav.section(Page::Settings);
            dashboard.popup = Some(popup);
            pointer_frame(&ctx, &mut dashboard, vec![]);
            assert!(dashboard.popup.is_some());

            dashboard.nav.section(Page::Library);
            pointer_frame(&ctx, &mut dashboard, vec![]);
            assert!(dashboard.popup.is_none());
        }
    }

    /// Edit colors… opens the custom theme's colors in a popover, not a dialog, so the page
    /// stays undimmed. A chip's picker opens inside it, and picking there keeps both open;
    /// Esc then closes the picker first and the popover second.
    #[test]
    fn theme_colors_open_in_a_popover_that_keeps_its_picker() {
        use crate::dashboard::theme::{ThemeChoice, ThemeColors};
        let ctx = Context::default();
        let mut dashboard = Dashboard::for_test(&ctx);
        dashboard.recorder = Some(status(true));
        dashboard.nav.section(Page::Settings);
        dashboard.prefs.choose_theme(&ctx, ThemeChoice::Custom);
        dashboard.prefs.custom_theme = Some(ThemeColors::DEFAULT);
        let output = pointer_frame(&ctx, &mut dashboard, vec![]);
        let edit = text_rects(&output, "Edit colors…")[0].center();
        pointer_click(&ctx, &mut dashboard, edit, egui::PointerButton::Primary);
        let output = pointer_frame(&ctx, &mut dashboard, vec![]);
        assert!(dashboard.dialog.is_none(), "no modal over the page");
        assert!(matches!(dashboard.popup, Some(Popup::ThemeColors(None))));
        assert!(has(&output, "Custom theme colors"), "{:?}", texts(&output));
        let popover_top = text_rects(&output, "Custom theme colors")[0].top();
        assert!(popover_top > edit.y, "the popover opens under its button");

        let accent = text_rects(&output, "Accent")[0].center();
        pointer_click(&ctx, &mut dashboard, accent, egui::PointerButton::Primary);
        pointer_frame(&ctx, &mut dashboard, vec![]);
        let output = pointer_frame(&ctx, &mut dashboard, vec![]);
        assert!(
            matches!(dashboard.popup, Some(Popup::ThemeColors(Some("Accent")))),
            "the accent picker opened"
        );
        let hex = crate::dashboard::widgets::format_hex(ThemeColors::DEFAULT.accent);
        let field = *text_rects(&output, &hex)
            .last()
            .expect("the picker's hex field");
        // The picker's square sits above its hex field, outside the popover.
        pointer_click(
            &ctx,
            &mut dashboard,
            pos2(field.left() + 60.0, field.top() - 130.0),
            egui::PointerButton::Primary,
        );
        assert_ne!(
            dashboard.prefs.custom_theme.map(|colors| colors.accent),
            Some(ThemeColors::DEFAULT.accent),
            "the picked accent applies at once"
        );
        assert!(
            matches!(dashboard.popup, Some(Popup::ThemeColors(Some("Accent")))),
            "a press in the picker keeps the popover and the picker open"
        );

        let escape = |pressed| egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        pointer_frame(&ctx, &mut dashboard, vec![escape(true), escape(false)]);
        assert!(
            matches!(dashboard.popup, Some(Popup::ThemeColors(None))),
            "Esc closes the picker first"
        );
        pointer_frame(&ctx, &mut dashboard, vec![]);
        pointer_frame(&ctx, &mut dashboard, vec![escape(true), escape(false)]);
        assert!(dashboard.popup.is_none(), "then the popover");
    }

    /// Each excluded app's remove button sits at the card's right edge, whatever the length
    /// of the app's path.
    #[test]
    fn excluded_apps_line_up_their_remove_buttons() {
        let ctx = Context::default();
        let mut dashboard = Dashboard::for_test(&ctx);
        let mut recorder = status(true);
        for key in [
            r"exe:c:\a.exe",
            r"exe:c:\programs\a much longer folder name\deeper still\b.exe",
        ] {
            recorder.settings.excluded.insert(key.into());
        }
        dashboard.settings = recorder.settings.clone();
        dashboard.recorder = Some(recorder);
        dashboard.nav.section(Page::Settings);
        let output = frame(&ctx, &mut dashboard, [1100.0, 2600.0]);
        let removes = text_rects(&output, egui_phosphor::regular::X);
        assert_eq!(removes.len(), 2, "one remove button per app");
        assert!(
            (removes[0].center().x - removes[1].center().x).abs() < 0.5,
            "remove buttons share a column: {removes:?}"
        );
        let add = text_rects(&output, "Add from running apps")[0];
        assert!(
            removes[0].right() > add.right(),
            "remove buttons sit at the card's right edge, past the Add button's label"
        );
    }

    fn pointer_frame(
        ctx: &Context,
        dashboard: &mut Dashboard,
        events: Vec<egui::Event>,
    ) -> FullOutput {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1100.0, 1600.0))),
                events,
                ..egui::RawInput::default()
            },
            |ui| dashboard.draw_shell(ui),
        );
        output.textures_delta.clear();
        output
    }

    /// Hover, then press and release on `at`, one frame per step.
    fn pointer_click(
        ctx: &Context,
        dashboard: &mut Dashboard,
        at: egui::Pos2,
        button: egui::PointerButton,
    ) {
        let event = |pressed| egui::Event::PointerButton {
            pos: at,
            button,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let steps = [
            vec![egui::Event::PointerMoved(at)],
            vec![event(true)],
            vec![event(false)],
        ];
        for events in steps {
            pointer_frame(ctx, dashboard, events);
        }
    }

    fn secondary_click(ctx: &Context, dashboard: &mut Dashboard, at: egui::Pos2) {
        pointer_click(ctx, dashboard, at, egui::PointerButton::Secondary);
    }

    /// A row's tick box ticks the app; it doesn't open it, and each row has a box of its own.
    #[test]
    fn library_tick_boxes_select_rows_without_opening_them() {
        let ctx = Context::default();
        let mut dashboard = Dashboard::for_test(&ctx);
        dashboard.recorder = Some(status(true));
        let report = report(&dashboard);
        let key = (dashboard.nav.view.range, dashboard.nav.view.exclude_idle);
        dashboard.report.finish(key, Ok(Arc::new(report)));
        dashboard.nav.section(Page::Library);
        let output = pointer_frame(&ctx, &mut dashboard, vec![]);
        let name = text_rects(&output, "Firefox")[0];
        // The tick box column sits left of the icon tile and the gap before it.
        let tick = pos2(name.left() - 70.0, name.center().y);
        pointer_click(&ctx, &mut dashboard, tick, egui::PointerButton::Primary);
        pointer_frame(&ctx, &mut dashboard, vec![]);
        assert_eq!(dashboard.nav.page(), &Page::Library, "still on the Library");
        assert_eq!(dashboard.selection, vec![r"exe:c:\firefox.exe".to_owned()]);
        let output = pointer_frame(&ctx, &mut dashboard, vec![]);
        assert!(has(&output, "1 selected"), "{:?}", texts(&output));
    }

    /// Opening search swaps in a field of the same size with the same shortcut, so nothing
    /// moves: the recorder's status beside it stays put and clear of the field's icon.
    #[test]
    fn opening_search_leaves_the_status_beside_it_in_place() {
        let ctx = Context::default();
        let mut dashboard = Dashboard::for_test(&ctx);
        dashboard.recorder = Some(status(true));
        let closed = frame(&ctx, &mut dashboard, [1100.0, 1600.0]);
        let before = text_rects(&closed, "Recording")[0];
        dashboard.open_search(&ctx);
        let open = frame(&ctx, &mut dashboard, [1100.0, 1600.0]);
        let after = text_rects(&open, "Recording")[0];
        assert_eq!(before, after, "the status moved when search opened");
        assert!(!text_rects(&open, "Ctrl K").is_empty());
        assert_eq!(
            text_rects(&closed, "Ctrl K"),
            text_rects(&open, "Ctrl K"),
            "the shortcut stays put until something is typed"
        );
        let hint = text_rects(&open, "Search")[0];
        assert_eq!(
            text_rects(&closed, "Search")[0],
            hint,
            "the placeholder sits where the closed control's label did"
        );
        // The field's icon and padding sit between the status and the hint.
        assert!(
            after.right() + 30.0 < hint.left(),
            "{after:?} runs into {hint:?}"
        );
    }

    /// A click on the open search field's shortcut keeps the caret in the field, and Ctrl+K
    /// with search already open puts it back.
    #[test]
    fn clicking_the_open_search_field_keeps_typing_in_it() {
        let ctx = Context::default();
        let mut dashboard = Dashboard::for_test(&ctx);
        dashboard.recorder = Some(status(true));
        frame(&ctx, &mut dashboard, [1100.0, 1600.0]);
        dashboard.open_search(&ctx);
        let open = pointer_frame(&ctx, &mut dashboard, vec![]);
        let field = egui::Id::new(crate::dashboard::shell::SEARCH_FIELD);
        let badge = text_rects(&open, "Ctrl K")[0].center();
        pointer_click(&ctx, &mut dashboard, badge, egui::PointerButton::Primary);
        pointer_frame(&ctx, &mut dashboard, vec![]);
        assert!(
            ctx.memory(|memory| memory.has_focus(field)),
            "the badge took the caret"
        );
        ctx.memory_mut(|memory| memory.surrender_focus(field));
        dashboard.open_search(&ctx);
        pointer_frame(&ctx, &mut dashboard, vec![]);
        assert!(
            ctx.memory(|memory| memory.has_focus(field)),
            "Ctrl+K didn't refocus"
        );
    }

    /// In a restored window, every point of the Close button outside the resize edges and
    /// corner closes the window; none of it is left to drag.
    #[test]
    fn close_answers_right_up_to_the_resize_corner() {
        let ctx = Context::default();
        let mut dashboard = Dashboard::for_test(&ctx);
        dashboard.recorder = Some(status(true));
        frame(&ctx, &mut dashboard, [1100.0, 1600.0]);
        // Beside the 12 pt corner, below the 5 pt top edge.
        let at = pos2(1100.0 - 23.0, 8.0);
        let event = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        pointer_frame(&ctx, &mut dashboard, vec![egui::Event::PointerMoved(at)]);
        pointer_frame(&ctx, &mut dashboard, vec![event(true)]);
        let release = pointer_frame(&ctx, &mut dashboard, vec![event(false)]);
        let closed = release.viewport_output.values().any(|viewport| {
            viewport
                .commands
                .iter()
                .any(|command| matches!(command, egui::ViewportCommand::Close))
        });
        assert!(closed, "a click at {at:?} didn't close the window");
    }

    /// The title bar's extra hit areas (beside the resize corner on Close, the frame around
    /// the open search text) take clicks only: the keyboard stops on each control once.
    #[test]
    fn title_bar_controls_are_one_keyboard_stop_each() {
        let ctx = Context::default();
        let mut dashboard = Dashboard::for_test(&ctx);
        dashboard.recorder = Some(status(true));
        frame(&ctx, &mut dashboard, [1100.0, 1600.0]);
        dashboard.open_search(&ctx);
        let open = pointer_frame(&ctx, &mut dashboard, vec![]);
        let search = text_rects(&open, "Search")[0];
        pointer_frame(&ctx, &mut dashboard, vec![]);
        ctx.viewport(|viewport| {
            let stops: Vec<_> = viewport
                .prev_pass
                .widgets
                .layers()
                .flat_map(|(_, widgets)| widgets.iter())
                .filter(|widget| widget.sense.is_focusable())
                .map(|widget| widget.rect)
                .collect();
            let caption = stops
                .iter()
                .filter(|rect| rect.top() < 48.0 && rect.left() >= 1100.0 - 3.0 * 46.0)
                .count();
            assert_eq!(caption, 3, "one stop per caption button: {stops:?}");
            let in_search = stops
                .iter()
                .filter(|rect| rect.top() < 48.0 && rect.intersects(search))
                .count();
            assert_eq!(in_search, 1, "one stop in the search field: {stops:?}");
        });
    }

    /// The nav's tabs share the title bar's center line with the search field, so its track
    /// fits inside the bar instead of hanging over its bottom edge.
    #[test]
    fn nav_tabs_are_centered_in_the_title_bar() {
        let ctx = Context::default();
        let mut dashboard = Dashboard::for_test(&ctx);
        dashboard.recorder = Some(status(true));
        let output = frame(&ctx, &mut dashboard, [1100.0, 1600.0]);
        // The topmost match: "Overview" is also the page's heading.
        let center = |label: &str| {
            text_rects(&output, label)
                .iter()
                .map(|rect| rect.center().y)
                .fold(f32::INFINITY, f32::min)
        };
        let search = center("Search");
        for label in ["Overview", "Library", "Timeline"] {
            let y = center(label);
            // Within the pixel each control snaps to.
            assert!(
                (y - search).abs() <= 1.5,
                "{label} at {y}, search at {search}"
            );
        }
    }

    #[test]
    fn title_bar_drag_uses_the_press_position_when_the_first_move_arrives_with_it() {
        for from_tab in [true, false] {
            let ctx = Context::default();
            let mut dashboard = Dashboard::for_test(&ctx);
            dashboard.recorder = Some(status(true));
            let output = frame(&ctx, &mut dashboard, [1100.0, 1600.0]);
            let tab = text_rects(&output, "Timeline")[0].center();
            // Empty bar space, past the last tab and before the actions, at the bar's middle.
            let empty = pos2(text_rects(&output, "Library")[0].right() + 60.0, 24.0);
            let start = if from_tab { tab } else { empty };
            let moved = empty + vec2(30.0, 0.0);
            pointer_frame(&ctx, &mut dashboard, vec![egui::Event::PointerMoved(start)]);
            let press = pointer_frame(
                &ctx,
                &mut dashboard,
                vec![
                    egui::Event::PointerButton {
                        pos: start,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                    egui::Event::PointerMoved(moved),
                ],
            );
            let drag = pointer_frame(
                &ctx,
                &mut dashboard,
                vec![egui::Event::PointerMoved(moved + vec2(1.0, 0.0))],
            );
            let started = [press, drag].iter().any(|frame| {
                frame.viewport_output.values().any(|viewport| {
                    viewport
                        .commands
                        .iter()
                        .any(|command| matches!(command, egui::ViewportCommand::StartDrag))
                })
            });
            assert_eq!(started, !from_tab, "drag starting at {start:?}");
        }
    }

    /// A right-click on a Top apps row opens the app menu for that row's app, anchored at the
    /// pointer, and the menu is drawn on the page.
    #[test]
    fn right_click_on_a_top_app_opens_the_app_menu() {
        let ctx = Context::default();
        let mut dashboard = Dashboard::for_test(&ctx);
        dashboard.recorder = Some(status(true));
        let key = (dashboard.nav.view.range, dashboard.nav.view.exclude_idle);
        dashboard
            .report
            .finish(key, Ok(Arc::new(report(&dashboard))));
        let output = frame(&ctx, &mut dashboard, [1100.0, 1600.0]);
        assert!(has(&output, "Top apps"));
        let at = text_rects(&output, "Firefox")[0].center();
        secondary_click(&ctx, &mut dashboard, at);
        match &dashboard.popup {
            Some(Popup::AppMenu(app, anchor)) => {
                assert_eq!(
                    app, r"exe:c:\firefox.exe",
                    "the menu is for the clicked row"
                );
                assert_eq!(anchor.min, at, "anchored at the pointer");
                assert_eq!(anchor.size(), egui::Vec2::ZERO, "zero-size anchor");
            }
            _ => panic!("a right-click on a top app opens the app menu"),
        }
        let output = frame(&ctx, &mut dashboard, [1100.0, 1600.0]);
        assert!(
            has(&output, "Edit app…"),
            "the menu draws: {:?}",
            texts(&output)
        );
        assert!(has(&output, "Stop tracking this app"));
    }

    /// A right-click on a Library row opens the same app menu as its ⋯ button, at the pointer.
    #[test]
    fn right_click_on_a_library_row_opens_the_app_menu() {
        let ctx = Context::default();
        let mut dashboard = Dashboard::for_test(&ctx);
        dashboard.recorder = Some(status(true));
        let key = (dashboard.nav.view.range, dashboard.nav.view.exclude_idle);
        dashboard
            .report
            .finish(key, Ok(Arc::new(report(&dashboard))));
        dashboard.nav.section(Page::Library);
        let output = frame(&ctx, &mut dashboard, [1100.0, 1600.0]);
        let rows = text_rects(&output, "Firefox");
        assert_eq!(
            rows.len(),
            1,
            "one Library row for Firefox: {:?}",
            texts(&output)
        );
        let at = rows[0].center();
        secondary_click(&ctx, &mut dashboard, at);
        match &dashboard.popup {
            Some(Popup::AppMenu(app, anchor)) => {
                assert_eq!(
                    app, r"exe:c:\firefox.exe",
                    "the menu is for the clicked row"
                );
                assert_eq!(anchor.min, at, "anchored at the pointer");
            }
            _ => panic!("a right-click on a Library row opens the app menu"),
        }
        let output = frame(&ctx, &mut dashboard, [1100.0, 1600.0]);
        assert!(
            has(&output, "Edit app…"),
            "the menu draws: {:?}",
            texts(&output)
        );
    }

    /// A right-click on a row of the day's Apps card opens the app menu for that app.
    #[test]
    fn right_click_on_a_day_app_row_opens_the_app_menu() {
        use tempora::storage::{TimelineEntry, TimelineKind};
        let ctx = Context::default();
        let mut dashboard = Dashboard::for_test(&ctx);
        dashboard.recorder = Some(status(true));
        let date = dashboard.nav.view.range.start;
        let base = crate::dashboard::format::day_start(date, dashboard.zone) + 20 * HOUR;
        let mut report = report(&dashboard);
        report.timeline = vec![TimelineEntry {
            start_ms: base,
            end_ms: base + HOUR,
            kind: TimelineKind::Focus("steam:1086940".into()),
        }];
        dashboard
            .day_report
            .finish((date, false), Ok(Arc::new(report)));
        dashboard.nav.drill(Page::Day(date));
        let output = frame(&ctx, &mut dashboard, [1100.0, 1600.0]);
        assert!(has(&output, "Apps"), "{:?}", texts(&output));
        let rows = text_rects(&output, "Firefox");
        assert_eq!(rows.len(), 1, "one Apps row for Firefox");
        secondary_click(&ctx, &mut dashboard, rows[0].center());
        assert!(
            matches!(&dashboard.popup, Some(Popup::AppMenu(app, _)) if app == r"exe:c:\firefox.exe"),
            "a right-click on the Apps row opens its app menu"
        );
    }

    /// The Day page's cards speak the lane's color language: bars in category colors until a
    /// row is hovered, and no "Mixed" badges.
    #[test]
    fn day_cards_use_category_colors() {
        use tempora::storage::{TimelineEntry, TimelineKind};
        let ctx = Context::default();
        let mut dashboard = Dashboard::for_test(&ctx);
        dashboard.recorder = Some(status(true));
        let date = dashboard.nav.view.range.start;
        let base = crate::dashboard::format::day_start(date, dashboard.zone) + 20 * HOUR;
        let mut report = report(&dashboard);
        // Game and browser taking turns: one session mixing both, and more sessions after.
        let minute = 60_000;
        report.timeline = (0..12)
            .map(|step| TimelineEntry {
                start_ms: base + step * 10 * minute,
                end_ms: base + (step + 1) * 10 * minute,
                kind: TimelineKind::Focus(
                    if step % 2 == 0 {
                        "steam:1086940"
                    } else {
                        r"exe:c:irefox.exe"
                    }
                    .into(),
                ),
            })
            .collect();
        dashboard
            .day_report
            .finish((date, false), Ok(Arc::new(report)));
        dashboard.nav.drill(Page::Day(date));
        let output = frame(&ctx, &mut dashboard, [1100.0, 1600.0]);
        assert!(
            !has(&output, "Mixed"),
            "no Mixed badge: {:?}",
            texts(&output)
        );
        let colors = crate::dashboard::theme::Tokens::of(&ctx);
        let mut fills = Vec::new();
        let mut cards = Vec::new();
        fn collect(shape: &Shape, fills: &mut Vec<(Rect, egui::Color32)>) {
            match shape {
                Shape::Rect(rect) => fills.push((rect.rect, rect.fill)),
                Shape::Vec(shapes) => shapes.iter().for_each(|shape| collect(shape, fills)),
                _ => {}
            }
        }
        for clipped in &output.shapes {
            collect(&clipped.shape, &mut fills);
        }
        let apps_title = text_rects(&output, "Apps")[0];
        let sessions_title = text_rects(&output, "Sessions")[0];
        for (rect, fill) in &fills {
            if *fill == colors.card
                && [apps_title, sessions_title]
                    .iter()
                    .any(|title| rect.contains(title.center()) && rect.top() < title.top())
            {
                cards.push(*rect);
            }
        }
        let card_of = |title: Rect| {
            cards
                .iter()
                .filter(|card| card.contains(title.center()))
                .min_by(|a, b| a.area().total_cmp(&b.area()))
                .copied()
                .expect("the title's card")
        };
        let apps = card_of(apps_title);
        // In the Apps card, the bars are in the apps' category colors.
        let games = colors.category(Category::Games);
        let browsers = colors.category(Category::Browsers);
        let bar_colors: Vec<egui::Color32> = fills
            .iter()
            .filter(|(rect, _)| apps.contains(rect.center()) && rect.height() <= 6.5)
            .map(|(_, fill)| *fill)
            .collect();
        assert!(bar_colors.contains(&games), "{bar_colors:?}");
        assert!(bar_colors.contains(&browsers), "{bar_colors:?}");
    }

    /// Beside a taller Sessions card, the Apps card lists every app instead of folding some
    /// into "N more apps" and leaving the room empty.
    #[test]
    fn the_apps_card_lists_every_app_while_they_fit_beside_sessions() {
        use tempora::storage::{TimelineEntry, TimelineKind};
        let ctx = Context::default();
        let mut dashboard = Dashboard::for_test(&ctx);
        dashboard.recorder = Some(status(true));
        let date = dashboard.nav.view.range.start;
        let base = crate::dashboard::format::day_start(date, dashboard.zone) + 8 * HOUR;
        let mut report = report(&dashboard);
        let template = report.apps[1].clone();
        let minute = 60_000;
        // Twelve apps of a few minutes each, more than the ten the card lists before folding.
        report.apps = (0..12)
            .map(|index| tempora::storage::AppSummary {
                key: format!(r"exe:c:\app{index}.exe"),
                name: format!("App {index}"),
                totals: tempora::storage::Totals {
                    focused_ms: (20 - index) * minute,
                    running_ms: (20 - index) * minute,
                    ..template.totals
                },
                ..template.clone()
            })
            .collect();
        // Twenty-four sessions, one app each, half an hour apart: a tall Sessions card.
        report.timeline = (0..24)
            .map(|index| TimelineEntry {
                start_ms: base + index * 30 * minute,
                end_ms: base + index * 30 * minute + 5 * minute,
                kind: TimelineKind::Focus(format!(r"exe:c:\app{}.exe", index % 12)),
            })
            .collect();
        dashboard
            .day_report
            .finish((date, false), Ok(Arc::new(report)));
        dashboard.nav.drill(Page::Day(date));
        let output = frame(&ctx, &mut dashboard, [1100.0, 2400.0]);
        assert!(
            !has(&output, "more apps"),
            "nothing folded away: {:?}",
            texts(&output)
        );
        for index in 0..12 {
            assert!(has(&output, &format!("App {index}")), "App {index} listed");
        }
    }

    fn drag(ctx: &Context, dashboard: &mut Dashboard, from: egui::Pos2, to: egui::Pos2) {
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        pointer_frame(ctx, dashboard, vec![egui::Event::PointerMoved(from)]);
        pointer_frame(ctx, dashboard, vec![button(from, true)]);
        // A real mouse moves a few pixels each frame.
        let steps = ((to - from).length() / 4.0).ceil().max(1.0) as usize;
        for step in 1..=steps {
            let at = from.lerp(to, step as f32 / steps as f32);
            pointer_frame(ctx, dashboard, vec![egui::Event::PointerMoved(at)]);
        }
    }

    fn release(ctx: &Context, dashboard: &mut Dashboard, at: egui::Pos2) -> FullOutput {
        pointer_frame(
            ctx,
            dashboard,
            vec![egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        )
    }

    /// The last move and the release in one frame, as a real mouse often sends them.
    fn release_after_move(ctx: &Context, dashboard: &mut Dashboard, at: egui::Pos2) {
        pointer_frame(
            ctx,
            dashboard,
            vec![
                egui::Event::PointerMoved(at),
                egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
    }

    fn escape() -> Vec<egui::Event> {
        vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]
    }

    #[test]
    fn dragging_across_days_totals_them_until_escape() {
        let ctx = Context::default();
        let mut dashboard = Dashboard::for_test(&ctx);
        dashboard.recorder = Some(status(true));
        // A past week, so every day has recorded time.
        let today = dashboard.today();
        let week_start = dashboard.prefs.week_start;
        let past = crate::dashboard::nav::period_range(
            crate::dashboard::nav::Period::Week,
            today - chrono::Days::new(7),
            week_start,
        );
        dashboard
            .nav
            .set_range(crate::dashboard::nav::Period::Week, past);
        let key = (dashboard.nav.view.range, dashboard.nav.view.exclude_idle);
        let report = report(&dashboard);
        dashboard.report.finish(key, Ok(Arc::new(report)));
        let output = frame(&ctx, &mut dashboard, [1100.0, 1600.0]);
        let day_label = |offset: u64| {
            (past.start + chrono::Days::new(offset))
                .format("%a %-d")
                .to_string()
        };
        let first = text_rects(&output, &day_label(0))[0];
        let third = text_rects(&output, &day_label(2))[0];
        let at = |label: Rect| pos2(label.center().x, label.top() - 40.0);
        let summary = "3 days · 1h 30m · 30m avg";
        drag(&ctx, &mut dashboard, at(first), at(third));
        let output = pointer_frame(&ctx, &mut dashboard, vec![]);
        assert!(
            has(&output, summary),
            "while dragging: {:?}",
            texts(&output)
        );
        release(&ctx, &mut dashboard, at(third));
        let output = pointer_frame(&ctx, &mut dashboard, vec![]);
        assert!(has(&output, summary), "kept after the release");
        assert_eq!(
            dashboard.nav.page(),
            &Page::Overview,
            "a drag opens no timeline"
        );
        pointer_frame(
            &ctx,
            &mut dashboard,
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        let output = pointer_frame(&ctx, &mut dashboard, vec![]);
        assert!(!has(&output, summary), "Escape clears the pick");

        let second = text_rects(&output, &day_label(1))[0];
        drag(&ctx, &mut dashboard, at(first), at(second));
        release_after_move(&ctx, &mut dashboard, at(third));
        let output = pointer_frame(&ctx, &mut dashboard, vec![]);
        assert!(
            has(&output, summary),
            "a release that arrives with the last move ends on that day: {:?}",
            texts(&output)
        );
    }

    #[test]
    fn the_lane_zooms_to_a_dragged_span_and_the_wheel_and_resets_follow() {
        use crate::dashboard::nav::DayZoom;
        use tempora::storage::{TimelineEntry, TimelineKind};
        let ctx = Context::default();
        let mut dashboard = Dashboard::for_test(&ctx);
        dashboard.recorder = Some(status(true));
        let date = dashboard.nav.view.range.start;
        let midnight = crate::dashboard::format::day_start(date, dashboard.zone);
        let base = midnight + 20 * HOUR;
        let mut report = report(&dashboard);
        report.timeline = vec![
            TimelineEntry {
                start_ms: base,
                end_ms: base + HOUR,
                kind: TimelineKind::Focus("steam:1086940".into()),
            },
            TimelineEntry {
                start_ms: base + HOUR,
                end_ms: base + 2 * HOUR,
                kind: TimelineKind::Paused,
            },
        ];
        dashboard
            .day_report
            .finish((date, false), Ok(Arc::new(report)));
        dashboard.nav.drill(Page::Day(date));
        // Active hours run 20:00 to 22:00, labelled at each quarter hour.
        let output = frame(&ctx, &mut dashboard, [1100.0, 1600.0]);
        let topmost = |label: &str| {
            text_rects(&output, label)
                .into_iter()
                .min_by(|a, b| a.top().total_cmp(&b.top()))
                .unwrap_or_else(|| panic!("{label} tick: {:?}", texts(&output)))
        };
        let (start, end) = (topmost("20:00"), topmost("22:00"));
        // The lane sits under the axis row: half the row, the card's gap, half the lane.
        let y = start.center().y + 8.0 + 14.0 + 22.0;
        let x = |share: f32| start.left() + (end.right() - start.left()) * share;
        let span = |dashboard: &Dashboard| match dashboard.nav.view.zoom {
            DayZoom::Custom { from, to, .. } => (from.ms, to.ms),
            other => panic!("expected a custom zoom, got {other:?}"),
        };
        let near = |actual: i64, expected: i64| (actual - expected).abs() <= 2 * 60_000;

        drag(&ctx, &mut dashboard, pos2(x(0.25), y), pos2(x(0.75), y));
        pointer_frame(&ctx, &mut dashboard, escape());
        release(&ctx, &mut dashboard, pos2(x(0.75), y));
        assert_eq!(
            dashboard.nav.view.zoom,
            DayZoom::Active,
            "Escape cancels the drag instead of zooming"
        );

        drag(&ctx, &mut dashboard, pos2(x(0.25), y), pos2(x(0.6), y));
        release_after_move(&ctx, &mut dashboard, pos2(x(0.75), y));
        let (from, to) = span(&dashboard);
        assert!(
            near(from, 20 * HOUR + 30 * 60_000) && near(to, 21 * HOUR + HOUR / 2),
            "picked 20:30 to 21:30: {from} {to}"
        );

        let zoomed = dashboard.nav.view.zoom;
        drag(&ctx, &mut dashboard, pos2(x(0.4), y), pos2(x(0.6), y));
        pointer_frame(&ctx, &mut dashboard, escape());
        release(&ctx, &mut dashboard, pos2(x(0.6), y));
        assert_eq!(
            dashboard.nav.view.zoom, zoomed,
            "Escape cancels a second drag and keeps the zoom it started from"
        );

        pointer_frame(
            &ctx,
            &mut dashboard,
            vec![
                egui::Event::PointerMoved(pos2(x(0.5), y)),
                egui::Event::Zoom(2.0),
            ],
        );
        let (from, to) = span(&dashboard);
        assert!(
            near(to - from, HOUR / 2),
            "Ctrl+wheel halves the span: {from} {to}"
        );
        assert!(
            near(from, 20 * HOUR + 45 * 60_000),
            "around the pointer: {from}"
        );

        let output = frame(&ctx, &mut dashboard, [1100.0, 1600.0]);
        assert!(has(&output, "Reset zoom"), "zoomed: {:?}", texts(&output));

        let key = |key| {
            vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }]
        };
        pointer_frame(&ctx, &mut dashboard, key(egui::Key::Escape));
        assert_eq!(
            dashboard.nav.view.zoom,
            DayZoom::Active,
            "Escape goes back to the preset"
        );

        drag(&ctx, &mut dashboard, pos2(x(0.25), y), pos2(x(0.75), y));
        release(&ctx, &mut dashboard, pos2(x(0.75), y));
        span(&dashboard);
        // Firefox is highlighted; the double-click lands on the game's block.
        let firefox = Some(r"exe:c:\firefox.exe".to_owned());
        dashboard.nav.view.lane_app = firefox.clone();
        for _ in 0..2 {
            pointer_click(
                &ctx,
                &mut dashboard,
                pos2(x(0.25), y),
                egui::PointerButton::Primary,
            );
        }
        assert_eq!(
            dashboard.nav.view.zoom,
            DayZoom::Active,
            "a double-click zooms back out"
        );
        assert_eq!(
            dashboard.nav.view.lane_app, firefox,
            "and its two clicks leave the highlight as it was"
        );

        dashboard.nav.view.set_zoom(DayZoom::Evening);
        frame(&ctx, &mut dashboard, [1100.0, 1600.0]);
        pointer_frame(
            &ctx,
            &mut dashboard,
            vec![
                egui::Event::PointerMoved(pos2(x(0.5), y)),
                egui::Event::Zoom(0.01),
            ],
        );
        assert!(
            dashboard.nav.view.zoomed(),
            "zoomed all the way out from Evening: {:?}",
            dashboard.nav.view.zoom
        );
        pointer_frame(&ctx, &mut dashboard, escape());
        assert_eq!(
            dashboard.nav.view.zoom,
            DayZoom::Evening,
            "a reset still goes back to Evening"
        );
    }

    #[test]
    fn app_detail_labels_old_sessions_with_their_own_range_while_the_next_loads() {
        use crate::dashboard::nav::Period;
        let ctx = Context::default();
        let mut dashboard = Dashboard::for_test(&ctx);
        dashboard.recorder = Some(status(true));
        let week = dashboard.nav.view.range;
        let report = report(&dashboard);
        dashboard.report.finish((week, false), Ok(Arc::new(report)));
        dashboard.nav.drill(Page::App("steam:1086940".into()));
        frame(&ctx, &mut dashboard, [1100.0, 1600.0]);
        // Step back a week; its report hasn't arrived.
        let previous = crate::dashboard::nav::period_range(
            Period::Week,
            week.start - chrono::Days::new(7),
            dashboard.prefs.week_start,
        );
        dashboard.nav.set_range(Period::Week, previous);
        let output = frame(&ctx, &mut dashboard, [1100.0, 1600.0]);
        let old = crate::dashboard::format::range_label(week, Period::Custom);
        let new = crate::dashboard::format::range_label(previous, Period::Week);
        assert!(
            has(&output, &format!("in {old}")),
            "the old sessions keep their week: {:?}",
            texts(&output)
        );
        assert!(
            !has(&output, &format!("in {new}")),
            "and aren't labelled with the new one: {:?}",
            texts(&output)
        );
    }

    #[test]
    fn a_day_still_loading_shows_the_previous_day_as_itself_then_fades_it() {
        use tempora::storage::{TimelineEntry, TimelineKind};
        let ctx = Context::default();
        let mut dashboard = Dashboard::for_test(&ctx);
        dashboard.recorder = Some(status(true));
        let date = dashboard.nav.view.range.start;
        let base = crate::dashboard::format::day_start(date, dashboard.zone) + 20 * HOUR;
        let mut report = report(&dashboard);
        report.timeline = vec![TimelineEntry {
            start_ms: base,
            end_ms: base + HOUR,
            kind: TimelineKind::Focus("steam:1086940".into()),
        }];
        dashboard
            .day_report
            .finish((date, false), Ok(Arc::new(report)));
        dashboard.nav.drill(Page::Day(date));
        frame(&ctx, &mut dashboard, [1100.0, 1600.0]);
        // The next day hasn't loaded yet.
        let next = date + chrono::Days::new(1);
        dashboard.nav.view.page = Page::Day(next);
        let draw = |dashboard: &mut Dashboard, second: f64| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1100.0, 1600.0))),
                    time: Some(second),
                    ..egui::RawInput::default()
                },
                |ui| dashboard.draw_shell(ui),
            );
            output.textures_delta.clear();
            output
        };
        // egui fades text by scaling its glyph colors, so this reads their alpha.
        fn alphas(output: &FullOutput, label: &str) -> Vec<u8> {
            fn walk(shape: &Shape, label: &str, out: &mut Vec<u8>) {
                match shape {
                    Shape::Text(text) if text.galley.text() == label => {
                        let alpha = text
                            .galley
                            .rows
                            .iter()
                            .flat_map(|row| row.row.visuals.mesh.vertices.iter())
                            .map(|vertex| vertex.color.a())
                            .max()
                            .unwrap_or(0);
                        out.push(alpha);
                    }
                    Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, label, out)),
                    _ => {}
                }
            }
            let mut out = Vec::new();
            for clipped in &output.shapes {
                walk(&clipped.shape, label, &mut out);
            }
            out
        }
        let output = draw(&mut dashboard, 10.0);
        assert!(
            has(&output, &next.format("%A, %b %-d").to_string()),
            "the new day's title is up"
        );
        assert!(
            !has(&output, "Nothing recorded this day"),
            "the previous day is drawn as itself, not clipped to the new one: {:?}",
            texts(&output)
        );
        let focused = alphas(&output, "Longest session");
        assert!(
            !focused.is_empty() && focused.iter().all(|alpha| *alpha == 255),
            "a quick load swaps without fading: {focused:?}"
        );
        let output = draw(&mut dashboard, 11.0);
        let focused = alphas(&output, "Longest session");
        assert!(
            !focused.is_empty() && focused.iter().all(|alpha| *alpha < 200),
            "a slow load fades the old totals back: {focused:?}"
        );
    }

    /// An idle, unfocused window schedules no repaint: with motion on, the entrances settle
    /// and nothing animates or polls the UI continuously (the worker wakes it only when
    /// results arrive).
    #[test]
    fn idle_pages_do_not_request_continuous_repaints() {
        for page in 0..4 {
            let ctx = Context::default();
            let mut dashboard = Dashboard::for_test(&ctx);
            crate::dashboard::widgets::motion::set_enabled(&ctx, true);
            dashboard.recorder = Some(status(true));
            let key = (dashboard.nav.view.range, dashboard.nav.view.exclude_idle);
            let report = Arc::new(report(&dashboard));
            let date = dashboard.nav.view.range.start;
            dashboard.report.finish(key, Ok(report.clone()));
            dashboard.day_report.finish((date, false), Ok(report));
            let page = [
                Page::Overview,
                Page::Library,
                Page::Settings,
                Page::Day(date),
            ][page]
                .clone();
            dashboard.nav.section(page.clone());
            // A clock that advances lets one-off animations (entrances, scroll bar fade-in)
            // finish.
            let input = |second: f64| egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1100.0, 720.0))),
                focused: false,
                time: Some(second),
                ..egui::RawInput::default()
            };
            let mut delay = std::time::Duration::ZERO;
            for second in 0..4 {
                let mut output =
                    ctx.run_ui(input(f64::from(second)), |ui| dashboard.draw_shell(ui));
                output.textures_delta.clear();
                delay = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
            }
            assert!(
                delay >= std::time::Duration::from_secs(1),
                "{page:?} keeps repainting: next frame in {delay:?}"
            );
        }
    }

    /// Long tables scroll inside their card: the page itself ends above the window edge.
    #[test]
    fn long_tables_fit_the_window_instead_of_scrolling_the_page() {
        for page in [Page::Overview, Page::Library] {
            let ctx = Context::default();
            let mut dashboard = Dashboard::for_test(&ctx);
            dashboard.recorder = Some(status(true));
            let key = (dashboard.nav.view.range, dashboard.nav.view.exclude_idle);
            let mut report = report(&dashboard);
            let template = report.apps[0].clone();
            for index in 0..30 {
                let mut app = template.clone();
                app.key = format!("steam:{index}");
                app.name = format!("Game {index}");
                report.apps.push(app);
            }
            dashboard.report.finish(key, Ok(Arc::new(report)));
            dashboard.nav.section(page.clone());
            let output = frame(&ctx, &mut dashboard, [1440.0, 1000.0]);
            let mut bottom = 0.0f32;
            fn walk(shape: &Shape, bottom: &mut f32) {
                match shape {
                    Shape::Rect(rect)
                        if rect.corner_radius.nw
                            == crate::dashboard::theme::Tokens::CARD_RADIUS =>
                    {
                        *bottom = bottom.max(rect.rect.bottom());
                    }
                    Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, bottom)),
                    _ => {}
                }
            }
            for clipped in &output.shapes {
                walk(&clipped.shape, &mut bottom);
            }
            assert!(bottom > 400.0, "{page:?} drew its cards");
            assert!(
                bottom <= 1000.0,
                "{page:?} page runs past the window: {bottom}"
            );
            assert!(has(&output, "Game 0"), "{page:?} shows the first rows");
        }
    }

    #[test]
    fn toasts_expire_after_their_lifetime() {
        let ctx = Context::default();
        let mut dashboard = Dashboard::for_test(&ctx);
        dashboard.toast = Some(crate::dashboard::Toast {
            message: "Saved".into(),
            error: false,
            undo: None,
            shown: std::time::Instant::now() - std::time::Duration::from_secs(5),
        });
        ctx.run_ui(egui::RawInput::default(), |ui| {
            dashboard.draw_toast(ui.ctx())
        })
        .textures_delta
        .clear();
        assert!(dashboard.toast.is_none(), "a plain toast is gone after 4 s");
        dashboard.toast = Some(crate::dashboard::Toast {
            message: "App updated".into(),
            error: false,
            undo: Some("Undo"),
            shown: std::time::Instant::now() - std::time::Duration::from_secs(5),
        });
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            dashboard.draw_toast(ui.ctx())
        });
        output.textures_delta.clear();
        assert!(dashboard.toast.is_some(), "an undo toast stays for 8 s");
    }

    /// Inner list thumbs use the scrollbar color and start at the top of their track, and
    /// a page whose list fits shows no page scroll bar.
    #[test]
    fn list_thumbs_are_visible_and_the_page_does_not_scroll() {
        let ctx = Context::default();
        let mut dashboard = Dashboard::for_test(&ctx);
        dashboard.recorder = Some(status(true));
        let key = (dashboard.nav.view.range, dashboard.nav.view.exclude_idle);
        let mut report = report(&dashboard);
        let template = report.apps[0].clone();
        for index in 0..30 {
            let mut app = template.clone();
            app.key = format!("steam:{index}");
            app.name = format!("Game {index}");
            report.apps.push(app);
        }
        dashboard.report.finish(key, Ok(Arc::new(report)));
        dashboard.nav.section(Page::Library);
        let colors =
            crate::dashboard::theme::Tokens::for_dark(ctx.global_style().visuals.dark_mode);
        let mut rects = Vec::new();
        for second in 0..6 {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1440.0, 1000.0))),
                time: Some(f64::from(second)),
                ..egui::RawInput::default()
            };
            let mut output = ctx.run_ui(input, |ui| dashboard.draw_shell(ui));
            output.textures_delta.clear();
            rects.clear();
            fn walk(shape: &Shape, out: &mut Vec<(Rect, egui::Color32)>) {
                match shape {
                    Shape::Rect(rect) => out.push((rect.rect, rect.fill)),
                    Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, out)),
                    _ => {}
                }
            }
            for clipped in &output.shapes {
                walk(&clipped.shape, &mut rects);
            }
        }
        let bars: Vec<_> = rects
            .iter()
            .filter(|(rect, _)| rect.width() <= 12.0 && rect.height() > 20.0)
            .collect();
        let thumb = bars
            .iter()
            .find(|(_, fill)| *fill == colors.scroll_thumb || *fill == colors.scroll_thumb_hover)
            .expect("the list thumb uses the scrollbar color");
        let track = bars
            .iter()
            .find(|(rect, fill)| {
                *fill == colors.muted && (rect.left() - thumb.0.left()).abs() < 0.5
            })
            .expect("track behind the thumb");
        assert!(
            (thumb.0.top() - track.0.top()).abs() < 1.0,
            "thumb starts at the top: {thumb:?} {track:?}"
        );
        assert!(thumb.0.height() < track.0.height(), "the list scrolls");
        assert!(
            bars.iter().all(|(rect, _)| rect.right() < 1430.0),
            "no page scroll bar at the window edge: {bars:?}"
        );
    }
}
