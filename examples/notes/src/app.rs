//! ewe Notes: the rail (All notes, Pinned, Settings), a list with a search
//! field beside an editor, a confirmation before deleting, a toast with Undo.
//!
//! Patterns worth copying:
//! - Saving runs in a `Task`, one at a time: a change while a save is in
//!   flight marks the notebook dirty and saves again when it lands, so an
//!   older write never finishes after a newer one.
//! - Window-level layers wrap the shell: `toaster` for toasts, `modal` for
//!   the dialog.
//! - Every size is a token; every word is a `tr!` id.

use std::sync::Arc;

use ewe::app::{App, Core};
use ewe::desktop::{AppState, Conf, ConfError};
use ewe::iced::widget::text_editor;
use ewe::prelude::*;
use ewe::tr;
use ewe::widget::{
    Dialog, NavGroup, NavItem, Segment, ToastEvent, Toasts, alert_dialog, app_shell, button, column, container,
    empty_state, icon_button, list, list_row, modal, nav_order, nav_shortcuts, page, row, scrollable, search_field,
    section_header, segmented, side_nav, switch, text_field, textarea, toast, toaster, vertical_divider,
};

use crate::store::{Note, Notebook, Prefs, Sort, ViewState};

/// The id of the title field (tests click it).
pub const TITLE_FIELD: &str = "title";

/// The rail's sections.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Section {
    /// Every note.
    #[default]
    All,
    /// Pinned notes only.
    Pinned,
    /// The app's settings.
    Settings,
}

/// Everything that can happen.
#[derive(Debug, Clone)]
pub enum Message {
    /// A rail section (or Ctrl+1 … Ctrl+3).
    Go(Section),
    /// The search field, as typed.
    Search(String),
    /// The search field's clear button (or its first Esc).
    ClearSearch,
    /// A note in the list.
    Open(u64),
    /// The new-note button.
    New,
    /// The title field, as typed.
    Title(String),
    /// An edit in the text.
    Edit(text_editor::Action),
    /// Pin or unpin the open note.
    TogglePin,
    /// The delete button: ask first.
    AskDelete,
    /// The dialog's Cancel (or Esc).
    CancelDelete,
    /// The dialog's Delete.
    Delete,
    /// The toast's Undo: put the note back.
    Undo(Note),
    /// Settings → Sort by (app state).
    Sort(Sort),
    /// Settings → Show previews (`ewe.conf`).
    Previews(bool),
    /// What `ewe-conf` answered.
    PreviewsSaved(Result<(), ConfError>),
    /// `ewe.conf` changed.
    ConfChanged(Arc<Conf>),
    /// A save of the notebook landed.
    Saved(Result<(), String>),
    /// A toast timed out or was closed.
    Toast(ToastEvent),
}

/// ewe Notes.
pub struct Notes {
    nav: Vec<NavGroup<Section>>,
    section: Section,
    book: Notebook,
    view: ViewState,
    prefs: Prefs,
    query: String,
    /// The open note's text (the editor owns its content).
    editor: text_editor::Content,
    confirm_delete: bool,
    saving: bool,
    dirty: bool,
    toasts: Toasts<Message>,
}

impl Notes {
    /// The app with this notebook and these saved values: what `init` builds
    /// after reading them, and what tests and screenshots build directly.
    pub fn new(book: Notebook, prefs: Prefs, view: ViewState) -> Self {
        let nav = vec![
            NavGroup::new(vec![
                NavItem::new(Section::All, tr!("notes-all"), "notebook-text"),
                NavItem::new(Section::Pinned, tr!("notes-pinned"), "pin"),
            ]),
            NavGroup::new(vec![NavItem::new(Section::Settings, tr!("notes-settings"), "settings")]),
        ];
        let editor = text_editor::Content::with_text(view.open.and_then(|id| book.get(id)).map_or("", |n| &n.body));
        Notes {
            nav,
            section: Section::All,
            book,
            view,
            prefs,
            query: String::new(),
            editor,
            confirm_delete: false,
            saving: false,
            dirty: false,
            toasts: Toasts::new(),
        }
    }

    /// The same, showing `section` (screenshots, tests).
    pub fn with_section(mut self, section: Section) -> Self {
        self.section = section;
        self
    }

    /// The same, with this search typed.
    pub fn with_query(mut self, query: &str) -> Self {
        self.query = query.into();
        self
    }

    /// The same, asking whether to delete the open note.
    pub fn asking_to_delete(mut self) -> Self {
        self.confirm_delete = self.open_note().is_some();
        self
    }

    /// The notebook.
    pub fn book(&self) -> &Notebook {
        &self.book
    }

    fn open_note(&self) -> Option<&Note> {
        self.view.open.and_then(|id| self.book.get(id))
    }

