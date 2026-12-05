//! The day's view model: the foreground blocks within the day, its apps, the lane window and
//! its ticks, and the merging of slivers too thin to see.

use std::collections::HashMap;

use chrono::{Days, NaiveDate};
use chrono_tz::Tz;
use tempora::model::Category;
use tempora::storage::{Report, TimelineKind};

use crate::dashboard::format;
use crate::dashboard::nav::{ClockTime, DayZoom};
use crate::dashboard::theme::Tokens;

pub(super) const MINUTE: i64 = 60_000;

pub(super) const HOUR: i64 = 3_600_000;

/// Active hours snap to this many minutes when the activity spans at most `FINE_SPAN_MAX`.
pub(super) const FINE_SNAP: i64 = 5 * MINUTE;

/// Active hours snap to this many minutes for longer activity.
pub(super) const COARSE_SNAP: i64 = 15 * MINUTE;

/// The longest activity span that still snaps to `FINE_SNAP`.
pub(super) const FINE_SPAN_MAX: i64 = 2 * HOUR;

/// The shortest active hours window.
pub(super) const MIN_WINDOW: i64 = 15 * MINUTE;

/// Tick steps for the lane axis, finest first.
pub(super) const TICK_STEPS: [i64; 8] = [
    5 * MINUTE,
    10 * MINUTE,
    15 * MINUTE,
    30 * MINUTE,
    HOUR,
    2 * HOUR,
    3 * HOUR,
    6 * HOUR,
];

/// The most tick intervals a lane axis shows.
pub(super) const MAX_TICK_INTERVALS: i64 = 8;

/// The narrowest the lane zooms to.
pub(super) const MIN_ZOOM: i64 = 10 * MINUTE;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::dashboard) enum BlockKind {
    App,
    Desktop,
    Paused,
    Gap,
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::dashboard) struct BlockVm {
    pub start_ms: i64,
    pub end_ms: i64,
    pub kind: BlockKind,
    pub name: String,
    /// The app whose focus this is, for foreground focus blocks.
    pub key: Option<String>,
}

impl BlockVm {
    pub(in crate::dashboard) fn label(&self) -> &str {
        &self.name
    }
}

/// An app active this day.
pub(in crate::dashboard) struct DayApp {
    pub key: String,
    pub name: String,
    pub category: Category,
    pub focused_ms: i64,
    pub running_ms: i64,
}

pub(in crate::dashboard) struct DayVm {
    pub day: (i64, i64),
    /// The calendar day and the zone it is in, for turning clock times into instants.
    pub date: NaiveDate,
    pub zone: Tz,
    pub focused_ms: i64,
    pub unknown_ms: i64,
    pub gaps_ms: i64,
    /// The category with the most focused time, and that time.
    pub mostly: Option<(Category, i64)>,
    pub foreground: Vec<BlockVm>,
    /// Apps active this day, most focused first; apps never in front come last.
    pub apps: Vec<DayApp>,
}

impl DayVm {
    /// From the first app or desktop in front to the last.
    pub(in crate::dashboard) fn active(&self) -> Option<(i64, i64)> {
        let mut focus = self
            .foreground
            .iter()
            .filter(|block| matches!(block.kind, BlockKind::App | BlockKind::Desktop));
        let first = focus.next()?;
        let last = focus.next_back().unwrap_or(first);
        Some((first.start_ms, last.end_ms))
    }
}

pub(super) fn names(report: &Report) -> HashMap<&str, &str> {
    report
        .apps
        .iter()
        .map(|app| (app.key.as_str(), app.name.as_str()))
        .collect()
}

pub(super) fn clip(start: i64, end: i64, bounds: (i64, i64)) -> Option<(i64, i64)> {
    let (start, end) = (start.max(bounds.0), end.min(bounds.1));
    (start < end).then_some((start, end))
}

