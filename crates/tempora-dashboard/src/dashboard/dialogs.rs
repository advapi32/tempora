//! Correction, deletion and color dialogs (`Corrections` mockup). Corrections and deletions
//! show their preview before committing through the recorder, and corrections offer Undo
//! afterwards; the color dialogs apply their changes as they are made.

use eframe::egui::{self, Align, Layout, RichText, Ui, vec2};
use tempora::model::{Category, ControlRequest};

use super::nav::Page;
use super::theme::ThemeColors;
use super::theme::Tokens;
use super::widgets::{self, Button, ButtonKind, DialogAction};
use super::{Dashboard, DeletePreview, Job, format};

pub(super) enum Dialog {
    Edit(EditDraft),
    Delete(DeleteDraft),
    /// Delete the history of several apps: their keys and names.
    DeleteMany(Vec<(String, String)>),
    /// Edit a set of colors: the custom theme's or the categories'.
    Colors(ColorsDraft),
}

pub(super) struct EditDraft {
    pub key: String,
    pub name: String,
    pub category: Category,
    /// Name and category are prefilled once the app's info arrives.
    pub prefilled: bool,
    /// The app's picked Timeline color, `None` for automatic, and what it was on opening.
    pub color: Option<[u8; 4]>,
    pub original_color: Option<[u8; 4]>,
    pub picker_open: bool,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum ColorSet {
    Theme,
    Categories,
}

pub(super) struct ColorsDraft {
    pub set: ColorSet,
    /// The color whose picker is open.
    pub open: Option<&'static str>,
}

pub(super) struct DeleteDraft {
    pub key: Option<String>,
    pub preview: Option<Result<DeletePreview, String>>,
    /// Data version the preview was computed at; a newer one forces a recheck.
    pub version: Option<i64>,
    /// The preview was refreshed because the data changed before confirming.
    pub rechecked: bool,
}

impl Dialog {
    /// Apps whose identity and totals the dialog previews.
    pub fn info_keys(&self) -> Vec<String> {
        match self {
            Self::Edit(edit) => vec![edit.key.clone()],
            Self::Delete(delete) => delete.key.iter().cloned().collect(),
            Self::DeleteMany(_) | Self::Colors(_) => Vec::new(),
        }
    }
}

/// What a dialog asks for when it closes.
enum Outcome {
    Keep,
    Close,
    /// The delete preview is stale: fetch it again before allowing the commit.
    Recheck,
    Commit(ControlRequest, &'static str),
    /// Edit app saved: the app's Timeline color, and the recorder request when the name or
    /// category changed too.
    Edited {
        key: String,
        color: Option<[u8; 4]>,
        request: Option<ControlRequest>,
    },
    /// Several requests as one batch, with the toast to show when they are done.
    CommitBatch(Vec<ControlRequest>, String),
}

fn description(ui: &mut Ui, text: &str) {
    ui.label(widgets::text(
        text,
        Tokens::SECONDARY,
        Tokens::get(ui).fg_muted,
    ));
}

fn label(ui: &mut Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .font(Tokens::medium(Tokens::CAPTION))
            .color(Tokens::get(ui).fg_muted),
    );
}

impl Dashboard {
    pub(super) fn open_edit(&mut self, key: &str) {
        self.popup = None;
        let color = self.prefs.picked_app_colors.get(key).copied();
        self.dialog = Some(Dialog::Edit(EditDraft {
            key: key.to_owned(),
            name: String::new(),
            category: Category::Other,
            prefilled: false,
            color,
            original_color: color,
            picker_open: false,
        }));
    }

    /// Grouping starts from the Library's selection: open it with `key` ticked.
    pub(super) fn open_group(&mut self, key: &str) {
        self.popup = None;
        self.nav.section(Page::Library);
        self.selection = vec![key.to_owned()];
    }

    pub(super) fn open_delete(&mut self, key: Option<&str>) {
        self.popup = None;
        let key = key.map(str::to_owned);
        self.dialog = Some(Dialog::Delete(DeleteDraft {
            key: key.clone(),
            preview: None,
            version: None,
            rechecked: false,
        }));
        self.send(Job::DeletePreview(key));
    }

