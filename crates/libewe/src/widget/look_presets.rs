//! Look presets (`design/system/components/LookPresets`): the feel of the
//! desktop — corners, density and outlines — by remapping a few tokens
//! (Settings → Appearance → Look).
//!
//! ```ignore
//! use ewe::widget::{look_presets, look_preview, Look, CornerPreset};
//! look_presets(self.look).on_change(Msg::Look)          // three rows of segmented controls
//! look_preview(Look { corner: CornerPreset::Large, ..self.look })   // the 216px sample card
//! ```
//!
//! | corner | `slight` | `secondary` | `primary` | `rounded` | pills |
//! |---|---|---|---|---|---|
//! | none | 0 | 0 | 0 | 0 | square |
//! | small | 2 | 2 | 4 | 6 | round |
//! | **medium** | 4 | 6 | 8 | 10 | round |
//! | large | 6 | 8 | 12 | 16 | round |
//!
//! Density moves `control-md` / `control-lg`: compact 24/28, **comfortable**
//! 28/32, roomy 32/40. Stroke moves `border-width-1` / `-2`: none 0/2,
//! **thin** 1/2, thick 2/3; fields, checkboxes and switches keep a 1px outline
//! and `focus-width` never changes. Presets never change colours or type.
//!
//! The values come from the app (`ewe-theme show` → `input.corner` …); the
//! widget never reads `ewe.conf`. [`Look::apply`] remaps a token set the way
//! `ewe-theme` does, which is what [`look_preview`] draws with: its controls
//! are built and painted under those tokens ([`crate::theme::scoped`]).

use std::sync::Arc;

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Tree, Widget};
use iced::advanced::{Clipboard, Shell, mouse, renderer};
use iced::widget::{column, container, row};
use iced::{Alignment, Event, Length, Rectangle, Size};

use crate::theme::{self, Container, Theme, Tokens, Tone};
use crate::widget::badge::badge;
use crate::widget::button::button;
use crate::widget::choice::check;
use crate::widget::list::{list, list_row};
use crate::widget::segmented::{Segment, segmented};
use crate::widget::size::ControlSize;
use crate::widget::switch::switch;
use crate::widget::text_field::search_field;
use crate::{Element, Renderer};

/// `corner`: the radius ramp.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CornerPreset {
    /// Square, pills too.
    None,
    Small,
    #[default]
    Medium,
    /// (The old `round` value.)
    Large,
}

/// `density`: how tall controls and rows are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DensityPreset {
    Compact,
    #[default]
    Comfortable,
    Roomy,
}

/// `stroke`: the outline around controls, cards and panels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StrokePreset {
    None,
    #[default]
    Thin,
    Thick,
}

/// The three presets together.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Look {
    pub corner: CornerPreset,
    pub density: DensityPreset,
    pub stroke: StrokePreset,
}

impl CornerPreset {
    pub const ALL: [CornerPreset; 4] =
        [CornerPreset::None, CornerPreset::Small, CornerPreset::Medium, CornerPreset::Large];
    /// `ewe.conf`'s word (`[desktop.theme] corner`).
    pub fn key(self) -> &'static str {
        match self {
            CornerPreset::None => "none",
            CornerPreset::Small => "small",
            CornerPreset::Medium => "medium",
            CornerPreset::Large => "large",
        }
    }
    /// The word (`round`, the old name of large, reads as large).
    pub fn parse(s: &str) -> Option<CornerPreset> {
        Some(match s {
            "none" => CornerPreset::None,
            "small" => CornerPreset::Small,
            "medium" => CornerPreset::Medium,
            "large" | "round" => CornerPreset::Large,
            _ => return None,
        })
    }
    pub fn label(self) -> String {
        crate::tr!(match self {
            CornerPreset::None => "libewe-corner-none",
            CornerPreset::Small => "libewe-corner-small",
            CornerPreset::Medium => "libewe-corner-medium",
            CornerPreset::Large => "libewe-corner-large",
        })
    }
    /// `slight`, `secondary`, `primary`, `rounded` (the card's table, px).
    pub fn radii(self) -> [f32; 4] {
        match self {
            CornerPreset::None => [0.0, 0.0, 0.0, 0.0],
            CornerPreset::Small => [2.0, 2.0, 4.0, 6.0],
            CornerPreset::Medium => [4.0, 6.0, 8.0, 10.0],
            CornerPreset::Large => [6.0, 8.0, 12.0, 16.0],
        }
    }
}

