//! List well, List row and Section header (`ListRow`, `SectionHeader` cards).
//!
//! ```ignore
//! use ewe::widget::{list, list_row, section_header, toggler};
//! column![
//!     section_header("Night light").overline(),
//!     list([
//!         list_row("Night light").description("Warmer colors in the evening")
//!             .tile("moon").trailing(toggler(on).on_toggle(Msg::Night)).into(),
//!         list_row("Schedule").trailing_value("Sunset to sunrise").chevron()
//!             .on_press(Msg::OpenSchedule).into(),
//!     ]),
//! ]
//! ```

use iced::widget::{button as iced_button, column, container, row, rule, space, text};
use iced::{Alignment, Length, Padding, Pixels};

use crate::focus::{self, Ring, focusable};
use crate::icon::icon;
use crate::theme::{self, Button as BtnClass, Container, Text as TextClass};
use crate::typography::{Type, apply};
use crate::widget::ellipsis::ellipsis;
use crate::{Element, font};

/// Where a list well sits: inside a pane (`surface-overlay`, the app shell's
/// rule) or straight on the window ground (`surface-raised`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Well {
    #[default]
    InPane,
    OnWindow,
}

/// A list well holding rows, separated by an inset 1px divider.
pub fn list<'a, Message: 'a>(rows: impl IntoIterator<Item = Element<'a, Message>>) -> Element<'a, Message> {
    list_in(Well::InPane, true, rows)
}

/// A list well with a placement and a choice of dividers (short lists may go
/// without). Up and Down move keyboard focus between the rows (or the controls
/// in them) once one is focused.
pub fn list_in<'a, Message: 'a>(
    well: Well,
    dividers: bool,
    rows: impl IntoIterator<Item = Element<'a, Message>>,
) -> Element<'a, Message> {
    let t = theme::tokens();
    let s = &t.size;
    let mut col = column![].width(Length::Fill);
    for (i, r) in rows.into_iter().enumerate() {
        if dividers && i > 0 {
            col = col.push(container(rule::horizontal(t.shape.border_1)).padding(Padding {
                top: s.space_xxs,
                bottom: s.space_xxs,
                left: s.space_s,
                right: s.space_s,
            }));
        }
        col = col.push(r);
    }
    container(focus::group(col).axis(focus::Axis::Vertical))
        .padding(s.space_xs)
        .width(Length::Fill)
        .class(match well {
            Well::InPane => Container::List,
            Well::OnWindow => Container::ListRaised,
        })
        .into()
}

/// Row heights: Dense 28, Default 32, Tall 48.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Density {
    Dense,
    #[default]
    Default,
    Tall,
}

/// What leads a row.
pub enum Lead<'a, Message> {
    /// A 16px icon in `text-secondary` (`accent-text` when selected).
    Icon(&'a str),
    /// A 32px tile with a 16px icon (settings rows).
    Tile(&'a str),
    /// Anything else: an avatar, an app icon.
    Element(Element<'a, Message>),
}

/// One row. Build with [`list_row`].
pub struct ListRow<'a, Message> {
    title: String,
    description: Option<String>,
    lead: Option<Lead<'a, Message>>,
    trailing: Vec<Element<'a, Message>>,
    density: Density,
    selected: bool,
    active: bool,
    disabled: bool,
    wrap: bool,
    on_press: Option<Message>,
}

/// A list row with a title.
pub fn list_row<'a, Message>(title: impl Into<String>) -> ListRow<'a, Message> {
    ListRow {
        title: title.into(),
        description: None,
        lead: None,
        trailing: Vec::new(),
        density: Density::Default,
        selected: false,
        active: false,
        disabled: false,
        wrap: false,
        on_press: None,
    }
}

impl<'a, Message: Clone + 'a> ListRow<'a, Message> {
    /// The description: the effect of a setting, or a detail ("Connected").
    pub fn description(mut self, d: impl Into<String>) -> Self {
        self.description = Some(d.into());
        self
    }
    pub fn icon(mut self, name: &'a str) -> Self {
        self.lead = Some(Lead::Icon(name));
        self
    }
    pub fn tile(mut self, name: &'a str) -> Self {
        self.lead = Some(Lead::Tile(name));
        self
    }
    pub fn leading(mut self, e: impl Into<Element<'a, Message>>) -> Self {
        self.lead = Some(Lead::Element(e.into()));
        self
    }
    /// A trailing control or value. Several are spaced 8px apart.
    pub fn trailing(mut self, e: impl Into<Element<'a, Message>>) -> Self {
        self.trailing.push(e.into());
        self
    }
    /// The current value on the right, in `text-muted` 12px.
    pub fn trailing_value(self, value: impl Into<String>) -> Self {
        let t = theme::tokens();
        let v = text(value.into())
            .size(t.size.font_s)
            .line_height(Pixels(t.size.line_s))
            .font(font::SANS)
            .wrapping(text::Wrapping::None)
            .class(TextClass::Muted);
        self.trailing(v)
    }
    /// A chevron: this row opens another page.
    pub fn chevron(self) -> Self {
        self.trailing(icon("chevron-right").class(TextClass::Muted))
    }
    pub fn density(mut self, d: Density) -> Self {
        self.density = d;
        self
    }
    pub fn selected(mut self, s: bool) -> Self {
        self.selected = s;
        self
    }
    /// The active item (the connected network): title weight 500.
    pub fn active(mut self, a: bool) -> Self {
        self.active = a;
        self
    }
    pub fn disabled(mut self, d: bool) -> Self {
        self.disabled = d;
        self
    }
    /// Make the whole row clickable.
    pub fn on_press(mut self, m: Message) -> Self {
        self.on_press = Some(m);
        self
    }
    /// The title and description wrap onto more lines instead of ending in an
    /// ellipsis: settings rows, whose description explains the setting
    /// (Georgian runs about 30 % longer; the Writing guide).
    pub fn wrap(mut self, wrap: bool) -> Self {
        self.wrap = wrap;
        self
    }
    pub fn on_press_maybe(mut self, m: Option<Message>) -> Self {
        self.on_press = m;
        self
    }
}

