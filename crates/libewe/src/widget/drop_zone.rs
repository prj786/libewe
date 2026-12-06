//! File drop zone and file rows (`FileDropZone` card).
//!
//! ```ignore
//! use ewe::widget::{file_drop_zone, file_row, FileDrop, FileDropEvent, file_drop_events};
//! // state
//! drop: FileDrop,
//! // subscription: the window's drag-and-drop
//! file_drop_events().map(Msg::Drop)
//! // update
//! Msg::Drop(e) => if let Some(path) = self.drop.update(e) { self.import(path) },
//! // view
//! file_drop_zone("Drop a scheme file")
//!     .hint("Base16, Base24, Catppuccin or Gogh · up to 1 MB")
//!     .dragging_title("Release to import")
//!     .state(self.drop.state())
//!     .on_choose(Msg::ChooseFile)
//! ```
//!
//! The zone is at least 144px tall with 16px padding, `surface-sunken`, a 1px
//! dashed `border-strong` and `rounded` corners: a 24px `text-muted` icon, a
//! 13px weight-500 title, a `caption` hint and a small secondary "Choose file"
//! (the keyboard path). Hover: the border turns `text-muted`. Dragging over:
//! a solid `focus-ring` border on `accent-subtle`, the title says what will
//! happen. Error: a `danger` border on `danger-subtle`, title and icon in
//! `danger`.
//!
//! Drops arrive for the whole window, so a zone shows the window's drag
//! state; one zone per view is the pattern. On Wayland the events come from
//! [`crate::transfer`] (winit has no drag and drop there): the names of the
//! files are known only at the drop, so while dragging the zone shows its
//! dragging title without a hint. On X11 winit's own events are used, which
//! name the files while they hover. A zone takes everything, as a copy; an
//! app that must refuse some drops uses a [`crate::widget::drag_area`] with
//! `on_drop_files` and `drop_target`s instead.

use std::path::PathBuf;

use iced::widget::canvas::{self, Action, Frame, Geometry, LineCap, LineDash, LineJoin, Path, Stroke};
use iced::widget::{column, container, progress_bar, row, space, stack, text};
use iced::{Alignment, Length, Padding, Pixels, Point, Rectangle, Size, Subscription, border, mouse, window};

use crate::icon::icon;
use crate::theme::{self, Container, Progress, Text as TextClass, Theme, Tone};
use crate::transfer::DropEvent;
use crate::widget::button::{ControlSize, button, icon_button};
use crate::widget::ellipsis::ellipsis;
use crate::{Element, Renderer, font};

// ---------------------------------------------------------------------------
// The window's drag and drop
// ---------------------------------------------------------------------------

/// The window's file drag and drop, as [`file_drop_events`] reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileDropEvent {
    /// Files are dragged over the window; which ones is known at the drop
    /// (Wayland).
    Entered,
    /// A file is dragged over the window (one event per file; X11).
    Hovered(PathBuf),
    /// A file was dropped (one event per file).
    Dropped(PathBuf),
    /// The drag left the window.
    Left,
}

/// The window's file drag-and-drop events: winit's on X11, the transfer
/// worker's on Wayland (where a drop is accepted anywhere in the window, as a
/// copy, unless a [`crate::widget::drag_area`] in the window answers per
/// target).
pub fn file_drop_events() -> Subscription<FileDropEvent> {
    let winit = iced::event::listen_with(|event, _status, _window| match event {
        iced::Event::Window(window::Event::FileHovered(p)) => Some(FileDropEvent::Hovered(p)),
        iced::Event::Window(window::Event::FileDropped(p)) => Some(FileDropEvent::Dropped(p)),
        iced::Event::Window(window::Event::FilesHoveredLeft) => Some(FileDropEvent::Left),
        _ => None,
    });
    Subscription::batch([winit, Subscription::run(wayland_drops)])
}

