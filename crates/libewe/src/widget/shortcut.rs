//! Shortcut recorder (`ShortcutRecorder` card) and the [`Shortcut`] it records.
//!
//! ```ignore
//! use ewe::widget::{Shortcut, shortcut_recorder};
//! shortcut_recorder(self.launcher.as_ref())
//!     .default_value(Shortcut::parse("Super+Space"))
//!     .recording(self.recording == Some(Action::Launcher))
//!     .held(self.held.clone())
//!     .on_start(Msg::Record(Action::Launcher))
//!     .on_record(|s| Msg::Recorded(Action::Launcher, s))
//!     .on_held(Msg::Held)
//!     .on_cancel(Msg::StopRecording)
//!     .on_clear(Msg::Clear(Action::Launcher))
//!     .on_reset(Msg::Reset(Action::Launcher))
//!     .conflict_maybe(self.conflict_for(Action::Launcher))   // "Lock screen"
//! ```
//!
//! Click starts recording (the app sets `recording`); while recording the
//! recorder takes every key: the first combination with a non-modifier key is
//! sent with `on_record`, Esc cancels, Backspace clears, modifiers held so far
//! come with `on_held`. Combinations the system reserves are not recorded.

use std::fmt;

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Shell, mouse, overlay, renderer};
use iced::keyboard::{self, Key, Modifiers, key::Named};
use iced::widget::{container, row, text};
use iced::{Alignment, Event, Length, Padding, Pixels, Rectangle, Shadow, Size, Vector};

use super::button::{ControlSize, icon_button};
use super::field::field;
use super::input::{Look, frame};
use super::ellipsis::ellipsis;
use crate::focus::{Ring, focusable};
use crate::theme::{self, Container, Text as TextClass, Theme, bg, color, outline};
use crate::typography::Type;
use crate::{Element, font};

type Renderer = iced::Renderer;

// ---------------------------------------------------------------------------
// Shortcut
// ---------------------------------------------------------------------------

/// A key combination as people see it: modifiers in the order Super, Ctrl,
/// Alt, Shift (Kbd card), then one key ("S", "Space", "F5", "←").
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct Shortcut {
    pub logo: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    /// The non-modifier key; `None` while only modifiers are held.
    pub key: Option<String>,
}

impl Shortcut {
    /// Just a key.
    pub fn key(name: impl Into<String>) -> Shortcut {
        Shortcut { key: Some(name.into()), ..Shortcut::default() }
    }

    /// The modifiers of an iced event, without a key.
    pub fn modifiers(m: Modifiers) -> Shortcut {
        Shortcut { logo: m.logo(), ctrl: m.control(), alt: m.alt(), shift: m.shift(), key: None }
    }

    /// The key names in display order: `["Super", "Shift", "S"]`.
    pub fn keys(&self) -> Vec<String> {
        let mut keys: Vec<String> = [(self.logo, "Super"), (self.ctrl, "Ctrl"), (self.alt, "Alt"), (self.shift, "Shift")]
            .iter()
            .filter(|(on, _)| *on)
            .map(|(_, n)| (*n).to_string())
            .collect();
        keys.extend(self.key.clone());
        keys
    }

    /// Whether there is a non-modifier key (a complete shortcut).
    pub fn is_complete(&self) -> bool {
        self.key.is_some()
    }

    /// Whether nothing is held at all.
    pub fn is_empty(&self) -> bool {
        !self.logo && !self.ctrl && !self.alt && !self.shift && self.key.is_none()
    }

    /// Combinations the system keeps for itself: Ctrl+Alt+Delete,
    /// Ctrl+Alt+Backspace and the Ctrl+Alt+F-keys that switch consoles.
    pub fn is_reserved(&self) -> bool {
        let Some(k) = self.key.as_deref() else { return false };
        let console = k.strip_prefix('F').and_then(|n| n.parse::<u8>().ok()).is_some_and(|n| (1..=12).contains(&n));
        self.ctrl && self.alt && (k == "Delete" || k == "Backspace" || console)
    }

