//! Apps and media: App card (grid, featured, row), Media player and Cover,
//! Install wizard. The demo data follows the design system's views.

use std::time::Duration;

use ewe::app::Core;
use ewe::prelude::*;
use ewe::theme::{Container, Text as TextClass};
use ewe::widget::{
    AppAction, AppInfo, AppSource, AppState, Player, PlayerCommand, Repeat, app_card, checkbox, column, container,
    cover, inline_alert, install_wizard, list, media_player, menu, menu_item, page, row, section_header, wizard_choice,
};

use crate::{Gallery, Message};

/// What the page's controls send.
#[derive(Debug, Clone, PartialEq)]
pub enum Msg {
    Player(PlayerCommand),
    App(&'static str, AppAction),
    OpenApp(&'static str),
    Back,
    Continue,
    Disk(usize),
    Encrypt(bool),
    Step(usize),
}

/// The page's demo state.
pub struct State {
    pub apps: Vec<(&'static str, AppInfo, AppState)>,
    pub player: Player,
    pub step: usize,
    pub disk: Option<usize>,
    pub encrypt: bool,
    /// The last thing a control asked for (tests read it).
    pub last: Option<Msg>,
}

impl Default for State {
    fn default() -> Self {
        let app = |name: &str, dev: &str, summary: &str, source: AppSource| {
            AppInfo::new(name, dev).summary(summary).source(source)
        };
        State {
            apps: vec![
                (
                    "gimp",
                    app(
                        "GIMP",
                        "The GIMP team",
                        "Create images and edit photographs.",
                        AppSource::Repository("extra".into()),
                    )
                    .size("92 MB"),
                    AppState::Available,
                ),
                (
                    "obsidian",
                    app(
                        "Obsidian",
                        "Obsidian",
                        "A private and flexible note-taking app that adapts to the way you think.",
                        AppSource::AppImage,
                    )
                    .size("301 MB"),
                    AppState::Installed,
                ),
                (
                    "steam",
                    app(
                        "Steam",
                        "Valve",
                        "Play and discuss thousands of games.",
                        AppSource::Repository("multilib".into()),
                    ),
                    AppState::Installing(0.48),
                ),
                (
                    "discord",
                    app("Discord", "Discord Inc.", "Chat, talk and hang out with friends.", AppSource::Aur)
                        .version("v0.0.62"),
                    AppState::UpdateAvailable,
                ),
                (
                    "zed",
                    app(
                        "Zed",
                        "Zed Industries",
                        "Written in Rust, built for pair programming. From the AUR.",
                        AppSource::Aur,
                    ),
                    AppState::Available,
                ),
                (
                    "firefox",
                    app("Firefox", "Mozilla", "Fast, private web browser", AppSource::Repository("extra".into()))
                        .size("238 MB"),
                    AppState::UpdateAvailable,
                ),
                (
                    "kitty",
                    app("kitty", "Kovid Goyal", "GPU terminal", AppSource::Repository("extra".into())).size("31 MB"),
                    AppState::Installed,
                ),
            ],
            player: Player {
                app: "Music".into(),
                app_icon: Some("music"),
                title: "Ruins of Light".into(),
                artist: "Kanaan".into(),
                album: Some("Downpour".into()),
                art: None,
                position: Duration::from_secs(102),
                length: Some(Duration::from_secs(268)),
                playing: true,
                shuffle: true,
                repeat: Repeat::Off,
                queue: Some((2, 12)),
                volume: None,
            },
            step: 2,
            disk: Some(0),
            encrypt: true,
            last: None,
        }
    }
}

impl State {
    pub fn update(&mut self, m: Msg) {
        self.last = Some(m.clone());
        match m {
            Msg::Player(c) => match c {
                PlayerCommand::Play => self.player.playing = true,
                PlayerCommand::Pause => self.player.playing = false,
                PlayerCommand::Seek(at) => self.player.position = at,
                PlayerCommand::Shuffle(on) => self.player.shuffle = on,
                PlayerCommand::Repeat(r) => self.player.repeat = r,
                PlayerCommand::Volume(v) => self.player.volume = Some(v),
                PlayerCommand::Previous | PlayerCommand::Next => {}
            },
            Msg::App(key, action) => {
                if let Some((_, _, state)) = self.apps.iter_mut().find(|(k, _, _)| *k == key) {
                    *state = match action {
                        AppAction::Install => AppState::Installing(0.0),
                        AppAction::Cancel | AppAction::Remove => AppState::Available,
                        AppAction::Update | AppAction::Open => AppState::Installed,
                    };
                }
            }
            Msg::OpenApp(_) => {}
            Msg::Back => self.step = self.step.saturating_sub(1),
            Msg::Continue => self.step = (self.step + 1).min(4),
            Msg::Disk(d) => self.disk = Some(d),
            Msg::Encrypt(on) => self.encrypt = on,
            Msg::Step(i) => self.step = i,
        }
    }

    fn app(&self, key: &str) -> (&AppInfo, AppState) {
        let (_, info, state) = self.apps.iter().find(|(k, _, _)| *k == key).expect("a demo app");
        (info, *state)
    }
}

fn card<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    container(content).padding(t.size.space_md).width(Length::Fill).class(Container::Card).into()
}

fn shown<'a>(e: impl Into<Element<'a, Message>>, caption_text: &'a str) -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    column![e.into(), caption(caption_text).class(TextClass::Muted)].spacing(t.size.space_s).into()
}

pub fn view<'a>(g: &'a Gallery, _core: &'a Core) -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    let st = &g.cards;
    let grid = |key: &'static str| {
        let (info, state) = st.app(key);
        app_card(info, state)
            .on_press(Message::Cards(Msg::OpenApp(key)))
            .on_action(move |a| Message::Cards(Msg::App(key, a)))
    };
    let cards = row![grid("gimp"), grid("obsidian"), grid("steam"), grid("discord")]
        .spacing(s.space_s + s.space_xs)
        .align_y(Alignment::Start)
        .wrap()
        .vertical_spacing(s.space_s + s.space_xs);
    let (zed, zed_state) = st.app("zed");
    let featured = app_card(zed, zed_state)
        .featured()
        .kicker("Editor’s pick")
        .headline("Zed, the fast editor")
        .on_press(Message::Cards(Msg::OpenApp("zed")))
        .on_action(|a| Message::Cards(Msg::App("zed", a)));
    let rows = list([grid("firefox").row().into(), grid("kitty").row().removable(true).into()]);

    let player = |p: &'a Player| media_player(Some(p)).on_command(|c| Message::Cards(Msg::Player(c)));
    let more = menu()
        .item(menu_item("Open Music").icon("app-window").on_press(Message::Press("open music")))
        .item(menu_item("Show the queue").icon("list-music").on_press(Message::Press("queue")));
    let players = row![
        shown(player(&st.player).menu(more), "Full · 360px"),
        column![
            shown(player(&st.player).compact().width(Length::Fixed(s.panel_sm)), "Compact, in quick settings"),
            shown(media_player::<Message>(None).width(Length::Fixed(s.panel_sm)), "Nothing playing"),
            shown(
                row![
                    Element::from(cover(None)),
                    Element::from(cover(None).compact(true)),
                    Element::from(cover(None).compact(true).idle(true))
                ]
                .spacing(s.space_md)
                .align_y(Alignment::Center),
                "Cover · placeholder, compact, nothing playing",
            ),
        ]
        .spacing(s.space_md),
    ]
    .spacing(s.space_lg)
    .align_y(Alignment::Start);

    let disk = |i: usize| st.disk == Some(i);
    let wizard = install_wizard(["Language", "Keyboard", "Disk", "Account", "Install"], st.step)
        .title("Where should ewe go?")
        .description("Choose a disk and how to use it. You can change your mind until the last step.")
        .push(
            wizard_choice("Erase Samsung 990 Pro and install ewe", disk(0))
                .icon("hard-drive")
                .description("1 TB · everything on this disk will be deleted")
                .on_press(Message::Cards(Msg::Disk(0))),
        )
        .push(
            wizard_choice("Install next to Windows", disk(1))
                .icon("split")
                .description("Uses 200 GB of free space on Samsung 990 Pro")
                .on_press(Message::Cards(Msg::Disk(1))),
        )
        .push(
            wizard_choice("Something else", disk(2))
                .icon("wrench")
                .description("Choose partitions yourself")
                .on_press(Message::Cards(Msg::Disk(2))),
        )
        .push(
            checkbox("Encrypt the disk", st.encrypt)
                .description("You’ll type a password when the computer starts.")
                .on_toggle(|on| Message::Cards(Msg::Encrypt(on))),
        )
        .push(
            inline_alert(ewe::theme::Tone::Danger, "3 partitions will be deleted")
                .icon("triangle-alert")
                .description("Windows (412 GB), Recovery (1 GB) and EFI (100 MB) on Samsung 990 Pro."),
        )
        .can_continue(st.disk.is_some())
        .on_back(Message::Cards(Msg::Back))
        .on_continue(Message::Cards(Msg::Continue))
        .on_select(|i| Message::Cards(Msg::Step(i)))
        .height(Length::Fixed(620.0));

    page()
        .title("Apps and media")
        .description("App card, Media player and Cover, Install wizard")
        .push(section_header("App card · install, open, installing, update").overline())
        .push(card(cards))
        .push(section_header("Featured").overline())
        .push(card(featured))
        .push(section_header("As a list row").overline())
        .push(card(container(rows).max_width(620.0)))
        .push(section_header("Media player").overline())
        .push(card(players))
        .push(section_header("Install wizard").overline())
        .push(wizard)
        .max_width(1100.0)
        .into()
}
