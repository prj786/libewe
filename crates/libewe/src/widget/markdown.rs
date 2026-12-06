//! Markdown view: iced's `markdown` drawn in ewe's type scale — for release
//! notes, help pages and app descriptions. No card of its own: headings are
//! the `h1`…`h4` styles, paragraphs `body`, code Geist Mono (`mono`) in a
//! `surface-sunken` well (inline code: a `slight` sunken highlight), links
//! `accent-text`, quotes `text-secondary` behind a 2px `border-strong` rule,
//! rules a 1px Divider, tables iced's with `border-subtle` lines.
//!
//! ```ignore
//! use ewe::widget::markdown::{self, markdown};
//! // state: parse once (or keep a markdown::Content and push_str as text streams in)
//! notes: Vec<markdown::Item> = markdown::parse(RELEASE_NOTES).collect(),
//! // view
//! markdown(&self.notes).on_link(Msg::Open)     // the URL of a link pressed
//! ```
//!
//! Without [`Markdown::on_link`] links still show, but do nothing. Images
//! show their alt text (iced draws no remote images); load pictures with
//! [`crate::widget::image()`] if a page needs them. Table headers look like
//! their cells (iced keeps a parsed row's cells private).

use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer;
use iced::advanced::widget::{Operation, Tree};
use iced::advanced::{Clipboard, Shell, Widget, overlay};
use iced::widget::markdown::{Bullet, HeadingLevel, Settings, Style, Text, Viewer};
use iced::widget::{Column, column, container, row, rule, scrollable};
use iced::{Event, Length, Padding, Pixels, Rectangle, Size, Vector, mouse};

pub use iced::widget::markdown::{Content, Item, Uri, parse};

use crate::theme::{self, Container, Divider, Theme, markdown_style};
use crate::typography::Type;
use crate::widget::divider::divider;
use crate::widget::rich::rich_text;
use crate::{Element, Renderer, font};

/// A Markdown view. Build with [`markdown`].
pub struct Markdown<'a, Message> {
    items: Vec<&'a Item>,
    on_link: Option<Box<dyn Fn(Uri) -> Message + 'a>>,
}

/// Parsed Markdown items (from [`parse`] or [`Content::items`]), drawn the ewe way.
pub fn markdown<'a, Message>(items: impl IntoIterator<Item = &'a Item>) -> Markdown<'a, Message> {
    Markdown { items: items.into_iter().collect(), on_link: None }
}

impl<'a, Message> Markdown<'a, Message> {
    /// The URL of a link pressed (open it with `ewe::desktop::open`).
    pub fn on_link(mut self, f: impl Fn(Uri) -> Message + 'a) -> Self {
        self.on_link = Some(Box::new(f));
        self
    }
}

/// The settings ewe draws Markdown with: `body` text, `mono` code, block
/// spacing `space-s` + `space-xs`, colours from `theme`.
pub fn settings(theme: &Theme) -> Settings {
    let t = theme.tokens();
    let s = &t.size;
    let body = Type::Body.style();
    let mono = Type::Mono.style();
    let h = |ty: Type| Pixels(ty.style().size);
    Settings {
        text_size: Pixels(body.size),
        h1_size: h(Type::H1),
        h2_size: h(Type::H2),
        h3_size: h(Type::H3),
        h4_size: h(Type::H4),
        h5_size: h(Type::H4),
        h6_size: h(Type::H4),
        code_size: Pixels(mono.size),
        spacing: Pixels(s.space_s + s.space_xs),
        style: markdown_style(theme),
    }
}

/// The ewe look for each block.
struct Ewe;

impl<'a> Viewer<'a, Uri, Theme, Renderer> for Ewe {
    fn on_link_click(url: Uri) -> Uri {
        url
    }