    /// Parse "Super+Shift+S" (modifier names in any case and order; also
    /// "Logo", "Meta", "Win", "Control"). `None` when empty or a part is unknown.
    pub fn parse(s: &str) -> Option<Shortcut> {
        let mut out = Shortcut::default();
        let parts: Vec<&str> = s.split('+').map(str::trim).collect();
        if parts.iter().any(|p| p.is_empty()) {
            // "Ctrl++" means the plus key
            return Self::parse_plus(s);
        }
        for p in parts {
            match p.to_ascii_lowercase().as_str() {
                "super" | "logo" | "meta" | "win" | "mod" => out.logo = true,
                "ctrl" | "control" => out.ctrl = true,
                "alt" => out.alt = true,
                "shift" => out.shift = true,
                _ if out.key.is_none() => out.key = Some(normalize_key(p)),
                _ => return None,
            }
        }
        (!out.is_empty()).then_some(out)
    }

    fn parse_plus(s: &str) -> Option<Shortcut> {
        let head = s.trim().strip_suffix('+')?.trim_end().strip_suffix('+')?;
        let mut out = if head.is_empty() { Shortcut::default() } else { Shortcut::parse(head)? };
        if out.key.is_some() {
            return None;
        }
        out.key = Some("+".into());
        Some(out)
    }

    /// The shortcut an iced key press makes, or `None` for a bare modifier.
    pub fn from_key(key: &Key, modifiers: Modifiers) -> Option<Shortcut> {
        let name = key_name(key)?;
        Some(Shortcut { key: Some(name), ..Shortcut::modifiers(modifiers) })
    }
}

impl fmt::Display for Shortcut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.keys().join("+"))
    }
}

fn normalize_key(k: &str) -> String {
    let lower = k.to_ascii_lowercase();
    let named = match lower.as_str() {
        "space" => "Space",
        "esc" | "escape" => "Esc",
        "enter" | "return" => "Enter",
        "tab" => "Tab",
        "backspace" => "Backspace",
        "delete" | "del" => "Delete",
        "left" => "←",
        "right" => "→",
        "up" => "↑",
        "down" => "↓",
        "home" => "Home",
        "end" => "End",
        "pageup" | "page up" => "Page Up",
        "pagedown" | "page down" => "Page Down",
        "print" | "printscreen" => "Print",
        "insert" => "Insert",
        _ => "",
    };
    if !named.is_empty() {
        return named.to_string();
    }
    if k.chars().count() == 1 {
        return k.to_uppercase();
    }
    if let Some(n) = lower.strip_prefix('f').filter(|n| n.parse::<u8>().is_ok()) {
        return format!("F{n}");
    }
    k.to_string()
}

/// The display name of a non-modifier key (Kbd card: "Esc", "Space", "←", "A").
fn key_name(key: &Key) -> Option<String> {
    Some(match key {
        Key::Character(c) => c.to_uppercase(),
        Key::Named(n) => match n {
            Named::Shift | Named::Control | Named::Alt | Named::Super | Named::Meta | Named::Hyper
            | Named::AltGraph | Named::Fn | Named::FnLock | Named::CapsLock | Named::NumLock => return None,
            Named::Space => "Space".into(),
            Named::Escape => "Esc".into(),
            Named::Enter => "Enter".into(),
            Named::Tab => "Tab".into(),
            Named::Backspace => "Backspace".into(),
            Named::Delete => "Delete".into(),
            Named::Insert => "Insert".into(),
            Named::ArrowLeft => "←".into(),
            Named::ArrowRight => "→".into(),
            Named::ArrowUp => "↑".into(),
            Named::ArrowDown => "↓".into(),
            Named::Home => "Home".into(),
            Named::End => "End".into(),
            Named::PageUp => "Page Up".into(),
            Named::PageDown => "Page Down".into(),
            Named::PrintScreen => "Print".into(),
            // F1…F35 and the media keys keep iced's names
            other => format!("{other:?}"),
        },
        Key::Unidentified => return None,
    })
}

