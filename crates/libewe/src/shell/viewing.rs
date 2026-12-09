//! Which surface is being **viewed** — its view built, laid out, updated or
//! drawn — on this thread right now.
//!
//! A shell that answers [`crate::shell::Shell::refresh`] with less than
//! everything has to know what each surface's view read, so it can say which
//! surfaces an update may have changed. It records a read against
//! [`surface`]: the surface the runtime is measuring, or the surface of the
//! window iced_exwlshell is building, updating or drawing. Layout happens
//! after `view` returns (a `responsive` builds its content there) and a
//! canvas reads at draw time, so the marker covers the whole of a window's
//! work, not only the call to `view`.
//!
//! [`generation`] changes whenever [`surface`] may have; a recorder polls it
//! (two cells) and resolves the surface only when it did.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use iced::window;

use super::SurfaceId;

/// The name of the surface the lock screen's windows are viewed as (they
/// are not in [`crate::shell::Shell::surfaces`]; the runtime refreshes them
/// on every update).
pub const LOCK: &str = "lock";

thread_local! {
    /// Surfaces being measured (a stack: a measurement never nests today,
    /// but a stack costs nothing).
    static MEASURING: RefCell<Vec<SurfaceId>> = const { RefCell::new(Vec::new()) };
    static MEASURE_GENERATION: Cell<u64> = const { Cell::new(0) };
    /// The runtime's windows, by iced window id.
    static WINDOWS: RefCell<HashMap<window::Id, SurfaceId>> = RefCell::new(HashMap::new());
}

/// The surface being viewed on this thread, if any.
pub fn surface() -> Option<SurfaceId> {
    if let Some(s) = MEASURING.with_borrow(|m| m.last().cloned()) {
        return Some(s);
    }
    let (window, _) = iced_exwlshell::redraw::current_window();
    WINDOWS.with_borrow(|w| w.get(&window?).cloned())
}

/// A number that changes whenever [`surface`] may have changed. Cheap: a
/// recorder reads it on every access and resolves the surface only when it
/// moved.
pub fn generation() -> u64 {
    let (_, g) = iced_exwlshell::redraw::current_window();
    g.wrapping_add(MEASURE_GENERATION.get())
}

/// Run `f` as the view of `surface` (what the runtime does to measure a
/// surface before it opens; tests and screenshots can too).
pub fn as_surface<R>(surface: &SurfaceId, f: impl FnOnce() -> R) -> R {
    MEASURING.with_borrow_mut(|m| m.push(surface.clone()));
    MEASURE_GENERATION.set(MEASURE_GENERATION.get().wrapping_add(1));
    let out = f();
    MEASURING.with_borrow_mut(|m| m.pop());
    MEASURE_GENERATION.set(MEASURE_GENERATION.get().wrapping_add(1));
    out
}

/// **The runtime**: which window shows which surface now.
pub(crate) fn set_windows(windows: impl IntoIterator<Item = (window::Id, SurfaceId)>) {
    WINDOWS.with_borrow_mut(|w| {
        w.clear();
        w.extend(windows);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_measurement_names_its_surface_and_moves_the_generation() {
        let g0 = generation();
        assert_eq!(surface(), None);
        let id = SurfaceId::new("quick-settings");
        as_surface(&id, || {
            assert_eq!(surface(), Some(id.clone()));
            assert_ne!(generation(), g0);
            let inner = SurfaceId::on("bar", crate::shell::OutputId(1));
            as_surface(&inner, || assert_eq!(surface(), Some(inner.clone())));
            assert_eq!(surface(), Some(id.clone()));
        });
        assert_eq!(surface(), None);
        assert_ne!(generation(), g0);
    }

    #[test]
    fn a_window_resolves_to_its_surface_only_while_registered() {
        let w = window::Id::unique();
        set_windows([(w, SurfaceId::new("dock"))]);
        // no window is current on this thread: nothing is being viewed
        assert_eq!(surface(), None);
        set_windows([]);
    }
}
