//! Media player (`design/system/components/MediaPlayer`) and Cover, its album
//! art: whatever is playing, from any app that supports MPRIS.
//!
//! ```ignore
//! use ewe::widget::{media_player, cover, Player, PlayerCommand};
//! media_player(self.player.as_ref()).on_command(Msg::Player)        // the full card, 360px
//! media_player(self.player.as_ref()).compact().on_command(Msg::Player) // quick settings
//! media_player(None).compact()                                     // "Nothing playing"
//! cover(self.art.clone())                  // 64px art, or gradient-ewellow with a disc
//! // update:
//! // Msg::Player(PlayerCommand::Seek(at)) => mpris.seek(at),
//! ```
//!
//! **Full:** a `surface-raised` card (`border-subtle`, `rounded`, 12px padding
//! and gaps, `panel-sm` wide): 64px art, the source line (the app's icon,
//! name and place in the queue, `caption` `text-muted`), the title (15px 600)
//! and "artist — album" (13px `text-secondary`), both truncated; a seek bar
//! with the times in Geist Mono `caption` (hidden for streams without a
//! length); then shuffle and repeat (ghost, selected when on), previous and
//! next (ghost, lg) round a primary round 40px play/pause. With a volume the
//! player shows a volume slider under the controls.
//!
//! **Compact:** 40px art (`secondary` radius), title 13px 500 and artist 12px,
//! previous, play (primary round) and next — inside quick settings and
//! notifications. With nothing playing: a `music` icon on `surface-hover` and
//! "Media from any app appears here".
//!
//! **The seek bar** keeps the drag to itself: while a thumb is held, the
//! player's position updates don't move it, the time under it follows the
//! pointer, and one `Seek` goes out on release — then it waits for the player
//! to report the new position instead of jumping back. Left/Right seek 5 s,
//! Home/End to the ends.
//!
//! Several players (arrows between them) and the fade in and out are the
//! shell's: this is one player's card.

use std::time::Duration;

use iced::advanced::layout::{self, Layout};
use iced::advanced::text::{self as core_text, Renderer as _};
use iced::advanced::widget::operation::Focusable as _;
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Shell, mouse, renderer};
use iced::alignment::Vertical;
use iced::keyboard::{self, Key, key::Named};
use iced::widget::{Column, Row, column, container, image, row, svg};
use iced::{Alignment, ContentFit, Event, Length, Pixels, Point, Rectangle, Size, touch, window};

use crate::focus::{self, Ring};
use crate::icon::icon;
use crate::theme::{self, Container, GradientRole, IconVariant, Text as TextClass, Theme, bg, color, rounded};
use crate::typography::Type;
use crate::widget::button::icon_button;
use crate::widget::ellipsis::ellipsis;
use crate::widget::menu::{Menu, menu_button};
use crate::widget::paint::clipped;
use crate::widget::size::ControlSize;
use crate::widget::slider::slider;
use crate::{Element, font};

type Renderer = iced::Renderer;

// ---------------------------------------------------------------------------
// Artwork and Cover
// ---------------------------------------------------------------------------

/// A picture the app supplies: album art, an app's icon.
#[derive(Debug, Clone, PartialEq)]
pub enum Artwork {
    /// A raster image (PNG, JPEG, WebP — what MPRIS `artUrl` points at).
    Image(image::Handle),
    /// A vector icon (most app icons in an icon theme).
    Svg(svg::Handle),
}

impl From<image::Handle> for Artwork {
    fn from(h: image::Handle) -> Self {
        Artwork::Image(h)
    }
}

impl From<svg::Handle> for Artwork {
    fn from(h: svg::Handle) -> Self {
        Artwork::Svg(h)
    }
}

/// `art` at `side`px, cropped to fill, rounded by `radius`.
pub(crate) fn artwork<'a, Message: 'a>(art: &Artwork, side: f32, radius: f32) -> Element<'a, Message> {
    match art {
        // in a layer cut to its box: the software renderer draws a covering
        // image past its own bounds
        Artwork::Image(h) => {
            clipped(image(h.clone()).content_fit(ContentFit::Cover).width(side).height(side).border_radius(radius))
        }
        Artwork::Svg(h) => svg(h.clone()).content_fit(ContentFit::Contain).width(side).height(side).into(),
    }
}

