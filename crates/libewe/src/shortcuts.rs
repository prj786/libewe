//! Shortcut map: an app declares its keyboard shortcuts once; the runtime
//! dispatches them, menus and tooltips show them as key caps, and the
//! conflicts and the keys the desktop keeps are caught in development.
//!
//! ```ignore
//! use ewe::shortcuts::{Shortcut, Shortcuts};
//! impl ewe::app::App for Files {
//!     fn shortcuts(&self) -> Shortcuts<Msg> {
//!         Shortcuts::new([
//!             Shortcut::new("Ctrl+F", Msg::Find).label(tr!("files-find")),
//!             Shortcut::new("Ctrl+N", Msg::NewWindow).label(tr!("files-new-window")),
//!             Shortcut::new("Delete", Msg::Trash).label(tr!("files-trash")),
//!             Shortcut::new("Ctrl+Q", Msg::Quit).global(),   // even while typing
//!         ])
//!     }
//! }
//! // in a menu or a tooltip: the same keys as caps
//! menu_item("Find").shortcut(self.shortcuts().keys_for(&Msg::Find))
//! ```
//!
//! - **Dispatch.** The runtime listens to key presses that no widget consumed
//!   and sends the matching shortcut's message to `update`. A text field that
//!   took the key (typing "f", Ctrl+A to select its text) keeps it; a
//!   [`Shortcut::global`] shortcut fires either way (Ctrl+Q, Ctrl+W, Esc to
//!   leave a mode).
//! - **Refused.** Anything with Super is the desktop's (`Super+…` launches,
//!   moves windows, switches workspaces) and the system keeps Ctrl+Alt+Delete,
//!   Ctrl+Alt+Backspace and the Ctrl+Alt+F-keys. [`Shortcut::new`] panics on
//!   those in debug builds and makes an inert shortcut in release;
//!   [`Shortcut::try_new`] reports the [`Refusal`] instead.
//! - **Conflicts.** Two shortcuts on the same keys are a bug: [`Shortcuts::new`]
//!   panics in debug builds; [`Shortcuts::conflicts`] lists them.
//!
//! # Conventions (not enforced)
//!
//! What ewe apps use, so people carry the keys from app to app: `Ctrl+Q`
//! quits the app, `Ctrl+W` closes the window (or the tab, in the browser),
//! `Ctrl+N` makes a new window or document, `Ctrl+O` opens, `Ctrl+S` saves,
//! `Ctrl+F` finds, `Ctrl+,` opens the app's settings, `Ctrl+Z` / `Ctrl+Shift+Z`
//! undo and redo, `F2` renames, `Delete` trashes, `Ctrl+Delete` deletes for
//! good, `F1` opens help, `Esc` leaves a mode. Super is never an app's.

use std::fmt;
use std::sync::atomic::{AtomicUsize, Ordering};

use iced::keyboard::{Key, Modifiers};

use crate::widget::kbd::{Kbd, kbd};
/// The key combination itself (what the shortcut recorder records and `kbd`
/// shows): modifiers in the order Super, Ctrl, Alt, Shift and one key.
pub use crate::widget::shortcut::Shortcut as Keys;

/// Key presses an overlay closed on (Esc on a menu, a dialog, a popover, a
/// drag), not yet seen by the shortcut map. The runtime hears a key press
/// after the widgets did; a press that closed an overlay reaches no shortcut,
/// global or not — the overlay spent it. (A text field capturing a key is not
/// this: a global shortcut still fires over a focused field.)
static SPENT: AtomicUsize = AtomicUsize::new(0);

/// An overlay closed (or a drag was cancelled) on the key press being handled:
/// the press reaches no shortcut. libewe's own overlays call this; an app's
/// overlay that handles Esc itself may too.
pub fn spend() {
    SPENT.fetch_add(1, Ordering::SeqCst);
}

/// The runtime, on the next key press it hears: whether an overlay spent it.
pub(crate) fn take_spent() -> bool {
    let mut n = SPENT.load(Ordering::SeqCst);
    while n > 0 {
        match SPENT.compare_exchange(n, n - 1, Ordering::SeqCst, Ordering::SeqCst) {
            Ok(_) => return true,
            Err(now) => n = now,
        }
    }
    false
}

