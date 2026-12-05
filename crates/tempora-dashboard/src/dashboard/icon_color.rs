//! An app's color, derived from its icon: the hue most of its colorful pixels share, brought
//! to the lightness and vividness of the Timeline's palette so every app's color sits with the
//! others in both themes.
//!
//! Work is done in OKLab (Björn Ottosson's perceptual space), where keeping the hue while
//! changing lightness and chroma doesn't drift the color the way it does in HSL.

use eframe::egui::{Color32, ColorImage};
use serde::{Deserialize, Serialize};

/// The part of an icon's color the Timeline works from: its hue and how light it is. Small
/// enough to keep in the preferences, so colors are known before icons load.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
pub(super) struct Tone {
    /// OKLCH hue, in degrees.
    pub hue: f32,
    /// OKLab lightness, 0 to 1.
    pub lightness: f32,
}

/// What an icon says about its app's color.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct IconColor {
    /// OKLCH hue, in degrees.
    pub hue: f32,
    /// OKLab lightness (0 to 1) of the pixels that share that hue.
    pub lightness: f32,
    /// The average color of the pixels that share that hue, as drawn in the icon.
    pub raw: Color32,
    /// The share of the icon's visible pixels that are colorful at all.
    pub colorful: f32,
}

impl IconColor {
    pub fn tone(&self) -> Tone {
        Tone {
            hue: self.hue,
            lightness: self.lightness,
        }
    }
}

/// Hue bins the votes are counted in.
const BINS: usize = 36;
/// Pixels more transparent than this are the icon's background.
const MIN_ALPHA: u8 = 128;
/// Chroma below which a pixel counts as grey (white, black or a neutral).
const MIN_CHROMA: f32 = 0.05;
/// Below this share of colorful pixels the icon is essentially monochrome: no app color.
const MIN_COLORFUL: f32 = 0.12;
/// The Timeline palette's lightness and chroma, about those of its own colors (Tailwind's 500
/// shades). An icon of ordinary lightness gets the palette's lightness.
const LANE_LIGHTNESS: f32 = 0.66;
const LANE_CHROMA: f32 = 0.20;
/// The lightness of an ordinary icon's color.
const ICON_LIGHTNESS: f32 = 0.62;
/// How much of an icon's own lightness carries over: half. A navy icon gives a deep blue and
/// a sky-blue one a light blue, so apps sharing a hue still differ, but neither leaves the
/// palette's range.
const KEEP_LIGHTNESS: f32 = 0.5;
/// The lightness Timeline colors stay within: dark enough to show on a light page and light
/// enough on a dark one.
const MIN_LANE_LIGHTNESS: f32 = 0.52;
const MAX_LANE_LIGHTNESS: f32 = 0.80;
/// Yellows turn mustard at the palette's lightness, so near this hue colors are kept at least
/// `YELLOW_LIGHTNESS` light, easing off to the usual minimum `YELLOW_WIDTH` degrees away.
const YELLOW_HUE: f32 = 100.0;
const YELLOW_WIDTH: f32 = 50.0;
const YELLOW_LIGHTNESS: f32 = 0.78;

