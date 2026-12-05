//! Select and Combobox (`Select`, `Combobox` cards), on iced's `pick_list` and
//! `combo_box`.
//!
//! ```ignore
//! use ewe::widget::{select, combobox, ControlSize};
//! select(&LAYOUTS[..], self.layout.as_ref())
//!     .on_change(Msg::Layout)
//!     .label("Keyboard layout")
//!     .icon("keyboard")
//!     .placeholder("Choose…")
//! combobox(&self.zones, self.zone.as_ref())
//!     .placeholder("Search for a city")
//!     .on_change(Msg::Zone)
//!     .label("Time zone")
//!     .icon("globe")
//! ```
//!
//! The trigger is the Text field box with a `chevron-down` that points up while
//! the menu is open; the menu is the Menu surface below it. iced's menu cannot
//! draw a check on the selected row (it opens with that row highlighted
//! instead), disabled rows with a reason, or the typed part of a suggestion in
//! `accent-text`; with a leading icon its rows keep the icon's indent.

use std::borrow::Borrow;

use iced::widget::{button as iced_button, combo_box, container, pick_list, row, space, stack, text, text_input};
use iced::{Alignment, Length, Padding, Pixels};

use super::button::ControlSize;
use super::field::field;
use super::input::{Look, frame};
use crate::icon::{codepoint, icon};
use crate::theme::{self, Button as BtnClass, Container, Text as TextClass, TextField as InputClass, Theme, color, outline, rounded};
use crate::typography::{Type, styled};
use crate::{Element, font};

fn lucide_char(name: &str) -> char {
    codepoint(name).or_else(|| codepoint("circle-help")).unwrap_or('?')
}

/// The box outline in `danger`, drawn over a trigger that has no error class.
fn error_ring<'a, Message: 'a>() -> Element<'a, Message> {
    container(space())
        .width(Length::Fill)
        .height(Length::Fill)
        .class(Container::custom(|th: &Theme| {
            let t = th.tokens();
            iced::widget::container::Style {
                border: outline(t.color.danger, t.shape.field_border_width, t.shape.primary),
                ..iced::widget::container::Style::default()
            }
        }))
        .into()
}

// ---------------------------------------------------------------------------
// Select
// ---------------------------------------------------------------------------

/// A select. Build with [`select`].
pub struct Select<'a, T, L, V, Message>
where
    T: ToString + PartialEq + Clone + 'a,
    L: Borrow<[T]> + 'a,
    V: Borrow<T> + 'a,
{
    options: L,
    selected: Option<V>,
    on_change: Option<Box<dyn Fn(T) -> Message + 'a>>,
    placeholder: String,
    size: ControlSize,
    icon: Option<&'a str>,
    width: Length,
    disabled: bool,
    invalid: bool,
    label: Option<String>,
    helper: Option<String>,
    error: Option<String>,
    on_open: Option<Message>,
    on_close: Option<Message>,
}

/// A select over `options` with `selected` chosen. Without
/// [`Select::on_change`] it is disabled.
pub fn select<'a, T, L, V, Message>(options: L, selected: Option<V>) -> Select<'a, T, L, V, Message>
where
    T: ToString + PartialEq + Clone + 'a,
    L: Borrow<[T]> + 'a,
    V: Borrow<T> + 'a,
{
    Select {
        options,
        selected,
        on_change: None,
        placeholder: String::new(),
        size: ControlSize::Md,
        icon: None,
        width: Length::Fill,
        disabled: false,
        invalid: false,
        label: None,
        helper: None,
        error: None,
        on_open: None,
        on_close: None,
    }
}

impl<'a, T, L, V, Message> Select<'a, T, L, V, Message>
where
    T: ToString + PartialEq + Clone + 'a,
    L: Borrow<[T]> + 'a,
    V: Borrow<T> + 'a,
    Message: Clone + 'a,
{
    /// The option chosen in the menu.
    pub fn on_change(mut self, f: impl Fn(T) -> Message + 'a) -> Self {
        self.on_change = Some(Box::new(f));
        self
    }
    /// Shown while nothing is chosen ("Choose…").
    pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = placeholder.into();
        self
    }
    /// The Text field sizes: sm 24, md 28 (default), lg 32, xl 40.
    pub fn size(mut self, size: ControlSize) -> Self {
        self.size = size;
        self
    }
    /// A leading icon that describes the setting.
    pub fn icon(mut self, name: &'a str) -> Self {
        self.icon = Some(name);
        self
    }
    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.width = width.into();
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    /// The `danger` outline without a message.
    pub fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        self
    }
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
    pub fn helper(mut self, helper: impl Into<String>) -> Self {
        self.helper = Some(helper.into());
        self
    }
    pub fn error(mut self, error: impl Into<String>) -> Self {
        self.error = Some(error.into());
        self
    }
    pub fn error_maybe(mut self, error: Option<String>) -> Self {
        self.error = error;
        self
    }
    pub fn on_open(mut self, message: Message) -> Self {
        self.on_open = Some(message);
        self
    }
    pub fn on_close(mut self, message: Message) -> Self {
        self.on_close = Some(message);
        self
    }
}