/// Why a shortcut cannot be declared.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// Not a key combination (`"Ctrl+"`, `"Frobnicate"`, `""`).
    Unparsable(String),
    /// Super is the desktop's: no app shortcut uses it.
    Desktop(Keys),
    /// The system keeps it (Ctrl+Alt+Delete, Ctrl+Alt+F1 …).
    System(Keys),
    /// Only modifiers (`"Ctrl+Shift"`): nothing to press.
    Incomplete(Keys),
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refusal::Unparsable(s) => write!(f, "{s:?} is not a key combination"),
            Refusal::Desktop(k) => write!(f, "{k} uses Super, which belongs to the desktop"),
            Refusal::System(k) => write!(f, "{k} is kept by the system"),
            Refusal::Incomplete(k) => write!(f, "{k} has no key, only modifiers"),
        }
    }
}

impl std::error::Error for Refusal {}

/// One shortcut: keys, the message they send, a label for the shortcuts page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shortcut<M> {
    /// `None` when refused: it never fires and shows nothing.
    keys: Option<Keys>,
    message: M,
    label: Option<String>,
    global: bool,
}

impl<M> Shortcut<M> {
    /// A shortcut on `keys` ("Ctrl+F", "Ctrl+Shift+N", "F2", "Delete") that
    /// sends `message`. Panics in debug builds when the keys are refused (see
    /// the module docs); in release the shortcut is inert.
    pub fn new(keys: &str, message: M) -> Shortcut<M> {
        match Shortcut::try_new(keys, message) {
            Ok(s) => s,
            Err((refusal, message)) => {
                debug_assert!(false, "shortcut refused: {refusal}");
                Shortcut { keys: None, message, label: None, global: false }
            }
        }
    }

    /// [`Shortcut::new`] that reports a refusal (with the message back).
    pub fn try_new(keys: &str, message: M) -> Result<Shortcut<M>, (Refusal, M)> {
        match check(keys) {
            Ok(k) => Ok(Shortcut { keys: Some(k), message, label: None, global: false }),
            Err(r) => Err((r, message)),
        }
    }

    /// What the shortcut does, for the shortcuts page and tooltips (sentence
    /// case, a verb: "Find", "Move to trash").
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Fire even when a widget consumed the key (a focused text field): for
    /// Ctrl+Q, Ctrl+W and the like. Plain shortcuts yield to the widget.
    pub fn global(mut self) -> Self {
        self.global = true;
        self
    }

    /// The keys, unless refused.
    pub fn keys(&self) -> Option<&Keys> {
        self.keys.as_ref()
    }
    pub fn message(&self) -> &M {
        &self.message
    }
    pub fn label_text(&self) -> Option<&str> {
        self.label.as_deref()
    }
    pub fn is_global(&self) -> bool {
        self.global
    }

    /// The keys as caps (the Kbd card), for menus, tooltips and the shortcuts
    /// page. Empty when refused.
    pub fn kbd(&self) -> Kbd {
        kbd(self.keys.as_ref().map(Keys::keys).unwrap_or_default())
    }

    /// Whether a key press is this shortcut. `captured`: a widget consumed it.
    pub fn matches(&self, key: &Key, modifiers: Modifiers, captured: bool) -> bool {
        if captured && !self.global {
            return false;
        }
        match (&self.keys, Keys::from_key(key, modifiers)) {
            (Some(mine), Some(pressed)) => *mine == pressed,
            _ => false,
        }
    }
}

/// Parse and refuse.
fn check(keys: &str) -> Result<Keys, Refusal> {
    let k = Keys::parse(keys).ok_or_else(|| Refusal::Unparsable(keys.to_string()))?;
    if !k.is_complete() {
        return Err(Refusal::Incomplete(k));
    }
    if k.logo {
        return Err(Refusal::Desktop(k));
    }
    if k.is_reserved() {
        return Err(Refusal::System(k));
    }
    Ok(k)
}

/// Every shortcut of an app. Build with [`Shortcuts::new`]; return it from
/// `App::shortcuts`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shortcuts<M> {
    items: Vec<Shortcut<M>>,
}

impl<M> Default for Shortcuts<M> {
    fn default() -> Self {
        Shortcuts { items: Vec::new() }
    }
}

