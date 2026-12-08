//! A desktop widget's frame (`Desktop widgets` card): the Glass card a
//! plugin's widget sits in on the wallpaper, its hover toolbar, and arrange
//! mode.
//!
//! - The card: `glass-raised`, 1px `glass-border`, `rounded`, `space-s +
//!   space-xs` × `space-md` padding. The widget draws its own content with
//!   the normal type and components.
//! - Pointing at it shows a toolbar inside its top-right corner: a
//!   `surface-overlay` pill with a `border-subtle` edge and two `control-sm`
//!   buttons — the grip (`grip-vertical`; `lock` while locked, a click
//!   unlocks) and the pin (`accent-subtle` + `accent-text` while pinned).
//! - Arrange mode: a 1px `accent` outline `space-xs` outside it (dashed in
//!   the card; iced draws solid lines), and above it a row of chips — the
//!   name (solid `accent`), "Pinned", "Lock" (`accent-subtle` when on) and
//!   "Hide". It lifts (`shadow-float`) while dragged.
//!
//! Moving it is the desktop surface's: the shell places the frame and saves
//! where a drag ends. The frame reports the person's choices: `on_pin`,
//! `on_lock` (each with the state asked for) and `on_hide`.

use iced::widget::{button as iced_button, column, container, hover, row, text};
use iced::{Alignment, Length, Padding};

use crate::focus::{Ring, focusable};
use crate::icon::{IconSize, icon};
use crate::theme::{self, Button as BtnClass, Container};
use crate::widget::button::icon_button;
use crate::widget::size::ControlSize;
use crate::{Element, font, tr};

/// A desktop widget's frame. Build with [`desktop_widget`].
pub struct DesktopWidget<'a, Message> {
    content: Element<'a, Message>,
    name: String,
    pinned: bool,
    locked: bool,
    arranging: bool,
    dragging: bool,
    on_pin: Option<Box<dyn Fn(bool) -> Message + 'a>>,
    on_lock: Option<Box<dyn Fn(bool) -> Message + 'a>>,
    on_hide: Option<Message>,
}

/// The frame around a widget's content; `name` is the plugin's widget name.
pub fn desktop_widget<'a, Message>(
    content: impl Into<Element<'a, Message>>,
    name: impl Into<String>,
) -> DesktopWidget<'a, Message> {
    DesktopWidget {
        content: content.into(),
        name: name.into(),
        pinned: false,
        locked: false,
        arranging: false,
        dragging: false,
        on_pin: None,
        on_lock: None,
        on_hide: None,
    }
}

impl<'a, Message: Clone + 'a> DesktopWidget<'a, Message> {
    /// Kept above the windows.
    pub fn pinned(mut self, pinned: bool) -> Self {
        self.pinned = pinned;
        self
    }

    /// Dragging is off.
    pub fn locked(mut self, locked: bool) -> Self {
        self.locked = locked;
        self
    }

    /// Arrange mode (Super+Shift+W): the outline and the chips.
    pub fn arranging(mut self, arranging: bool) -> Self {
        self.arranging = arranging;
        self
    }

    /// Being dragged: it lifts.
    pub fn dragging(mut self, dragging: bool) -> Self {
        self.dragging = dragging;
        self
    }

    /// The pin (toolbar, or the "Pinned" chip): the state asked for.
    pub fn on_pin(mut self, f: impl Fn(bool) -> Message + 'a) -> Self {
        self.on_pin = Some(Box::new(f));
        self
    }

    /// The lock (a click on the grip while locked, or the "Lock" chip).
    pub fn on_lock(mut self, f: impl Fn(bool) -> Message + 'a) -> Self {
        self.on_lock = Some(Box::new(f));
        self
    }

    /// The "Hide" chip.
    pub fn on_hide(mut self, message: Message) -> Self {
        self.on_hide = Some(message);
        self
    }
}

/// An arrange-mode chip.
fn chip<'a, Message: Clone + 'a>(
    label: String,
    glyph: Option<&'a str>,
    on: bool,
    name: bool,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    let s = theme::tokens().size;
    let mut r = row![].spacing(s.space_xs).align_y(Alignment::Center);
    if let Some(g) = glyph {
        r = r.push(icon(g).size(IconSize::Xs));
    }
    let weight = if name { 600 } else { 500 };
    r = r.push(text(label).size(s.font_xs).font(font::sans(font::weight(weight))));
    let btn = iced_button(container(r).center_y(Length::Fill))
        .padding([0.0, s.space_s])
        .height(s.control_sm)
        .on_press_maybe(if name { None } else { on_press.clone() })
        .class(BtnClass::Chip { on, name });
    if name {
        btn.into()
    } else {
        focusable(btn).on_activate_maybe(on_press).ring(Ring::Outside).radius(theme::tokens().shape.full).into()
    }
}

impl<'a, Message: Clone + 'a> From<DesktopWidget<'a, Message>> for Element<'a, Message> {
    fn from(w: DesktopWidget<'a, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let card = container(w.content).padding([s.space_s + s.space_xs, s.space_md]).class(Container::Glass);

        let pin = w.on_pin.as_ref().map(|f| f(!w.pinned));
        let lock = w.on_lock.as_ref().map(|f| f(!w.locked));
        if w.arranging {
            let chips = row![
                chip(w.name, None, false, true, None),
                chip(tr!("libewe-widget-pinned"), Some("pin"), w.pinned, false, pin),
                chip(tr!("libewe-widget-lock"), Some("lock"), w.locked, false, lock),
                chip(tr!("libewe-widget-hide"), Some("eye-off"), false, false, w.on_hide),
            ]
            .spacing(s.space_xs);
            // the outline `space-xs` outside the card
            let outlined = container(card).padding(s.space_xs).class(Container::Arranging { dragging: w.dragging });
            return column![chips, outlined].spacing(s.space_s).into();
        }

        // the hover toolbar: grip (or the lock that unlocks) and the pin
        let grip: Element<'a, Message> = if w.locked {
            icon_button("lock", tr!("libewe-widget-unlock")).size(ControlSize::Sm).on_press_maybe(lock).into()
        } else {
            icon_button("grip-vertical", tr!("libewe-widget-move")).size(ControlSize::Sm).into()
        };
        let pin_label = if w.pinned { tr!("libewe-widget-unpin") } else { tr!("libewe-widget-pin") };
        let pin_button = icon_button("pin", pin_label).size(ControlSize::Sm).selected(w.pinned).on_press_maybe(pin);
        let toolbar = container(row![grip, pin_button].spacing(s.space_xxs))
            .padding(s.space_xxs)
            .class(Container::Pill { float: false });
        let at = container(toolbar)
            .padding(Padding { top: s.space_xs, right: s.space_xs, ..Padding::ZERO })
            .align_right(Length::Fill);
        let framed = container(card).padding(s.space_xs);
        hover(framed, at)
    }
}