/// The dominant hue of `image`, or `None` for an icon that is essentially grey (or empty).
///
/// Each visible pixel votes for its hue, weighted by its chroma so vivid pixels outweigh
/// muddy ones; near-greys don't vote. The winner is the 30° window with the most weight,
/// so a logo's gradient counts as one color rather than splitting its votes.
pub(super) fn dominant(image: &ColorImage) -> Option<IconColor> {
    let mut weight = [0.0_f32; BINS];
    let mut visible = 0usize;
    let mut colorful = 0usize;
    let pixels: Vec<Lab> = image
        .pixels
        .iter()
        .filter_map(|pixel| {
            let [r, g, b, a] = pixel.to_srgba_unmultiplied();
            (a >= MIN_ALPHA).then(|| Lab::from_srgb([r, g, b]))
        })
        .collect();
    for lab in &pixels {
        visible += 1;
        let chroma = lab.chroma();
        if chroma < MIN_CHROMA {
            continue;
        }
        colorful += 1;
        weight[bin(lab.hue())] += chroma;
    }
    let share = colorful as f32 / visible.max(1) as f32;
    if visible == 0 || share < MIN_COLORFUL {
        return None;
    }
    let window = |center: usize| {
        weight[(center + BINS - 1) % BINS] + weight[center] + weight[(center + 1) % BINS]
    };
    let center = (0..BINS).max_by(|a, b| window(*a).total_cmp(&window(*b)))?;
    let in_window = |lab: &&Lab| {
        lab.chroma() >= MIN_CHROMA && {
            let distance = (bin(lab.hue()) + BINS - center) % BINS;
            distance <= 1 || distance == BINS - 1
        }
    };
    let (mut sum, mut count) = (Lab::default(), 0.0);
    for lab in pixels.iter().filter(in_window) {
        sum.l += lab.l;
        sum.a += lab.a;
        sum.b += lab.b;
        count += 1.0;
    }
    let mean = Lab {
        l: sum.l / count,
        a: sum.a / count,
        b: sum.b / count,
    };
    Some(IconColor {
        hue: mean.hue(),
        lightness: mean.l,
        raw: mean.to_color(),
        colorful: share,
    })
}

/// The Timeline color for an app whose icon has `tone`: its hue, with its lightness eased
/// toward the palette's (see `lane_lightness`), as vivid as sRGB allows up to the palette's
/// chroma.
pub(super) fn lane_color(tone: Tone) -> Color32 {
    color_at(lane_lightness(tone.lightness, tone.hue), tone.hue)
}

/// `hue` at `lightness`, as vivid as sRGB allows up to the palette's chroma.
fn color_at(lightness: f32, hue: f32) -> Color32 {
    let mut chroma = LANE_CHROMA;
    loop {
        let lab = Lab::from_lch(lightness, chroma, hue);
        if lab.in_gamut() || chroma <= 0.0 {
            return lab.to_color();
        }
        chroma -= 0.005;
    }
}

/// An icon's lightness brought to the Timeline's: half its distance from an ordinary icon's,
/// around the palette's lightness, kept within the range that reads on either theme, and
/// lifted near yellow so yellows stay yellow rather than mustard.
fn lane_lightness(icon: f32, hue: f32) -> f32 {
    let eased = LANE_LIGHTNESS + (icon - ICON_LIGHTNESS) * KEEP_LIGHTNESS;
    eased.clamp(min_lightness(hue), MAX_LANE_LIGHTNESS)
}

/// The darkest a Timeline color of `hue` may be: the range's minimum, rising near yellow.
fn min_lightness(hue: f32) -> f32 {
    let near_yellow = (1.0 - hue_distance(hue, YELLOW_HUE) / YELLOW_WIDTH).clamp(0.0, 1.0);
    // Smoothstep, so the lift fades in without a visible step between neighbouring hues.
    let near_yellow = near_yellow * near_yellow * (3.0 - 2.0 * near_yellow);
    MIN_LANE_LIGHTNESS + (YELLOW_LIGHTNESS - MIN_LANE_LIGHTNESS) * near_yellow
}

/// How an app came by its color on a day.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DayShade {
    /// Its icon's color.
    Icon,
    /// A darker or lighter shade of its icon's hue: a more-used app had a color too close.
    Darker,
    Lighter,
    /// A hue next to its icon's: every shade of its own hue was taken, so it keeps to the
    /// same family (a blue app stays bluish) rather than jumping to the palette.
    Nudged,
    /// A palette color: its icon is grey, or nothing near its hue was left.
    Palette,
    /// Grey: nothing left that could be told apart from the colors already given.
    Other,
}

/// How far apart, in OKLab, two Timeline colors must be to tell apart side by side. Two
/// palette-vivid colors about 25° of hue apart, or a shade step apart, are.
const MIN_DISTANCE: f32 = 0.08;
/// How much lighter or darker each further shade of a taken hue is.
const SHADE_STEP: f32 = 0.12;
/// How far a crowded app's hue may be nudged, nearest first, either way: about one and then
/// two "tell apart" distances, so a nudged blue reads as indigo or cyan-blue, still blue.
const NUDGES: [f32; 2] = [25.0, 40.0];