pub(in crate::dashboard) fn day_vm(report: &Report, date: NaiveDate, zone: Tz) -> DayVm {
    let day = (
        format::day_start(date, zone),
        format::day_start(date + Days::new(1), zone),
    );
    let names = names(report);
    let mut foreground = Vec::new();
    let (mut unknown_ms, mut gaps_ms) = (0, 0);
    for entry in &report.timeline {
        let Some((start, end)) = clip(entry.start_ms, entry.end_ms, day) else {
            continue;
        };
        let (kind, name, key) = match &entry.kind {
            TimelineKind::Focus(key) => {
                let name = names.get(key.as_str()).copied().unwrap_or("App");
                (BlockKind::App, name.to_owned(), Some(key.clone()))
            }
            TimelineKind::Desktop => (BlockKind::Desktop, "Desktop or excluded app".into(), None),
            // Unknown focus stays empty track; only its time is counted.
            TimelineKind::Unknown => {
                unknown_ms += end - start;
                continue;
            }
            TimelineKind::Paused => {
                gaps_ms += end - start;
                (BlockKind::Paused, "Paused".into(), None)
            }
            TimelineKind::Gap => {
                gaps_ms += end - start;
                (BlockKind::Gap, "Not recording".into(), None)
            }
            // Idle overlays focus; it is not drawn in the lane.
            TimelineKind::Idle => continue,
        };
        foreground.push(BlockVm {
            start_ms: start,
            end_ms: end,
            kind,
            name,
            key,
        });
    }
    let mut apps: Vec<DayApp> = report
        .apps
        .iter()
        .map(|app| DayApp {
            key: app.key.clone(),
            name: app.name.clone(),
            category: app.category,
            focused_ms: app.totals.focused_ms,
            running_ms: app.totals.running_ms,
        })
        .collect();
    apps.sort_by_key(|app| {
        (
            app.focused_ms == 0,
            std::cmp::Reverse(app.focused_ms),
            std::cmp::Reverse(app.running_ms),
        )
    });
    DayVm {
        day,
        date,
        zone,
        focused_ms: report
            .categories
            .iter()
            .map(|row| row.totals.focused_ms)
            .sum(),
        unknown_ms,
        gaps_ms,
        mostly: report
            .categories
            .iter()
            .filter(|row| row.totals.focused_ms > 0)
            // `max_by_key` keeps the last of equals; reversed, that is the first listed.
            .rev()
            .max_by_key(|row| row.totals.focused_ms)
            .map(|row| (row.category, row.totals.focused_ms)),
        foreground,
        apps,
    }
}

/// Foreground app blocks narrower than this, with gaps this small, merge into one run.
pub(super) const SLIVER_PX: f32 = 4.0;

/// A time away from an app that ends back in the same app reads as part of its stretch when
/// it is narrower than this at the lane's zoom (so zooming in shows it again)…
pub(super) const BRIEF_PX: f32 = 6.0;
/// …and shorter than this, so a real session in between, like seven minutes of coding
/// between two games, keeps its own boundary however far the lane is zoomed out.
pub(super) const BRIEF_MAX: i64 = 2 * MINUTE;

/// A stretch on the lane: a block, or several blocks of the same thing (one app, or apps of
/// one category) joined across what came between them: nothing, or a brief time away that
/// ended back in the same thing. Other blocks are stretches of one.
pub(super) struct Stretch<'a> {
    /// The stretch's first block: its app, kind and name.
    pub(super) first: &'a BlockVm,
    pub(super) start_ms: i64,
    pub(super) end_ms: i64,
    /// What took over during the times away, by time (most first, ties in order of first
    /// appearance), with "Desktop" for the desktop. Empty for a single block.
    pub(super) away: Vec<(String, i64)>,
    /// How many times the app was left and came back.
    pub(super) breaks: usize,
    /// The time in the stretch's own blocks, without the times away.
    pub(super) own_ms: i64,
    /// The apps of its own blocks by time, most first (ties in order of first appearance):
    /// each app's first block and its time in the stretch.
    pub(super) apps: Vec<(&'a BlockVm, i64)>,
}

impl<'a> Stretch<'a> {
    /// A block as a stretch of its own.
    pub(super) fn single(block: &'a BlockVm) -> Self {
        Self {
            first: block,
            start_ms: block.start_ms,
            end_ms: block.end_ms,
            away: Vec::new(),
            breaks: 0,
            own_ms: block.end_ms - block.start_ms,
            apps: vec![(block, block.end_ms - block.start_ms)],
        }
    }

