use std::sync::{Arc, LazyLock};

use eframe::egui::{
    self, Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Id,
    RichText, Stroke, ThemePreference, Ui, emath::GuiRounding, epaint::FontColorTransferFunction,
    style::ScrollStyle,
};
use serde::{Deserialize, Serialize};
use tempora::model::Category;

const fn rgb(value: u32) -> Color32 {
    Color32::from_rgb((value >> 16) as u8, (value >> 8) as u8, value as u8)
}

/// A palette in use. Built-in palettes are shared; a custom one is rebuilt when it changes.
pub(super) type Palette = Arc<Tokens>;

#[derive(Clone)]
pub(super) struct Tokens {
    pub bg: Color32,
    pub card: Color32,
    pub popover: Color32,
    pub border: Color32,
    pub muted: Color32,
    pub hover: Color32,
    /// Hover fill of an unselected option inside a `muted` group (nav, segmented
    /// controls), one step past `muted` so it shows against the group. In light mode the
    /// step stays smaller than the selected chip's, so hover never outweighs the selection.
    pub group_hover: Color32,
    /// Fill of outlined controls (secondary buttons, inputs). In dark mode a faint white
    /// overlay, so a control reads slightly lighter than the surface it sits on.
    pub control: Color32,
    /// The track behind segmented controls, and a switch that is off.
    pub track: Color32,
    pub control_hover: Color32,
    pub fg: Color32,
    pub fg_muted: Color32,
    pub fg_subtle: Color32,
    pub primary: Color32,
    pub primary_fg: Color32,
    pub focus: Color32,
    pub ok: Color32,
    pub warn: Color32,
    pub bad: Color32,
    pub chart_grid: Color32,
    pub gap_hatch: Color32,
    pub scroll_thumb: Color32,
    pub scroll_thumb_hover: Color32,
    /// Popovers, menus, dialogs and toasts.
    pub shadow: egui::Shadow,
    /// The selected option of a segmented control or the nav.
    pub raised: egui::Shadow,
    categories: CategoryColors,
}

/// One color per category. Each was chosen to stay apart from its neighbours in
/// `Category::ALL` for colour-blind viewers, so check them again after reordering it.
#[derive(Clone)]
struct CategoryColors {
    games: Color32,
    browsers: Color32,
    communication: Color32,
    media: Color32,
    productivity: Color32,
    development: Color32,
    creative: Color32,
    utilities: Color32,
    other: Color32,
}

impl CategoryColors {
    fn set(&mut self, category: Category, value: Color32) {
        let slot = match category {
            Category::Games => &mut self.games,
            Category::Browsers => &mut self.browsers,
            Category::Communication => &mut self.communication,
            Category::Media => &mut self.media,
            Category::Productivity => &mut self.productivity,
            Category::Development => &mut self.development,
            Category::Creative => &mut self.creative,
            Category::Utilities => &mut self.utilities,
            Category::Other => &mut self.other,
        };
        *slot = value;
    }
}

const DARK: Tokens = Tokens {
    bg: rgb(0x09090b),
    card: rgb(0x0f0f11),
    popover: rgb(0x141417),
    border: rgb(0x27272a),
    muted: rgb(0x1a1a1d),
    hover: rgb(0x1c1c20),
    group_hover: rgb(0x2a2a2e),
    control: Color32::from_rgba_premultiplied(12, 12, 12, 12),
    track: rgb(0x1a1a1d),
    control_hover: Color32::from_rgba_premultiplied(20, 20, 20, 20),
    fg: rgb(0xfafafa),
    fg_muted: rgb(0xa1a1aa),
    fg_subtle: rgb(0x8d8d96),
    primary: rgb(0xfafafa),
    primary_fg: rgb(0x18181b),
    focus: rgb(0x71717a),
    ok: rgb(0x22c55e),
    warn: rgb(0xf59e0b),
    bad: rgb(0xf87171),
    chart_grid: rgb(0x1d1d21),
    gap_hatch: rgb(0x45454d),
    scroll_thumb: rgb(0x3f3f46),
    scroll_thumb_hover: rgb(0x52525b),
    shadow: shadow([0, 8], 24, 128),
    raised: shadow([0, 1], 2, 80),
    categories: CategoryColors {
        games: rgb(0x338ced),
        browsers: rgb(0xe76624),
        media: rgb(0x00a888),
        productivity: rgb(0xd28e05),
        communication: rgb(0xe24d8b),
        development: rgb(0x0aac23),
        creative: rgb(0x9887ef),
        utilities: rgb(0xeb6263),
        other: rgb(0x71717a),
    },
};

