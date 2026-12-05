//! The app shell: Side navigation, Header bar, the pane and the page
//! (`AppShell`, `SideNav`, `HeaderBar` cards) — the window layout ewe Settings,
//! Komble and ewe Sync share.
//!
//! ```ignore
//! app_shell(
//!     side_nav(&GROUPS, self.section, Message::Navigate)
//!         .brand("ewe Settings")
//!         .version(env!("CARGO_PKG_VERSION"))
//!         .compact(core.compact()),
//!     page()
//!         .title("Displays")
//!         .description("Resolution, scale and arrangement")
//!         .push(…),
//! )
//! ```

use iced::widget::{Column, button as iced_button, column, container, row, rule, scrollable, space, svg, text};
use iced::{Alignment, Length, Padding, Pixels};

use crate::icon::icon;
use crate::theme::{self, Button as BtnClass, Container, Svg, Text as TextClass};
use crate::typography::{Type, apply};
use crate::widget::button::{ControlSize, icon_button, with_tooltip};
use crate::{Element, font};

/// Below this window width the rail collapses to icons (AppShell, SideNav).
pub const RAIL_COMPACT_BELOW: f32 = 720.0;

/// The ewe sheep mark (one line-art logo, decision 13), tinted with a text role.
/// Use the bold cut below ~48px: the regular cut's strokes fall under a pixel at
/// 24px and blend to grey on either scheme.
pub fn mark<'a, Message: 'a>(size: f32, bold: bool, tint: TextClass) -> Element<'a, Message> {
    static REGULAR: &[u8] = include_bytes!("../../../../assets/logos/ewe-mark.svg");
    static BOLD: &[u8] = include_bytes!("../../../../assets/logos/ewe-mark-bold.svg");
    let handle = svg::Handle::from_memory(if bold { BOLD } else { REGULAR });
    svg(handle).width(size).height(size).class(Svg::Tint(tint)).into()
}

// ---------------------------------------------------------------------------
// Side navigation
// ---------------------------------------------------------------------------

/// One section in the rail.
#[derive(Debug, Clone)]
pub struct NavItem<Id> {
    pub id: Id,
    pub label: String,
    /// A Lucide name.
    pub icon: &'static str,
    /// A count badge ("3", "9+").
    pub badge: Option<String>,
    pub disabled: bool,
}

impl<Id> NavItem<Id> {
    pub fn new(id: Id, label: impl Into<String>, icon: &'static str) -> Self {
        NavItem { id, label: label.into(), icon, badge: None, disabled: false }
    }
    pub fn badge(mut self, b: impl Into<String>) -> Self {
        self.badge = Some(b.into());
        self
    }
    pub fn disabled(mut self, d: bool) -> Self {
        self.disabled = d;
        self
    }
}

/// A group of sections, with an optional overline heading.
#[derive(Debug, Clone)]
pub struct NavGroup<Id> {
    pub heading: Option<String>,
    pub items: Vec<NavItem<Id>>,
}

impl<Id> NavGroup<Id> {
    pub fn new(items: Vec<NavItem<Id>>) -> Self {
        NavGroup { heading: None, items }
    }
    pub fn heading(mut self, h: impl Into<String>) -> Self {
        self.heading = Some(h.into());
        self
    }
}

/// The ids of every enabled item, in order — for Up/Down and Ctrl+1…9.
pub fn nav_order<Id: Clone>(groups: &[NavGroup<Id>]) -> Vec<Id> {
    groups.iter().flat_map(|g| g.items.iter().filter(|i| !i.disabled).map(|i| i.id.clone())).collect()
}

/// The rail. Build with [`side_nav`].
pub struct SideNav<'a, Id, Message> {
    groups: &'a [NavGroup<Id>],
    value: Id,
    on_navigate: Box<dyn Fn(Id) -> Message + 'a>,
    brand: Option<String>,
    version: Option<String>,
    footer: Vec<Element<'a, Message>>,
    compact: bool,
}

/// The side navigation for `groups`, with `value` selected.
pub fn side_nav<'a, Id, Message>(
    groups: &'a [NavGroup<Id>],
    value: Id,
    on_navigate: impl Fn(Id) -> Message + 'a,
) -> SideNav<'a, Id, Message> {
    SideNav {
        groups,
        value,
        on_navigate: Box::new(on_navigate),
        brand: None,
        version: None,
        footer: Vec::new(),
        compact: false,
    }
}

