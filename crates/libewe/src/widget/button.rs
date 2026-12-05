//! Button and Icon button (`design/system/components/Button`, `IconButton`).
//!
//! ```ignore
//! use ewe::widget::{button, icon_button, Variant, ControlSize};
//! button("Install").primary().on_press(Message::Install)
//! button("Options").icon("settings").trailing_icon("chevron-down")
//! icon_button("search", "Search").on_press(Message::Search)   // tooltip included
//! icon_button("wifi", "Wi-Fi").selected(on)                    // a toggle
//! ```

use iced::advanced::widget::Id;
use iced::widget::{button as iced_button, container, row, text, tooltip};
use iced::{Alignment, Length, Padding, Pixels};

use crate::focus::{Ring, focusable};
use crate::icon::{IconSize, icon};
use crate::theme::{self, Button as Class, Container, IconVariant};
use crate::{Element, font};

/// What a button looks like: the design system's four variants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Variant {
    /// The one main action of a view. Never two side by side.
    Primary,
    /// Other actions of equal weight. The default.
    #[default]
    Secondary,
    /// Low emphasis: Cancel, toolbars, panels.
    Ghost,
    /// Destructive actions that were confirmed first.
    Danger,
}

/// Control sizes: `control-sm` … `control-2xl`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ControlSize {
    /// 24px — dense toolbars.
    Sm,
    /// 28px — panels and dialogs. The default.
    #[default]
    Md,
    /// 32px.
    Lg,
    /// 40px — the installer, the launcher.
    Xl,
    /// 48px.
    Xxl,
}

/// Every measurement of a button at one size, from the active tokens.
#[derive(Debug, Clone, Copy)]
pub struct ButtonMetrics {
    pub height: f32,
    pub padding_x: f32,
    pub font_size: f32,
    pub line_height: f32,
    pub icon: f32,
    pub gap: f32,
}

impl ControlSize {
    /// The control height in pixels.
    pub fn height(self) -> f32 {
        let t = theme::tokens();
        let s = &t.size;
        match self {
            ControlSize::Sm => s.control_sm,
            ControlSize::Md => s.control_md,
            ControlSize::Lg => s.control_lg,
            ControlSize::Xl => s.control_xl,
            ControlSize::Xxl => s.control_2xl,
        }
    }

    /// The Button size table.
    pub fn button(self) -> ButtonMetrics {
        let t = theme::tokens();
        let s = &t.size;
        let m = |height, padding_x, font_size, line_height, icon, gap| ButtonMetrics {
            height, padding_x, font_size, line_height, icon, gap,
        };
        match self {
            ControlSize::Sm => m(s.control_sm, s.space_s, s.font_s, s.line_s, s.icon_sm, s.space_xs),
            ControlSize::Md => m(s.control_md, s.space_s + s.space_xs, s.font_md, s.line_md, s.icon_md, s.space_xs),
            ControlSize::Lg => m(s.control_lg, s.space_md, s.font_md, s.line_md, s.icon_md, s.space_xs),
            ControlSize::Xl => m(s.control_xl, s.space_md, s.font_lg, s.line_lg, s.icon_lg, s.space_s),
            ControlSize::Xxl => m(s.control_2xl, s.space_md + s.space_s, s.font_lg, s.line_lg, s.icon_lg, s.space_s),
        }
    }

    /// The Icon button size table: (box, icon).
    pub fn icon_button(self) -> (f32, f32) {
        let t = theme::tokens();
        let s = &t.size;
        match self {
            ControlSize::Sm => (s.control_sm, s.icon_sm),
            ControlSize::Md => (s.control_md, s.icon_md),
            ControlSize::Lg => (s.control_lg, s.icon_md),
            ControlSize::Xl => (s.control_xl, s.icon_lg),
            ControlSize::Xxl => (s.control_2xl, s.icon_xl),
        }
    }

    /// The icon size a button of this size uses.
    pub fn icon_size(self) -> IconSize {
        match self {
            ControlSize::Sm => IconSize::Sm,
            ControlSize::Md | ControlSize::Lg => IconSize::Md,
            ControlSize::Xl | ControlSize::Xxl => IconSize::Lg,
        }
    }
}

