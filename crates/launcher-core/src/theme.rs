//! Material 3 colour roles, generated from one seed colour.
//!
//! The generator works in OKLCH. It keeps the seed hue, builds chroma-limited
//! tonal palettes at the Material 3 tone values (CIE L*), and maps the standard
//! M3 light and dark roles onto those tones.
//!
//! All chrome colours come from here. The Slint side never hardcodes a colour:
//! `pandalauncher` copies a [`Palette`] into the `Tokens` global at startup and
//! again on every theme change.

/// The one seed colour of the whole app: a calm bamboo green.
pub const SEED: Rgb = Rgb::new(0x7D, 0xBE, 0x94);

/// An 8-bit sRGB colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }
}

/// Which variant of the colour scheme to build.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Light,
    Dark,
}

impl Mode {
    pub const fn toggled(self) -> Self {
        match self {
            Mode::Light => Mode::Dark,
            Mode::Dark => Mode::Light,
        }
    }

    pub const fn is_dark(self) -> bool {
        matches!(self, Mode::Dark)
    }
}

/// The Material 3 colour roles that PandaLauncher uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    pub mode: Mode,
    pub seed: Rgb,

    pub primary: Rgb,
    pub on_primary: Rgb,
    pub primary_container: Rgb,
    pub on_primary_container: Rgb,

    pub secondary: Rgb,
    pub on_secondary: Rgb,
    pub secondary_container: Rgb,
    pub on_secondary_container: Rgb,

    pub tertiary: Rgb,
    pub on_tertiary: Rgb,
    pub tertiary_container: Rgb,
    pub on_tertiary_container: Rgb,

    pub error: Rgb,
    pub on_error: Rgb,
    pub error_container: Rgb,
    pub on_error_container: Rgb,

    pub surface: Rgb,
    pub on_surface: Rgb,
    pub surface_variant: Rgb,
    pub on_surface_variant: Rgb,
    pub surface_container_lowest: Rgb,
    pub surface_container_low: Rgb,
    pub surface_container: Rgb,
    pub surface_container_high: Rgb,
    pub surface_container_highest: Rgb,

    pub outline: Rgb,
    pub outline_variant: Rgb,

    pub inverse_surface: Rgb,
    pub inverse_on_surface: Rgb,
    pub inverse_primary: Rgb,
    pub scrim: Rgb,
}