/// Album art. Build with [`cover`].
pub struct Cover {
    art: Option<Artwork>,
    compact: bool,
    idle: bool,
}

/// The album cover (`primary` radius, 64px), or `gradient-ewellow` with a
/// `disc-3` icon when there is none.
pub fn cover(art: Option<Artwork>) -> Cover {
    Cover { art, compact: false, idle: false }
}

impl Cover {
    /// 40px (`control-xl`) with the `secondary` radius — the compact player.
    pub fn compact(mut self, compact: bool) -> Self {
        self.compact = compact;
        self
    }
    /// Nothing playing: a `music` icon in `text-muted` on `surface-hover`.
    pub fn idle(mut self, idle: bool) -> Self {
        self.idle = idle;
        self
    }
}

impl<'a, Message: 'a> From<Cover> for Element<'a, Message> {
    fn from(c: Cover) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let (side, radius, glyph) = if c.compact {
            (s.control_xl, t.shape.secondary, s.icon_md)
        } else {
            (s.icon_4xl, t.shape.primary, s.icon_xl)
        };
        if c.idle {
            return container(icon("music").px(glyph).class(TextClass::Muted))
                .center(side)
                .class(Container::fill_rounded(t.color.surface_hover, radius))
                .into();
        }
        match &c.art {
            Some(art) => artwork(art, side, radius),
            None => container(icon("disc-3").px(glyph).class(TextClass::OnAccent))
                .center(side)
                .class(Container::Gradient { gradient: GradientRole::Ewellow, radius })
                .into(),
        }
    }
}

// ---------------------------------------------------------------------------
// The player
// ---------------------------------------------------------------------------

/// Repeat mode (MPRIS `LoopStatus`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Repeat {
    #[default]
    Off,
    /// The whole queue (`Playlist`).
    All,
    /// The current track (`Track`).
    One,
}

impl Repeat {
    /// What the repeat button moves to: Off → All → One → Off.
    pub fn next(self) -> Repeat {
        match self {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        }
    }
}

/// What is playing, as the app reads it from MPRIS.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Player {
    /// The app ("Music", "Firefox").
    pub app: String,
    /// The app's icon in the source line (a Lucide name; `music` when none).
    pub app_icon: Option<&'static str>,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub art: Option<Artwork>,
    pub position: Duration,
    /// `None` for a stream without a length: no seek bar.
    pub length: Option<Duration>,
    pub playing: bool,
    pub shuffle: bool,
    pub repeat: Repeat,
    /// The place in the queue, 1-based: `(2, 12)` → "2 of 12".
    pub queue: Option<(usize, usize)>,
    /// The player's volume, 0–1, when it has one: a slider under the controls.
    pub volume: Option<f32>,
}

/// What a control asks the player to do.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PlayerCommand {
    Play,
    Pause,
    Previous,
    Next,
    /// Jump to this position (sent once, when a drag ends).
    Seek(Duration),
    Shuffle(bool),
    Repeat(Repeat),
    /// 0–1.
    Volume(f32),
}

/// "1:42", "1:02:05": a position or a length.
pub fn format_time(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// A media player card. Build with [`media_player`].
pub struct MediaPlayer<'a, Message> {
    player: Option<&'a Player>,
    compact: bool,
    menu: Option<Menu<'a, Message>>,
    on_command: Option<std::rc::Rc<dyn Fn(PlayerCommand) -> Message + 'a>>,
    width: Option<Length>,
}

/// The card for `player`; `None` is "Nothing playing" (shown compact).
pub fn media_player<'a, Message>(player: Option<&'a Player>) -> MediaPlayer<'a, Message> {
    MediaPlayer { player, compact: false, menu: None, on_command: None, width: None }
}

