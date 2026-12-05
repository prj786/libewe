//! Card (`design/system/components/Card`): one topic in one contained block —
//! a storage summary, a setting with its switch, an update prompt — or an
//! item people pick from a grid (wallpapers, displays, schemes).
//!
//! ```ignore
//! use ewe::widget::{button, card, toggler};
//! card().icon("hard-drive").title("Storage").description("412 GB of 1 TB used")
//! card().accent_icon("moon").title("Night light").description("Warmer colors from 20:00 to 07:00")
//!     .trailing(toggler(on).on_toggle(Msg::Night))
//! card().accent_icon("download").title("ewe 0.14 is ready").description("Restart to finish updating 12 packages.")
//!     .action(button("Later").ghost().on_press(Msg::Later))
//!     .action(button("Restart").primary().on_press(Msg::Restart))
//! card().compact().icon("monitor").title("Display").description("2 monitors")
//!     .on_press(Msg::Open).selected(current)          // interactive: one click target
//! card().media_image(handle).title("Flock").meta("Default wallpaper")
//! ```
//!
//! Lists of similar things are List rows, not a card per row; never nest cards.

use iced::widget::{Column, Row, button as iced_button, column, container, image, row, space, text};
use iced::{Alignment, Border, ContentFit, Length, Padding, border};

use crate::focus::{Ring, focusable};
use crate::icon::icon;
use crate::theme::{self, Button as BtnClass, Container, Text as TextClass, Theme, bg, color, outline};
use crate::typography::{Type, apply};
use crate::widget::ellipsis::ellipsis;
use crate::Element;

enum Lead<'a> {
    Tile { name: &'a str, accent: bool },
}

/// A card. Build with [`card`].
pub struct Card<'a, Message> {
    title: Option<String>,
    description: Option<String>,
    meta: Option<String>,
    lead: Option<Lead<'a>>,
    trailing: Option<Element<'a, Message>>,
    body: Vec<Element<'a, Message>>,
    actions: Vec<Element<'a, Message>>,
    media: Option<Element<'a, Message>>,
    on_press: Option<Message>,
    selected: bool,
    compact: bool,
    disabled: bool,
    width: Length,
}

/// An empty card: add a title, an icon, content and actions.
pub fn card<'a, Message>() -> Card<'a, Message> {
    Card {
        title: None,
        description: None,
        meta: None,
        lead: None,
        trailing: None,
        body: Vec::new(),
        actions: Vec::new(),
        media: None,
        on_press: None,
        selected: false,
        compact: false,
        disabled: false,
        width: Length::Fill,
    }
}

impl<'a, Message: Clone + 'a> Card<'a, Message> {
    /// The title (15px, 600).
    pub fn title(mut self, t: impl Into<String>) -> Self {
        self.title = Some(t.into());
        self
    }
    /// The description under the title (13px, `text-secondary`).
    pub fn description(mut self, d: impl Into<String>) -> Self {
        self.description = Some(d.into());
        self
    }
    /// The meta line (caption, `text-muted`).
    pub fn meta(mut self, m: impl Into<String>) -> Self {
        self.meta = Some(m.into());
        self
    }
    /// A 32px icon tile in `surface-hover`.
    pub fn icon(mut self, name: &'a str) -> Self {
        self.lead = Some(Lead::Tile { name, accent: false });
        self
    }
    /// The icon tile in `accent-subtle` / `accent-text`: the card's main subject.
    pub fn accent_icon(mut self, name: &'a str) -> Self {
        self.lead = Some(Lead::Tile { name, accent: true });
        self
    }
    /// A control at the top right (a Switch, an Icon button).
    pub fn trailing(mut self, e: impl Into<Element<'a, Message>>) -> Self {
        self.trailing = Some(e.into());
        self
    }
    /// Free content under the head.
    pub fn push(mut self, e: impl Into<Element<'a, Message>>) -> Self {
        self.body.push(e.into());
        self
    }
    /// A footer button, right-aligned. One primary action per card at most.
    pub fn action(mut self, e: impl Into<Element<'a, Message>>) -> Self {
        self.actions.push(e.into());
        self
    }
    /// An image across the top, 144px tall, cropped to fill, top corners
    /// following the card.
    pub fn media_image(mut self, handle: impl Into<image::Handle>) -> Self {
        let t = theme::tokens();
        let r = t.shape.rounded - t.shape.border_1;
        self.media = Some(
            image(handle.into())
                .content_fit(ContentFit::Cover)
                .width(Length::Fill)
                .height(3.0 * t.size.control_2xl)
                .border_radius(border::Radius { top_left: r, top_right: r, bottom_right: 0.0, bottom_left: 0.0 })
                .into(),
        );
        self
    }
    /// Any element as the media band (a preview, a gradient). Give it the
    /// height and top radius yourself, or use [`media_image`](Self::media_image).
    pub fn media(mut self, e: impl Into<Element<'a, Message>>) -> Self {
        self.media = Some(e.into());
        self
    }
    /// Interactive: the whole card is one click target.
    pub fn on_press(mut self, m: Message) -> Self {
        self.on_press = Some(m);
        self
    }
    pub fn on_press_maybe(mut self, m: Option<Message>) -> Self {
        self.on_press = m;
        self
    }
    /// Picked: `accent-subtle` fill, `accent-text` outline.
    pub fn selected(mut self, s: bool) -> Self {
        self.selected = s;
        self
    }
    /// 12px padding and 8px gaps, for grids.
    pub fn compact(mut self) -> Self {
        self.compact = true;
        self
    }
    /// Text in `text-disabled`, no hover.
    pub fn disabled(mut self, d: bool) -> Self {
        self.disabled = d;
        self
    }
    pub fn width(mut self, w: impl Into<Length>) -> Self {
        self.width = w.into();
        self
    }
}