/// Wayland drops as file drop events: one `Dropped` per file.
fn wayland_drops() -> impl iced::futures::Stream<Item = FileDropEvent> {
    use iced::futures::StreamExt;
    crate::transfer::drop_stream().flat_map(|e| {
        iced::futures::stream::iter(match e {
            // the worker accepts everything as a copy until someone answers
            // otherwise (a drag_area in the same window answers per target)
            DropEvent::Enter { .. } | DropEvent::Motion { .. } => vec![FileDropEvent::Entered],
            DropEvent::Leave { .. } => vec![FileDropEvent::Left],
            DropEvent::Drop { payload, .. } => {
                let mut v: Vec<FileDropEvent> = payload.paths.into_iter().map(FileDropEvent::Dropped).collect();
                if v.is_empty() {
                    v.push(FileDropEvent::Left);
                }
                v
            }
        })
    })
}

/// What a drop zone shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DropState {
    #[default]
    Idle,
    /// Files are dragged over the window.
    Dragging,
    /// The last file could not be used.
    Error,
}

/// The drag state of a window, from [`FileDropEvent`]s.
#[derive(Debug, Clone, Default)]
pub struct FileDrop {
    hovering: Vec<PathBuf>,
    /// Files are over the window, names unknown (Wayland).
    entered: bool,
}

impl FileDrop {
    /// Follow an event; a dropped file comes back to be used.
    pub fn update(&mut self, event: FileDropEvent) -> Option<PathBuf> {
        match event {
            FileDropEvent::Entered => {
                self.entered = true;
                None
            }
            FileDropEvent::Hovered(p) => {
                if !self.hovering.contains(&p) {
                    self.hovering.push(p);
                }
                None
            }
            FileDropEvent::Left => {
                self.hovering.clear();
                self.entered = false;
                None
            }
            FileDropEvent::Dropped(p) => {
                self.hovering.clear();
                self.entered = false;
                Some(p)
            }
        }
    }
    /// Files are being dragged over the window.
    pub fn is_dragging(&self) -> bool {
        self.entered || !self.hovering.is_empty()
    }
    /// The files being dragged (their names make the hint: "kanagawa.yaml").
    pub fn hovering(&self) -> &[PathBuf] {
        &self.hovering
    }
    /// `Dragging` while files are over the window, else `Idle`.
    pub fn state(&self) -> DropState {
        if self.is_dragging() { DropState::Dragging } else { DropState::Idle }
    }
}

// ---------------------------------------------------------------------------
// The zone
// ---------------------------------------------------------------------------

/// A file drop zone. Build with [`file_drop_zone`].
pub struct FileDropZone<'a, Message> {
    state: DropState,
    icon: &'a str,
    title: String,
    hint: Option<String>,
    dragging_title: Option<String>,
    dragging_hint: Option<String>,
    on_choose: Option<Message>,
    choose_label: Option<String>,
    width: Length,
}

/// A drop zone titled with what to drop ("Drop a scheme file").
pub fn file_drop_zone<'a, Message>(title: impl Into<String>) -> FileDropZone<'a, Message> {
    FileDropZone {
        state: DropState::Idle,
        icon: "upload",
        title: title.into(),
        hint: None,
        dragging_title: None,
        dragging_hint: None,
        on_choose: None,
        choose_label: None,
        width: Length::Fill,
    }
}

impl<'a, Message: Clone + 'a> FileDropZone<'a, Message> {
    pub fn state(mut self, state: DropState) -> Self {
        self.state = state;
        self
    }
    /// The Lucide icon (default `upload`).
    pub fn icon(mut self, name: &'a str) -> Self {
        self.icon = name;
        self
    }
    /// The accepted types and size, or — in the error state — what to try.
    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }
    /// The title while dragging: what will happen ("Release to import").
    pub fn dragging_title(mut self, title: impl Into<String>) -> Self {
        self.dragging_title = Some(title.into());
        self
    }
    /// The hint while dragging (the file's name).
    pub fn dragging_hint(mut self, hint: impl Into<String>) -> Self {
        self.dragging_hint = Some(hint.into());
        self
    }
    /// The "Choose file" button (the keyboard path), shown when idle;
    /// pressing it sends this.
    pub fn on_choose(mut self, message: Message) -> Self {
        self.on_choose = Some(message);
        self
    }
    /// The choose button's label ("Choose image"; default "Choose file").
    pub fn choose_label(mut self, label: impl Into<String>) -> Self {
        self.choose_label = Some(label.into());
        self
    }
    pub fn width(mut self, w: impl Into<Length>) -> Self {
        self.width = w.into();
        self
    }
}

