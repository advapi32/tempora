use chrono::Weekday;
use eframe::egui::Context;
use serde::{Deserialize, Serialize};

use super::theme::{self, ThemeChoice, ThemeColors};

const STORAGE_KEY: &str = "dashboard_preferences";

#[derive(Deserialize, Serialize)]
#[serde(default)]
pub(super) struct Preferences {
    pub appearance: ThemeChoice,
    /// The custom theme's colors, kept while another theme is chosen. Empty until Custom is
    /// first chosen, which starts it from the theme in use then.
    pub custom_theme: Option<ThemeColors>,
    pub week_start: Weekday,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            appearance: ThemeChoice::System,
            custom_theme: None,
            week_start: Weekday::Mon,
        }
    }
}

impl Preferences {
    pub fn load(storage: Option<&dyn eframe::Storage>) -> Self {
        storage
            .and_then(|storage| eframe::get_value(storage, STORAGE_KEY))
            .unwrap_or_default()
    }

    pub fn apply(&self, ctx: &Context) {
        let custom = self.custom_theme.unwrap_or(ThemeColors::DEFAULT);
        theme::apply(ctx, self.appearance, &custom);
    }

    /// Chooses `choice`. Choosing Custom for the first time starts it from the colors of the
    /// theme in use.
    pub fn choose_theme(&mut self, ctx: &Context, choice: ThemeChoice) {
        if choice == ThemeChoice::Custom && self.custom_theme.is_none() {
            let dark = ctx.theme() == eframe::egui::Theme::Dark;
            self.custom_theme = Some(self.appearance.colors(dark, &ThemeColors::DEFAULT));
        }
        self.appearance = choice;
        self.apply(ctx);
    }

    pub fn save(&self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, STORAGE_KEY, self);
    }
}