impl Palette {
    /// Build a full colour scheme from one seed colour.
    pub fn from_seed(seed: Rgb, mode: Mode) -> Self {
        let (_, a, b) = oklab_from_rgb(seed);
        let hue = b.atan2(a);
        let seed_chroma = (a * a + b * b).sqrt();

        // Keep the seed's character, but stay calm enough for a monochrome UI.
        let primary_chroma = seed_chroma.clamp(0.05, 0.16);
        let secondary_chroma = (primary_chroma * 0.45).max(0.02);
        let tertiary_chroma = 0.085;
        let tertiary_hue = hue + std::f64::consts::FRAC_PI_3;
        let neutral_chroma = 0.0045;
        let neutral_variant_chroma = 0.014;

        // M3 error red, independent of the seed.
        let (_, ea, eb) = oklab_from_rgb(Rgb::new(0xBA, 0x1A, 0x1A));
        let error_hue = eb.atan2(ea);

        let primary = |tone: f64| tone_color(tone, primary_chroma, hue);
        let secondary = |tone: f64| tone_color(tone, secondary_chroma, hue);
        let tertiary = |tone: f64| tone_color(tone, tertiary_chroma, tertiary_hue);
        let neutral = |tone: f64| tone_color(tone, neutral_chroma, hue);
        let neutral_variant = |tone: f64| tone_color(tone, neutral_variant_chroma, hue);
        let error = |tone: f64| tone_color(tone, 0.18, error_hue);

        let mut palette = Palette {
            mode,
            seed,
            primary: primary(40.0),
            on_primary: primary(100.0),
            primary_container: primary(90.0),
            on_primary_container: primary(10.0),
            secondary: secondary(40.0),
            on_secondary: secondary(100.0),
            secondary_container: secondary(90.0),
            on_secondary_container: secondary(10.0),
            tertiary: tertiary(40.0),
            on_tertiary: tertiary(100.0),
            tertiary_container: tertiary(90.0),
            on_tertiary_container: tertiary(10.0),
            error: error(40.0),
            on_error: error(100.0),
            error_container: error(90.0),
            on_error_container: error(10.0),
            surface: neutral(98.0),
            on_surface: neutral(10.0),
            surface_variant: neutral_variant(90.0),
            on_surface_variant: neutral_variant(30.0),
            surface_container_lowest: neutral(100.0),
            surface_container_low: neutral(96.0),
            surface_container: neutral(94.0),
            surface_container_high: neutral(92.0),
            surface_container_highest: neutral(90.0),
            outline: neutral_variant(50.0),
            outline_variant: neutral_variant(80.0),
            inverse_surface: neutral(20.0),
            inverse_on_surface: neutral(95.0),
            inverse_primary: primary(80.0),
            scrim: neutral(0.0),
        };

        if mode == Mode::Dark {
            palette.primary = primary(80.0);
            palette.on_primary = primary(20.0);
            palette.primary_container = primary(30.0);
            palette.on_primary_container = primary(90.0);
            palette.secondary = secondary(80.0);
            palette.on_secondary = secondary(20.0);
            palette.secondary_container = secondary(30.0);
            palette.on_secondary_container = secondary(90.0);
            palette.tertiary = tertiary(80.0);
            palette.on_tertiary = tertiary(20.0);
            palette.tertiary_container = tertiary(30.0);
            palette.on_tertiary_container = tertiary(90.0);
            palette.error = error(80.0);
            palette.on_error = error(20.0);
            palette.error_container = error(30.0);
            palette.on_error_container = error(90.0);
            palette.surface = neutral(6.0);
            palette.on_surface = neutral(90.0);
            palette.surface_variant = neutral_variant(30.0);
            palette.on_surface_variant = neutral_variant(80.0);
            palette.surface_container_lowest = neutral(4.0);
            palette.surface_container_low = neutral(10.0);
            palette.surface_container = neutral(12.0);
            palette.surface_container_high = neutral(17.0);
            palette.surface_container_highest = neutral(22.0);
            palette.outline = neutral_variant(60.0);
            palette.outline_variant = neutral_variant(30.0);
            palette.inverse_surface = neutral(90.0);
            palette.inverse_on_surface = neutral(20.0);
            palette.inverse_primary = primary(40.0);
        }

        palette
    }