impl<'a, T, L, V, Message> From<Select<'a, T, L, V, Message>> for Element<'a, Message>
where
    T: ToString + PartialEq + Clone + 'a,
    L: Borrow<[T]> + 'a,
    V: Borrow<T> + 'a,
    Message: Clone + 'a,
{
    fn from(sel: Select<'a, T, L, V, Message>) -> Self {
        let m = sel.size.field();
        let invalid = sel.invalid || sel.error.is_some();
        let lead = sel.icon.map(|_| m.icon + m.gap).unwrap_or(0.0);
        let on_change = if sel.disabled { None } else { sel.on_change };
        let trigger: Element<'a, Message> = if let Some(on_change) = on_change {
            let chevron = |name: &str| pick_list::Icon {
                font: font::ICONS,
                code_point: lucide_char(name),
                size: Some(Pixels(m.icon)),
                line_height: text::LineHeight::Absolute(Pixels(m.icon)),
                shaping: text::Shaping::Basic,
            };
            let pad_y = ((m.height - m.line_height) / 2.0).max(0.0);
            let mut list = pick_list(sel.options, sel.selected, on_change)
                .placeholder(sel.placeholder)
                .text_size(m.font_size)
                .text_line_height(Pixels(m.line_height))
                .font(font::SANS)
                .padding(Padding { top: pad_y, bottom: pad_y, left: m.padding_x + lead, right: m.padding_x })
                .handle(pick_list::Handle::Dynamic { closed: chevron("chevron-down"), open: chevron("chevron-up") })
                .width(sel.width);
            if let Some(msg) = sel.on_open {
                list = list.on_open(msg);
            }
            if let Some(msg) = sel.on_close {
                list = list.on_close(msg);
            }
            let mut layers = stack![list].width(sel.width);
            if let Some(name) = sel.icon {
                layers = layers.push(
                    container(icon(name).px(m.icon).class(TextClass::Muted))
                        .padding(Padding::from([0.0, m.padding_x]))
                        .height(Length::Fill)
                        .align_y(Alignment::Center),
                );
            }
            if invalid {
                layers = layers.push(error_ring());
            }
            layers.into()
        } else {
            let shown = sel.selected.as_ref().map(|v| v.borrow().to_string()).unwrap_or(sel.placeholder.clone());
            let mut r = row![].spacing(m.gap).align_y(Alignment::Center);
            if let Some(name) = sel.icon {
                r = r.push(icon(name).px(m.icon).class(TextClass::Disabled));
            }
            r = r.push(
                text(shown)
                    .size(m.font_size)
                    .line_height(Pixels(m.line_height))
                    .wrapping(text::Wrapping::None)
                    .width(Length::Fill)
                    .class(TextClass::Disabled),
            );
            r = r.push(icon("chevron-down").px(m.icon).class(TextClass::Disabled));
            frame(r, sel.size).width(sel.width).look(Look { disabled: true, ..Look::default() }).into()
        };
        if sel.label.is_none() && sel.helper.is_none() && sel.error.is_none() {
            return trigger;
        }
        let mut f = field(trigger).width(sel.width).helper_maybe(sel.helper).error_maybe(sel.error);
        if let Some(l) = sel.label {
            f = f.label(l);
        }
        f.into()
    }
}

// ---------------------------------------------------------------------------
// Combobox
// ---------------------------------------------------------------------------

type RemoveFn<'a, Message> = Box<dyn Fn(usize) -> Message + 'a>;
type StaticFn<T, Message> = Box<dyn Fn(T) -> Message + 'static>;

