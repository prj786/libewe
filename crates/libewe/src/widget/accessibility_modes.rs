//! Accessibility modes (`design/system/components/AccessibilityModes`): how the
//! whole desktop looks and moves, without changing its layout (Settings →
//! Accessibility).
//!
//! ```ignore
//! use ewe::widget::{accessibility_modes, AccessibilitySettings};
//! accessibility_modes(self.modes).on_change(Msg::Modes)   // Fn(AccessibilitySettings)
//! ```
//!
//! A list well of four rows, each with a 32px icon tile, the mode's name and
//! what it does: **Reduce motion** (`move`), **Reduce transparency**
//! (`blend`) and **Increase contrast** (`contrast`) with switches, and **Text
//! size** (`type`) with a stepped slider — 100, 115 or 130% — and its value.
//!
//! The modes are role remaps that `ewe-theme` writes into the tokens
//! (`[desktop.accessibility]`); components never branch on them. The app reads
//! and writes the values (`ewe-conf set`); the widget never touches `ewe.conf`.

use iced::Length;

use crate::Element;
use crate::theme;
use crate::widget::list::{list, list_row};
use crate::widget::slider::slider;
use crate::widget::switch::switch;

/// `[desktop.accessibility]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccessibilitySettings {
    pub reduce_motion: bool,
    pub reduce_transparency: bool,
    pub increase_contrast: bool,
    /// 100, 115 or 130 (percent).
    pub text_scale: u16,
}

impl Default for AccessibilitySettings {
    fn default() -> Self {
        AccessibilitySettings {
            reduce_motion: false,
            reduce_transparency: false,
            increase_contrast: false,
            text_scale: 100,
        }
    }
}

impl AccessibilitySettings {
    /// The text sizes offered (percent).
    pub const TEXT_SCALES: [u16; 3] = [100, 115, 130];

    /// The settings as the tokens carry them (already applied).
    pub fn from_tokens(t: &theme::Tokens) -> AccessibilitySettings {
        let a = &t.accessibility;
        AccessibilitySettings {
            reduce_motion: a.reduce_motion,
            reduce_transparency: a.reduce_transparency,
            increase_contrast: a.increase_contrast,
            text_scale: nearest_scale(a.text_scale),
        }
    }
}

/// The offered text size nearest to `percent`.
pub fn nearest_scale(percent: f32) -> u16 {
    AccessibilitySettings::TEXT_SCALES
        .into_iter()
        .min_by(|a, b| (f32::from(*a) - percent).abs().total_cmp(&(f32::from(*b) - percent).abs()))
        .unwrap_or(100)
}

/// The Accessibility list. Build with [`accessibility_modes`].
pub struct AccessibilityModes<'a, Message> {
    value: AccessibilitySettings,
    on_change: Option<std::rc::Rc<dyn Fn(AccessibilitySettings) -> Message + 'a>>,
}

/// The four modes, set to `value`.
pub fn accessibility_modes<'a, Message>(value: AccessibilitySettings) -> AccessibilityModes<'a, Message> {
    AccessibilityModes { value, on_change: None }
}

impl<'a, Message: Clone + 'a> AccessibilityModes<'a, Message> {
    /// The new settings. Without it the rows only show.
    pub fn on_change(mut self, f: impl Fn(AccessibilitySettings) -> Message + 'a) -> Self {
        self.on_change = Some(std::rc::Rc::new(f));
        self
    }
}

impl<'a, Message: Clone + 'a> From<AccessibilityModes<'a, Message>> for Element<'a, Message> {
    fn from(m: AccessibilityModes<'a, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let v = m.value;
        let toggle = |on: bool, set: fn(&mut AccessibilitySettings, bool)| {
            let mut sw = switch(on);
            if let Some(f) = m.on_change.clone() {
                sw = sw.on_toggle(move |b| {
                    let mut next = v;
                    set(&mut next, b);
                    f(next)
                });
            }
            sw
        };
        let row = |title: &str,
                   description: &str,
                   tile: &'a str,
                   on: bool,
                   set: fn(&mut AccessibilitySettings, bool)| {
            list_row(crate::tr!(title)).description(crate::tr!(description)).tile(tile).trailing(toggle(on, set)).into()
        };
        let mut size = slider(100.0..=130.0, f32::from(nearest_scale(f32::from(v.text_scale))))
            .step(15.0)
            .value_label(format!("{}%", nearest_scale(f32::from(v.text_scale))))
            .width(Length::Fixed(5.0 * s.control_md));
        if let Some(f) = m.on_change.clone() {
            size = size.on_change(move |x| f(AccessibilitySettings { text_scale: nearest_scale(x), ..v }));
        }
        list([
            row("libewe-reduce-motion", "libewe-reduce-motion-description", "move", v.reduce_motion, |s, b| {
                s.reduce_motion = b
            }),
            row(
                "libewe-reduce-transparency",
                "libewe-reduce-transparency-description",
                "blend",
                v.reduce_transparency,
                |s, b| s.reduce_transparency = b,
            ),
            row(
                "libewe-increase-contrast",
                "libewe-increase-contrast-description",
                "contrast",
                v.increase_contrast,
                |s, b| s.increase_contrast = b,
            ),
            list_row(crate::tr!("libewe-text-size")).tile("type").trailing(size).into(),
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_size_snaps_to_the_offered_steps() {
        assert_eq!(nearest_scale(100.0), 100);
        assert_eq!(nearest_scale(112.0), 115);
        assert_eq!(nearest_scale(125.0), 130);
        assert_eq!(nearest_scale(200.0), 130);
        let t = AccessibilitySettings::from_tokens(theme::Tokens::ewe_dark());
        assert_eq!(t, AccessibilitySettings::default());
    }
}
