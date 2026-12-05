//! Selection: which items of a list, grid or table are selected, where the
//! keyboard cursor is, and how clicks and keys change that. Pure logic — no
//! widget, no messages — so every app selects the same way and tests need no
//! renderer.
//!
//! ```ignore
//! use ewe::selection::{Pick, Selection};
//! struct Files { items: Vec<Entry>, sel: Selection }
//! // view
//! virtual_list(self.items.len(), |i| row(&self.items[i]).selected(self.sel.is_selected(i)))
//!     .selection(&self.sel)
//!     .on_select(Msg::Pick)
//!     .on_activate(Msg::Open)
//! // update
//! Msg::Pick(pick) => { self.sel.apply(pick); }
//! ```
//!
//! The rules are the desktop's: a click selects one item; Ctrl+click toggles
//! it; Shift+click selects from the anchor to it (Ctrl+Shift+click adds that
//! range); the arrows move the cursor and select it; Shift+arrows extend the
//! range from the anchor; Ctrl+arrows move the cursor alone; Space toggles the
//! item under the cursor; Ctrl+A selects everything. A [`Mode::Single`]
//! selection keeps at most one item: Shift selects like a plain click and Ctrl
//! only ever toggles the one item.
//!
//! Two indices matter besides the set: the **anchor**, where a range starts
//! (the last plain or Ctrl click), and the **focus**, the item the keyboard
//! cursor is on (the list draws the ring on it). The widgets report what
//! happened as a [`Pick`]; [`Selection::apply`] does the rest.

use std::collections::BTreeSet;
use std::ops::RangeInclusive;

pub use iced::keyboard::Modifiers;

/// How many items may be selected at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    /// One item at most (a settings list, a picker).
    Single,
    /// Any number (files, messages, packages).
    #[default]
    Multi,
}

/// What a list reports when the person picks: the widget's half of the
/// contract, the [`Selection`]'s [`apply`](Selection::apply) is the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    /// A pointer press on item `index` with these modifiers held.
    Click(usize, Modifiers),
    /// The keyboard cursor moved to `index` (arrows, Page Up/Down, Home, End).
    Move(usize, Modifiers),
    /// Space on the item under the cursor: toggle it.
    Toggle,
    /// Ctrl+A over a list of this many items.
    All(usize),
}

/// The selected items, the anchor and the keyboard focus.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Selection {
    mode: Mode,
    items: BTreeSet<usize>,
    anchor: Option<usize>,
    focus: Option<usize>,
}

impl Selection {
    /// An empty selection of this mode.
    pub fn new(mode: Mode) -> Selection {
        Selection { mode, ..Selection::default() }
    }
    /// An empty single selection.
    pub fn single() -> Selection {
        Selection::new(Mode::Single)
    }
    /// An empty multi selection.
    pub fn multi() -> Selection {
        Selection::new(Mode::Multi)
    }
    /// A selection with `index` selected and under the cursor.
    pub fn with(mode: Mode, index: usize) -> Selection {
        let mut s = Selection::new(mode);
        s.select_only(index);
        s
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    // -- reading -----------------------------------------------------------

    pub fn is_selected(&self, index: usize) -> bool {
        self.items.contains(&index)
    }
    /// The selected indices, ascending.
    pub fn selected(&self) -> impl Iterator<Item = usize> + '_ {
        self.items.iter().copied()
    }
    /// How many are selected.
    pub fn len(&self) -> usize {
        self.items.len()
    }
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
    /// The lowest selected index.
    pub fn first(&self) -> Option<usize> {
        self.items.first().copied()
    }
    /// The highest selected index.
    pub fn last(&self) -> Option<usize> {
        self.items.last().copied()
    }
    /// The one selected item, when exactly one is.
    pub fn only(&self) -> Option<usize> {
        if self.items.len() == 1 { self.first() } else { None }
    }
    /// The item under the keyboard cursor.
    pub fn focus(&self) -> Option<usize> {
        self.focus
    }
    /// Where a Shift range starts.
    pub fn anchor(&self) -> Option<usize> {
        self.anchor
    }

    // -- writing -----------------------------------------------------------

    /// Apply what a widget reported. Returns whether anything changed.
    pub fn apply(&mut self, pick: Pick) -> bool {
        let before = self.clone();
        match pick {
            Pick::Click(index, m) => self.click(index, m),
            Pick::Move(index, m) => self.navigate(index, m),
            Pick::Toggle => {
                if let Some(f) = self.focus {
                    self.toggle(f);
                }
            }
            Pick::All(len) => self.select_all(len),
        }
        *self != before
    }