impl<M> Shortcuts<M> {
    /// The map. Panics in debug builds when two shortcuts share their keys.
    pub fn new(items: impl IntoIterator<Item = Shortcut<M>>) -> Shortcuts<M> {
        let map = Shortcuts { items: items.into_iter().collect() };
        debug_assert!(
            map.conflicts().is_empty(),
            "shortcuts in conflict: {}",
            map.conflicts().iter().map(|(k, a, b)| format!("{k} (#{a} and #{b})")).collect::<Vec<_>>().join(", ")
        );
        map
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
    pub fn len(&self) -> usize {
        self.items.len()
    }
    pub fn iter(&self) -> impl Iterator<Item = &Shortcut<M>> {
        self.items.iter()
    }

    /// Pairs of shortcuts on the same keys, as `(keys, first index, second index)`.
    pub fn conflicts(&self) -> Vec<(Keys, usize, usize)> {
        let mut out = Vec::new();
        for (a, x) in self.items.iter().enumerate() {
            let Some(kx) = &x.keys else { continue };
            for (b, y) in self.items.iter().enumerate().skip(a + 1) {
                if y.keys.as_ref() == Some(kx) {
                    out.push((kx.clone(), a, b));
                }
            }
        }
        out
    }

    /// The message of the shortcut a key press matches, if any. `captured`:
    /// a widget consumed the press (only global shortcuts fire then).
    pub fn dispatch(&self, key: &Key, modifiers: Modifiers, captured: bool) -> Option<&M> {
        self.items.iter().find(|s| s.matches(key, modifiers, captured)).map(|s| &s.message)
    }

    /// The shortcut that sends `message` (a menu item showing its keys).
    pub fn for_message(&self, message: &M) -> Option<&Shortcut<M>>
    where
        M: PartialEq,
    {
        self.items.iter().find(|s| s.message == *message && s.keys.is_some())
    }

    /// The key names for `message`, for `menu_item(..).shortcut(..)` and
    /// `tip(..).shortcut(..)`; empty when there is none.
    pub fn keys_for(&self, message: &M) -> Vec<String>
    where
        M: PartialEq,
    {
        self.for_message(message).and_then(|s| s.keys.as_ref()).map(Keys::keys).unwrap_or_default()
    }
}

impl<M> IntoIterator for Shortcuts<M> {
    type Item = Shortcut<M>;
    type IntoIter = std::vec::IntoIter<Shortcut<M>>;
    fn into_iter(self) -> Self::IntoIter {
        self.items.into_iter()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_press_an_overlay_spent_is_taken_once() {
        // another test may be spending at the same time: count our own
        let before = (0..64).filter(|_| take_spent()).count();
        spend();
        spend();
        let taken = (0..64).filter(|_| take_spent()).count();
        assert_eq!(taken, 2, "two presses spent, two taken, none after ({before} were pending)");
    }

    use super::*;
    use iced::keyboard::key::Named;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Msg {
        Find,
        New,
        Quit,
        Trash,
    }

    fn map() -> Shortcuts<Msg> {
        Shortcuts::new([
            Shortcut::new("Ctrl+F", Msg::Find).label("Find"),
            Shortcut::new("Ctrl+Shift+N", Msg::New),
            Shortcut::new("Ctrl+Q", Msg::Quit).global(),
            Shortcut::new("Delete", Msg::Trash),
        ])
    }

    fn chr(c: &str) -> Key {
        Key::Character(c.into())
    }

    #[test]
    fn parses_and_shows_as_caps() {
        let s = Shortcut::new("ctrl+shift+n", Msg::New).label("New window");
        assert_eq!(s.keys().map(Keys::keys), Some(vec!["Ctrl".into(), "Shift".into(), "N".into()]));
        assert_eq!(s.label_text(), Some("New window"));
        assert!(!s.is_global());
        assert_eq!(Shortcut::new("Delete", Msg::Trash).keys().unwrap().to_string(), "Delete");
    }

    #[test]
    fn dispatches_exact_modifiers_only() {
        let m = map();
        assert_eq!(m.dispatch(&chr("f"), Modifiers::CTRL, false), Some(&Msg::Find));
        assert_eq!(m.dispatch(&chr("F"), Modifiers::CTRL, false), Some(&Msg::Find), "case does not matter");
        assert_eq!(m.dispatch(&chr("f"), Modifiers::CTRL | Modifiers::SHIFT, false), None, "Shift is another shortcut");
        assert_eq!(m.dispatch(&chr("N"), Modifiers::CTRL | Modifiers::SHIFT, false), Some(&Msg::New));
        assert_eq!(m.dispatch(&chr("n"), Modifiers::CTRL, false), None);
        assert_eq!(m.dispatch(&Key::Named(Named::Delete), Modifiers::empty(), false), Some(&Msg::Trash));
        assert_eq!(m.dispatch(&Key::Named(Named::Control), Modifiers::CTRL, false), None, "a bare modifier");
    }

    #[test]
    fn a_consumed_key_only_reaches_global_shortcuts() {
        let m = map();
        assert_eq!(m.dispatch(&chr("f"), Modifiers::CTRL, true), None, "the text field keeps Ctrl+F");
        assert_eq!(m.dispatch(&chr("q"), Modifiers::CTRL, true), Some(&Msg::Quit), "Ctrl+Q works anyway");
        assert_eq!(m.dispatch(&Key::Named(Named::Delete), Modifiers::empty(), true), None, "Delete deletes text");
    }

    #[test]
    fn refuses_the_desktops_and_the_systems_keys() {
        assert!(matches!(Shortcut::try_new("Super+Q", Msg::Quit), Err((Refusal::Desktop(_), Msg::Quit))));
        assert!(matches!(Shortcut::try_new("Ctrl+Alt+Delete", Msg::Quit), Err((Refusal::System(_), _))));
        assert!(matches!(Shortcut::try_new("Ctrl+Alt+F2", Msg::Quit), Err((Refusal::System(_), _))));
        assert!(matches!(Shortcut::try_new("Ctrl+Shift", Msg::Quit), Err((Refusal::Incomplete(_), _))));
        assert!(matches!(Shortcut::try_new("", Msg::Quit), Err((Refusal::Unparsable(_), _))));
        assert!(matches!(Shortcut::try_new("Ctrl+Frobnicate+F", Msg::Quit), Err((Refusal::Unparsable(_), _))));
        assert!(Shortcut::try_new("Ctrl+Alt+T", Msg::Quit).is_ok(), "Ctrl+Alt with a letter is fine");
        assert!(Shortcut::try_new("Esc", Msg::Quit).is_ok());
        assert_eq!(
            Refusal::Desktop(Keys::parse("Super+Q").unwrap()).to_string(),
            "Super+Q uses Super, which belongs to the desktop"
        );
    }

    #[test]
    #[cfg_attr(debug_assertions, should_panic(expected = "shortcut refused"))]
    fn new_panics_on_a_refused_shortcut_in_debug() {
        let s = Shortcut::new("Super+Q", Msg::Quit);
        // release: inert
        assert!(s.keys().is_none());
        assert!(s.kbd() == kbd(Vec::<String>::new()));
    }

    #[test]
    fn conflicts_are_listed() {
        let items = vec![
            Shortcut::new("Ctrl+F", Msg::Find),
            Shortcut::new("Ctrl+N", Msg::New),
            Shortcut::new("Ctrl+F", Msg::Quit),
        ];
        let m = Shortcuts { items };
        let c = m.conflicts();
        assert_eq!(c.len(), 1);
        assert_eq!((c[0].1, c[0].2), (0, 2));
        assert_eq!(c[0].0.to_string(), "Ctrl+F");
        assert!(map().conflicts().is_empty());
    }

    #[test]
    #[cfg_attr(debug_assertions, should_panic(expected = "shortcuts in conflict"))]
    fn new_panics_on_conflicts_in_debug() {
        let _ = Shortcuts::new([Shortcut::new("Ctrl+F", Msg::Find), Shortcut::new("Ctrl+F", Msg::Quit)]);
    }

    #[test]
    fn menus_find_the_keys_for_a_message() {
        let m = map();
        assert_eq!(m.keys_for(&Msg::New), vec!["Ctrl", "Shift", "N"]);
        assert!(m.keys_for(&Msg::Trash).len() == 1);
        assert_eq!(m.for_message(&Msg::Quit).map(|s| s.is_global()), Some(true));
        assert_eq!(m.len(), 4);
        assert!(!m.is_empty());
        assert!(Shortcuts::<Msg>::default().is_empty());
        assert_eq!(m.into_iter().count(), 4);
    }
}
