//! App card (`design/system/components/AppCard`): an app as Komble presents
//! it — a grid card, a list row, or the featured banner.
//!
//! ```ignore
//! use ewe::widget::{app_card, AppInfo, AppSource, AppState, AppAction};
//! let gimp = AppInfo::new("GIMP", "The GIMP team").summary("Create images and edit photographs.")
//!     .source(AppSource::Repository("extra".into())).size("92 MB");
//! app_card(&gimp, AppState::Available).on_press(Msg::Page("gimp")).on_action(Msg::App)    // grid card
//! app_card(&steam, AppState::Installing(0.48)).on_action(Msg::App)                       // progress + cancel
//! app_card(&firefox, AppState::UpdateAvailable).row().on_action(Msg::App)               // inside a `list`
//! app_card(&zed, AppState::Available).featured().kicker("Editor’s pick")
//!     .headline("Zed, the fast editor").reason("Written in Rust, built for pair programming.")
//! ```
//!
//! **Card:** 208px, 12px padding and gaps, `surface-raised`, 1px
//! `border-subtle`, `rounded`; `surface-hover` on hover. The top is the 48px
//! icon, the name (15px 600, truncated) and the developer (`caption`); the
//! summary is two lines of 13px `text-secondary`; the footer holds the source
//! Badge (a repository's name neutral, AUR `warning`, AppImage `info`), the
//! size or version, and one small button:
//!
//! | state | footer |
//! |---|---|
//! | [`AppState::Available`] | primary "Install" |
//! | [`AppState::Installed`] | secondary "Open" (ghost "Remove" when [`AppCard::removable`]) |
//! | [`AppState::Installing`] | "Installing… 48%" over a progress bar, and a cancel button |
//! | [`AppState::UpdateAvailable`] | a `warning` source badge, the version, secondary "Update" |
//!
//! **Row:** a List row — the icon, the name, "summary · source · size", and
//! the same button (with an "Update" badge before it when there is one).
//!
//! **Featured:** `gradient-ewellow` with `on-accent` text, a 64px icon on
//! `surface-base`, a kicker in `overline`, a 22px headline, a one-line reason
//! and the button inverted (`on-accent` fill, `accent` text); the sheep mark
//! at 8% in the corner. One per page at most.
//!
//! The card is one control that opens the app's page (`on_press`); its button
//! is a separate one (`on_action`, with the [`AppAction`] it asks for).

use iced::widget::{Column, button as iced_button, column, container, row, text};
use iced::{Alignment, Length, Padding, Vector};

use crate::focus::{Ring, focusable};
use crate::icon::icon;
use crate::theme::{self, Button as BtnClass, Container, GradientRole, Text as TextClass, Tone};
use crate::typography::{Type, styled};
use crate::widget::badge::badge;
use crate::widget::button::{Variant, button, icon_button};
use crate::widget::ellipsis::ellipsis;
use crate::widget::list::list_row;
use crate::widget::media::{Artwork, artwork};
use crate::widget::paint::{Corner, anchored};
use crate::widget::progress::progress;
use crate::widget::size::ControlSize;
use crate::{Element, font};

/// Where an app comes from: what its source badge says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppSource {
    /// A pacman repository ("extra", "ewe"): a neutral badge with its name.
    Repository(String),
    /// The AUR, built from source: `warning`.
    Aur,
    /// An AppImage: `info`.
    AppImage,
    /// Anything else, neutral.
    Other(String),
}

impl AppSource {
    /// The badge's label.
    pub fn label(&self) -> String {
        match self {
            AppSource::Repository(r) | AppSource::Other(r) => r.clone(),
            AppSource::Aur => "AUR".into(),
            AppSource::AppImage => "AppImage".into(),
        }
    }
    /// The badge's tone.
    pub fn tone(&self) -> Tone {
        match self {
            AppSource::Repository(_) | AppSource::Other(_) => Tone::Neutral,
            AppSource::Aur => Tone::Warning,
            AppSource::AppImage => Tone::Info,
        }
    }
}

