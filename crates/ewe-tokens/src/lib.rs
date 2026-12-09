//! # ewe-tokens — the ewe design tokens (v3), typed
//!
//! What ewe looks like is decided in one place: `ewe-theme` derives every role
//! from the scheme, the accent, the look presets and the accessibility modes in
//! `ewe.conf`, and writes the finished set to
//! `$XDG_CONFIG_HOME/quickshell/theme-tokens.json`. The shell reads that file;
//! so does every libewe app, through this crate.
//!
//! - [`Tokens::load`] reads the file (or falls back to Ewe Dark).
//! - [`watch`] follows it: `ewe-theme` writes a temp file and renames it, so the
//!   directory is watched and bursts are coalesced.
//! - [`Tokens::ewe_dark`] / [`Tokens::ewe_light`] are the built-in schemes,
//!   derived by the theme engine itself (the `ewe-theme` crate, the same code
//!   that writes `theme-tokens.json`), never typed in or committed.
//!
//! Every value is read with a fallback to the matching built-in, so a token file
//! from an older or newer ewe never breaks an app: a missing key keeps the
//! default, an unknown key is ignored.
//!
//! This crate has no UI toolkit in it: daemons, CLIs and the Tauri apps' Rust
//! side can use it as well as libewe.

#![warn(missing_docs)]

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use serde_json::Value;

mod color;
mod watch;

pub use color::Rgba;
pub use watch::{SETTLE, Watch, watch};

/// The file name `ewe-theme` writes.
pub const FILE_NAME: &str = "theme-tokens.json";

/// The token file version this crate understands.
pub const VERSION: u64 = 3;

/// `$XDG_CONFIG_HOME/quickshell/theme-tokens.json` (`~/.config/...` when unset).
pub fn tokens_path() -> PathBuf {
    config_home().join("quickshell").join(FILE_NAME)
}

fn config_home() -> PathBuf {
    match std::env::var_os("XDG_CONFIG_HOME") {
        Some(dir) if Path::new(&dir).is_absolute() => PathBuf::from(dir),
        _ => std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/")).join(".config"),
    }
}

/// Dark or light: which way the scheme leans (`input.variant`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Mode {
    /// Dark surfaces, light text.
    #[default]
    Dark,
    /// Light surfaces, dark text.
    Light,
}

impl Mode {
    /// `true` for [`Mode::Dark`].
    pub fn is_dark(self) -> bool {
        self == Mode::Dark
    }
}

// ---------------------------------------------------------------------------
// The typed sets. Each macro turns a list of `field => "token-name"` into a
// struct with one public field per token, a reader that falls back field by
// field, a by-name lookup and a const ZERO (the base the built-in dark set is
// read onto). A typo in a component is a compile error, not a grey box.
// ---------------------------------------------------------------------------