impl<'a, Message: Clone + 'a> From<FileDropZone<'a, Message>> for Element<'a, Message> {
    fn from(z: FileDropZone<'a, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let dragging = z.state == DropState::Dragging;
        let error = z.state == DropState::Error;
        let (title, hint) = if dragging {
            (z.dragging_title.unwrap_or(z.title), z.dragging_hint.or(z.hint))
        } else {
            (z.title, z.hint)
        };
        let tint = match z.state {
            DropState::Idle => TextClass::Muted,
            DropState::Dragging => TextClass::Accent,
            DropState::Error => TextClass::Tone(Tone::Danger),
        };
        let mut col = column![
            container(icon(z.icon).px(s.icon_xl).class(tint)).padding(Padding { bottom: s.space_xs, ..Padding::ZERO }),
            text(title)
                .size(s.font_md)
                .line_height(Pixels(s.line_md))
                .font(font::sans(iced::font::Weight::Medium))
                .align_x(Alignment::Center)
                .class(if error { TextClass::Tone(Tone::Danger) } else { TextClass::Primary }),
        ]
        .spacing(s.space_xs)
        .align_x(Alignment::Center)
        .width(Length::Fill);
        if let Some(h) = hint {
            col = col.push(
                text(h)
                    .size(s.font_xs)
                    .line_height(Pixels(s.line_xs))
                    .font(font::SANS)
                    .align_x(Alignment::Center)
                    .class(TextClass::Muted),
            );
        }
        if let (Some(m), DropState::Idle) = (z.on_choose, z.state) {
            let label = z.choose_label.unwrap_or_else(|| crate::tr!("libewe-choose-file"));
            col = col.push(button(label).size(ControlSize::Sm).on_press(m));
        }
        let pad = s.space_md;
        // at least 3 × control-2xl tall: a strut beside the content
        let content = container(row![space().height(3.0 * s.control_2xl - 2.0 * pad), col].align_y(Alignment::Center))
            .padding(pad)
            .width(z.width);
        let frame = canvas::Canvas::new(ZoneFrame { state: z.state }).width(Length::Fill).height(Length::Fill);
        stack![content].push_under(frame).into()
    }
}

/// The zone's fill and (dashed) border, which a container cannot draw.
struct ZoneFrame {
    state: DropState,
}

impl<Message> canvas::Program<Message, Theme, Renderer> for ZoneFrame {
    type State = bool;

