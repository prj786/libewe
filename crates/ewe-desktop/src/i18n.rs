//! Translations: Fluent catalogues, the person's language, `tr!`.
//!
//! **Format: Fluent (`.ftl`)**, the format libcosmic and Firefox use — ewe's
//! apps had no catalogue format yet (ewe's interface was not translated,
//! decision 66), and Fluent brings what a home-grown key=value file would not:
//! plural rules per language (CLDR; Georgian has `one`/`other`), selectors,
//! attributes, and tooling translators already know (Pontoon, Weblate).
//!
//! **Layout.** A catalogue is a *domain* (the app id, or `libewe`) with one
//! `.ftl` per language: embedded in the binary with `include_str!`
//! ([`Catalogue::embed`]) and, optionally, files on disk that packages and
//! translators can add without a rebuild —
//! `<data dir>/ewe/i18n/<lang>/<domain>.ftl` (`$XDG_DATA_HOME` first, then
//! `/usr/share`). A file on disk wins over the embedded text, message by
//! message.
//!
//! **Language.** The machine's locale (`LANGUAGE`, `LC_ALL`, `LC_MESSAGES`,
//! `LANG` — never `ewe.conf`, decision 66) negotiated against what the
//! catalogue has: `ka_GE.UTF-8` takes `ka-GE`, else `ka`; English is always
//! the last fallback, and a message missing everywhere shows its id.
//!
//! ```
//! use ewe_desktop::i18n::{self, Catalogue};
//! i18n::set_app(Catalogue::new("ewe-hello")
//!     .embed("en", "hello = Hello, { $name }!\nfiles = { $count ->\n  [one] One file\n *[other] { $count } files\n}\n")
//!     .embed("ka", "hello = გამარჯობა, { $name }!\n"));
//! let line = ewe_desktop::tr!("hello", name = "Ana");
//! let files = ewe_desktop::tr!("files", count = 3);
//! # let _ = (line, files);
//! ```
//!
//! Variable names in `tr!` are Rust identifiers: write `$file_count` in the
//! `.ftl`, not `$file-count`.

use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentResource, FluentValue};
use unic_langid::LanguageIdentifier;

use crate::locale::{self, Locale};
use crate::xdg;

/// The language every catalogue is written in first, and the last fallback.
pub const FALLBACK: &str = "en";

// ---------------------------------------------------------------------------
// Arguments
// ---------------------------------------------------------------------------

/// A value for a placeable: text or a number (numbers pick plural forms).
#[derive(Debug, Clone, PartialEq)]
pub enum Arg {
    /// Text, put in as is.
    Str(String),
    /// A number, formatted and used to pick a plural form.
    Num(f64),
}

impl From<&str> for Arg {
    fn from(s: &str) -> Arg {
        Arg::Str(s.to_string())
    }
}
impl From<String> for Arg {
    fn from(s: String) -> Arg {
        Arg::Str(s)
    }
}
impl From<&String> for Arg {
    fn from(s: &String) -> Arg {
        Arg::Str(s.clone())
    }
}
impl From<Cow<'_, str>> for Arg {
    fn from(s: Cow<'_, str>) -> Arg {
        Arg::Str(s.into_owned())
    }
}
macro_rules! num_arg {
    ($($t:ty),*) => { $(impl From<$t> for Arg { fn from(n: $t) -> Arg { Arg::Num(n as f64) } })* };
}
num_arg!(i8, i16, i32, i64, isize, u8, u16, u32, u64, usize, f32, f64);

/// Named arguments for [`tr_args`] (the `tr!` macro builds them).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Args(Vec<(String, Arg)>);

impl Args {
    /// No arguments yet.
    pub fn new() -> Args {
        Args::default()
    }

    /// Set `name`, replacing an earlier value.
    pub fn set(&mut self, name: &str, value: impl Into<Arg>) -> &mut Args {
        self.0.retain(|(n, _)| n != name);
        self.0.push((name.to_string(), value.into()));
        self
    }

    /// [`Args::set`] as a builder.
    pub fn with(mut self, name: &str, value: impl Into<Arg>) -> Args {
        self.set(name, value);
        self
    }