impl<'a, Message: Clone + 'a> MediaPlayer<'a, Message> {
    /// The compact variant (quick settings, notifications).
    pub fn compact(mut self) -> Self {
        self.compact = true;
        self
    }
    /// What the controls ask for. Without it the controls are disabled.
    pub fn on_command(mut self, f: impl Fn(PlayerCommand) -> Message + 'a) -> Self {
        self.on_command = Some(std::rc::Rc::new(f));
        self
    }
    /// The full card's `ellipsis` menu (open the app, the queue …).
    pub fn menu(mut self, menu: Menu<'a, Message>) -> Self {
        self.menu = Some(menu);
        self
    }
    /// The full card is `panel-sm` wide; the compact one fills its parent.
    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.width = Some(width.into());
        self
    }
}

impl<'a, Message: Clone + 'a> From<MediaPlayer<'a, Message>> for Element<'a, Message> {
    fn from(mp: MediaPlayer<'a, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let send = |c: PlayerCommand| mp.on_command.as_ref().map(|f| f(c));
        let Some(p) = mp.player else {
            // Nothing playing: compact, with a hint
            let meta = column![
                ellipsis(crate::tr!("libewe-media-nothing"))
                    .style(Type::BodyStrong)
                    .class(TextClass::Secondary)
                    .width(Length::Fill),
                ellipsis(crate::tr!("libewe-media-nothing-hint"))
                    .style(Type::Caption)
                    .class(TextClass::Secondary)
                    .width(Length::Fill),
            ]
            .spacing(s.space_xxs)
            .width(Length::Fill);
            return container(
                row![Element::from(cover(None).compact(true).idle(true)), meta]
                    .spacing(s.space_s)
                    .align_y(Alignment::Center),
            )
            .padding(s.space_s)
            .width(mp.width.unwrap_or(Length::Fill))
            .class(Container::Card)
            .into();
        };

        let play_pause = |size: ControlSize| {
            let (glyph, label, cmd) = if p.playing {
                ("pause", crate::tr!("libewe-media-pause"), PlayerCommand::Pause)
            } else {
                ("play", crate::tr!("libewe-media-play"), PlayerCommand::Play)
            };
            icon_button(glyph, label).variant(IconVariant::Primary).round(true).size(size).on_press_maybe(send(cmd))
        };
        let ghost = |glyph: &'static str, id: &str, size: ControlSize, cmd: PlayerCommand| {
            icon_button(glyph, crate::tr!(id)).size(size).on_press_maybe(send(cmd))
        };

        if mp.compact {
            let meta = column![
                ellipsis(p.title.clone()).style(Type::BodyStrong).class(TextClass::Primary).width(Length::Fill),
                ellipsis(p.artist.clone()).style(Type::Caption).class(TextClass::Secondary).width(Length::Fill),
            ]
            .spacing(s.space_xxs)
            .width(Length::Fill);
            let line = row![
                Element::from(cover(p.art.clone()).compact(true)),
                meta,
                ghost("skip-back", "libewe-media-previous", ControlSize::Md, PlayerCommand::Previous),
                play_pause(ControlSize::Md),
                ghost("skip-forward", "libewe-media-next", ControlSize::Md, PlayerCommand::Next),
            ]
            .spacing(s.space_s)
            .align_y(Alignment::Center);
            return container(line)
                .padding(s.space_s)
                .width(mp.width.unwrap_or(Length::Fill))
                .class(Container::Card)
                .into();
        }