/// The card surface for a state (shared by the static and the interactive form).
fn surface(th: &Theme, selected: bool, hovered: bool, pressed: bool, disabled: bool) -> (Option<iced::Background>, Border, iced::Color) {
    let tk = th.tokens();
    let c = &tk.color;
    let (fill, line) = if selected {
        (c.accent_subtle, c.accent_text)
    } else if disabled {
        (c.surface_raised, c.border_subtle)
    } else if pressed {
        (c.surface_pressed, c.border_subtle)
    } else if hovered {
        (c.surface_hover, c.border_subtle)
    } else {
        (c.surface_raised, c.border_subtle)
    };
    let text = if disabled { c.text_disabled } else { c.text_primary };
    (Some(bg(fill)), outline(line, tk.shape.border_1, tk.shape.rounded), color(text))
}

impl<'a, Message: Clone + 'a> From<Card<'a, Message>> for Element<'a, Message> {
    fn from(cd: Card<'a, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let bw = t.shape.border_1;
        let (pad, gap) = if cd.compact { (s.space_s + s.space_xs, s.space_s) } else { (s.space_md, s.space_s + s.space_xs) };
        let disabled = cd.disabled;
        let dim = move |c: TextClass| if disabled { TextClass::Disabled } else { c };

        let mut parts = Column::new().spacing(gap).width(Length::Fill);
        let has_head = cd.lead.is_some() || cd.title.is_some() || cd.description.is_some() || cd.meta.is_some() || cd.trailing.is_some();
        if has_head {
            let mut head = Row::new().spacing(s.space_s + s.space_xs).align_y(Alignment::Start);
            if let Some(Lead::Tile { name, accent }) = cd.lead {
                head = head.push(
                    container(icon(name).class(dim(if accent { TextClass::Accent } else { TextClass::Primary })))
                        .center(s.control_lg)
                        .class(Container::Tile { accent }),
                );
            }
            let mut titles = Column::new().spacing(s.space_xxs).width(Length::Fill);
            if let Some(title) = cd.title {
                titles = titles.push(ellipsis(title).style(Type::H4).class(dim(TextClass::Inherit)).width(Length::Fill));
            }
            if let Some(d) = cd.description {
                titles = titles.push(apply(text(d), Type::Body).class(dim(TextClass::Secondary)));
            }
            if let Some(m) = cd.meta {
                titles = titles.push(apply(text(m), Type::Caption).class(dim(TextClass::Muted)));
            }
            head = head.push(titles);
            if let Some(tr) = cd.trailing {
                head = head.push(tr);
            }
            parts = parts.push(head);
        }
        for b in cd.body {
            parts = parts.push(b);
        }
        if !cd.actions.is_empty() {
            parts = parts.push(
                row![space().width(Length::Fill), Row::with_children(cd.actions).spacing(s.space_s).align_y(Alignment::Center)]
                    .align_y(Alignment::Center),
            );
        }

        // With media the band runs edge to edge inside the 1px outline, and the
        // usual top padding becomes the gap under it.
        let content: Element<'a, Message> = match cd.media {
            Some(media) => container(column![
                media,
                container(parts).padding(Padding { top: gap, right: pad - bw, bottom: pad - bw, left: pad - bw })
            ])
            .padding(bw)
            .into(),
            None => container(parts).padding(pad).into(),
        };

        let selected = cd.selected;
        match cd.on_press {
            Some(m) => {
                let on_press = (!disabled).then_some(m);
                let b = iced_button(content)
                .padding(0)
                .width(cd.width)
                .on_press_maybe(on_press.clone())
                .class(BtnClass::custom(move |th: &Theme, status| {
                    use iced_button::Status::*;
                    let (background, border, text_color) =
                        surface(th, selected, status == Hovered, status == Pressed, status == Disabled);
                    iced_button::Style { background, border, text_color, ..iced_button::Style::default() }
                }));
                // one control, named by its title
                focusable(b).on_activate_maybe(on_press).ring(Ring::Outside).radius(t.shape.rounded).into()
            }
            None => container(content)
                .width(cd.width)
                .class(Container::custom(move |th: &Theme| {
                    let (background, border, text_color) = surface(th, selected, false, false, disabled);
                    container::Style { background, border, text_color: Some(text_color), ..container::Style::default() }
                }))
                .into(),
        }
    }
}