const LIGHT: Tokens = Tokens {
    bg: rgb(0xfafafa),
    card: rgb(0xffffff),
    popover: rgb(0xffffff),
    border: rgb(0xe4e4e7),
    muted: rgb(0xf4f4f5),
    hover: rgb(0xf4f4f5),
    group_hover: rgb(0xebebed),
    control: rgb(0xffffff),
    track: rgb(0xf4f4f5),
    control_hover: rgb(0xf4f4f5),
    fg: rgb(0x09090b),
    fg_muted: rgb(0x52525b),
    fg_subtle: rgb(0x6b6b74),
    primary: rgb(0x18181b),
    primary_fg: rgb(0xfafafa),
    focus: rgb(0xa1a1aa),
    ok: rgb(0x16a34a),
    warn: rgb(0xb45309),
    bad: rgb(0xdc2626),
    chart_grid: rgb(0xefeff1),
    gap_hatch: rgb(0xd4d4d8),
    scroll_thumb: rgb(0xd4d4d8),
    scroll_thumb_hover: rgb(0xa1a1aa),
    // Close to shadcn's shadow-md and shadow-sm: soft and short, so light surfaces
    // keep their edge from the border rather than from a dark halo.
    shadow: shadow([0, 4], 12, 20),
    raised: shadow([0, 1], 3, 22),
    // Some of these sit below 3:1 against white; the chart's table view carries the values.
    categories: CategoryColors {
        games: rgb(0x257de0),
        browsers: rgb(0xf47230),
        media: rgb(0x00b894),
        productivity: rgb(0xf2a600),
        communication: rgb(0xee7fac),
        development: rgb(0x008a17),
        creative: rgb(0x6a4ce2),
        utilities: rgb(0xec4647),
        other: rgb(0x71717a),
    },
};

const fn shadow(offset: [i8; 2], blur: u8, alpha: u8) -> egui::Shadow {
    egui::Shadow {
        offset,
        blur,
        spread: 0,
        color: Color32::from_black_alpha(alpha),
    }
}

/// The dashboard's theme, as Settings lists them. System, Light and Dark keep the names the
/// earlier light or dark preference was saved under, so a saved choice still loads.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq, Hash)]
pub(super) enum ThemeChoice {
    #[default]
    System,
    Dark,
    Light,
    Tidepool,
    Porcelain,
    Afterglow,
    Midnight,
    Mocha,
    Paper,
    Custom,
}

impl ThemeChoice {
    pub const ALL: [Self; 10] = [
        Self::System,
        Self::Dark,
        Self::Light,
        Self::Tidepool,
        Self::Porcelain,
        Self::Afterglow,
        Self::Midnight,
        Self::Mocha,
        Self::Paper,
        Self::Custom,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Tidepool => "Tidepool",
            Self::Porcelain => "Porcelain",
            Self::Afterglow => "Afterglow",
            Self::Light => "Light",
            Self::Dark => "Dark",
            Self::Midnight => "Midnight",
            Self::Mocha => "Mocha",
            Self::Paper => "Paper",
            Self::Custom => "Custom",
        }
    }

    /// The colors this theme is built from. System has none of its own; it takes Dark's or
    /// Light's, and Custom takes the saved custom colors.
    pub fn colors(self, dark: bool, custom: &ThemeColors) -> ThemeColors {
        match self {
            Self::System if dark => DARK_COLORS,
            Self::System => LIGHT_COLORS,
            Self::Porcelain => PORCELAIN,
            Self::Tidepool => TIDEPOOL,
            Self::Afterglow => AFTERGLOW,
            Self::Light => LIGHT_COLORS,
            Self::Dark => DARK_COLORS,
            Self::Midnight => MIDNIGHT,
            Self::Mocha => MOCHA,
            Self::Paper => PAPER,
            Self::Custom => *custom,
        }
    }
}

/// The colors a theme sets, as unmultiplied sRGB with alpha. The rest of its palette is
/// derived from them by [`Tokens::from_colors`].
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(super) struct ThemeColors {
    pub background: [u8; 4],
    pub surface: [u8; 4],
    pub border: [u8; 4],
    pub text: [u8; 4],
    pub secondary_text: [u8; 4],
    pub accent: [u8; 4],
    /// Buttons, fields, segmented controls and switches that are off. Unset, they are
    /// derived from the cards and text, as in every built-in theme.
    #[serde(default)]
    pub controls: Option<[u8; 4]>,
}

impl ThemeColors {
    /// The custom colors before any are saved: Dark's.
    pub const DEFAULT: Self = DARK_COLORS;

    /// What the track behind segmented controls shows while Controls is unset: a small step
    /// from the cards toward the text.
    fn derived_track(&self) -> [u8; 4] {
        let dark = luminance(self.background) < luminance(self.text);
        mix(self.surface, self.text, if dark { 0.05 } else { 0.04 })
    }