impl<'a, Id: Clone + PartialEq + 'a, Message: Clone + 'a> SideNav<'a, Id, Message> {
    /// The sheep mark and the app name ("ewe Settings").
    pub fn brand(mut self, name: impl Into<String>) -> Self {
        self.brand = Some(name.into());
        self
    }
    /// The version, shown in Geist Mono at the foot.
    pub fn version(mut self, v: impl Into<String>) -> Self {
        self.version = Some(v.into());
        self
    }
    /// Extra footer items (Help).
    pub fn footer(mut self, e: impl Into<Element<'a, Message>>) -> Self {
        self.footer.push(e.into());
        self
    }
    /// Icons only, 48px wide, with tooltips — below 720px of window width.
    pub fn compact(mut self, compact: bool) -> Self {
        self.compact = compact;
        self
    }
}

fn count_badge<'a, Message: 'a>(label: String) -> Element<'a, Message> {
    let t = theme::tokens();
    let s = &t.size;
    let h = s.line_xs + 2.0 * t.shape.border_1;
    container(text(label).size(s.font_xs).line_height(Pixels(s.line_xs)).font(font::sans(iced::font::Weight::Medium)))
        .padding(Padding::from([0.0, s.space_xs]))
        .height(h)
        .center_y(h)
        .class(Container::Badge { tone: theme::Tone::Neutral, solid: false })
        .into()
}

impl<'a, Id: Clone + PartialEq + 'a, Message: Clone + 'a> From<SideNav<'a, Id, Message>> for Element<'a, Message> {
    fn from(nav: SideNav<'a, Id, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let item_h = s.control_md;
        let mut col = Column::new().spacing(s.space_md).height(Length::Fill);

        if let Some(name) = &nav.brand {
            let brand: Element<'a, Message> = if nav.compact {
                container(mark(s.icon_xl, true, TextClass::Primary))
                    .center_x(Length::Fill)
                    .height(s.control_lg)
                    .center_y(s.control_lg)
                    .into()
            } else {
                container(
                    row![
                        mark(s.icon_xl, true, TextClass::Primary),
                        apply(text(name.clone()), Type::H4).wrapping(text::Wrapping::None),
                    ]
                    .spacing(s.space_s)
                    .align_y(Alignment::Center),
                )
                .padding(Padding::from([0.0, s.space_s]))
                .height(s.control_lg)
                .center_y(s.control_lg)
                .into()
            };
            col = col.push(brand);
        }

        for group in nav.groups {
            let mut g = Column::new().spacing(s.space_xxs);
            if let (Some(h), false) = (&group.heading, nav.compact) {
                g = g.push(
                    container(crate::typography::overline(h).class(TextClass::Muted))
                        .padding(Padding::from([s.space_xs, s.space_s])),
                );
            }
            for item in &group.items {
                let selected = item.id == nav.value;
                let icon_class = match (item.disabled, selected) {
                    (true, _) => TextClass::Disabled,
                    (false, true) => TextClass::Accent,
                    (false, false) => TextClass::Inherit,
                };
                let msg = (!item.disabled).then(|| (nav.on_navigate)(item.id.clone()));
                let content: Element<'a, Message> = if nav.compact {
                    container(icon(item.icon).class(icon_class)).center(Length::Fill).into()
                } else {
                    let label = apply(text(item.label.clone()), if selected { Type::BodyStrong } else { Type::Body })
                        .wrapping(text::Wrapping::None)
                        .width(Length::Fill);
                    let mut r =
                        row![icon(item.icon).class(icon_class), label].spacing(s.space_s).align_y(Alignment::Center);
                    if let Some(b) = &item.badge {
                        r = r.push(count_badge(b.clone()));
                    }
                    container(r).center_y(Length::Fill).into()
                };
                let b = iced_button(content)
                    .padding(Padding::from([0.0, if nav.compact { 0.0 } else { s.space_s }]))
                    .height(item_h)
                    .width(Length::Fill)
                    .class(BtnClass::Nav { selected })
                    .on_press_maybe(msg);
                g = g.push(if nav.compact { with_tooltip(b, item.label.clone()) } else { b.into() });
            }
            col = col.push(g);
        }

        col = col.push(space().height(Length::Fill));
        let mut foot = Column::new().spacing(s.space_xxs);
        for f in nav.footer {
            foot = foot.push(f);
        }
        if let (Some(v), false) = (&nav.version, nav.compact) {
            foot = foot.push(
                container(apply(text(v.clone()), Type::Caption).font(font::MONO).class(TextClass::Muted))
                    .padding(Padding { top: s.space_xs, right: s.space_s, bottom: 0.0, left: s.space_s }),
            );
        }
        col = col.push(foot);

        let width = if nav.compact { s.control_2xl } else { 7.0 * s.control_md };
        let pad = if nav.compact {
            Padding::from([s.space_s + s.space_xs, s.space_xs])
        } else {
            Padding::from([s.space_s + s.space_xs, s.space_s])
        };
        container(col).width(width).height(Length::Fill).padding(pad).into()
    }
}

