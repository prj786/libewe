//! ewe: which windows an update redraws.
//!
//! Upstream 0.21.4 shipped a `redraw_scope` that read each *message* before
//! it was applied and was never set by anyone. A shell knows what changed
//! only after its update ran, so the scope is now asked **once after every
//! batch of messages has been applied**
//! ([`crate::build_pattern::daemon::Daemon::redraw_scope`]), and it drives
//! two things: which windows get a refresh request (a redraw), and — since
//! user interfaces are built lazily ([`crate::user_interface::UserInterfaces`])
//! — which windows' views are rebuilt at all. A window outside the scope
//! keeps its last frame and its widget state; it is rebuilt the next time
//! something reaches it (an input event, a frame callback, a later scope).
//!
//! Without a scope every update redraws every window, as upstream did.
//!
//! The window whose user interface is being built, updated or drawn on this
//! thread is published through [`current_window`]: a shell that records what
//! its views read (to compute the scope) attributes a read to it.

use iced_core::window::Id;
use std::cell::Cell;
use std::fmt::Debug;

/// Which windows an update redraws.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Scope {
    /// Nothing changed on screen.
    #[default]
    None,
    /// These windows (unknown ids are ignored).
    Windows(Vec<Id>),
    /// Every window.
    All,
}

impl Scope {
    /// Both scopes together.
    pub fn merge(&mut self, other: Scope) {
        match (&mut *self, other) {
            (Scope::All, _) | (_, Scope::None) => {}
            (_, Scope::All) => *self = Scope::All,
            (Scope::None, w @ Scope::Windows(_)) => *self = w,
            (Scope::Windows(mine), Scope::Windows(theirs)) => {
                for id in theirs {
                    if !mine.contains(&id) {
                        mine.push(id);
                    }
                }
            }
        }
    }

    /// Whether `id` is in it.
    pub fn contains(&self, id: Id) -> bool {
        match self {
            Scope::None => false,
            Scope::All => true,
            Scope::Windows(w) => w.contains(&id),
        }
    }
}

type ScopeFn = dyn Fn() -> Scope;

/// The daemon's redraw policy: a scope function, or none (redraw everything).
pub(crate) struct Policy {
    scope: Option<Box<ScopeFn>>,
}

impl Policy {
    pub(crate) fn new(scope: impl Fn() -> Scope + 'static) -> Self {
        Self { scope: Some(Box::new(scope)) }
    }

    /// Which windows the update that just ran redraws.
    pub(crate) fn scope(&self) -> Scope {
        match self.scope.as_ref() {
            Some(scope) => scope(),
            None => Scope::All,
        }
    }
}

impl Default for Policy {
    fn default() -> Self {
        Self { scope: None }
    }
}

impl Debug for Policy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Policy").field("scoped", &self.scope.is_some()).finish()
    }
}

thread_local! {
    /// The window whose user interface is being built, updated or drawn, and
    /// a generation that changes whenever that does.
    static CURRENT: Cell<(Option<Id>, u64)> = const { Cell::new((None, 0)) };
}

/// The window whose user interface is being built (its view and layout),
/// updated (events) or drawn on this thread right now, with a generation
/// that changes every time the window does — cheap to poll, so a reader can
/// cache what it derives from the id.
pub fn current_window() -> (Option<Id>, u64) {
    CURRENT.get()
}

/// Run `f` with `id` as the current window.
pub(crate) fn with_window<R>(id: Id, f: impl FnOnce() -> R) -> R {
    let _current = enter(id);
    f()
}

/// `id` is the current window until the guard drops.
pub(crate) fn enter(id: Id) -> Current {
    let (previous, generation) = CURRENT.get();
    CURRENT.set((Some(id), generation.wrapping_add(1)));
    Current { previous }
}

/// The window that was current before [`enter`]; restored on drop.
pub(crate) struct Current {
    previous: Option<Id>,
}

impl Drop for Current {
    fn drop(&mut self) {
        let (_, generation) = CURRENT.get();
        CURRENT.set((self.previous, generation.wrapping_add(1)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scopes_merge_upwards() {
        let a = Id::unique();
        let b = Id::unique();
        let mut s = Scope::None;
        s.merge(Scope::Windows(vec![a]));
        s.merge(Scope::Windows(vec![a, b]));
        assert_eq!(s, Scope::Windows(vec![a, b]));
        assert!(s.contains(b));
        s.merge(Scope::None);
        assert_eq!(s, Scope::Windows(vec![a, b]));
        s.merge(Scope::All);
        assert_eq!(s, Scope::All);
        s.merge(Scope::Windows(vec![a]));
        assert_eq!(s, Scope::All);
    }

    #[test]
    fn the_current_window_is_scoped_and_nests() {
        let a = Id::unique();
        let b = Id::unique();
        let (none, g0) = current_window();
        assert_eq!(none, None);
        with_window(a, || {
            let (w, g1) = current_window();
            assert_eq!((w, g1 != g0), (Some(a), true));
            with_window(b, || assert_eq!(current_window().0, Some(b)));
            assert_eq!(current_window().0, Some(a));
        });
        let (w, g2) = current_window();
        assert_eq!((w, g2 != g0), (None, true));
    }
}