    /// Each color with what it paints, in the order Settings lists them.
    pub fn fields(&mut self) -> [(&'static str, &'static str, &mut [u8; 4]); 7] {
        // Controls start from what they show while unset, so editing begins from the
        // theme's look.
        let derived = self.derived_track();
        [
            (
                "Background",
                "The page behind the cards.",
                &mut self.background,
            ),
            ("Cards", "Cards, menus and dialogs.", &mut self.surface),
            ("Borders", "Outlines and separators.", &mut self.border),
            ("Text", "Titles and values.", &mut self.text),
            (
                "Secondary text",
                "Descriptions and labels.",
                &mut self.secondary_text,
            ),
            (
                "Accent",
                "Primary buttons, checkboxes and switches.",
                &mut self.accent,
            ),
            (
                "Controls",
                "Buttons, fields, tabs and switches that are off.",
                self.controls.get_or_insert(derived),
            ),
        ]
    }
}

const fn opaque(value: u32) -> [u8; 4] {
    [(value >> 16) as u8, (value >> 8) as u8, value as u8, 255]
}

/// Dark's and Light's own colors, so a custom theme can start from them.
const DARK_COLORS: ThemeColors = ThemeColors {
    background: opaque(0x09090b),
    surface: opaque(0x0f0f11),
    border: opaque(0x27272a),
    text: opaque(0xfafafa),
    secondary_text: opaque(0xa1a1aa),
    accent: opaque(0xfafafa),
    controls: None,
};

const LIGHT_COLORS: ThemeColors = ThemeColors {
    background: opaque(0xfafafa),
    surface: opaque(0xffffff),
    border: opaque(0xe4e4e7),
    text: opaque(0x09090b),
    secondary_text: opaque(0x52525b),
    accent: opaque(0x18181b),
    controls: None,
};

const TIDEPOOL: ThemeColors = ThemeColors {
    background: opaque(0x101b1d),
    surface: opaque(0x19272a),
    border: opaque(0x33464a),
    text: opaque(0xedf5f2),
    secondary_text: opaque(0xaabdb9),
    accent: opaque(0x79ddc2),
    controls: None,
};

const PORCELAIN: ThemeColors = ThemeColors {
    background: opaque(0xf1f0ec),
    surface: opaque(0xfdfcf9),
    border: opaque(0xd8d8d2),
    text: opaque(0x232631),
    secondary_text: opaque(0x555b67),
    accent: opaque(0x3d50c8),
    controls: None,
};

const AFTERGLOW: ThemeColors = ThemeColors {
    background: opaque(0x1d171d),
    surface: opaque(0x2b222b),
    border: opaque(0x493847),
    text: opaque(0xfaeff3),
    secondary_text: opaque(0xc4adbc),
    accent: opaque(0xffad88),
    controls: None,
};

/// Deep blue-slate with a periwinkle accent.
const MIDNIGHT: ThemeColors = ThemeColors {
    background: opaque(0x0b1020),
    surface: opaque(0x11172a),
    border: opaque(0x232c45),
    text: opaque(0xe6eaf5),
    secondary_text: opaque(0x9aa4bf),
    accent: opaque(0x8aa4ff),
    controls: None,
};

/// Warm espresso browns with a caramel accent.
const MOCHA: ThemeColors = ThemeColors {
    background: opaque(0x14110f),
    surface: opaque(0x1b1714),
    border: opaque(0x322b25),
    text: opaque(0xf3ece4),
    secondary_text: opaque(0xb8ab9d),
    accent: opaque(0xe8a66f),
    controls: None,
};

/// Warm off-white paper with a terracotta accent.
const PAPER: ThemeColors = ThemeColors {
    background: opaque(0xf5f2eb),
    surface: opaque(0xfffdf8),
    border: opaque(0xe3dccf),
    text: opaque(0x1f1b16),
    secondary_text: opaque(0x5c5448),
    accent: opaque(0xb0502b),
    controls: None,
};

/// The palettes for egui's light and dark visuals.
#[derive(Clone)]
struct Palettes {
    dark: Palette,
    light: Palette,
}

static BUILT_IN: LazyLock<Palettes> = LazyLock::new(|| Palettes {
    dark: Arc::new(DARK),
    light: Arc::new(LIGHT),
});

fn palettes_id() -> Id {
    Id::new("theme-palettes")
}

fn active(ctx: &Context, dark: bool) -> Palette {
    let palettes = ctx.data(|data| data.get_temp::<Palettes>(palettes_id()));
    let palettes = palettes.as_ref().unwrap_or(&BUILT_IN);
    if dark {
        palettes.dark.clone()
    } else {
        palettes.light.clone()
    }
}