    fn update(
        &self,
        hovered: &mut bool,
        _event: &iced::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<Action<Message>> {
        let over = cursor.is_over(bounds);
        (over != *hovered).then(|| {
            *hovered = over;
            Action::request_redraw()
        })
    }

    fn draw(
        &self,
        hovered: &bool,
        renderer: &Renderer,
        theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry<Renderer>> {
        let t = theme.tokens();
        let c = &t.color;
        let w = t.shape.border_1;
        let mut frame = Frame::new(renderer, bounds.size());
        // the stroke is centred on the path: inset by half its width
        let path = Path::rounded_rectangle(
            Point::new(w / 2.0, w / 2.0),
            Size::new(bounds.width - w, bounds.height - w),
            border::radius(t.shape.rounded - w / 2.0),
        );
        let (fill, line, dashed) = match self.state {
            DropState::Idle => (c.surface_sunken, if *hovered { c.text_muted } else { c.border_strong }, true),
            DropState::Dragging => (c.accent_subtle, c.focus_ring, false),
            DropState::Error => (c.danger_subtle, c.danger, true),
        };
        frame.fill(&path, theme::color(fill));
        let dash = [t.size.space_xs, t.size.space_xs];
        frame.stroke(
            &path,
            Stroke {
                style: canvas::Style::Solid(theme::color(line)),
                width: w,
                line_cap: LineCap::Butt,
                line_join: LineJoin::Miter,
                line_dash: LineDash { segments: if dashed { &dash } else { &[] }, offset: 0 },
            },
        );
        vec![frame.into_geometry()]
    }
}

// ---------------------------------------------------------------------------
// File rows
// ---------------------------------------------------------------------------

/// One file under a drop zone. Build with [`file_row`].
pub struct FileRow<'a, Message> {
    name: String,
    icon: &'a str,
    meta: Option<String>,
    progress: Option<f32>,
    on_remove: Option<Message>,
    remove_icon: &'a str,
}

/// A file row: an icon, the name, a progress bar while importing or a meta
/// line once done ("Imported · 4 KB"), and a remove button.
pub fn file_row<'a, Message>(name: impl Into<String>) -> FileRow<'a, Message> {
    FileRow { name: name.into(), icon: "file", meta: None, progress: None, on_remove: None, remove_icon: "x" }
}

impl<'a, Message: Clone + 'a> FileRow<'a, Message> {
    pub fn icon(mut self, name: &'a str) -> Self {
        self.icon = name;
        self
    }
    /// The line under the name once done ("Imported · 4 KB").
    pub fn meta(mut self, meta: impl Into<String>) -> Self {
        self.meta = Some(meta.into());
        self
    }
    /// Importing: a progress bar at this fraction instead of the meta line.
    pub fn progress(mut self, fraction: f32) -> Self {
        self.progress = Some(fraction.clamp(0.0, 1.0));
        self
    }
    /// The remove button's message (`x` while importing cancels; use
    /// [`FileRow::remove_icon`] `trash-2` once done).
    pub fn on_remove(mut self, message: Message) -> Self {
        self.on_remove = Some(message);
        self
    }
    pub fn remove_icon(mut self, name: &'a str) -> Self {
        self.remove_icon = name;
        self
    }
}

impl<'a, Message: Clone + 'a> From<FileRow<'a, Message>> for Element<'a, Message> {
    fn from(f: FileRow<'a, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let mut body = column![
            ellipsis(f.name)
                .size(s.font_md)
                .line_height(Pixels(s.line_md))
                .font(font::SANS)
                .width(Length::Fill)
                .class(TextClass::Primary)
        ]
        .spacing(s.space_xxs)
        .width(Length::Fill);
        if let Some(p) = f.progress {
            body = body.push(progress_bar(0.0..=1.0, p).girth(s.space_xs).class(Progress::Accent));
        } else if let Some(m) = f.meta {
            body = body
                .push(text(m).size(s.font_xs).line_height(Pixels(s.line_xs)).font(font::SANS).class(TextClass::Muted));
        }
        let label = if f.remove_icon == "x" { crate::tr!("libewe-cancel") } else { crate::tr!("libewe-remove") };
        let r = row![
            icon(f.icon).px(s.icon_md).class(TextClass::Secondary),
            body,
            icon_button(f.remove_icon, label).size(ControlSize::Sm).on_press_maybe(f.on_remove),
        ]
        .spacing(s.space_s)
        .align_y(Alignment::Center);
        container(r)
            .padding(Padding { top: s.space_xs, right: s.space_xs, bottom: s.space_xs, left: s.space_s })
            .width(Length::Fill)
            .class(Container::custom(|theme: &Theme| {
                let tk = theme.tokens();
                container::Style {
                    background: Some(theme::bg(tk.color.surface_raised)),
                    border: theme::outline(tk.color.border_subtle, tk.shape.border_1, tk.shape.primary),
                    ..container::Style::default()
                }
            }))
            .into()
    }
}