/// The colors of one day's apps, given most used first by their icons' tones. Each app keeps
/// its icon's color when that is far enough from every color already given: `taken` (colors
/// picked for other apps that day) and those of more-used apps. Otherwise it takes the
/// nearest shade of its hue that is (darker first, then lighter, one and then two steps),
/// then a hue nudged either way from its own with those shades, then the first of `palette`
/// that is, else `other`. Apps with no icon color start at the palette.
pub(super) fn day_colors(
    apps: &[Option<Tone>],
    taken: &[Color32],
    palette: &[Color32],
    other: Color32,
) -> Vec<(Color32, DayShade)> {
    let mut given: Vec<Lab> = taken.iter().map(|color| Lab::of(*color)).collect();
    let far_enough = |given: &[Lab], color: Color32| {
        let lab = Lab::of(color);
        given
            .iter()
            .all(|taken| taken.distance(lab) >= MIN_DISTANCE)
    };
    let hues = std::iter::once(0.0).chain(NUDGES.iter().flat_map(|nudge| [*nudge, -*nudge]));
    apps.iter()
        .map(|icon| {
            let shades = icon.iter().flat_map(|icon| {
                hues.clone().flat_map(move |nudge| {
                    let hue = (icon.hue + nudge).rem_euclid(360.0);
                    let base = lane_lightness(icon.lightness, hue);
                    let floor = min_lightness(hue);
                    [
                        (0.0, DayShade::Icon),
                        (-SHADE_STEP, DayShade::Darker),
                        (SHADE_STEP, DayShade::Lighter),
                        (-2.0 * SHADE_STEP, DayShade::Darker),
                        (2.0 * SHADE_STEP, DayShade::Lighter),
                    ]
                    .into_iter()
                    .filter_map(move |(step, shade)| {
                        let lightness = base + step;
                        let shade = if nudge == 0.0 {
                            shade
                        } else {
                            DayShade::Nudged
                        };
                        // A step past the range would only repeat the range's edge.
                        (floor..=MAX_LANE_LIGHTNESS)
                            .contains(&lightness)
                            .then(|| (color_at(lightness, hue), shade))
                    })
                })
            });
            let palette = palette.iter().map(|color| (*color, DayShade::Palette));
            let (color, shade) = shades
                .chain(palette)
                .find(|(color, _)| far_enough(&given, *color))
                .unwrap_or((other, DayShade::Other));
            if shade != DayShade::Other {
                given.push(Lab::of(color));
            }
            (color, shade)
        })
        .collect()
}

/// How far apart two hues are, in degrees (0 to 180).
pub(super) fn hue_distance(a: f32, b: f32) -> f32 {
    let difference = (a - b).rem_euclid(360.0);
    difference.min(360.0 - difference)
}

fn bin(hue: f32) -> usize {
    ((hue.rem_euclid(360.0) / 360.0 * BINS as f32) as usize).min(BINS - 1)
}

/// A color in OKLab: lightness 0 to 1, and two opponent axes around ±0.4.
#[derive(Clone, Copy, Debug, Default)]
struct Lab {
    l: f32,
    a: f32,
    b: f32,
}

impl Lab {
    fn from_srgb([r, g, b]: [u8; 3]) -> Self {
        let [r, g, b] = [r, g, b].map(|channel| to_linear(f32::from(channel) / 255.0));
        let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
        let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
        let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
        Self {
            l: 0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
            a: 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
            b: 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
        }
    }

    fn from_lch(l: f32, chroma: f32, hue: f32) -> Self {
        let (sin, cos) = hue.to_radians().sin_cos();
        Self {
            l,
            a: chroma * cos,
            b: chroma * sin,
        }
    }

    fn of(color: Color32) -> Self {
        Self::from_srgb([color.r(), color.g(), color.b()])
    }

    /// Perceptual distance (ΔE in OKLab).
    fn distance(self, other: Self) -> f32 {
        ((self.l - other.l).powi(2) + (self.a - other.a).powi(2) + (self.b - other.b).powi(2))
            .sqrt()
    }

