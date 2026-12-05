//! Scheme card (`design/system/components/SchemeCard`): a colour scheme as a
//! miniature desktop, so people can compare and pick one (Settings →
//! Appearance).
//!
//! ```ignore
//! use ewe::widget::{scheme_card, new_scheme_card, ColorScheme};
//! let dark = ColorScheme::from_tokens(ewe::tokens::Tokens::ewe_dark());
//! scheme_card(&dark).builtin(true).selected(current == "ewe-dark").on_press(Msg::Apply("ewe-dark"))
//! scheme_card(&kanagawa).selected(current == "kanagawa").on_press(Msg::Apply("kanagawa"))
//!     .on_duplicate(Msg::Duplicate("kanagawa")).on_export(Msg::Export("kanagawa")).on_remove(Msg::Remove("kanagawa"))
//! new_scheme_card().on_press(Msg::Import)
//! ```
//!
//! **Card:** 192px, 8px padding and gap, `surface-raised`, 1px `border-subtle`,
//! `rounded`; `surface-hover` on hover; picked: a 2px `accent-text` edge.
//! **Preview** (112px, `secondary` radius), drawn in the scheme's own colours:
//! its base and border, a bar with an accent pill and two dots, a window with
//! text lines and an accent button, and a popup. **Name** 13px 500; three 8px
//! **dots** (accent, success, danger); the **marker**: a `check` when picked,
//! a `lock` for a built-in scheme, an overflow menu (Duplicate, Export,
//! Remove) for one of the person's own. The "New scheme" card has a dashed
//! `border-strong` preview with a `plus`.
//!
//! The app supplies the schemes (`ewe-theme scheme list` / `show`); applying
//! one is the app's (`ewe-theme scheme apply`). Ewe Dark and Ewe Light come
//! first and can't be removed. Put the cards in a `focus::group` so the arrows
//! move between them (a radio group).

use iced::widget::{Row, button as iced_button, column, container, row, space};
use iced::{Alignment, Length, Padding};

use crate::Element;
use crate::focus::{Ring, focusable};
use crate::icon::icon;
use crate::theme::{self, Button as BtnClass, Container, Mode, Rgba, Text as TextClass, Tokens};
use crate::typography::Type;
use crate::widget::button::icon_button;
use crate::widget::ellipsis::ellipsis;
use crate::widget::marks::dashed_box;
use crate::widget::menu::{menu, menu_button, menu_item};
use crate::widget::size::ControlSize;

/// The colours a scheme preview is drawn in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SchemePalette {
    pub base: Rgba,
    pub raised: Rgba,
    pub overlay: Rgba,
    pub border: Rgba,
    pub text: Rgba,
    pub muted: Rgba,
    pub accent: Rgba,
    pub success: Rgba,
    pub danger: Rgba,
}

/// A colour scheme as the Scheme card shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct ColorScheme {
    pub slug: String,
    pub name: String,
    pub variant: Mode,
    pub palette: SchemePalette,
}

impl ColorScheme {
    /// A scheme's card data from its resolved tokens (the built-ins, or what
    /// `ewe-theme scheme show` resolves).
    pub fn from_tokens(t: &Tokens) -> ColorScheme {
        let c = &t.color;
        ColorScheme {
            slug: t.scheme.slug.clone(),
            name: t.scheme.name.clone(),
            variant: t.mode,
            palette: SchemePalette {
                base: c.surface_base,
                raised: c.surface_raised,
                overlay: c.surface_overlay,
                border: c.border_subtle,
                text: c.text_primary,
                muted: c.text_disabled,
                accent: c.accent,
                success: c.success,
                danger: c.danger,
            },
        }
    }
}

/// A scheme card. Build with [`scheme_card`] or [`new_scheme_card`].
pub struct SchemeCard<'a, Message> {
    scheme: Option<&'a ColorScheme>,
    builtin: bool,
    selected: bool,
    on_press: Option<Message>,
    on_duplicate: Option<Message>,
    on_export: Option<Message>,
    on_remove: Option<Message>,
}