    fn heading(&self, settings: Settings, level: &'a HeadingLevel, text: &'a Text, index: usize) -> Element<'a, Uri> {
        let ty = match level {
            HeadingLevel::H1 => Type::H1,
            HeadingLevel::H2 => Type::H2,
            HeadingLevel::H3 => Type::H3,
            _ => Type::H4,
        };
        let ts = ty.style();
        let style = Style { font: font::for_style(&ts), ..settings.style };
        // a heading keeps a little more room above it than blocks do
        let top = if index > 0 { theme::tokens().size.space_s } else { 0.0 };
        container(
            rich_text(text.spans(style))
                .on_link_click(Self::on_link_click)
                .size(ts.size)
                .line_height(Pixels(ts.line_height)),
        )
        .padding(Padding { top, ..Padding::ZERO })
        .into()
    }

    fn paragraph(&self, settings: Settings, text: &Text) -> Element<'a, Uri> {
        let ts = Type::Body.style();
        rich_text(text.spans(settings.style))
            .on_link_click(Self::on_link_click)
            .size(ts.size)
            .line_height(Pixels(ts.line_height))
            .into()
    }

    fn code_block(
        &self,
        settings: Settings,
        _language: Option<&'a str>,
        _code: &'a str,
        lines: &'a [Text],
    ) -> Element<'a, Uri> {
        let t = theme::tokens();
        let s = &t.size;
        let ts = Type::Mono.style();
        // spans carry their own font: give them the code face
        let style = Style { font: settings.style.code_block_font, ..settings.style };
        let code = Column::with_children(lines.iter().map(|line| {
            rich_text(line.spans(style))
                .on_link_click(Self::on_link_click)
                .font(font::for_style(&ts))
                .size(ts.size)
                .line_height(Pixels(ts.line_height))
                .into()
        }));
        container(
            scrollable(container(code).padding(Padding::from([s.space_s, s.space_s + s.space_xs])))
                .direction(scrollable::Direction::Horizontal(
                    scrollable::Scrollbar::default().width(s.space_xs).scroller_width(s.space_xs),
                ))
                .width(Length::Fill),
        )
        .width(Length::Fill)
        .class(Container::Sunken)
        .into()
    }

    fn unordered_list(&self, settings: Settings, bullets: &'a [Bullet]) -> Element<'a, Uri> {
        iced::widget::markdown::unordered_list(self, settings, bullets)
    }

    fn quote(&self, settings: Settings, contents: &'a [Item]) -> Element<'a, Uri> {
        let t = theme::tokens();
        let bar = rule::vertical(t.shape.border_2).class(Divider::Strong);
        container(
            row![
                bar,
                column(
                    contents.iter().enumerate().map(|(i, item)| iced::widget::markdown::item(self, settings, item, i))
                )
                .spacing(settings.spacing.0)
                .width(Length::Fill),
            ]
            .spacing(t.size.space_s + t.size.space_xs)
            .height(Length::Shrink),
        )
        .class(Container::Quote)
        .into()
    }

    fn rule(&self, _settings: Settings) -> Element<'a, Uri> {
        divider().into()
    }
}

impl<'a, Message: 'a> From<Markdown<'a, Message>> for Element<'a, Message> {
    fn from(m: Markdown<'a, Message>) -> Self {
        let settings = settings(&theme::current());
        let view: Element<'a, Uri> = iced::widget::markdown::view_with(m.items, settings, &Ewe);
        match m.on_link {
            Some(f) => view.map(f),
            None => Element::new(Inert { content: view }),
        }
    }
}

// ---------------------------------------------------------------------------
// Links that do nothing (no `on_link`)
// ---------------------------------------------------------------------------

/// Hosts an element whose messages are dropped.
struct Inert<'a> {
    content: Element<'a, Uri>,
}

impl<'a, Message> Widget<Message, Theme, Renderer> for Inert<'a> {
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }
    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }
    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let child = self.content.as_widget_mut().layout(&mut tree.children[0], renderer, limits);
        layout::Node::with_children(child.size(), vec![child])
    }
    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        operation.traverse(&mut |op| {
            self.content.as_widget_mut().operate(
                &mut tree.children[0],
                layout.children().next().expect("content"),
                renderer,
                op,
            );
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
        let mut dropped = Vec::new();
        let mut inner = Shell::new(&mut dropped);
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout.children().next().expect("content"),
            cursor,
            renderer,
            clipboard,
            &mut inner,
            viewport,
        );
        if inner.is_event_captured() {
            shell.capture_event();
        }
        shell.request_redraw_at(inner.redraw_request());
        if inner.is_layout_invalid() {
            shell.invalidate_layout();
        }
        if inner.are_widgets_invalid() {
            shell.invalidate_widgets();
        }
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
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout.children().next().expect("content"),
            cursor,
            viewport,
        );
    }
    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        // links that go nowhere don't promise a click
        match self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout.children().next().expect("content"),
            cursor,
            viewport,
            renderer,
        ) {
            mouse::Interaction::Pointer => mouse::Interaction::None,
            other => other,
        }
    }
    fn overlay<'b>(
        &'b mut self,
        _tree: &'b mut Tree,
        _layout: Layout<'b>,
        _renderer: &Renderer,
        _viewport: &Rectangle,
        _translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        None
    }
}
