//! Library: searchable catalog with filters, a sortable table, row actions, and actions on the
//! ticked apps (group, stop tracking, delete history).

use std::cmp::Reverse;

use chrono::{Days, NaiveDate};
use chrono_tz::Tz;
use eframe::egui::{self, Align, Key, Layout, Rect, RichText, Ui};
use egui_phosphor::regular as icons;
use tempora::{
    model::{AppIdentity, Category},
    storage::Report,
};

use super::Popup;
use crate::dashboard::nav::{LibraryFilter, LibrarySort, Page, View};
use crate::dashboard::theme::Tokens;
use crate::dashboard::widgets::{self, Button, ButtonKind, Column, RowStyle, Width};
use crate::dashboard::{Dashboard, Extras, format};

pub(in crate::dashboard) struct LibraryRow {
    pub key: String,
    pub name: String,
    /// The full source, for the name's tooltip.
    pub source: String,
    /// Tells this row apart from others with the same name. `None` when the name is unique.
    pub subtitle: Option<String>,
    pub category: Category,
    /// `None` for catalog entries without activity in the range.
    pub focused_ms: Option<i64>,
    pub running_ms: Option<i64>,
    pub last_seen_ms: Option<i64>,
    /// Seven days of focused time ending at the range's last elapsed day.
    pub week: Option<[i64; 7]>,
}

pub(in crate::dashboard) struct LibraryVm {
    pub rows: Vec<LibraryRow>,
    pub range_has_apps: bool,
}

fn sort_key(row: &LibraryRow, sort: LibrarySort) -> (Reverse<i64>, String) {
    let value = match sort {
        LibrarySort::Focused => row.focused_ms.unwrap_or(-1),
        LibrarySort::Running => row.running_ms.unwrap_or(-1),
        LibrarySort::LastSeen => row.last_seen_ms.unwrap_or(i64::MIN),
        LibrarySort::Name => 0,
    };
    (Reverse(value), row.name.to_lowercase())
}

pub(in crate::dashboard) fn library_vm(
    report: &Report,
    catalog: &[AppIdentity],
    view: &View,
    extras: Option<&Extras>,
) -> LibraryVm {
    let query = view.search.trim().to_lowercase();
    let passes = |category: Category, name: &str, key: &str| {
        let tab = match view.library {
            LibraryFilter::All => true,
            LibraryFilter::Games => category == Category::Games,
            LibraryFilter::Apps => category != Category::Games,
        };
        tab && view.category.is_none_or(|only| only == category)
            && (query.is_empty()
                || name.to_lowercase().contains(&query)
                || key.to_lowercase().contains(&query))
    };
    let mut rows: Vec<LibraryRow> = report
        .apps
        .iter()
        .filter(|app| passes(app.category, &app.name, &app.key))
        .map(|app| LibraryRow {
            key: app.key.clone(),
            name: app.name.clone(),
            source: format::source(&app.key).full(),
            subtitle: None,
            category: app.category,
            focused_ms: Some(app.totals.focused_ms),
            running_ms: Some(app.totals.running_ms),
            last_seen_ms: Some(app.last_seen_ms),
            week: extras.and_then(|extras| extras.week.get(&app.key).copied()),
        })
        .collect();
    // Inactive catalog entries stay findable by search.
    if !query.is_empty() {
        rows.extend(
            catalog
                .iter()
                .filter(|app| !report.apps.iter().any(|active| active.key == app.key))
                .filter(|app| passes(app.category, &app.name, &app.key))
                .map(|app| LibraryRow {
                    key: app.key.clone(),
                    name: app.name.clone(),
                    source: format::source(&app.key).full(),
                    subtitle: None,
                    category: app.category,
                    focused_ms: None,
                    running_ms: None,
                    last_seen_ms: extras.and_then(|extras| extras.last_seen.get(&app.key).copied()),
                    week: None,
                }),
        );
    }
    let names: Vec<(&str, &str)> = rows
        .iter()
        .map(|row| (row.key.as_str(), row.name.as_str()))
        .collect();
    let lines = format::disambiguation(&names);
    for row in &mut rows {
        row.subtitle = lines.get(&row.key).cloned();
    }
    rows.sort_by_key(|row| sort_key(row, view.sort));
    LibraryVm {
        rows,
        range_has_apps: !report.apps.is_empty(),
    }
}