/// The card for `scheme`.
pub fn scheme_card<'a, Message>(scheme: &'a ColorScheme) -> SchemeCard<'a, Message> {
    SchemeCard {
        scheme: Some(scheme),
        builtin: false,
        selected: false,
        on_press: None,
        on_duplicate: None,
        on_export: None,
        on_remove: None,
    }
}

/// The "New scheme" card: a dashed preview with a `plus`.
pub fn new_scheme_card<'a, Message>() -> SchemeCard<'a, Message> {
    SchemeCard {
        scheme: None,
        builtin: false,
        selected: false,
        on_press: None,
        on_duplicate: None,
        on_export: None,
        on_remove: None,
    }
}

impl<'a, Message: Clone + 'a> SchemeCard<'a, Message> {
    /// Ewe Dark or Ewe Light: a `lock`, no menu.
    pub fn builtin(mut self, builtin: bool) -> Self {
        self.builtin = builtin;
        self
    }
    /// The scheme in use: the 2px `accent-text` edge and a `check`.
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
    /// Apply it (the "New scheme" card: start a new one).
    pub fn on_press(mut self, m: Message) -> Self {
        self.on_press = Some(m);
        self
    }
    pub fn on_press_maybe(mut self, m: Option<Message>) -> Self {
        self.on_press = m;
        self
    }
    /// The menu's Duplicate (the person's own schemes).
    pub fn on_duplicate(mut self, m: Message) -> Self {
        self.on_duplicate = Some(m);
        self
    }
    /// The menu's Export (as YAML).
    pub fn on_export(mut self, m: Message) -> Self {
        self.on_export = Some(m);
        self
    }
    /// The menu's Remove.
    pub fn on_remove(mut self, m: Message) -> Self {
        self.on_remove = Some(m);
        self
    }
}

/// A box in the scheme's own colours.
fn swatch<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    fill: Rgba,
    line: Option<Rgba>,
    radius: f32,
) -> iced::widget::Container<'a, Message, theme::Theme> {
    container(content).class(Container::Swatch { fill, line, radius })
}

/// A bar `portion` percent of the width (the CSS `width: 60%`).
fn portion<'a, Message: 'a>(fill: Rgba, height: f32, portion: u16) -> Element<'a, Message> {
    let r = theme::tokens().shape.border_2;
    row![
        swatch(space(), fill, None, r).width(Length::FillPortion(portion)).height(height),
        space().width(Length::FillPortion(100 - portion)),
    ]
    .into()
}

/// The miniature desktop.
fn preview<'a, Message: 'a>(p: &SchemePalette) -> Element<'a, Message> {
    let t = theme::tokens();
    let s = &t.size;
    let sh = &t.shape;
    let bw = sh.border_1;
    let dot = |c: Rgba, w: f32| {
        swatch(space(), c, None, if w > s.space_xs { sh.border_2 } else { sh.full }).width(w).height(s.space_xs)
    };
    // the bar: an accent pill and two dots on the base, a line under it
    let bar = column![
        container(
            row![dot(p.accent, s.space_s), dot(p.muted, s.space_xs), dot(p.muted, s.space_xs)].spacing(s.space_xxs)
        )
        .padding(Padding::from([0.0, s.space_xs]))
        .center_y(s.space_md - bw)
        .width(Length::Fill),
        swatch(space(), p.border, None, 0.0).width(Length::Fill).height(bw),
    ];
    // a window with a heading, two text lines and an accent button
    let button_w = s.space_md + s.space_xs;
    let window = swatch(
        column![
            portion(p.text, s.space_xs, 60),
            portion(p.muted, sh.border_2, 80),
            portion(p.muted, sh.border_2, 55),
            space().height(Length::Fill),
            row![
                space().width(Length::Fill),
                swatch(space(), p.accent, None, sh.border_2).width(button_w).height(s.space_s)
            ],
        ]
        .spacing(s.space_xxs),
        p.raised,
        Some(p.border),
        sh.slight,
    )
    .padding(s.space_xs)
    .width(Length::Fill)
    .height(Length::Fill);
    let window = container(window)
        .padding(Padding {
            top: s.space_md + s.space_s - bw,
            right: s.space_lg + s.space_s - bw,
            bottom: s.space_s - bw,
            left: s.space_s - bw,
        })
        .width(Length::Fill)
        .height(Length::Fill);
    let popup = container(swatch(space(), p.overlay, Some(p.border), sh.slight).width(s.space_lg).height(s.space_lg))
        .padding(Padding { top: 2.0 * s.space_md - bw, right: s.space_s - bw, ..Padding::ZERO })
        .align_right(Length::Fill)
        .height(Length::Fill);
    let inner = iced::widget::stack![bar, window, popup].width(Length::Fill).height(Length::Fill);
    swatch(inner, p.base, Some(p.border), sh.secondary)
        .padding(bw)
        .width(Length::Fill)
        .height(2.0 * s.control_2xl + s.space_md)
        .clip(true)
        .into()
}

