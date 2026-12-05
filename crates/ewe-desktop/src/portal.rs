//! The XDG desktop portals an app needs: pick files to open, a place to save,
//! open a URI or a file with the person's app, show files in the file manager.
//!
//! On ewe, xdg-desktop-portal hands FileChooser and AppChooser to
//! **`ewe-portal`**, which asks the shell to draw its picker on an overlay
//! layer — above every window, never under the app (decision 73, RFC-011);
//! the GTK dialog is only its fallback. So **apps never draw their own file
//! dialog**: they call [`open_file`] / [`save_file`] and get paths back.
//! "Show in folder" goes to `org.freedesktop.FileManager1`, which ewe Files
//! owns ([`show_items`]).
//!
//! Every call is an async fn on zbus's own executor: await it from iced
//! (`ewe::dialog::*` wraps them in `Task`s), tokio or a plain `block_on`.
//! A request the person cancels is `Ok(None)` / `Ok(false)`; a portal that is
//! not there is [`PortalError::Unavailable`].

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use futures_lite::StreamExt;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};
use zbus::{Connection, MatchRule, MessageStream};

use crate::xdg;

const DESTINATION: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const FILE_CHOOSER: &str = "org.freedesktop.portal.FileChooser";
const OPEN_URI: &str = "org.freedesktop.portal.OpenURI";
const REQUEST: &str = "org.freedesktop.portal.Request";

/// Why a portal call did not happen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PortalError {
    /// No session bus, or no portal (or file manager) serves the call.
    Unavailable(String),
    /// The portal answered with an error.
    Failed(String),
}

impl std::fmt::Display for PortalError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PortalError::Unavailable(m) => write!(f, "the desktop portal is not available: {m}"),
            PortalError::Failed(m) => write!(f, "the desktop portal failed: {m}"),
        }
    }
}

impl std::error::Error for PortalError {}

fn err(e: zbus::Error) -> PortalError {
    if crate::bus::is_absent(&e) { PortalError::Unavailable(e.to_string()) } else { PortalError::Failed(e.to_string()) }
}

// ---------------------------------------------------------------------------
// Filters and choices
// ---------------------------------------------------------------------------

/// One rule of a filter.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum FilterRule {
    /// `*.png` (case-insensitive in ewe's picker).
    Glob(String),
    /// `image/*`, `application/pdf`.
    Mime(String),
}

/// A named file filter ("Pictures": `image/*`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FileFilter {
    /// The name the picker shows ("Pictures").
    pub name: String,
    /// What it lets through: globs and MIME types.
    pub rules: Vec<FilterRule>,
}

impl FileFilter {
    /// A filter with this name and no rules yet.
    pub fn new(name: impl Into<String>) -> FileFilter {
        FileFilter { name: name.into(), rules: Vec::new() }
    }

    /// Add a glob (`*.png`).
    pub fn glob(mut self, pattern: impl Into<String>) -> FileFilter {
        self.rules.push(FilterRule::Glob(pattern.into()));
        self
    }

    /// Add a MIME type (`image/*`).
    pub fn mime(mut self, mime: impl Into<String>) -> FileFilter {
        self.rules.push(FilterRule::Mime(mime.into()));
        self
    }

    /// `(sa(us))`: 0 = glob, 1 = MIME type.
    fn wire(&self) -> (String, Vec<(u32, String)>) {
        let rules = self
            .rules
            .iter()
            .map(|r| match r {
                FilterRule::Glob(g) => (0u32, g.clone()),
                FilterRule::Mime(m) => (1u32, m.clone()),
            })
            .collect();
        (self.name.clone(), rules)
    }
}

/// `(ssa(ss)s)`: id, label, options, default.
type ChoiceWire = (String, String, Vec<(String, String)>, String);

/// An extra control in the picker: a checkbox (no options; `default` is
/// `"true"`/`"false"`) or a drop-down.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct Choice {
    /// The id the answer comes back under ([`Picked::choices`]).
    pub id: String,
    /// The text next to the control.
    pub label: String,
    /// `(id, label)` per option; empty = a checkbox.
    pub options: Vec<(String, String)>,
    /// The starting value: an option id, or `"true"` / `"false"`.
    pub default: String,
}