// ---------------------------------------------------------------------------
// Header bar
// ---------------------------------------------------------------------------

/// Header bar variants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HeaderVariant {
    /// 48px, a line below — the top of a window or a full-window view.
    #[default]
    App,
    /// Inside a pane: a 22px page title, a description, actions at the bottom.
    Page,
}

/// A header bar. Build with [`header_bar`].
pub struct HeaderBar<'a, Message> {
    title: String,
    subtitle: Option<String>,
    variant: HeaderVariant,
    back: Option<Message>,
    actions: Vec<Element<'a, Message>>,
}

/// A header bar with a title. Under Hyprland it is also what names the window:
/// apps draw no title bars.
pub fn header_bar<'a, Message>(title: impl Into<String>) -> HeaderBar<'a, Message> {
    HeaderBar { title: title.into(), subtitle: None, variant: HeaderVariant::App, back: None, actions: Vec::new() }
}

impl<'a, Message: Clone + 'a> HeaderBar<'a, Message> {
    pub fn subtitle(mut self, s: impl Into<String>) -> Self {
        self.subtitle = Some(s.into());
        self
    }
    pub fn variant(mut self, v: HeaderVariant) -> Self {
        self.variant = v;
        self
    }
    /// The page-title form.
    pub fn page(self) -> Self {
        self.variant(HeaderVariant::Page)
    }
    /// A ghost `arrow-left` icon button before the title.
    pub fn back(mut self, m: Message) -> Self {
        self.back = Some(m);
        self
    }
    /// An action on the right: icon buttons, a small search field, at most two buttons.
    pub fn action(mut self, e: impl Into<Element<'a, Message>>) -> Self {
        self.actions.push(e.into());
        self
    }
}

impl<'a, Message: Clone + 'a> From<HeaderBar<'a, Message>> for Element<'a, Message> {
    fn from(h: HeaderBar<'a, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let page = h.variant == HeaderVariant::Page;
        let title = if page {
            apply(text(h.title), Type::H2)
        } else {
            text(h.title)
                .size(s.font_lg)
                .line_height(Pixels(s.line_lg))
                .font(font::sans(iced::font::Weight::Semibold))
        }
        .wrapping(text::Wrapping::None)
        .class(TextClass::Primary);
        let mut titles = column![title].width(Length::Fill);
        if let Some(sub) = h.subtitle {
            titles = titles.push(if page {
                apply(text(sub), Type::Body).class(TextClass::Secondary)
            } else {
                apply(text(sub), Type::Caption).class(TextClass::Muted)
            });
        }
        let mut line = row![].spacing(s.space_s).align_y(if page { Alignment::End } else { Alignment::Center });
        if let Some(m) = h.back {
            line = line.push(icon_button("arrow-left", "Back").size(ControlSize::Md).on_press(m));
        }
        line = line.push(titles);
        if !h.actions.is_empty() {
            line = line.push(row(h.actions).spacing(s.space_xs).align_y(Alignment::Center));
        }
        if page {
            container(line)
                .padding(Padding { top: s.space_md, right: 0.0, bottom: s.space_s + s.space_xs, left: 0.0 })
                .width(Length::Fill)
                .into()
        } else {
            column![
                container(line)
                    .padding(Padding::from([0.0, s.space_md]))
                    .height(s.control_2xl)
                    .center_y(s.control_2xl)
                    .width(Length::Fill)
                    .class(Container::Header),
                rule::horizontal(t.shape.border_1),
            ]
            .into()
        }
    }
}