    fn open(&mut self, id: Option<u64>) {
        self.view.open = id;
        self.editor = text_editor::Content::with_text(self.open_note().map_or("", |n| &n.body));
    }

    /// Save the notebook, one write at a time.
    fn save(&mut self) -> Task<Message> {
        if self.saving {
            self.dirty = true;
            return Task::none();
        }
        self.saving = true;
        let book = self.book.clone();
        ewe::desktop::blocking(move || book.save_to(&Notebook::path()).map_err(|e| e.to_string())).map(Message::Saved)
    }

    /// Remember the open note and the order on this computer.
    fn save_view(&self) -> Task<Message> {
        let view = self.view;
        ewe::desktop::blocking(move || view.save_to(&ewe::desktop::app_state())).discard()
    }

    fn list_pane(&self) -> Element<'_, Message> {
        let t = ewe::theme::tokens();
        let s = &t.size;
        let found = self.book.find(&self.query, self.view.sort, self.section == Section::Pinned);
        let search = row![
            search_field(tr!("notes-search"), &self.query)
                .on_input(Message::Search)
                .on_clear(Message::ClearSearch)
                .width(Length::Fill),
            icon_button("plus", tr!("notes-new")).on_press(Message::New),
        ]
        .spacing(s.space_xs)
        .align_y(Alignment::Center);
        let body: Element<'_, Message> = if found.is_empty() {
            let (icon, title) = if self.query.trim().is_empty() {
                ("notebook", tr!("notes-empty"))
            } else {
                ("search", tr!("notes-nothing-found"))
            };
            empty_state(icon, title).compact().into()
        } else {
            let rows = found.into_iter().map(|n| {
                let mut row = list_row(title_of(n))
                    .icon(if n.pinned { "pin" } else { "sticky-note" })
                    .selected(self.view.open == Some(n.id))
                    .on_press(Message::Open(n.id));
                if self.prefs.previews {
                    row = row.description(n.body.lines().next().unwrap_or_default().to_string());
                }
                row.into()
            });
            scrollable(list(rows)).height(Length::Fill).into()
        };
        column![search, body].spacing(s.space_s).padding(s.space_md).width(Length::Fill).max_width(s.panel_md).into()
    }

    fn editor_pane(&self) -> Element<'_, Message> {
        let t = ewe::theme::tokens();
        let s = &t.size;
        let Some(note) = self.open_note() else {
            return container(
                empty_state("sticky-note", tr!("notes-none-open"))
                    .description(tr!("notes-none-open-hint"))
                    .action(button(tr!("notes-new")).primary().icon("plus").on_press(Message::New)),
            )
            .center(Length::Fill)
            .into();
        };
        let (pin_icon, pin_label) =
            if note.pinned { ("pin-off", tr!("notes-unpin")) } else { ("pin", tr!("notes-pin")) };
        let head = row![
            text_field(tr!("notes-untitled"), &note.title).id(TITLE_FIELD).on_input(Message::Title).width(Length::Fill),
            icon_button(pin_icon, pin_label).on_press(Message::TogglePin),
            icon_button("trash-2", tr!("notes-delete")).on_press(Message::AskDelete),
        ]
        .spacing(s.space_xs)
        .align_y(Alignment::Center);
        let text = textarea(&self.editor).placeholder(tr!("notes-write")).on_action(Message::Edit).min_rows(12);
        column![head, text].spacing(s.space_s).padding(s.space_md).width(Length::Fill).into()
    }

    fn settings(&self) -> Element<'_, Message> {
        let sorts =
            [Segment::new(Sort::Recent, tr!("notes-sort-recent")), Segment::new(Sort::Title, tr!("notes-sort-title"))];
        page()
            .title(tr!("notes-settings"))
            .description(tr!("notes-settings-description"))
            .push(section_header(tr!("notes-everywhere")).description(tr!("notes-everywhere-help")))
            .push(list([list_row(tr!("notes-previews"))
                .description(tr!("notes-previews-help"))
                .tile("text-quote")
                .trailing(switch(self.prefs.previews).on_toggle(Message::Previews))
                .into()]))
            .push(section_header(tr!("notes-this-computer")).description(tr!("notes-this-computer-help")))
            .push(list([list_row(tr!("notes-sort"))
                .tile("arrow-down-wide-narrow")
                .trailing(segmented(sorts, self.view.sort).on_change(Message::Sort))
                .into()]))
            .into()
    }

    fn dialog(&self) -> Option<Dialog<'_, Message>> {
        let note = self.open_note().filter(|_| self.confirm_delete)?;
        Some(
            alert_dialog(tr!("notes-delete-title"))
                .description(tr!("notes-delete-body", title = title_of(note)))
                .danger()
                .primary_action(tr!("notes-delete"), Message::Delete)
                .secondary_action(tr!("libewe-cancel"), Message::CancelDelete)
                .on_close(Message::CancelDelete),
        )
    }
}