impl DensityPreset {
    pub const ALL: [DensityPreset; 3] = [DensityPreset::Compact, DensityPreset::Comfortable, DensityPreset::Roomy];
    pub fn key(self) -> &'static str {
        match self {
            DensityPreset::Compact => "compact",
            DensityPreset::Comfortable => "comfortable",
            DensityPreset::Roomy => "roomy",
        }
    }
    pub fn parse(s: &str) -> Option<DensityPreset> {
        DensityPreset::ALL.into_iter().find(|d| d.key() == s)
    }
    pub fn label(self) -> String {
        crate::tr!(match self {
            DensityPreset::Compact => "libewe-density-compact",
            DensityPreset::Comfortable => "libewe-density-comfortable",
            DensityPreset::Roomy => "libewe-density-roomy",
        })
    }
    /// `control-md`, `control-lg` (px).
    pub fn controls(self) -> [f32; 2] {
        match self {
            DensityPreset::Compact => [24.0, 28.0],
            DensityPreset::Comfortable => [28.0, 32.0],
            DensityPreset::Roomy => [32.0, 40.0],
        }
    }
}

impl StrokePreset {
    pub const ALL: [StrokePreset; 3] = [StrokePreset::None, StrokePreset::Thin, StrokePreset::Thick];
    pub fn key(self) -> &'static str {
        match self {
            StrokePreset::None => "none",
            StrokePreset::Thin => "thin",
            StrokePreset::Thick => "thick",
        }
    }
    pub fn parse(s: &str) -> Option<StrokePreset> {
        StrokePreset::ALL.into_iter().find(|d| d.key() == s)
    }
    pub fn label(self) -> String {
        crate::tr!(match self {
            StrokePreset::None => "libewe-stroke-none",
            StrokePreset::Thin => "libewe-stroke-thin",
            StrokePreset::Thick => "libewe-stroke-thick",
        })
    }
    /// `border-width-1`, `border-width-2` (px).
    pub fn widths(self) -> [f32; 2] {
        match self {
            StrokePreset::None => [0.0, 2.0],
            StrokePreset::Thin => [1.0, 2.0],
            StrokePreset::Thick => [2.0, 3.0],
        }
    }
}

impl Look {
    /// `tokens` with this look's radii, control heights and outlines — what
    /// `ewe-theme` writes for these presets. Colours, type and
    /// `field-border-width` / `focus-width` stay as they are.
    pub fn apply(&self, tokens: &Tokens) -> Tokens {
        let mut t = tokens.clone();
        let [slight, secondary, primary, rounded] = self.corner.radii();
        t.shape.slight = slight;
        t.shape.secondary = secondary;
        t.shape.primary = primary;
        t.shape.rounded = rounded;
        if self.corner == CornerPreset::None {
            t.shape.full = 0.0;
        } else if t.shape.full < 1000.0 {
            // a token set that was square gets its pills back
            t.shape.full = Tokens::ewe_dark().shape.full;
        }
        let [md, lg] = self.density.controls();
        t.size.control_md = md;
        t.size.control_lg = lg;
        let [b1, b2] = self.stroke.widths();
        t.shape.border_1 = b1;
        t.shape.border_2 = b2;
        t
    }
}

// ---------------------------------------------------------------------------
// The settings rows
// ---------------------------------------------------------------------------

/// The Look group of Settings → Appearance. Build with [`look_presets`].
pub struct LookPresets<'a, Message> {
    look: Look,
    on_change: Option<std::rc::Rc<dyn Fn(Look) -> Message + 'a>>,
}

/// Three rows — Corners, Density, Outlines — each with a small segmented
/// control, in a list well.
pub fn look_presets<'a, Message>(look: Look) -> LookPresets<'a, Message> {
    LookPresets { look, on_change: None }
}

impl<'a, Message: Clone + 'a> LookPresets<'a, Message> {
    /// The new look. Without it the rows only show.
    pub fn on_change(mut self, f: impl Fn(Look) -> Message + 'a) -> Self {
        self.on_change = Some(std::rc::Rc::new(f));
        self
    }
}

impl<'a, Message: Clone + 'a> From<LookPresets<'a, Message>> for Element<'a, Message> {
    fn from(p: LookPresets<'a, Message>) -> Self {
        let look = p.look;
        let seg = |segments: Vec<Segment<'a, Look>>, value: Look| {
            let mut s = segmented(segments, value).size(ControlSize::Sm);
            if let Some(f) = p.on_change.clone() {
                s = s.on_change(move |l| f(l));
            }
            s
        };
        let corners =
            seg(CornerPreset::ALL.iter().map(|c| Segment::new(Look { corner: *c, ..look }, c.label())).collect(), look);
        let density = seg(
            DensityPreset::ALL.iter().map(|d| Segment::new(Look { density: *d, ..look }, d.label())).collect(),
            look,
        );
        let stroke =
            seg(StrokePreset::ALL.iter().map(|s| Segment::new(Look { stroke: *s, ..look }, s.label())).collect(), look);
        list([
            list_row(crate::tr!("libewe-look-corners")).tile("square-round-corner").trailing(corners).into(),
            list_row(crate::tr!("libewe-look-density"))
                .description(crate::tr!("libewe-look-density-description"))
                .tile("rows-2")
                .trailing(density)
                .into(),
            list_row(crate::tr!("libewe-look-outlines"))
                .description(crate::tr!("libewe-look-outlines-description"))
                .tile("square")
                .trailing(stroke)
                .into(),
        ])
    }
}

