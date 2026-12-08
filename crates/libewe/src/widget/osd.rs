//! The on-screen display (`OSD` card): volume, brightness, the microphone,
//! the keyboard layout and Caps Lock, confirmed for a moment.
//!
//! A pill `control-2xl` (48) tall and 280px wide (`panel-sm − space-lg −
//! space-md − space-s`), `surface-overlay`, 1px `border-subtle`, fully
//! rounded, `shadow-float`, `space-md` side padding, `space-s + space-xs`
//! between its parts: a 20px glyph that follows the level (`volume-1` under
//! half, `volume-2`, `volume-x` muted; `sun` for the brightness), the level
//! — or a short message ("Georgian", "Caps Lock on") — and the value in
//! Geist Mono 12px on the right: the percentage, "Muted", or the layout's
//! code. Muted or off: the glyph in `danger`, the level in `text-disabled`.
//!
//! The level is the lg Slider's track (`space-s` tall, `surface-hover`,
//! the fill in `accent`) with no thumb while nothing can drag it — the
//! shell's OSD is click-through (`Osd.qml`); with [`Osd::on_change`] it is
//! the lg Slider itself.
//!
//! The shell shows it 48px above the bottom edge of the focused output for
//! 1.5 seconds after the last change (an Overlay surface; hovering keeps it
//! and lets the person drag: `on_change`).

use iced::widget::{container, row, text};
use iced::{Alignment, Length};

use crate::icon::{IconSize, icon};
use crate::theme::{self, Container, Text as TextClass, Tone};
use crate::widget::size::ControlSize;
use crate::widget::slider::slider;
use crate::{Element, font, tr};

/// The level as the lg Slider's bare track: `space-s` tall, fully rounded,
/// `surface-hover`, filled to `value` (0–100) in `accent` — `text-disabled`
/// when muted.
fn level<'a, Message: 'a>(value: f32, muted: bool) -> Element<'a, Message> {
    let t = theme::tokens();
    let (h, full) = (t.size.space_s, t.shape.full);
    let ink = if muted { t.color.text_disabled } else { t.color.accent };
    // the fill as a share of the track, in thousandths (iced's portions)
    let k = (value.clamp(0.0, 100.0) * 10.0).round() as u16;
    let mut r = row![].width(Length::Fill).height(h);
    if k > 0 {
        r = r.push(
            container(crate::widget::space())
                .width(Length::FillPortion(k))
                .height(h)
                .class(Container::fill_rounded(ink, full)),
        );
    }
    if k < 1000 {
        r = r.push(crate::widget::space().width(Length::FillPortion(1000 - k)));
    }
    container(r).width(Length::Fill).height(h).class(Container::Track).into()
}

/// How long the OSD stays after the last change (`OSD` card).
pub const TIMEOUT: std::time::Duration = std::time::Duration::from_millis(1500);

/// What changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OsdKind {
    /// The output volume.
    Volume,
    /// The screen's brightness.
    Brightness,
    /// The microphone (its level, or on and off).
    Mic,
    /// The keyboard layout (a message: its name; the value: its code).
    Layout,
    /// Caps Lock (a message).
    CapsLock,
}

/// An OSD. Build with [`osd`].
pub struct Osd<'a, Message> {
    kind: OsdKind,
    value: f32,
    muted: bool,
    label: Option<String>,
    code: Option<String>,
    on_change: Option<Box<dyn Fn(f32) -> Message + 'a>>,
}

/// An OSD for `kind` at `value` (0–100; ignored by a message OSD).
pub fn osd<'a, Message>(kind: OsdKind, value: f32) -> Osd<'a, Message> {
    Osd { kind, value, muted: false, label: None, code: None, on_change: None }
}