/// A labelled button. Build with [`button`].
pub struct Button<'a, Message> {
    label: String,
    variant: Variant,
    size: ControlSize,
    icon: Option<&'a str>,
    trailing: Option<&'a str>,
    on_press: Option<Message>,
    loading: bool,
    width: Length,
    id: Option<Id>,
    autofocus: bool,
}

/// A button with a label: sentence case, a verb first ("Install", "Restart now").
pub fn button<'a, Message>(label: impl Into<String>) -> Button<'a, Message> {
    Button {
        label: label.into(),
        variant: Variant::Secondary,
        size: ControlSize::Md,
        icon: None,
        trailing: None,
        on_press: None,
        loading: false,
        width: Length::Shrink,
        id: None,
        autofocus: false,
    }
}

impl<'a, Message: Clone + 'a> Button<'a, Message> {
    pub fn variant(mut self, variant: Variant) -> Self {
        self.variant = variant;
        self
    }
    /// Shorthand for `.variant(Variant::Primary)`.
    pub fn primary(self) -> Self {
        self.variant(Variant::Primary)
    }
    /// Shorthand for `.variant(Variant::Ghost)`.
    pub fn ghost(self) -> Self {
        self.variant(Variant::Ghost)
    }
    /// Shorthand for `.variant(Variant::Danger)`.
    pub fn danger(self) -> Self {
        self.variant(Variant::Danger)
    }
    pub fn size(mut self, size: ControlSize) -> Self {
        self.size = size;
        self
    }
    /// A leading Lucide icon.
    pub fn icon(mut self, name: &'a str) -> Self {
        self.icon = Some(name);
        self
    }
    /// A trailing Lucide icon — usually `chevron-down` on a button that opens a menu.
    pub fn trailing_icon(mut self, name: &'a str) -> Self {
        self.trailing = Some(name);
        self
    }
    /// The message to send when pressed. Without one the button is disabled.
    pub fn on_press(mut self, message: Message) -> Self {
        self.on_press = Some(message);
        self
    }
    pub fn on_press_maybe(mut self, message: Option<Message>) -> Self {
        self.on_press = message;
        self
    }
    /// Busy: the leading icon becomes a spinner glyph and clicks are ignored.
    /// Change the label to the ongoing action ("Installing…") while loading.
    pub fn loading(mut self, loading: bool) -> Self {
        self.loading = loading;
        self
    }
    /// Stretch to the available width (installer, narrow popups only).
    pub fn block(mut self) -> Self {
        self.width = Length::Fill;
        self
    }
    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.width = width.into();
        self
    }
    /// An id, so `focus::to(id)` can focus the button.
    pub fn id(mut self, id: impl Into<Id>) -> Self {
        self.id = Some(id.into());
        self
    }
    /// Start with keyboard focus (a dialog's default action). At most one per view.
    pub fn autofocus(mut self, autofocus: bool) -> Self {
        self.autofocus = autofocus;
        self
    }
}

impl<'a, Message: Clone + 'a> From<Button<'a, Message>> for Element<'a, Message> {
    fn from(b: Button<'a, Message>) -> Self {
        use crate::widget::spinner::{SpinnerSize, SpinnerTone, spinner};
        let m = b.size.button();
        let label = text(b.label)
            .size(m.font_size)
            .line_height(Pixels(m.line_height))
            .font(font::sans(iced::font::Weight::Medium))
            .wrapping(text::Wrapping::None);
        let mut content = row![].spacing(m.gap).align_y(Alignment::Center);
        if b.loading {
            // Loading: a Spinner replaces the leading icon (Button card).
            let size = match b.size {
                ControlSize::Sm => SpinnerSize::Sm,
                ControlSize::Md | ControlSize::Lg => SpinnerSize::Md,
                ControlSize::Xl | ControlSize::Xxl => SpinnerSize::Lg,
            };
            let tone = if b.variant == Variant::Primary { SpinnerTone::OnAccent } else { SpinnerTone::Neutral };
            content = content.push(spinner().size(size).tone(tone));
        } else if let Some(name) = b.icon {
            content = content.push(icon(name).px(m.icon));
        }
        content = content.push(label);
        if let Some(name) = b.trailing {
            content = content.push(icon(name).px(m.icon));
        }
        let variant = b.variant;
        let paint = move |v: Variant| match v {
            Variant::Primary => Class::Primary,
            Variant::Secondary => Class::Secondary,
            Variant::Ghost => Class::Ghost,
            Variant::Danger => Class::Danger,
        };
        // A loading button ignores clicks but keeps its variant's look (it is
        // busy, not disabled): no on_press, painted as the variant at rest.
        let class = if b.loading {
            Class::custom(move |theme, _status| {
                <crate::Theme as iced::widget::button::Catalog>::style(theme, &paint(variant), iced::widget::button::Status::Active)
            })
        } else {
            paint(variant)
        };
        let on_press = if b.loading { None } else { b.on_press };
        let btn = iced_button(container(content).center_y(Length::Fill).center_x(b.width))
            .padding(Padding::from([0.0, m.padding_x]))
            .height(m.height)
            .width(b.width)
            .on_press_maybe(on_press.clone())
            .class(class);
        let mut f = focusable(btn)
            .on_activate_maybe(on_press)
            .ring(Ring::Outside)
            .radius(theme::tokens().shape.primary)
            .autofocus(b.autofocus);
        if let Some(id) = b.id {
            f = f.id(id);
        }
        f.into()
    }
}