// ---------------------------------------------------------------------------
// Key caps (a private Kbd until the display branch's lands)
// ---------------------------------------------------------------------------

/// One key cap: `.ewe-kbd` — Geist Mono 11/16 weight 500, `surface-raised`,
/// 1px `border-strong` with a 2px bottom edge, `slight` radius.
pub(crate) fn keycap<'a, Message: 'a>(name: &str) -> Element<'a, Message> {
    let t = theme::tokens();
    let s = &t.size;
    let bw = t.shape.border_1;
    let label = text(name.to_string())
        .size(s.font_xs)
        .line_height(Pixels(s.line_s))
        .font(font::mono(iced::font::Weight::Medium))
        .wrapping(text::Wrapping::None);
    let cap = container(label)
        .padding(Padding::from([0.0, s.space_xs]))
        .height(s.line_s + 2.0 * bw)
        .center_y(s.line_s + 2.0 * bw)
        .class(Container::custom(|th: &Theme| {
            let t = th.tokens();
            let c = &t.color;
            container::Style {
                text_color: Some(color(c.text_secondary)),
                background: Some(bg(c.surface_raised)),
                border: outline(c.border_strong, t.shape.border_1, t.shape.slight),
                // the 2px bottom edge: the outline colour peeking out below
                shadow: Shadow {
                    color: color(c.border_strong),
                    offset: Vector::new(0.0, t.shape.border_2 - t.shape.border_1),
                    blur_radius: 0.0,
                },
                snap: true,
            }
        }));
    if name.chars().count() == 1 {
        // min-width: line-height-s + 3 × border
        cap.center_x(s.line_s + 3.0 * bw).into()
    } else {
        cap.into()
    }
}

/// Key caps joined by "+" in `text-muted` (`.ewe-kbd-combo`).
pub(crate) fn keycaps<'a, Message: 'a>(keys: &[String]) -> Element<'a, Message> {
    let t = theme::tokens();
    let s = &t.size;
    let mut r = row![].spacing(s.space_xs).align_y(Alignment::Center);
    for (i, k) in keys.iter().enumerate() {
        if i > 0 {
            r = r.push(
                text("+").size(s.font_xs).line_height(Pixels(s.line_xs)).font(font::SANS).class(TextClass::Muted),
            );
        }
        r = r.push(keycap(k));
    }
    r.into()
}

// ---------------------------------------------------------------------------
// The recorder
// ---------------------------------------------------------------------------

type ShortcutFn<'a, Message> = Box<dyn Fn(Shortcut) -> Message + 'a>;

/// A shortcut recorder. Build with [`shortcut_recorder`].
pub struct ShortcutRecorder<'a, Message> {
    value: Option<Shortcut>,
    default: Option<Shortcut>,
    held: Option<Shortcut>,
    recording: bool,
    conflict: Option<String>,
    disabled: bool,
    on_start: Option<Message>,
    on_record: Option<ShortcutFn<'a, Message>>,
    on_held: Option<ShortcutFn<'a, Message>>,
    on_cancel: Option<Message>,
    on_clear: Option<Message>,
    on_reset: Option<Message>,
    width: Option<Length>,
    label: Option<String>,
}

/// A recorder showing `value` ("Not set" when `None`).
pub fn shortcut_recorder<'a, Message>(value: Option<&Shortcut>) -> ShortcutRecorder<'a, Message> {
    ShortcutRecorder {
        value: value.cloned(),
        default: None,
        held: None,
        recording: false,
        conflict: None,
        disabled: false,
        on_start: None,
        on_record: None,
        on_held: None,
        on_cancel: None,
        on_clear: None,
        on_reset: None,
        width: None,
        label: None,
    }
}