    pub(super) fn open_colors(&mut self, set: ColorSet) {
        self.popup = None;
        self.dialog = Some(Dialog::Colors(ColorsDraft { set, open: None }));
    }

    /// Asks before deleting the history of the ticked apps; one app gets the full preview.
    pub(super) fn delete_selected(&mut self, apps: Vec<(String, String)>) {
        match apps.as_slice() {
            [] => {}
            [(key, _)] => self.open_delete(Some(key)),
            _ => {
                self.popup = None;
                self.dialog = Some(Dialog::DeleteMany(apps));
            }
        }
    }

    pub(super) fn stop_tracking(&mut self, key: &str) {
        self.popup = None;
        self.pending = true;
        self.send(Job::Exclude(key.to_owned()));
    }

    pub(super) fn draw_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        let title = match &dialog {
            Dialog::Edit(_) => "Edit app".to_owned(),
            Dialog::Delete(draft) => match (&draft.key, &draft.preview) {
                (None, _) => "Delete all recorded history?".to_owned(),
                (Some(_), Some(Ok(preview))) => format!("Delete {} history?", preview.name),
                (Some(_), _) => "Delete app history?".to_owned(),
            },
            Dialog::DeleteMany(apps) => format!("Delete the history of {} apps?", apps.len()),
            Dialog::Colors(draft) => match draft.set {
                ColorSet::Theme => "Custom theme colors".to_owned(),
                ColorSet::Categories => "Category colors".to_owned(),
            },
        };
        let mut outcome = Outcome::Keep;
        let closed = widgets::modal(ctx, egui::Id::new("correction-dialog"), &title, |ui| {
            ui.spacing_mut().item_spacing.y = 14.0;
            outcome = match &mut dialog {
                Dialog::Edit(draft) => self.edit_body(ui, draft),
                Dialog::Delete(draft) => self.delete_body(ui, draft),
                Dialog::DeleteMany(apps) => self.delete_many_body(ui, apps),
                Dialog::Colors(draft) => self.colors_body(ui, draft),
            };
            !matches!(outcome, Outcome::Keep)
        });
        match outcome {
            Outcome::Commit(request, message) => {
                self.after_commit(&request);
                self.action(request, message);
            }
            Outcome::CommitBatch(requests, toast) => {
                for request in &requests {
                    self.after_commit(request);
                }
                self.run_batch(requests, toast);
            }
            Outcome::Edited {
                key,
                color,
                request,
            } => {
                match color {
                    Some(color) => {
                        self.prefs.picked_app_colors.insert(key, color);
                    }
                    None => {
                        self.prefs.picked_app_colors.remove(&key);
                    }
                }
                match request {
                    Some(request) => self.action(request, "App updated"),
                    None => self.notify("App updated", false),
                }
            }
            Outcome::Close => {}
            Outcome::Recheck => {
                if let Dialog::Delete(draft) = &mut dialog {
                    draft.preview = None;
                    draft.rechecked = true;
                    self.send(Job::DeletePreview(draft.key.clone()));
                }
                self.dialog = Some(dialog);
            }
            Outcome::Keep if closed => {}
            Outcome::Keep => self.dialog = Some(dialog),
        }
    }

    /// Keeps the page valid after a merge or deletion removes the app being shown.
    fn after_commit(&mut self, request: &ControlRequest) {
        match (request, self.nav.page().clone()) {
            (ControlRequest::GroupApps { source, target }, Page::App(shown))
                if shown == *source =>
            {
                self.nav.view.page = Page::App(target.clone());
            }
            (ControlRequest::DeleteHistory { key: Some(key) }, Page::App(shown))
                if shown == *key =>
            {
                self.nav.section(Page::Library);
            }
            (ControlRequest::DeleteHistory { key: Some(key) }, _) => {
                self.selection.retain(|ticked| ticked != key);
            }
            _ => {}
        }
    }