macro_rules! colour_roles {
    ($($field:ident => $key:literal),* $(,)?) => {
        /// Every colour role and ramp step, resolved for the active scheme and accent.
        #[derive(Debug, Clone, Copy, PartialEq)]
        pub struct Colors { $(#[doc = concat!("`", $key, "`")] pub $field: Rgba,)* }

        impl Colors {
            const ZERO: Colors = Colors { $($field: Rgba::TRANSPARENT,)* };

            fn read(v: Option<&Value>, fb: &Colors) -> Colors {
                Colors { $($field: v.and_then(|v| v.get($key)).and_then(Value::as_str)
                    .and_then(Rgba::parse).unwrap_or(fb.$field),)* }
            }
            /// Look a role up by its design-system name (`"surface-raised"`).
            pub fn get(&self, name: &str) -> Option<Rgba> {
                match name { $($key => Some(self.$field),)* _ => None }
            }
            /// Every role name this crate knows, in design-system order.
            pub const NAMES: &'static [&'static str] = &[$($key),*];
        }
    };
}

colour_roles! {
    ewellow => "ewellow", black => "black",
    ewellow_50 => "ewellow-50", ewellow_100 => "ewellow-100", ewellow_200 => "ewellow-200",
    ewellow_300 => "ewellow-300", ewellow_400 => "ewellow-400", ewellow_500 => "ewellow-500",
    ewellow_600 => "ewellow-600", ewellow_700 => "ewellow-700", ewellow_800 => "ewellow-800",
    ewellow_900 => "ewellow-900", ewellow_950 => "ewellow-950",
    neutral_0 => "neutral-0", neutral_50 => "neutral-50", neutral_100 => "neutral-100",
    neutral_200 => "neutral-200", neutral_300 => "neutral-300", neutral_400 => "neutral-400",
    neutral_500 => "neutral-500", neutral_600 => "neutral-600", neutral_700 => "neutral-700",
    neutral_800 => "neutral-800", neutral_850 => "neutral-850", neutral_900 => "neutral-900",
    neutral_950 => "neutral-950",
    surface_base => "surface-base", surface_raised => "surface-raised",
    surface_overlay => "surface-overlay", surface_sunken => "surface-sunken",
    surface_hover => "surface-hover", surface_pressed => "surface-pressed",
    surface_selected => "surface-selected",
    border_subtle => "border-subtle", border_strong => "border-strong",
    text_primary => "text-primary", text_secondary => "text-secondary",
    text_muted => "text-muted", text_disabled => "text-disabled",
    accent => "accent", accent_hover => "accent-hover", accent_pressed => "accent-pressed",
    on_accent => "on-accent", accent_subtle => "accent-subtle", accent_text => "accent-text",
    focus_ring => "focus-ring",
    success => "success", warning => "warning", danger => "danger", info => "info",
    success_subtle => "success-subtle", warning_subtle => "warning-subtle",
    danger_subtle => "danger-subtle", info_subtle => "info-subtle", on_status => "on-status",
    scrim => "scrim",
    glass_base => "glass-base", glass_raised => "glass-raised", glass_border => "glass-border",
    glass_hover => "glass-hover", glass_pressed => "glass-pressed", glass_accent => "glass-accent",
}

macro_rules! number_set {
    ($(#[$doc:meta])* $name:ident in $section:literal { $($field:ident => $key:literal),* $(,)? }) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq)]
        pub struct $name { $(#[doc = concat!("`", $key, "`")] pub $field: f32,)* }

        impl $name {
            const ZERO: $name = $name { $($field: 0.0,)* };

            fn read(root: &Value, fb: &$name) -> $name {
                let v = root.get($section);
                $name { $($field: v.and_then(|v| v.get($key)).and_then(Value::as_f64)
                    .map(|n| n as f32).unwrap_or(fb.$field),)* }
            }
            /// Look a token up by its design-system name.
            pub fn get(&self, name: &str) -> Option<f32> {
                match name { $($key => Some(self.$field),)* _ => None }
            }
            /// Every token name in this set.
            pub const NAMES: &'static [&'static str] = &[$($key),*];
        }
    };
}

number_set! {
    /// Corner radii (after the `corner` preset), outline and focus widths (after
    /// `stroke` and Increase contrast). Pixels.
    Shape in "shape" {
        slight => "slight", secondary => "secondary", primary => "primary",
        rounded => "rounded", full => "fully-rounded",
        border_1 => "border-width-1", border_2 => "border-width-2",
        focus_width => "focus-width", field_border_width => "field-border-width",
    }
}

number_set! {
    /// Font sizes and line heights (after Text size), spacing, control heights
    /// (after `density`), icon sizes, panel widths. Pixels.
    Sizes in "size" {
        font_xs => "font-size-xs", font_s => "font-size-s", font_md => "font-size-md",
        font_lg => "font-size-lg", font_xl => "font-size-xl", font_2xl => "font-size-2xl",
        font_3xl => "font-size-3xl", font_4xl => "font-size-4xl", font_5xl => "font-size-5xl",
        font_6xl => "font-size-6xl",
        line_xs => "line-height-xs", line_s => "line-height-s", line_md => "line-height-md",
        line_lg => "line-height-lg", line_lg_relaxed => "line-height-lg-relaxed",
        line_xl => "line-height-xl", line_2xl => "line-height-2xl", line_3xl => "line-height-3xl",
        line_4xl => "line-height-4xl", line_5xl => "line-height-5xl", line_6xl => "line-height-6xl",
        space_xxs => "space-xxs", space_xs => "space-xs", space_s => "space-s",
        space_md => "space-md", space_lg => "space-lg", space_xl => "space-xl",
        control_sm => "control-sm", control_md => "control-md", control_lg => "control-lg",
        control_xl => "control-xl", control_2xl => "control-2xl",
        icon_xs => "icon-xs", icon_sm => "icon-sm", icon_md => "icon-md", icon_lg => "icon-lg",
        icon_xl => "icon-xl", icon_2xl => "icon-2xl", icon_3xl => "icon-3xl", icon_4xl => "icon-4xl",
        panel_sm => "panel-sm", panel_md => "panel-md", panel_lg => "panel-lg",
        window_gap => "window-gap", blur_glass => "blur-glass",
        bar_height => "bar-height", bar_height_lg => "bar-height-lg",
    }
}

number_set! {
    /// Opacity presets (0–1).
    Opacity in "opacity" {
        solid => "opacity-solid", glass => "opacity-glass", app => "opacity-app",
        inactive => "opacity-inactive",
    }
}

/// One shadow: offset, blur radius and colour.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shadow {
    /// Horizontal offset in pixels.
    pub x: f32,
    /// Vertical offset in pixels.
    pub y: f32,
    /// Blur radius in pixels.
    pub blur: f32,
    /// The shadow color, with its alpha.
    pub color: Rgba,
}

impl Shadow {
    /// A present key that is `null` means "no shadow" (`shadow-none`); a missing
    /// key keeps the fallback.
    fn read(v: Option<&Value>, fb: Option<Shadow>) -> Option<Shadow> {
        let Some(v) = v else { return fb };
        if v.is_null() {
            return None;
        }
        let fb = fb.unwrap_or(Shadow { x: 0.0, y: 0.0, blur: 0.0, color: Rgba::TRANSPARENT });
        let num = |k: &str, d: f32| v.get(k).and_then(Value::as_f64).map_or(d, |n| n as f32);
        Some(Shadow {
            x: num("x", fb.x),
            y: num("y", fb.y),
            blur: num("blur", fb.blur),
            color: v.get("color").and_then(Value::as_str).and_then(Rgba::parse).unwrap_or(fb.color),
        })
    }
}

/// `shadow-sm` (controls that lift) and `shadow-float` (menus, popovers, floating windows).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shadows {
    /// `shadow-sm`; `None` when the token file sets no shadow.
    pub sm: Option<Shadow>,
    /// `shadow-float`; `None` when the token file sets no shadow.
    pub float: Option<Shadow>,
}

/// One linear gradient (`gradient-ewellow`, `gradient-ember`, `gradient-night`):
/// a CSS angle (0° points up, 90° right) and its stops (offset 0–1).
#[derive(Debug, Clone, PartialEq)]
pub struct Gradient {
    /// The direction in degrees, CSS convention (0 = up, 90 = right).
    pub angle: f32,
    /// `(offset 0–1, colour)` pairs, in order.
    pub stops: Vec<(f32, Rgba)>,
}

impl Gradient {
    /// `{"kind":"linear","angle":135,"stops":[["#f3bb28",1,0],["#e6ad07",1,100]]}`;
    /// anything else (a radial gradient, a broken entry) keeps the fallback.
    fn read(v: Option<&Value>, fb: &Gradient) -> Gradient {
        let Some(v) = v else { return fb.clone() };
        if v.get("kind").and_then(Value::as_str) != Some("linear") {
            return fb.clone();
        }
        let stops: Vec<(f32, Rgba)> = v
            .get("stops")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|s| {
                        let s = s.as_array()?;
                        let c = Rgba::parse(s.first()?.as_str()?)?;
                        let alpha = s.get(1).and_then(Value::as_f64).unwrap_or(1.0) as f32;
                        let at = s.get(2).and_then(Value::as_f64).unwrap_or(0.0) as f32 / 100.0;
                        Some((at.clamp(0.0, 1.0), c.with_alpha(c.a * alpha)))
                    })
                    .collect()
            })
            .unwrap_or_default();
        if stops.len() < 2 {
            return fb.clone();
        }
        let angle = v.get("angle").and_then(Value::as_f64).map_or(fb.angle, |a| a as f32);
        Gradient { angle, stops }
    }
}