impl Choice {
    /// A checkbox, on or off to start.
    pub fn checkbox(id: impl Into<String>, label: impl Into<String>, on: bool) -> Choice {
        Choice { id: id.into(), label: label.into(), options: Vec::new(), default: on.to_string() }
    }

    /// A drop-down of `(id, label)` options, starting at the option `default`.
    pub fn select(
        id: impl Into<String>,
        label: impl Into<String>,
        options: Vec<(String, String)>,
        default: impl Into<String>,
    ) -> Choice {
        Choice { id: id.into(), label: label.into(), options, default: default.into() }
    }

    fn wire(&self) -> ChoiceWire {
        (self.id.clone(), self.label.clone(), self.options.clone(), self.default.clone())
    }
}

/// A folder or file path as the portal wants it: bytes with a trailing NUL.
fn path_bytes(p: &Path) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    let mut b = p.as_os_str().as_bytes().to_vec();
    b.push(0);
    b
}

// ---------------------------------------------------------------------------
// Requests
// ---------------------------------------------------------------------------

/// What [`open_file`] asks.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct OpenRequest {
    /// The picker's title ("Open image").
    pub title: String,
    /// The accept button's label; `None` = the picker's own.
    pub accept_label: Option<String>,
    /// Allow picking more than one.
    pub multiple: bool,
    /// Pick folders instead of files.
    pub directory: bool,
    /// Block the asking window while the picker is open (default yes).
    pub modal: bool,
    /// The file filters, in order.
    pub filters: Vec<FileFilter>,
    /// The index of the filter that starts selected.
    pub current_filter: Option<usize>,
    /// The folder to start in.
    pub current_folder: Option<PathBuf>,
    /// Extra controls in the picker.
    pub choices: Vec<Choice>,
    /// `wayland:<handle>` / `x11:<xid>` of the asking window; empty = none
    /// (ewe's picker is an overlay and needs none).
    pub parent_window: String,
}

impl Default for OpenRequest {
    fn default() -> Self {
        OpenRequest {
            title: String::new(),
            accept_label: None,
            multiple: false,
            directory: false,
            modal: true,
            filters: Vec::new(),
            current_filter: None,
            current_folder: None,
            choices: Vec::new(),
            parent_window: String::new(),
        }
    }
}

impl OpenRequest {
    /// A request with this title; everything else at its default.
    pub fn new(title: impl Into<String>) -> OpenRequest {
        OpenRequest { title: title.into(), ..Default::default() }
    }
    /// Set [`OpenRequest::accept_label`].
    pub fn accept_label(mut self, label: impl Into<String>) -> Self {
        self.accept_label = Some(label.into());
        self
    }
    /// Set [`OpenRequest::multiple`].
    pub fn multiple(mut self, on: bool) -> Self {
        self.multiple = on;
        self
    }
    /// Set [`OpenRequest::directory`].
    pub fn directory(mut self, on: bool) -> Self {
        self.directory = on;
        self
    }
    /// Add a file filter.
    pub fn filter(mut self, filter: FileFilter) -> Self {
        self.filters.push(filter);
        self
    }
    /// Set [`OpenRequest::current_filter`].
    pub fn current_filter(mut self, index: usize) -> Self {
        self.current_filter = Some(index);
        self
    }
    /// Set [`OpenRequest::current_folder`].
    pub fn folder(mut self, folder: impl Into<PathBuf>) -> Self {
        self.current_folder = Some(folder.into());
        self
    }
    /// Add an extra control.
    pub fn choice(mut self, choice: Choice) -> Self {
        self.choices.push(choice);
        self
    }
    /// Set [`OpenRequest::parent_window`].
    pub fn parent(mut self, handle: impl Into<String>) -> Self {
        self.parent_window = handle.into();
        self
    }
}