/// A combobox. Build with [`combobox`].
pub struct Combobox<'a, T, Message>
where
    T: std::fmt::Display + Clone + 'static,
{
    state: &'a combo_box::State<T>,
    selection: Option<T>,
    placeholder: String,
    on_change: Option<StaticFn<T, Message>>,
    on_input: Option<StaticFn<String, Message>>,
    on_open: Option<Message>,
    on_close: Option<Message>,
    size: ControlSize,
    icon: Option<&'a str>,
    width: Length,
    disabled: bool,
    invalid: bool,
    label: Option<String>,
    helper: Option<String>,
    error: Option<String>,
    chosen: Option<(Vec<String>, RemoveFn<'a, Message>)>,
}

/// A combobox over the options in `state` (which the app owns, built with
/// `combo_box::State::new(options)`) with `selection` chosen; suggestions
/// appear as people type. Without [`Combobox::on_change`] it is disabled.
pub fn combobox<'a, T, Message>(state: &'a combo_box::State<T>, selection: Option<&T>) -> Combobox<'a, T, Message>
where
    T: std::fmt::Display + Clone + 'static,
    Message: Clone + 'static,
{
    Combobox {
        state,
        selection: selection.cloned(),
        placeholder: String::new(),
        on_change: None,
        on_input: None,
        on_open: None,
        on_close: None,
        size: ControlSize::Md,
        icon: None,
        width: Length::Fill,
        disabled: false,
        invalid: false,
        label: None,
        helper: None,
        error: None,
        chosen: None,
    }
}

impl<'a, T, Message> Combobox<'a, T, Message>
where
    T: std::fmt::Display + Clone + 'static,
    Message: Clone + 'static,
{
    /// The suggestion chosen (click, or Enter on the highlighted one).
    pub fn on_change(mut self, f: impl Fn(T) -> Message + 'static) -> Self {
        self.on_change = Some(Box::new(f));
        self
    }
    /// What is typed so far (filtering happens in the state; this is for free text).
    pub fn on_input(mut self, f: impl Fn(String) -> Message + 'static) -> Self {
        self.on_input = Some(Box::new(f));
        self
    }
    /// What an empty field says ("Search for a city").
    pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = placeholder.into();
        self
    }
    pub fn on_open(mut self, message: Message) -> Self {
        self.on_open = Some(message);
        self
    }
    pub fn on_close(mut self, message: Message) -> Self {
        self.on_close = Some(message);
        self
    }
    pub fn size(mut self, size: ControlSize) -> Self {
        self.size = size;
        self
    }
    pub fn icon(mut self, name: &'a str) -> Self {
        self.icon = Some(name);
        self
    }
    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.width = width.into();
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    pub fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        self
    }
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
    pub fn helper(mut self, helper: impl Into<String>) -> Self {
        self.helper = Some(helper.into());
        self
    }
    pub fn error(mut self, error: impl Into<String>) -> Self {
        self.error = Some(error.into());
        self
    }
    /// Multiple values: the chosen ones as removable tags inside the field;
    /// `on_remove` gets the index of the tag whose `x` was clicked.
    pub fn chosen<S: Into<String>>(
        mut self,
        values: impl IntoIterator<Item = S>,
        on_remove: impl Fn(usize) -> Message + 'a,
    ) -> Self {
        self.chosen = Some((values.into_iter().map(Into::into).collect(), Box::new(on_remove)));
        self
    }
}

/// A removable tag inside an input (`.ewe-input .ewe-tag`).
fn input_tag<'a, Message: Clone + 'a>(label: String, on_remove: Message) -> Element<'a, Message> {
    let t = theme::tokens();
    let s = &t.size;
    let h = s.control_md - 3.0 * s.space_xs + t.shape.border_2;
    let remove = iced_button(container(icon("x").px(s.icon_xs)).center(s.line_xs))
        .padding(0)
        .width(s.line_xs)
        .height(s.line_xs)
        .on_press(on_remove)
        .class(BtnClass::custom(|th: &Theme, status| {
            let c = th.colors();
            let hot = matches!(status, iced_button::Status::Hovered | iced_button::Status::Pressed);
            iced_button::Style {
                background: hot.then(|| theme::bg(c.surface_pressed)),
                text_color: color(if hot { c.text_primary } else { c.text_secondary }),
                border: rounded(th.tokens().shape.full),
                ..iced_button::Style::default()
            }
        }));
    container(
        row![styled(Type::Caption, label).font(font::sans(iced::font::Weight::Medium)).wrapping(text::Wrapping::None), remove]
            .spacing(s.space_xxs)
            .align_y(Alignment::Center),
    )
    .padding(Padding { top: 0.0, bottom: 0.0, left: s.space_xs, right: s.space_xxs })
    .height(h)
    .center_y(h)
    .class(Container::custom(|th: &Theme| {
        let t = th.tokens();
        iced::widget::container::Style {
            text_color: Some(color(t.color.text_secondary)),
            border: outline(t.color.border_strong, t.shape.border_1, t.shape.full),
            ..iced::widget::container::Style::default()
        }
    }))
    .into()
}