impl<'a, Message: Clone + 'a> ShortcutRecorder<'a, Message> {
    /// The default, for the reset button.
    pub fn default_value(mut self, default: Option<Shortcut>) -> Self {
        self.default = default;
        self
    }
    /// Listening for keys: `focus-ring` outline, `accent-subtle` wash, a red dot.
    pub fn recording(mut self, recording: bool) -> Self {
        self.recording = recording;
        self
    }
    /// Modifiers held so far while recording (from `on_held`).
    pub fn held(mut self, held: Option<Shortcut>) -> Self {
        self.held = held;
        self
    }
    /// Already used by another action: a `danger` outline and
    /// "Already used by “{action}”. Press another shortcut."
    pub fn conflict(mut self, action: impl Into<String>) -> Self {
        self.conflict = Some(action.into());
        self
    }
    pub fn conflict_maybe(mut self, action: Option<String>) -> Self {
        self.conflict = action;
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    /// A click on the field: start recording.
    pub fn on_start(mut self, message: Message) -> Self {
        self.on_start = Some(message);
        self
    }
    /// The first complete, unreserved combination pressed while recording.
    pub fn on_record(mut self, f: impl Fn(Shortcut) -> Message + 'a) -> Self {
        self.on_record = Some(Box::new(f));
        self
    }
    /// Held modifiers changed while recording.
    pub fn on_held(mut self, f: impl Fn(Shortcut) -> Message + 'a) -> Self {
        self.on_held = Some(Box::new(f));
        self
    }
    /// Esc, or a click elsewhere, while recording.
    pub fn on_cancel(mut self, message: Message) -> Self {
        self.on_cancel = Some(message);
        self
    }
    /// The `x` button, and Backspace while recording.
    pub fn on_clear(mut self, message: Message) -> Self {
        self.on_clear = Some(message);
        self
    }
    /// The `rotate-ccw` button: back to the default.
    pub fn on_reset(mut self, message: Message) -> Self {
        self.on_reset = Some(message);
        self
    }
    /// At least 196px (7 × `control-md`).
    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.width = Some(width.into());
        self
    }
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
}

impl<'a, Message: Clone + 'a> From<ShortcutRecorder<'a, Message>> for Element<'a, Message> {
    fn from(r: ShortcutRecorder<'a, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let hint = |words: &str, class: TextClass| ellipsis(words).style(Type::Body).class(class).width(Length::Fill);
        let mut content = row![].spacing(s.space_s).align_y(Alignment::Center).width(Length::Fill);
        if r.recording && !r.disabled {
            let dot = container(iced::widget::space())
                .width(s.space_s)
                .height(s.space_s)
                .class(Container::custom(|th: &Theme| container::Style {
                    background: Some(bg(th.colors().danger)),
                    border: crate::theme::rounded(th.tokens().shape.full),
                    ..container::Style::default()
                }));
            content = content.push(dot);
            match r.held.as_ref().filter(|h| !h.is_empty()) {
                Some(h) => content = content.push(row![keycaps::<Message>(&h.keys())].width(Length::Fill)),
                None => content = content.push(hint("Press the new shortcut…", TextClass::Accent)),
            }
        } else {
            match &r.value {
                Some(v) => content = content.push(row![keycaps::<Message>(&v.keys())].width(Length::Fill)),
                None => {
                    content = content.push(hint(
                        "Not set",
                        if r.disabled { TextClass::Disabled } else { TextClass::Muted },
                    ))
                }
            }
        }
        if !r.disabled {
            match (&r.value, r.recording, &r.on_clear, &r.on_reset) {
                (Some(_), false, Some(clear), _) => {
                    content = content.push(icon_button("x", "Clear shortcut").size(ControlSize::Sm).on_press(clear.clone()))
                }
                (_, _, _, Some(reset)) if r.value.is_none() || r.recording => {
                    let differs = r.default.is_some() && r.default != r.value;
                    content = content.push(
                        icon_button("rotate-ccw", "Reset to default")
                            .size(ControlSize::Sm)
                            .on_press_maybe((differs || r.recording).then(|| reset.clone())),
                    )
                }
                _ => {}
            }
        }

        let mut boxed = frame(content, ControlSize::Md)
            .width(r.width.unwrap_or(Length::Fixed(7.0 * s.control_md)))
            .padding(Padding { top: 0.0, bottom: 0.0, left: s.space_s, right: s.space_xxs })
            .gap(s.space_s)
            .interaction(mouse::Interaction::Pointer)
            .look(Look {
                error: r.conflict.is_some(),
                disabled: r.disabled,
                active: r.recording && !r.disabled,
                accent_fill: true,
                ..Look::default()
            });
        if let (false, false, Some(start)) = (r.recording, r.disabled, r.on_start.clone()) {
            boxed = boxed.on_press(start);
        }

        let capture: Element<'a, Message> = focusable(Element::new(Capture {
            content: boxed.into(),
            recording: r.recording && !r.disabled,
            on_record: r.on_record,
            on_held: r.on_held,
            on_cancel: r.on_cancel,
            on_clear: r.on_clear,
        }))
        // Enter starts recording; while recording the recorder takes every key
        .on_activate_maybe(if r.disabled { None } else { r.on_start })
        .ring(Ring::Outside)
        .radius(t.shape.primary)
        .into();
        let width = r.width.unwrap_or(Length::Shrink);
        match (r.label, r.conflict) {
            (None, None) => capture,
            (label, conflict) => {
                let mut f = field(capture).width(width).error_maybe(
                    conflict.map(|a| format!("Already used by “{a}”. Press another shortcut.")),
                );
                if let Some(l) = label {
                    f = f.label(l);
                }
                f.into()
            }
        }
    }
}