    fn fluent(&self) -> FluentArgs<'_> {
        let mut a = FluentArgs::with_capacity(self.0.len());
        for (n, v) in &self.0 {
            match v {
                Arg::Str(s) => a.set(n.as_str(), FluentValue::from(s.as_str())),
                Arg::Num(x) => a.set(n.as_str(), FluentValue::from(*x)),
            }
        }
        a
    }
}

// ---------------------------------------------------------------------------
// Catalogues
// ---------------------------------------------------------------------------

/// `ka_GE` / `ka-ge` → `ka-GE`; `en` → `en`.
fn normalize_tag(tag: &str) -> String {
    match tag.split_once(['-', '_']) {
        Some((l, c)) => format!("{}-{}", l.to_ascii_lowercase(), c.to_ascii_uppercase()),
        None => tag.to_ascii_lowercase(),
    }
}

/// One domain's translations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Catalogue {
    domain: String,
    embedded: Vec<(String, &'static str)>,
    files: bool,
}

impl Catalogue {
    /// A catalogue for `domain` (the app id, or a library's name).
    pub fn new(domain: impl Into<String>) -> Catalogue {
        Catalogue { domain: domain.into(), embedded: Vec::new(), files: true }
    }

    /// Add one language's `.ftl` text (`include_str!("../i18n/ka/ewe-files.ftl")`).
    pub fn embed(mut self, lang: &str, ftl: &'static str) -> Catalogue {
        self.embedded.push((normalize_tag(lang), ftl));
        self
    }

    /// Whether `<data dir>/ewe/i18n/<lang>/<domain>.ftl` files are read too
    /// (default yes).
    pub fn files(mut self, on: bool) -> Catalogue {
        self.files = on;
        self
    }

    /// The domain: the app id, or a library's name.
    pub fn domain(&self) -> &str {
        &self.domain
    }

    /// The `.ftl` files on disk for one language, most important first.
    fn files_for(&self, tag: &str, dirs: &[PathBuf]) -> Vec<PathBuf> {
        if !self.files || self.domain.contains('/') || self.domain.starts_with('.') {
            return Vec::new();
        }
        let spellings = [tag.to_string(), tag.replace('-', "_")];
        let mut out = Vec::new();
        for d in dirs {
            for s in &spellings {
                let f = d.join("ewe").join("i18n").join(s).join(format!("{}.ftl", self.domain));
                if f.is_file() && !out.contains(&f) {
                    out.push(f);
                }
            }
        }
        out
    }

    fn has(&self, tag: &str, dirs: &[PathBuf]) -> bool {
        self.embedded.iter().any(|(t, _)| t == tag) || !self.files_for(tag, dirs).is_empty()
    }
}

/// The languages to use for `wanted` (best first) out of what a catalogue
/// has, English last.
fn negotiate(c: &Catalogue, wanted: &[Locale], dirs: &[PathBuf]) -> Vec<String> {
    let mut chain: Vec<String> = Vec::new();
    for l in wanted {
        let mut candidates = Vec::new();
        if l.country.is_some() {
            candidates.push(normalize_tag(&l.bcp47()));
        }
        candidates.push(l.lang.clone());
        for t in candidates {
            if !chain.contains(&t) && c.has(&t, dirs) {
                chain.push(t);
            }
        }
    }
    if !chain.iter().any(|t| t == FALLBACK) {
        chain.push(FALLBACK.into());
    }
    chain
}

/// A catalogue resolved for a list of languages.
pub struct Localizer {
    domain: String,
    chain: Vec<String>,
    bundles: Vec<FluentBundle<FluentResource>>,
}

impl std::fmt::Debug for Localizer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Localizer").field("domain", &self.domain).field("chain", &self.chain).finish()
    }
}

impl Localizer {
    /// Resolve `catalogue` for `wanted`, reading files from `dirs`.
    pub fn with_dirs(catalogue: &Catalogue, wanted: &[Locale], dirs: &[PathBuf]) -> Localizer {
        let chain = negotiate(catalogue, wanted, dirs);
        let mut bundles = Vec::new();
        for tag in &chain {
            let id: LanguageIdentifier = tag.parse().unwrap_or_default();
            let mut bundle = FluentBundle::new_concurrent(vec![id]);
            // no FSI/PDI marks around placeables: libewe's text has no use for them
            bundle.set_use_isolating(false);
            let mut sources: Vec<String> =
                catalogue.files_for(tag, dirs).iter().filter_map(|f| std::fs::read_to_string(f).ok()).collect();
            sources.extend(catalogue.embedded.iter().filter(|(t, _)| t == tag).map(|(_, s)| s.to_string()));
            for text in sources {
                let res = match FluentResource::try_new(text) {
                    Ok(r) => r,
                    // a broken line costs that message, not the file
                    Err((r, _errors)) => r,
                };
                // the first source to define a message keeps it
                let _ = bundle.add_resource(res);
            }
            bundles.push(bundle);
        }
        Localizer { domain: catalogue.domain.clone(), chain, bundles }
    }