    /// All roles with their token names, in a stable order.
    pub fn all_roles(&self) -> [(&'static str, Rgb); 31] {
        [
            ("primary", self.primary),
            ("on-primary", self.on_primary),
            ("primary-container", self.primary_container),
            ("on-primary-container", self.on_primary_container),
            ("secondary", self.secondary),
            ("on-secondary", self.on_secondary),
            ("secondary-container", self.secondary_container),
            ("on-secondary-container", self.on_secondary_container),
            ("tertiary", self.tertiary),
            ("on-tertiary", self.on_tertiary),
            ("tertiary-container", self.tertiary_container),
            ("on-tertiary-container", self.on_tertiary_container),
            ("error", self.error),
            ("on-error", self.on_error),
            ("error-container", self.error_container),
            ("on-error-container", self.on_error_container),
            ("surface", self.surface),
            ("on-surface", self.on_surface),
            ("surface-variant", self.surface_variant),
            ("on-surface-variant", self.on_surface_variant),
            ("surface-container-lowest", self.surface_container_lowest),
            ("surface-container-low", self.surface_container_low),
            ("surface-container", self.surface_container),
            ("surface-container-high", self.surface_container_high),
            ("surface-container-highest", self.surface_container_highest),
            ("outline", self.outline),
            ("outline-variant", self.outline_variant),
            ("inverse-surface", self.inverse_surface),
            ("inverse-on-surface", self.inverse_on_surface),
            ("inverse-primary", self.inverse_primary),
            ("scrim", self.scrim),
        ]
    }
}

/// WCAG contrast ratio between two colours, from 1.0 to 21.0.
pub fn contrast_ratio(a: Rgb, b: Rgb) -> f64 {
    let la = relative_luminance(a);
    let lb = relative_luminance(b);
    let (light, dark) = if la > lb { (la, lb) } else { (lb, la) };
    (light + 0.05) / (dark + 0.05)
}

// ---------------------------------------------------------------------------
// Colour maths, sRGB <-> OKLab/OKLCH. No external crates.
// ---------------------------------------------------------------------------

fn decode(v: f64) -> f64 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn encode(v: f64) -> f64 {
    if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

fn to_u8(v: f64) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn oklab_from_rgb(rgb: Rgb) -> (f64, f64, f64) {
    let r = decode(f64::from(rgb.r) / 255.0);
    let g = decode(f64::from(rgb.g) / 255.0);
    let b = decode(f64::from(rgb.b) / 255.0);

    let l = 0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b;
    let m = 0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b;
    let s = 0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b;

    let l = l.cbrt();
    let m = m.cbrt();
    let s = s.cbrt();

    (
        0.210_454_255_3 * l + 0.793_617_785_0 * m - 0.004_072_046_8 * s,
        1.977_998_495_1 * l - 2.428_592_205_0 * m + 0.450_593_709_9 * s,
        0.025_904_037_1 * l + 0.782_771_766_2 * m - 0.808_675_766_0 * s,
    )
}

/// Linear sRGB values for an OKLab colour. May be outside `[0, 1]`.
fn linear_from_oklab(l: f64, a: f64, b: f64) -> (f64, f64, f64) {
    let l_ = l + 0.396_337_777_4 * a + 0.215_803_757_3 * b;
    let m_ = l - 0.105_561_345_8 * a - 0.063_854_172_8 * b;
    let s_ = l - 0.089_484_177_5 * a - 1.291_485_548_0 * b;

    let l = l_ * l_ * l_;
    let m = m_ * m_ * m_;
    let s = s_ * s_ * s_;

    (
        4.076_741_662_1 * l - 3.307_711_591_3 * m + 0.230_969_929_2 * s,
        -1.268_438_004_6 * l + 2.609_757_401_1 * m - 0.341_319_396_5 * s,
        -0.004_196_086_3 * l - 0.703_418_614_7 * m + 1.707_614_701_0 * s,
    )
}

fn oklch_linear(l: f64, chroma: f64, hue: f64) -> (f64, f64, f64) {
    linear_from_oklab(l, chroma * hue.cos(), chroma * hue.sin())
}

fn in_gamut((r, g, b): (f64, f64, f64)) -> bool {
    const EPS: f64 = 0.000_5;
    (-EPS..=1.0 + EPS).contains(&r)
        && (-EPS..=1.0 + EPS).contains(&g)
        && (-EPS..=1.0 + EPS).contains(&b)
}

/// OKLCH to sRGB, reducing chroma until the colour fits the sRGB gamut.
fn oklch_to_rgb(l: f64, chroma: f64, hue: f64) -> Rgb {
    let chroma = chroma.max(0.0);
    let mut low = 0.0;
    let mut high = chroma;
    for _ in 0..18 {
        let mid = (low + high) / 2.0;
        if in_gamut(oklch_linear(l, mid, hue)) {
            low = mid;
        } else {
            high = mid;
        }
    }
    let (r, g, b) = oklch_linear(l, low, hue);
    Rgb::new(
        to_u8(encode(r.clamp(0.0, 1.0))),
        to_u8(encode(g.clamp(0.0, 1.0))),
        to_u8(encode(b.clamp(0.0, 1.0))),
    )
}

fn relative_luminance(rgb: Rgb) -> f64 {
    let r = decode(f64::from(rgb.r) / 255.0);
    let g = decode(f64::from(rgb.g) / 255.0);
    let b = decode(f64::from(rgb.b) / 255.0);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

fn y_from_lstar(lstar: f64) -> f64 {
    if lstar > 8.0 {
        ((lstar + 16.0) / 116.0).powi(3)
    } else {
        lstar / 903.3
    }
}

/// The colour with the given CIE L* tone, at a fixed chroma and hue.
fn tone_color(tone: f64, chroma: f64, hue: f64) -> Rgb {
    let target = y_from_lstar(tone.clamp(0.0, 100.0));
    let mut low = 0.0;
    let mut high = 1.0;
    for _ in 0..22 {
        let mid = (low + high) / 2.0;
        if relative_luminance(oklch_to_rgb(mid, chroma, hue)) < target {
            low = mid;
        } else {
            high = mid;
        }
    }
    oklch_to_rgb((low + high) / 2.0, chroma, hue)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn light() -> Palette {
        Palette::from_seed(SEED, Mode::Light)
    }

    fn dark() -> Palette {
        Palette::from_seed(SEED, Mode::Dark)
    }

    #[test]
    fn roles_have_readable_contrast() {
        for palette in [light(), dark()] {
            for (label, foreground, background) in [
                ("on-primary/primary", palette.on_primary, palette.primary),
                (
                    "on-secondary-container/secondary-container",
                    palette.on_secondary_container,
                    palette.secondary_container,
                ),
                ("on-surface/surface", palette.on_surface, palette.surface),
                (
                    "on-surface-variant/surface-container",
                    palette.on_surface_variant,
                    palette.surface_container,
                ),
            ] {
                let ratio = contrast_ratio(foreground, background);
                assert!(ratio >= 4.5, "{label} has contrast {ratio:.2}");
            }
        }
    }

    #[test]
    fn dark_is_dark_and_light_is_light() {
        assert!(relative_luminance(dark().surface) < 0.05);
        assert!(relative_luminance(light().surface) > 0.85);
        assert!(relative_luminance(dark().on_surface) > 0.5);
        assert!(relative_luminance(light().on_surface) < 0.05);
    }

    #[test]
    fn containers_step_down_from_surface_in_light_mode() {
        let p = light();
        assert!(relative_luminance(p.surface_container_low) < relative_luminance(p.surface));
        assert!(
            relative_luminance(p.surface_container_highest)
                < relative_luminance(p.surface_container_low)
        );
    }

    #[test]
    fn containers_are_lighter_than_surface_in_dark_mode() {
        let p = dark();
        assert!(relative_luminance(p.surface_container_low) > relative_luminance(p.surface));
        assert!(
            relative_luminance(p.surface_container_highest)
                > relative_luminance(p.surface_container)
        );
    }

    #[test]
    fn schemes_are_deterministic_and_distinct() {
        assert_eq!(light(), Palette::from_seed(SEED, Mode::Light));
        assert_ne!(light().primary, dark().primary);
        assert_ne!(light().surface, dark().surface);
        for (name, light_role) in light().all_roles() {
            if name == "scrim" {
                continue; // scrim is black in both schemes by design
            }
            let dark_role = dark()
                .all_roles()
                .into_iter()
                .find(|(n, _)| *n == name)
                .map(|(_, c)| c)
                .expect("same role list");
            assert_ne!(
                light_role, dark_role,
                "role {name} must differ between light and dark"
            );
        }
    }

    #[test]
    fn scrim_is_black() {
        assert_eq!(light().scrim, Rgb::new(0, 0, 0));
    }

    #[test]
    fn seed_hue_survives_in_the_primary_role() {
        let p = light();
        let (la, aa, ba) = oklab_from_rgb(SEED);
        let (lp, ap, bp) = oklab_from_rgb(p.primary);
        let seed_hue = ba.atan2(aa);
        let primary_hue = bp.atan2(ap);
        let diff = (seed_hue - primary_hue).abs();
        let diff = diff.min(std::f64::consts::TAU - diff);
        assert!(diff < 0.1, "hue drifted by {diff} rad");
        assert!(la > 0.0 && lp > 0.0);
    }

    #[test]
    fn mode_toggles() {
        assert_eq!(Mode::Light.toggled(), Mode::Dark);
        assert_eq!(Mode::Dark.toggled(), Mode::Light);
        assert!(Mode::Dark.is_dark());
    }
}
