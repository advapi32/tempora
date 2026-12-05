use chrono::Weekday;
use eframe::egui::{Color32, Context};
use serde::{Deserialize, Serialize};
use tempora::model::Category;

use super::icon_color::{self, Tone};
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
    /// The tone each app's icon gives its Timeline color, `None` for an app whose icon is
    /// grey or missing. Kept so colors are known before icons load; an app not listed yet
    /// asks for its icon. (Replaces the first-come palette slots, which are now ignored.)
    pub icon_tones: std::collections::BTreeMap<String, Option<Tone>>,
    /// Colors picked for apps in Edit app, over the ones their icons give.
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
            icon_tones: std::collections::BTreeMap::new(),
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

    /// The color picked for an app in Edit app, if any.
    pub fn picked_app_color(&self, key: &str) -> Option<Color32> {
        self.picked_app_colors
            .get(key)
            .map(|&[r, g, b, a]| Color32::from_rgba_unmultiplied(r, g, b, a))
    }

    /// The color an app has when none is picked: its icon's, else grey. On a busy day the
    /// Timeline may shade it to keep it apart from a more-used app of a similar color.
    pub fn automatic_app_color(&self, key: &str) -> Color32 {
        self.icon_tones
            .get(key)
            .copied()
            .flatten()
            .map_or(Tokens::APP_OTHER, icon_color::lane_color)
    }

    pub fn save(&self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, STORAGE_KEY, self);
    }
}