    /// The app with the most time in the stretch.
    pub(super) fn dominant(&self) -> &'a BlockVm {
        self.apps.first().map_or(self.first, |(block, _)| *block)
    }
}

/// Joins each app block to the next app block that is `same` as it (the same app, or an app
/// of the same category) when everything between them is a brief time away: under
/// `BRIEF_PX` wide at this zoom and under `BRIEF_MAX` long, with no pause or recording gap in
/// it. Blocks that follow one another directly join the same way. Switching to something
/// else for longer keeps both boundaries. `blocks` are in time order; every block ends up in
/// exactly one stretch.
pub(super) fn bridge_brief_switches<'a>(
    blocks: &[&'a BlockVm],
    window: (i64, i64),
    lane_px: f32,
    same: impl Fn(&BlockVm, &BlockVm) -> bool,
) -> Vec<Stretch<'a>> {
    let span = (window.1 - window.0).max(1) as f32;
    let px = |ms: i64| ms as f32 / span * lane_px;
    let brief = |ms: i64| ms < BRIEF_MAX && px(ms) < BRIEF_PX;
    let mut stretches = Vec::new();
    let mut index = 0;
    while index < blocks.len() {
        let first = blocks[index];
        let mut stretch = Stretch::single(first);
        index += 1;
        if first.kind == BlockKind::App {
            // Look past what came next for the same app, while the time away stays brief.
            'extend: loop {
                let mut ahead = index;
                while ahead < blocks.len() {
                    let next = blocks[ahead];
                    if !brief(next.start_ms - stretch.end_ms)
                        || matches!(next.kind, BlockKind::Paused | BlockKind::Gap)
                    {
                        break 'extend;
                    }
                    if next.kind == BlockKind::App && same(first, next) {
                        for between in &blocks[index..ahead] {
                            let name = match between.kind {
                                BlockKind::Desktop => "Desktop",
                                _ => between.name.as_str(),
                            };
                            let ms = between.end_ms - between.start_ms;
                            match stretch.away.iter_mut().find(|(seen, _)| seen == name) {
                                Some(entry) => entry.1 += ms,
                                None => stretch.away.push((name.to_owned(), ms)),
                            }
                        }
                        let ms = next.end_ms - next.start_ms;
                        match stretch
                            .apps
                            .iter_mut()
                            .find(|(seen, _)| seen.key == next.key)
                        {
                            Some(app) => app.1 += ms,
                            None => stretch.apps.push((next, ms)),
                        }
                        // Only a time away counts as a break; meeting blocks just continue.
                        if ahead > index || next.start_ms > stretch.end_ms {
                            stretch.breaks += 1;
                        }
                        stretch.end_ms = next.end_ms;
                        stretch.own_ms += ms;
                        index = ahead + 1;
                        continue 'extend;
                    }
                    ahead += 1;
                }
                break;
            }
            stretch.away.sort_by_key(|(_, ms)| std::cmp::Reverse(*ms));
            stretch.apps.sort_by_key(|(_, ms)| std::cmp::Reverse(*ms));
        }
        stretches.push(stretch);
    }
    stretches
}

/// Apps named in a merged run's description before "+N more".
pub(super) const RUN_APPS_SHOWN: usize = 4;

/// A foreground lane item: an app's stretch (a block, or blocks joined across brief times
/// away), or a run of slivers merged into one.
pub(super) enum LaneItem<'a> {
    Block(Stretch<'a>),
    Run(SliverRun<'a>),
}

pub(super) struct SliverRun<'a> {
    pub(super) start_ms: i64,
    pub(super) end_ms: i64,
    /// The first block of the app with the most time in the run.
    pub(super) dominant: &'a BlockVm,
    /// Blocks in the run.
    pub(super) switches: usize,
    /// Apps by time in the run, most first, ties in order of first appearance.
    pub(super) apps: Vec<(String, i64)>,
}