/// What [`save_file`] asks.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SaveRequest {
    /// The picker's title ("Save image").
    pub title: String,
    /// The accept button's label; `None` = the picker's own.
    pub accept_label: Option<String>,
    /// Block the asking window while the picker is open (default yes).
    pub modal: bool,
    /// The suggested file name ("Untitled.txt").
    pub current_name: Option<String>,
    /// The folder to start in.
    pub current_folder: Option<PathBuf>,
    /// An existing file being saved again ("Save as" on an open document).
    pub current_file: Option<PathBuf>,
    /// The file filters, in order.
    pub filters: Vec<FileFilter>,
    /// The index of the filter that starts selected.
    pub current_filter: Option<usize>,
    /// Extra controls in the picker.
    pub choices: Vec<Choice>,
    /// `wayland:<handle>` / `x11:<xid>` of the asking window; empty = none.
    pub parent_window: String,
}

impl Default for SaveRequest {
    fn default() -> Self {
        SaveRequest {
            title: String::new(),
            accept_label: None,
            modal: true,
            current_name: None,
            current_folder: None,
            current_file: None,
            filters: Vec::new(),
            current_filter: None,
            choices: Vec::new(),
            parent_window: String::new(),
        }
    }
}

impl SaveRequest {
    /// A request with this title; everything else at its default.
    pub fn new(title: impl Into<String>) -> SaveRequest {
        SaveRequest { title: title.into(), ..Default::default() }
    }
    /// Set [`SaveRequest::accept_label`].
    pub fn accept_label(mut self, label: impl Into<String>) -> Self {
        self.accept_label = Some(label.into());
        self
    }
    /// Set [`SaveRequest::current_name`].
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.current_name = Some(name.into());
        self
    }
    /// Set [`SaveRequest::current_folder`].
    pub fn folder(mut self, folder: impl Into<PathBuf>) -> Self {
        self.current_folder = Some(folder.into());
        self
    }
    /// Set [`SaveRequest::current_file`].
    pub fn file(mut self, file: impl Into<PathBuf>) -> Self {
        self.current_file = Some(file.into());
        self
    }
    /// Add a file filter.
    pub fn filter(mut self, filter: FileFilter) -> Self {
        self.filters.push(filter);
        self
    }
    /// Set [`SaveRequest::current_filter`].
    pub fn current_filter(mut self, index: usize) -> Self {
        self.current_filter = Some(index);
        self
    }
    /// Add an extra control.
    pub fn choice(mut self, choice: Choice) -> Self {
        self.choices.push(choice);
        self
    }
    /// Set [`SaveRequest::parent_window`].
    pub fn parent(mut self, handle: impl Into<String>) -> Self {
        self.parent_window = handle.into();
        self
    }
}

/// What the person picked.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Picked {
    /// The local paths (the `file://` URIs).
    pub paths: Vec<PathBuf>,
    /// Every URI as the portal answered (a non-local one has no path).
    pub uris: Vec<String>,
    /// The name of the filter that was selected.
    pub filter: Option<String>,
    /// `(choice id, value)` for each choice.
    pub choices: Vec<(String, String)>,
}

type Options<'a> = HashMap<&'static str, Value<'a>>;

fn common<'a>(
    token: &str,
    accept_label: &Option<String>,
    modal: bool,
    filters: &[FileFilter],
    current_filter: Option<usize>,
    choices: &[Choice],
) -> Options<'a> {
    let mut o: Options<'a> = HashMap::new();
    o.insert("handle_token", Value::from(token.to_string()));
    o.insert("modal", Value::from(modal));
    if let Some(l) = accept_label {
        o.insert("accept_label", Value::from(l.clone()));
    }
    if !filters.is_empty() {
        let wire: Vec<(String, Vec<(u32, String)>)> = filters.iter().map(FileFilter::wire).collect();
        o.insert("filters", Value::from(wire));
    }
    if let Some(f) = current_filter.and_then(|i| filters.get(i)) {
        o.insert("current_filter", Value::from(f.wire()));
    }
    if !choices.is_empty() {
        let wire: Vec<ChoiceWire> = choices.iter().map(Choice::wire).collect();
        o.insert("choices", Value::from(wire));
    }
    o
}

