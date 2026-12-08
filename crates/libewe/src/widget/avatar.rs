//! Avatar (`design/system/components/Avatar`): a person, an account or a
//! machine — a photo, initials or an icon — and [`avatar_stack`] for groups.
//!
//! ```text
//! use ewe::widget::{avatar, avatar_stack, AvatarSize, Presence};
//! avatar("Sam Carter")                                  // "SC" on accent-subtle
//! avatar("Sam Carter").image(handle).size(AvatarSize::Lg)
//! avatar("Sam Carter").status(Presence::Away)           // repeat the status in text nearby
//! avatar("Nextcloud").square()                          // services and machines
//! avatar("").size(AvatarSize::Lg)                       // no name, no picture: the user icon
//! avatar("").icon("user").accent()                     // the icon on the accent wash (signed out)
//! avatar("gscubba").size(AvatarSize::Xl).rounded()       // the person's `rounded` shape (a quarter of the side)
//! avatar("gscubba").colors(plate, ink).letter_px(29.0)   // a surface pinned to other roles (the lock screen)
//! avatar_stack([avatar("Sam Carter"), avatar("Nia Kim").neutral(), …])   // three, then "+N"
//! ```

use iced::widget::{Row, container, image, space, text};
use iced::{ContentFit, Pixels, Vector};

use crate::icon::icon;
use crate::theme::{self, Container, Rgba, Theme, bg, rounded};
use crate::widget::paint::{Corner, anchored};
use crate::{Element, font};

/// Avatar sizes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AvatarSize {
    /// 24 — inline mentions, table rows.
    Xs,
    /// 28 — list rows.
    Sm,
    /// 32 — the quick settings header. The default.
    #[default]
    Md,
    /// 48 — accounts, the power menu.
    Lg,
    /// 64 — the lock screen.
    Xl,
    /// 96 — user settings, the installer.
    Xxl,
}

impl AvatarSize {
    /// (side, initials font size) under the active tokens.
    pub fn metrics(self) -> (f32, f32) {
        let t = theme::tokens();
        let s = &t.size;
        match self {
            AvatarSize::Xs => (s.control_sm, s.font_xs),
            AvatarSize::Sm => (s.control_md, s.font_xs),
            AvatarSize::Md => (s.control_lg, s.font_s),
            AvatarSize::Lg => (s.control_2xl, s.font_lg),
            AvatarSize::Xl => (s.icon_4xl, s.font_2xl),
            AvatarSize::Xxl => (2.0 * s.control_2xl, s.font_4xl),
        }
    }
}

/// Presence, shown as a dot at the bottom right.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presence {
    /// `success`
    Online,
    /// `warning`
    Away,
    /// `danger`
    Busy,
    /// `text-disabled`
    Offline,
}

/// One or two letters for a name: the first letters of the first and last
/// words ("Sam Carter" → "SC"), one letter for one word, nothing for none.
pub fn initials(name: &str) -> String {
    // an address stands for the part before the @
    let name = name.split('@').next().unwrap_or(name);
    let words: Vec<&str> = name
        .split(|c: char| c.is_whitespace() || matches!(c, '-' | '_' | '.' | '@'))
        .filter(|w| w.chars().next().is_some_and(char::is_alphanumeric))
        .collect();
    // upper case, except Georgian: Mkhedruli's title case is itself (its
    // upper case, Mtavruli, is for all-caps headings only)
    let first = |w: &str| {
        w.chars()
            .next()
            .map(|c| if ('\u{10D0}'..='\u{10FF}').contains(&c) { c.to_string() } else { c.to_uppercase().collect() })
            .unwrap_or_default()
    };
    match words.as_slice() {
        [] => String::new(),
        [one] => first(one),
        [a, .., b] => first(a) + &first(b),
    }
}

/// An avatar. Build with [`avatar`].
pub struct Avatar<'a> {
    name: String,
    label: Option<String>,
    image: Option<image::Handle>,
    icon: Option<&'a str>,
    size: AvatarSize,
    /// A side between the steps (`px`), in place of `size`'s.
    px: Option<f32>,
    square: bool,
    neutral: bool,
    accent: bool,
    status: Option<Presence>,
    ring: bool,
    rounded: bool,
    colors: Option<(Rgba, Rgba)>,
    letter_px: Option<f32>,
}

