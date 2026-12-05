//! ewe Gallery — every libewe component, in the person's scheme or a built-in.
//!
//! It is a real libewe app (`ewe-gallery`) and the source of the headless
//! screenshots (`ewe-shot`): one page per component group. To add a page, add a
//! `Page` variant and its module in `pages/`.
//!
//! Demo state lives in maps keyed by a `&'static str`, so a page can add
//! switches, fields and sliders without touching this file.

use std::collections::HashMap;
use std::path::PathBuf;

use ewe::app::{App, Core};
use ewe::iced::Task;
use ewe::iced::widget::{combo_box, text_editor};
use ewe::prelude::*;
use ewe::widget::calendar::{Date, Time};
use ewe::widget::{
    ControlSize, FileDrop, FileDropEvent, ToastEvent, Toasts, app_shell, button, column, file_drop_events, modal,
    nav_order, nav_shortcuts, row, side_nav, toaster, with_sheet,
};

#[cfg(test)]
mod controls_tests;
pub mod pages;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_display;

pub use pages::Page;

/// The gallery's "today": the design system's views are dated 17 September 2026.
pub const TODAY: Date = ewe::widget::calendar::date(2026, 9, 17);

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
    /// Show one of the demo toasts (`pages::overlays::push_toast`).
    PushToast(&'static str),
    Toast(ToastEvent),
    Date(&'static str, Date),
    Time(&'static str, Time),
    Drop(FileDropEvent),
    /// The Cards page (app cards, media player, install wizard).
    Cards(pages::cards::Msg),
    /// The Settings page (settings page, appearance, accessibility, Wi-Fi, Bluetooth).
    Settings(pages::settings::Msg),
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
    pub toasts: Toasts<Message>,
    pub dates: HashMap<&'static str, Date>,
    pub times: HashMap<&'static str, Time>,
    pub drop: FileDrop,
    pub dropped: Vec<PathBuf>,
    pub cards: pages::cards::State,
    pub settings: pages::settings::State,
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
    pub fn date(&self, key: &str) -> Option<Date> {
        self.dates.get(key).copied()
    }
    pub fn time(&self, key: &str) -> Time {
        self.times.get(key).copied().unwrap_or(Time::midnight())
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
        g.dates.insert("start", TODAY);
        g.times.insert("from", ewe::widget::calendar::time(20, 0));
        g.times.insert("to", ewe::widget::calendar::time(7, 0));
        g.times.insert("alarm", ewe::widget::calendar::time(7, 30));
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
            Message::PushToast(k) => pages::overlays::push_toast(self, k),
            Message::Toast(e) => {
                // an action hands its message back: run it like any other
                if let Some(m) = self.toasts.update(e) {
                    self.update(m);
                }
            }
            Message::Date(k, d) => {
                self.dates.insert(k, d);
            }
            Message::Time(k, v) => {
                self.times.insert(k, v);
            }
            Message::Drop(e) => {
                if let Some(path) = self.drop.update(e) {
                    self.dropped.push(path);
                }
            }
            Message::Cards(m) => self.cards.update(m),
            Message::Settings(m) => self.settings.update(m),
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
        let shell = app_shell(
            side_nav(pages::groups(), self.page)
                .on_select(Message::Nav)
                .brand("ewe Gallery")
                .version(format!("libewe {}", ewe::app::TOOLKIT_VERSION))
                .footer(switcher)
                .compact(core.compact()),
            pages::view(self, core),
        );
        // window-level layers: a sheet at the edge, toasts at the bottom, a
        // modal dialog over everything
        let shell = with_sheet(shell, pages::overlays::sheet_for(self));
        let shell = toaster(shell, &self.toasts, Message::Toast);
        modal(shell, pages::overlays::dialog_for(self))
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
        Subscription::batch([
            nav_shortcuts(nav_order(pages::groups()), Message::Nav),
            self.toasts.subscription().map(Message::Toast),
            file_drop_events().map(Message::Drop),
            self.settings.subscription().map(Message::Settings),
        ])
    }

    fn activate(&mut self, _core: &Core, args: ewe::app::Args) -> Task<Message> {
        if let Some(p) = args.value("--page").and_then(Page::from_slug) {
            self.page = p;
        }
        Task::none()
    }
}