/// The linear gradients of the design system (`gradient-glow` is radial and
/// not here: iced draws linear gradients only).
#[derive(Debug, Clone, PartialEq)]
pub struct Gradients {
    /// `gradient-ewellow`: the featured banner, album art without a cover.
    pub ewellow: Gradient,
    /// `gradient-ember`: card media without an image.
    pub ember: Gradient,
    /// `gradient-night`.
    pub night: Gradient,
}

impl Gradients {
    fn read(v: Option<&Value>, fb: &Gradients) -> Gradients {
        let g = |k: &str, fb: &Gradient| Gradient::read(v.and_then(|v| v.get(k)), fb);
        Gradients {
            ewellow: g("gradient-ewellow", &fb.ewellow),
            ember: g("gradient-ember", &fb.ember),
            night: g("gradient-night", &fb.night),
        }
    }
}

/// Which family a type style uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Family {
    /// The sans stack ([`Typography::sans`]).
    Sans,
    /// The mono stack ([`Typography::mono`]).
    Mono,
}

/// One type style (`body`, `h2`, `mono-numeric` …), after Text size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TypeStyle {
    /// Sans or mono.
    pub family: Family,
    /// Font size in pixels.
    pub size: f32,
    /// Line height in pixels.
    pub line_height: f32,
    /// Font weight (400 regular, 600 semibold …).
    pub weight: u16,
    /// Letter spacing in em. Not every renderer can apply it.
    pub tracking: f32,
    /// Whether the style is italic.
    pub italic: bool,
}

