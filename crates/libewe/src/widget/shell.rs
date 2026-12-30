//! The app shell: Side navigation, Header bar, the pane and the page
//! (`AppShell`, `SideNav`, `HeaderBar` cards) — the window layout Settings,
//! Komble and Sync share.
//!
//! ```text
//! app_shell(
//!     side_nav(&GROUPS, self.section)
//!         .on_select(Message::Navigate)
//!         .brand("Settings")
//!         .app("ewe-settings")
//!         .version(env!("CARGO_PKG_VERSION"))
//!         .compact(core.compact()),
//!     page()
//!         .title("Displays")
//!         .description("Resolution, scale and arrangement")
//!         .push(…),
//! )
//! ```

use std::hash::Hash;
use std::sync::Arc;

use iced::advanced::subscription::{self, EventStream, Recipe};
use iced::futures::StreamExt;
use iced::futures::stream::BoxStream;
use iced::widget::{Column, button as iced_button, column, container, row, rule, scrollable, space, svg, text};
use iced::{Alignment, Length, Padding, Pixels, Subscription, event, keyboard};

use crate::focus::{self, Ring, focusable};
use crate::icon::icon;
use crate::theme::{self, Button as BtnClass, Container, Svg, Text as TextClass, Tone};
use crate::typography::{Type, apply};
use crate::widget::app_icon::app_icon;
use crate::widget::button::{ControlSize, icon_button};
use crate::widget::ellipsis::ellipsis;
use crate::widget::tooltip::tooltip;
use crate::{Element, font};
use ewe_tokens::Mode;

/// Below this window width the rail collapses to icons (AppShell, SideNav).
pub const RAIL_COMPACT_BELOW: f32 = 720.0;

/// Below this window width a page takes its narrow tier ([`Page::narrow`]):
/// 16px sides instead of 24, a title that wraps, rows whose trailing part
/// drops under the text ([`ListRow::wrap_trailing`](crate::widget::ListRow::wrap_trailing))
/// — ewe's settings pages' `@media (max-width: 480px)`.
pub const NARROW_BELOW: f32 = 480.0;

/// ewe's logo: five tiled windows, the head, an earring. The windows and the ring
/// are `text-primary`, the head is the accent (`accent-pressed` on a light scheme:
/// plain gold is too pale there). It stands for the whole system; an app shows its
/// own icon ([`SideNav::app`]). One drawing for every size.
pub fn mark<'a, Message: 'a>(size: f32) -> Element<'a, Message> {
    static LOGO: &str = include_str!("../../../../assets/logos/ewe-mark-accent.svg");
    let t = theme::tokens();
    let head = if t.mode == Mode::Light { t.color.accent_pressed } else { t.color.accent };
    let art = LOGO.replace("#faf9f6", &t.color.text_primary.to_hex()).replace("#eeb407", &head.to_hex());
    svg(svg::Handle::from_memory(art.into_bytes())).width(size).height(size).into()
}

/// The logo in one ink, a text role, at an opacity a card states (the App card's
/// featured banner carries it at 8% in the corner). A tint's alpha does not reach
/// an SVG.
pub fn faded_mark<'a, Message: 'a>(size: f32, tint: TextClass, opacity: f32) -> Element<'a, Message> {
    static ONE_INK: &[u8] = include_bytes!("../../../../assets/logos/ewe-mark.svg");
    let handle = svg::Handle::from_memory(ONE_INK);
    svg(handle).width(size).height(size).class(Svg::Tint(tint)).opacity(opacity).into()
}

/// What stands before the name in the rail: the app's icon, else ewe's logo.
fn brand_art<'a, Message: 'a>(app: Option<&str>, size: f32) -> Element<'a, Message> {
    match app {
        Some(name) => app_icon(name).px(size).into(),
        None => mark(size),
    }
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
    /// The badge's status: `None` is the neutral count; a tone draws it solid
    /// in that tone ("2 need you" in `warning`, a failure in `danger`).
    pub badge_tone: Option<Tone>,
    pub disabled: bool,
}