    /// Resolve for `wanted` with the system's data folders.
    pub fn new(catalogue: &Catalogue, wanted: &[Locale]) -> Localizer {
        Localizer::with_dirs(catalogue, wanted, &xdg::data_search())
    }

    /// The domain of the catalogue it was built from.
    pub fn domain(&self) -> &str {
        &self.domain
    }

    /// The language that is tried first (`"en"` when nothing better matched).
    pub fn language(&self) -> &str {
        self.chain.first().map(String::as_str).unwrap_or(FALLBACK)
    }

    /// The languages in the order they are tried.
    pub fn chain(&self) -> &[String] {
        &self.chain
    }

    fn format(&self, id: &str, args: Option<&Args>) -> Option<String> {
        let (msg_id, attr) = match id.split_once('.') {
            Some((m, a)) => (m, Some(a)),
            None => (id, None),
        };
        let fargs = args.map(Args::fluent);
        for bundle in &self.bundles {
            let Some(msg) = bundle.get_message(msg_id) else { continue };
            let pattern = match attr {
                Some(a) => msg.get_attribute(a).map(|at| at.value()),
                None => msg.value(),
            };
            let Some(pattern) = pattern else { continue };
            let mut errors = Vec::new();
            return Some(bundle.format_pattern(pattern, fargs.as_ref(), &mut errors).into_owned());
        }
        None
    }

    /// A message (`"id"` or `"id.attribute"`); `None` when no language has it.
    pub fn get(&self, id: &str) -> Option<String> {
        self.format(id, None)
    }

    /// A message with arguments.
    pub fn get_args(&self, id: &str, args: &Args) -> Option<String> {
        self.format(id, Some(args))
    }

    /// Whether any language has the message.
    pub fn has(&self, id: &str) -> bool {
        self.get(id).is_some()
    }
}

// ---------------------------------------------------------------------------
// The process-wide registry
// ---------------------------------------------------------------------------

struct Entry {
    catalogue: Catalogue,
    localizer: Arc<Localizer>,
}

struct Registry {
    app: Option<Entry>,
    libraries: Vec<Entry>,
    languages: Option<Vec<Locale>>,
}

static REGISTRY: RwLock<Registry> = RwLock::new(Registry { app: None, libraries: Vec::new(), languages: None });

fn wanted(r: &Registry) -> Vec<Locale> {
    r.languages.clone().unwrap_or_else(locale::languages)
}

/// Install the app's catalogue: [`tr`] looks here first.
pub fn set_app(catalogue: Catalogue) {
    let mut r = REGISTRY.write().unwrap_or_else(|e| e.into_inner());
    let localizer = Arc::new(Localizer::new(&catalogue, &wanted(&r)));
    r.app = Some(Entry { catalogue, localizer });
}

/// Add a library's catalogue (libewe registers `libewe`); one per domain,
/// a second call replaces it. Looked up after the app's.
pub fn register(catalogue: Catalogue) {
    let mut r = REGISTRY.write().unwrap_or_else(|e| e.into_inner());
    let localizer = Arc::new(Localizer::new(&catalogue, &wanted(&r)));
    r.libraries.retain(|e| e.catalogue.domain != catalogue.domain);
    r.libraries.push(Entry { catalogue, localizer });
}

/// Whether a library domain is registered.
pub fn is_registered(domain: &str) -> bool {
    let r = REGISTRY.read().unwrap_or_else(|e| e.into_inner());
    r.libraries.iter().any(|e| e.catalogue.domain == domain)
        || r.app.as_ref().is_some_and(|e| e.catalogue.domain == domain)
}