/// An icon-only button. Build with [`icon_button`].
pub struct IconButton<'a, Message> {
    icon: &'a str,
    label: String,
    variant: IconVariant,
    size: ControlSize,
    round: bool,
    selected: bool,
    on_press: Option<Message>,
    tooltip: bool,
}

/// An icon button. `label` is the accessible name and the tooltip (required by
/// the design system: an icon button never goes without one).
pub fn icon_button<'a, Message>(icon: &'a str, label: impl Into<String>) -> IconButton<'a, Message> {
    IconButton {
        icon,
        label: label.into(),
        variant: IconVariant::Ghost,
        size: ControlSize::Md,
        round: false,
        selected: false,
        on_press: None,
        tooltip: true,
    }
}

impl<'a, Message: Clone + 'a> IconButton<'a, Message> {
    pub fn variant(mut self, variant: IconVariant) -> Self {
        self.variant = variant;
        self
    }
    pub fn size(mut self, size: ControlSize) -> Self {
        self.size = size;
        self
    }
    /// Fully rounded — the main media control.
    pub fn round(mut self, round: bool) -> Self {
        self.round = round;
        self
    }
    /// The toggle-on state (Wi-Fi on, Mute on): `accent-subtle` with an `accent-text` icon.
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
    pub fn on_press(mut self, message: Message) -> Self {
        self.on_press = Some(message);
        self
    }
    pub fn on_press_maybe(mut self, message: Option<Message>) -> Self {
        self.on_press = message;
        self
    }
    /// Leave the tooltip out — only when the label is visible right next to it.
    pub fn no_tooltip(mut self) -> Self {
        self.tooltip = false;
        self
    }
}

impl<'a, Message: Clone + 'a> From<IconButton<'a, Message>> for Element<'a, Message> {
    fn from(b: IconButton<'a, Message>) -> Self {
        let (side, glyph) = b.size.icon_button();
        let s = &theme::tokens().shape;
        let btn = iced_button(container(icon(b.icon).px(glyph)).center(Length::Fill))
            .padding(0)
            .width(side)
            .height(side)
            .on_press_maybe(b.on_press.clone())
            .class(Class::Icon { variant: b.variant, round: b.round, selected: b.selected });
        let btn = focusable(btn)
            .on_activate_maybe(b.on_press)
            .ring(Ring::Outside)
            .radius(if b.round { s.full } else { s.primary });
        if b.tooltip { with_tooltip(btn, b.label) } else { btn.into() }
    }
}

/// Wrap any element in an ewe tooltip (`Tooltip` component: overlay surface,
/// `slight` radius, 12/16 text, below the control, after a short delay).
pub fn with_tooltip<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    label: impl Into<String>,
) -> Element<'a, Message> {
    let t = theme::tokens();
    let s = &t.size;
    let tip = container(text(label.into()).size(s.font_s).line_height(Pixels(s.line_s)).font(font::SANS))
        .padding(Padding::from([s.space_xxs, s.space_s]))
        .class(Container::Tooltip);
    tooltip(content, tip, tooltip::Position::Bottom)
        .gap(s.space_xs)
        .delay(std::time::Duration::from_millis(500))
        .snap_within_viewport(true)
        .into()
}
