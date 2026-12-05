//! Files between apps (`ewe::transfer`): drop files here from any app and
//! see what arrived and where; drag the sample rows out to another app (or
//! onto a folder here); copy, cut and paste files through the clipboard.

use std::path::PathBuf;

use ewe::app::Core;
use ewe::iced::Point;
use ewe::prelude::*;
use ewe::theme::{Container, Text as TextClass};
use ewe::transfer::{self, DragOutcome, Event, FilesClip};
use ewe::widget::{
    FilesDropped, button, card, column, container, drag_area, drag_source, drop_target, list_row, page, row,
    section_header,
};

use crate::{Gallery, Message};

/// What the page shows.
#[derive(Debug, Default)]
pub struct State {
    /// The last drop that landed in the area.
    pub dropped: Option<FilesDropped<&'static str>>,
    /// The last system drag over the window: where it is.
    pub hover: Option<Point>,
    /// How the last drag out ended.
    pub out: Option<DragOutcome>,
    /// The clipboard: what Copy/Cut said, what Paste found.
    pub copied: Option<bool>,
    pub pasted: Option<Option<FilesClip>>,
    /// The sample files exist.
    pub samples: bool,
}

#[derive(Debug, Clone)]
pub enum Msg {
    Files(FilesDropped<&'static str>),
    Event(Event),
    Copy(bool),
    Copied(bool),
    Paste,
    Pasted(Option<FilesClip>),
    MakeSamples,
    Samples(bool),
}

const SAMPLES: [(&str, &str); 3] = [("report.pdf", "file-text"), ("notes.md", "file-text"), ("Dawn.jpg", "image")];
const FOLDERS: [(&str, &str, bool); 3] =
    [("Projects", "folder", true), ("Archive", "archive", true), ("Shared with me", "folder-lock", false)];

/// Where the sample files live: a folder of this user's temporary directory.
pub fn sample_dir() -> PathBuf {
    std::env::temp_dir().join("ewe-gallery")
}

fn sample_path(name: &str) -> PathBuf {
    sample_dir().join(name)
}

fn sample_paths() -> Vec<PathBuf> {
    SAMPLES.iter().map(|(n, _)| sample_path(n)).collect()
}

/// `EWE_GALLERY_TRACE=1`: one JSON line per transfer event on stderr, for
/// tests that drive the gallery in a headless compositor.
fn trace(what: &str, detail: impl std::fmt::Debug) {
    if std::env::var_os("EWE_GALLERY_TRACE").is_some() {
        eprintln!("{}", serde_json::json!({"transfer": what, "detail": format!("{detail:?}")}));
    }
}

pub fn update(state: &mut State, msg: Msg) -> Task<Msg> {
    trace("message", &msg);
    match msg {
        Msg::Files(d) => {
            state.dropped = Some(d);
            state.hover = None;
        }
        Msg::Event(Event::Drop(e)) => {
            use transfer::DropEvent::*;
            state.hover = match e {
                Enter { position, .. } | Motion { position, .. } => Some(position),
                Leave { .. } | Drop { .. } => None,
            };
        }
        Msg::Event(Event::DragStarted) => state.out = None,
        Msg::Event(Event::Drag(o)) => state.out = Some(o),
        Msg::Copy(cut) => return transfer::copy_files(sample_paths(), cut).map(Msg::Copied),
        Msg::Copied(ok) => state.copied = Some(ok),
        Msg::Paste => return transfer::paste_files().map(Msg::Pasted),
        Msg::Pasted(clip) => state.pasted = Some(clip),
        Msg::MakeSamples => {
            return ewe::desktop::blocking(|| {
                let dir = sample_dir();
                std::fs::create_dir_all(&dir).is_ok()
                    && SAMPLES.iter().all(|(n, _)| std::fs::write(dir.join(n), format!("sample {n}\n")).is_ok())
            })
            .map(Msg::Samples);
        }
        Msg::Samples(ok) => state.samples = ok,
    }
    Task::none()
}

pub fn subscription() -> Subscription<Msg> {
    transfer::events().map(Msg::Event)
}

fn cap<'a>(text: impl Into<String>) -> Element<'a, Message> {
    caption(text.into()).class(TextClass::Muted).into()
}

fn names(paths: &[PathBuf]) -> String {
    paths
        .iter()
        .map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())
        .collect::<Vec<_>>()
        .join(", ")
}