    /// A pointer press on `index`: plain selects it alone, Ctrl toggles it,
    /// Shift selects the range from the anchor, Ctrl+Shift adds that range.
    pub fn click(&mut self, index: usize, modifiers: Modifiers) {
        let multi = self.mode == Mode::Multi;
        match (modifiers.shift() && multi, modifiers.control()) {
            (true, add) => self.extend_to(index, add),
            (false, true) => self.toggle(index),
            (false, false) => self.select_only(index),
        }
    }

    /// The keyboard cursor moved to `index`: plain selects it alone, Shift
    /// selects the range from the anchor, Ctrl moves the cursor only.
    pub fn navigate(&mut self, index: usize, modifiers: Modifiers) {
        let multi = self.mode == Mode::Multi;
        if modifiers.shift() && multi {
            self.extend_to(index, modifiers.control());
        } else if modifiers.control() {
            self.focus = Some(index);
        } else {
            self.select_only(index);
        }
    }

    /// Select `index` and nothing else; anchor and focus move to it.
    pub fn select_only(&mut self, index: usize) {
        self.items.clear();
        self.items.insert(index);
        self.anchor = Some(index);
        self.focus = Some(index);
    }

    /// Flip `index`; anchor and focus move to it. In single mode selecting
    /// another item replaces the one selected.
    pub fn toggle(&mut self, index: usize) {
        let on = !self.items.contains(&index);
        self.set(index, on);
    }

    /// Select or clear one item (a table's checkbox column); anchor and focus
    /// move to it.
    pub fn set(&mut self, index: usize, selected: bool) {
        if selected {
            if self.mode == Mode::Single {
                self.items.clear();
            }
            self.items.insert(index);
        } else {
            self.items.remove(&index);
        }
        self.anchor = Some(index);
        self.focus = Some(index);
    }

    /// Select everything from the anchor to `index` (the anchor stays; without
    /// one, `index` becomes it). `add` keeps what was selected outside the
    /// range (Ctrl+Shift), otherwise the range is the whole selection.
    pub fn extend_to(&mut self, index: usize, add: bool) {
        if self.mode == Mode::Single {
            self.select_only(index);
            return;
        }
        let anchor = self.anchor.unwrap_or(index);
        if !add {
            self.items.clear();
        }
        self.items.extend(span(anchor, index));
        self.anchor = Some(anchor);
        self.focus = Some(index);
    }

    /// Select every item of a list `len` long (Ctrl+A). Single mode keeps its
    /// one item. The cursor stays where it is (or goes to the first item).
    pub fn select_all(&mut self, len: usize) {
        if self.mode == Mode::Single || len == 0 {
            return;
        }
        self.items.extend(0..len);
        if self.anchor.is_none() {
            self.anchor = Some(0);
        }
        if self.focus.is_none() {
            self.focus = Some(0);
        }
    }

    /// Nothing selected; the cursor stays so the arrows continue from there.
    pub fn clear(&mut self) {
        self.items.clear();
        self.anchor = None;
    }

    /// Move the cursor without selecting (a search result, a hover-follows
    /// list).
    pub fn set_focus(&mut self, index: Option<usize>) {
        self.focus = index;
    }

    /// The list shrank to `len` items: forget what is beyond it and pull the
    /// cursor and anchor back inside (or clear them when the list is empty).
    pub fn truncate(&mut self, len: usize) {
        self.items.retain(|i| *i < len);
        let clamp = |i: Option<usize>| if len == 0 { None } else { i.map(|i| i.min(len - 1)) };
        self.focus = clamp(self.focus);
        self.anchor = clamp(self.anchor);
    }

    /// Items were removed at `index` (`count` of them): selected indices above
    /// shift down, the removed ones are forgotten, the cursor stays at `index`.
    pub fn remove(&mut self, index: usize, count: usize) {
        if count == 0 {
            return;
        }
        let end = index + count;
        let shift = |i: usize| {
            if i < index {
                Some(i)
            } else if i < end {
                None
            } else {
                Some(i - count)
            }
        };
        self.items = self.items.iter().filter_map(|i| shift(*i)).collect();
        let keep = |i: Option<usize>| {
            i.map(|i| {
                if i < index {
                    i
                } else if i < end {
                    index
                } else {
                    i - count
                }
            })
        };
        self.focus = keep(self.focus);
        self.anchor = keep(self.anchor);
    }

    /// Items were inserted at `index` (`count` of them): selected indices at or
    /// above shift up, the inserted ones are not selected.
    pub fn insert(&mut self, index: usize, count: usize) {
        if count == 0 {
            return;
        }
        let shift = |i: usize| if i < index { i } else { i + count };
        self.items = self.items.iter().map(|i| shift(*i)).collect();
        self.focus = self.focus.map(shift);
        self.anchor = self.anchor.map(shift);
    }
}

/// `a..=b` whichever way round they are.
fn span(a: usize, b: usize) -> RangeInclusive<usize> {
    a.min(b)..=a.max(b)
}