impl TypeStyle {
    const ZERO: TypeStyle =
        TypeStyle { family: Family::Sans, size: 0.0, line_height: 0.0, weight: 400, tracking: 0.0, italic: false };

    fn read(v: Option<&Value>, fb: TypeStyle) -> TypeStyle {
        let Some(v) = v else { return fb };
        let num = |k: &str, d: f32| v.get(k).and_then(Value::as_f64).map_or(d, |n| n as f32);
        TypeStyle {
            family: match v.get("family").and_then(Value::as_str) {
                Some("mono") => Family::Mono,
                Some("sans") => Family::Sans,
                _ => fb.family,
            },
            size: num("size", fb.size),
            line_height: num("lineHeight", fb.line_height),
            weight: v.get("weight").and_then(Value::as_u64).map_or(fb.weight, |w| w as u16),
            tracking: num("tracking", fb.tracking),
            italic: v.get("italic").and_then(Value::as_bool).unwrap_or(fb.italic),
        }
    }
}

macro_rules! type_styles {
    ($($field:ident => $key:literal),* $(,)?) => {
        /// The type scale: one [`TypeStyle`] per design-system style.
        #[derive(Debug, Clone, Copy, PartialEq)]
        pub struct TypeStyles { $(#[doc = concat!("`", $key, "`")] pub $field: TypeStyle,)* }

        impl TypeStyles {
            const ZERO: TypeStyles = TypeStyles { $($field: TypeStyle::ZERO,)* };

            fn read(v: Option<&Value>, fb: &TypeStyles) -> TypeStyles {
                TypeStyles { $($field: TypeStyle::read(v.and_then(|v| v.get($key)), fb.$field),)* }
            }
            /// Look a style up by its design-system name (`"body-strong"`).
            pub fn get(&self, name: &str) -> Option<TypeStyle> {
                match name { $($key => Some(self.$field),)* _ => None }
            }
            /// Every style name, largest first.
            pub const NAMES: &'static [&'static str] = &[$($key),*];
        }
    };
}

type_styles! {
    display_xl => "display-xl", display_lg => "display-lg", display => "display",
    h1 => "h1", h2 => "h2", h3 => "h3", h4 => "h4", h4_italic => "h4-italic",
    body_lg => "body-lg", body => "body", body_strong => "body-strong",
    body_italic => "body-italic", body_strong_italic => "body-strong-italic",
    label => "label", label_italic => "label-italic",
    caption => "caption", caption_italic => "caption-italic", overline => "overline",
    mono => "mono", mono_strong => "mono-strong", mono_italic => "mono-italic",
    mono_numeric => "mono-numeric",
}

/// Font families and the type scale.
#[derive(Debug, Clone, PartialEq)]
pub struct Typography {
    /// The sans stack, first choice first (`Geist`, `Noto Sans Georgian`).
    pub sans: Vec<String>,
    /// The mono stack (`Geist Mono`, …).
    pub mono: Vec<String>,
    /// Text size in percent (100, 115, 130) — already applied to every size.
    pub scale: f32,
    /// Every type style, by name.
    pub styles: TypeStyles,
    /// The letter-spacing scale (`tracking-*`), in em.
    pub tracking: Tracking,
}

/// The letter-spacing scale (`tracking-*` tokens), in em.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tracking {
    /// `tracking-tightest` (-0.03)
    pub tightest: f32,
    /// `tracking-tighter` (-0.02)
    pub tighter: f32,
    /// `tracking-tight` (-0.015)
    pub tight: f32,
    /// `tracking-snug` (-0.01)
    pub snug: f32,
    /// `tracking-normal` (0)
    pub normal: f32,
    /// `tracking-wide` (0.06): the overline, the bar's keyboard letters
    pub wide: f32,
}

impl Tracking {
    const ZERO: Tracking = Tracking { tightest: 0.0, tighter: 0.0, tight: 0.0, snug: 0.0, normal: 0.0, wide: 0.0 };

