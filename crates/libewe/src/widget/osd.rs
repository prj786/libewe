//! The on-screen display (`OSD` card): volume, brightness, the microphone,
//! the keyboard layout and Caps Lock, confirmed for a moment.
//!
//! A pill `control-2xl` (48) tall and 280px wide (`panel-sm − space-lg −
//! space-md − space-s`), `surface-overlay`, 1px `border-subtle`, fully
//! rounded, `shadow-float`, `space-md` side padding, `space-s + space-xs`
//! between its parts: a 20px glyph that follows the level (`volume-1`,
//! `volume-2`, `volume-x`), the level as a Slider — or a short message
//! ("Georgian", "Caps Lock on") — and the value in Geist Mono 12px on the
//! right: the percentage, "Muted", or the layout's code. Muted or off: the
//! glyph in `danger`, the slider in `text-disabled`.
//!
//! The shell shows it 48px above the bottom edge of the focused output for
//! 1.5 seconds after the last change (an Overlay surface; hovering keeps it
//! and lets the person drag: `on_change`).

use iced::widget::{container, row, text};
use iced::{Alignment, Length};

use crate::icon::{IconSize, icon};
use crate::theme::{self, Container, Text as TextClass, Tone};
use crate::widget::slider::slider;
use crate::{Element, font, tr};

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

    fn glyph(&self) -> &'static str {
        match self.kind {
            OsdKind::Volume if self.muted || self.value <= 0.0 => "volume-x",
            OsdKind::Volume if self.value < 50.0 => "volume-1",
            OsdKind::Volume => "volume-2",
            OsdKind::Brightness if self.value < 50.0 => "sun-dim",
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
            (None, false) => {
                let mut sl = slider(0.0..=100.0, o.value.clamp(0.0, 100.0));
                if !o.muted
                    && let Some(f) = o.on_change
                {
                    sl = sl.on_change(f);
                }
                container(sl).width(Length::Fill).into()
            }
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
