//! File dialogs as `Task`s. **libewe apps never draw a file dialog**: these go
//! through the XDG FileChooser portal, which on ewe is `ewe-portal` and the
//! shell's own picker on an overlay layer, above every window (decision 73,
//! RFC-011); the GTK dialog is only the portal's fallback.
//!
//! ```ignore
//! use ewe::dialog::{self, FileFilter, OpenRequest};
//! // in update():
//! Message::Import => dialog::open_file(
//!     OpenRequest::default().multiple(true).filter(FileFilter::new("Pictures").mime("image/*")),
//! ).map(Message::Imported),
//! Message::Imported(Some(paths)) => { … }
//! Message::Imported(None) => Task::none(), // cancelled (or no portal)
//! ```
//!
//! A request without a title gets libewe's ("Open file", "Save file" … in the
//! person's language). [`pick`] and [`pick_save`] return the whole answer
//! (filter, choices) and the error, for apps that want to show it.

use std::path::PathBuf;

use iced::Task;

pub use ewe_desktop::portal::{Choice, FileFilter, FilterRule, OpenRequest, Picked, PortalError, SaveRequest};

use crate::i18n::tr;

fn titled(mut req: OpenRequest) -> OpenRequest {
    if req.title.is_empty() {
        req.title = tr(if req.directory {
            "libewe-open-folder"
        } else if req.multiple {
            "libewe-open-files"
        } else {
            "libewe-open-file"
        });
    }
    req
}

fn titled_save(mut req: SaveRequest) -> SaveRequest {
    if req.title.is_empty() {
        req.title = tr("libewe-save-file");
    }
    req
}

fn paths_or_none(answer: Result<Option<Picked>, PortalError>) -> Option<Vec<PathBuf>> {
    match answer {
        Ok(Some(p)) if !p.paths.is_empty() => Some(p.paths),
        Ok(_) => None,
        Err(e) => {
            eprintln!("libewe: {e}");
            None
        }
    }
}

/// Ask for files (or folders, with `.directory(true)`) to open. `None` when
/// the person cancelled or no portal answered.
pub fn open_file(req: OpenRequest) -> Task<Option<Vec<PathBuf>>> {
    let req = titled(req);
    Task::future(async move { paths_or_none(ewe_desktop::portal::open_file(req).await) })
}

/// Ask for one folder.
pub fn open_folder(req: OpenRequest) -> Task<Option<PathBuf>> {
    let req = titled(req.directory(true).multiple(false));
    Task::future(
        async move { paths_or_none(ewe_desktop::portal::open_file(req).await).and_then(|p| p.into_iter().next()) },
    )
}

/// Ask where to save. `None` when cancelled.
pub fn save_file(req: SaveRequest) -> Task<Option<PathBuf>> {
    let req = titled_save(req);
    Task::future(
        async move { paths_or_none(ewe_desktop::portal::save_file(req).await).and_then(|p| p.into_iter().next()) },
    )
}

/// [`open_file`] with the whole answer and the error.
pub fn pick(req: OpenRequest) -> Task<Result<Option<Picked>, PortalError>> {
    let req = titled(req);
    Task::future(ewe_desktop::portal::open_file(req))
}

/// [`save_file`] with the whole answer and the error.
pub fn pick_save(req: SaveRequest) -> Task<Result<Option<Picked>, PortalError>> {
    let req = titled_save(req);
    Task::future(ewe_desktop::portal::save_file(req))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_get_a_title() {
        crate::i18n::init();
        assert!(!titled(OpenRequest::default()).title.is_empty());
        assert_eq!(titled(OpenRequest::new("Import pictures")).title, "Import pictures");
        let folder = titled(OpenRequest::default().directory(true));
        assert_ne!(folder.title, titled(OpenRequest::default()).title);
        assert!(!titled_save(SaveRequest::default()).title.is_empty());
    }

    #[test]
    fn answers_become_paths() {
        let picked = Picked { paths: vec!["/a".into()], ..Default::default() };
        assert_eq!(paths_or_none(Ok(Some(picked))), Some(vec![PathBuf::from("/a")]));
        assert_eq!(paths_or_none(Ok(Some(Picked::default()))), None, "only non-local URIs");
        assert_eq!(paths_or_none(Ok(None)), None);
        assert_eq!(paths_or_none(Err(PortalError::Unavailable("no bus".into()))), None);
    }
}