    fn read(v: Option<&Value>, fb: &Tracking) -> Tracking {
        let f = |k: &str, d: f32| v.and_then(|v| v.get(k)).and_then(Value::as_f64).map_or(d, |x| x as f32);
        Tracking {
            tightest: f("tracking-tightest", fb.tightest),
            tighter: f("tracking-tighter", fb.tighter),
            tight: f("tracking-tight", fb.tight),
            snug: f("tracking-snug", fb.snug),
            normal: f("tracking-normal", fb.normal),
            wide: f("tracking-wide", fb.wide),
        }
    }
}

/// An easing curve, by the names the generator writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Easing {
    /// Even speed from start to end.
    Linear,
    /// Starts fast and slows to a stop.
    OutCubic,
    /// Speeds up, then slows to a stop.
    InOutCubic,
}

impl Easing {
    fn parse(s: &str) -> Option<Easing> {
        Some(match s {
            "Linear" => Easing::Linear,
            "OutCubic" => Easing::OutCubic,
            "InOutCubic" => Easing::InOutCubic,
            _ => return None,
        })
    }

    /// The curve at `t` in 0..=1. No overshoot, ever (design rule).
    pub fn apply(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Easing::Linear => t,
            Easing::OutCubic => 1.0 - (1.0 - t).powi(3),
            Easing::InOutCubic => {
                if t < 0.5 {
                    4.0 * t * t * t
                } else {
                    1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
                }
            }
        }
    }
}

/// The motion table. Durations are milliseconds as the generator writes them;
/// use [`Motion::fast`] and friends, which apply the speed and Reduce motion.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Motion {
    /// `durFast` in milliseconds.
    pub dur_fast: f32,
    /// `durBase` in milliseconds.
    pub dur_base: f32,
    /// `durSlow` in milliseconds.
    pub dur_slow: f32,
    /// `durDim` in milliseconds.
    pub dur_dim: f32,
    /// The curve for `durFast` motion.
    pub ease_fast: Easing,
    /// The curve for `durBase` motion.
    pub ease_base: Easing,
    /// The curve for `durSlow` motion.
    pub ease_slow: Easing,
    /// The curve for `durDim` motion.
    pub ease_dim: Easing,
    /// `[desktop.animations] speed`: durations are divided by it.
    pub speed: f32,
    /// Reduce motion is on: [`Motion::fast`] and friends return zero.
    pub reduce_motion: bool,
    /// How far things slide in, in pixels.
    pub slide_offset: f32,
}

impl Motion {
    const ZERO: Motion = Motion {
        dur_fast: 0.0,
        dur_base: 0.0,
        dur_slow: 0.0,
        dur_dim: 0.0,
        ease_fast: Easing::OutCubic,
        ease_base: Easing::OutCubic,
        ease_slow: Easing::InOutCubic,
        ease_dim: Easing::Linear,
        speed: 1.0,
        reduce_motion: false,
        slide_offset: 0.0,
    };

    fn ms(ms: f32) -> Duration {
        if ms <= 0.0 {
            return Duration::ZERO;
        }
        Duration::from_micros((ms * 1000.0).round() as u64)
    }
    /// `durFast` (hover, press, fades), as `ewe-theme` wrote it: the animation
    /// speed is already applied there, so it is never divided again here.
    pub fn fast(&self) -> Duration {
        Self::ms(self.dur_fast)
    }
    /// `durBase` (open, close, move). Under Reduce motion the generator makes
    /// it equal to `durFast`: things fade instead of travelling.
    pub fn base(&self) -> Duration {
        Self::ms(self.dur_base)
    }
    /// `durSlow` (large surfaces). Equal to `durFast` under Reduce motion.
    pub fn slow(&self) -> Duration {
        Self::ms(self.dur_slow)
    }
    /// `durDim` (dimming before the screen sleeps).
    pub fn dim(&self) -> Duration {
        Self::ms(self.dur_dim)
    }
    /// The duration of a *movement* (a slide, a thumb crossing a track, a
    /// zoom): `d`, or zero under Reduce motion, where things fade or jump
    /// instead of travelling (design system: Reduce motion turns slides and
    /// zooms into fades).
    pub fn travel(&self, d: Duration) -> Duration {
        if self.reduce_motion { Duration::ZERO } else { d }
    }
    /// The same table with every duration zero and Reduce motion on: for
    /// still screenshots, where everything must be drawn where it settles.
    pub fn still(self) -> Motion {
        Motion {
            dur_fast: 0.0,
            dur_base: 0.0,
            dur_slow: 0.0,
            dur_dim: 0.0,
            reduce_motion: true,
            slide_offset: 0.0,
            ..self
        }
    }
}

