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

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree};
use iced::advanced::{Clipboard, Shell, Widget, mouse, overlay, renderer};
use iced::widget::{button as iced_button, column, container, row, rule, space, text};
use iced::{Alignment, Event, Length, Padding, Pixels, Point, Rectangle, Size, Vector};

use crate::focus::{self, Ring, focusable};
use crate::icon::icon;
use crate::theme::{self, Button as BtnClass, Container, Text as TextClass, Theme};
use crate::typography::{Type, apply};
use crate::widget::ellipsis::ellipsis;
use crate::{Element, Renderer, font};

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
    wrap_trailing: bool,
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
        wrap_trailing: false,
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
    /// The trailing part drops to a line of its own under the row's text,
    /// at its start, when the row is too narrow to keep the text
    /// [`text_basis`] wide beside it (CSS `flex-wrap: wrap` with the text's
    /// `flex: 1 1 calc(6 * control-md)`): the narrow tier of ewe's settings
    /// pages, a window under [`NARROW_BELOW`](crate::widget::shell::NARROW_BELOW).
    /// Wide enough, the row is drawn as without it.
    pub fn wrap_trailing(mut self, wrap: bool) -> Self {
        self.wrap_trailing = wrap;
        self
    }
    pub fn on_press_maybe(mut self, m: Option<Message>) -> Self {
        self.on_press = m;
        self
    }
}

/// The width a row's text keeps beside its trailing part before
/// [`ListRow::wrap_trailing`] drops that part under it: `6 × control-md`.
pub fn text_basis() -> f32 {
    6.0 * theme::tokens().size.control_md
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
        if r.wrap_trailing && !r.trailing.is_empty() {
            let trail = row(r.trailing).spacing(s.space_s).align_y(Alignment::Center);
            line = line.push(Fold {
                has_lead: lead.is_some(),
                parts: lead.into_iter().chain([texts.into(), trail.into()]).collect(),
                gap,
                basis: text_basis(),
            });
        } else {
            let mut inner = row![].spacing(gap).align_y(Alignment::Center);
            if let Some(lead) = lead {
                inner = inner.push(lead);
            }
            inner = inner.push(texts);
            if !r.trailing.is_empty() {
                inner = inner.push(row(r.trailing).spacing(s.space_s).align_y(Alignment::Center));
            }
            line = line.push(inner);
        }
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

/// A row's lead, text and trailing part laid out the way CSS lays out a
/// `flex-wrap: wrap` row whose text has `flex: 1 1 basis` and whose other
/// parts are `flex: none` (`ListRow::wrap_trailing`): all on one line, the
/// text taking what is left, while the text keeps `basis`; otherwise the
/// trailing part on a second line at the start, `gap` under the first. Each
/// line centres its parts. As wide as it is given (`Fill`).
struct Fold<'a, Message> {
    /// `[lead?, text, trail]`
    parts: Vec<Element<'a, Message>>,
    has_lead: bool,
    gap: f32,
    basis: f32,
}

impl<Message> Widget<Message, Theme, Renderer> for Fold<'_, Message> {
    fn children(&self) -> Vec<Tree> {
        self.parts.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.parts);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let max = limits.max();
        let loose = layout::Limits::new(Size::ZERO, max);
        let n = self.parts.len();
        let (text_i, trail_i) = (n - 2, n - 1);
        let mut lay = |i: usize, limits: &layout::Limits| {
            self.parts[i].as_widget_mut().layout(&mut tree.children[i], renderer, limits)
        };
        let lead = self.has_lead.then(|| lay(0, &loose));
        let trail = lay(trail_i, &loose);
        let lead_w = lead.as_ref().map_or(0.0, |l| l.size().width + self.gap);
        let trail_size = trail.size();
        // no width bound (a horizontal scrollable's content): one line, the
        // text at its basis — never a row infinitely wide
        let width = if max.width.is_finite() { max.width } else { lead_w + self.basis + self.gap + trail_size.width };
        let one_line = lead_w + self.basis + self.gap + trail_size.width <= width;
        let text_w = if one_line { width - lead_w - self.gap - trail_size.width } else { width - lead_w };
        let text_w = text_w.max(0.0);
        let text = lay(text_i, &layout::Limits::new(Size::new(text_w, 0.0), Size::new(text_w, max.height)));
        let text_size = text.size();
        let first = [lead.as_ref().map_or(0.0, |l| l.size().height), text_size.height];
        let (line_h, height) = if one_line {
            let h = first.into_iter().fold(trail_size.height, f32::max);
            (h, h)
        } else {
            let h = first.into_iter().fold(0.0, f32::max);
            (h, h + self.gap + trail_size.height)
        };
        let mid = |h: f32| (line_h - h) / 2.0;
        let mut nodes = Vec::with_capacity(n);
        if let Some(l) = lead {
            let h = l.size().height;
            nodes.push(l.move_to(Point::new(0.0, mid(h))));
        }
        nodes.push(text.move_to(Point::new(lead_w, mid(text_size.height))));
        nodes.push(if one_line {
            trail.move_to(Point::new(width - trail_size.width, mid(trail_size.height)))
        } else {
            trail.move_to(Point::new(0.0, line_h + self.gap))
        });
        layout::Node::with_children(Size::new(width, height), nodes)
    }

    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        operation.container(None, layout.bounds());
        operation.traverse(&mut |operation| {
            for ((child, state), layout) in self.parts.iter_mut().zip(&mut tree.children).zip(layout.children()) {
                child.as_widget_mut().operate(state, layout, renderer, operation);
            }
        });
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        for ((child, state), layout) in self.parts.iter_mut().zip(&mut tree.children).zip(layout.children()) {
            child.as_widget_mut().update(state, event, layout, cursor, renderer, clipboard, shell, viewport);
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.parts
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
            .map(|((child, state), layout)| {
                child.as_widget().mouse_interaction(state, layout, cursor, viewport, renderer)
            })
            .max()
            .unwrap_or_default()
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        for ((child, state), layout) in self.parts.iter().zip(&tree.children).zip(layout.children()) {
            child.as_widget().draw(state, renderer, theme, style, layout, cursor, viewport);
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        overlay::from_children(&mut self.parts, tree, layout, renderer, viewport, translation)
    }
}

impl<'a, Message: 'a> From<Fold<'a, Message>> for Element<'a, Message> {
    fn from(f: Fold<'a, Message>) -> Self {
        Element::new(f)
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