/// Merges runs of adjacent app stretches that would each be narrower than `min_px` (and
/// whose gaps are under `min_px`) into one run. Gap, paused and desktop blocks break runs and
/// are never merged, and a lone narrow stretch stays as it is. `stretches` are in time order.
pub(super) fn merge_slivers<'a>(
    stretches: Vec<Stretch<'a>>,
    window: (i64, i64),
    lane_px: f32,
    min_px: f32,
) -> Vec<LaneItem<'a>> {
    let span = (window.1 - window.0).max(1) as f32;
    let px = |ms: i64| ms as f32 / span * lane_px;
    let is_sliver = |stretch: &Stretch| {
        matches!(stretch.first.kind, BlockKind::App)
            && px(stretch.end_ms - stretch.start_ms) < min_px
    };
    let mut items = Vec::new();
    let mut stretches = stretches.into_iter().peekable();
    while let Some(stretch) = stretches.next() {
        let mut run = vec![stretch];
        if is_sliver(&run[0]) {
            while let Some(next) = stretches.next_if(|next| {
                let last = run.last().expect("a run starts with one stretch");
                is_sliver(next) && px(next.start_ms - last.end_ms) < min_px
            }) {
                run.push(next);
            }
        }
        if run.len() >= 2 {
            items.push(LaneItem::Run(sliver_run(&run)));
        } else {
            items.extend(run.into_iter().map(LaneItem::Block));
        }
    }
    items
}

/// Totals a run's time per app. Callers pass at least two stretches.
pub(super) fn sliver_run<'a>(stretches: &[Stretch<'a>]) -> SliverRun<'a> {
    let mut apps: Vec<(&'a BlockVm, i64)> = Vec::new();
    for (block, ms) in stretches
        .iter()
        .flat_map(|stretch| stretch.apps.iter().copied())
    {
        match apps.iter_mut().find(|(first, _)| first.key == block.key) {
            Some(app) => app.1 += ms,
            None => apps.push((block, ms)),
        }
    }
    // Strictly greater, so a tie keeps the app that appeared first.
    let mut dominant = apps[0];
    for app in &apps[1..] {
        if app.1 > dominant.1 {
            dominant = *app;
        }
    }
    let mut by_time = apps.clone();
    by_time.sort_by_key(|(_, ms)| std::cmp::Reverse(*ms));
    SliverRun {
        start_ms: stretches[0].start_ms,
        end_ms: stretches[stretches.len() - 1].end_ms,
        dominant: dominant.0,
        switches: stretches.len(),
        apps: by_time
            .into_iter()
            .map(|(first, ms)| (first.name.clone(), ms))
            .collect(),
    }
}

/// Each app's Timeline color on the day. An app with a color picked in Edit app keeps it.
/// The rest take their icons' colors by the same-day rule (`icon_color::day_colors`): most
/// focused first, ties by name, each kept apart from the colors already given, picked ones
/// included. Apps the rule leaves grey, and apps never in front, have none: the Timeline
/// shows them in grey as "Other".
pub(in crate::dashboard) fn day_palette(
    apps: &[DayApp],
    picked: impl Fn(&str) -> Option<eframe::egui::Color32>,
    tone: impl Fn(&str) -> Option<crate::dashboard::icon_color::Tone>,
) -> HashMap<String, eframe::egui::Color32> {
    use crate::dashboard::icon_color::{self, DayShade};
    let mut palette = HashMap::new();
    let mut automatic: Vec<&DayApp> = Vec::new();
    for app in apps.iter().filter(|app| app.focused_ms > 0) {
        match picked(&app.key) {
            Some(color) => {
                palette.insert(app.key.clone(), color);
            }
            None => automatic.push(app),
        }
    }
    automatic.sort_by(|a, b| {
        b.focused_ms
            .cmp(&a.focused_ms)
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.key.cmp(&b.key))
    });
    let taken: Vec<eframe::egui::Color32> = palette.values().copied().collect();
    let tones: Vec<_> = automatic.iter().map(|app| tone(&app.key)).collect();
    let colors = icon_color::day_colors(&tones, &taken, &Tokens::APP_PALETTE, Tokens::APP_OTHER);
    for (app, (color, shade)) in automatic.into_iter().zip(colors) {
        if shade != DayShade::Other {
            palette.insert(app.key.clone(), color);
        }
    }
    palette
}