/// The next cursor position for a key in a list of `len` items, from the
/// current `focus` (none: the first key lands on the first or last item).
/// `page` is how many items fit in the viewport. Used by the virtual list and
/// grid, shared so a table behaves the same.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Next,
    Previous,
    /// A whole viewport down.
    PageDown,
    PageUp,
    First,
    Last,
    /// A row down in a grid of `columns` (the number is the grid's).
    Down(usize),
    Up(usize),
}

impl Step {
    pub fn target(self, focus: Option<usize>, len: usize, page: usize) -> Option<usize> {
        if len == 0 {
            return None;
        }
        let last = len - 1;
        let page = page.max(1);
        Some(match (self, focus) {
            (Step::First, _) | (Step::Next | Step::PageDown | Step::Down(_), None) => 0,
            (Step::Last, _) | (Step::Previous | Step::PageUp | Step::Up(_), None) => last,
            (Step::Next, Some(i)) => (i + 1).min(last),
            (Step::Previous, Some(i)) => i.saturating_sub(1),
            (Step::PageDown, Some(i)) => (i + page).min(last),
            (Step::PageUp, Some(i)) => i.saturating_sub(page),
            (Step::Down(cols), Some(i)) => {
                let cols = cols.max(1);
                if i + cols <= last { i + cols } else { i }
            }
            (Step::Up(cols), Some(i)) => {
                let cols = cols.max(1);
                if i >= cols { i - cols } else { i }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Modifiers = Modifiers::empty();
    const CTRL: Modifiers = Modifiers::CTRL;
    const SHIFT: Modifiers = Modifiers::SHIFT;
    const BOTH: Modifiers = Modifiers::CTRL.union(Modifiers::SHIFT);

    fn items(s: &Selection) -> Vec<usize> {
        s.selected().collect()
    }

    #[test]
    fn a_click_selects_one_and_sets_anchor_and_focus() {
        let mut s = Selection::multi();
        s.click(3, NONE);
        assert_eq!(items(&s), vec![3]);
        assert_eq!((s.anchor(), s.focus()), (Some(3), Some(3)));
        s.click(5, NONE);
        assert_eq!(items(&s), vec![5]);
        assert_eq!(s.only(), Some(5));
    }

    #[test]
    fn ctrl_click_toggles_and_moves_the_anchor() {
        let mut s = Selection::multi();
        s.click(1, NONE);
        s.click(4, CTRL);
        assert_eq!(items(&s), vec![1, 4]);
        assert_eq!(s.anchor(), Some(4));
        s.click(1, CTRL);
        assert_eq!(items(&s), vec![4]);
        assert_eq!(s.focus(), Some(1), "the cursor follows the click even when it clears");
        assert_eq!(s.only(), Some(4));
    }

    #[test]
    fn shift_click_selects_the_range_from_the_anchor_either_way() {
        let mut s = Selection::multi();
        s.click(5, NONE);
        s.click(8, SHIFT);
        assert_eq!(items(&s), vec![5, 6, 7, 8]);
        assert_eq!(s.anchor(), Some(5), "the anchor stays");
        s.click(2, SHIFT);
        assert_eq!(items(&s), vec![2, 3, 4, 5], "a new range replaces the old one");
        assert_eq!(s.focus(), Some(2));
    }

    #[test]
    fn ctrl_shift_click_adds_a_range() {
        let mut s = Selection::multi();
        s.click(0, NONE);
        s.click(1, SHIFT);
        s.click(5, CTRL);
        s.click(7, BOTH);
        assert_eq!(items(&s), vec![0, 1, 5, 6, 7]);
    }

    #[test]
    fn shift_without_an_anchor_starts_one() {
        let mut s = Selection::multi();
        s.click(4, SHIFT);
        assert_eq!(items(&s), vec![4]);
        assert_eq!(s.anchor(), Some(4));
    }

    #[test]
    fn arrows_select_shift_arrows_extend_ctrl_arrows_only_move() {
        let mut s = Selection::multi();
        s.navigate(2, NONE);
        assert_eq!(items(&s), vec![2]);
        s.navigate(3, SHIFT);
        s.navigate(4, SHIFT);
        assert_eq!(items(&s), vec![2, 3, 4]);
        s.navigate(1, SHIFT);
        assert_eq!(items(&s), vec![1, 2], "back past the anchor flips the range");
        s.navigate(6, CTRL);
        assert_eq!(items(&s), vec![1, 2], "Ctrl moves the cursor alone");
        assert_eq!(s.focus(), Some(6));
        assert!(s.apply(Pick::Toggle));
        assert_eq!(items(&s), vec![1, 2, 6], "Space toggles the item under the cursor");
    }

    #[test]
    fn select_all_and_clear() {
        let mut s = Selection::multi();
        s.click(2, NONE);
        assert!(s.apply(Pick::All(5)));
        assert_eq!(items(&s), vec![0, 1, 2, 3, 4]);
        assert_eq!(s.focus(), Some(2), "the cursor stays");
        assert!(!s.apply(Pick::All(5)), "already everything: nothing changed");
        s.clear();
        assert!(s.is_empty());
        assert_eq!(s.focus(), Some(2), "the cursor survives a clear");
        assert_eq!(s.anchor(), None);
        s.apply(Pick::All(0));
        assert!(s.is_empty());
        let mut empty = Selection::multi();
        empty.select_all(3);
        assert_eq!((empty.anchor(), empty.focus()), (Some(0), Some(0)));
    }

    #[test]
    fn single_mode_keeps_one_item() {
        let mut s = Selection::single();
        s.click(1, NONE);
        s.click(3, SHIFT);
        assert_eq!(items(&s), vec![3], "Shift selects like a click");
        s.click(5, CTRL);
        assert_eq!(items(&s), vec![5], "Ctrl on another item replaces");
        s.click(5, CTRL);
        assert!(s.is_empty(), "Ctrl on the selected item clears it");
        s.navigate(2, SHIFT);
        assert_eq!(items(&s), vec![2]);
        s.select_all(10);
        assert_eq!(items(&s), vec![2]);
        s.set(7, true);
        assert_eq!(items(&s), vec![7]);
    }

    #[test]
    fn with_and_set_for_tables() {
        let mut s = Selection::with(Mode::Multi, 2);
        s.set(0, true);
        s.set(2, false);
        assert_eq!(items(&s), vec![0]);
        assert_eq!(s.focus(), Some(2));
        assert_eq!(s.mode(), Mode::Multi);
    }

    #[test]
    fn truncate_remove_and_insert_follow_the_list() {
        let mut s = Selection::multi();
        s.click(2, NONE);
        s.click(6, BOTH);
        assert_eq!(items(&s), vec![2, 3, 4, 5, 6]);
        s.truncate(5);
        assert_eq!(items(&s), vec![2, 3, 4]);
        assert_eq!(s.focus(), Some(4));
        s.remove(3, 1);
        assert_eq!(items(&s), vec![2, 3], "4 slid down to 3; 3 was removed");
        assert_eq!(s.focus(), Some(3));
        s.insert(0, 2);
        assert_eq!(items(&s), vec![4, 5]);
        assert_eq!((s.anchor(), s.focus()), (Some(4), Some(5)));
        s.remove(4, 10);
        assert!(s.is_empty());
        assert_eq!(s.focus(), Some(4), "the cursor stays where the gap was");
        s.truncate(0);
        assert_eq!(s.focus(), None);
        s.remove(0, 0);
        s.insert(0, 0);
    }

    #[test]
    fn apply_reports_change() {
        let mut s = Selection::multi();
        assert!(s.apply(Pick::Click(1, NONE)));
        assert!(!s.apply(Pick::Click(1, NONE)));
        assert!(s.apply(Pick::Move(2, CTRL)));
        assert!(!s.apply(Pick::Move(2, CTRL)));
        let mut none = Selection::multi();
        assert!(!none.apply(Pick::Toggle), "no cursor: nothing to toggle");
    }

    #[test]
    fn steps_clamp_at_the_ends_and_enter_from_either_one() {
        assert_eq!(Step::Next.target(None, 10, 4), Some(0));
        assert_eq!(Step::Previous.target(None, 10, 4), Some(9));
        assert_eq!(Step::Next.target(Some(9), 10, 4), Some(9));
        assert_eq!(Step::Previous.target(Some(0), 10, 4), Some(0));
        assert_eq!(Step::PageDown.target(Some(3), 10, 4), Some(7));
        assert_eq!(Step::PageDown.target(Some(8), 10, 4), Some(9));
        assert_eq!(Step::PageUp.target(Some(3), 10, 4), Some(0));
        assert_eq!(Step::PageUp.target(Some(9), 10, 0), Some(8), "a page is at least one");
        assert_eq!(Step::First.target(Some(5), 10, 4), Some(0));
        assert_eq!(Step::Last.target(Some(5), 10, 4), Some(9));
        assert_eq!(Step::Next.target(Some(5), 0, 4), None);
        assert_eq!(Step::Down(3).target(Some(4), 10, 4), Some(7));
        assert_eq!(Step::Down(3).target(Some(8), 10, 4), Some(8), "no row below: stay");
        assert_eq!(Step::Up(3).target(Some(4), 10, 4), Some(1));
        assert_eq!(Step::Up(3).target(Some(1), 10, 4), Some(1));
        assert_eq!(Step::Down(0).target(Some(1), 10, 4), Some(2));
    }
}
