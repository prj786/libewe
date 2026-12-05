//! Wallpaper picker (`design/system/components/WallpaperPicker`): the current
//! desktop and the pictures to choose from or add (Settings → Wallpaper).
//!
//! ```ignore
//! use ewe::widget::{wallpaper_picker, Wallpaper, WallpaperSettings};
//! wallpaper_picker(&self.wallpapers, self.wallpaper.clone())   // the app reads them; no ewe.conf here
//!     .on_change(Msg::Wallpaper)     // Fn(WallpaperSettings): a picture, Fit, Follow the scheme, interval
//!     .on_add(Msg::ChooseFile)       // the dashed "Add picture" tile
//! ```
//!
//! **Preview:** the wallpaper at 16:9 with a miniature bar on top (`glass-base`,
//! `control-sm` tall), `rounded`, a `border-subtle` outline. **Grid:** four
//! columns of 16:10 thumbnails 12px apart, `primary` radius, the name below in
//! 12px `text-secondary`; hover turns the edge `text-muted`; the picked one has
//! a 2px `accent` border with a 2px `surface-base` gap inside, an 18px
//! `accent` check badge in its top-right corner, and its name in
//! `text-primary` 500. **Add picture:** a dashed `border-strong` tile with a
//! `plus`. **Options:** a list — Fit, Follow the scheme (take colours from the
//! wallpaper) and the change interval.
//!
//! The thumbnails are 16:10 of the picker's width (640px by default — the
//! card's; iced has no aspect-ratio box, so the width is set, not taken).
//! Arrows move between the pictures (a radio group).

use std::time::Duration;

use iced::widget::{Column, Row, button as iced_button, column, container, image, space, stack};
use iced::{ContentFit, Length, Padding};

use crate::Element;
use crate::focus::{self, Ring, focusable};
use crate::icon::icon;
use crate::theme::{self, Button as BtnClass, Container, Text as TextClass};
use crate::typography::Type;
use crate::widget::ellipsis::ellipsis;
use crate::widget::list::{list, list_row};
use crate::widget::marks::dashed_box;
use crate::widget::paint::clipped;
use crate::widget::settings::value_menu;
use crate::widget::switch::switch;

/// One picture to choose.
#[derive(Debug, Clone, PartialEq)]
pub struct Wallpaper {
    /// What identifies it (its path).
    pub id: String,
    /// Its file name or title, under the thumbnail.
    pub name: String,
    /// The picture (a thumbnail is enough); black while it loads.
    pub image: Option<image::Handle>,
}

impl Wallpaper {
    pub fn new(id: impl Into<String>, name: impl Into<String>, image: Option<image::Handle>) -> Wallpaper {
        Wallpaper { id: id.into(), name: name.into(), image }
    }
}

/// How the picture covers the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WallpaperFit {
    /// Covers the screen, cropping the edges.
    #[default]
    Fill,
    /// The whole picture, with bars if needed.
    Fit,
    /// At its own size, in the middle.
    Center,
    /// Repeated across the screen.
    Tile,
}

impl WallpaperFit {
    pub const ALL: [WallpaperFit; 4] =
        [WallpaperFit::Fill, WallpaperFit::Fit, WallpaperFit::Center, WallpaperFit::Tile];

    /// The option's label, in the person's language.
    pub fn label(self) -> String {
        crate::tr!(match self {
            WallpaperFit::Fill => "libewe-wallpaper-fit-fill",
            WallpaperFit::Fit => "libewe-wallpaper-fit-fit",
            WallpaperFit::Center => "libewe-wallpaper-fit-center",
            WallpaperFit::Tile => "libewe-wallpaper-fit-tile",
        })
    }
}

/// How often the wallpaper changes by itself: `None` is never.
pub type ChangeInterval = Option<Duration>;

/// "Never", "15 minutes", "1 hour".
pub fn interval_label(i: ChangeInterval) -> String {
    match i {
        None => crate::tr!("libewe-interval-never"),
        Some(d) => {
            let minutes = d.as_secs() / 60;
            if minutes >= 60 && minutes % 60 == 0 {
                crate::tr!("libewe-interval-hours", count = (minutes / 60) as i64)
            } else {
                crate::tr!("libewe-interval-minutes", count = minutes as i64)
            }
        }
    }
}

/// Everything the picker sets.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct WallpaperSettings {
    /// The picture in use ([`Wallpaper::id`]).
    pub value: Option<String>,
    pub fit: WallpaperFit,
    /// Take the scheme's colours from the wallpaper.
    pub follow_scheme: bool,
    pub interval: ChangeInterval,
}