    fn chroma(&self) -> f32 {
        self.a.hypot(self.b)
    }

    fn hue(&self) -> f32 {
        self.b.atan2(self.a).to_degrees().rem_euclid(360.0)
    }

    fn to_linear_rgb(self) -> [f32; 3] {
        let l = (self.l + 0.396_337_78 * self.a + 0.215_803_76 * self.b).powi(3);
        let m = (self.l - 0.105_561_346 * self.a - 0.063_854_17 * self.b).powi(3);
        let s = (self.l - 0.089_484_18 * self.a - 1.291_485_5 * self.b).powi(3);
        [
            4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
            -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s,
            -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
        ]
    }

    fn in_gamut(self) -> bool {
        self.to_linear_rgb()
            .iter()
            .all(|channel| (-0.0001..=1.0001).contains(channel))
    }

    fn to_color(self) -> Color32 {
        let [r, g, b] = self
            .to_linear_rgb()
            .map(|channel| (from_linear(channel.clamp(0.0, 1.0)) * 255.0).round() as u8);
        Color32::from_rgb(r, g, b)
    }
}

fn to_linear(channel: f32) -> f32 {
    if channel <= 0.040_45 {
        channel / 12.92
    } else {
        ((channel + 0.055) / 1.055).powf(2.4)
    }
}

