//! The desktop around an ewe app, as `Task`s and `Subscription`s: `ewe.conf`,
//! app state, XDG folders, desktop entries, icons, default apps, open, recent
//! files. The work is `ewe_desktop`'s (no UI toolkit; daemons and CLIs use it
//! directly); this module keeps it off the UI thread.
//!
//! **ewe.conf or app state?** `ewe.conf` holds what the person chose and wants
//! on every computer (it syncs, it restores a machine); it is written only
//! through `ewe-conf` ([`set_conf`]) and never holds a secret. Window size, last
//! page, sort order — this computer, this window — go in [`app_state`].
//!
//! ```ignore
//! // follow the file:
//! fn subscription(&self) -> Subscription<Message> {
//!     ewe::desktop::conf_changes().map(Message::Conf)
//! }
//! // read:
//! let corner: String = conf.get_or("desktop.theme.corner", "medium".into());
//! // write (validated, applied and synced by ewe-conf):
//! ewe::desktop::set_conf("plugins.settings.\"ewe.dock\".autohide", &true).map(Message::Saved)
//! // remember the window:
//! ewe::desktop::app_state().save("window", &WindowState { width, height, maximized: false })
//! ```

use std::path::PathBuf;
use std::sync::Arc;

use iced::futures::SinkExt;
use iced::{Subscription, Task};
use serde::Serialize;

pub use ewe_desktop::conf::{self, Conf, ConfError};
pub use ewe_desktop::entry::{self, DesktopEntry};
pub use ewe_desktop::open::{self, OpenError, Target};
pub use ewe_desktop::portal::{OpenUriOptions, PortalError};
pub use ewe_desktop::state::{AppState, WindowState};
pub use ewe_desktop::{Identity, icon, locale, mime, recent, state, unblock, xdg};

/// Name the process for the desktop (notifications, recent files, state) and
/// log its panics to the journal. The runtime calls it first thing.
pub fn init(id: &'static str, name: &'static str, version: &'static str) {
    ewe_desktop::init(Identity { id, name, version });
    crate::i18n::init();
}

/// Blocking work (a file write, a subprocess) as a `Task`: it runs on its own
/// thread **when the runtime runs the task**, and the task's output is its
/// result. Unlike [`unblock`], which starts the work as soon as it is called,
/// nothing happens before that — so tests and screenshots, which never run
/// tasks, never write a file or start a process.
///
/// ```ignore
/// Message::Save => ewe::desktop::blocking(move || book.save_to(&path)).map(Message::Saved),
/// ```
pub fn blocking<T, F>(f: F) -> Task<T>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    Task::future(async move { unblock(f).await })
}

/// This app's state folder (`$XDG_STATE_HOME/<app-id>/`).
pub fn app_state() -> AppState {
    AppState::current()
}

// ---------------------------------------------------------------------------
// ewe.conf
// ---------------------------------------------------------------------------

/// `ewe.conf` as it is now (a small file; fine in `init`).
pub fn conf() -> Conf {
    Conf::load()
}

/// `ewe.conf`, followed: the new contents after each change that changed
/// something (bursts coalesced, our own reads ignored). Silent when
/// `~/.config/ewe` does not exist.
pub fn conf_changes() -> Subscription<Arc<Conf>> {
    Subscription::run(conf_stream)
}

fn conf_stream() -> impl iced::futures::Stream<Item = Arc<Conf>> {
    iced::stream::channel(4, async |mut out: iced::futures::channel::mpsc::Sender<Arc<Conf>>| {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let watch = conf::watch(move |c| {
            let _ = tx.send(c);
        });
        if watch.is_none() {
            return std::future::pending().await;
        }
        while let Some(c) = rx.recv().await {
            if out.send(Arc::new(c)).await.is_err() {
                break;
            }
        }
        drop(watch);
    })
}

/// The installed apps changed (a `.desktop` file added, removed or edited in
/// an applications folder; bursts coalesced): read
/// [`entry::all`](crate::desktop::entry::all) again. Silent when no
/// applications folder exists.
pub fn entry_changes() -> Subscription<()> {
    Subscription::run(entry_stream)
}

fn entry_stream() -> impl iced::futures::Stream<Item = ()> {
    iced::stream::channel(4, async |mut out: iced::futures::channel::mpsc::Sender<()>| {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let watch = ewe_desktop::entry::watch(move || {
            let _ = tx.send(());
        });
        if watch.is_none() {
            return std::future::pending().await;
        }
        while rx.recv().await.is_some() {
            if out.send(()).await.is_err() {
                break;
            }
        }
        drop(watch);
    })
}