/// A wallpaper picker. Build with [`wallpaper_picker`].
pub struct WallpaperPicker<'a, Message> {
    wallpapers: &'a [Wallpaper],
    settings: WallpaperSettings,
    intervals: Vec<ChangeInterval>,
    on_change: Option<std::rc::Rc<dyn Fn(WallpaperSettings) -> Message + 'a>>,
    on_add: Option<Message>,
    width: f32,
    preview: bool,
}

/// The picker over `wallpapers`, set to `settings`.
pub fn wallpaper_picker<'a, Message>(
    wallpapers: &'a [Wallpaper],
    settings: WallpaperSettings,
) -> WallpaperPicker<'a, Message> {
    let min = |m: u64| Some(Duration::from_secs(m * 60));
    WallpaperPicker {
        wallpapers,
        settings,
        intervals: vec![None, min(15), min(60), min(24 * 60)],
        on_change: None,
        on_add: None,
        // the card's width
        width: 640.0,
        preview: true,
    }
}

impl<'a, Message: Clone + 'a> WallpaperPicker<'a, Message> {
    /// The new settings: a picture picked, Fit, Follow the scheme or the
    /// interval changed. Without it the picker only shows.
    pub fn on_change(mut self, f: impl Fn(WallpaperSettings) -> Message + 'a) -> Self {
        self.on_change = Some(std::rc::Rc::new(f));
        self
    }
    /// The "Add picture" tile (open the file picker). Without it there is no tile.
    pub fn on_add(mut self, m: Message) -> Self {
        self.on_add = Some(m);
        self
    }
    /// The intervals offered (default: never, 15 minutes, 1 hour, 1 day).
    pub fn intervals(mut self, i: impl IntoIterator<Item = ChangeInterval>) -> Self {
        self.intervals = i.into_iter().collect();
        self
    }
    /// The picker's width (default 640px); the thumbnails follow it.
    pub fn width(mut self, w: f32) -> Self {
        self.width = w;
        self
    }
    /// Show the large preview of the current wallpaper (default true).
    pub fn preview(mut self, show: bool) -> Self {
        self.preview = show;
        self
    }
}

fn picture<'a, Message: 'a>(img: Option<&image::Handle>, w: f32, h: f32, radius: f32) -> Element<'a, Message> {
    match img {
        // in a layer cut to its box: the software renderer draws a covering
        // image past its own bounds
        Some(handle) => {
            clipped(image(handle.clone()).content_fit(ContentFit::Cover).width(w).height(h).border_radius(radius))
        }
        None => container(space())
            .width(w)
            .height(h)
            .class(Container::fill_rounded(theme::tokens().color.black, radius))
            .into(),
    }
}