impl<'a, Message: Clone + 'a> From<ListRow<'a, Message>> for Element<'a, Message> {
    fn from(r: ListRow<'a, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let (min_h, pad_y, gap) = match r.density {
            Density::Dense => (s.control_md, s.space_xxs, s.space_s),
            Density::Default => (s.control_lg, s.space_xs, s.space_s + s.space_xs),
            Density::Tall => (s.control_2xl, s.space_xs, s.space_s + s.space_xs),
        };
        let disabled = r.disabled;
        let muted = move |c: TextClass| if disabled { TextClass::Disabled } else { c };
        let lead: Option<Element<'a, Message>> = r.lead.map(|l| match l {
            Lead::Icon(n) => {
                icon(n).class(muted(if r.selected { TextClass::Accent } else { TextClass::Secondary })).into()
            }
            Lead::Tile(n) => {
                container(icon(n).class(muted(if r.selected { TextClass::Accent } else { TextClass::Primary })))
                    .center(s.control_lg)
                    .class(Container::Tile { accent: r.selected })
                    .into()
            }
            Lead::Element(e) => e,
        });
        let title_style = if r.active { Type::BodyStrong } else { Type::Body };
        let line_of = |words: String, style: Type, class: TextClass| -> Element<'a, Message> {
            if r.wrap {
                apply(text(words), style).class(class).width(Length::Fill).into()
            } else {
                ellipsis(words).style(style).class(class).into()
            }
        };
        let mut texts = column![line_of(r.title, title_style, muted(TextClass::Primary))].width(Length::Fill);
        if let Some(d) = r.description {
            texts = texts.push(line_of(d, Type::Caption, muted(TextClass::Muted)));
        }
        // iced has no min-height: a strut of the minimum height (and no width)
        // sits beside the content and the row centres on it. Its width stays
        // Shrink: `Row::push` drops a child with a `Fixed(0)` side.
        let mut line = row![space().height(min_h - 2.0 * pad_y)].spacing(0).align_y(Alignment::Center);
        let mut inner = row![].spacing(gap).align_y(Alignment::Center);
        if let Some(lead) = lead {
            inner = inner.push(lead);
        }
        inner = inner.push(texts);
        if !r.trailing.is_empty() {
            inner = inner.push(row(r.trailing).spacing(s.space_s).align_y(Alignment::Center));
        }
        line = line.push(inner);
        let clickable = r.on_press.is_some() && !disabled;
        let on_press = if disabled { None } else { r.on_press };
        let btn = iced_button(line)
            .padding(Padding::from([pad_y, s.space_s]))
            .width(Length::Fill)
            .class(if clickable || r.selected { BtnClass::Row { selected: r.selected } } else { BtnClass::Plain })
            .on_press_maybe(on_press.clone());
        // A clickable row is a Tab stop with the ring on its edge; a plain row
        // is not (its trailing control is).
        focusable(btn).on_activate_maybe(on_press).ring(Ring::Inside).radius(t.shape.secondary).into()
    }
}

/// A section header. Build with [`section_header`].
pub struct SectionHeader<'a, Message> {
    title: String,
    description: Option<String>,
    overline: bool,
    action: Option<Element<'a, Message>>,
}

/// A section header: a title, or the overline form directly above a list well.
pub fn section_header<'a, Message>(title: impl Into<String>) -> SectionHeader<'a, Message> {
    SectionHeader { title: title.into(), description: None, overline: false, action: None }
}

impl<'a, Message: 'a> SectionHeader<'a, Message> {
    pub fn description(mut self, d: impl Into<String>) -> Self {
        self.description = Some(d.into());
        self
    }
    /// The short overline label (11px, 600, upper case, `text-muted`).
    pub fn overline(mut self) -> Self {
        self.overline = true;
        self
    }
    /// A secondary button or link, bottom right.
    pub fn action(mut self, e: impl Into<Element<'a, Message>>) -> Self {
        self.action = Some(e.into());
        self
    }
}

impl<'a, Message: 'a> From<SectionHeader<'a, Message>> for Element<'a, Message> {
    fn from(h: SectionHeader<'a, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let title = if h.overline {
            crate::typography::overline(&h.title).class(TextClass::Muted)
        } else {
            apply(text(h.title), Type::H4).class(TextClass::Primary)
        };
        let mut texts = column![title].spacing(s.space_xxs).width(Length::Fill);
        if let Some(d) = h.description {
            texts = texts.push(apply(text(d), Type::Body).class(TextClass::Secondary));
        }
        let mut line = row![texts].spacing(s.space_s).align_y(Alignment::End);
        if let Some(a) = h.action {
            line = line.push(a);
        }
        // overline labels sit 8px in, flush with the rows' text
        let pad = if h.overline { Padding::from([0.0, s.space_s]) } else { Padding::ZERO };
        container(line).padding(pad).width(Length::Fill).into()
    }
}