    fn edit_body(&self, ui: &mut Ui, draft: &mut EditDraft) -> Outcome {
        let info = self.info(&draft.key);
        let current = self.apps.iter().find(|app| app.key == draft.key);
        let original = info
            .as_ref()
            .and_then(|info| info.all_time.as_ref())
            .map(|app| (app.name.clone(), app.category))
            .or_else(|| current.map(|app| (app.name.clone(), app.category)));
        if !draft.prefilled
            && let Some((name, category)) = &original
        {
            draft.name = name.clone();
            draft.category = *category;
            draft.prefilled = true;
        }
        description(
            ui,
            "Applies to all recorded history and to future sightings of this app.",
        );
        if let Some(info) = &info {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                label(ui, "Source");
                for key in &info.sources {
                    let source = format::source(key);
                    widgets::truncated(
                        ui,
                        widgets::mono(source.path.unwrap_or(source.line), Tokens::CAPTION),
                    );
                }
            });
        }
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            label(ui, "Display name");
            let width = ui.available_width();
            widgets::text_field(
                ui,
                egui::Id::new("edit-name"),
                &mut draft.name,
                "App name",
                width,
            );
        });
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            label(ui, "Category");
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(Tokens::CONTROL_GAP, Tokens::CONTROL_GAP);
                let colors = Tokens::get(ui);
                for category in Category::ALL {
                    if widgets::radio_chip(
                        ui,
                        category.label(),
                        colors.category(category),
                        draft.category == category,
                    )
                    .clicked()
                    {
                        draft.category = category;
                    }
                }
            });
        });
        // The app's color on the Timeline: picked here, or its automatic one.
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            label(ui, "Timeline color");
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = Tokens::CONTROL_GAP;
                let automatic = self
                    .prefs
                    .automatic_app_color(&draft.key)
                    .to_srgba_unmultiplied();
                let mut rgba = draft.color.unwrap_or(automatic);
                let field = widgets::color_field(
                    ui,
                    egui::Id::new(("edit-color", &draft.key)),
                    "Timeline color",
                    &mut rgba,
                    draft.picker_open,
                );
                draft.picker_open = field.open;
                if field.changed {
                    draft.color = Some(rgba);
                }
                if draft.color.is_some()
                    && ui
                        .add(Button::new("Automatic", ButtonKind::Ghost).small())
                        .on_hover_text("Back to the color the Timeline gives it")
                        .clicked()
                {
                    draft.color = None;
                    draft.picker_open = false;
                }
            });
        });
        let automatic = info.as_ref().and_then(|info| info.automatic.clone());
        if let (Some((name, category)), Some(original)) = (&automatic, &original)
            && (name != &original.0 || *category != original.1)
            && self.recorder_can(tempora::model::CAPABILITY_RESET_APP)
        {
            let mut reset = false;
            ui.horizontal(|ui| {
                let colors = Tokens::get(ui);
                ui.label(widgets::text(
                    format!("Automatic: {name} · {}", category.label()),
                    Tokens::CAPTION,
                    colors.fg_subtle,
                ));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    reset = ui
                        .add_enabled(
                            self.recorder_online() && !self.pending,
                            Button::new("Reset to automatic", ButtonKind::Ghost).small(),
                        )
                        .clicked();
                });
            });
            if reset {
                return Outcome::Commit(
                    ControlRequest::ResetApp {
                        key: draft.key.clone(),
                    },
                    "Reset to automatic",
                );
            }
        }
        let renamed = original.as_ref().is_none_or(|(name, category)| {
            name.trim() != draft.name.trim() || *category != draft.category
        });
        let recolored = draft.color != draft.original_color;
        // A new color alone is the dashboard's own, so it saves without the recorder.
        let ready = !draft.name.trim().is_empty()
            && (recolored || renamed)
            && (!renamed || (self.recorder_online() && !self.pending));
        match widgets::dialog_footer(
            ui,
            Button::new("Save", ButtonKind::Primary),
            ready,
            "You can undo this.",
        ) {
            Some(DialogAction::Confirm) => Outcome::Edited {
                key: draft.key.clone(),
                color: draft.color,
                request: renamed.then(|| ControlRequest::EditApp {
                    key: draft.key.clone(),
                    name: draft.name.trim().to_owned(),
                    category: draft.category,
                }),
            },
            Some(DialogAction::Cancel) => Outcome::Close,
            None => Outcome::Keep,
        }
    }

    fn delete_body(&self, ui: &mut Ui, draft: &mut DeleteDraft) -> Outcome {
        let colors = Tokens::get(ui);
        if draft.rechecked {
            widgets::banner(
                ui,
                widgets::BannerKind::Info,
                "Activity changed since the preview",
                "Review the updated numbers before deleting.",
                &[],
            );
        }
        let mut sessions = None;
        match &draft.preview {
            None => {
                ui.spinner();
            }
            Some(Err(error)) => {
                widgets::banner(
                    ui,
                    widgets::BannerKind::Error,
                    "Couldn't prepare the preview",
                    error,
                    &[],
                );
            }
            Some(Ok(preview)) => {
                sessions = Some(preview.sessions);
                let count = match preview.sessions {
                    1 => "1 session".to_owned(),
                    count => format!("{count} sessions"),
                };
                let dates = format::dates_span(
                    preview
                        .first_ms
                        .and_then(|ms| format::local_date(ms, self.zone)),
                    preview
                        .last_ms
                        .and_then(|ms| format::local_date(ms, self.zone)),
                );
                let span = dates
                    .map(|dates| format!(" from {dates}"))
                    .unwrap_or_default();
                let focused = format::duration(preview.focused_ms);
                let summary = match &draft.key {
                    Some(_) => format!(
                        "This permanently deletes {count} of {}{span} ({focused} of focused time). This can't be undone.",
                        preview.name
                    ),
                    None => format!(
                        "This permanently deletes all {count} recorded{span} ({focused} of focused time), for every app. This can't be undone."
                    ),
                };
                ui.add(egui::Label::new(widgets::text(summary, Tokens::BODY, colors.fg)).wrap());
                // Only a long history shows a pattern worth drawing.
                if let Some(days) = preview.days.as_ref().filter(|days| days.len() >= 21) {
                    let active = days.iter().filter(|(_, ms)| *ms > 0).count();
                    widgets::heat_strip(
                        ui,
                        days,
                        &format!("Activity on {active} of {} days", days.len()),
                    );
                }
                if draft.key.is_some() {
                    ui.label(widgets::text(
                        format!(
                            "Want to keep the history? Stop tracking {} instead to stop recording it.",
                            preview.name
                        ),
                        Tokens::CAPTION,
                        colors.fg_subtle,
                    ));
                }
            }
        }
        let confirm_label = match sessions {
            Some(1) => "Delete 1 session".to_owned(),
            Some(count) if count > 0 => format!("Delete {count} sessions"),
            _ => "Delete history".to_owned(),
        };
        let ready = self.recorder_online() && !self.pending && matches!(draft.preview, Some(Ok(_)));
        match widgets::dialog_footer(
            ui,
            Button::new(&confirm_label, ButtonKind::Danger),
            ready,
            "",
        ) {
            Some(DialogAction::Confirm) if draft.version != self.data_version => Outcome::Recheck,
            Some(DialogAction::Confirm) => Outcome::Commit(
                ControlRequest::DeleteHistory {
                    key: draft.key.clone(),
                },
                "History deleted",
            ),
            Some(DialogAction::Cancel) => Outcome::Close,
            None => Outcome::Keep,
        }
    }

    fn delete_many_body(&self, ui: &mut Ui, apps: &[(String, String)]) -> Outcome {
        let colors = Tokens::get(ui);
        let mut names: Vec<&str> = apps.iter().take(4).map(|(_, name)| name.as_str()).collect();
        let more = apps.len().saturating_sub(4);
        let more = if more > 0 {
            format!(" and {more} more")
        } else {
            String::new()
        };
        names.dedup();
        ui.add(
            egui::Label::new(widgets::text(
                format!(
                    "This permanently deletes everything recorded for {}{more}. This can't be undone.",
                    names.join(", ")
                ),
                Tokens::BODY,
                colors.fg,
            ))
            .wrap(),
        );
        ui.label(widgets::text(
            "Want to keep the history? Stop tracking them instead to stop recording them.",
            Tokens::CAPTION,
            colors.fg_subtle,
        ));
        let label = format!("Delete {} apps' history", apps.len());
        let ready = self.recorder_online() && !self.pending;
        match widgets::dialog_footer(ui, Button::new(&label, ButtonKind::Danger), ready, "") {
            Some(DialogAction::Confirm) => Outcome::CommitBatch(
                apps.iter()
                    .map(|(key, _)| ControlRequest::DeleteHistory {
                        key: Some(key.clone()),
                    })
                    .collect(),
                format!("History of {} apps deleted", apps.len()),
            ),
            Some(DialogAction::Cancel) => Outcome::Close,
            None => Outcome::Keep,
        }
    }

    /// A grid of the set's colors. Changes apply at once, so the page behind shows them.
    fn colors_body(&mut self, ui: &mut Ui, draft: &mut ColorsDraft) -> Outcome {
        let (text, customized) = match draft.set {
            ColorSet::Theme => (
                "The colors of the Custom theme. Hover a color for what it paints.",
                self.prefs
                    .custom_theme
                    .is_some_and(|custom| custom != ThemeColors::DEFAULT),
            ),
            ColorSet::Categories => (
                "Used for categories in charts, tags and app icons, in every theme.",
                !self.prefs.category_colors.is_empty(),
            ),
        };
        description(ui, text);
        let mut changed = false;
        match draft.set {
            ColorSet::Theme => {
                let custom = self.prefs.custom_theme.get_or_insert(ThemeColors::DEFAULT);
                // Showing Controls fills in its derived color; it stays unset unless edited.
                let controls_unset = custom.controls.is_none();
                let items: Vec<(&'static str, &'static str, &mut [u8; 4])> =
                    custom.fields().into_iter().collect();
                let edited = widgets::color_grid(ui, &mut draft.open, "custom-theme", items);
                if controls_unset && !edited.contains(&"Controls") {
                    custom.controls = None;
                }
                changed |= !edited.is_empty();
            }
            ColorSet::Categories => {
                let dark = ui.visuals().dark_mode;
                let mut rgbas: Vec<[u8; 4]> = Category::ALL
                    .iter()
                    .map(|category| {
                        self.prefs
                            .category_colors
                            .get(category)
                            .copied()
                            .unwrap_or_else(|| {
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
                for title in widgets::color_grid(ui, &mut draft.open, "category-color", items) {
                    if let Some(index) = Category::ALL.iter().position(|c| c.label() == title) {
                        self.prefs
                            .category_colors
                            .insert(Category::ALL[index], rgbas[index]);
                        changed = true;
                    }
                }
            }
        }
        let (mut reset, mut done) = (false, false);
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = Tokens::CONTROL_GAP;
                done = ui.add(Button::new("Done", ButtonKind::Primary)).clicked();
                if customized
                    && ui
                        .add(Button::new("Reset", ButtonKind::Ghost))
                        .on_hover_text(match draft.set {
                            ColorSet::Theme => "Back to Dark's colors",
                            ColorSet::Categories => "Back to the theme's colors",
                        })
                        .clicked()
                {
                    reset = true;
                }
            });
        });
        if reset {
            match draft.set {
                ColorSet::Theme => self.prefs.custom_theme = Some(ThemeColors::DEFAULT),
                ColorSet::Categories => self.prefs.category_colors.clear(),
            }
            changed = true;
        }
        if changed {
            self.prefs.apply(ui.ctx());
        }
        if done { Outcome::Close } else { Outcome::Keep }
    }
}