/// "Today 14:22", "Yesterday 09:10" or "Nov 12".
pub(in crate::dashboard) fn last_seen(ms: i64, zone: Tz, today: NaiveDate) -> String {
    match format::local_date(ms, zone) {
        Some(date) if date == today => format!("Today {}", format::local(ms, zone, "%H:%M")),
        Some(date) if Some(date) == today.checked_sub_days(Days::new(1)) => {
            format!("Yesterday {}", format::local(ms, zone, "%H:%M"))
        }
        Some(date) => date.format("%b %-d").to_string(),
        None => String::new(),
    }
}

const ROW_HEIGHT: f32 = 50.0;
/// The card's bottom padding, the caption under the table and the gap above it.
/// Room under the table for its footer: the caption, or the selection's actions.
const FOOTER: f32 = Tokens::SMALL_HEIGHT;
const LIBRARY_CAPTION: f32 = FOOTER + Tokens::GRID_GAP + widgets::PLAIN_TABLE_BOTTOM;

enum RowAction {
    Open(String),
    Menu(String, Rect),
    Edit(String),
    /// Tick or untick the app in the selection.
    Toggle(String),
    /// Tick every listed app, or untick them all when they are all ticked.
    ToggleAll(Vec<String>),
}

impl Dashboard {
    pub(super) fn library(&mut self, ui: &mut Ui) {
        self.library_toolbar(ui);
        self.report_status(ui);
        let Some(report) = self.current_report() else {
            return;
        };
        Self::dim_while_stale(ui, "library", self.report_is_stale());
        let extras = self.extras();
        let vm = library_vm(&report, &self.apps, &self.nav.view, extras.as_deref());
        if !vm.range_has_apps && self.nav.view.search.trim().is_empty() {
            // One click to the data, however far the range was stepped away from it.
            let latest = self.latest_activity_range();
            let actions: Vec<Button> = latest
                .iter()
                .map(|_| Button::new("Go to latest activity", ButtonKind::Secondary))
                .collect();
            if widgets::empty_state(
                ui,
                "No apps recorded in this range",
                "Pick another range, or search to find apps recorded at other times.",
                &actions,
            )
            .is_some()
                && let Some((period, range)) = latest
            {
                self.nav.set_range(period, range);
            }
            return;
        }
        let action = widgets::table_card(ui, false, |ui| self.library_table(ui, &vm)).inner;
        self.library_footer(ui, &report);
        match action {
            Some(RowAction::Toggle(key)) => {
                match self.selection.iter().position(|picked| *picked == key) {
                    Some(at) => {
                        self.selection.remove(at);
                    }
                    None => self.selection.push(key),
                }
            }
            Some(RowAction::ToggleAll(keys)) => {
                if keys.iter().all(|key| self.selection.contains(key)) {
                    self.selection.retain(|key| !keys.contains(key));
                } else {
                    for key in keys {
                        if !self.selection.contains(&key) {
                            self.selection.push(key);
                        }
                    }
                }
            }
            Some(RowAction::Open(key)) => self.nav.drill(Page::App(key)),
            Some(RowAction::Menu(key, anchor)) => self.toggle_app_menu(key, anchor),
            Some(RowAction::Edit(key)) if self.recorder_online() => self.open_edit(&key),
            Some(RowAction::Edit(_)) | None => {}
        }
    }