        // the full card
        let mut source = Row::new().spacing(s.space_xs).align_y(Alignment::Center);
        source = source.push(icon(p.app_icon.unwrap_or("music")).px(s.icon_xs).class(TextClass::Muted));
        let mut where_from = p.app.clone();
        if let Some((n, total)) = p.queue {
            where_from.push_str(" · ");
            where_from.push_str(&crate::tr!("libewe-media-queue", position = n as i64, total = total as i64));
        }
        source = source.push(ellipsis(where_from).style(Type::Caption).class(TextClass::Muted).width(Length::Fill));
        let byline = match &p.album {
            Some(a) if !a.is_empty() => format!("{} — {a}", p.artist),
            _ => p.artist.clone(),
        };
        let meta = column![
            source,
            ellipsis(p.title.clone()).style(Type::H4).class(TextClass::Primary).width(Length::Fill),
            ellipsis(byline).style(Type::Body).class(TextClass::Secondary).width(Length::Fill),
        ]
        .spacing(s.space_xxs)
        .width(Length::Fill);
        let mut top =
            row![Element::from(cover(p.art.clone())), meta].spacing(s.space_s + s.space_xs).align_y(Alignment::Center);
        if let Some(m) = mp.menu {
            let more = icon_button("ellipsis", crate::tr!("libewe-more")).size(ControlSize::Md);
            top = top.push(menu_button(more, m));
        }

        let mut col = Column::new().spacing(s.space_s + s.space_xs).width(Length::Fill).push(top);
        if let Some(length) = p.length {
            let mut bar = Scrubber::new(p.position, length);
            if let Some(f) = mp.on_command.clone() {
                bar.on_seek = Some(Box::new(move |d| f(PlayerCommand::Seek(d))));
            }
            col = col.push(Element::new(bar));
        }
        let repeat_icon = if p.repeat == Repeat::One { "repeat-1" } else { "repeat" };
        let controls = row![
            ghost("shuffle", "libewe-media-shuffle", ControlSize::Lg, PlayerCommand::Shuffle(!p.shuffle))
                .selected(p.shuffle),
            ghost("skip-back", "libewe-media-previous", ControlSize::Lg, PlayerCommand::Previous),
            play_pause(ControlSize::Xl),
            ghost("skip-forward", "libewe-media-next", ControlSize::Lg, PlayerCommand::Next),
            ghost(repeat_icon, "libewe-media-repeat", ControlSize::Lg, PlayerCommand::Repeat(p.repeat.next()))
                .selected(p.repeat != Repeat::Off),
        ]
        .spacing(s.space_s)
        .align_y(Alignment::Center);
        col = col.push(container(controls).center_x(Length::Fill));
        if let Some(v) = p.volume {
            let mut vol = slider(0.0..=1.0, v.clamp(0.0, 1.0)).icons("volume-1", "volume-2");
            if let Some(f) = mp.on_command.clone() {
                vol = vol.on_change(move |x| f(PlayerCommand::Volume(x)));
            }
            col = col.push(vol);
        }
        container(col)
            .padding(s.space_s + s.space_xs)
            .width(mp.width.unwrap_or(Length::Fixed(s.panel_sm)))
            .class(Container::Card)
            .into()
    }
}

// ---------------------------------------------------------------------------
// The seek bar
// ---------------------------------------------------------------------------

type SeekFn<'a, Message> = Box<dyn Fn(Duration) -> Message + 'a>;

/// The seek bar with its two times. Keeps the drag in its own state.
struct Scrubber<'a, Message> {
    position: f32,
    length: f32,
    on_seek: Option<SeekFn<'a, Message>>,
}

#[derive(Debug, Default)]
struct ScrubState {
    focus: focus::State,
    /// Where the held thumb is, in seconds.
    drag: Option<f32>,
    /// A seek sent but not reported yet: (where to, the position it was sent from).
    sent: Option<(f32, f32)>,
    hovered: bool,
}

impl<'a, Message> Scrubber<'a, Message> {
    fn new(position: Duration, length: Duration) -> Self {
        let length = length.as_secs_f32().max(0.0);
        Scrubber { position: position.as_secs_f32().clamp(0.0, length), length, on_seek: None }
    }

    /// track height, thumb, the band the thumb moves in (thumb + its halo)
    fn metrics() -> (f32, f32, f32) {
        let t = theme::tokens();
        let s = &t.size;
        (s.space_xs, s.icon_xs, s.icon_xs + 2.0 * s.space_xs)
    }

    fn height() -> f32 {
        let t = theme::tokens();
        let (_, _, band) = Self::metrics();
        band + t.size.space_xxs + t.size.line_xs
    }