/// An avatar for `name`: initials on `accent-subtle`, or the `user` icon when
/// the name has no letters.
pub fn avatar<'a>(name: impl Into<String>) -> Avatar<'a> {
    Avatar {
        name: name.into(),
        label: None,
        image: None,
        icon: None,
        size: AvatarSize::Md,
        px: None,
        square: false,
        neutral: false,
        accent: false,
        status: None,
        ring: false,
        rounded: false,
        colors: None,
        letter_px: None,
    }
}

impl<'a> Avatar<'a> {
    pub fn size(mut self, size: AvatarSize) -> Self {
        self.size = size;
        self
    }
    /// A side between the steps (an account row's `control-xl`, 40px): the
    /// initials take the font of the next step up.
    pub fn px(mut self, side: f32) -> Self {
        self.px = Some(side);
        self
    }
    /// A photo, cropped to fill.
    pub fn image(mut self, handle: impl Into<image::Handle>) -> Self {
        self.image = Some(handle.into());
        self
    }
    /// An icon instead of initials (`text-secondary` on `surface-hover`).
    pub fn icon(mut self, name: &'a str) -> Self {
        self.icon = Some(name);
        self
    }
    /// Show this text instead of the initials ("+3").
    pub fn label(mut self, text: impl Into<String>) -> Self {
        self.label = Some(text.into());
        self
    }
    /// The square form (`primary` radius): services and machines.
    pub fn square(mut self) -> Self {
        self.square = true;
        self
    }
    /// `surface-hover` / `text-secondary` instead of the accent wash.
    pub fn neutral(mut self) -> Self {
        self.neutral = true;
        self.accent = false;
        self
    }
    /// The accent wash (`accent-subtle` / `accent-text`) for an icon or an
    /// empty name too, which are neutral otherwise: the plain `.ewe-avatar`
    /// around an icon (ewe Sync's rail when no one is signed in). The last of
    /// `accent` and `neutral` wins.
    pub fn accent(mut self) -> Self {
        self.accent = true;
        self.neutral = false;
        self
    }
    /// A presence dot (a quarter of the size, at least 8px, with a 2px ring).
    pub fn status(mut self, p: Presence) -> Self {
        self.status = Some(p);
        self
    }
    /// A 2px ring in `surface-base` (stacks add it).
    pub fn ring(mut self) -> Self {
        self.ring = true;
        self
    }
    /// The `rounded` shape a person can pick for their own avatar
    /// (`[desktop.theme] avatar_shape`): corners a quarter of the side.
    pub fn rounded(mut self) -> Self {
        self.rounded = true;
        self
    }
    /// The plate and the letter (or icon) in these roles instead of the wash:
    /// a surface pinned to other roles passes its own (the lock screen draws
    /// Ewe Dark's `surface-hover` step with the person's `accent` whatever
    /// the scheme — the QML shell's `plateColor` / `inkColor`).
    pub fn colors(mut self, plate: Rgba, ink: Rgba) -> Self {
        self.colors = Some((plate, ink));
        self
    }
    /// The initials at `px` instead of the size's step (the QML shell's
    /// avatars set them at 45 % of the side: 29px on the lock screen's 64).
    pub fn letter_px(mut self, px: f32) -> Self {
        self.letter_px = Some(px);
        self
    }
}