/// Window-level transparency, as the person set it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Surface {
    /// The bar is see-through (bar opacity below 100).
    pub glass: bool,
    /// The bar's (and the dock's) fill opacity, 0–1: `[desktop.theme]
    /// bar_opacity` as the generator resolved it (1 unless `glass`).
    pub bar_alpha: f32,
    /// The bar blurs what is behind it.
    pub blur: bool,
    /// Every window is at `opacity-app`, blurred behind.
    pub app_blur: bool,
    /// Window opacity (0–1); 1 unless `app_blur` is on.
    pub app_alpha: f32,
    /// Opacity of unfocused windows (0–1); 1 unless window transparency is on.
    pub inactive_alpha: f32,
    /// Increase contrast or Reduce transparency keeps every surface solid.
    pub solid: bool,
}

/// `[desktop.accessibility]`, as already applied to the tokens. Components never
/// branch on these (they read roles); they are here for apps that must, such as
/// a player deciding whether to animate a thumbnail strip.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Accessibility {
    /// Reduce motion is on.
    pub reduce_motion: bool,
    /// Reduce transparency is on.
    pub reduce_transparency: bool,
    /// Increase contrast is on.
    pub increase_contrast: bool,
    /// Text size in percent (100, 115, 130).
    pub text_scale: f32,
}

/// One accent preset (`accent_presets` in the token file): what the Accent
/// picker offers. `ink` is the check mark colour that reads on `color`.
#[derive(Debug, Clone, PartialEq)]
pub struct AccentPreset {
    /// The name the picker shows ("Ewellow").
    pub name: String,
    /// The accent color.
    pub color: Rgba,
    /// The check mark color on top of `color`.
    pub ink: Rgba,
}

impl AccentPreset {
    fn read_all(v: Option<&Value>, fb: &[AccentPreset]) -> Vec<AccentPreset> {
        let Some(list) = v.and_then(Value::as_array) else { return fb.to_vec() };
        let presets: Vec<AccentPreset> = list
            .iter()
            .filter_map(|p| {
                let name = p.get("name")?.as_str()?.to_string();
                let color = Rgba::parse(p.get("hex")?.as_str()?)?;
                // a preset without ink gets whichever of black/white contrasts more
                let ink = p.get("ink").and_then(Value::as_str).and_then(Rgba::parse).unwrap_or_else(|| {
                    let black = Rgba::from_rgba8(0, 0, 0, 255);
                    let white = Rgba::from_rgba8(255, 255, 255, 255);
                    if color.contrast(black) >= color.contrast(white) { black } else { white }
                });
                Some(AccentPreset { name, color, ink })
            })
            .collect();
        if presets.is_empty() { fb.to_vec() } else { presets }
    }
}

/// Which scheme produced these tokens.
#[derive(Debug, Clone, PartialEq)]
pub struct Scheme {
    /// The scheme's id (`ewe-dark`, or a user scheme's slug).
    pub slug: String,
    /// The name people see ("Ewe Dark").
    pub name: String,
    /// Whether the scheme ships with ewe.
    pub builtin: bool,
}

/// The whole token set.
#[derive(Debug, Clone, PartialEq)]
pub struct Tokens {
    /// Dark or light.
    pub mode: Mode,
    /// The scheme these tokens come from.
    pub scheme: Scheme,
    /// Every color role.
    pub color: Colors,
    /// Corner radii and stroke widths.
    pub shape: Shape,
    /// Font sizes, spacing, control and icon sizes.
    pub size: Sizes,
    /// Font families and the type scale.
    pub typography: Typography,
    /// Durations and easing curves.
    pub motion: Motion,
    /// Opacity presets.
    pub opacity: Opacity,
    /// The two shadows.
    pub shadow: Shadows,
    /// The linear gradients.
    pub gradient: Gradients,
    /// Window-level transparency.
    pub surface: Surface,
    /// The accessibility modes, already applied.
    pub accessibility: Accessibility,
    /// The accent presets the Accent picker offers (Ewellow first).
    pub accent_presets: Vec<AccentPreset>,
}

static DARK: OnceLock<Tokens> = OnceLock::new();
static LIGHT: OnceLock<Tokens> = OnceLock::new();

