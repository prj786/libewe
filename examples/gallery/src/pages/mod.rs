//! The gallery's pages. One module per component group.
//!
//! To add a page: a `Page` variant, its slug in `slug()`, a `NavItem` in
//! `groups()`, an arm in `view()` and the module itself.

use std::sync::LazyLock;

use ewe::app::Core;
use ewe::prelude::*;
use ewe::widget::{NavGroup, NavItem};

use crate::{Gallery, Message};

mod buttons;
mod calendar;
pub mod focus;
mod foundations;
mod inputs;
mod lists;
pub mod overlays;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Page {
    #[default]
    Foundations,
    Buttons,
    Inputs,
    Lists,
    Focus,
    Overlays,
    Calendar,
}

impl Page {
    pub const ALL: &'static [Page] = &[
        Page::Foundations,
        Page::Buttons,
        Page::Inputs,
        Page::Lists,
        Page::Focus,
        Page::Overlays,
        Page::Calendar,
    ];

    /// The page's name in screenshots and `--page=`.
    pub fn slug(self) -> &'static str {
        match self {
            Page::Foundations => "foundations",
            Page::Buttons => "buttons",
            Page::Inputs => "inputs",
            Page::Lists => "lists",
            Page::Focus => "focus",
            Page::Overlays => "overlays",
            Page::Calendar => "calendar",
        }
    }

    pub fn from_slug(s: &str) -> Option<Page> {
        Page::ALL.iter().copied().find(|p| p.slug() == s)
    }
}

static GROUPS: LazyLock<Vec<NavGroup<Page>>> = LazyLock::new(|| {
    vec![
        NavGroup::new(vec![NavItem::new(Page::Foundations, "Foundations", "palette")]),
        NavGroup::new(vec![
            NavItem::new(Page::Buttons, "Buttons", "mouse-pointer-click"),
            NavItem::new(Page::Inputs, "Inputs", "text-cursor-input"),
            NavItem::new(Page::Lists, "Lists and settings", "list").badge("3"),
            NavItem::new(Page::Focus, "Keyboard focus", "keyboard"),
            NavItem::new(Page::Overlays, "Menus and overlays", "layers-2"),
            NavItem::new(Page::Calendar, "Calendar and pickers", "calendar"),
        ])
        .heading("Components"),
    ]
});

pub fn groups() -> &'static [NavGroup<Page>] {
    &GROUPS
}

pub fn view<'a>(g: &'a Gallery, core: &'a Core) -> Element<'a, Message> {
    match g.page {
        Page::Foundations => foundations::view(g, core),
        Page::Buttons => buttons::view(g, core),
        Page::Inputs => inputs::view(g, core),
        Page::Lists => lists::view(g, core),
        Page::Focus => focus::view(g, core),
        Page::Overlays => overlays::view(g, core),
        Page::Calendar => calendar::view(g, core),
    }
}
