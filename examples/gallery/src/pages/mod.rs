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
pub mod cards;
mod content;
pub mod controls;
pub mod data;
mod display;
mod drag;
mod feedback;
pub mod focus;
mod foundations;
mod inputs;
mod layout;
mod lists;
pub mod overlays;
pub mod settings;
mod shell;
pub mod system;
pub mod transfer;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Page {
    #[default]
    Foundations,
    Buttons,
    Inputs,
    Lists,
    Display,
    Feedback,
    Layout,
    Content,
    Drag,
    Transfer,
    Focus,
    Controls,
    Overlays,
    Calendar,
    Data,
    Cards,
    Settings,
    /// What the desktop is doing (ewe-system): in the rail only when the
    /// gallery runs live ([`crate::LIVE`]); screenshots draw the scripted models.
    System,
    Shell,
}

impl Page {
    pub const ALL: &'static [Page] = &[
        Page::Foundations,
        Page::Buttons,
        Page::Inputs,
        Page::Lists,
        Page::Display,
        Page::Feedback,
        Page::Layout,
        Page::Content,
        Page::Drag,
        Page::Transfer,
        Page::Focus,
        Page::Controls,
        Page::Overlays,
        Page::Calendar,
        Page::Data,
        Page::Cards,
        Page::Settings,
        Page::System,
        Page::Shell,
    ];

    /// The page's name in screenshots and `--page=`.
    pub fn slug(self) -> &'static str {
        match self {
            Page::Foundations => "foundations",
            Page::Buttons => "buttons",
            Page::Inputs => "inputs",
            Page::Lists => "lists",
            Page::Controls => "controls",
            Page::Display => "display",
            Page::Feedback => "feedback",
            Page::Layout => "layout",
            Page::Content => "content",
            Page::Drag => "drag",
            Page::Transfer => "transfer",
            Page::Focus => "focus",
            Page::Overlays => "overlays",
            Page::Calendar => "calendar",
            Page::Data => "data",
            Page::Cards => "cards",
            Page::Settings => "settings",
            Page::System => "system",
            Page::Shell => "shell",
        }
    }

    pub fn from_slug(s: &str) -> Option<Page> {
        Page::ALL.iter().copied().find(|p| p.slug() == s)
    }
}

static GROUPS: LazyLock<Vec<NavGroup<Page>>> = LazyLock::new(|| {
    let mut groups = vec![
        NavGroup::new(vec![NavItem::new(Page::Foundations, "Foundations", "palette")]),
        NavGroup::new(vec![
            NavItem::new(Page::Buttons, "Buttons", "mouse-pointer-click"),
            NavItem::new(Page::Inputs, "Inputs", "text-cursor-input"),
            NavItem::new(Page::Controls, "Form controls", "sliders-horizontal"),
            NavItem::new(Page::Lists, "Lists and settings", "list").badge("3"),
            NavItem::new(Page::Display, "Display", "tag"),
            NavItem::new(Page::Feedback, "Feedback", "loader-circle"),
            NavItem::new(Page::Layout, "Layout", "layout-grid"),
            NavItem::new(Page::Content, "Content", "layout-panel-left"),
            NavItem::new(Page::Drag, "Drag and drop", "move"),
            NavItem::new(Page::Transfer, "Transfer", "arrow-right-left"),
            NavItem::new(Page::Focus, "Keyboard focus", "keyboard"),
            NavItem::new(Page::Overlays, "Menus and overlays", "layers-2"),
            NavItem::new(Page::Calendar, "Calendar and pickers", "calendar"),
            NavItem::new(Page::Data, "Data at scale", "database"),
        ])
        .heading("Components"),
        NavGroup::new(vec![
            NavItem::new(Page::Cards, "Apps and media", "package"),
            NavItem::new(Page::Settings, "Settings blocks", "settings"),
        ])
        .heading("App cards"),
    ];
    // the live system only in the running gallery: screenshots and tests keep
    // the rail they have always had
    if crate::LIVE.load(std::sync::atomic::Ordering::SeqCst) {
        groups.push(NavGroup::new(vec![NavItem::new(Page::System, "System", "activity")]).heading("Desktop"));
    }
    groups
});

// The Shell page (`--page=shell`, `ewe-shot shell`) has no item in the side
// nav yet: an item there shows on every page and would change every golden.
// Adding it is one commit that adds the item and re-blesses all of them.
pub fn groups() -> &'static [NavGroup<Page>] {
    &GROUPS
}

pub fn view<'a>(g: &'a Gallery, core: &'a Core) -> Element<'a, Message> {
    match g.page {
        Page::Foundations => foundations::view(g, core),
        Page::Buttons => buttons::view(g, core),
        Page::Inputs => inputs::view(g, core),
        Page::Lists => lists::view(g, core),
        Page::Controls => controls::view(g, core),
        Page::Display => display::view(g, core),
        Page::Feedback => feedback::view(g, core),
        Page::Layout => layout::view(g, core),
        Page::Content => content::view(g, core),
        Page::Drag => drag::view(g, core),
        Page::Transfer => transfer::view(g, core),
        Page::Focus => focus::view(g, core),
        Page::Overlays => overlays::view(g, core),
        Page::Calendar => calendar::view(g, core),
        Page::Data => data::view(g, core),
        Page::Cards => cards::view(g, core),
        Page::Settings => settings::view(g, core),
        Page::System => system::view(g, core),
        Page::Shell => shell::view(g, core),
    }
}
