use iced_core::{Clipboard, renderer::Style, widget::Operation};
use iced_core::{Event, Point, Size, event::Status, mouse::Cursor, window::Id};
use iced_program::{Instance, Program};
use iced_runtime::{
    UserInterface as IcedUserInterface,
    user_interface::{Cache, State},
};
use std::{collections::HashMap, mem, slice};

use crate::gesture;

pub(crate) trait UserInterfaceReclaim<Message, Theme, Renderer> {
    fn reclaim(&mut self, ui: IcedUserInterface<'static, Message, Theme, Renderer>);
}

/// Provide a guard to hold the ui and prevent leaking the reference to the application. A user can hold this guard without querying from map each time.
/// When this guard is dropped, it will return the ui to the manager if it is not taken.
pub(crate) struct UserInterfaceMutGuard<'a, Message, Theme, Renderer, Reclaim>
where
    Reclaim: UserInterfaceReclaim<Message, Theme, Renderer>,
{
    reclaim: Reclaim,
    /// Building 'static IcedUserInterface will draw nothing, so we should use the safe lifetime as
    /// application.
    ui: Option<IcedUserInterface<'a, Message, Theme, Renderer>>,
}

impl<'a, Message, Theme, Renderer, Reclaim> UserInterfaceMutGuard<'a, Message, Theme, Renderer, Reclaim>
where
    Renderer: iced_core::Renderer,
    Reclaim: UserInterfaceReclaim<Message, Theme, Renderer>,
{
    fn take(&mut self) -> IcedUserInterface<'a, Message, Theme, Renderer> {
        self.ui.take().expect("ui is taken")
    }

    pub fn draw(&mut self, renderer: &mut Renderer, theme: &Theme, style: &Style, cursor: Cursor) {
        let mut ui = self.take();
        ui.draw(renderer, theme, style, cursor);
        self.ui = Some(ui);
    }

    #[allow(unused)]
    pub fn into_cache(mut self) -> Cache {
        self.take().into_cache()
    }

    pub fn operate(&mut self, renderer: &Renderer, operation: &mut dyn Operation<()>) {
        let mut ui = self.take();
        ui.operate(renderer, operation);
        self.ui = Some(ui);
    }

    pub fn relayout(mut self, bounds: Size, renderer: &mut Renderer) -> Self {
        let ui = self.take().relayout(bounds, renderer);
        self.ui = Some(ui);
        self
    }

    pub fn update(
        &mut self,
        events: &[Event],
        cursor: Cursor,
        renderer: &mut Renderer,
        clipboard: &mut dyn Clipboard,
        messages: &mut Vec<Message>,
    ) -> (State, Vec<Status>) {
        let mut ui = self.take();
        let res = ui.update(events, cursor, renderer, clipboard, messages);
        self.ui = Some(ui);
        res
    }

    /// Like [`Self::update`], but takes [`Input`]s. While handling a scroll,
    /// [`gesture::current`] returns its frame. Gestures go to the [`gesture::GestureReceiver`]
    /// tracked by `owners`.
    ///
    /// Returns the statuses of the events in order, and whether a gesture was received.
    pub fn update_with_gestures(
        &mut self,
        inputs: &[Input],
        owners: &mut gesture::Owners,
        cursor: Cursor,
        renderer: &mut Renderer,
        clipboard: &mut dyn Clipboard,
        messages: &mut Vec<Message>,
    ) -> (State, Vec<Status>, bool) {
        let mut ui = self.take();
        let mut result: Option<(State, Vec<Status>)> = None;
        let mut gesture_delivered = false;
        let mut plain = Vec::new();
        let mut update = |ui: &mut IcedUserInterface<'a, _, _, _>,
                          renderer: &mut Renderer,
                          events: &[Event],
                          frame: Option<gesture::Frame>,
                          result: &mut Option<(State, Vec<Status>)>| {
            let ((state, statuses), claim) =
                gesture::with_current(frame, || ui.update(events, cursor, renderer, clipboard, messages));
            *result = Some(match result.take() {
                None => (state, statuses),
                Some((earlier, mut all_statuses)) => {
                    all_statuses.extend(statuses);
                    (merge_states(earlier, state), all_statuses)
                }
            });
            claim
        };
        for input in inputs {
            match input {
                Input::Event(event, None) => plain.push(event.clone()),
                Input::Event(event, Some(frame)) => {
                    if !plain.is_empty() {
                        update(&mut ui, renderer, &mem::take(&mut plain), None, &mut result);
                    }
                    owners.scroll = update(&mut ui, renderer, slice::from_ref(event), Some(*frame), &mut result);
                }
                Input::Gesture(gesture, position) => {
                    if !plain.is_empty() {
                        update(&mut ui, renderer, &mem::take(&mut plain), None, &mut result);
                    }
                    gesture_delivered |= owners.deliver(*gesture, *position, |operation| {
                        ui.operate(renderer, operation);
                    });
                }
            }
        }
        if !plain.is_empty() || result.is_none() {
            update(&mut ui, renderer, &plain, None, &mut result);
        }
        self.ui = Some(ui);
        let (state, statuses) = result.expect("update ran at least once");
        (state, statuses, gesture_delivered)
    }
}