/// Makes `choice` the dashboard's theme; Custom uses `custom`. A theme built on a dark
/// background shows as egui's dark visuals, and one built on a light background as its light
/// visuals; System follows Windows between Dark and Light.
pub(super) fn apply(
    ctx: &Context,
    choice: ThemeChoice,
    custom: &ThemeColors,
    categories: &std::collections::BTreeMap<Category, [u8; 4]>,
) {
    let mut palettes = BUILT_IN.clone();
    let preference = match choice {
        ThemeChoice::System => ThemePreference::System,
        ThemeChoice::Light => ThemePreference::Light,
        ThemeChoice::Dark => ThemePreference::Dark,
        _ => {
            let (tokens, dark) = Tokens::from_colors(&choice.colors(true, custom));
            if dark {
                palettes.dark = Arc::new(tokens);
                ThemePreference::Dark
            } else {
                palettes.light = Arc::new(tokens);
                ThemePreference::Light
            }
        }
    };
    // Chosen category colors replace the theme's in both palettes.
    if !categories.is_empty() {
        for palette in [&mut palettes.light, &mut palettes.dark] {
            let mut tokens = (**palette).clone();
            for (category, rgba) in categories {
                tokens.categories.set(*category, color(*rgba));
            }
            *palette = Arc::new(tokens);
        }
    }
    for (theme, tokens) in [
        (egui::Theme::Light, &palettes.light),
        (egui::Theme::Dark, &palettes.dark),
    ] {
        ctx.style_mut_of(theme, |style| style.visuals = visuals(theme, tokens));
    }
    ctx.data_mut(|data| data.insert_temp(palettes_id(), palettes));
    ctx.set_theme(preference);
    ctx.request_repaint();
}