impl<'a, Message: 'a> From<Avatar<'a>> for Element<'a, Message> {
    fn from(a: Avatar<'a>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let sh = &t.shape;
        let (side, font_size) = match a.px {
            None => a.size.metrics(),
            Some(px) => {
                const STEPS: [AvatarSize; 6] =
                    [AvatarSize::Xs, AvatarSize::Sm, AvatarSize::Md, AvatarSize::Lg, AvatarSize::Xl, AvatarSize::Xxl];
                let font = STEPS
                    .iter()
                    .map(|st| st.metrics())
                    .find(|(side, _)| *side >= px)
                    .unwrap_or_else(|| AvatarSize::Xxl.metrics())
                    .1;
                (px, font)
            }
        };
        let font_size = a.letter_px.unwrap_or(font_size);
        let radius = if a.square {
            sh.primary
        } else if a.rounded {
            side / 4.0
        } else {
            sh.full
        };
        let letters = a.label.clone().unwrap_or_else(|| initials(&a.name));
        let neutral = a.neutral || (!a.accent && a.image.is_none() && (a.icon.is_some() || letters.is_empty()));
        let face: Element<'a, Message> = match a.image {
            Some(handle) => {
                image(handle).content_fit(ContentFit::Cover).width(side).height(side).border_radius(radius).into()
            }
            None => {
                let pinned = a.colors;
                let inner: Element<'a, Message> = if a.icon.is_some() || letters.is_empty() {
                    // 55 % of the avatar
                    icon(a.icon.unwrap_or("user")).px(side * 0.55).into()
                } else {
                    text(letters)
                        .size(font_size)
                        .line_height(Pixels(font_size))
                        .font(font::sans(iced::font::Weight::Semibold))
                        .wrapping(text::Wrapping::None)
                        .into()
                };
                container(inner)
                    .center(side)
                    .class(Container::custom(move |th: &Theme| {
                        let c = th.colors();
                        let (fill, fg) = match pinned {
                            Some(given) => given,
                            None if neutral => (c.surface_hover, c.text_secondary),
                            None => (c.accent_subtle, c.accent_text),
                        };
                        container::Style {
                            background: Some(bg(fill)),
                            text_color: Some(theme::color(fg)),
                            border: rounded(radius),
                            ..container::Style::default()
                        }
                    }))
                    .into()
            }
        };
        let face: Element<'a, Message> = match a.status {
            None => face,
            Some(p) => {
                let ring = sh.border_2;
                let dot = (side / 4.0).max(s.space_s);
                let dot = container(space().width(dot).height(dot)).padding(ring).class(Container::custom(
                    move |th: &Theme| {
                        let c = th.colors();
                        let fill = match p {
                            Presence::Online => c.success,
                            Presence::Away => c.warning,
                            Presence::Busy => c.danger,
                            Presence::Offline => c.text_disabled,
                        };
                        // the ring is a 2px border in the surface colour around the dot
                        container::Style {
                            background: Some(bg(fill)),
                            border: theme::outline(c.surface_base, ring, th.tokens().shape.full),
                            ..container::Style::default()
                        }
                    },
                ));
                // the dot's box sits in the corner; its ring overflows by 2px
                anchored(face, dot, Corner::BottomRight, Vector::new(ring, ring)).into()
            }
        };
        if a.ring {
            container(face)
                .padding(sh.border_2)
                .class(Container::fill_rounded(t.color.surface_base, radius + sh.border_2))
                .into()
        } else {
            face
        }
    }
}

/// How many avatars a stack shows before the "+N".
pub const STACK_MAX: usize = 3;

/// Overlapping avatars, each with a 2px ring, stepping 8px: at most three,
/// then a neutral "+N".
pub fn avatar_stack<'a, Message: 'a>(avatars: impl IntoIterator<Item = Avatar<'a>>) -> Element<'a, Message> {
    let t = theme::tokens();
    let s = &t.size;
    let all: Vec<Avatar<'a>> = avatars.into_iter().collect();
    let total = all.len();
    let size = all.first().map(|a| a.size).unwrap_or_default();
    // overlap by 8px; each ring adds 2px on both sides
    let mut row = Row::new().spacing(-(s.space_s + 2.0 * t.shape.border_2));
    let shown = total.min(STACK_MAX);
    for a in all.into_iter().take(shown) {
        row = row.push(a.size(size).ring());
    }
    if total > shown {
        row = row.push(avatar("").label(format!("+{}", total - shown)).neutral().size(size).ring());
    }
    row.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initials_take_first_and_last_words() {
        assert_eq!(initials("Sam Carter"), "SC");
        assert_eq!(initials("sam"), "S");
        assert_eq!(initials("Mary Ann van der Berg"), "MB");
        assert_eq!(initials("  "), "");
        assert_eq!(initials(""), "");
        assert_eq!(initials("nia.kim@example.org"), "NK");
        assert_eq!(initials("ნინო ბერიძე"), "ნბ");
        assert_eq!(initials("élodie durand"), "ÉD");
    }
}