fn new_token() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    format!("ewe{}_{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

fn response_rule(path: &str) -> Result<MatchRule<'static>, PortalError> {
    let rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface(REQUEST)
        .and_then(|b| b.member("Response"))
        .and_then(|b| b.path(path.to_string()))
        .map_err(err)?
        .build();
    Ok(rule.into_owned())
}

/// The portal's Request/Response dance: listen on the request's predicted
/// path *before* calling (a fast answer must not be missed), call, await the
/// one `Response`. Returns its code (0 ok, 1 cancelled, 2 failed) and results.
async fn request<B>(
    conn: &Connection,
    interface: &str,
    method: &str,
    token: &str,
    body: &B,
) -> Result<(u32, HashMap<String, OwnedValue>), PortalError>
where
    B: serde::Serialize + zbus::zvariant::DynamicType,
{
    let sender = conn.unique_name().map(|n| n.as_str().trim_start_matches(':').replace('.', "_")).unwrap_or_default();
    let predicted = format!("{PATH}/request/{sender}/{token}");
    let mut stream = MessageStream::for_match_rule(response_rule(&predicted)?, conn, Some(4)).await.map_err(err)?;
    let reply = conn.call_method(Some(DESTINATION), PATH, Some(interface), method, body).await.map_err(err)?;
    let handle: OwnedObjectPath = reply.body().deserialize().map_err(err)?;
    if handle.as_str() != predicted {
        // a portal older than handle_token: follow the path it gave
        stream = MessageStream::for_match_rule(response_rule(handle.as_str())?, conn, Some(4)).await.map_err(err)?;
    }
    let msg = stream
        .next()
        .await
        .ok_or_else(|| PortalError::Failed("the request ended without an answer".into()))?
        .map_err(err)?;
    let (code, results): (u32, HashMap<String, OwnedValue>) = msg.body().deserialize().map_err(err)?;
    Ok((code, results))
}

/// A value as itself, not wrapped in a variant.
fn unvariant<'a>(v: &'a Value<'a>) -> &'a Value<'a> {
    match v {
        Value::Value(inner) => unvariant(inner),
        other => other,
    }
}

fn strings(v: &Value) -> Vec<String> {
    match v {
        Value::Array(a) => {
            a.iter().filter_map(|x| if let Value::Str(s) = x { Some(s.to_string()) } else { None }).collect()
        }
        _ => Vec::new(),
    }
}

