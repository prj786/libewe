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

use ewe::app::{App, Core, Window, WindowSpec};
use ewe::iced::widget::{combo_box, text_editor};
use ewe::iced::{Task, window};
use ewe::prelude::*;
use ewe::selection::{Pick, Selection};
use ewe::shortcuts::{Shortcut, Shortcuts};
use ewe::widget::calendar::{Date, Time};
use ewe::widget::{
    ControlSize, FileDrop, FileDropEvent, ToastEvent, Toasts, app_shell, button, column, file_drop_events, modal,
    nav_order, nav_shortcuts, row, side_nav, toaster, with_sheet,
};

#[cfg(test)]
mod controls_tests;
pub mod pages;
#[cfg(test)]
mod shell_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_data;
#[cfg(test)]
mod tests_display;

pub use pages::Page;

/// The gallery runs as an app (`ewe-gallery`), not in a screenshot or a test:
/// the System page joins the rail and its models come from the system.
pub static LIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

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
    /// The data page's lists: a click or key on `"rows"` or `"cells"`.
    Select(&'static str, Pick),
    /// Enter or a double click on an item of the data page's lists.
    Activate(&'static str, usize),
    /// Scroll the data page's list to a row.
    ScrollTo(usize),
    OpenWindow,
    CloseWindow(window::Id),
    Quit,
    /// The Cards page (app cards, media player, install wizard).
    Cards(pages::cards::Msg),
    /// The Settings page (settings page, appearance, accessibility, Wi-Fi, Bluetooth).
    Settings(pages::settings::Msg),
    /// The Transfer page (drops in, drags out, the files clipboard).
    Transfer(pages::transfer::Msg),
    /// The System page: a model from a watcher.
    System(pages::system::Msg),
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
    /// The data page's selections.
    pub rows: Selection,
    pub cells: Selection,
    /// The last item opened on the data page: `(which list, index)`.
    pub opened: Option<(&'static str, usize)>,
    pub cards: pages::cards::State,
    pub settings: pages::settings::State,
    pub transfer: pages::transfer::State,
    pub system: pages::system::State,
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
        let mut g = Gallery { page, system: pages::system::State::demo(), ..Gallery::default() };
        g.toggles.insert("night-light", true);
        g.toggles.insert("qs-wifi", true);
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
        g.rows.click(2, ewe::selection::Modifiers::empty());
        g.rows.click(4, ewe::selection::Modifiers::SHIFT);
        g.cells.click(7, ewe::selection::Modifiers::empty());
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
            Message::Select(k, p) => {
                self.selection_mut(k).apply(p);
            }
            Message::Activate(k, i) => self.opened = Some((k, i)),
            // handled by the runtime side (`App::update`): tasks
            Message::ScrollTo(_) | Message::OpenWindow | Message::CloseWindow(_) | Message::Quit => {}
            Message::Cards(m) => self.cards.update(m),
            Message::Settings(m) => self.settings.update(m),
            // the task (copy, paste, sample files) runs from `App::update`
            Message::Transfer(m) => {
                let _ = pages::transfer::update(&mut self.transfer, m);
            }
            Message::System(m) => self.system.update(m),
        }
    }

    fn selection_mut(&mut self, key: &str) -> &mut Selection {
        if key == "cells" { &mut self.cells } else { &mut self.rows }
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

/// The gallery's shortcut map (the data page lists it).
pub fn shortcuts() -> Shortcuts<Message> {
    Shortcuts::new([
        Shortcut::new("Ctrl+N", Message::OpenWindow).label("Open a second window"),
        Shortcut::new("Ctrl+L", Message::ScrollTo(pages::data::JUMP_TO)).label("Jump to row 50 000"),
        Shortcut::new("Ctrl+Q", Message::Quit).label("Quit").global(),
    ])
}

impl App for Gallery {
    type Message = Message;
    const ID: &'static str = "ewe-gallery";
    const NAME: &'static str = "ewe Gallery";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    fn init(core: &Core) -> (Self, Task<Message>) {
        let page = core.args.value("--page").and_then(Page::from_slug).unwrap_or_default();
        let mut g = Gallery::demo(page);
        if LIVE.load(std::sync::atomic::Ordering::SeqCst) {
            g.system = pages::system::State::live();
        }
        (g, Task::none())
    }

    fn update(&mut self, core: &Core, message: Message) -> Task<Message> {
        match message {
            Message::ScrollTo(i) => ewe::widget::virtual_list::scroll_to(pages::data::LIST_ID, i),
            Message::OpenWindow => core.open_window(WindowSpec::new("second")),
            Message::CloseWindow(id) => core.close_window(id),
            Message::Quit => ewe::app::exit(),
            Message::Transfer(m) => pages::transfer::update(&mut self.transfer, m).map(Message::Transfer),
            m => {
                Gallery::update(self, m);
                Task::none()
            }
        }
    }

    fn view<'a>(&'a self, core: &'a Core) -> Element<'a, Message> {
        Gallery::view(self, core)
    }

    /// The second window (`WindowSpec::new("second")`): no rail, a header bar.
    fn view_window<'a>(&'a self, core: &'a Core, window: &'a Window) -> Element<'a, Message> {
        match window.kind.as_str() {
            "second" => pages::data::window_view(self, core, window),
            _ => self.view(core),
        }
    }

    fn window_title(&self, _core: &Core, window: &Window) -> String {
        format!("{} — {}", Self::NAME, window.kind)
    }

    /// Ctrl+N opens a second window, Ctrl+L jumps the data list, Ctrl+Q quits.
    fn shortcuts(&self) -> Shortcuts<Message> {
        shortcuts()
    }

    /// Ctrl+1 … Ctrl+9 jump to the pages, in rail order.
    fn subscription(&self) -> Subscription<Message> {
        Subscription::batch([
            nav_shortcuts(nav_order(pages::groups()), Message::Nav),
            self.toasts.subscription().map(Message::Toast),
            file_drop_events().map(Message::Drop),
            self.settings.subscription().map(Message::Settings),
            pages::transfer::subscription().map(Message::Transfer),
            // the system's watchers run only while their page is on screen
            if self.page == Page::System {
                self.system.subscription().map(Message::System)
            } else {
                Subscription::none()
            },
        ])
    }

    fn activate(&mut self, _core: &Core, args: ewe::app::Args) -> Task<Message> {
        if let Some(p) = args.value("--page").and_then(Page::from_slug) {
            self.page = p;
        }
        Task::none()
    }
}