/// Takes the keyboard while recording.
struct Capture<'a, Message> {
    content: Element<'a, Message>,
    recording: bool,
    on_record: Option<ShortcutFn<'a, Message>>,
    on_held: Option<ShortcutFn<'a, Message>>,
    on_cancel: Option<Message>,
    on_clear: Option<Message>,
}

/// What a key pressed while recording means.
#[derive(Debug, Clone, PartialEq)]
enum Recorded {
    Cancel,
    Clear,
    Record(Shortcut),
    Ignore,
}

fn interpret(key: &Key, modifiers: Modifiers) -> Recorded {
    match key {
        Key::Named(Named::Escape) if modifiers.is_empty() => Recorded::Cancel,
        Key::Named(Named::Backspace) if modifiers.is_empty() => Recorded::Clear,
        _ => match Shortcut::from_key(key, modifiers) {
            Some(s) if !s.is_reserved() => Recorded::Record(s),
            _ => Recorded::Ignore,
        },
    }
}

impl<'a, Message: Clone + 'a> Widget<Message, Theme, Renderer> for Capture<'a, Message> {
    fn tag(&self) -> tree::Tag {
        self.content.as_widget().tag()
    }
    fn state(&self) -> tree::State {
        self.content.as_widget().state()
    }
    fn children(&self) -> Vec<Tree> {
        self.content.as_widget().children()
    }
    fn diff(&self, tree: &mut Tree) {
        self.content.as_widget().diff(tree);
    }
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }
    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        self.content.as_widget_mut().layout(tree, renderer, limits)
    }
    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.content.as_widget().draw(tree, renderer, theme, style, layout, cursor, viewport);
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        if self.recording {
            match event {
                Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) => {
                    let message = match interpret(key, *modifiers) {
                        Recorded::Cancel => self.on_cancel.clone(),
                        Recorded::Clear => self.on_clear.clone(),
                        Recorded::Record(s) => self.on_record.as_ref().map(|f| f(s)),
                        Recorded::Ignore => None,
                    };
                    if let Some(m) = message {
                        shell.publish(m);
                    }
                    shell.capture_event();
                    return;
                }
                Event::Keyboard(keyboard::Event::KeyReleased { .. }) => {
                    shell.capture_event();
                    return;
                }
                Event::Keyboard(keyboard::Event::ModifiersChanged(m)) => {
                    if let Some(f) = &self.on_held {
                        shell.publish(f(Shortcut::modifiers(*m)));
                    }
                    return;
                }
                Event::Mouse(mouse::Event::ButtonPressed(_)) if !cursor.is_over(layout.bounds()) => {
                    if let Some(m) = self.on_cancel.clone() {
                        shell.publish(m);
                    }
                }
                _ => {}
            }
        }
        self.content.as_widget_mut().update(tree, event, layout, cursor, renderer, clipboard, shell, viewport);
    }
    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(tree, layout, cursor, viewport, renderer)
    }
    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        self.content.as_widget_mut().operate(tree, layout, renderer, operation);
    }
    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.content.as_widget_mut().overlay(tree, layout, renderer, viewport, translation)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_follow_the_kbd_order() {
        let s = Shortcut { shift: true, logo: true, alt: true, ctrl: true, key: Some("S".into()) };
        assert_eq!(s.keys(), ["Super", "Ctrl", "Alt", "Shift", "S"]);
        assert_eq!(s.to_string(), "Super+Ctrl+Alt+Shift+S");
    }

    #[test]
    fn parse_round_trips_and_normalizes() {
        for s in ["Super+Space", "Super+Shift+S", "Ctrl+Alt+T", "Super+←", "F11", "Super+Page Up"] {
            assert_eq!(Shortcut::parse(s).unwrap().to_string(), s);
        }
        assert_eq!(Shortcut::parse("shift + super + s").unwrap().to_string(), "Super+Shift+S");
        assert_eq!(Shortcut::parse("control+escape").unwrap().to_string(), "Ctrl+Esc");
        assert_eq!(Shortcut::parse("meta+left").unwrap().to_string(), "Super+←");
        assert_eq!(Shortcut::parse("ctrl+f5").unwrap().to_string(), "Ctrl+F5");
        assert_eq!(Shortcut::parse("Ctrl++").unwrap().to_string(), "Ctrl++");
        assert_eq!(Shortcut::parse(""), None);
        assert_eq!(Shortcut::parse("Ctrl+A+B"), None);
        // modifiers only parse, but are not complete
        assert!(!Shortcut::parse("Super+Shift").unwrap().is_complete());
    }

    #[test]
    fn reserved_combinations_are_refused() {
        assert!(Shortcut::parse("Ctrl+Alt+Delete").unwrap().is_reserved());
        assert!(Shortcut::parse("Ctrl+Alt+Backspace").unwrap().is_reserved());
        assert!(Shortcut::parse("Ctrl+Alt+F2").unwrap().is_reserved());
        assert!(!Shortcut::parse("Ctrl+Alt+T").unwrap().is_reserved());
        assert!(!Shortcut::parse("Alt+F4").unwrap().is_reserved());
    }

    #[test]
    fn key_presses_while_recording() {
        let none = Modifiers::empty();
        assert_eq!(interpret(&Key::Named(Named::Escape), none), Recorded::Cancel);
        assert_eq!(interpret(&Key::Named(Named::Backspace), none), Recorded::Clear);
        // a modifier alone waits for the key
        assert_eq!(interpret(&Key::Named(Named::Super), Modifiers::LOGO), Recorded::Ignore);
        assert_eq!(
            interpret(&Key::Character("s".into()), Modifiers::LOGO | Modifiers::SHIFT),
            Recorded::Record(Shortcut::parse("Super+Shift+S").unwrap())
        );
        // Esc with a modifier is a shortcut like any other
        assert_eq!(
            interpret(&Key::Named(Named::Escape), Modifiers::CTRL),
            Recorded::Record(Shortcut::parse("Ctrl+Esc").unwrap())
        );
        assert_eq!(
            interpret(&Key::Named(Named::Delete), Modifiers::CTRL | Modifiers::ALT),
            Recorded::Ignore
        );
        assert_eq!(interpret(&Key::Named(Named::F5), none), Recorded::Record(Shortcut::key("F5")));
    }
}