impl<Id> NavItem<Id> {
    pub fn new(id: Id, label: impl Into<String>, icon: &'static str) -> Self {
        NavItem { id, label: label.into(), icon, badge: None, badge_tone: None, disabled: false }
    }
    pub fn badge(mut self, b: impl Into<String>) -> Self {
        self.badge = Some(b.into());
        self
    }
    /// The count badge in a status tone, solid (Badge card: a count that asks
    /// for action). Without it the badge is neutral.
    pub fn badge_tone(mut self, tone: Tone) -> Self {
        self.badge_tone = Some(tone);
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

/// The ids of every enabled item, in order — for Ctrl+1…9.
pub fn nav_order<Id: Clone>(groups: &[NavGroup<Id>]) -> Vec<Id> {
    groups.iter().flat_map(|g| g.items.iter().filter(|i| !i.disabled).map(|i| i.id.clone())).collect()
}

/// Ctrl+1 … Ctrl+9 → the first nine ids of `order` (see [`nav_order`]). For an
/// app that already listens to the keyboard; [`nav_shortcuts`] is the
/// ready-made subscription.
pub fn nav_shortcut<Id: Clone>(order: &[Id], key: &keyboard::Key, modifiers: keyboard::Modifiers) -> Option<Id> {
    if !modifiers.control() || modifiers.alt() || modifiers.logo() {
        return None;
    }
    let keyboard::Key::Character(c) = key else {
        return None;
    };
    let digit = c.chars().next().filter(|c| ('1'..='9').contains(c))?;
    order.get(digit as usize - '1' as usize).cloned()
}

/// A subscription that sends `on_select(id)` for Ctrl+1 … Ctrl+9 (SideNav:
/// "Ctrl+1 to Ctrl+9 jump to the first nine sections") when no control took the
/// key.
///
/// ```ignore
/// fn subscription(&self) -> Subscription<Message> {
///     nav_shortcuts(nav_order(groups()), Message::Navigate)
/// }
/// ```
pub fn nav_shortcuts<Id, Message>(
    order: Vec<Id>,
    on_select: impl Fn(Id) -> Message + Send + Sync + 'static,
) -> Subscription<Message>
where
    Id: Clone + Hash + Send + 'static,
    Message: Send + 'static,
{
    struct Shortcuts<Id, Message> {
        order: Vec<Id>,
        on_select: Arc<dyn Fn(Id) -> Message + Send + Sync>,
    }

    impl<Id, Message> Recipe for Shortcuts<Id, Message>
    where
        Id: Clone + Hash + Send + 'static,
        Message: Send + 'static,
    {
        type Output = Message;

        fn hash(&self, state: &mut subscription::Hasher) {
            std::any::TypeId::of::<Self>().hash(state);
            self.order.hash(state);
        }

        fn stream(self: Box<Self>, input: EventStream) -> BoxStream<'static, Message> {
            let Shortcuts { order, on_select } = *self;
            input
                .filter_map(move |e| {
                    let hit = match e {
                        subscription::Event::Interaction {
                            event: iced::Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }),
                            status: event::Status::Ignored,
                            ..
                        } => nav_shortcut(&order, &key, modifiers).map(&*on_select),
                        _ => None,
                    };
                    iced::futures::future::ready(hit)
                })
                .boxed()
        }
    }

    subscription::from_recipe(Shortcuts { order, on_select: Arc::new(on_select) })
}

/// The rail. Build with [`side_nav`].
pub struct SideNav<'a, Id, Message> {
    groups: &'a [NavGroup<Id>],
    value: Id,
    on_select: Option<Box<dyn Fn(Id) -> Message + 'a>>,
    brand: Option<String>,
    app: Option<String>,
    version: Option<String>,
    footer: Vec<Element<'a, Message>>,
    compact: bool,
}

