//! Settings (`Settings` mockup). Recorder settings save immediately through `SetSettings`;
//! the theme and week start are dashboard preferences.

use std::path::{Path, PathBuf};
use std::process::Command;

use chrono::Weekday;
use eframe::egui::{self, Align, Layout, Rect, Ui, vec2};
use egui_phosphor::regular as icons;
use tempora::model::{AppIdentity, CaptureMode, Category, ControlRequest, Settings, database_path};

use super::Popup;
use crate::dashboard::nav::Page;
use crate::dashboard::theme::{ThemeChoice, ThemeColors, Tokens};
use crate::dashboard::widgets::{self, Button, ButtonKind, StatusKind};
use crate::dashboard::{APP_NAME, Dashboard, Job, format};

const SECTIONS: [&str; 6] = [
    "General",
    "Appearance",
    "Capture",
    "Apps & exclusions",
    "Data & backup",
    "Recorder",
];
const IDLE_MINUTES: [u32; 5] = [2, 5, 10, 15, 30];
/// The Theme row's description, and its description while Custom is chosen. Keep the two
/// about as long, so the row doesn't change height when Custom is chosen.
pub(super) const THEME_DETAIL: &str =
    "System follows the Windows light or dark setting. Custom uses colors you set.";
pub(super) const THEME_DETAIL_CUSTOM: &str =
    "Right-click a theme, or press Shift+F10 on it, to copy its colors.";

#[derive(Default)]
pub(in crate::dashboard) struct SettingsState {
    pub export: Option<Result<PathBuf, String>>,
    pub exporting: bool,
    pub backup: Option<Result<PathBuf, String>>,
    /// Section to scroll to on the next frame.
    pub scroll_to: Option<usize>,
    /// Database path and size, read once per visit.
    pub database: Option<(PathBuf, Option<u64>)>,
}

fn megabytes(bytes: u64) -> String {
    let mb = bytes as f64 / (1024.0 * 1024.0);
    if mb < 10.0 {
        format!("{mb:.1} MB")
    } else {
        format!("{mb:.0} MB")
    }
}

/// A count with thousands separators: 12,345.
fn grouped(count: impl ToString) -> String {
    count
        .to_string()
        .as_bytes()
        .rchunks(3)
        .rev()
        .map(|chunk| std::str::from_utf8(chunk).unwrap_or_default())
        .collect::<Vec<_>>()
        .join(",")
}

/// A popover of color chips under `anchor`, aligned to its right edge: a title, a line about
/// the colors, then the chips `grid` draws, three a row. Being a popover rather than a dialog,
/// it leaves the page in view and undimmed while the colors change. Returns whether a color
/// changed and whether the popover was dismissed (a press outside it, or Esc).
fn color_popover(
    ctx: &egui::Context,
    id: &str,
    anchor: Rect,
    title: &str,
    detail: &str,
    grid: impl FnOnce(&mut Ui) -> bool,
) -> (bool, bool) {
    // Three chips a row, a little wider than the grid's narrowest chip.
    const WIDTH: f32 = 3.0 * 160.0 + 2.0 * Tokens::CONTROL_GAP;
    let output = widgets::anchored_popover(ctx, egui::Id::new(id), anchor, Align::Max, |ui| {
        let colors = Tokens::get(ui);
        ui.set_width(WIDTH);
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.label(
            egui::RichText::new(title)
                .font(Tokens::medium(Tokens::BODY))
                .color(colors.fg),
        );
        ui.label(widgets::text(detail, Tokens::SECONDARY, colors.fg_muted));
        ui.add_space(8.0);
        ui.spacing_mut().item_spacing.y = Tokens::CONTROL_GAP;
        grid(ui)
    });
    (output.inner, output.dismissed)
}

fn show_in_folder(path: &Path) {
    let _ = Command::new("explorer")
        .arg(format!("/select,{}", path.display()))
        .spawn();
}

/// Resolves a stored key to a display identity using what the dashboard already has.
fn identity(key: &str, known: &[AppIdentity]) -> (String, String, tempora::model::Category) {
    let source = format::source(key);
    match known.iter().find(|app| app.key == key) {
        Some(app) => (
            app.name.clone(),
            source.path.unwrap_or(source.line),
            app.category,
        ),
        None => (
            source.line.clone(),
            source.path.unwrap_or(source.line),
            Default::default(),
        ),
    }
}

