//! ewe Gallery — every libewe component, in the person's scheme or a built-in.
//!
//! It is a real libewe app (`ewe-gallery`) and the source of the headless
//! screenshots (`ewe-shot`): one page per component group. To add a page, add a
//! `Page` variant and its module in `pages/`.
//!
//! Demo state lives in maps keyed by a `&'static str`, so a page can add
//! switches, fields and sliders without touching this file.

use std::collections::HashMap;

use ewe::app::{App, Core};
use ewe::iced::Task;
use ewe::iced::widget::{combo_box, text_editor};
use ewe::prelude::*;
use ewe::widget::{ControlSize, app_shell, button, column, nav_order, nav_shortcuts, row, side_nav};

pub mod pages;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod controls_tests;
#[cfg(test)]
mod tests_display;

pub use pages::Page;

/// Which tokens the gallery shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Scheme {
    /// The person's `theme-tokens.json`, followed live.
    #[default]
    Live,
    Dark,
    Light,
}

#[derive(Debug, Clone)]
pub enum Message {
    Nav(Page),
    Toggle(&'static str, bool),
    Text(&'static str, String),
    Pick(&'static str, String),
    Slide(&'static str, f32),
    Press(&'static str),
    Scheme(Scheme),
    /// A textarea edit (the content lives in `Gallery::editors`).
    Edit(&'static str, text_editor::Action),
}

#[derive(Default)]
pub struct Gallery {
    pub page: Page,
    pub toggles: HashMap<&'static str, bool>,
    pub texts: HashMap<&'static str, String>,
    pub picks: HashMap<&'static str, String>,
    pub slides: HashMap<&'static str, f32>,
    pub last_press: Option<&'static str>,
    pub scheme: Scheme,
    /// Textarea contents (text_editor owns its text).
    pub editors: HashMap<&'static str, text_editor::Content>,
    /// Combobox options (combo_box owns its filter state).
    pub zones: combo_box::State<String>,
    pub apps: combo_box::State<String>,
}

impl Gallery {
    pub fn toggle(&self, key: &str) -> bool {
        self.toggles.get(key).copied().unwrap_or(false)
    }
    pub fn text(&self, key: &str) -> &str {
        self.texts.get(key).map(String::as_str).unwrap_or("")
    }
    pub fn pick(&self, key: &str) -> Option<&String> {
        self.picks.get(key)
    }
    pub fn slide(&self, key: &str, default: f32) -> f32 {
        self.slides.get(key).copied().unwrap_or(default)
    }

    /// A gallery with the demo state the screenshots show (switches on, a value
    /// typed, a slider part-way).
    pub fn demo(page: Page) -> Gallery {
        let mut g = Gallery { page, ..Gallery::default() };
        g.toggles.insert("night-light", true);
        g.toggles.insert("check-a", true);
        g.toggles.insert("switch-a", true);
        g.texts.insert("name", "ewe-laptop".into());
        g.picks.insert("select", "Comfortable".into());
        g.slides.insert("volume", 64.0);
        crate::pages::controls::demo(&mut g);
        g
    }

    pub fn update(&mut self, message: Message) {
        match message {
            Message::Nav(p) => self.page = p,
            Message::Toggle(k, v) => {
                self.toggles.insert(k, v);
            }
            Message::Text(k, v) => {
                self.texts.insert(k, v);
                crate::pages::controls::after_text(self, k);
            }
            Message::Pick(k, v) => {
                self.picks.insert(k, v);
            }
            Message::Slide(k, v) => {
                self.slides.insert(k, v);
            }
            Message::Press(k) => self.last_press = Some(k),
            Message::Edit(k, action) => {
                if let Some(c) = self.editors.get_mut(k) {
                    c.perform(action);
                }
            }
            Message::Scheme(s) => {
                self.scheme = s;
                let tokens = match s {
                    Scheme::Live => ewe::tokens::Tokens::read(&ewe::tokens::tokens_path())
                        .unwrap_or_else(|| ewe::tokens::Tokens::ewe_dark().clone()),
                    Scheme::Dark => ewe::tokens::Tokens::ewe_dark().clone(),
                    Scheme::Light => ewe::tokens::Tokens::ewe_light().clone(),
                };
                ewe::theme::set(tokens);
            }
        }
    }

    pub fn view<'a>(&'a self, core: &'a Core) -> Element<'a, Message> {
        let t = ewe::theme::tokens();
        let scheme_button = |label: &'static str, s: Scheme| {
            let b = button(label).size(ControlSize::Sm).on_press(Message::Scheme(s));
            if self.scheme == s { b.primary() } else { b.ghost() }
        };
        let switcher: Element<'a, Message> = if core.compact() {
            column![].into()
        } else {
            row![
                scheme_button("Live", Scheme::Live),
                scheme_button("Dark", Scheme::Dark),
                scheme_button("Light", Scheme::Light),
            ]
            .spacing(t.size.space_xxs)
            .into()
        };
        app_shell(
            side_nav(pages::groups(), self.page, Message::Nav)
                .brand("ewe Gallery")
                .version(format!("libewe {}", ewe::app::TOOLKIT_VERSION))
                .footer(switcher)
                .compact(core.compact()),
            pages::view(self, core),
        )
    }
}

impl App for Gallery {
    type Message = Message;
    const ID: &'static str = "ewe-gallery";
    const NAME: &'static str = "ewe Gallery";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    fn init(core: &Core) -> (Self, Task<Message>) {
        let page = core.args.value("--page").and_then(Page::from_slug).unwrap_or_default();
        (Gallery::demo(page), Task::none())
    }

    fn update(&mut self, _core: &Core, message: Message) -> Task<Message> {
        Gallery::update(self, message);
        Task::none()
    }

    fn view<'a>(&'a self, core: &'a Core) -> Element<'a, Message> {
        Gallery::view(self, core)
    }

    /// Ctrl+1 … Ctrl+9 jump to the pages, in rail order.
    fn subscription(&self) -> Subscription<Message> {
        nav_shortcuts(nav_order(pages::groups()), Message::Nav)
    }

    fn activate(&mut self, _core: &Core, args: ewe::app::Args) -> Task<Message> {
        if let Some(p) = args.value("--page").and_then(Page::from_slug) {
            self.page = p;
        }
        Task::none()
    }
}