fn color(rgba: [u8; 4]) -> Color32 {
    let [r, g, b, a] = rgba;
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

/// `from` moved toward `to` by `amount`, channel by channel, alpha included.
fn mix(from: [u8; 4], to: [u8; 4], amount: f32) -> [u8; 4] {
    std::array::from_fn(|index| {
        let (from, to) = (f32::from(from[index]), f32::from(to[index]));
        (from + (to - from) * amount).round() as u8
    })
}

/// `color` drawn over the opaque `under`.
fn over(color: [u8; 4], under: [u8; 4]) -> [u8; 4] {
    let mut seen = mix(under, color, f32::from(color[3]) / 255.0);
    seen[3] = 255;
    seen
}

/// WCAG relative luminance of an sRGB color, ignoring alpha.
pub(super) fn luminance(rgba: [u8; 4]) -> f32 {
    let channel = |value: u8| {
        let value = f32::from(value) / 255.0;
        if value <= 0.040_45 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(rgba[0]) + 0.7152 * channel(rgba[1]) + 0.0722 * channel(rgba[2])
}

/// WCAG contrast ratio between two colors, from 1 to 21.
pub(super) fn contrast(a: [u8; 4], b: [u8; 4]) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

impl Tokens {
    /// A full palette from a theme's colors, and whether it is a dark theme: one whose
    /// background is darker than its text. Hovers, fills and grid lines are steps from the
    /// surface toward the text; status and category colors come from Dark or Light, which are
    /// tuned for contrast and colour-blind viewers. Dark's and Light's own colors give back
    /// palettes within a few levels of the hand-tuned ones.
    pub(super) fn from_colors(colors: &ThemeColors) -> (Self, bool) {
        let ThemeColors {
            background,
            surface,
            border,
            text,
            secondary_text,
            accent,
            controls,
        } = *colors;
        let dark = luminance(background) < luminance(text);
        let base = if dark { &DARK } else { &LIGHT };
        let step = |amount: f32| color(mix(surface, text, amount));
        let pick = |dark_amount: f32, light_amount: f32| {
            step(if dark { dark_amount } else { light_amount })
        };
        // Outlined controls in a dark theme are a faint overlay of the text color, so they
        // read slightly lighter than whatever they sit on.
        let overlay = |alpha: u8| Color32::from_rgba_unmultiplied(text[0], text[1], text[2], alpha);
        // The accent's label is opaque, the background's or the text's color, whichever stands
        // out more against the accent as it shows: on a card, on the page, on the window's
        // black.
        let page = over(background, [0, 0, 0, 255]);
        let card = over(surface, page);
        let shown = over(accent, card);
        let label = over(text, card);
        let primary_fg = if contrast(shown, page) >= contrast(shown, label) {
            page
        } else {
            label
        };
        let tokens = Self {
            bg: color(background),
            card: color(surface),
            popover: pick(0.03, 0.0),
            border: color(border),
            muted: pick(0.05, 0.04),
            hover: pick(0.06, 0.04),
            // One step past the track, so a hovered option shows against it.
            group_hover: match controls {
                Some(fill) => color(mix(over(fill, card), text, 0.08)),
                None => pick(0.12, 0.08),
            },
            control: match controls {
                Some(fill) => color(fill),
                None if dark => overlay(12),
                None => color(surface),
            },
            control_hover: match controls {
                Some(fill) => color(mix(over(fill, card), text, 0.06)),
                None if dark => overlay(20),
                None => step(0.04),
            },
            track: match controls {
                Some(fill) => color(over(fill, card)),
                None => color(colors.derived_track()),
            },
            fg: color(text),
            fg_muted: color(secondary_text),
            fg_subtle: color(mix(secondary_text, surface, 0.14)),
            primary: color(accent),
            primary_fg: color(primary_fg),
            focus: color(mix(secondary_text, surface, if dark { 0.33 } else { 0.46 })),
            ok: base.ok,
            warn: base.warn,
            bad: base.bad,
            chart_grid: step(0.06),
            gap_hatch: pick(0.23, 0.17),
            scroll_thumb: pick(0.2, 0.17),
            scroll_thumb_hover: pick(0.28, 0.38),
            shadow: base.shadow,
            raised: base.raised,
            categories: base.categories.clone(),
        };
        (tokens, dark)
    }
}

impl Tokens {
    pub const WINDOW_MIN: [f32; 2] = [1100.0, 720.0];
    pub const CONTENT_MAX: f32 = 1440.0;
    pub const WIDE_CONTENT: f32 = 1280.0;
    pub const PAGE_PADDING: i8 = 32;
    pub const CARD_PADDING: i8 = 16;
    pub const GRID_GAP: f32 = 16.0;
    pub const CONTROL_GAP: f32 = 8.0;
    pub const CONTROL_HEIGHT: f32 = 36.0;
    pub const SMALL_HEIGHT: f32 = 32.0;
    pub const CONTROL_PADDING: f32 = 14.0;
    pub const CONTROL_RADIUS: u8 = 8;
    pub const CARD_RADIUS: u8 = 12;
    pub const DIALOG_RADIUS: u8 = 14;
    pub const POPOVER_RADIUS: u8 = 10;
    pub const TAG_RADIUS: u8 = 6;
    pub const SEGMENT_RADIUS: u8 = 7;
    pub const ICON_SIZE: f32 = 16.0;
    pub const BODY: f32 = 14.0;
    pub const SECONDARY: f32 = 13.0;
    pub const CAPTION: f32 = 12.0;
    pub const MICRO: f32 = 11.0;
    pub const SECTION: f32 = 15.0;
    pub const DIALOG_TITLE: f32 = 17.0;
    pub const PAGE_TITLE: f32 = 26.0;
    pub const KPI: f32 = 28.0;
    pub const DANGER: Color32 = rgb(0xdc2626);
    pub const DANGER_HOVER: Color32 = rgb(0xb91c1c);
    /// The Day page's colors for the five apps with the most focused time, by rank.
    pub const APP_PALETTE: [Color32; 5] = [
        rgb(0x3b82f6),
        rgb(0xf97316),
        rgb(0x8b5cf6),
        rgb(0xec4899),
        rgb(0x14b8a6),
    ];
    /// Every other app on the Day page.
    pub const APP_OTHER: Color32 = rgb(0x71717a);

    /// The palette of the theme in use, for this UI's light or dark visuals.
    pub fn get(ui: &Ui) -> Palette {
        active(ui.ctx(), ui.visuals().dark_mode)
    }

    /// The palette of the theme in use, for the context's current visuals.
    pub fn of(ctx: &Context) -> Palette {
        active(ctx, ctx.global_style().visuals.dark_mode)
    }

    /// The built-in Dark or Light palette, whatever theme is in use.
    pub fn for_dark(dark: bool) -> &'static Self {
        if dark { &DARK } else { &LIGHT }
    }

    pub fn category(&self, category: Category) -> Color32 {
        let colors = &self.categories;
        match category {
            Category::Games => colors.games,
            Category::Browsers => colors.browsers,
            Category::Communication => colors.communication,
            Category::Media => colors.media,
            Category::Productivity => colors.productivity,
            Category::Development => colors.development,
            Category::Creative => colors.creative,
            Category::Utilities => colors.utilities,
            Category::Other => colors.other,
        }
    }

    pub fn medium(size: f32) -> FontId {
        FontId::new(size, named("Geist Medium"))
    }

    pub fn semibold(size: f32) -> FontId {
        FontId::new(size, named("Geist Semibold"))
    }

    pub fn mono(size: f32) -> FontId {
        FontId::monospace(size)
    }

    pub fn mono_medium(size: f32) -> FontId {
        FontId::new(size, named("Geist Mono Medium"))
    }

    pub fn icon(size: f32) -> FontId {
        FontId::new(size, named("Phosphor"))
    }

    pub fn filled_icon(size: f32) -> FontId {
        FontId::new(size, named("Phosphor Fill"))
    }
}

fn named(name: &str) -> FontFamily {
    FontFamily::Name(name.into())
}

pub(super) fn snap<T: GuiRounding>(ui: &Ui, geometry: T) -> T {
    geometry.round_to_pixels(ui.ctx().pixels_per_point())
}

pub(super) fn setup(ctx: &Context) {
    // Set the startup options before the first layout so restored keyboard zoom cannot
    // rescale the first frame's viewport rectangle.
    ctx.options_mut(|options| {
        options.zoom_factor = 1.0;
        options.zoom_with_keyboard = false;
    });
    ctx.tessellation_options_mut(|options| {
        options.round_text_to_pixels = true;
        options.round_rects_to_pixels = true;
    });
    let mut fonts = FontDefinitions::default();
    for (name, family, fallback, bytes) in [
        (
            "Geist",
            FontFamily::Proportional,
            FontFamily::Proportional,
            include_bytes!("fonts/Geist-Regular.ttf").as_slice(),
        ),
        (
            "Geist Mono",
            FontFamily::Monospace,
            FontFamily::Monospace,
            include_bytes!("fonts/GeistMono-Regular.ttf").as_slice(),
        ),
        (
            "Geist Medium",
            named("Geist Medium"),
            FontFamily::Proportional,
            include_bytes!("fonts/Geist-Medium.ttf").as_slice(),
        ),
        (
            "Geist Semibold",
            named("Geist Semibold"),
            FontFamily::Proportional,
            include_bytes!("fonts/Geist-SemiBold.ttf").as_slice(),
        ),
        (
            "Geist Mono Medium",
            named("Geist Mono Medium"),
            FontFamily::Monospace,
            include_bytes!("fonts/GeistMono-Medium.ttf").as_slice(),
        ),
        (
            "Geist Mono Semibold",
            named("Geist Mono Semibold"),
            FontFamily::Monospace,
            include_bytes!("fonts/GeistMono-SemiBold.ttf").as_slice(),
        ),
    ] {
        let mut data = FontData::from_static(bytes);
        if fallback == FontFamily::Proportional {
            // Quarter-pixel glyph positions keep small proportional text evenly spaced.
            data.tweak.subpixel_binning = Some(true);
        }
        fonts.font_data.insert(name.into(), data.into());
        let fallbacks = fonts.families[&fallback].iter().cloned();
        let family_fonts = std::iter::once(name.into()).chain(fallbacks).collect();
        fonts.families.insert(family, family_fonts);
    }
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    fonts
        .families
        .insert(named("Phosphor"), vec!["phosphor".into()]);
    fonts.font_data.insert(
        "Phosphor Fill".into(),
        egui_phosphor::Variant::Fill.font_data().into(),
    );
    fonts
        .families
        .insert(named("Phosphor Fill"), vec!["Phosphor Fill".into()]);
    ctx.set_fonts(fonts);

    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        let colors = Tokens::for_dark(theme == egui::Theme::Dark);
        ctx.style_mut_of(theme, |style| {
            style.text_styles = [
                (egui::TextStyle::Heading, Tokens::semibold(Tokens::SECTION)),
                (egui::TextStyle::Body, FontId::proportional(Tokens::BODY)),
                (egui::TextStyle::Button, Tokens::medium(Tokens::SECONDARY)),
                (
                    egui::TextStyle::Small,
                    FontId::proportional(Tokens::CAPTION),
                ),
                (egui::TextStyle::Monospace, Tokens::mono(Tokens::SECONDARY)),
            ]
            .into();
            style.spacing.item_spacing = egui::vec2(Tokens::CONTROL_GAP, 12.0);
            style.spacing.interact_size =
                egui::vec2(Tokens::CONTROL_HEIGHT, Tokens::CONTROL_HEIGHT);
            style.spacing.button_padding = egui::vec2(Tokens::CONTROL_PADDING, 0.0);
            style.spacing.scroll = ScrollStyle {
                bar_width: 6.0,
                bar_inner_margin: 8.0,
                handle_min_length: 24.0,
                ..ScrollStyle::solid()
            };
            style.visuals = visuals(theme, colors);
        });
    }
}