/// Use these languages instead of the environment's (`None` = the
/// environment again) and resolve every catalogue anew.
pub fn set_languages(languages: Option<Vec<Locale>>) {
    let mut r = REGISTRY.write().unwrap_or_else(|e| e.into_inner());
    r.languages = languages;
    let want = wanted(&r);
    let Registry { app, libraries, .. } = &mut *r;
    for e in app.iter_mut().chain(libraries.iter_mut()) {
        e.localizer = Arc::new(Localizer::new(&e.catalogue, &want));
    }
}

/// The resolved catalogue of a domain (the app's or a library's).
pub fn localizer(domain: &str) -> Option<Arc<Localizer>> {
    let r = REGISTRY.read().unwrap_or_else(|e| e.into_inner());
    r.app.iter().chain(r.libraries.iter()).find(|e| e.catalogue.domain == domain).map(|e| e.localizer.clone())
}

fn lookup(id: &str, args: Option<&Args>) -> Option<String> {
    let r = REGISTRY.read().unwrap_or_else(|e| e.into_inner());
    r.app.iter().chain(r.libraries.iter()).find_map(|e| e.localizer.format(id, args))
}

/// A message from the app's catalogue, then the libraries'; the id itself
/// when nobody has it (visible, never empty).
pub fn tr(id: &str) -> String {
    lookup(id, None).unwrap_or_else(|| id.to_string())
}

/// [`tr`] with arguments.
pub fn tr_args(id: &str, args: &Args) -> String {
    lookup(id, Some(args)).unwrap_or_else(|| id.to_string())
}

/// The app's language (its catalogue's first match), else the environment's.
pub fn language() -> String {
    let r = REGISTRY.read().unwrap_or_else(|e| e.into_inner());
    match &r.app {
        Some(e) => e.localizer.language().to_string(),
        None => wanted(&r).first().map(Locale::bcp47).unwrap_or_else(|| FALLBACK.into()),
    }
}

/// `tr!("id")` · `tr!("id", count = n, name = "Ana")` — a translated string
/// from the app's catalogue (then the libraries'), English as the fallback.
#[macro_export]
macro_rules! tr {
    ($id:expr $(,)?) => {
        $crate::i18n::tr($id)
    };
    ($id:expr, $($name:ident = $value:expr),+ $(,)?) => {{
        let mut args = $crate::i18n::Args::new();
        $( args.set(stringify!($name), $value); )+
        $crate::i18n::tr_args($id, &args)
    }};
}

/// Check an `.ftl` text: the ids of messages that do not parse (for a test
/// over an app's catalogues).
pub fn check(ftl: &str) -> Result<(), String> {
    match FluentResource::try_new(ftl.to_string()) {
        Ok(_) => Ok(()),
        Err((_, errors)) => Err(errors.iter().map(|e| format!("{e:?}")).collect::<Vec<_>>().join("; ")),
    }
}