fn area<'a>(g: &'a Gallery, core: &'a Core) -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    let files = column(SAMPLES.iter().map(|(name, glyph)| {
        drag_source(list_row(*name).icon(glyph).on_press(Message::Press(name)), *name)
            .preview(*glyph, *name)
            .files([sample_path(name)])
            .into()
    }))
    .spacing(s.space_xxs);
    let folders = column(FOLDERS.iter().map(|(name, glyph, writable)| {
        let c = card().compact().icon(glyph).title(*name).description(if *writable {
            "Drop files to move them here"
        } else {
            "Read only"
        });
        drop_target(c, *name).accept(*writable).radius(t.shape.rounded).into()
    }))
    .spacing(s.space_s);
    let st = &g.transfer;
    let last = match &st.dropped {
        Some(d) => {
            let what = if d.paths.is_empty() {
                d.text.clone().map(|t| format!("text “{t}”")).unwrap_or_else(|| "nothing usable".into())
            } else {
                format!("{} file{} ({})", d.paths.len(), if d.paths.len() == 1 { "" } else { "s" }, names(&d.paths))
            };
            let where_ = match d.target {
                Some(k) => format!("on {k}"),
                None => "on empty space".to_string(),
            };
            format!(
                "Dropped {what} {where_} at {}, {} — {}",
                d.position.x as i32,
                d.position.y as i32,
                if d.copy { "copy" } else { "move" }
            )
        }
        None => match st.hover {
            Some(p) => format!("A drag is over the window at {}, {}", p.x as i32, p.y as i32),
            None => "Drag files here from any app, or drag a row out to another app. Hold Ctrl to copy.".into(),
        },
    };
    drag_area(
        column![
            row![
                container(files).padding(s.space_xs).width(280).class(Container::List),
                container(folders).width(280),
            ]
            .spacing(s.space_lg)
            .align_y(Alignment::Start),
            cap(last),
        ]
        .spacing(s.space_s),
    )
    .window(core.window)
    .on_drop_files(|d| Message::Transfer(Msg::Files(d)))
    .on_drop(|d| {
        trace("in-app drop", &d);
        let verb = if d.copy { "Copied" } else { "Moved" };
        Message::Pick("transfer-in-app", format!("{verb} {} to {} (in-app drag)", d.source, d.target))
    })
    .into()
}

fn clipboard<'a>(g: &'a Gallery) -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    let st = &g.transfer;
    let buttons = row![
        button("Copy sample files").on_press(Message::Transfer(Msg::Copy(false))),
        button("Cut sample files").on_press(Message::Transfer(Msg::Copy(true))),
        button("Paste").primary().on_press(Message::Transfer(Msg::Paste)),
        button(if st.samples { "Sample files ready" } else { "Create sample files" })
            .ghost()
            .on_press(Message::Transfer(Msg::MakeSamples)),
    ]
    .spacing(s.space_s);
    let copied = match st.copied {
        Some(true) => "The clipboard holds the sample files.".to_string(),
        Some(false) => "The clipboard did not take them (no recent click or key on this window?).".to_string(),
        None => format!("The sample files are in {}.", sample_dir().display()),
    };
    let pasted = match &st.pasted {
        Some(Some(c)) => format!(
            "Pasted {} file{} ({}) — {}",
            c.paths.len(),
            if c.paths.len() == 1 { "" } else { "s" },
            names(&c.paths),
            if c.cut { "cut: move them" } else { "copy" }
        ),
        Some(None) => "The clipboard holds no files.".to_string(),
        None => "Press Paste to read the files on the clipboard.".to_string(),
    };
    column![buttons, cap(copied), cap(pasted)].spacing(s.space_s).into()
}

pub fn view<'a>(g: &'a Gallery, core: &'a Core) -> Element<'a, Message> {
    let out = match g.transfer.out {
        Some(DragOutcome::Finished(a)) => format!(
            "The last drag out finished as a {}.",
            match a {
                transfer::Action::Copy => "copy",
                transfer::Action::Move => "move",
            }
        ),
        Some(DragOutcome::Cancelled) => "The last drag out was cancelled.".to_string(),
        Some(DragOutcome::Unavailable) => "A drag out could not start (no Wayland, or no button held).".to_string(),
        None => {
            "Dragging a row starts a system drag with the chip as its icon: drop it in another app or on a folder here."
                .to_string()
        }
    };
    let in_app = g.pick("transfer-in-app").cloned();
    let mut p = page()
        .title("Transfer")
        .description("Files between apps: drops in, drags out, and the files clipboard")
        .push(section_header("Drop in, drag out").overline())
        .push(area(g, core))
        .push(cap(out));
    if let Some(line) = in_app {
        p = p.push(cap(line));
    }
    p.push(section_header("Files clipboard").overline()).push(clipboard(g)).max_width(960.0).into()
}