/// The theme tile for `choice`, so it keeps its focus across frames.
pub(super) fn theme_tile_id(choice: ThemeChoice) -> egui::Id {
    egui::Id::new(("theme-tile", choice))
}

impl Dashboard {
    /// Applies a change locally and sends it to the recorder at once.
    fn save_settings(&mut self, change: impl FnOnce(&mut Settings)) {
        let mut settings = self.settings.clone();
        change(&mut settings);
        if settings != self.settings {
            self.settings = settings.clone();
            self.settings_dirty = true;
            self.action(ControlRequest::SetSettings(settings), "Settings saved");
        }
    }

    pub(super) fn settings_page(&mut self, ui: &mut Ui, wide: bool) {
        if self.settings_state.database.is_none() {
            self.settings_state.database = database_path().ok().map(|path| {
                (
                    path.clone(),
                    std::fs::metadata(&path).ok().map(|meta| meta.len()),
                )
            });
        }
        let online = self.recorder_online() && !self.pending;
        let mut jump = None;
        let sections = |ui: &mut Ui, this: &mut Self| {
            let mut rects = Vec::new();
            ui.spacing_mut().item_spacing.y = Tokens::GRID_GAP;
            rects.push(this.general_card(ui, online));
            rects.push(this.appearance_card(ui));
            rects.push(this.capture_card(ui, online));
            rects.push(this.apps_card(ui, online));
            rects.push(this.data_card(ui, online));
            rects.push(this.recorder_card(ui));
            let colors = Tokens::get(ui);
            ui.label(widgets::text(
                format!(
                    "{APP_NAME} {} · recorder and dashboard run as separate processes. Closing this window doesn't stop recording.",
                    env!("CARGO_PKG_VERSION")
                ),
                Tokens::CAPTION,
                colors.fg_subtle,
            ));
            if let Some(index) = this.settings_state.scroll_to.take()
                && let Some(rect) = rects.get(index)
            {
                ui.scroll_to_rect(*rect, Some(Align::TOP));
            }
        };
        let mut nav = |ui: &mut Ui| {
            for (index, section) in SECTIONS.iter().enumerate() {
                if widgets::list_item(ui, section, None, false).clicked() {
                    jump = Some(index);
                }
            }
        };
        if wide {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 32.0;
                ui.allocate_ui_with_layout(vec2(200.0, 0.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(200.0);
                    ui.spacing_mut().item_spacing.y = 2.0;
                    nav(ui);
                });
                let width = ui.available_width();
                ui.allocate_ui_with_layout(vec2(width, 0.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(width);
                    sections(ui, self);
                });
            });
        } else {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for (index, section) in SECTIONS.iter().enumerate() {
                    if ui
                        .add(Button::new(section, ButtonKind::Ghost).small())
                        .clicked()
                    {
                        jump = Some(index);
                    }
                }
            });
            sections(ui, self);
        }
        if jump.is_some() {
            self.settings_state.scroll_to = jump;
            ui.ctx().request_repaint();
        }
    }

    fn general_card(&mut self, ui: &mut Ui, online: bool) -> Rect {
        widgets::card(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 14.0;
            widgets::section_header(ui, "General", None, |_| {});
            let mut sign_in = self.settings.launch_at_sign_in;
            let changed = widgets::setting_row(
                ui,
                "Start at sign-in",
                "Runs the recorder in the tray when you sign in to Windows. Takes effect at your next sign-in.",
                |ui| ui.add_enabled_ui(online, |ui| widgets::switch(ui, "", &mut sign_in).changed()).inner,
            );
            if changed {
                self.save_settings(|settings| settings.launch_at_sign_in = sign_in);
            }
            let mut week = self.prefs.week_start;
            let changed = widgets::setting_row(
                ui,
                "Week starts on",
                "Used by Overview and date pickers.",
                |ui| widgets::segmented(ui, &mut week, &[(Weekday::Mon, "Monday"), (Weekday::Sun, "Sunday")]),
            );
            if changed {
                self.prefs.week_start = week;
            }
        })
        .response
        .rect
    }

    /// The theme tiles, and the custom theme's colors while Custom is chosen. While it is,
    /// right-clicking another theme copies that theme's colors into it.
    fn theme_settings(&mut self, ui: &mut Ui) {
        let editing = self.prefs.appearance == ThemeChoice::Custom;
        let detail = if editing {
            THEME_DETAIL_CUSTOM
        } else {
            THEME_DETAIL
        };
        let mut edit = None;
        let reset = widgets::setting_row(ui, "Theme", detail, |ui| {
            if !editing {
                return false;
            }
            // Tight, so Reset reads as belonging to Edit colors….
            ui.spacing_mut().item_spacing.x = 4.0;
            edit = Some(ui.add(Button::new("Edit colors…", ButtonKind::Secondary).small()));
            ui.add(Button::new("Reset", ButtonKind::Ghost).small())
                .on_hover_text("Reset the custom colors to Dark's")
                .clicked()
        });
        if edit.as_ref().is_some_and(egui::Response::clicked) {
            self.popup = match self.popup {
                Some(Popup::ThemeColors(_)) => None,
                _ => Some(Popup::ThemeColors(None)),
            };
        }
        let custom = self.prefs.custom_colors(ui.ctx());
        let (mut chosen, mut copied) = (None, None);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(12.0, 12.0);
            for choice in ThemeChoice::ALL {
                let previews = match choice {
                    ThemeChoice::System => {
                        vec![choice.colors(false, &custom), choice.colors(true, &custom)]
                    }
                    choice => vec![choice.colors(true, &custom)],
                };
                let selected = self.prefs.appearance == choice;
                // System's colors depend on Windows, so only fixed themes can be copied.
                let copyable =
                    editing && !matches!(choice, ThemeChoice::System | ThemeChoice::Custom);
                let mut tile = widgets::theme_tile(
                    ui,
                    theme_tile_id(choice),
                    choice.label(),
                    &previews,
                    selected,
                );
                if copyable {
                    tile = tile.on_hover_text(
                        "Right-click or press Shift+F10 to copy these colors into Custom",
                    );
                }
                let copy_key = || {
                    tile.has_focus()
                        && ui.input_mut(|input| {
                            input.consume_key(egui::Modifiers::SHIFT, egui::Key::F10)
                        })
                };
                if copyable && (tile.secondary_clicked() || copy_key()) {
                    copied = Some(choice);
                } else if tile.clicked() {
                    chosen = Some(choice);
                }
            }
        });
        if let Some(choice) = chosen {
            self.prefs.choose_theme(ui.ctx(), choice);
        }
        if self.prefs.appearance != ThemeChoice::Custom {
            if matches!(self.popup, Some(Popup::ThemeColors(_))) {
                self.popup = None;
            }
            return;
        }
        if let Some(edit) = &edit {
            self.theme_colors_popover(ui.ctx(), edit.rect);
        }
        let colors = self.prefs.custom_theme.get_or_insert(ThemeColors::DEFAULT);
        let mut changed = false;
        if let Some(theme) = copied {
            *colors = theme.colors(true, colors);
            changed = true;
        } else if reset {
            *colors = ThemeColors::DEFAULT;
            changed = true;
        }
        if changed {
            self.prefs.apply(ui.ctx());
        }
    }

    /// The custom theme's colors in a popover under Edit colors….
    fn theme_colors_popover(&mut self, ctx: &egui::Context, anchor: Rect) {
        let Some(Popup::ThemeColors(mut open)) = self.popup else {
            return;
        };
        let custom = self.prefs.custom_theme.get_or_insert(ThemeColors::DEFAULT);
        let (changed, dismissed) = color_popover(
            ctx,
            "custom-theme-colors",
            anchor,
            "Custom theme colors",
            "Changes show right away. Hover a color for what it paints.",
            |ui| {
                // Showing Controls fills in its derived color; it stays unset unless edited.
                let controls_unset = custom.controls.is_none();
                let items: Vec<(&'static str, &'static str, &mut [u8; 4])> =
                    custom.fields().into_iter().collect();
                let edited = widgets::color_grid(ui, &mut open, "custom-theme", items);
                if controls_unset && !edited.contains(&"Controls") {
                    custom.controls = None;
                }
                !edited.is_empty()
            },
        );
        if changed {
            self.prefs.apply(ctx);
        }
        self.popup = (!dismissed).then_some(Popup::ThemeColors(open));
    }

    /// The category colors in a popover under their Edit… button.
    fn category_colors_popover(&mut self, ctx: &egui::Context, anchor: Rect) {
        let Some(Popup::CategoryColors(mut open)) = self.popup else {
            return;
        };
        let picked = &mut self.prefs.category_colors;
        let (changed, dismissed) = color_popover(
            ctx,
            "category-colors",
            anchor,
            "Category colors",
            "Changes show right away, in every theme.",
            |ui| {
                let dark = ui.visuals().dark_mode;
                let mut rgbas: Vec<[u8; 4]> = Category::ALL
                    .iter()
                    .map(|category| {
                        picked.get(category).copied().unwrap_or_else(|| {
                            Tokens::for_dark(dark)
                                .category(*category)
                                .to_srgba_unmultiplied()
                        })
                    })
                    .collect();
                let items: Vec<(&'static str, &'static str, &mut [u8; 4])> = Category::ALL
                    .iter()
                    .zip(rgbas.iter_mut())
                    .map(|(category, rgba)| (category.label(), "", rgba))
                    .collect();
                let edited = widgets::color_grid(ui, &mut open, "category-color", items);
                for (category, rgba) in Category::ALL.iter().zip(&rgbas) {
                    if edited.contains(&category.label()) {
                        picked.insert(*category, *rgba);
                    }
                }
                !edited.is_empty()
            },
        );
        if changed {
            self.prefs.apply(ctx);
        }
        self.popup = (!dismissed).then_some(Popup::CategoryColors(open));
    }

    /// The theme, with the custom theme's colors nested under it while Custom is chosen, and
    /// the category colors, which apply to every theme.
    fn appearance_card(&mut self, ui: &mut Ui) -> Rect {
        widgets::card(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 14.0;
            widgets::section_header(ui, "Appearance", None, |_| {});
            self.theme_settings(ui);
            self.category_colors(ui);
        })
        .response
        .rect
    }

    /// The category colors at a glance, edited in a popover under Edit….
    fn category_colors(&mut self, ui: &mut Ui) {
        let customized = !self.prefs.category_colors.is_empty();
        let colors = Tokens::get(ui);
        let (edit, reset) = widgets::setting_row(
            ui,
            "Category colors",
            "Used for categories in charts, tags and app icons, in every theme.",
            |ui| {
                // Tight, so Reset reads as belonging to Edit colors…. Named as the Theme
                // row's button is: both open the same kind of colors popover.
                ui.spacing_mut().item_spacing.x = 4.0;
                let edit = ui.add(Button::new("Edit colors…", ButtonKind::Secondary).small());
                let reset = customized
                    && ui
                        .add(Button::new("Reset", ButtonKind::Ghost).small())
                        .on_hover_text("Back to the theme's colors")
                        .clicked();
                ui.add_space(10.0);
                // A strip of the current colors, in category order.
                const SIZE: f32 = 14.0;
                const GAP: f32 = 4.0;
                let count = Category::ALL.len() as f32;
                let (strip, _) = ui.allocate_exact_size(
                    vec2(count * SIZE + (count - 1.0) * GAP, SIZE),
                    egui::Sense::hover(),
                );
                for (index, category) in Category::ALL.iter().enumerate() {
                    let at = strip.left() + index as f32 * (SIZE + GAP);
                    ui.painter().rect_filled(
                        Rect::from_min_size(egui::pos2(at, strip.top()), vec2(SIZE, SIZE)),
                        3,
                        colors.category(*category),
                    );
                }
                (edit, reset)
            },
        );
        if edit.clicked() {
            self.popup = match self.popup {
                Some(Popup::CategoryColors(_)) => None,
                _ => Some(Popup::CategoryColors(None)),
            };
        }
        if reset {
            self.prefs.category_colors.clear();
            self.prefs.apply(ui.ctx());
        }
        self.category_colors_popover(ui.ctx(), edit.rect);
    }

    fn capture_card(&mut self, ui: &mut Ui, online: bool) -> Rect {
        widgets::card(ui, |ui| {
            let width = ui.available_width();
            ui.set_min_width(width);
            ui.spacing_mut().item_spacing.y = 14.0;
            widgets::section_header(ui, "Capture", Some("Everything stays on this PC. Nothing is sent anywhere."), |_| {});
            let mut mode = self.settings.mode;
            ui.add_enabled_ui(online, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    let card_width = (width - 12.0) / 2.0;
                    for (option, title, detail) in [
                        (CaptureMode::All, "All apps", "Record everything except the apps you exclude."),
                        (
                            CaptureMode::Selected,
                            "Only apps I pick",
                            "Record just the apps you pick. Others aren't stored at all.",
                        ),
                    ] {
                        if widgets::radio_card(ui, mode == option, title, detail, card_width).clicked() {
                            mode = option;
                        }
                    }
                });
            });
            let mut idle = self.settings.idle_minutes;
            let idle_changed = widgets::setting_row(
                ui,
                "Idle threshold",
                "After this long without keyboard, mouse or controller input, time counts as estimated idle. Applies from now on.",
                |ui| {
                    ui.add_enabled_ui(online, |ui| {
                        let labels: Vec<String> = IDLE_MINUTES.iter().map(|minutes| format!("{minutes} min")).collect();
                        let options: Vec<(u32, &str)> = IDLE_MINUTES
                            .iter()
                            .zip(&labels)
                            .map(|(minutes, label)| (*minutes, label.as_str()))
                            .collect();
                        widgets::segmented(ui, &mut idle, &options)
                    })
                    .inner
                },
            );
            if mode != self.settings.mode {
                self.save_settings(|settings| settings.mode = mode);
            }
            if idle_changed {
                self.save_settings(|settings| settings.idle_minutes = idle);
            }
        })
        .response
        .rect
    }

    fn apps_card(&mut self, ui: &mut Ui, online: bool) -> Rect {
        let selected_mode = self.settings.mode == CaptureMode::Selected;
        let keys: Vec<String> = if selected_mode {
            self.settings.selected.iter().cloned().collect()
        } else {
            self.settings.excluded.iter().cloned().collect()
        };
        let candidates: Vec<AppIdentity> = self
            .recorder
            .iter()
            .flat_map(|status| status.candidates.clone())
            .collect();
        let known: Vec<AppIdentity> = self.apps.iter().chain(&candidates).cloned().collect();
        let mut remove = None;
        let mut add_anchor = None;
        let rect = widgets::card(ui, |ui| {
            let width = ui.available_width();
            ui.set_min_width(width);
            ui.spacing_mut().item_spacing.y = 12.0;
            let (title, subtitle) = if selected_mode {
                ("Selected apps", "Only these apps are recorded.")
            } else {
                (
                    "Excluded apps",
                    "Never recorded. Existing history stays until you delete it.",
                )
            };
            widgets::section_header(ui, title, Some(subtitle), |ui| {
                let button = ui.add_enabled(
                    online && !candidates.is_empty(),
                    Button::new("Add from running apps", ButtonKind::Secondary)
                        .with_icon(icons::PLUS),
                );
                if button.clicked() {
                    add_anchor = Some(button.rect);
                }
            });
            let colors = Tokens::get(ui);
            if keys.is_empty() {
                ui.label(widgets::text(
                    if selected_mode {
                        "No apps selected yet. Add one from the apps running now."
                    } else {
                        "No apps excluded."
                    },
                    Tokens::SECONDARY,
                    colors.fg_muted,
                ));
            }
            for key in &keys {
                let (name, path, category) = identity(key, &known);
                ui.horizontal(|ui| {
                    let width = ui.available_width();
                    ui.allocate_ui_with_layout(
                        vec2(width - 40.0, 40.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            // Take the whole width, not just the text's, so every row's
                            // remove button lines up at the card's right edge.
                            ui.set_min_width(ui.available_width());
                            widgets::app_cell(ui, Some(key), &name, Some(&path), category, 28.0);
                        },
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add_enabled(
                                online,
                                Button::new(&format!("Remove {name}"), ButtonKind::GhostIcon)
                                    .small()
                                    .with_icon(icons::X),
                            )
                            .clicked()
                        {
                            remove = Some(key.clone());
                        }
                    });
                });
            }
        })
        .response
        .rect;
        if let Some(anchor) = add_anchor {
            self.popup = match self.popup {
                Some(Popup::AddApp(_)) => None,
                _ => Some(Popup::AddApp(anchor)),
            };
        }
        if let Some(key) = remove {
            self.save_settings(|settings| {
                if selected_mode {
                    settings.selected.remove(&key);
                } else {
                    settings.excluded.remove(&key);
                }
            });
        }
        if let Some(Popup::AddApp(anchor)) = self.popup {
            let available: Vec<&AppIdentity> = candidates
                .iter()
                .filter(|app| !keys.contains(&app.key))
                .collect();
            let output = widgets::anchored_menu(
                ui.ctx(),
                egui::Id::new("add-running-app"),
                anchor,
                Align::Max,
                |ui| {
                    ui.set_width(260.0);
                    let mut picked = None;
                    if available.is_empty() {
                        ui.label(widgets::text(
                            "Every running app is already listed.",
                            Tokens::SECONDARY,
                            Tokens::get(ui).fg_muted,
                        ));
                    }
                    for app in available {
                        if widgets::list_item(ui, &app.name, Some(icons::PLUS), false).clicked() {
                            picked = Some(app.key.clone());
                        }
                    }
                    picked
                },
            );
            if let Some(key) = output.inner {
                self.popup = None;
                self.save_settings(|settings| {
                    if selected_mode {
                        settings.selected.insert(key);
                    } else {
                        settings.excluded.insert(key);
                    }
                });
            } else if output.dismissed {
                self.popup = None;
            }
        }
        rect
    }

    fn data_card(&mut self, ui: &mut Ui, online: bool) -> Rect {
        widgets::card(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 14.0;
            widgets::section_header(ui, "Data & backup", None, |_| {});
            let colors = Tokens::get(ui);
            let exporting = self.settings_state.exporting;
            let export = widgets::setting_row(
                ui,
                "Export sessions to CSV",
                "App names as shown, start and end timestamps, focused and running durations.",
                |ui| {
                    // One control: the range to export, then Export (right to left here).
                    widgets::button_group(ui, |ui| {
                        let clicked = ui
                            .add_enabled(
                                !exporting,
                                Button::new("Export…", ButtonKind::Secondary)
                                    .with_icon(icons::DOWNLOAD_SIMPLE)
                                    .segment(),
                            )
                            .clicked();
                        self.range_control_styled(ui, true);
                        clicked
                    })
                },
            );
            if export
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("CSV", &["csv"])
                    .set_file_name(format!("tempora-{}.csv", self.nav.view.range.start))
                    .save_file()
            {
                self.settings_state.exporting = true;
                self.settings_state.export = None;
                self.send(Job::Export(path, self.nav.view.range, self.nav.view.exclude_idle));
            }
            if exporting {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(widgets::text("Exporting…", Tokens::SECONDARY, colors.fg_muted));
                });
            }
            let mut retry_export = false;
            match &self.settings_state.export {
                Some(Ok(path)) => {
                    if widgets::banner(
                        ui,
                        widgets::BannerKind::Info,
                        "Export complete",
                        &format!("Saved to {}", path.display()),
                        &[(Button::new("Show in folder", ButtonKind::Secondary).small(), true)],
                    )
                    .is_some()
                    {
                        show_in_folder(path);
                    }
                }
                Some(Err(error)) => {
                    retry_export = widgets::banner(
                        ui,
                        widgets::BannerKind::Error,
                        "Export failed. Nothing was written.",
                        error,
                        &[(Button::new("Dismiss", ButtonKind::Secondary).small(), true)],
                    )
                    .is_some();
                }
                None => {}
            }
            if retry_export {
                self.settings_state.export = None;
            }
            let backup = widgets::setting_row(
                ui,
                "Back up database",
                "A complete, consistent copy, safe to take while recording.",
                |ui| {
                    ui.add_enabled(online, Button::new("Back up now…", ButtonKind::Secondary).with_icon(icons::DATABASE))
                        .clicked()
                },
            );
            let mut choose = backup;
            match &self.settings_state.backup {
                Some(Ok(path)) => {
                    if widgets::banner(
                        ui,
                        widgets::BannerKind::Info,
                        "Backup complete",
                        &format!("Saved to {}", path.display()),
                        &[(Button::new("Show in folder", ButtonKind::Secondary).small(), true)],
                    )
                    .is_some()
                    {
                        show_in_folder(path);
                    }
                }
                Some(Err(error)) => {
                    choose |= widgets::banner(
                        ui,
                        widgets::BannerKind::Error,
                        "Backup failed. Nothing was written.",
                        error,
                        &[(Button::new("Choose another folder", ButtonKind::Secondary).small(), online)],
                    )
                    .is_some();
                }
                None => {}
            }
            if choose
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("SQLite", &["sqlite3"])
                    .set_file_name("tempora-backup.sqlite3")
                    .save_file()
            {
                self.pending = true;
                self.settings_state.backup = None;
                self.send(Job::Backup(path));
            }
            if widgets::setting_row(
                ui,
                "Delete an app's history",
                "Pick an app in the Library and choose Delete history. You'll see exactly what goes before anything is removed.",
                |ui| ui.add(Button::new("Open Library", ButtonKind::Secondary)).clicked(),
            ) {
                self.nav.section(Page::Library);
            }
            if widgets::setting_row(
                ui,
                "Delete all history",
                "Permanently removes every recorded session. You'll see a preview first.",
                |ui| {
                    ui.add_enabled(online, Button::new("Delete all history…", ButtonKind::Danger))
                        .clicked()
                },
            ) {
                self.open_delete(None);
            }
            if let Some((path, size)) = self.settings_state.database.clone() {
                let mut detail = path.display().to_string();
                if let Some(bytes) = size {
                    detail.push_str(&format!(" · {}", megabytes(bytes)));
                }
                if let Some(count) = self.extras().and_then(|extras| extras.intervals) {
                    detail.push_str(&format!(" · {} recorded spans", grouped(count)));
                }
                if widgets::setting_row(ui, "Database", &detail, |ui| {
                    ui.add(Button::new("Open folder", ButtonKind::Secondary)).clicked()
                }) {
                    show_in_folder(&path);
                }
            }
        })
        .response
        .rect
    }

    fn recorder_card(&mut self, ui: &mut Ui) -> Rect {
        let kind = self.status_kind();
        let paused = self.recorder.as_ref().map(|status| status.settings.paused);
        let mut toggle = false;
        let rect = widgets::card(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 14.0;
            widgets::section_header(ui, "Recorder", None, |_| {});
            let (title, detail) = match kind {
                StatusKind::Unreachable => (
                    "Can't reach the recorder",
                    "History stays readable. Start the recorder to keep tracking.",
                ),
                StatusKind::Paused => ("Paused", "Nothing is captured until you resume."),
                StatusKind::Recording => (
                    "Recording",
                    "Runs in the tray. Quit it from the tray icon's menu.",
                ),
                StatusKind::Attention => {
                    ("Needs attention", "See the message at the top of the page.")
                }
                StatusKind::Setup => ("Not set up", "Finish setup to start recording."),
                StatusKind::Connecting => ("Connecting…", "Waiting for the recorder to answer."),
            };
            widgets::setting_row(ui, title, detail, |ui| {
                if let Some(paused) = paused {
                    let label = if paused { "Resume" } else { "Pause" };
                    let icon = if paused { icons::PLAY } else { icons::PAUSE };
                    toggle = ui
                        .add_enabled(
                            !self.pending,
                            Button::new(label, ButtonKind::Secondary).with_icon(icon),
                        )
                        .clicked();
                }
            });
        })
        .response
        .rect;
        if toggle && let Some(paused) = paused {
            self.action(
                ControlRequest::SetPaused(!paused),
                if paused {
                    "Recording resumed"
                } else {
                    "Recording paused"
                },
            );
        }
        rect
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_and_identities_render_from_known_data() {
        assert_eq!(megabytes(5 * 1024 * 1024 + 512 * 1024), "5.5 MB");
        assert_eq!(megabytes(186 * 1024 * 1024), "186 MB");
        let known = [AppIdentity {
            key: r"exe:c:\games\game.exe".into(),
            name: "Game".into(),
            category: tempora::model::Category::Games,
        }];
        assert_eq!(identity(r"exe:c:\games\game.exe", &known).0, "Game");
        assert_eq!(identity(r"exe:c:\tools\x.exe", &known).0, "x.exe");
    }
}