/// An input queued for a window's user interface.
#[derive(Debug, Clone)]
pub(crate) enum Input {
    /// An event, with its scroll frame if it is a scroll.
    Event(Event, Option<gesture::Frame>),
    /// A touchpad gesture, with the cursor position when it arrived.
    Gesture(gesture::Gesture, Option<Point>),
}

/// Merges the states of two consecutive updates the way iced merges them within one batch.
fn merge_states(earlier: State, later: State) -> State {
    match (earlier, later) {
        (State::Outdated, _) | (_, State::Outdated) => State::Outdated,
        (
            State::Updated {
                redraw_request: earlier_redraw,
                input_method: mut merged_input_method,
                has_layout_changed: earlier_layout_changed,
                ..
            },
            State::Updated { mouse_interaction, redraw_request, input_method, has_layout_changed },
        ) => {
            merged_input_method.merge(&input_method);
            State::Updated {
                mouse_interaction,
                redraw_request: earlier_redraw.min(redraw_request),
                input_method: merged_input_method,
                has_layout_changed: earlier_layout_changed || has_layout_changed,
            }
        }
    }
}

impl<Message, Theme, Renderer, Reclaim> Drop for UserInterfaceMutGuard<'_, Message, Theme, Renderer, Reclaim>
where
    Reclaim: UserInterfaceReclaim<Message, Theme, Renderer>,
{
    fn drop(&mut self) {
        if let Some(ui) = self.ui.take() {
            // SAFETY There is no public api to change ui. It always refers to application.
            let ui: IcedUserInterface<'static, _, _, _> = unsafe { mem::transmute(ui) };
            self.reclaim.reclaim(ui);
        }
    }
}