/// The side navigation for `groups`, with `value` selected. Without
/// [`SideNav::on_select`] the items are disabled.
pub fn side_nav<'a, Id, Message>(groups: &'a [NavGroup<Id>], value: Id) -> SideNav<'a, Id, Message> {
    SideNav {
        groups,
        value,
        on_select: None,
        brand: None,
        app: None,
        version: None,
        footer: Vec::new(),
        compact: false,
    }
}

impl<'a, Id: Clone + PartialEq + 'a, Message: Clone + 'a> SideNav<'a, Id, Message> {
    /// The id of the item chosen (a click, Enter, or the arrow keys).
    pub fn on_select(mut self, f: impl Fn(Id) -> Message + 'a) -> Self {
        self.on_select = Some(Box::new(f));
        self
    }
    /// The app name ("Settings"), after its icon ([`SideNav::app`]) or, without one, ewe's logo.
    pub fn brand(mut self, name: impl Into<String>) -> Self {
        self.brand = Some(name.into());
        self
    }
    /// The app's icon in front of its name: a desktop file id or an icon name
    /// ("ewe-settings"), drawn from the person's icon theme.
    pub fn app(mut self, icon: impl Into<String>) -> Self {
        self.app = Some(icon.into());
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

/// The rail's count badge: the Badge component, neutral — or solid in a tone.
fn count_badge<'a, Message: 'a>(label: String, tone: Option<Tone>) -> Element<'a, Message> {
    match tone {
        Some(tone) => crate::widget::badge::badge(label).tone(tone).solid().into(),
        None => crate::widget::badge::badge(label).into(),
    }
}

impl<'a, Id: Clone + PartialEq + 'a, Message: Clone + 'a> From<SideNav<'a, Id, Message>> for Element<'a, Message> {
    fn from(nav: SideNav<'a, Id, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let item_h = s.control_md;
        let mut col = Column::new().spacing(s.space_md).height(Length::Fill);

        if let Some(name) = &nav.brand {
            let brand: Element<'a, Message> = if nav.compact {
                container(brand_art(nav.app.as_deref(), s.icon_xl))
                    .center_x(Length::Fill)
                    .height(s.control_lg)
                    .center_y(s.control_lg)
                    .into()
            } else {
                container(
                    row![
                        brand_art(nav.app.as_deref(), s.icon_xl),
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

        // Every group in one roving focus group: Up and Down move between items
        // across group headings; the ring sits on the item's edge.
        let mut groups = Column::new().spacing(s.space_md);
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
                let msg = nav.on_select.as_ref().filter(|_| !item.disabled).map(|f| f(item.id.clone()));
                let content: Element<'a, Message> = if nav.compact {
                    // the count stays on the icon (the label is a tooltip now)
                    let glyph: Element<'a, Message> = match &item.badge {
                        Some(b) => {
                            let badge = match item.badge_tone {
                                Some(tone) => crate::widget::badge::badge(b.clone()).tone(tone).solid(),
                                None => crate::widget::badge::badge(b.clone()),
                            };
                            crate::widget::badge::with_badge(icon(item.icon).class(icon_class), badge)
                        }
                        None => icon(item.icon).class(icon_class).into(),
                    };
                    container(glyph).center(Length::Fill).into()
                } else {
                    let label = ellipsis(item.label.clone())
                        .style(if selected { Type::BodyStrong } else { Type::Body })
                        .width(Length::Fill);
                    let mut r =
                        row![icon(item.icon).class(icon_class), label].spacing(s.space_s).align_y(Alignment::Center);
                    if let Some(b) = &item.badge {
                        r = r.push(count_badge(b.clone(), item.badge_tone));
                    }
                    container(r).center_y(Length::Fill).into()
                };
                let b = iced_button(content)
                    .padding(Padding::from([0.0, if nav.compact { 0.0 } else { s.space_s }]))
                    .height(item_h)
                    .width(Length::Fill)
                    .class(BtnClass::Nav { selected })
                    .on_press_maybe(msg.clone());
                let b = focusable(b).on_activate_maybe(msg).ring(Ring::Inside).radius(t.shape.secondary);
                let item_el: Element<'a, Message> =
                    if nav.compact { tooltip(b, item.label.clone()).into() } else { b.into() };
                g = g.push(item_el);
            }
            groups = groups.push(g);
        }
        col = col.push(focus::group(groups).axis(focus::Axis::Vertical));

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
    /// The page title wraps instead of ending in an ellipsis (a narrow page).
    wrap_title: bool,
    on_back: Option<Message>,
    actions: Vec<Element<'a, Message>>,
}