// ---------------------------------------------------------------------------
// Page and app shell
// ---------------------------------------------------------------------------

/// A page in the pane: an optional page-title header, then blocks 8px apart,
/// 24px side padding, at most 720px wide and left-aligned, scrolling.
pub struct Page<'a, Message> {
    header: Option<HeaderBar<'a, Message>>,
    blocks: Vec<Element<'a, Message>>,
    max_width: f32,
    scroll: bool,
}

/// An empty page.
pub fn page<'a, Message>() -> Page<'a, Message> {
    Page { header: None, blocks: Vec::new(), max_width: 720.0, scroll: true }
}

impl<'a, Message: Clone + 'a> Page<'a, Message> {
    fn header_mut(&mut self) -> &mut HeaderBar<'a, Message> {
        self.header.get_or_insert_with(|| header_bar(String::new()).page())
    }
    /// The page title (the page-title header bar).
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.header_mut().title = title.into();
        self
    }
    /// The one-line description under the title.
    pub fn description(mut self, d: impl Into<String>) -> Self {
        self.header_mut().subtitle = Some(d.into());
        self
    }
    /// At most one page action ("Identify").
    pub fn action(mut self, e: impl Into<Element<'a, Message>>) -> Self {
        self.header_mut().actions.push(e.into());
        self
    }
    /// A block of content.
    pub fn push(mut self, e: impl Into<Element<'a, Message>>) -> Self {
        self.blocks.push(e.into());
        self
    }
    /// A wider page (a table, a gallery). The 720px measure is for reading.
    pub fn max_width(mut self, w: f32) -> Self {
        self.max_width = w;
        self
    }
    /// Turn scrolling off (the page manages its own scrollable).
    pub fn no_scroll(mut self) -> Self {
        self.scroll = false;
        self
    }
}

impl<'a, Message: Clone + 'a> From<Page<'a, Message>> for Element<'a, Message> {
    fn from(p: Page<'a, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let mut col = Column::new().spacing(s.space_s).max_width(p.max_width).width(Length::Fill);
        if let Some(h) = p.header {
            col = col.push(h);
        }
        for b in p.blocks {
            col = col.push(b);
        }
        let side = s.space_md + s.space_s;
        let body = container(col).padding(Padding { top: 0.0, right: side, bottom: s.space_md, left: side });
        if p.scroll {
            scrollable(body)
                .direction(scrollable::Direction::Vertical(
                    scrollable::Scrollbar::new().width(s.space_xs).scroller_width(s.space_xs).margin(s.space_xxs),
                ))
                .width(Length::Fill)
                .height(Length::Fill)
                .into()
        } else {
            body.width(Length::Fill).height(Length::Fill).into()
        }
    }
}

/// The app shell: the rail on the window ground and the content pane inset 8px
/// (`surface-raised`, `border-subtle`, `rounded`), the whole on `surface-base`.
pub fn app_shell<'a, Message: 'a>(
    nav: impl Into<Element<'a, Message>>,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let t = theme::tokens();
    let s = &t.size;
    let pane = container(content).width(Length::Fill).height(Length::Fill).class(Container::Pane).clip(true);
    let inset = Padding { top: s.space_s, right: s.space_s, bottom: s.space_s, left: 0.0 };
    container(row![nav.into(), container(pane).padding(inset)].height(Length::Fill))
        .width(Length::Fill)
        .height(Length::Fill)
        .class(Container::Window)
        .into()
}

/// A single-view window (no rail): an app header bar over the content, on
/// `surface-base`. For viewers, players and wizards.
pub fn window<'a, Message: 'a>(
    header: impl Into<Element<'a, Message>>,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    container(column![header.into(), container(content).width(Length::Fill).height(Length::Fill)])
        .width(Length::Fill)
        .height(Length::Fill)
        .class(Container::Window)
        .into()
}