/// An app, as Komble knows it.
#[derive(Debug, Clone, PartialEq)]
pub struct AppInfo {
    pub name: String,
    pub developer: String,
    /// The app's icon; a neutral `package` tile when there is none.
    pub icon: Option<Artwork>,
    pub summary: String,
    pub source: AppSource,
    /// "92 MB".
    pub size: Option<String>,
    /// "0.0.62" — shown when an update is available (or there is no size).
    pub version: Option<String>,
}

impl AppInfo {
    /// An app with a name and a developer; the rest is optional.
    pub fn new(name: impl Into<String>, developer: impl Into<String>) -> AppInfo {
        AppInfo {
            name: name.into(),
            developer: developer.into(),
            icon: None,
            summary: String::new(),
            source: AppSource::Other(String::new()),
            size: None,
            version: None,
        }
    }
    pub fn icon(mut self, icon: impl Into<Artwork>) -> Self {
        self.icon = Some(icon.into());
        self
    }
    pub fn summary(mut self, s: impl Into<String>) -> Self {
        self.summary = s.into();
        self
    }
    pub fn source(mut self, s: AppSource) -> Self {
        self.source = s;
        self
    }
    pub fn size(mut self, s: impl Into<String>) -> Self {
        self.size = Some(s.into());
        self
    }
    pub fn version(mut self, v: impl Into<String>) -> Self {
        self.version = Some(v.into());
        self
    }
}

/// Where the app stands on this computer.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum AppState {
    /// Not installed: "Install".
    #[default]
    Available,
    /// Installing, 0–1: a progress bar and a cancel button.
    Installing(f32),
    /// Installed: "Open" (or "Remove").
    Installed,
    /// Installed with an update: "Update".
    UpdateAvailable,
}

/// What the card's button asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppAction {
    Install,
    Open,
    Update,
    Remove,
    /// Stop an install that is running.
    Cancel,
}

/// The three ways to show an app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AppCardVariant {
    /// The 208px grid card.
    #[default]
    Card,
    /// A List row (put it in a `list`).
    Row,
    /// The featured banner.
    Featured,
}

/// An app card. Build with [`app_card`].
pub struct AppCard<'a, Message> {
    app: &'a AppInfo,
    state: AppState,
    variant: AppCardVariant,
    removable: bool,
    kicker: Option<String>,
    headline: Option<String>,
    reason: Option<String>,
    on_press: Option<Message>,
    on_action: Option<Box<dyn Fn(AppAction) -> Message + 'a>>,
}

/// `app` in `state`, as a grid card.
pub fn app_card<'a, Message>(app: &'a AppInfo, state: AppState) -> AppCard<'a, Message> {
    AppCard {
        app,
        state,
        variant: AppCardVariant::Card,
        removable: false,
        kicker: None,
        headline: None,
        reason: None,
        on_press: None,
        on_action: None,
    }
}

impl<'a, Message: Clone + 'a> AppCard<'a, Message> {
    pub fn variant(mut self, v: AppCardVariant) -> Self {
        self.variant = v;
        self
    }
    /// Shorthand for `.variant(AppCardVariant::Row)`.
    pub fn row(self) -> Self {
        self.variant(AppCardVariant::Row)
    }
    /// Shorthand for `.variant(AppCardVariant::Featured)`.
    pub fn featured(self) -> Self {
        self.variant(AppCardVariant::Featured)
    }
    /// Installed apps offer a ghost "Remove" instead of "Open" (Komble's
    /// Installed page).
    pub fn removable(mut self, removable: bool) -> Self {
        self.removable = removable;
        self
    }
    /// The featured banner's kicker ("Editor’s pick").
    pub fn kicker(mut self, k: impl Into<String>) -> Self {
        self.kicker = Some(k.into());
        self
    }
    /// The featured banner's headline (default: the app's name).
    pub fn headline(mut self, h: impl Into<String>) -> Self {
        self.headline = Some(h.into());
        self
    }
    /// The featured banner's one-line reason (default: the summary).
    pub fn reason(mut self, r: impl Into<String>) -> Self {
        self.reason = Some(r.into());
        self
    }
    /// Open the app's page: the whole card (or row, or banner) is the link.
    pub fn on_press(mut self, m: Message) -> Self {
        self.on_press = Some(m);
        self
    }
    pub fn on_press_maybe(mut self, m: Option<Message>) -> Self {
        self.on_press = m;
        self
    }
    /// The button: install, open, update, remove, or cancel an install.
    /// Without it the button is disabled.
    pub fn on_action(mut self, f: impl Fn(AppAction) -> Message + 'a) -> Self {
        self.on_action = Some(Box::new(f));
        self
    }

    /// The button's action, label and look in this state.
    fn button_spec(&self) -> Option<(AppAction, String, Variant, Option<&'static str>)> {
        Some(match self.state {
            AppState::Available => (AppAction::Install, crate::tr!("libewe-app-install"), Variant::Primary, None),
            AppState::Installed if self.removable => {
                (AppAction::Remove, crate::tr!("libewe-remove"), Variant::Ghost, None)
            }
            AppState::Installed => (AppAction::Open, crate::tr!("libewe-app-open"), Variant::Secondary, None),
            AppState::UpdateAvailable => {
                (AppAction::Update, crate::tr!("libewe-app-update"), Variant::Secondary, Some("download"))
            }
            AppState::Installing(_) => return None,
        })
    }

    fn act(&self, a: AppAction) -> Option<Message> {
        self.on_action.as_ref().map(|f| f(a))
    }
}