fn title_of(note: &Note) -> String {
    if note.title.trim().is_empty() { tr!("notes-untitled") } else { note.title.clone() }
}

impl App for Notes {
    type Message = Message;
    const ID: &'static str = "ewe-notes";
    const NAME: &'static str = "ewe Notes";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    fn init(_core: &Core) -> (Self, Task<Message>) {
        let path = Notebook::path();
        let book = if path.exists() { Notebook::load_from(&path) } else { Notebook::demo() };
        let state: AppState = ewe::desktop::app_state();
        (Notes::new(book, Prefs::from_conf(&ewe::desktop::conf()), ViewState::load_from(&state)), Task::none())
    }

    fn update(&mut self, _core: &Core, message: Message) -> Task<Message> {
        match message {
            Message::Go(section) => {
                self.section = section;
                Task::none()
            }
            Message::Search(q) => {
                self.query = q;
                Task::none()
            }
            Message::ClearSearch => {
                self.query.clear();
                Task::none()
            }
            Message::Open(id) => {
                self.open(Some(id));
                self.save_view()
            }
            Message::New => {
                let id = self.book.add("", "");
                self.section = Section::All;
                self.query.clear();
                self.open(Some(id));
                Task::batch([self.save(), self.save_view()])
            }
            Message::Title(title) => match self.view.open {
                Some(id) => {
                    self.book.edit(id, |n| n.title = title);
                    self.save()
                }
                None => Task::none(),
            },
            Message::Edit(action) => {
                let edits = action.is_edit();
                self.editor.perform(action);
                match self.view.open.filter(|_| edits) {
                    Some(id) => {
                        let body = self.editor.text();
                        self.book.edit(id, |n| n.body = body);
                        self.save()
                    }
                    None => Task::none(),
                }
            }
            Message::TogglePin => match self.view.open {
                Some(id) => {
                    self.book.toggle_pin(id);
                    self.save()
                }
                None => Task::none(),
            },
            Message::AskDelete => {
                self.confirm_delete = self.view.open.is_some();
                Task::none()
            }
            Message::CancelDelete => {
                self.confirm_delete = false;
                Task::none()
            }
            Message::Delete => {
                self.confirm_delete = false;
                let Some(note) = self.view.open.and_then(|id| self.book.remove(id)) else { return Task::none() };
                self.open(None);
                let title = title_of(&note);
                self.toasts
                    .push(toast(tr!("notes-deleted", title = title)).action(tr!("notes-undo"), Message::Undo(note)));
                Task::batch([self.save(), self.save_view()])
            }
            Message::Undo(note) => {
                let id = note.id;
                self.book.restore(note);
                self.open(Some(id));
                Task::batch([self.save(), self.save_view()])
            }
            Message::Sort(sort) => {
                self.view.sort = sort;
                self.save_view()
            }
            Message::Previews(on) => {
                self.prefs.previews = on;
                Prefs::save_previews(on).map(Message::PreviewsSaved)
            }
            Message::PreviewsSaved(result) => {
                if let Err(e) = result {
                    self.toasts.push(toast(tr!("notes-not-saved", reason = e.to_string())).danger());
                }
                Task::none()
            }
            Message::ConfChanged(conf) => {
                self.prefs = Prefs::from_conf(&conf);
                Task::none()
            }
            Message::Saved(result) => {
                self.saving = false;
                if let Err(e) = result {
                    self.toasts.push(toast(tr!("notes-not-saved", reason = e)).danger());
                }
                if std::mem::take(&mut self.dirty) { self.save() } else { Task::none() }
            }
            Message::Toast(event) => match self.toasts.update(event) {
                Some(m) => Task::done(m),
                None => Task::none(),
            },
        }
    }

    fn view<'a>(&'a self, core: &'a Core) -> Element<'a, Message> {
        let nav = side_nav(&self.nav, self.section)
            .on_select(Message::Go)
            .brand(Self::NAME)
            .version(Self::VERSION)
            .compact(core.compact());
        let content: Element<'a, Message> = match self.section {
            Section::Settings => self.settings(),
            Section::All | Section::Pinned => {
                row![self.list_pane(), vertical_divider().full(), self.editor_pane()].into()
            }
        };
        let shell = toaster(app_shell(nav, content), &self.toasts, Message::Toast);
        modal(shell, self.dialog())
    }

    fn subscription(&self) -> Subscription<Message> {
        Subscription::batch([
            nav_shortcuts(nav_order(&self.nav), Message::Go),
            ewe::desktop::conf_changes().map(Message::ConfChanged),
            self.toasts.subscription().map(Message::Toast),
        ])
    }
}