    fn library_toolbar(&mut self, ui: &mut Ui) {
        let colors = Tokens::get(ui);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let width = (ui.available_width() * 0.32).clamp(260.0, 360.0);
            widgets::search_field(
                ui,
                egui::Id::new("library-search"),
                &mut self.nav.view.search,
                "Search by name, executable or path",
                width,
            );
            let mut filter = self.nav.view.library;
            let options = [
                (LibraryFilter::All, "All"),
                (LibraryFilter::Games, "Games"),
                (LibraryFilter::Apps, "Apps"),
            ];
            if widgets::segmented(ui, &mut filter, &options) {
                self.nav.view.library = filter;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = Tokens::CONTROL_GAP;
                let label = self
                    .nav
                    .view
                    .category
                    .map_or("All categories", Category::label);
                let button = ui.add(
                    Button::new(label, ButtonKind::Secondary)
                        .with_icon(icons::FUNNEL_SIMPLE)
                        .trailing(icons::CARET_DOWN),
                );
                if button.clicked() {
                    self.popup = match self.popup {
                        Some(Popup::Categories) => None,
                        _ => Some(Popup::Categories),
                    };
                }
                if matches!(self.popup, Some(Popup::Categories)) {
                    let selected = self.nav.view.category;
                    let output = widgets::anchored_menu(
                        ui.ctx(),
                        egui::Id::new("library-categories"),
                        button.rect,
                        Align::Max,
                        |ui| {
                            // Items fill the menu's width; without one they would fill the
                            // window's.
                            ui.set_width(220.0);
                            let mut picked = None;
                            if widgets::list_item(ui, "All categories", None, selected.is_none())
                                .clicked()
                            {
                                picked = Some(None);
                            }
                            for category in Category::ALL {
                                let item = widgets::swatch_item(
                                    ui,
                                    category.label(),
                                    colors.category(category),
                                    selected == Some(category),
                                );
                                if item.clicked() {
                                    picked = Some(Some(category));
                                }
                            }
                            picked
                        },
                    );
                    if let Some(category) = output.inner {
                        self.nav.view.category = category;
                        self.popup = None;
                    } else if output.dismissed {
                        self.popup = None;
                    }
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        self.range_control(ui);
                    });
                });
            });
        });
    }

    fn library_table(&mut self, ui: &mut Ui, vm: &LibraryVm) -> Option<RowAction> {
        let colors = Tokens::get(ui);
        let width = ui.available_width();
        ui.set_min_width(width);
        ui.spacing_mut().item_spacing.y = 0.0;
        let specs = [
            Column::new("", Width::Fixed(20.0), Align::Min),
            Column::new("App", Width::Flex(2.6, 260.0), Align::Min),
            Column::new("Category", Width::Fixed(140.0), Align::Min),
            Column::new("Focused", Width::Fixed(96.0), Align::Max),
            Column::new("Running", Width::Fixed(96.0), Align::Max),
            Column::new("Last seen", Width::Fixed(132.0), Align::Min),
            Column::new("This week", Width::Fixed(64.0), Align::Min),
            Column::new("Actions", Width::Fixed(36.0), Align::Max),
        ];
        let columns = widgets::scrolled_columns(ui, width, &specs);
        let sorts = [
            None,
            Some(LibrarySort::Name),
            None,
            Some(LibrarySort::Focused),
            Some(LibrarySort::Running),
            Some(LibrarySort::LastSeen),
            None,
            None,
        ];
        let active = sorts
            .iter()
            .position(|sort| *sort == Some(self.nav.view.sort))
            .unwrap_or(3);
        let header_top = ui.cursor().min;
        let clicked = widgets::sortable_header(
            ui,
            &columns,
            &[
                "",
                "App",
                "Category",
                "Focused",
                "Running",
                "Last seen",
                "This week",
                "",
            ],
            &sorts.map(|sort| sort.is_some()),
            active,
            self.nav.view.sort != LibrarySort::Name,
        );
        if let Some(sort) = clicked.and_then(|index| sorts[index]) {
            self.nav.view.sort = sort;
        }
        // The header's box ticks or unticks every listed app.
        let keys: Vec<String> = vm.rows.iter().map(|row| row.key.clone()).collect();
        let ticked = keys
            .iter()
            .filter(|key| self.selection.contains(key))
            .count();
        let (x, width) = columns.spans[0];
        let cell = Rect::from_min_size(header_top + egui::vec2(x, 0.0), egui::vec2(width, 34.0));
        let mut toggle_all = None;
        if !keys.is_empty()
            && tick_box(
                ui,
                cell,
                ui.id().with("library-tick-all"),
                if ticked == keys.len() {
                    Tick::All
                } else if ticked > 0 {
                    Tick::Some
                } else {
                    Tick::None
                },
                "Select all listed apps",
            )
            .clicked()
        {
            toggle_all = Some(RowAction::ToggleAll(keys));
        }
        if vm.rows.is_empty() {
            ui.add_space(40.0);
            ui.vertical_centered(|ui| {
                ui.label(widgets::text(
                    format!("No apps match “{}”.", self.nav.view.search.trim()),
                    Tokens::BODY,
                    colors.fg_subtle,
                ));
            });
            ui.add_space(40.0);
            return None;
        }
        let today = self.today();
        let mut action = toggle_all;
        super::fitted_list(
            self.viewport_bottom,
            ui,
            "library-rows",
            LIBRARY_CAPTION,
            |ui| {
                for row in &vm.rows {
                    if let Some(next) = self.library_row(ui, &columns, row, today) {
                        action = Some(next);
                    }
                }
            },
        );
        action
    }

    fn library_row(
        &self,
        ui: &mut Ui,
        columns: &widgets::Columns,
        row: &LibraryRow,
        today: NaiveDate,
    ) -> Option<RowAction> {
        let online = self.recorder_online();
        let colors = Tokens::get(ui);
        let last_seen = row.last_seen_ms.map(|ms| last_seen(ms, self.zone, today));
        let label = format!(
            "{}, {}, {}{}. Open details.",
            row.name,
            row.category.label(),
            match (row.focused_ms, row.running_ms) {
                (Some(focused), Some(running)) => format!(
                    "{} focused, {} running",
                    format::duration(focused),
                    format::duration(running)
                ),
                _ => "no activity in this range".into(),
            },
            last_seen
                .as_ref()
                .map(|seen| format!(", last seen {seen}"))
                .unwrap_or_default(),
        );
        let mut menu = None;
        let mut toggled = false;
        let ticked = self.selection.contains(&row.key);
        let response = widgets::table_row(
            ui,
            ui.id().with(("library-row", &row.key)),
            columns,
            RowStyle {
                height: ROW_HEIGHT,
                selected: ticked,
                ..RowStyle::default()
            },
            &label,
            |cells| {
                cells.cell(0, |ui| {
                    let cell = ui.max_rect();
                    toggled = tick_box(
                        ui,
                        cell,
                        // Keyed by the app: every cell shares its list's id, so a bare "tick"
                        // would be the same widget in every row.
                        egui::Id::new(("library-tick", &row.key)),
                        if ticked { Tick::All } else { Tick::None },
                        &format!("Select {}", row.name),
                    )
                    .clicked();
                });
                cells.cell(1, |ui| {
                    widgets::app_cell_with(
                        ui,
                        Some(&row.key),
                        &row.name,
                        row.subtitle.as_deref(),
                        row.category,
                        32.0,
                        |_| {},
                    )
                    .on_hover_text(row.source.as_str());
                });
                cells.cell(2, |ui| widgets::category_label(ui, row.category));
                let dash = "—".to_owned();
                cells.number(
                    3,
                    &row.focused_ms.map_or(dash.clone(), format::duration),
                    colors.fg,
                );
                cells.number(
                    4,
                    &row.running_ms.map_or(dash, format::duration),
                    colors.fg_muted,
                );
                if let Some(seen) = &last_seen {
                    cells.cell(5, |ui| {
                        widgets::truncated(
                            ui,
                            RichText::new(seen)
                                .font(Tokens::mono(Tokens::SECONDARY))
                                .color(colors.fg_muted),
                        );
                    });
                }
                if let Some(week) = row.week {
                    cells.cell(6, |ui| {
                        let max = week.iter().copied().max().unwrap_or(0).max(1);
                        let scaled = week.map(|ms| (ms * 255 / max) as u8);
                        widgets::sparkline(ui, row.category, scaled);
                    });
                }
                let actions_label = format!("Actions for {}", row.name);
                cells.cell(7, |ui| {
                    let button = Button {
                        min_width: 32.0,
                        ..Button::new(&actions_label, ButtonKind::GhostIcon)
                            .small()
                            .with_icon(icons::DOTS_THREE)
                    };
                    let response = ui.add(button);
                    if response.clicked() {
                        menu = Some(response.rect);
                    }
                });
            },
        );
        if toggled {
            return Some(RowAction::Toggle(row.key.clone()));
        }
        if let Some(anchor) = menu {
            return Some(RowAction::Menu(row.key.clone(), anchor));
        }
        // A right-click opens the same menu as the row's ⋯ button, at the pointer.
        if response.secondary_clicked()
            && let Some(pos) = response.interact_pointer_pos()
        {
            return Some(RowAction::Menu(row.key.clone(), super::pointer_anchor(pos)));
        }
        if online && response.has_focus() && ui.input(|input| input.key_pressed(Key::F2)) {
            return Some(RowAction::Edit(row.key.clone()));
        }
        response.clicked().then(|| RowAction::Open(row.key.clone()))
    }

    /// Under the table: its caption, or while apps are ticked, how many and what to do with
    /// them. Grouping keeps the name and category of the most used app, so it needs no dialog;
    /// one Undo takes it back.
    fn library_footer(&mut self, ui: &mut Ui, report: &Report) {
        let colors = Tokens::get(ui);
        let width = ui.available_width();
        let selection = self.selection.clone();
        if selection.is_empty() {
            ui.allocate_ui_with_layout(
                egui::vec2(width, FOOTER),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.label(widgets::text(
                        "Running time unions every process of an app, so it can exceed focused time. Launchers and updaters never extend a game's session.",
                        Tokens::CAPTION,
                        colors.fg_subtle,
                    ));
                },
            );
            return;
        }
        let summary = |key: &str| report.apps.iter().find(|app| app.key == key);
        let name = |key: &str| {
            summary(key)
                .map(|app| app.name.clone())
                .or_else(|| {
                    self.apps
                        .iter()
                        .find(|app| app.key == key)
                        .map(|app| app.name.clone())
                })
                .unwrap_or_else(|| key.to_owned())
        };
        // The first of the most used, so the pick is stable.
        let target = selection
            .iter()
            .enumerate()
            .max_by_key(|(at, key)| {
                (
                    summary(key).map_or(0, |app| app.totals.focused_ms),
                    std::cmp::Reverse(*at),
                )
            })
            .map(|(_, key)| key.clone())
            .unwrap_or_default();
        let target_name = name(&target);
        let blocked = if selection.len() < 2 {
            Some("Select at least two apps to group them")
        } else if !self.recorder_online() {
            Some("The recorder isn't running")
        } else if self.pending {
            Some("Wait for the current change to finish")
        } else {
            None
        };
        let mut group = false;
        let mut stop = false;
        let mut delete = false;
        let mut clear = false;
        let offline = if !self.recorder_online() {
            Some("The recorder isn't running")
        } else if self.pending {
            Some("Wait for the current change to finish")
        } else {
            None
        };
        ui.allocate_ui_with_layout(
            egui::vec2(width, FOOTER),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = Tokens::CONTROL_GAP;
                ui.label(widgets::text(
                    format!("{} selected", selection.len()),
                    Tokens::SECONDARY,
                    colors.fg,
                ));
                ui.add_space(4.0);
                let label = if selection.len() < 2 {
                    "Group".to_owned()
                } else {
                    // A long name is cut, so the row of actions stays on one line.
                    let short: String = if target_name.chars().count() > 24 {
                        target_name.chars().take(23).chain(['…']).collect()
                    } else {
                        target_name.clone()
                    };
                    format!("Group as {short}")
                };
                let button = ui
                    .add_enabled(
                        blocked.is_none(),
                        Button::new(&label, ButtonKind::Secondary)
                            .small()
                            .with_icon(icons::STACK),
                    )
                    .on_hover_text(
                        "Count them as one app in every report, named after the most used. Rename it with Edit app.",
                    );
                let button = match blocked {
                    Some(reason) => button.on_disabled_hover_text(reason),
                    None => button,
                };
                group = button.clicked();
                // As in the app menu, for every ticked app.
                let enabled = offline.is_none();
                let stop_button = ui
                    .add_enabled(
                        enabled,
                        Button::new("Stop tracking", ButtonKind::Secondary)
                            .small()
                            .with_icon(icons::PROHIBIT),
                    )
                    .on_hover_text("Stops recording them; keeps the existing history");
                stop = stop_button.clicked();
                let delete_button = ui.add_enabled(
                    enabled,
                    Button::new("Delete history…", ButtonKind::Danger)
                        .small()
                        .with_icon(icons::TRASH),
                );
                delete = delete_button.clicked();
                if let Some(reason) = offline {
                    stop_button.on_disabled_hover_text(reason);
                    delete_button.on_disabled_hover_text(reason);
                }
                clear = ui
                    .add(Button::new("Clear selection", ButtonKind::Ghost).small())
                    .clicked();
            },
        );
        if clear {
            self.selection.clear();
        } else if stop && offline.is_none() {
            for key in &selection {
                self.stop_tracking(key);
            }
            self.selection.clear();
        } else if delete && offline.is_none() {
            let apps = selection
                .iter()
                .map(|key| (key.clone(), name(key)))
                .collect();
            // The ticks stay until the deletion is confirmed, so Cancel keeps them.
            self.delete_selected(apps);
        } else if group && blocked.is_none() {
            let count = selection.len();
            let commands = selection
                .into_iter()
                .filter(|key| *key != target)
                .map(|source| tempora::model::ControlRequest::GroupApps {
                    source,
                    target: target.clone(),
                })
                .collect();
            self.run_batch(commands, format!("Grouped {count} apps as {target_name}"));
            self.selection.clear();
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Tick {
    None,
    Some,
    All,
}

/// A 16 px tick box centred in `cell`, answering to a click anywhere in the cell. Some draws
/// a dash, for a header whose rows are partly ticked.
fn tick_box(ui: &mut Ui, cell: Rect, id: egui::Id, tick: Tick, label: &str) -> egui::Response {
    let colors = Tokens::get(ui);
    let response = ui.interact(cell, id, egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::Checkbox,
            ui.is_enabled(),
            tick == Tick::All,
            label,
        )
    });
    let rect = Rect::from_center_size(cell.center(), egui::vec2(16.0, 16.0));
    widgets::check_mark(ui, response.id, rect, tick != Tick::None, false);
    if tick == Tick::Some {
        // Cover the tick with a dash.
        ui.painter().rect_filled(rect, 4, colors.primary);
        ui.painter().hline(
            (rect.left() + 4.0)..=(rect.right() - 4.0),
            rect.center().y,
            egui::Stroke::new(2.0, colors.primary_fg),
        );
    }
    if response.has_focus() {
        widgets::paint_focus_ring(ui, rect, 4);
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dashboard::nav::Nav;
    use chrono::Weekday;
    use tempora::storage::{AppSummary, Totals};

    const HOUR: i64 = 3_600_000;

    fn app(key: &str, category: Category, focused: i64, running: i64) -> AppSummary {
        AppSummary {
            key: key.into(),
            name: key.trim_start_matches("exe:").into(),
            category,
            totals: Totals {
                focused_ms: focused,
                running_ms: running,
                ..Totals::default()
            },
            last_seen_ms: focused,
            days: Vec::new(),
            sessions: Vec::new(),
        }
    }

    fn report() -> Report {
        Report {
            apps: vec![
                app("exe:firefox", Category::Browsers, HOUR, 3 * HOUR),
                app("exe:chrome", Category::Browsers, HOUR / 2, 2 * HOUR),
                app("steam:1", Category::Games, 3 * HOUR, 3 * HOUR),
                app("exe:code", Category::Productivity, HOUR / 4, HOUR),
            ],
            ..Report::default()
        }
    }

    #[test]
    fn browsers_are_ordinary_rows_in_sort_order() {
        let nav = Nav::new(NaiveDate::from_ymd_opt(2026, 11, 20).unwrap(), Weekday::Mon);
        let vm = library_vm(&report(), &[], &nav.view, None);
        let keys: Vec<&str> = vm.rows.iter().map(|row| row.key.as_str()).collect();
        assert_eq!(keys, ["steam:1", "exe:firefox", "exe:chrome", "exe:code"]);
    }

    #[test]
    fn search_finds_inactive_catalog_entries_and_filters_apply() {
        let mut nav = Nav::new(NaiveDate::from_ymd_opt(2026, 11, 20).unwrap(), Weekday::Mon);
        let catalog = vec![AppIdentity {
            key: r"exe:c:\tools\factorio.exe".into(),
            name: "Factorio".into(),
            category: Category::Games,
        }];
        nav.view.search = "factorio".into();
        let vm = library_vm(&report(), &catalog, &nav.view, None);
        assert!(matches!(&vm.rows[..], [row] if row.focused_ms.is_none()));
        nav.view.search.clear();
        nav.view.library = LibraryFilter::Apps;
        let vm = library_vm(&report(), &catalog, &nav.view, None);
        assert_eq!(vm.rows.len(), 3, "both browsers and Code");
        nav.view.category = Some(Category::Productivity);
        let vm = library_vm(&report(), &catalog, &nav.view, None);
        assert_eq!(vm.rows.len(), 1);
    }

    #[test]
    fn extras_fill_the_week_and_inactive_last_seen() {
        let mut nav = Nav::new(NaiveDate::from_ymd_opt(2026, 11, 20).unwrap(), Weekday::Mon);
        let catalog = vec![AppIdentity {
            key: r"exe:d:\old\tool.exe".into(),
            name: "Old tool".into(),
            category: Category::Other,
        }];
        let mut extras = Extras::default();
        extras.last_seen.insert(catalog[0].key.clone(), 42);
        extras.week.insert("steam:1".into(), [0, 1, 2, 3, 4, 5, 6]);
        let vm = library_vm(&report(), &catalog, &nav.view, Some(&extras));
        let game = &vm.rows[0];
        assert_eq!(game.week, Some([0, 1, 2, 3, 4, 5, 6]));
        nav.view.search = "old".into();
        let vm = library_vm(&report(), &catalog, &nav.view, Some(&extras));
        assert!(matches!(&vm.rows[..], [row] if row.last_seen_ms == Some(42)));
    }
}