/// The app's icon at `side`: its own artwork, or the neutral placeholder.
fn app_icon<'a, Message: 'a>(art: Option<&Artwork>, side: f32, on_accent: bool) -> Element<'a, Message> {
    match art {
        Some(a) => artwork(a, side, 0.0),
        None => {
            // `.ewe-appicon`: a 22% radius, the glyph at 55%
            container(icon("package").px(side * 0.55).class(TextClass::Primary))
                .center(side)
                .class(Container::AppIcon { radius: side * 0.22, on_accent })
                .into()
        }
    }
}

/// "· 92 MB" beside the badge.
fn meta_line(app: &AppInfo, state: AppState) -> Option<String> {
    let v = match state {
        AppState::UpdateAvailable => app.version.clone().or_else(|| app.size.clone()),
        _ => app.size.clone().or_else(|| app.version.clone()),
    };
    v.filter(|v| !v.is_empty())
}

impl<'a, Message: Clone + 'a> From<AppCard<'a, Message>> for Element<'a, Message> {
    fn from(c: AppCard<'a, Message>) -> Self {
        match c.variant {
            AppCardVariant::Card => grid_card(c),
            AppCardVariant::Row => list_card(c),
            AppCardVariant::Featured => banner(c),
        }
    }
}

fn source_badge<'a, Message: 'a>(app: &AppInfo, state: AppState) -> Element<'a, Message> {
    let tone = if state == AppState::UpdateAvailable { Tone::Warning } else { app.source.tone() };
    badge(app.source.label()).tone(tone).into()
}