/// The day's focused time by category, most first (ties in the order the apps are listed).
pub(in crate::dashboard) fn category_totals(apps: &[DayApp]) -> Vec<(Category, i64)> {
    let mut totals: Vec<(Category, i64)> = Vec::new();
    for app in apps.iter().filter(|app| app.focused_ms > 0) {
        match totals
            .iter_mut()
            .find(|(category, _)| *category == app.category)
        {
            Some(total) => total.1 += app.focused_ms,
            None => totals.push((app.category, app.focused_ms)),
        }
    }
    totals.sort_by_key(|(_, ms)| std::cmp::Reverse(*ms));
    totals
}

/// The lane window. Active hours fits the recorded activity: floored and ceiled to 5 minutes
/// when the activity spans two hours or less, else to 15 minutes. It is at least 15 minutes
/// wide, extending the end and then moving the start back, and stays inside the day.
pub(super) fn window(vm: &DayVm, zoom: DayZoom) -> (i64, i64) {
    match zoom {
        DayZoom::FullDay => vm.day,
        DayZoom::Custom { from, to, length } => {
            let start = format::clock_instant(vm.date, from.ms, from.repeat, vm.zone);
            let end = format::clock_instant(vm.date, to.ms, to.repeat, vm.zone);
            fit(
                start,
                if end > start { end - start } else { length },
                vm.day,
            )
        }
        DayZoom::Evening => (
            format::clock_instant(vm.date, 17 * HOUR, false, vm.zone).min(vm.day.1),
            vm.day.1,
        ),
        DayZoom::Active => {
            let (first, last) = vm
                .foreground
                .iter()
                .fold((i64::MAX, i64::MIN), |(first, last), block| {
                    (first.min(block.start_ms), last.max(block.end_ms))
                });
            if first > last {
                return vm.day;
            }
            let snap = if last - first <= FINE_SPAN_MAX {
                FINE_SNAP
            } else {
                COARSE_SNAP
            };
            let floor = |ms: i64| vm.day.0 + (ms - vm.day.0).div_euclid(snap) * snap;
            let ceil = |ms: i64| vm.day.0 + (ms - vm.day.0 + snap - 1).div_euclid(snap) * snap;
            let mut start = floor(first).max(vm.day.0);
            let mut end = ceil(last).min(vm.day.1);
            if end - start < MIN_WINDOW {
                end = (start + MIN_WINDOW).min(vm.day.1);
                start = (end - MIN_WINDOW).max(vm.day.0);
            }
            (start, end)
        }
    }
}

/// A window `span` long starting near `start`, at least `MIN_ZOOM` and at most the day, moved
/// inside the day if it would stick out.
pub(super) fn fit(start: i64, span: i64, day: (i64, i64)) -> (i64, i64) {
    let length = (day.1 - day.0).max(1);
    let span = span.clamp(MIN_ZOOM.min(length), length);
    let start = start.clamp(day.0, day.1 - span);
    (start, start + span)
}

/// The lane window that frames a session: its span with a tenth of it either side, centered
/// and widened to the narrowest zoom when shorter, and kept inside the day.
pub(super) fn session_window(span: (i64, i64), day: (i64, i64)) -> (i64, i64) {
    let length = (span.1 - span.0).max(0);
    let framed = (length + length / 5).max(MIN_ZOOM);
    fit(span.0 - (framed - length) / 2, framed, day)
}

/// `window` zoomed by `factor` (above 1 zooms in) so that `pivot` stays at lane position `at`.
pub(super) fn zoom_window(
    window: (i64, i64),
    day: (i64, i64),
    pivot: i64,
    at: f32,
    factor: f32,
) -> (i64, i64) {
    let span = ((window.1 - window.0) as f64 / f64::from(factor.max(0.01))).round() as i64;
    let span = span.clamp(MIN_ZOOM.min(day.1 - day.0), day.1 - day.0);
    fit(
        pivot - (span as f64 * f64::from(at)).round() as i64,
        span,
        day,
    )
}