/// Write a key through the `ewe-conf` library — what `ewe-conf set` does
/// (validated, written, applied, synced), in process, off the UI thread. A
/// key or value that names a secret is refused before anything is written.
pub fn set_conf<V: Serialize + ?Sized>(key: impl Into<String>, value: &V) -> Task<Result<(), ConfError>> {
    let key = key.into();
    match serde_json::to_value(value) {
        // inside `async`: the write starts when the task runs, not when it is made
        Ok(v) => Task::future(async move { conf::set_async(key, v).await }),
        Err(e) => Task::done(Err(ConfError::BadValue { key, message: e.to_string() })),
    }
}

/// Remove a key (what `ewe-conf unset` does, in process).
pub fn unset_conf(key: impl Into<String>) -> Task<Result<(), ConfError>> {
    let key = key.into();
    Task::future(async move { conf::unset_async(key).await })
}

/// What `ewe-conf get` answers (it knows the defaults of keys never written).
pub fn query_conf(key: impl Into<String>) -> Task<Result<Option<serde_json::Value>, ConfError>> {
    let key = key.into();
    blocking(move || conf::query(&key))
}

// ---------------------------------------------------------------------------
// Opening things
// ---------------------------------------------------------------------------

/// Open a path or URI with the person's app. The default app from
/// `mimeapps.list` is started directly; when nothing is set for the type, the
/// portal asks (ewe's own Open with chooser), and without a portal `xdg-open`.
pub fn open(target: impl Into<String>) -> Task<Result<(), OpenError>> {
    let target = target.into();
    Task::future(async move {
        let cwd = std::env::current_dir().unwrap_or_else(|_| xdg::home());
        let t = Target::parse(&target, &cwd);
        let probe = t.clone();
        let direct = unblock(move || open::app_for(&probe).map(|app| open::launch_with(&app, &[probe]))).await;
        if let Some(result) = direct {
            return result;
        }
        let asked = match &t {
            Target::Path(p) => ewe_desktop::portal::open_path(p, OpenUriOptions::default()).await,
            Target::Uri(u) => ewe_desktop::portal::open_uri(u, OpenUriOptions::default()).await,
        };
        match asked {
            Ok(_) => Ok(()),
            Err(_) => unblock(move || open::open_target(&t)).await,
        }
    })
}

/// "Open with…": ewe's chooser asks which app, every time. `Ok(false)` = the
/// person closed it.
pub fn open_with(path: impl Into<PathBuf>) -> Task<Result<bool, PortalError>> {
    let path = path.into();
    Task::future(async move {
        ewe_desktop::portal::open_path(&path, OpenUriOptions { ask: true, ..Default::default() }).await
    })
}

/// "Show in folder": the files selected in ewe Files (FileManager1), else the
/// portal opens their folder.
pub fn show_in_folder(paths: Vec<PathBuf>) -> Task<Result<(), PortalError>> {
    Task::future(async move { ewe_desktop::portal::show_items(&paths).await })
}

/// Start an app (no files).
pub fn launch(app: DesktopEntry) -> Task<Result<(), OpenError>> {
    blocking(move || open::launch(&app))
}

/// Record that this app opened `path` in `recently-used.xbel` (the file
/// picker's and ewe Browser's Recent). Errors are not worth a message.
pub fn add_recent(path: impl Into<PathBuf>, mime: Option<String>) -> Task<()> {
    let path = path.into();
    blocking(move || {
        let _ = recent::add(&path, mime.as_deref());
    })
}

/// Every app that opens a type, the default first — for an "Open with" menu
/// the app draws itself.
pub fn apps_for(mime: impl Into<String>) -> Task<Vec<DesktopEntry>> {
    let mime = mime.into();
    blocking(move || ewe_desktop::mime::apps_for(&mime))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn a_task_that_never_runs_does_no_work() {
        static DONE: AtomicBool = AtomicBool::new(false);
        let task: Task<()> = blocking(|| DONE.store(true, Ordering::SeqCst));
        drop(task);
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert!(!DONE.load(Ordering::SeqCst), "made but not run: nothing happened");
        // a key that names a secret is refused before anything runs
        let _ = set_conf("apps.x.password", "hunter2");
    }
}