fn picked(results: &HashMap<String, OwnedValue>) -> Picked {
    let uris = results.get("uris").map(|v| strings(v)).unwrap_or_default();
    let paths = uris.iter().filter_map(|u| xdg::path_from_uri(u)).collect();
    let filter = results.get("current_filter").and_then(|v| match &**v {
        Value::Structure(s) => {
            s.fields().first().and_then(|f| if let Value::Str(n) = f { Some(n.to_string()) } else { None })
        }
        _ => None,
    });
    let choices = match results.get("choices").map(|v| &**v) {
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(|x| match unvariant(x) {
                Value::Structure(s) => match s.fields() {
                    [Value::Str(id), Value::Str(val)] => Some((id.to_string(), val.to_string())),
                    _ => None,
                },
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    Picked { paths, uris, filter, choices }
}

fn outcome(code: u32, results: HashMap<String, OwnedValue>) -> Result<Option<Picked>, PortalError> {
    match code {
        0 => Ok(Some(picked(&results))),
        1 => Ok(None),
        n => Err(PortalError::Failed(format!("the picker answered {n}"))),
    }
}

/// Ask the person for files (or folders) to open. `Ok(None)` = cancelled.
pub async fn open_file(req: OpenRequest) -> Result<Option<Picked>, PortalError> {
    let conn = crate::bus::session().await.map_err(|e| PortalError::Unavailable(e.to_string()))?;
    let token = new_token();
    let mut o = common(&token, &req.accept_label, req.modal, &req.filters, req.current_filter, &req.choices);
    o.insert("multiple", Value::from(req.multiple));
    o.insert("directory", Value::from(req.directory));
    if let Some(f) = &req.current_folder {
        o.insert("current_folder", Value::from(path_bytes(f)));
    }
    let (code, results) =
        request(&conn, FILE_CHOOSER, "OpenFile", &token, &(req.parent_window.as_str(), req.title.as_str(), o)).await?;
    outcome(code, results)
}

/// Ask the person where to save. `Ok(None)` = cancelled.
pub async fn save_file(req: SaveRequest) -> Result<Option<Picked>, PortalError> {
    let conn = crate::bus::session().await.map_err(|e| PortalError::Unavailable(e.to_string()))?;
    let token = new_token();
    let mut o = common(&token, &req.accept_label, req.modal, &req.filters, req.current_filter, &req.choices);
    if let Some(n) = &req.current_name {
        o.insert("current_name", Value::from(n.clone()));
    }
    if let Some(f) = &req.current_folder {
        o.insert("current_folder", Value::from(path_bytes(f)));
    }
    if let Some(f) = &req.current_file {
        o.insert("current_file", Value::from(path_bytes(f)));
    }
    let (code, results) =
        request(&conn, FILE_CHOOSER, "SaveFile", &token, &(req.parent_window.as_str(), req.title.as_str(), o)).await?;
    outcome(code, results)
}

/// How Open URI should behave.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct OpenUriOptions {
    /// Always let the person choose the app (ewe's Open with).
    pub ask: bool,
    /// The opened app may write the file (Open File only).
    pub writable: bool,
    /// An xdg-activation token, so the opened app may take focus.
    pub activation_token: Option<String>,
    /// `wayland:<handle>` / `x11:<xid>` of the asking window; empty = none.
    pub parent_window: String,
}

fn uri_options<'a>(token: &str, o: &OpenUriOptions) -> Options<'a> {
    let mut m: Options<'a> = HashMap::new();
    m.insert("handle_token", Value::from(token.to_string()));
    m.insert("ask", Value::from(o.ask));
    if o.writable {
        m.insert("writable", Value::from(true));
    }
    if let Some(t) = &o.activation_token {
        m.insert("activation_token", Value::from(t.clone()));
    }
    m
}

fn opened(code: u32) -> Result<bool, PortalError> {
    match code {
        0 => Ok(true),
        1 => Ok(false),
        n => Err(PortalError::Failed(format!("open answered {n}"))),
    }
}

/// Open a URI (`https:`, `mailto:` …) with the person's app. A local path
/// or `file://` URI goes through [`open_path`] instead. `Ok(false)` = the
/// person closed the chooser.
pub async fn open_uri(uri: &str, options: OpenUriOptions) -> Result<bool, PortalError> {
    if let Some(p) = xdg::path_from_uri(uri) {
        return open_path(&p, options).await;
    }
    let conn = crate::bus::session().await.map_err(|e| PortalError::Unavailable(e.to_string()))?;
    let token = new_token();
    let o = uri_options(&token, &options);
    let (code, _) = request(&conn, OPEN_URI, "OpenURI", &token, &(options.parent_window.as_str(), uri, o)).await?;
    opened(code)
}

async fn with_fd(path: &Path, method: &str, options: OpenUriOptions) -> Result<bool, PortalError> {
    use std::os::fd::AsFd;
    let file = std::fs::File::open(path).map_err(|e| PortalError::Failed(format!("{}: {e}", path.display())))?;
    let conn = crate::bus::session().await.map_err(|e| PortalError::Unavailable(e.to_string()))?;
    let token = new_token();
    let o = uri_options(&token, &options);
    let fd = zbus::zvariant::Fd::from(file.as_fd());
    let (code, _) = request(&conn, OPEN_URI, method, &token, &(options.parent_window.as_str(), fd, o)).await?;
    opened(code)
}

/// Open a local file with the person's app (Open URI's `OpenFile`; with
/// `ask`, ewe's chooser lets them pick — "Open with").
pub async fn open_path(path: &Path, options: OpenUriOptions) -> Result<bool, PortalError> {
    with_fd(path, "OpenFile", options).await
}

/// Open the folder that holds `path`, with `path` selected where the file
/// manager can (Open URI's `OpenDirectory`).
pub async fn open_directory(path: &Path, options: OpenUriOptions) -> Result<bool, PortalError> {
    with_fd(path, "OpenDirectory", options).await
}

/// Show files selected in their folder: `org.freedesktop.FileManager1`
/// (ewe Files), else the portal's `OpenDirectory` for the first one.
pub async fn show_items(paths: &[PathBuf]) -> Result<(), PortalError> {
    let Some(first) = paths.first() else { return Ok(()) };
    let uris: Vec<String> = paths.iter().map(|p| xdg::file_uri(p)).collect();
    let conn = crate::bus::session().await.map_err(|e| PortalError::Unavailable(e.to_string()))?;
    let called = conn
        .call_method(
            Some("org.freedesktop.FileManager1"),
            "/org/freedesktop/FileManager1",
            Some("org.freedesktop.FileManager1"),
            "ShowItems",
            &(uris, ""),
        )
        .await;
    match called {
        Ok(_) => Ok(()),
        Err(e) if crate::bus::is_absent(&e) => open_directory(first, OpenUriOptions::default()).await.map(|_| ()),
        Err(e) => Err(err(e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zbus::zvariant::{Structure, StructureBuilder};

    #[test]
    fn filters_go_over_as_the_spec_says() {
        let f = FileFilter::new("Pictures").mime("image/*").glob("*.heic");
        assert_eq!(f.wire(), ("Pictures".to_string(), vec![(1, "image/*".to_string()), (0, "*.heic".to_string())]));
        let o = common(
            "t1",
            &Some("Open".into()),
            true,
            &[f.clone(), FileFilter::new("All").glob("*")],
            Some(1),
            &[Choice::checkbox("ro", "Read only", false)],
        );
        assert_eq!(o["handle_token"], Value::from("t1"));
        assert_eq!(o["filters"].value_signature().to_string(), "a(sa(us))");
        assert_eq!(o["current_filter"].value_signature().to_string(), "(sa(us))");
        assert_eq!(o["choices"].value_signature().to_string(), "a(ssa(ss)s)");
        assert_eq!(path_bytes(Path::new("/home/me/ფაილები")).last(), Some(&0));
        assert_eq!(Value::from(path_bytes(Path::new("/x"))).value_signature().to_string(), "ay");
    }

    #[test]
    fn answers_become_paths() {
        let uris = Value::from(vec!["file:///home/me/a%20b.png".to_string(), "sftp://host/x".to_string()]);
        let filter: Structure = StructureBuilder::new()
            .add_field("Pictures".to_string())
            .add_field(vec![(1u32, "image/*".to_string())])
            .build()
            .unwrap();
        let mut results: HashMap<String, OwnedValue> = HashMap::new();
        results.insert("uris".into(), uris.try_into().unwrap());
        results.insert("current_filter".into(), Value::from(filter).try_into().unwrap());
        let choices = Value::from(vec![("ro".to_string(), "true".to_string())]);
        assert_eq!(choices.value_signature().to_string(), "a(ss)");
        results.insert("choices".into(), choices.try_into().unwrap());
        let p = outcome(0, results).unwrap().unwrap();
        assert_eq!(p.paths, vec![PathBuf::from("/home/me/a b.png")]);
        assert_eq!(p.uris.len(), 2);
        assert_eq!(p.filter.as_deref(), Some("Pictures"));
        assert_eq!(p.choices, vec![("ro".to_string(), "true".to_string())]);
        assert_eq!(outcome(1, HashMap::new()), Ok(None));
        assert!(matches!(outcome(2, HashMap::new()), Err(PortalError::Failed(_))));
    }

    #[test]
    fn tokens_are_valid_path_elements() {
        let a = new_token();
        let b = new_token();
        assert_ne!(a, b);
        assert!(a.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'));
    }
}
