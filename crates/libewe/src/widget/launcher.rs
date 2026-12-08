//! Launcher (`Launcher` card; the shell's `Launcher.qml`, whose look the card
//! is held to): the panel, the search row around an xl Search field, a result
//! row and the footer of key hints. The shell composes them:
//!
//! ```ignore
//! use ewe::widget::{launcher, launcher_footer, launcher_result, launcher_search, search_field, ControlSize};
//! launcher(column![
//!     launcher_search(
//!         search_field("Search apps, settings and files", &self.query)
//!             .size(ControlSize::Xl)
//!             .bare(true)
//!             .shortcut_always(["Esc"])
//!             .on_input(Msg::Query),
//!     ),
//!     divider(),
//!     scrollable(column(hits.iter().map(|h| launcher_result(app_icon(&h.icon), &h.title, &h.description)
//!         .selected(h.selected)
//!         .on_press(Msg::Run(h.index))
//!         .into()))),
//!     launcher_footer([(vec!["↑", "↓"], "Move"), (vec!["Enter"], "Open"), (vec!["Esc"], "Close")]),
//! ])
//! ```
//!
//! - **Panel:** `panel-lg` (560) wide, `surface-raised`, 1px `border-subtle`,
//!   `rounded` + `space-xs` (`Container::Launcher`), `shadow-float`.
//! - **Search row:** `control-xl` + 2 × `space-s` tall (56), the field
//!   `space-md` from the panel's sides; the xl field with no box
//!   ([`crate::widget::TextField::bare`]), Esc as its hint.
//! - **Result:** `control-2xl` (48) tall; the fill (`surface-hover`, `primary`
//!   radius) `space-s` in from the panel's sides, for the selected row and the
//!   row under the pointer; `space-md` of padding, a 32px icon, `space-s +
//!   space-xs`, the title (`body-strong`) over its line (`caption`,
//!   `text-muted`), both truncated before the Enter key, which the selected
//!   row shows `space-md` from the right.
//! - **Keys:** flat caps (one 1px edge, no deeper bottom), as the shell draws
//!   them here.
//! - **Footer:** `surface-base` with a `border-subtle` edge and the panel's
//!   bottom corners (`Container::LauncherFoot`), `space-s` above and below
//!   the hints, `space-s + space-xs` before them, `space-md` between them;
//!   each hint is its keys `space-xs` apart and a `caption` in `text-muted`.
//!
//! At most [`ROWS`] results show; the list scrolls.

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Tree, Widget};
use iced::advanced::{mouse, renderer};
use iced::widget::{Row, column, container, mouse_area, row, stack};
use iced::{Alignment, Length, Padding, Rectangle, Size};

use crate::theme::{self, Container, Text as TextClass};
use crate::typography::Type;
use crate::widget::button::ControlSize;
use crate::widget::ellipsis::ellipsis;
use crate::widget::kbd::kbd;
use crate::{Element, Renderer, Theme};

/// How many results show before the list scrolls (`Launcher.qml`: 8).
pub const ROWS: usize = 8;

/// The launcher's panel around `content` (a column: the search row, the
/// results, the footer).
pub fn launcher<'a, Message: 'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    let s = theme::tokens().size;
    container(content).width(s.panel_lg).class(Container::Launcher).into()
}

/// The search row: `field` (an xl, bare Search field) in a row `control-xl`
/// + 2 × `space-s` tall, `space-md` from the panel's sides.
pub fn launcher_search<'a, Message: 'a>(field: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    let t = theme::tokens();
    let s = &t.size;
    let xl = ControlSize::Xl.field();
    container(field)
        .padding(Padding::from([s.space_s, (s.space_md - xl.padding_x).max(0.0)]))
        .width(Length::Fill)
        .height(s.control_xl + 2.0 * s.space_s)
        .center_y(s.control_xl + 2.0 * s.space_s)
        .into()
}

/// The height of a result row.
pub fn result_height() -> f32 {
    theme::tokens().size.control_2xl
}

/// One result. Build with [`launcher_result`].
pub struct LauncherResult<'a, Message> {
    icon: Element<'a, Message>,
    title: String,
    description: String,
    selected: bool,
    on_press: Option<Message>,
    on_middle_press: Option<Message>,
    on_right_press: Option<Message>,
    on_hover: Option<Message>,
}

/// A result: its icon (a 32px app or file icon), its title and the line
/// under it (a folder, an app's generic name; empty for none).
pub fn launcher_result<'a, Message>(
    icon: impl Into<Element<'a, Message>>,
    title: impl Into<String>,
    description: impl Into<String>,
) -> LauncherResult<'a, Message> {
    LauncherResult {
        icon: icon.into(),
        title: title.into(),
        description: description.into(),
        selected: false,
        on_press: None,
        on_middle_press: None,
        on_right_press: None,
        on_hover: None,
    }
}