impl<'a, Message: Clone + 'a> From<SchemeCard<'a, Message>> for Element<'a, Message> {
    fn from(c: SchemeCard<'a, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let sh = &t.shape;
        let preview_h = 2.0 * s.control_2xl + s.space_md;
        let (top, meta): (Element<'a, Message>, Element<'a, Message>) = match c.scheme {
            None => (
                container(dashed_box(
                    container(icon("plus").px(s.icon_lg).class(TextClass::Secondary)).center(Length::Fill),
                    sh.secondary,
                ))
                .width(Length::Fill)
                .height(preview_h)
                .into(),
                container(ellipsis(crate::tr!("libewe-scheme-new")).style(Type::Body).class(TextClass::Secondary))
                    .padding(Padding::from([0.0, s.space_xxs]))
                    .into(),
            ),
            Some(scheme) => {
                let p = &scheme.palette;
                // three 8px dots, overlapping, each in a 1px `surface-raised` ring
                let ring = s.space_s + 2.0 * sh.border_1;
                let dots = Row::with_children([p.accent, p.success, p.danger].map(|col| {
                    container(swatch(space(), col, None, sh.full).width(s.space_s).height(s.space_s))
                        .center(ring)
                        .class(Container::fill_rounded(t.color.surface_raised, sh.full))
                        .into()
                }))
                .spacing(-(2.0 * sh.border_1 + s.space_xxs));
                let mut line = row![
                    ellipsis(scheme.name.clone()).style(Type::BodyStrong).class(TextClass::Primary).width(Length::Fill),
                    dots
                ]
                .spacing(s.space_xs)
                .align_y(Alignment::Center);
                if c.selected {
                    line = line.push(icon("check").px(s.icon_md).class(TextClass::Accent));
                } else if c.builtin {
                    line = line.push(icon("lock").px(s.icon_md).class(TextClass::Accent));
                }
                if !c.builtin {
                    let mut m = menu();
                    m = m.item(
                        menu_item(crate::tr!("libewe-scheme-duplicate"))
                            .icon("copy")
                            .on_press_maybe(c.on_duplicate.clone()),
                    );
                    m = m.item(
                        menu_item(crate::tr!("libewe-scheme-export"))
                            .icon("download")
                            .on_press_maybe(c.on_export.clone()),
                    );
                    m = m.divider().item(
                        menu_item(crate::tr!("libewe-remove"))
                            .icon("trash-2")
                            .danger()
                            .on_press_maybe(c.on_remove.clone()),
                    );
                    let more = icon_button("ellipsis", crate::tr!("libewe-scheme-options")).size(ControlSize::Sm);
                    line = line.push(menu_button(more, m));
                }
                (preview(p), container(line).padding(Padding::from([0.0, s.space_xxs])).into())
            }
        };
        let content = column![top, meta].spacing(s.space_s).width(Length::Fill);
        let on_press = c.on_press;
        let b = iced_button(content)
            .padding(s.space_s)
            .width(6.0 * s.control_lg)
            .on_press_maybe(on_press.clone())
            .class(BtnClass::Pick { selected: c.selected });
        focusable(b).on_activate_maybe(on_press).ring(Ring::Outside).radius(sh.rounded).into()
    }
}