fn installing<'a, Message: Clone + 'a>(c: &AppCard<'a, Message>, value: f32) -> Element<'a, Message> {
    let t = theme::tokens();
    let s = &t.size;
    let pct = (value.clamp(0.0, 1.0) * 100.0).round() as i64;
    let label = text(crate::tr!("libewe-app-installing", percent = pct))
        .size(s.font_s)
        .line_height(iced::Pixels(s.line_s))
        .font(font::SANS)
        .class(TextClass::Muted);
    let bar = column![label, progress(pct as f32)].spacing(s.space_xs).width(Length::Fill);
    row![
        bar,
        icon_button("x", crate::tr!("libewe-app-cancel-install", name = c.app.name.clone()))
            .size(ControlSize::Sm)
            .on_press_maybe(c.act(AppAction::Cancel)),
    ]
    .spacing(s.space_s)
    .align_y(Alignment::Center)
    .into()
}

fn action_button<'a, Message: Clone + 'a>(c: &AppCard<'a, Message>, size: ControlSize) -> Option<Element<'a, Message>> {
    let (action, label, variant, glyph) = c.button_spec()?;
    let variant = if c.variant == AppCardVariant::Featured { Variant::Inverse } else { variant };
    // the banner's button always says what it does with an icon
    let glyph =
        if c.variant == AppCardVariant::Featured && action == AppAction::Install { Some("download") } else { glyph };
    let mut b = button(label).variant(variant).size(size).on_press_maybe(c.act(action));
    if let Some(g) = glyph {
        b = b.icon(g);
    }
    Some(b.into())
}

fn grid_card<'a, Message: Clone + 'a>(c: AppCard<'a, Message>) -> Element<'a, Message> {
    let t = theme::tokens();
    let s = &t.size;
    let app = c.app;
    let gap = s.space_s + s.space_xs;
    let top = row![
        app_icon(app.icon.as_ref(), s.icon_3xl, false),
        column![
            ellipsis(app.name.clone()).style(Type::H4).class(TextClass::Primary).width(Length::Fill),
            ellipsis(app.developer.clone()).style(Type::Caption).class(TextClass::Muted).width(Length::Fill),
        ]
        .spacing(s.space_xxs)
        .width(Length::Fill),
    ]
    .spacing(gap)
    .align_y(Alignment::Start);
    // two lines, and two lines tall even when shorter (cards line up)
    let summary = ellipsis(app.summary.clone())
        .lines(2)
        .style(Type::Body)
        .class(TextClass::Secondary)
        .width(Length::Fill)
        .height(2.0 * s.line_md);
    let foot: Element<'a, Message> = match c.state {
        AppState::Installing(v) => installing(&c, v),
        state => {
            let mut meta =
                row![source_badge(app, state)].spacing(s.space_xs).align_y(Alignment::Center).width(Length::Fill);
            if let Some(m) = meta_line(app, state) {
                meta = meta.push(ellipsis(format!("· {m}")).style(Type::Caption).class(TextClass::Muted));
            }
            let mut foot = row![meta].spacing(s.space_s).align_y(Alignment::Center);
            if let Some(b) = action_button(&c, ControlSize::Sm) {
                foot = foot.push(b);
            }
            foot.into()
        }
    };
    let content = container(column![top, summary, foot].spacing(gap).width(Length::Fill)).padding(gap);
    // `.ewe-appcard`: 6 × control-lg + space-md
    let width = 6.0 * s.control_lg + s.space_md;
    let Some(on_press) = c.on_press.clone() else {
        // not a link: the card at rest (iced would draw a button without a message disabled)
        return container(content).width(width).class(Container::Card).into();
    };
    let b = iced_button(content)
        .padding(0)
        .width(width)
        .on_press(on_press.clone())
        .class(BtnClass::Card { selected: false, pane: false });
    focusable(b).on_activate(on_press).ring(Ring::Outside).radius(t.shape.rounded).into()
}

fn list_card<'a, Message: Clone + 'a>(c: AppCard<'a, Message>) -> Element<'a, Message> {
    let t = theme::tokens();
    let s = &t.size;
    let app = c.app;
    let mut parts: Vec<String> = Vec::new();
    if !app.summary.is_empty() {
        parts.push(app.summary.clone());
    }
    let source = app.source.label();
    if !source.is_empty() {
        parts.push(source);
    }
    if let Some(m) = meta_line(app, c.state) {
        parts.push(m);
    }
    let mut r = list_row(app.name.clone()).description(parts.join(" · ")).leading(app_icon(
        app.icon.as_ref(),
        s.icon_2xl,
        false,
    ));
    match c.state {
        AppState::Installing(v) => {
            let pct = (v.clamp(0.0, 1.0) * 100.0).round();
            r = r.trailing(container(progress(pct)).width(4.0 * s.control_lg)).trailing(
                icon_button("x", crate::tr!("libewe-app-cancel-install", name = app.name.clone()))
                    .size(ControlSize::Sm)
                    .on_press_maybe(c.act(AppAction::Cancel)),
            );
        }
        AppState::UpdateAvailable => {
            r = r.trailing(badge(crate::tr!("libewe-app-update")).tone(Tone::Warning));
            if let Some(b) = action_button(&c, ControlSize::Sm) {
                r = r.trailing(b);
            }
        }
        _ => {
            if let Some(b) = action_button(&c, ControlSize::Sm) {
                r = r.trailing(b);
            }
        }
    }
    r.on_press_maybe(c.on_press.clone()).into()
}

fn banner<'a, Message: Clone + 'a>(c: AppCard<'a, Message>) -> Element<'a, Message> {
    let t = theme::tokens();
    let s = &t.size;
    let app = c.app;
    let mut words = Column::new().spacing(s.space_xs).width(Length::Fill);
    if let Some(k) = &c.kicker {
        words = words.push(crate::typography::overline(k).class(TextClass::OnAccentFaded(0.72)));
    }
    words =
        words.push(styled(Type::H2, c.headline.clone().unwrap_or_else(|| app.name.clone())).class(TextClass::OnAccent));
    let reason = c.reason.clone().unwrap_or_else(|| app.summary.clone());
    if !reason.is_empty() {
        words = words.push(ellipsis(reason).style(Type::Body).class(TextClass::OnAccentFaded(0.8)).width(Length::Fill));
    }
    let mut line =
        row![app_icon(app.icon.as_ref(), s.icon_4xl, true), words].spacing(s.space_md).align_y(Alignment::Center);
    match c.state {
        AppState::Installing(v) => {
            let pct = (v.clamp(0.0, 1.0) * 100.0).round();
            line = line.push(container(progress(pct)).width(4.0 * s.control_lg));
        }
        _ => {
            if let Some(b) = action_button(&c, ControlSize::Lg) {
                line = line.push(b);
            }
        }
    }
    let radius = t.shape.rounded + s.space_xs;
    // the sheep at 8%, 144px, hanging off the bottom-right corner
    let sheep_side = 3.0 * s.control_2xl;
    let sheep = crate::widget::shell::faded_mark(sheep_side, false, TextClass::OnAccent, 0.08);
    let body = container(line).padding(Padding::from([s.space_md, s.space_lg])).width(Length::Fill);
    let hero = container(anchored(body, sheep, Corner::BottomRight, Vector::new(s.space_md, s.space_lg)))
        .width(Length::Fill)
        .clip(true)
        .class(Container::Gradient { gradient: GradientRole::Ewellow, radius });
    match c.on_press {
        Some(m) => {
            let b = iced_button(hero).padding(0).width(Length::Fill).on_press(m.clone()).class(BtnClass::Plain);
            focusable(b).on_activate(m).ring(Ring::Outside).radius(radius).into()
        }
        None => hero.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources_pick_their_badge_tone() {
        assert_eq!(AppSource::Repository("extra".into()).tone(), Tone::Neutral);
        assert_eq!(AppSource::Aur.tone(), Tone::Warning);
        assert_eq!(AppSource::AppImage.tone(), Tone::Info);
        assert_eq!(AppSource::Aur.label(), "AUR");
    }

    #[test]
    fn the_footer_names_the_version_for_updates_and_the_size_otherwise() {
        let app = AppInfo::new("Discord", "Discord Inc.").size("96 MB").version("v0.0.62");
        assert_eq!(meta_line(&app, AppState::UpdateAvailable).as_deref(), Some("v0.0.62"));
        assert_eq!(meta_line(&app, AppState::Available).as_deref(), Some("96 MB"));
        assert_eq!(meta_line(&AppInfo::new("x", "y"), AppState::Installed), None);
    }

    #[test]
    fn each_state_offers_its_one_action() {
        let app = AppInfo::new("GIMP", "The GIMP team");
        let spec = |state, removable| {
            app_card::<()>(&app, state).removable(removable).button_spec().map(|(a, _, v, _)| (a, v))
        };
        assert_eq!(spec(AppState::Available, false), Some((AppAction::Install, Variant::Primary)));
        assert_eq!(spec(AppState::Installed, false), Some((AppAction::Open, Variant::Secondary)));
        assert_eq!(spec(AppState::Installed, true), Some((AppAction::Remove, Variant::Ghost)));
        assert_eq!(spec(AppState::UpdateAvailable, false), Some((AppAction::Update, Variant::Secondary)));
        assert_eq!(spec(AppState::Installing(0.4), false), None);
    }
}
