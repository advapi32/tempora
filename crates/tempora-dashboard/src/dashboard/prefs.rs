use chrono::Weekday;
use eframe::egui::{Color32, Context};
use serde::{Deserialize, Serialize};
use tempora::model::Category;

use super::theme::{self, ThemeChoice, ThemeColors, Tokens};

const STORAGE_KEY: &str = "dashboard_preferences";

#[derive(Deserialize, Serialize)]
#[serde(default)]
pub(super) struct Preferences {
    pub appearance: ThemeChoice,
    /// The custom theme's colors, kept while another theme is chosen. Empty until Custom is
    /// first chosen, which starts it from the theme in use then.
    pub custom_theme: Option<ThemeColors>,
    pub week_start: Weekday,
    /// Each app's slot in the Timeline's app palette, given once when the app is first seen in
    /// front and kept on every day. Apps beyond the palette have none.
    pub app_slots: std::collections::BTreeMap<String, usize>,
    /// Colors picked for apps in Edit app, over their palette slot.
    pub picked_app_colors: std::collections::BTreeMap<String, [u8; 4]>,
    /// Colors chosen for categories, over every theme's own. Categories not listed keep the
    /// theme's.
    pub category_colors: std::collections::BTreeMap<Category, [u8; 4]>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            appearance: ThemeChoice::System,
            custom_theme: None,
            week_start: Weekday::Mon,
            app_slots: std::collections::BTreeMap::new(),
            picked_app_colors: std::collections::BTreeMap::new(),
            category_colors: std::collections::BTreeMap::new(),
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
        theme::apply(ctx, self.appearance, &custom, &self.category_colors);
    }

    /// Chooses `choice`. Choosing Custom for the first time starts it from the colors of the
    /// theme in use.
    pub fn choose_theme(&mut self, ctx: &Context, choice: ThemeChoice) {
        if choice == ThemeChoice::Custom {
            self.custom_theme = Some(self.custom_colors(ctx));
        }
        self.appearance = choice;
        self.apply(ctx);
    }

    /// The custom colors: the saved ones, or before any are saved, those of the theme in use,
    /// which choosing Custom would start from.
    pub fn custom_colors(&self, ctx: &Context) -> ThemeColors {
        self.custom_theme.unwrap_or_else(|| {
            let dark = ctx.theme() == eframe::egui::Theme::Dark;
            self.appearance.colors(dark, &ThemeColors::DEFAULT)
        })
    }

    /// An app's Timeline color: the one picked for it, else its palette slot's. `None` for an
    /// app with neither, which the Timeline shows in grey.
    pub fn app_color(&self, key: &str) -> Option<Color32> {
        match self.picked_app_colors.get(key) {
            Some(&[r, g, b, a]) => Some(Color32::from_rgba_unmultiplied(r, g, b, a)),
            None => self
                .app_slots
                .get(key)
                .map(|slot| Tokens::APP_PALETTE[*slot]),
        }
    }

    /// The color an app has when none is picked: its palette slot's, else grey.
    pub fn automatic_app_color(&self, key: &str) -> Color32 {
        self.app_slots
            .get(key)
            .map_or(Tokens::APP_OTHER, |slot| Tokens::APP_PALETTE[*slot])
    }

    pub fn save(&self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, STORAGE_KEY, self);
    }
}