/// `window` moved later by `by` milliseconds, or earlier when negative, staying inside the day.
pub(super) fn pan_window(window: (i64, i64), day: (i64, i64), by: i64) -> (i64, i64) {
    fit(window.0 + by, window.1 - window.0, day)
}

/// The zoom that shows `window`, a custom span in clock times. `preset` is the preset the
/// lane would reset to; zooming out to the whole day from 24 hours is just that preset again,
/// but from any other preset it stays a custom span, so a reset still goes back to it.
pub(super) fn zoom_for(window: (i64, i64), vm: &DayVm, preset: DayZoom) -> DayZoom {
    if window == vm.day && preset == DayZoom::FullDay {
        DayZoom::FullDay
    } else {
        DayZoom::Custom {
            from: clock(window.0, vm),
            to: clock(window.1, vm),
            length: window.1 - window.0,
        }
    }
}

/// What the clock reads at `instant` during the day, with the day's end as 24:00, and
/// whether it is the second time it reads that on a day the clocks fall back.
fn clock(instant: i64, vm: &DayVm) -> ClockTime {
    if instant >= vm.day.1 {
        return ClockTime::at(24 * HOUR);
    }
    if instant <= vm.day.0 {
        return ClockTime::at(0);
    }
    let ms = format::clock_ms(instant, vm.zone);
    let instants = format::clock_instants(vm.date, ms, vm.zone);
    ClockTime {
        ms,
        repeat: instants.len() == 2 && instants[1] == instant,
    }
}

/// Tick times and labels across the window: the finest step from 5 minutes to 6 hours that
/// gives at most eight intervals. Ticks fall on whole clock times, labelled `HH:MM` under an
/// hour's step and `HH` otherwise. On a daylight saving day a skipped time gets no tick and a
/// repeated one gets a tick for each occurrence, so labels agree with the pointer's readout.
///
/// Folded gaps (`folds`) don't count toward the span the step is chosen for, and get no ticks
/// inside them.
pub(super) fn tick_times(
    window: (i64, i64),
    vm: &DayVm,
    folds: &[(i64, i64)],
) -> Vec<(i64, String)> {
    let folded: i64 = folds.iter().map(|(start, end)| end - start).sum();
    let span = (window.1 - window.0 - folded).max(1);
    let inside_fold = |at: &i64| folds.iter().any(|(start, end)| start < at && at < end);
    let step = TICK_STEPS
        .into_iter()
        .find(|&step| (span + step - 1) / step <= MAX_TICK_INTERVALS)
        .unwrap_or(6 * HOUR);
    let mut ticks: Vec<(i64, String)> = (0..=24 * HOUR / step)
        .map(|index| index * step)
        .flat_map(|reading| {
            let minutes = reading / MINUTE;
            let label = if step < HOUR {
                format!("{:02}:{:02}", minutes / 60, minutes % 60)
            } else {
                format!("{:02}", minutes / 60)
            };
            format::clock_instants(vm.date, reading, vm.zone)
                .into_iter()
                .filter(|at| (window.0..=window.1).contains(at) && !inside_fold(at))
                .map(move |at| (at, label.clone()))
        })
        .collect();
    ticks.sort_by_key(|(at, _)| *at);
    ticks.dedup_by_key(|(at, _)| *at);
    ticks
}

/// Tick labels across the window, at their positions in it.
#[cfg(test)]
pub(super) fn ticks(window: (i64, i64), vm: &DayVm) -> Vec<(f32, String)> {
    tick_times(window, vm, &[])
        .into_iter()
        .map(|(at, label)| (position(at, window), label))
        .collect()
}

/// A recording gap or pause at least this long folds down in the Active hours lane.
pub(super) const FOLD_MIN: i64 = 2 * HOUR;
/// The width a folded gap keeps on the lane, in points.
pub(super) const FOLD_PX: f32 = 72.0;
/// Folds never take more than this share of the lane together; past it, nothing folds.
const FOLD_SHARE_MAX: f32 = 0.4;

/// The lane's time axis over a window: linear, except that long recording gaps can fold down
/// to a fixed width, so a short session after midnight doesn't squeeze the evening into a
/// corner. Positions run from 0 at the window's start to 1 at its end.
pub(super) struct Axis {
    window: (i64, i64),
    /// Folded stretches, in time order, inside the window.
    folds: Vec<(i64, i64)>,
    /// The lane share each fold keeps.
    fold_share: f32,
}