impl<'a, T, Message> From<Combobox<'a, T, Message>> for Element<'a, Message>
where
    T: std::fmt::Display + Clone + 'static,
    Message: Clone + 'static,
{
    fn from(cb: Combobox<'a, T, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let m = cb.size.field();
        let invalid = cb.invalid || cb.error.is_some();
        let on_change = if cb.disabled { None } else { cb.on_change };
        let Some(on_change) = on_change else {
            // nothing to choose with: the selection (or placeholder) as plain text
            let shown = cb.selection.as_ref().map(ToString::to_string).unwrap_or(cb.placeholder);
            let mut r = row![].spacing(m.gap).align_y(Alignment::Center);
            if let Some(name) = cb.icon {
                r = r.push(icon(name).px(m.icon).class(TextClass::Disabled));
            }
            r = r.push(
                text(shown)
                    .size(m.font_size)
                    .line_height(Pixels(m.line_height))
                    .wrapping(text::Wrapping::None)
                    .width(Length::Fill)
                    .class(TextClass::Disabled),
            );
            let boxed = frame(r, cb.size).width(cb.width).look(Look { disabled: true, ..Look::default() });
            if cb.label.is_none() && cb.helper.is_none() && cb.error.is_none() {
                return boxed.into();
            }
            let mut f = field(boxed).width(cb.width).helper_maybe(cb.helper).error_maybe(cb.error);
            if let Some(l) = cb.label {
                f = f.label(l);
            }
            return f.into();
        };
        let mut inner = combo_box(cb.state, &cb.placeholder, cb.selection.as_ref(), on_change)
            .size(m.font_size)
            .line_height(Pixels(m.line_height))
            .font(font::SANS);
        if let Some(f) = cb.on_input {
            inner = inner.on_input(f);
        }
        if let Some(msg) = cb.on_open {
            inner = inner.on_open(msg);
        }
        if let Some(msg) = cb.on_close {
            inner = inner.on_close(msg);
        }
        if let Some(name) = cb.icon {
            inner = inner.icon(text_input::Icon {
                font: font::ICONS,
                code_point: lucide_char(name),
                size: Some(Pixels(m.icon)),
                spacing: m.gap,
                side: text_input::Side::Left,
            });
        }
        let boxed: Element<'a, Message> = match cb.chosen {
            Some((values, on_remove)) => {
                // tags and the input share one box that grows with them
                let mut r = row![].spacing(s.space_xxs).align_y(Alignment::Center);
                for (i, v) in values.into_iter().enumerate() {
                    r = r.push(input_tag(v, on_remove(i)));
                }
                r = r.push(
                    inner
                        .padding(Padding::from([0.0, s.space_xxs]))
                        .input_class(InputClass::Bare)
                        .width(Length::Fill),
                );
                frame(r, cb.size)
                    .grow(true)
                    .width(cb.width)
                    .padding(Padding::from([s.space_xxs, s.space_xs]))
                    .look(Look { error: invalid, ..Look::default() })
                    .into()
            }
            None => {
                let pad_y = ((m.height - m.line_height) / 2.0).max(0.0);
                inner
                    .padding(Padding { top: pad_y, bottom: pad_y, left: m.padding_x, right: m.padding_x })
                    .input_class(if invalid { InputClass::Error } else { InputClass::Default })
                    .width(cb.width)
                    .into()
            }
        };
        if cb.label.is_none() && cb.helper.is_none() && cb.error.is_none() {
            return boxed;
        }
        let mut f = field(boxed).width(cb.width).helper_maybe(cb.helper).error_maybe(cb.error);
        if let Some(l) = cb.label {
            f = f.label(l);
        }
        f.into()
    }
}