// ---------------------------------------------------------------------------
// The preview card
// ---------------------------------------------------------------------------

/// The preset card: buttons, a search field, a switch, a checkbox, a badge
/// and a list row, built and drawn with `look` applied to the active tokens.
/// A picture: it takes no input.
pub fn look_preview<'a, Message: 'a>(look: Look) -> Element<'a, Message> {
    let base = theme::tokens();
    let tokens = Arc::new(look.apply(&base));
    let card = theme::scoped(tokens.clone(), || {
        let t = theme::tokens();
        let s = &t.size;
        let gap = s.space_s + s.space_xs;
        let sample: Element<'a, ()> = container(
            column![
                row![
                    button(crate::tr!("libewe-cancel")).on_press(()),
                    button(crate::tr!("libewe-apply")).primary().on_press(())
                ]
                .spacing(s.space_s),
                search_field(crate::tr!("libewe-search"), "").on_input(|_| ()),
                row![
                    switch(true).on_toggle(|_| ()),
                    check(true).on_toggle(|_| ()),
                    badge(crate::tr!("libewe-new")).tone(Tone::Accent)
                ]
                .spacing(s.space_s)
                .align_y(Alignment::Center),
                list([list_row(crate::tr!("libewe-wifi")).icon("wifi").chevron().on_press(()).into()]),
            ]
            .spacing(gap),
        )
        .padding(gap)
        // the card's stated width
        .width(216.0)
        .class(Container::Card)
        .into();
        sample
    });
    let theme = Theme::new((*tokens).clone());
    theme::with_theme(theme, Element::new(Inert { content: card }))
}

/// Draws its content and lets nothing through: a picture of controls (and
/// the lock screen's password field, [`TextField::typed_elsewhere`]: never
/// focused, so it never asks for the input method).
///
/// [`TextField::typed_elsewhere`]: crate::widget::text_field::TextField::typed_elsewhere
pub(crate) struct Inert<'a> {
    pub(crate) content: Element<'a, ()>,
}

impl<'a, Message> Widget<Message, Theme, Renderer> for Inert<'a> {
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }
    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        self.content.as_widget_mut().layout(&mut tree.children[0], renderer, limits)
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        _shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        // only the window's redraws reach the controls, so they settle into
        // their resting look; the pointer and the keyboard never do, and
        // whatever they would send goes nowhere
        if let Event::Window(_) = event {
            let mut dropped: Vec<()> = Vec::new();
            let mut local = Shell::new(&mut dropped);
            self.content.as_widget_mut().update(
                &mut tree.children[0],
                event,
                layout,
                mouse::Cursor::Unavailable,
                renderer,
                clipboard,
                &mut local,
                viewport,
            );
        }
    }
    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        // drawn as if the pointer were elsewhere
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            mouse::Cursor::Unavailable,
            viewport,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_remap_radii_controls_and_outlines_only() {
        let base = Tokens::ewe_dark();
        let l = Look { corner: CornerPreset::Large, density: DensityPreset::Roomy, stroke: StrokePreset::Thick };
        let t = l.apply(base);
        assert_eq!((t.shape.primary, t.shape.rounded), (12.0, 16.0));
        assert_eq!((t.size.control_md, t.size.control_lg), (32.0, 40.0));
        assert_eq!((t.shape.border_1, t.shape.border_2), (2.0, 3.0));
        assert_eq!(t.shape.field_border_width, base.shape.field_border_width, "fields keep 1px");
        assert_eq!(t.shape.focus_width, base.shape.focus_width);
        assert_eq!(t.color, base.color, "never colours");
        let square = Look { corner: CornerPreset::None, ..Look::default() }.apply(base);
        assert_eq!((square.shape.rounded, square.shape.full), (0.0, 0.0));
        // the defaults are the built-in ramps
        let d = Look::default().apply(base);
        assert_eq!(
            (d.shape.primary, d.size.control_md, d.shape.border_1),
            (base.shape.primary, base.size.control_md, base.shape.border_1)
        );
    }

    #[test]
    fn words_round_trip_and_round_is_large() {
        for c in CornerPreset::ALL {
            assert_eq!(CornerPreset::parse(c.key()), Some(c));
        }
        assert_eq!(CornerPreset::parse("round"), Some(CornerPreset::Large));
        assert_eq!(DensityPreset::parse("roomy"), Some(DensityPreset::Roomy));
        assert_eq!(StrokePreset::parse("thick"), Some(StrokePreset::Thick));
        assert_eq!(StrokePreset::parse("bold"), None);
    }
}