/// A header bar with a title. Under Hyprland it is also what names the window:
/// apps draw no title bars.
pub fn header_bar<'a, Message>(title: impl Into<String>) -> HeaderBar<'a, Message> {
    HeaderBar {
        title: title.into(),
        subtitle: None,
        variant: HeaderVariant::App,
        wrap_title: false,
        on_back: None,
        actions: Vec::new(),
    }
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
    /// A ghost `arrow-left` icon button before the title; pressing it sends this.
    pub fn on_back(mut self, m: Message) -> Self {
        self.on_back = Some(m);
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
        // One line: a long window or page title truncates with an ellipsis
        // (a narrow page's wraps, breaking a word longer than the line).
        let title: Element<'a, Message> = if page && h.wrap_title {
            apply(text(h.title), Type::H2)
                .wrapping(text::Wrapping::WordOrGlyph)
                .class(TextClass::Primary)
                .width(Length::Fill)
                .into()
        } else if page {
            ellipsis(h.title).style(Type::H2).class(TextClass::Primary).into()
        } else {
            ellipsis(h.title)
                .size(s.font_lg)
                .line_height(Pixels(s.line_lg))
                .font(font::sans(iced::font::Weight::Semibold))
                .class(TextClass::Primary)
                .into()
        };
        let mut titles = column![title].width(Length::Fill);
        if let Some(sub) = h.subtitle {
            titles = titles.push(if page {
                apply(text(sub), Type::Body).class(TextClass::Secondary)
            } else {
                apply(text(sub), Type::Caption).class(TextClass::Muted)
            });
        }
        let mut line = row![].spacing(s.space_s).align_y(if page { Alignment::End } else { Alignment::Center });
        if let Some(m) = h.on_back {
            line =
                line.push(icon_button("arrow-left", crate::i18n::tr("libewe-back")).size(ControlSize::Md).on_press(m));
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
    narrow: bool,
}

/// An empty page.
pub fn page<'a, Message>() -> Page<'a, Message> {
    Page { header: None, blocks: Vec::new(), max_width: 720.0, scroll: true, narrow: false }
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
    /// The narrow tier (a window under [`NARROW_BELOW`], `core.narrow()`):
    /// the page gives back its side padding (16px, `space-md`, instead of
    /// 24) and the title wraps instead of ending in an ellipsis. Rows that
    /// should fold their trailing part say so themselves
    /// ([`ListRow::wrap_trailing`](crate::widget::ListRow::wrap_trailing)).
    pub fn narrow(mut self, narrow: bool) -> Self {
        self.narrow = narrow;
        self
    }
}

impl<'a, Message: Clone + 'a> From<Page<'a, Message>> for Element<'a, Message> {
    fn from(p: Page<'a, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let mut col = Column::new().spacing(s.space_s).max_width(p.max_width).width(Length::Fill);
        if let Some(mut h) = p.header {
            h.wrap_title = p.narrow;
            col = col.push(h);
        }
        for b in p.blocks {
            col = col.push(b);
        }
        let side = if p.narrow { s.space_md } else { s.space_md + s.space_s };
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