fn visuals(theme: egui::Theme, colors: &Tokens) -> egui::Visuals {
    let mut visuals = theme.default_visuals();
    // Hint all glyphs. Proportional Geist opts into fractional positioning per face,
    // while the monospace, icon and fallback faces use whole pixels.
    visuals.text_options.font_hinting = true;
    visuals.text_options.subpixel_binning = false;
    visuals.text_options.color_transfer_function = match theme {
        egui::Theme::Light => FontColorTransferFunction::LIGHT_MODE_DEFAULT,
        egui::Theme::Dark => FontColorTransferFunction::DARK_MODE_DEFAULT,
    };
    visuals.panel_fill = colors.bg;
    visuals.window_fill = colors.popover;
    visuals.window_stroke = Stroke::new(1.0, colors.border);
    visuals.window_corner_radius = Tokens::DIALOG_RADIUS.into();
    visuals.menu_corner_radius = Tokens::POPOVER_RADIUS.into();
    visuals.window_shadow = colors.shadow;
    visuals.popup_shadow = colors.shadow;
    visuals.extreme_bg_color = colors.muted;
    visuals.faint_bg_color = colors.muted;
    visuals.code_bg_color = colors.muted;
    visuals.warn_fg_color = colors.warn;
    visuals.error_fg_color = colors.bad;
    visuals.selection.bg_fill = colors.muted;
    visuals.selection.stroke = Stroke::new(1.0, colors.focus);
    visuals.widgets.noninteractive.fg_stroke.color = colors.fg;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, colors.border);
    for (state, fill, border) in [
        (&mut visuals.widgets.inactive, colors.card, colors.border),
        (&mut visuals.widgets.hovered, colors.hover, colors.border),
        (&mut visuals.widgets.active, colors.muted, colors.focus),
        (&mut visuals.widgets.open, colors.muted, colors.focus),
    ] {
        state.corner_radius = CornerRadius::same(Tokens::CONTROL_RADIUS);
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.bg_stroke = Stroke::new(1.0, border);
        state.fg_stroke.color = colors.fg;
        state.expansion = 0.0;
    }
    visuals
}