impl Tokens {
    /// Ewe Dark, as a fresh ewe writes it. The fallback when there is no file.
    pub fn ewe_dark() -> &'static Tokens {
        DARK.get_or_init(|| {
            let v = builtin_value("ewe-dark");
            Tokens::from_value_onto(&v, &Tokens::zero()).expect("the engine writes a v3 token file")
        })
    }

    /// Ewe Light, as a fresh ewe writes it.
    pub fn ewe_light() -> &'static Tokens {
        LIGHT.get_or_init(|| {
            let v = builtin_value("ewe-light");
            Tokens::from_value_onto(&v, Tokens::ewe_dark()).expect("the engine writes a v3 token file")
        })
    }

    /// The built-in set for a mode.
    pub fn builtin(mode: Mode) -> &'static Tokens {
        match mode {
            Mode::Dark => Tokens::ewe_dark(),
            Mode::Light => Tokens::ewe_light(),
        }
    }

    /// Read `theme-tokens.json` from its usual place; Ewe Dark when it is missing,
    /// unreadable or not version 3. `LIBEWE_SCHEME=ewe-light|ewe-dark` forces a
    /// built-in (screenshots and tests).
    pub fn load() -> Tokens {
        match std::env::var("LIBEWE_SCHEME").ok().as_deref() {
            Some("ewe-light") => return Tokens::ewe_light().clone(),
            Some("ewe-dark") => return Tokens::ewe_dark().clone(),
            _ => {}
        }
        Tokens::read(&tokens_path()).unwrap_or_else(|| Tokens::ewe_dark().clone())
    }

    /// Ewe Dark in the person's look, from `ewe.conf` at `conf`
    /// ([`ewe_theme::ewe_dark_look_json`]): what the lock screen and the
    /// power menu are drawn with, whatever the scheme. A missing or broken
    /// file gives the defaults' (plain Ewe Dark).
    pub fn ewe_dark_look(conf: &Path) -> Tokens {
        // never a panic: this runs while the screen locks
        let (cfg, _) = ewe_theme::read_conf(&conf.to_string_lossy());
        serde_json::from_str::<Value>(&ewe_theme::ewe_dark_look_json(&cfg))
            .ok()
            .and_then(|v| Tokens::from_value_onto(&v, Tokens::ewe_dark()))
            .unwrap_or_else(|| Tokens::ewe_dark().clone())
    }

    /// Read a token file; `None` when it is missing, unreadable or not version 3.
    pub fn read(path: &Path) -> Option<Tokens> {
        let text = std::fs::read_to_string(path).ok()?;
        Tokens::from_json(&text)
    }

    /// Parse a token document; `None` when it is not JSON or not version 3.
    pub fn from_json(text: &str) -> Option<Tokens> {
        let v: Value = serde_json::from_str(text).ok()?;
        Tokens::from_value(&v)
    }

    /// Build from a parsed document, falling back key by key to the built-in set
    /// of the document's own mode.
    pub fn from_value(v: &Value) -> Option<Tokens> {
        Tokens::from_value_onto(v, Tokens::builtin(mode_of(v)))
    }

    fn zero() -> Tokens {
        Tokens {
            mode: Mode::Dark,
            scheme: Scheme { slug: String::new(), name: String::new(), builtin: false },
            color: Colors::ZERO,
            shape: Shape::ZERO,
            size: Sizes::ZERO,
            typography: Typography {
                sans: vec!["Geist".into()],
                mono: vec!["Geist Mono".into()],
                scale: 100.0,
                styles: TypeStyles::ZERO,
                tracking: Tracking::ZERO,
            },
            motion: Motion::ZERO,
            opacity: Opacity::ZERO,
            shadow: Shadows { sm: None, float: None },
            gradient: Gradients {
                ewellow: Gradient { angle: 0.0, stops: Vec::new() },
                ember: Gradient { angle: 0.0, stops: Vec::new() },
                night: Gradient { angle: 0.0, stops: Vec::new() },
            },
            surface: Surface {
                glass: false,
                bar_alpha: 1.0,
                blur: false,
                app_blur: false,
                app_alpha: 1.0,
                inactive_alpha: 1.0,
                solid: false,
            },
            accessibility: Accessibility {
                reduce_motion: false,
                reduce_transparency: false,
                increase_contrast: false,
                text_scale: 100.0,
            },
            accent_presets: Vec::new(),
        }
    }

    fn from_value_onto(v: &Value, fb: &Tokens) -> Option<Tokens> {
        if v.get("version")?.as_u64()? != VERSION || !v.get("color")?.is_object() {
            return None;
        }
        let typ = v.get("type");
        let motion = v.get("motion");
        let easing = motion.and_then(|m| m.get("easing"));
        let ease = |k: &str, d: Easing| {
            easing.and_then(|e| e.get(k)).and_then(Value::as_str).and_then(Easing::parse).unwrap_or(d)
        };
        let f = |v: Option<&Value>, k: &str, d: f32| {
            v.and_then(|s| s.get(k)).and_then(Value::as_f64).map_or(d, |n| n as f32)
        };
        let b = |v: Option<&Value>, k: &str, d: bool| v.and_then(|s| s.get(k)).and_then(Value::as_bool).unwrap_or(d);
        let surface = v.get("surface");
        let acc = v.get("accessibility");
        let scheme = v.get("scheme");
        let sstr = |k: &str, d: &str| scheme.and_then(|s| s.get(k)).and_then(Value::as_str).unwrap_or(d).to_string();
        let stack = |k: &str, d: &[String]| {
            typ.and_then(|t| t.get(k))
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect::<Vec<_>>())
                .filter(|a| !a.is_empty())
                .unwrap_or_else(|| d.to_vec())
        };
        let shadows = v.get("shadow");
        let fm = &fb.motion;
        let fs = &fb.surface;
        let fa = &fb.accessibility;
        Some(Tokens {
            mode: mode_of(v),
            scheme: Scheme {
                slug: sstr("slug", &fb.scheme.slug),
                name: sstr("name", &fb.scheme.name),
                builtin: b(scheme, "builtin", false),
            },
            color: Colors::read(v.get("color"), &fb.color),
            shape: Shape::read(v, &fb.shape),
            size: Sizes::read(v, &fb.size),
            typography: Typography {
                sans: stack("sans", &fb.typography.sans),
                mono: stack("mono", &fb.typography.mono),
                scale: f(typ, "scale", fb.typography.scale),
                styles: TypeStyles::read(typ.and_then(|t| t.get("styles")), &fb.typography.styles),
                tracking: Tracking::read(typ.and_then(|t| t.get("tracking")), &fb.typography.tracking),
            },
            motion: Motion {
                dur_fast: f(motion, "durFast", fm.dur_fast),
                dur_base: f(motion, "durBase", fm.dur_base),
                dur_slow: f(motion, "durSlow", fm.dur_slow),
                dur_dim: f(motion, "durDim", fm.dur_dim),
                ease_fast: ease("fast", fm.ease_fast),
                ease_base: ease("base", fm.ease_base),
                ease_slow: ease("slow", fm.ease_slow),
                ease_dim: ease("dim", fm.ease_dim),
                speed: f(motion, "speed", fm.speed),
                reduce_motion: b(motion, "reduceMotion", fm.reduce_motion),
                slide_offset: f(motion, "slideOffset", fm.slide_offset),
            },
            opacity: Opacity::read(v, &fb.opacity),
            shadow: Shadows {
                sm: Shadow::read(shadows.and_then(|s| s.get("shadow-sm")), fb.shadow.sm),
                float: Shadow::read(shadows.and_then(|s| s.get("shadow-float")), fb.shadow.float),
            },
            gradient: Gradients::read(v.get("gradient"), &fb.gradient),
            surface: Surface {
                glass: b(surface, "glass", fs.glass),
                bar_alpha: f(surface, "bar_alpha", fs.bar_alpha),
                blur: b(surface, "blur", fs.blur),
                app_blur: b(surface, "app_blur", fs.app_blur),
                app_alpha: f(surface, "app_alpha", fs.app_alpha),
                inactive_alpha: f(surface, "inactive_alpha", fs.inactive_alpha),
                solid: b(surface, "solid", fs.solid),
            },
            accessibility: Accessibility {
                reduce_motion: b(acc, "reduce_motion", fa.reduce_motion),
                reduce_transparency: b(acc, "reduce_transparency", fa.reduce_transparency),
                increase_contrast: b(acc, "increase_contrast", fa.increase_contrast),
                text_scale: f(acc, "text_scale", fa.text_scale),
            },
            accent_presets: AccentPreset::read_all(v.get("accent_presets"), &fb.accent_presets),
        })
    }
}

/// A built-in scheme's token file, derived by the engine at the defaults.
fn builtin_value(slug: &str) -> Value {
    let json = ewe_theme::builtin_tokens_json(slug).expect("a built-in scheme");
    serde_json::from_str(&json).expect("the engine writes valid JSON")
}

fn mode_of(v: &Value) -> Mode {
    let variant = v
        .get("input")
        .and_then(|i| i.get("variant"))
        .or_else(|| v.get("scheme").and_then(|s| s.get("variant")))
        .and_then(Value::as_str);
    match variant {
        Some("light") => Mode::Light,
        _ => Mode::Dark,
    }
}

#[cfg(test)]
mod tests;