/// ewe: a window's user interface, built or waiting to be.
///
/// Every user interface borrows the application's state (a view is built
/// from `&State`), so **no user interface may outlive an update**: before
/// `update` runs, every built one goes back to its cache (the widget tree's
/// state) — [`UserInterfaces::update_application`] does both. Upstream then
/// rebuilt every window's view at once; here a view is rebuilt only when
/// something reaches its window — a refresh (a draw), an input event, an
/// operation — so the windows an update left alone cost nothing
/// ([`crate::redraw`]).
enum Slot<P: Program> {
    Built(IcedUserInterface<'static, P::Message, P::Theme, P::Renderer>),
    Cached(Cache),
}

pub struct UserInterfaces<P: Program> {
    // SAFETY application will only be dropped after all uis are dropped. And we won't
    // allow publicly access to IcedUserInterface<'static, A::Message, A::Theme, A::Renderer>, so
    // reference to application won't be leaked to public.
    uis: HashMap<Id, Slot<P>>,
    application: Instance<P>,
}

impl<P: Program> UserInterfaces<P>
where
    P: Program + 'static,
{
    pub fn new(application: Instance<P>) -> Self {
        Self { uis: HashMap::new(), application }
    }

    pub fn application(&self) -> &Instance<P> {
        &self.application
    }

    /// Change the application: every built user interface goes back to its
    /// cache first (they borrow the application's state), then `f` runs
    /// with the application. Views are rebuilt on demand afterwards
    /// ([`UserInterfaces::ui_mut`]).
    pub fn update_application<R>(&mut self, f: impl FnOnce(&mut Instance<P>) -> R) -> R {
        self.invalidate_all();
        f(&mut self.application)
    }

    /// Every built user interface back to its cache.
    pub fn invalidate_all(&mut self) {
        for slot in self.uis.values_mut() {
            if let Slot::Built(_) = slot {
                let Slot::Built(ui) = mem::replace(slot, Slot::Cached(Cache::default())) else { unreachable!() };
                *slot = Slot::Cached(ui.into_cache());
            }
        }
    }

    /// One window's user interface back to its cache: its view is built
    /// again the next time it is needed.
    pub fn invalidate(&mut self, id: &Id) {
        if let Some(slot) = self.uis.get_mut(id)
            && let Slot::Built(_) = slot
        {
            let Slot::Built(ui) = mem::replace(slot, Slot::Cached(Cache::default())) else { unreachable!() };
            *slot = Slot::Cached(ui.into_cache());
        }
    }

    /// A new window, whose view is built when it is first needed.
    pub fn add(&mut self, id: Id, cache: Cache) {
        self.uis.insert(id, Slot::Cached(cache));
    }

    /// A window is gone.
    pub fn remove(&mut self, id: &Id) -> Option<Cache> {
        self.uis.remove(id).map(|slot| match slot {
            Slot::Built(ui) => ui.into_cache(),
            Slot::Cached(cache) => cache,
        })
    }

    /// Whether the window's view is built now (not waiting on its cache).
    pub fn is_built(&self, id: &Id) -> bool {
        matches!(self.uis.get(id), Some(Slot::Built(_)))
    }

    /// The window's user interface, built now from its cache if it was not
    /// (`renderer` and `size` are the window's). `None` for a window this
    /// does not know.
    #[allow(clippy::type_complexity)]
    pub fn ui_mut(
        &mut self,
        id: &Id,
        renderer: &mut P::Renderer,
        size: Size,
    ) -> Option<UserInterfaceMutGuard<'static, P::Message, P::Theme, P::Renderer, (&mut Self, Id)>> {
        let ui = match self.uis.remove(id)? {
            Slot::Built(ui) => ui,
            Slot::Cached(cache) => self.build(*id, cache, renderer, size),
        };
        Some(UserInterfaceMutGuard { reclaim: (self, *id), ui: Some(ui) })
    }

    fn build(
        &mut self,
        id: Id,
        cache: Cache,
        renderer: &mut P::Renderer,
        size: Size,
    ) -> IcedUserInterface<'static, P::Message, P::Theme, P::Renderer> {
        let t0 = std::time::Instant::now();
        let ui = crate::redraw::with_window(id, || {
            let view_span = iced_debug::view(id);
            let view = self.application.view(id);
            view_span.finish();

            let layout_span = iced_debug::layout(id);
            let ui = IcedUserInterface::build(view, size, cache, renderer);
            layout_span.finish();
            ui
        });
        // ewe: the frame trace (`EWE_SHELL_TRACE=frames`): one line per view
        // built (and laid out), with what it cost
        if exwlshellev::frames_traced() {
            eprintln!(
                "{{\"frame\":\"build\",\"t\":{:.3},\"win\":\"{:?}\",\"ms\":{:.2}}}",
                exwlshellev::trace_now(),
                id,
                t0.elapsed().as_secs_f64() * 1000.0,
            );
        }
        // SAFETY ui won't outlive application: every slot goes back to its
        // cache before the application changes (`update_application`).
        unsafe { mem::transmute(ui) }
    }
}

impl<P: Program> Drop for UserInterfaces<P> {
    fn drop(&mut self) {
        // SAFETY drop all references of application before dropping application
        self.uis.clear();
    }
}

impl<P: Program> UserInterfaceReclaim<P::Message, P::Theme, P::Renderer> for (&mut UserInterfaces<P>, Id) {
    fn reclaim(&mut self, ui: IcedUserInterface<'static, P::Message, P::Theme, P::Renderer>) {
        self.0.uis.insert(self.1, Slot::Built(ui));
    }
}