impl Axis {
    pub(super) fn linear(window: (i64, i64)) -> Self {
        Self {
            window,
            folds: Vec::new(),
            fold_share: 0.0,
        }
    }

    /// An axis that folds every recording gap or pause of `FOLD_MIN` or longer in `blocks`
    /// (clipped to `window`) down to `FOLD_PX` of a `lane_px` wide lane.
    pub(super) fn folding(window: (i64, i64), blocks: &[BlockVm], lane_px: f32) -> Self {
        let mut folds: Vec<(i64, i64)> = blocks
            .iter()
            .filter(|block| matches!(block.kind, BlockKind::Gap | BlockKind::Paused))
            .filter_map(|block| clip(block.start_ms, block.end_ms, window))
            .filter(|(start, end)| end - start >= FOLD_MIN)
            .collect();
        folds.sort_unstable();
        let fold_share = (FOLD_PX / lane_px.max(1.0)).min(1.0);
        let folded: i64 = folds.iter().map(|(start, end)| end - start).sum();
        if folds.is_empty()
            || fold_share * folds.len() as f32 > FOLD_SHARE_MAX
            || folded >= window.1 - window.0
        {
            return Self::linear(window);
        }
        Self {
            window,
            folds,
            fold_share,
        }
    }

    pub(super) fn folds(&self) -> &[(i64, i64)] {
        &self.folds
    }

    /// Whether the stretch from `start` to `end` is (one of) the folded gaps.
    pub(super) fn is_folded(&self, start: i64, end: i64) -> bool {
        self.folds
            .iter()
            .any(|(from, to)| start <= *from && end >= *to)
    }

    /// The window's time outside the folds.
    fn open_ms(&self) -> i64 {
        let folded: i64 = self.folds.iter().map(|(start, end)| end - start).sum();
        (self.window.1 - self.window.0 - folded).max(1)
    }

    /// The lane share outside the folds.
    fn open_share(&self) -> f32 {
        1.0 - self.fold_share * self.folds.len() as f32
    }

    /// A window and lane width with the unfolded part's scale, for measuring how wide a span
    /// of open time is drawn: `px = ms / span(window) * lane_px`.
    pub(super) fn scale(&self, lane_px: f32) -> ((i64, i64), f32) {
        ((0, self.open_ms()), lane_px * self.open_share())
    }

    /// Where `ms` falls on the lane.
    pub(super) fn at(&self, ms: i64) -> f32 {
        let per_ms = self.open_share() / self.open_ms() as f32;
        let (mut at, mut from) = (0.0, self.window.0);
        for &(start, end) in &self.folds {
            if ms <= start {
                break;
            }
            at += (start - from) as f32 * per_ms;
            if ms < end {
                return at + (ms - start) as f32 / (end - start) as f32 * self.fold_share;
            }
            at += self.fold_share;
            from = end;
        }
        at + (ms - from) as f32 * per_ms
    }

    /// The time at lane position `at`: the inverse of `at`.
    pub(super) fn ms_at(&self, at: f32) -> i64 {
        let per_ms = self.open_share() / self.open_ms() as f32;
        let (mut edge, mut from) = (0.0_f32, self.window.0);
        for &(start, end) in &self.folds {
            let fold_at = edge + (start - from) as f32 * per_ms;
            if at <= fold_at {
                break;
            }
            if at < fold_at + self.fold_share {
                let into = (at - fold_at) / self.fold_share;
                return start + ((end - start) as f64 * f64::from(into)).round() as i64;
            }
            edge = fold_at + self.fold_share;
            from = end;
        }
        from + (f64::from(at - edge) / f64::from(per_ms)).round() as i64
    }
}

/// Where `ms` falls in `window`, 0 at its start and 1 at its end.
#[cfg(test)]
pub(super) fn position(ms: i64, window: (i64, i64)) -> f32 {
    ((ms - window.0) as f64 / (window.1 - window.0).max(1) as f64) as f32
}