    /// What the bar shows: the held thumb, a seek on its way, or the player.
    fn shown(&self, state: &ScrubState) -> f32 {
        state.drag.or(state.sent.map(|(to, _)| to)).unwrap_or(self.position)
    }

    fn at(&self, x: f32, b: Rectangle) -> f32 {
        let k = if b.width > 0.0 { ((x - b.x) / b.width).clamp(0.0, 1.0) } else { 0.0 };
        k * self.length
    }
}

impl<'a, Message> Widget<Message, Theme, Renderer> for Scrubber<'a, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<ScrubState>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(ScrubState::default())
    }
    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<ScrubState>();
        // the player reported a new position: the seek arrived
        if let Some((_, from)) = state.sent
            && (self.position - from).abs() > f32::EPSILON
        {
            state.sent = None;
        }
        if self.on_seek.is_none() {
            state.focus.unfocus();
            state.drag = None;
        }
    }
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fixed(Self::height()))
    }
    fn layout(&mut self, _tree: &mut Tree, _renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let h = Self::height();
        layout::Node::new(limits.resolve(Length::Fill, Length::Fixed(h), Size::new(0.0, h)))
    }
    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, _renderer: &Renderer, operation: &mut dyn Operation) {
        let state = tree.state.downcast_mut::<ScrubState>();
        // the bar reports time, not percent
        let shown = format_time(Duration::from_secs_f32(self.shown(state)));
        operation.text(None, layout.bounds(), &shown);
        if self.on_seek.is_some() {
            operation.focusable(None, layout.bounds(), &mut state.focus);
        }
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let b = layout.bounds();
        let (_, _, band_h) = Self::metrics();
        let band = Rectangle::new(b.position(), Size::new(b.width, band_h));
        let Some(on_seek) = self.on_seek.as_ref() else { return };
        let state = tree.state.downcast_mut::<ScrubState>();
        let seek = |state: &mut ScrubState, to: f32, shell: &mut Shell<'_, Message>| {
            state.sent = Some((to, self.position));
            shell.publish(on_seek(Duration::from_secs_f32(to)));
        };
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerPressed { .. }) => {
                if let Some(p) = cursor.position_over(band) {
                    state.focus.focused = true;
                    state.focus.visible = false;
                    state.drag = Some(self.at(p.x, b));
                    shell.request_redraw();
                    shell.capture_event();
                } else if state.focus.focused {
                    state.focus.unfocus();
                    shell.request_redraw();
                }
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) | Event::Touch(touch::Event::FingerMoved { .. })
                if state.drag.is_some() =>
            {
                if let Some(p) = cursor.position() {
                    state.drag = Some(self.at(p.x, b));
                    shell.request_redraw();
                    shell.capture_event();
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerLifted { .. } | touch::Event::FingerLost { .. })
                if state.drag.is_some() =>
            {
                if let Some(to) = state.drag.take() {
                    seek(state, to, shell);
                }
                shell.request_redraw();
                shell.capture_event();
            }
            Event::Keyboard(keyboard::Event::KeyPressed { key, .. })
                if state.focus.focused && !shell.is_event_captured() =>
            {
                let now = self.shown(state);
                let step = 5.0;
                let to = match key {
                    Key::Named(Named::ArrowRight | Named::ArrowUp) => now + step,
                    Key::Named(Named::ArrowLeft | Named::ArrowDown) => now - step,
                    Key::Named(Named::Home) => 0.0,
                    Key::Named(Named::End) => self.length,
                    _ => return,
                };
                seek(state, to.clamp(0.0, self.length), shell);
                shell.request_redraw();
                shell.capture_event();
            }
            Event::Window(window::Event::RedrawRequested(_)) => {
                state.hovered = cursor.is_over(band);
            }
            _ => {}
        }
        if state.hovered != (cursor.is_over(band) || state.drag.is_some()) {
            shell.request_redraw();
        }
    }
    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        use iced::advanced::Renderer as _;
        let state = tree.state.downcast_ref::<ScrubState>();
        let t = theme.tokens();
        let c = &t.color;
        let s = &t.size;
        let b = layout.bounds();
        let (track_h, thumb, band_h) = (s.space_xs, s.icon_xs, s.icon_xs + 2.0 * s.space_xs);
        let enabled = self.on_seek.is_some();
        let cy = b.y + band_h / 2.0;
        let quad =
            |bounds: Rectangle| renderer::Quad { bounds, border: rounded(t.shape.full), ..renderer::Quad::default() };
        let shown = self.shown(state);
        let k = if self.length > 0.0 { (shown / self.length).clamp(0.0, 1.0) } else { 0.0 };
        let x = b.x + k * b.width;

        let track = Rectangle::new(Point::new(b.x, cy - track_h / 2.0), Size::new(b.width, track_h));
        renderer.fill_quad(quad(track), bg(c.surface_hover));
        if k > 0.0 {
            renderer.fill_quad(
                quad(Rectangle::new(track.position(), Size::new(x - b.x, track_h))),
                bg(if enabled { c.accent } else { c.text_disabled }),
            );
        }
        let band = Rectangle::new(b.position(), Size::new(b.width, band_h));
        if enabled && (cursor.is_over(band) || state.drag.is_some()) {
            let halo = thumb + 2.0 * s.space_xs;
            renderer.fill_quad(
                quad(Rectangle::new(Point::new(x - halo / 2.0, cy - halo / 2.0), Size::new(halo, halo))),
                bg(c.surface_hover),
            );
        }
        let knob = Rectangle::new(Point::new(x - thumb / 2.0, cy - thumb / 2.0), Size::new(thumb, thumb));
        renderer.fill_quad(quad(knob), bg(if enabled { c.text_primary } else { c.text_disabled }));
        if enabled && state.focus.focused && state.focus.visible {
            focus::draw_ring(renderer, theme, knob, Ring::Outside, t.shape.full);
        }

        // the times: Geist Mono caption, the position following the thumb
        let times_y = b.y + band_h + s.space_xxs;
        for (content, align, ax) in [
            (format_time(Duration::from_secs_f32(shown)), core_text::Alignment::Left, b.x),
            (format_time(Duration::from_secs_f32(self.length)), core_text::Alignment::Right, b.x + b.width),
        ] {
            renderer.fill_text(
                core_text::Text {
                    content,
                    bounds: Size::new(f32::INFINITY, s.line_xs),
                    size: Pixels(s.font_xs),
                    line_height: core_text::LineHeight::Absolute(Pixels(s.line_xs)),
                    font: font::MONO,
                    align_x: align,
                    align_y: Vertical::Top,
                    shaping: core_text::Shaping::Advanced,
                    wrapping: core_text::Wrapping::None,
                },
                Point::new(ax, times_y),
                color(c.text_muted),
                *viewport,
            );
        }
    }
    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        let b = layout.bounds();
        let (_, _, band_h) = Self::metrics();
        let band = Rectangle::new(b.position(), Size::new(b.width, band_h));
        match (self.on_seek.is_some(), tree.state.downcast_ref::<ScrubState>().drag.is_some(), cursor.is_over(band)) {
            (true, true, _) => mouse::Interaction::Grabbing,
            (true, false, true) => mouse::Interaction::Pointer,
            _ => mouse::Interaction::None,
        }
    }
}

impl<'a, Message: 'a> From<Scrubber<'a, Message>> for Element<'a, Message> {
    fn from(s: Scrubber<'a, Message>) -> Self {
        Element::new(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_read_as_clock_times() {
        assert_eq!(format_time(Duration::from_secs(102)), "1:42");
        assert_eq!(format_time(Duration::from_secs(268)), "4:28");
        assert_eq!(format_time(Duration::from_secs(3725)), "1:02:05");
        assert_eq!(format_time(Duration::ZERO), "0:00");
    }

    #[test]
    fn repeat_cycles_off_all_one() {
        assert_eq!(Repeat::Off.next(), Repeat::All);
        assert_eq!(Repeat::All.next(), Repeat::One);
        assert_eq!(Repeat::One.next(), Repeat::Off);
    }
}