pub(super) fn display(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(Tokens::semibold(size))
}

pub(super) fn heading(ui: &mut Ui, title: &str) {
    ui.add(egui::Label::new(display(title, Tokens::PAGE_TITLE)).truncate())
        .on_hover_text(title);
}

pub(super) fn section(ui: &mut Ui, title: &str) {
    ui.label(display(title, Tokens::SECTION));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rgba(color: Color32) -> [u8; 4] {
        color.to_srgba_unmultiplied()
    }

    /// Within 10 levels a channel. Dark's and Light's grays are zinc, which leans slightly
    /// blue in its middle steps; a mix between two neutral colors can't add that tint.
    fn close(derived: Color32, tuned: Color32, name: &str) {
        let (derived, tuned) = (rgba(derived), rgba(tuned));
        for (a, b) in derived.iter().zip(&tuned) {
            assert!(
                a.abs_diff(*b) <= 10,
                "{name}: derived {derived:?}, tuned {tuned:?}"
            );
        }
    }

    #[test]
    fn dark_and_light_colors_derive_their_hand_tuned_palettes() {
        for (colors, tuned, dark) in [(DARK_COLORS, &DARK, true), (LIGHT_COLORS, &LIGHT, false)] {
            let (derived, is_dark) = Tokens::from_colors(&colors);
            assert_eq!(is_dark, dark);
            for (name, a, b) in [
                ("bg", derived.bg, tuned.bg),
                ("card", derived.card, tuned.card),
                ("popover", derived.popover, tuned.popover),
                ("muted", derived.muted, tuned.muted),
                ("hover", derived.hover, tuned.hover),
                ("group_hover", derived.group_hover, tuned.group_hover),
                ("fg_subtle", derived.fg_subtle, tuned.fg_subtle),
                ("focus", derived.focus, tuned.focus),
                ("chart_grid", derived.chart_grid, tuned.chart_grid),
                ("gap_hatch", derived.gap_hatch, tuned.gap_hatch),
                ("scroll_thumb", derived.scroll_thumb, tuned.scroll_thumb),
                (
                    "scroll_thumb_hover",
                    derived.scroll_thumb_hover,
                    tuned.scroll_thumb_hover,
                ),
            ] {
                close(a, b, name);
            }
        }
    }

    #[test]
    fn built_in_themes_keep_text_and_buttons_readable() {
        for (name, colors, dark) in [
            ("Tidepool", TIDEPOOL, true),
            ("Porcelain", PORCELAIN, false),
            ("Afterglow", AFTERGLOW, true),
            ("Midnight", MIDNIGHT, true),
            ("Mocha", MOCHA, true),
            ("Paper", PAPER, false),
            ("Dark", DARK_COLORS, true),
            ("Light", LIGHT_COLORS, false),
        ] {
            let (tokens, is_dark) = Tokens::from_colors(&colors);
            assert_eq!(is_dark, dark, "{name}");
            let card = rgba(tokens.card);
            for (role, color, minimum) in [
                ("text", tokens.fg, 7.0),
                ("secondary text", tokens.fg_muted, 4.5),
                ("subtle text", tokens.fg_subtle, 4.5),
            ] {
                let ratio = contrast(rgba(color), card);
                assert!(ratio >= minimum, "{name} {role} on cards: {ratio:.2}");
            }
            let button = contrast(rgba(tokens.primary_fg), rgba(tokens.primary));
            assert!(button >= 4.5, "{name} accent button label: {button:.2}");
        }
    }

    fn frame(ctx: &Context) {
        ctx.run_ui(egui::RawInput::default(), |_| {})
            .textures_delta
            .clear();
    }

    #[test]
    fn accent_labels_stay_opaque_and_readable_over_a_transparent_page() {
        for background in [opaque(0x09090b), [9, 9, 11, 0], [9, 9, 11, 128]] {
            let (tokens, _) = Tokens::from_colors(&ThemeColors {
                background,
                ..DARK_COLORS
            });
            let label = rgba(tokens.primary_fg);
            assert_eq!(label[3], 255, "{background:?}");
            let ratio = contrast(label, rgba(tokens.primary));
            assert!(ratio >= 4.5, "{background:?}: {ratio:.2}");
        }
    }

    #[test]
    fn a_controls_color_paints_buttons_tracks_and_switches_and_unset_changes_nothing() {
        let (plain, _) = Tokens::from_colors(&MOCHA);
        assert_eq!(
            plain.track, plain.muted,
            "unset, the track is the muted fill as before"
        );
        let red = opaque(0x802020);
        let (tokens, _) = Tokens::from_colors(&ThemeColors {
            controls: Some(red),
            ..MOCHA
        });
        assert_eq!(tokens.track, color(red));
        assert_eq!(tokens.control, color(red));
        assert_ne!(
            tokens.group_hover, tokens.track,
            "a hovered option shows on the track"
        );
        assert_eq!(tokens.muted, plain.muted, "other fills are untouched");
        // A theme saved before Controls existed still loads, with them unset.
        let saved = r#"{"background":[9,9,11,255],"surface":[15,15,17,255],"border":[39,39,42,255],"text":[250,250,250,255],"secondary_text":[161,161,170,255],"accent":[250,250,250,255]}"#;
        let loaded: ThemeColors = serde_json::from_str(saved).unwrap();
        assert_eq!(loaded, DARK_COLORS);
    }

    #[test]
    fn switching_to_system_follows_windows_with_the_default_palettes() {
        let ctx = Context::default();
        setup(&ctx);
        apply(
            &ctx,
            ThemeChoice::Midnight,
            &ThemeColors::DEFAULT,
            &Default::default(),
        );
        frame(&ctx);
        assert_eq!(ctx.theme(), egui::Theme::Dark);
        assert_eq!(Tokens::of(&ctx).bg, color(MIDNIGHT.background));
        assert_eq!(
            ctx.style_of(egui::Theme::Dark).visuals.panel_fill,
            color(MIDNIGHT.background)
        );

        apply(
            &ctx,
            ThemeChoice::Paper,
            &ThemeColors::DEFAULT,
            &Default::default(),
        );
        frame(&ctx);
        assert_eq!(ctx.theme(), egui::Theme::Light);
        assert_eq!(Tokens::of(&ctx).bg, color(PAPER.background));

        let custom = ThemeColors {
            accent: opaque(0x00ff88),
            ..MOCHA
        };
        apply(&ctx, ThemeChoice::Custom, &custom, &Default::default());
        frame(&ctx);
        assert_eq!(Tokens::of(&ctx).primary, color(custom.accent));

        apply(&ctx, ThemeChoice::System, &custom, &Default::default());
        for (mode, expected) in [(egui::Theme::Light, &LIGHT), (egui::Theme::Dark, &DARK)] {
            let input = egui::RawInput {
                system_theme: Some(mode),
                ..Default::default()
            };
            ctx.run_ui(input, |_| {}).textures_delta.clear();
            assert_eq!(ctx.theme(), mode);
            assert_eq!(Tokens::of(&ctx).primary, expected.primary);
            assert_eq!(ctx.global_style().visuals.panel_fill, expected.bg);
        }
    }

    #[test]
    fn the_earlier_light_or_dark_preference_still_loads() {
        for (saved, choice) in [
            ("\"System\"", ThemeChoice::System),
            ("\"Light\"", ThemeChoice::Light),
            ("\"Dark\"", ThemeChoice::Dark),
        ] {
            assert_eq!(serde_json::from_str::<ThemeChoice>(saved).unwrap(), choice);
            let earlier: ThemePreference = serde_json::from_str(saved).unwrap();
            assert_eq!(serde_json::to_string(&earlier).unwrap(), saved);
        }
    }
}