impl<'a, Message: Clone + 'a> Osd<'a, Message> {
    /// Muted, or off.
    pub fn muted(mut self, muted: bool) -> Self {
        self.muted = muted;
        self
    }

    /// The message instead of a slider ("Georgian", "Caps Lock on").
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// The value on the right for a message OSD (the layout's code: "KA").
    pub fn code(mut self, code: impl Into<String>) -> Self {
        self.code = Some(code.into());
        self
    }

    /// Dragging the slider (while the pointer keeps the OSD open). Without
    /// it the slider is drawn inert, in `text-disabled` (the muted look).
    pub fn on_change(mut self, f: impl Fn(f32) -> Message + 'a) -> Self {
        self.on_change = Some(Box::new(f));
        self
    }

    /// `Osd.qml`'s glyphs: muted `volume-x`, under half `volume-1` (silent
    /// but not muted too), else `volume-2`; the brightness is always `sun`.
    fn glyph(&self) -> &'static str {
        match self.kind {
            OsdKind::Volume if self.muted => "volume-x",
            OsdKind::Volume if self.value < 50.0 => "volume-1",
            OsdKind::Volume => "volume-2",
            OsdKind::Brightness => "sun",
            OsdKind::Mic if self.muted => "mic-off",
            OsdKind::Mic => "mic",
            OsdKind::Layout => "keyboard",
            OsdKind::CapsLock => "arrow-big-up",
        }
    }
}

impl<'a, Message: Clone + 'a> From<Osd<'a, Message>> for Element<'a, Message> {
    fn from(o: Osd<'a, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let ink = if o.muted { TextClass::Tone(Tone::Danger) } else { TextClass::Primary };
        let glyph = icon(o.glyph()).size(IconSize::Lg).class(ink);
        let mono = |v: String| {
            text(v)
                .size(s.font_s)
                .font(font::mono(font::weight(500)))
                .class(TextClass::Secondary)
                .align_x(iced::alignment::Horizontal::Right)
        };
        let message_kind = matches!(o.kind, OsdKind::Layout | OsdKind::CapsLock);
        let body: Element<'a, Message> = match (&o.label, message_kind) {
            (Some(l), _) => text(l.clone())
                .size(s.font_md)
                .font(font::sans(font::weight(500)))
                .class(TextClass::Primary)
                .width(Length::Fill)
                .into(),
            (None, true) => crate::widget::space().width(Length::Fill).into(),
            (None, false) => match o.on_change.filter(|_| !o.muted) {
                Some(f) => container(slider(0.0..=100.0, o.value.clamp(0.0, 100.0)).size(ControlSize::Lg).on_change(f))
                    .width(Length::Fill)
                    .into(),
                None => level(o.value, o.muted),
            },
        };
        let value = match (o.muted, message_kind, o.code) {
            (_, true, Some(code)) => Some(code),
            (_, true, None) => None,
            (true, false, _) => Some(tr!("libewe-osd-muted")),
            (false, false, _) => Some(format!("{}%", o.value.clamp(0.0, 100.0).round())),
        };
        let mut r = row![glyph, body].spacing(s.space_s + s.space_xs).align_y(Alignment::Center);
        if let Some(v) = value {
            r = r.push(container(mono(v)).width(s.space_lg + s.space_xs).align_right(s.space_lg + s.space_xs));
        }
        container(r)
            .padding([0.0, s.space_md])
            .width(s.panel_sm - s.space_lg - s.space_md - s.space_s)
            .height(s.control_2xl)
            .center_y(s.control_2xl)
            .class(Container::Pill { float: true })
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glyphs_follow_the_shell() {
        let g = |kind, value, muted| osd::<()>(kind, value).muted(muted).glyph();
        assert_eq!(g(OsdKind::Volume, 64.0, false), "volume-2");
        assert_eq!(g(OsdKind::Volume, 40.0, false), "volume-1");
        assert_eq!(g(OsdKind::Volume, 0.0, false), "volume-1", "silent is not muted");
        assert_eq!(g(OsdKind::Volume, 64.0, true), "volume-x");
        assert_eq!(g(OsdKind::Brightness, 10.0, false), "sun");
        assert_eq!(g(OsdKind::Brightness, 90.0, false), "sun");
    }
}