fn from_linear(channel: f32) -> f32 {
    if channel <= 0.003_130_8 {
        channel * 12.92
    } else {
        1.055 * channel.powf(1.0 / 2.4) - 0.055
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(pixels: &[(Color32, usize)]) -> ColorImage {
        let all: Vec<Color32> = pixels
            .iter()
            .flat_map(|(color, count)| std::iter::repeat_n(*color, *count))
            .collect();
        ColorImage::new([all.len(), 1], all)
    }

    #[test]
    fn oklab_round_trips_srgb() {
        for rgb in [
            [0, 0, 0],
            [255, 255, 255],
            [59, 130, 246],
            [249, 115, 22],
            [30, 215, 96],
        ] {
            let back = Lab::from_srgb(rgb).to_color();
            assert_eq!([back.r(), back.g(), back.b()], rgb);
        }
    }

    #[test]
    fn a_logo_on_white_takes_the_logos_color_not_the_background() {
        let spotify_green = Color32::from_rgb(30, 215, 96);
        let icon = image(&[(Color32::WHITE, 70), (spotify_green, 30)]);
        let found = dominant(&icon).expect("colorful enough");
        assert_eq!(found.raw, spotify_green);
        assert!((found.colorful - 0.3).abs() < 0.01);
    }

    #[test]
    fn transparent_and_grey_pixels_dont_vote() {
        let blue = Color32::from_rgb(59, 130, 246);
        let icon = image(&[
            (Color32::TRANSPARENT, 500),
            (Color32::from_rgb(40, 40, 40), 20),
            (blue, 10),
        ]);
        let found = dominant(&icon).expect("a third of the visible pixels are blue");
        assert!(hue_distance(found.hue, Lab::from_srgb([59, 130, 246]).hue()) < 1.0);
    }

    #[test]
    fn a_monochrome_icon_has_no_app_color() {
        let icon = image(&[
            (Color32::BLACK, 60),
            (Color32::WHITE, 35),
            (Color32::from_rgb(220, 40, 40), 5),
        ]);
        assert_eq!(dominant(&icon), None, "5% red is an accent, not a color");
        assert_eq!(dominant(&image(&[(Color32::TRANSPARENT, 10)])), None);
    }

    #[test]
    fn many_muted_pixels_lose_to_fewer_vivid_ones() {
        let muddy = Color32::from_rgb(120, 100, 80);
        let vivid = Color32::from_rgb(230, 40, 40);
        let icon = image(&[(muddy, 50), (vivid, 30)]);
        assert_eq!(dominant(&icon).map(|found| found.raw), Some(vivid));
    }

    /// The tone of an icon of `hue` and `lightness`.
    fn icon(hue: f32, lightness: f32) -> Tone {
        Tone { hue, lightness }
    }

    fn lane(tone: Tone) -> Lab {
        let lane = lane_color(tone);
        Lab::from_srgb([lane.r(), lane.g(), lane.b()])
    }

    #[test]
    fn lane_colors_keep_the_hue_within_the_palettes_range() {
        for hue in (0..360).step_by(15) {
            for lightness in [0.2, 0.45, ICON_LIGHTNESS, 0.8, 0.98] {
                let lab = lane(icon(hue as f32, lightness));
                let where_ = format!("hue {hue}, lightness {lightness}: {lab:?}");
                assert!(
                    (MIN_LANE_LIGHTNESS - 0.01..=MAX_LANE_LIGHTNESS + 0.01).contains(&lab.l),
                    "{where_}"
                );
                assert!(hue_distance(lab.hue(), hue as f32) < 3.0, "{where_}");
                assert!(lab.chroma() > 0.06, "still clearly colored: {where_}");
            }
        }
    }

    #[test]
    fn an_ordinary_icon_gets_the_palettes_lightness() {
        assert!((lane(icon(250.0, ICON_LIGHTNESS)).l - LANE_LIGHTNESS).abs() < 0.01);
    }

    #[test]
    fn dark_and_light_icons_of_one_hue_stay_apart() {
        // Steam's navy and Calculator's sky blue, say: one hue, but not one color.
        let navy = lane(icon(250.0, 0.38));
        let sky = lane(icon(250.0, 0.81));
        assert!(sky.l - navy.l > 0.15, "{navy:?} {sky:?}");
        // Bright and dark reds (VALORANT, Quake Live) likewise.
        let bright = lane(icon(25.0, 0.66));
        let dark = lane(icon(25.0, 0.38));
        assert!(bright.l - dark.l > 0.1, "{bright:?} {dark:?}");
    }

    #[test]
    fn yellows_stay_light_instead_of_turning_mustard() {
        // Even an olive-dark yellow icon gives a light yellow.
        assert!(lane(icon(95.0, 0.5)).l >= YELLOW_LIGHTNESS - 0.01);
        // Explorer's folder yellow.
        let explorer = Lab::from_srgb([0xf6, 0xc3, 0x3d]);
        let lab = lane(icon(explorer.hue(), explorer.l));
        assert!(lab.l >= 0.75 && lab.chroma() > 0.12, "{lab:?}");
        // Far from yellow, the usual range applies: a dark blue may stay dark.
        assert!(lane(icon(250.0, 0.3)).l < 0.6);
    }

    const PALETTE: [Color32; 3] = [
        Color32::from_rgb(0x3b, 0x82, 0xf6),
        Color32::from_rgb(0xf9, 0x73, 0x16),
        Color32::from_rgb(0x8b, 0x5c, 0xf6),
    ];
    const OTHER: Color32 = Color32::from_rgb(0x71, 0x71, 0x7a);

    fn shades(apps: &[Option<Tone>]) -> Vec<DayShade> {
        day_colors(apps, &[], &PALETTE, OTHER)
            .into_iter()
            .map(|(_, shade)| shade)
            .collect()
    }

    #[test]
    fn apps_of_distinct_hues_keep_their_icon_colors() {
        let apps = [
            Some(icon(250.0, 0.6)),
            Some(icon(145.0, 0.6)),
            Some(icon(25.0, 0.6)),
        ];
        let colors = day_colors(&apps, &[], &PALETTE, OTHER);
        for ((color, shade), app) in colors.iter().zip(&apps) {
            assert_eq!(*shade, DayShade::Icon);
            assert_eq!(*color, lane_color(app.unwrap()));
        }
    }

    #[test]
    fn a_less_used_app_of_a_taken_hue_takes_another_shade_of_it() {
        // VS Code and Firefox: one blue, one brightness.
        let apps = [Some(icon(243.0, 0.6)), Some(icon(248.0, 0.6))];
        let colors = day_colors(&apps, &[], &PALETTE, OTHER);
        assert_eq!(colors[0].1, DayShade::Icon, "the more used keeps its color");
        assert_eq!(colors[1].1, DayShade::Darker);
        let (first, second) = (Lab::of(colors[0].0), Lab::of(colors[1].0));
        assert!(first.distance(second) >= MIN_DISTANCE);
        assert!(hue_distance(second.hue(), 248.0) < 3.0, "still its own hue");
    }

    #[test]
    fn a_crowded_hue_runs_through_its_shades_then_nearby_hues_then_the_palette_then_grey() {
        // An ordinary icon sits mid-range: one shade darker and one lighter fit in the range,
        // two would leave it.
        let blue = Some(icon(250.0, ICON_LIGHTNESS));
        let apps = [blue; 16];
        let found = shades(&apps);
        assert_eq!(
            &found[..3],
            [DayShade::Icon, DayShade::Darker, DayShade::Lighter]
        );
        assert_eq!(
            found[3],
            DayShade::Nudged,
            "a nearby hue before the palette"
        );
        // Each kind is used up before the next: own hue, nearby hues, palette, grey.
        let rank = |shade: &DayShade| match shade {
            DayShade::Icon | DayShade::Darker | DayShade::Lighter => 0,
            DayShade::Nudged => 1,
            DayShade::Palette => 2,
            DayShade::Other => 3,
        };
        assert!(
            found
                .windows(2)
                .all(|pair| rank(&pair[0]) <= rank(&pair[1])),
            "{found:?}"
        );
        assert_eq!(
            found.last(),
            Some(&DayShade::Other),
            "a hue can only hold so many"
        );
        let colors = day_colors(&apps, &[], &PALETTE, OTHER);
        for (color, shade) in &colors {
            if *shade == DayShade::Nudged {
                let hue = Lab::of(*color).hue();
                assert!(hue_distance(hue, 250.0) <= NUDGES[1] + 3.0, "{hue}");
            }
        }
        // A dark icon starts low, so it has room for two lighter shades.
        let navy = Some(icon(250.0, 0.3));
        assert_eq!(
            shades(&[navy; 3]),
            [DayShade::Icon, DayShade::Lighter, DayShade::Lighter]
        );
    }

    #[test]
    fn a_blue_app_crowded_out_of_blue_stays_bluish() {
        // Steam on a day where VS Code, Tempora and Signal took the blues: nudged to a nearby
        // hue, not the palette's pink.
        let apps = [
            Some(icon(243.0, 0.6)),
            Some(icon(260.0, 0.6)),
            Some(icon(269.0, 0.6)),
            Some(icon(251.0, 0.38)),
        ];
        let (color, shade) = day_colors(&apps, &[], &PALETTE, OTHER)[3];
        assert_ne!(shade, DayShade::Palette);
        assert!(hue_distance(Lab::of(color).hue(), 251.0) <= NUDGES[1] + 3.0);
    }

    #[test]
    fn a_grey_icon_takes_a_palette_color_far_from_those_given() {
        let colors = day_colors(&[Some(icon(255.0, 0.6)), None], &[], &PALETTE, OTHER);
        assert_eq!(
            colors[1],
            (PALETTE[1], DayShade::Palette),
            "not the palette's blue"
        );
    }

    #[test]
    fn every_color_given_on_a_day_can_be_told_apart() {
        let apps: Vec<Option<Tone>> = [243.0, 248.0, 251.0, 252.0, 26.0, 29.0, 144.0, 149.0]
            .into_iter()
            .map(|hue| Some(icon(hue, 0.6)))
            .chain([None, None])
            .collect();
        let colors = day_colors(&apps, &[], &PALETTE, OTHER);
        let given: Vec<Lab> = colors
            .iter()
            .filter(|(_, shade)| *shade != DayShade::Other)
            .map(|(color, _)| Lab::of(*color))
            .collect();
        for (index, a) in given.iter().enumerate() {
            for b in &given[index + 1..] {
                assert!(a.distance(*b) >= MIN_DISTANCE, "{a:?} {b:?}");
            }
        }
    }

    #[test]
    fn hue_distance_wraps_around() {
        assert_eq!(hue_distance(350.0, 10.0), 20.0);
        assert_eq!(hue_distance(10.0, 350.0), 20.0);
        assert_eq!(hue_distance(0.0, 180.0), 180.0);
    }
}