impl<'a, Message: Clone + 'a> LauncherResult<'a, Message> {
    /// The selected row (the keyboard's, and the one under the pointer):
    /// filled, with the Enter key.
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
    /// A click (and what Enter does, for the app to send).
    pub fn on_press(mut self, message: Message) -> Self {
        self.on_press = Some(message);
        self
    }
    /// A middle click (a new window).
    pub fn on_middle_press(mut self, message: Message) -> Self {
        self.on_middle_press = Some(message);
        self
    }
    /// A right click (the row's menu, at the pointer).
    pub fn on_right_press(mut self, message: Message) -> Self {
        self.on_right_press = Some(message);
        self
    }
    /// The pointer came onto the row (pointing selects).
    pub fn on_hover(mut self, message: Message) -> Self {
        self.on_hover = Some(message);
        self
    }
}

impl<'a, Message: Clone + 'a> From<LauncherResult<'a, Message>> for Element<'a, Message> {
    fn from(r: LauncherResult<'a, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let h = s.control_2xl;
        // the words keep the font's own line spacing, as `Launcher.qml`'s
        // Texts do (no line height of the type scale)
        let line = iced::widget::text::LineHeight::default();
        let title = ellipsis(r.title).style(Type::BodyStrong).line_height(line).class(TextClass::Primary);
        let mut words = column![title].width(Length::Fill);
        if !r.description.is_empty() {
            words = words.push(
                ellipsis(r.description)
                    .style(Type::Caption)
                    .line_height(line)
                    .class(TextClass::Muted)
                    .width(Length::Fill),
            );
        }
        // the Enter key keeps its room on every row, so the words stop
        // short of it whether it shows or not
        let enter: Element<'a, Message> = kbd(["Enter"]).flat(true).into();
        let enter = if r.selected { enter } else { hidden(enter) };
        let content = row![
            container(r.icon).width(s.icon_2xl).height(s.icon_2xl).center(s.icon_2xl),
            container(words).width(Length::Fill).padding(Padding { right: s.space_s, ..Padding::ZERO }),
            enter,
        ]
        .spacing(s.space_s + s.space_xs)
        .align_y(Alignment::Center);
        // the Enter key sits space-md from the edge; the words stop space-s before it
        let content = Row::new()
            .push(content)
            .padding(Padding::from([0.0, s.space_md]))
            .height(h)
            .width(Length::Fill)
            .align_y(Alignment::Center);
        let fill: Element<'a, Message> = if r.selected {
            container(crate::widget::space().width(Length::Fill).height(h))
                .class(Container::fill_rounded(t.color.surface_hover, t.shape.primary))
                .into()
        } else {
            crate::widget::space().width(Length::Fill).height(h).into()
        };
        let face =
            stack![container(fill).padding(Padding::from([0.0, s.space_s])), content].width(Length::Fill).height(h);
        let mut area = mouse_area(face).interaction(mouse::Interaction::Pointer);
        if let Some(m) = r.on_press {
            area = area.on_press(m);
        }
        if let Some(m) = r.on_middle_press {
            area = area.on_middle_press(m);
        }
        if let Some(m) = r.on_right_press {
            area = area.on_right_press(m);
        }
        if let Some(m) = r.on_hover {
            area = area.on_enter(m);
        }
        area.into()
    }
}

/// The footer: each hint's keys (separate caps: `["↑", "↓"]`) and what they
/// do ("Move").
pub fn launcher_footer<'a, Message: 'a, K: Into<String>>(
    hints: impl IntoIterator<Item = (Vec<K>, impl Into<String>)>,
) -> Element<'a, Message> {
    let t = theme::tokens();
    let s = &t.size;
    let mut line = Row::new().spacing(s.space_md).align_y(Alignment::Center);
    for (keys, what) in hints {
        let mut hint = Row::new().spacing(s.space_xs).align_y(Alignment::Center);
        for k in keys {
            hint = hint.push(kbd([k.into()]).flat(true));
        }
        hint = hint.push(crate::typography::styled(Type::Caption, what.into()).class(TextClass::Muted));
        line = line.push(hint);
    }
    container(line)
        .padding(Padding { top: s.space_s, bottom: s.space_s, left: s.space_s + s.space_xs, right: 0.0 })
        .width(Length::Fill)
        .class(Container::LauncherFoot)
        .into()
}

/// `content` laid out but not drawn and deaf to input (CSS `visibility:
/// hidden`): keeps a place, as an invisible QML item keeps its width.
pub fn hidden<'a, Message: 'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    Element::new(Hidden { content: content.into() })
}

struct Hidden<'a, Message> {
    content: Element<'a, Message>,
}

impl<Message> Widget<Message, Theme, Renderer> for Hidden<'_, Message> {
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        self.content.as_widget_mut().layout(&mut tree.children[0], renderer, limits)
    }

    fn draw(
        &self,
        _tree: &Tree,
        _renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        _layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
    }
}