impl<'a, Message: Clone + 'a> From<WallpaperPicker<'a, Message>> for Element<'a, Message> {
    fn from(p: WallpaperPicker<'a, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let sh = &t.shape;
        let gap = s.space_s + s.space_xs;
        let mut col = Column::new().spacing(s.space_md).width(p.width);

        let current = p.settings.value.as_deref().and_then(|v| p.wallpapers.iter().find(|w| w.id == v));
        if p.preview {
            let (w, h) = (p.width, p.width * 9.0 / 16.0);
            let bar = container(space()).width(Length::Fill).height(s.control_sm).class(Container::fill_rounded(
                t.color.glass_base,
                iced::border::Radius {
                    top_left: sh.rounded,
                    top_right: sh.rounded,
                    bottom_right: 0.0,
                    bottom_left: 0.0,
                },
            ));
            let outline = container(space()).width(w).height(h).class(Container::Outline { radius: sh.rounded });
            col = col.push(stack![picture(current.and_then(|c| c.image.as_ref()), w, h, sh.rounded), bar, outline]);
        }

        // the grid: four columns, 16:10
        let tile_w = ((p.width - 3.0 * gap) / 4.0).floor();
        let tile_h = (tile_w * 10.0 / 16.0).floor();
        let mut tiles: Vec<Element<'a, Message>> = Vec::new();
        for wp in p.wallpapers {
            let selected = current.is_some_and(|c| c.id == wp.id);
            let (edge, inner_r) = if selected {
                (sh.border_2, sh.primary - sh.border_2)
            } else {
                (sh.border_1, sh.primary - sh.border_1)
            };
            let img: Element<'a, Message> = if selected {
                // the 2px `surface-base` gap inside the accent border
                let gapped = sh.border_2;
                let pic = picture(
                    wp.image.as_ref(),
                    tile_w - 2.0 * (edge + gapped),
                    tile_h - 2.0 * (edge + gapped),
                    inner_r - gapped,
                );
                let check = container(icon("check").px(s.icon_xs).class(TextClass::OnAccent))
                    .center(s.line_md)
                    .class(Container::Badge { tone: theme::Tone::Accent, solid: true });
                let badge = container(check)
                    .padding(Padding { top: s.space_xs - edge, right: s.space_xs - edge, ..Padding::ZERO })
                    .align_right(Length::Fill);
                stack![
                    container(pic).padding(gapped).class(Container::fill_rounded(t.color.surface_base, inner_r)),
                    badge
                ]
                .into()
            } else {
                picture(wp.image.as_ref(), tile_w - 2.0 * edge, tile_h - 2.0 * edge, inner_r)
            };
            let pick =
                p.on_change.as_ref().map(|f| f(WallpaperSettings { value: Some(wp.id.clone()), ..p.settings.clone() }));
            let thumb = iced_button(img)
                .padding(edge)
                .width(tile_w)
                .height(tile_h)
                .on_press_maybe(pick.clone())
                .class(BtnClass::Thumb { selected });
            let thumb = focusable(thumb).on_activate_maybe(pick).ring(Ring::Outside).radius(sh.primary);
            let name = ellipsis(wp.name.clone())
                .style(if selected { Type::Label } else { Type::Caption })
                .size(s.font_s)
                .line_height(iced::Pixels(s.line_s))
                .class(if selected { TextClass::Primary } else { TextClass::Secondary })
                .width(Length::Fill);
            tiles.push(
                column![thumb, container(name).padding(Padding::from([0.0, s.space_xxs]))]
                    .spacing(s.space_xs)
                    .width(tile_w)
                    .into(),
            );
        }
        if let Some(m) = p.on_add.clone() {
            let add = dashed_box(
                container(icon("plus").px(s.icon_lg).class(TextClass::Secondary)).center(Length::Fill),
                sh.primary,
            );
            let tile = iced_button(container(add).width(tile_w).height(tile_h))
                .padding(0)
                .on_press(m.clone())
                .class(BtnClass::Plain);
            let tile = focusable(tile).on_activate(m).ring(Ring::Outside).radius(sh.primary);
            let name = ellipsis(crate::tr!("libewe-wallpaper-add"))
                .size(s.font_s)
                .line_height(iced::Pixels(s.line_s))
                .class(TextClass::Secondary)
                .width(Length::Fill);
            tiles.push(
                column![tile, container(name).padding(Padding::from([0.0, s.space_xxs]))]
                    .spacing(s.space_xs)
                    .width(tile_w)
                    .into(),
            );
        }
        let mut grid = Column::new().spacing(gap);
        let mut tiles = tiles.into_iter().peekable();
        while tiles.peek().is_some() {
            let line: Vec<Element<'a, Message>> = tiles.by_ref().take(4).collect();
            grid = grid.push(Row::with_children(line).spacing(gap));
        }
        col = col.push(focus::group(grid).axis(focus::Axis::Horizontal));

        // the options
        let set = p.settings.clone();
        let f = p.on_change.clone();
        let fit = {
            let mut v = value_menu(WallpaperFit::ALL.map(|x| (x, x.label())), set.fit);
            if let Some(f) = f.clone() {
                let set = set.clone();
                v = v.on_change(move |fit| f(WallpaperSettings { fit, ..set.clone() }));
            }
            v
        };
        let follow = {
            let mut sw = switch(set.follow_scheme);
            if let Some(f) = f.clone() {
                let set = set.clone();
                sw = sw.on_toggle(move |on| f(WallpaperSettings { follow_scheme: on, ..set.clone() }));
            }
            sw
        };
        let interval = {
            let mut v = value_menu(p.intervals.iter().map(|i| (*i, interval_label(*i))), set.interval);
            if let Some(f) = f {
                let set = set.clone();
                v = v.on_change(move |interval| f(WallpaperSettings { interval, ..set.clone() }));
            }
            v
        };
        col = col.push(list([
            list_row(crate::tr!("libewe-wallpaper-fit")).tile("scan").trailing(fit).into(),
            list_row(crate::tr!("libewe-wallpaper-follow"))
                .description(crate::tr!("libewe-wallpaper-follow-description"))
                .tile("palette")
                .trailing(follow)
                .into(),
            list_row(crate::tr!("libewe-wallpaper-interval")).tile("timer").trailing(interval).into(),
        ]));
        col.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intervals_read_in_minutes_or_hours() {
        assert!(!interval_label(None).is_empty());
        assert_eq!(interval_label(Some(Duration::from_secs(15 * 60))), "15 minutes");
        assert_eq!(interval_label(Some(Duration::from_secs(3600))), "1 hour");
        assert_eq!(interval_label(Some(Duration::from_secs(24 * 3600))), "24 hours");
    }
}