/// The ids defined in an `.ftl` text (to compare a translation with English).
pub fn message_ids(ftl: &str) -> Vec<String> {
    let res = match FluentResource::try_new(ftl.to_string()) {
        Ok(r) | Err((r, _)) => r,
    };
    res.entries()
        .filter_map(|e| match e {
            fluent_syntax::ast::Entry::Message(m) => Some(m.id.name.to_string()),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    const EN: &str = "
hello = Hello, { $name }!
files = { $count ->
    [one] One file
   *[other] { $count } files
}
cancel = Cancel
dialog = Dialog
    .close = Close
only-english = Only in English
";

    const KA: &str = "
hello = გამარჯობა, { $name }!
files = { $count ->
    [one] { $count } ფაილი
   *[other] { $count } ფაილი
}
cancel = გაუქმება
dialog = დიალოგი
    .close = დახურვა
broken = { $
";

    const KA_GE: &str = "cancel = გაუქმება (GE)\n";

    fn loc(s: &str) -> Vec<Locale> {
        s.split(':').filter_map(Locale::parse).collect()
    }

    fn cat() -> Catalogue {
        Catalogue::new("ewe-test").embed("en", EN).embed("ka", KA).files(false)
    }

    #[test]
    fn georgian_with_english_fallback() {
        let l = Localizer::with_dirs(&cat(), &loc("ka_GE.UTF-8"), &[]);
        assert_eq!(l.chain(), ["ka", "en"]);
        assert_eq!(l.language(), "ka");
        assert_eq!(l.get("cancel").as_deref(), Some("გაუქმება"));
        assert_eq!(l.get_args("hello", &Args::new().with("name", "ანა")).as_deref(), Some("გამარჯობა, ანა!"));
        assert_eq!(l.get_args("files", &Args::new().with("count", 3)).as_deref(), Some("3 ფაილი"));
        assert_eq!(l.get("dialog.close").as_deref(), Some("დახურვა"));
        assert_eq!(l.get("only-english").as_deref(), Some("Only in English"), "English fills the gaps");
        assert_eq!(l.get("nowhere"), None);
        assert_eq!(l.get("broken"), None, "a broken message is skipped, the file still loads");
    }

    #[test]
    fn english_plurals_and_negotiation() {
        let l = Localizer::with_dirs(&cat(), &loc("de_DE.UTF-8"), &[]);
        assert_eq!(l.chain(), ["en"]);
        assert_eq!(l.get_args("files", &Args::new().with("count", 1)).as_deref(), Some("One file"));
        assert_eq!(l.get_args("files", &Args::new().with("count", 2usize)).as_deref(), Some("2 files"));
        // LANGUAGE order: German first (absent here), then Georgian
        let l = Localizer::with_dirs(&cat(), &loc("de:ka"), &[]);
        assert_eq!(l.chain(), ["ka", "en"]);
        // the C locale: English
        assert_eq!(Localizer::with_dirs(&cat(), &[], &[]).language(), "en");
        // a regional catalogue wins over the plain language
        let c = cat().embed("ka_GE", KA_GE);
        let l = Localizer::with_dirs(&c, &loc("ka_GE.UTF-8"), &[]);
        assert_eq!(l.chain(), ["ka-GE", "ka", "en"]);
        assert_eq!(l.get("cancel").as_deref(), Some("გაუქმება (GE)"));
        assert_eq!(l.get("dialog.close").as_deref(), Some("დახურვა"));
    }

    #[test]
    fn files_on_disk_add_languages_and_override() {
        let dir = tempfile::tempdir().unwrap();
        let user = dir.path().join("user");
        let sys = dir.path().join("sys");
        let put = |base: &Path, lang: &str, text: &str| {
            let d = base.join("ewe/i18n").join(lang);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("ewe-test.ftl"), text).unwrap();
        };
        put(&sys, "de", "cancel = Abbrechen\nhello = Hallo, { $name }!\n");
        put(&user, "de", "cancel = Abbruch\n");
        put(&sys, "pt_BR", "cancel = Cancelar\n");
        let c = Catalogue::new("ewe-test").embed("en", EN);
        let dirs = vec![user.clone(), sys.clone()];
        let l = Localizer::with_dirs(&c, &loc("de_AT.UTF-8"), &dirs);
        assert_eq!(l.chain(), ["de", "en"]);
        assert_eq!(l.get("cancel").as_deref(), Some("Abbruch"), "the user's file wins");
        assert_eq!(l.get_args("hello", &Args::new().with("name", "Ana")).as_deref(), Some("Hallo, Ana!"));
        let l = Localizer::with_dirs(&c, &loc("pt_BR.UTF-8"), &dirs);
        assert_eq!(l.chain(), ["pt-BR", "en"]);
        assert_eq!(l.get("cancel").as_deref(), Some("Cancelar"));
        // files off: only what is embedded
        let l = Localizer::with_dirs(&c.clone().files(false), &loc("de"), &dirs);
        assert_eq!(l.chain(), ["en"]);
    }

    #[test]
    fn the_registry_and_the_macro() {
        // a domain of its own: other tests may use the registry too
        register(Catalogue::new("ewe-test-registry").embed("en", "reg-only = From the registry { $n }\n").files(false));
        assert!(is_registered("ewe-test-registry"));
        assert_eq!(crate::tr!("reg-only", n = 5), "From the registry 5");
        assert_eq!(crate::tr!("no-such-message-anywhere"), "no-such-message-anywhere");
        assert!(localizer("ewe-test-registry").is_some());
    }

    #[test]
    fn catalogue_tools() {
        assert!(check(EN).is_ok());
        assert!(check(KA).is_err());
        let en = message_ids(EN);
        let ka = message_ids(KA);
        assert_eq!(en, vec!["hello", "files", "cancel", "dialog", "only-english"]);
        let missing: Vec<&String> = en.iter().filter(|id| !ka.contains(id)).collect();
        assert_eq!(missing, vec!["only-english"]);
    }
}
