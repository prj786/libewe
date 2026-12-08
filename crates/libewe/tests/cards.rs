//! The app-side cards under `iced_test::Simulator`: the install wizard's Back
//! and Continue, the media player's seek bar (one seek, on release, and it
//! doesn't fight the drag), the Wi-Fi password row, the Bluetooth pairing
//! dialog, the revert countdown, the app card's two controls, the date and
//! time picker's bounds, and the settings rows.

use std::borrow::Cow;
use std::sync::Once;
use std::time::{Duration, Instant};

use ewe::iced::keyboard::key::Named;
use ewe::iced::{Event, Point, Settings, Size, mouse};
use ewe::widget::calendar::{date, time};
use ewe::widget::{
    AccessibilitySettings, AppAction, AppInfo, AppSource, AppState, BluetoothDevice, CornerPreset, DateTime,
    Granularity, Look, Network, PairingRequest, Player, PlayerCommand, RevertCountdown, WifiState, accessibility_modes,
    app_card, bluetooth_pairing, button, column, date_time_picker, install_wizard, look_presets, media_player, modal,
    notification, value_menu, wifi_picker,
};
use ewe::{Element, Renderer, Theme};
use iced_test::Simulator;

#[derive(Debug, Clone, PartialEq)]
enum Msg {
    Back,
    Continue,
    Player(PlayerCommand),
    Join(String, Option<String>),
    Input(String),
    Reveal(bool),
    Close,
    Accept,
    Reject,
    Keep,
    Revert,
    Open,
    App(AppAction),
    When(DateTime),
    Pick(&'static str),
    Look(Look),
    Modes(AccessibilitySettings),
}

fn sim<'a>(el: impl Into<Element<'a, Msg>>) -> Simulator<'a, Msg, Theme, Renderer> {
    static BACKEND: Once = Once::new();
    // SAFETY: set once, before any simulator (and so any renderer) exists.
    BACKEND.call_once(|| unsafe { std::env::set_var("ICED_TEST_BACKEND", "tiny-skia") });
    let settings = Settings {
        fonts: ewe::font::FILES.iter().map(|f| Cow::Borrowed(*f)).collect(),
        default_font: ewe::font::SANS,
        ..Settings::default()
    };
    // what the runtime wraps every view in: Tab, Shift+Tab, Escape
    Simulator::with_size(settings, Size::new(900.0, 700.0), ewe::focus::scope(el.into()))
}

fn key(s: &mut Simulator<'_, Msg, Theme, Renderer>, named: Named) {
    let _ = s.tap_key(ewe::iced::keyboard::Key::Named(named));
}

fn messages(s: Simulator<'_, Msg, Theme, Renderer>) -> Vec<Msg> {
    s.into_messages().collect()
}

// ---------------------------------------------------------------------------
// Install wizard
// ---------------------------------------------------------------------------

const STEPS: [&str; 5] = ["Language", "Keyboard", "Disk", "Account", "Install"];

#[test]
fn continue_waits_for_a_complete_step_and_back_goes_back() {
    let w = install_wizard(STEPS, 2).title("Where should ewe go?").on_back(Msg::Back).on_continue(Msg::Continue);
    let mut s = sim(w.can_continue(false));
    s.click("Continue").unwrap();
    assert!(s.find("Step 3 of 5").is_ok(), "the footer counts from one");
    s.click("Back").unwrap();
    assert_eq!(messages(s), [Msg::Back], "Continue sends nothing while the step is incomplete");

    let w = install_wizard(STEPS, 2).title("Where should ewe go?").on_back(Msg::Back).on_continue(Msg::Continue);
    let mut s = sim(w.can_continue(true));
    s.click("Continue").unwrap();
    assert_eq!(messages(s), [Msg::Continue]);
}

#[test]
fn the_first_step_has_no_back() {
    let mut s = sim(install_wizard(STEPS, 0).title("Choose your language").on_back(Msg::Back).can_continue(true));
    assert!(s.find("Back").is_err());
    assert!(s.find("Continue").is_ok());
}

// ---------------------------------------------------------------------------
// Media player: the seek bar
// ---------------------------------------------------------------------------

fn playing() -> Player {
    Player {
        app: "Music".into(),
        title: "Ruins of Light".into(),
        artist: "Kanaan".into(),
        position: Duration::from_secs(102),
        length: Some(Duration::from_secs(268)),
        playing: true,
        ..Player::default()
    }
}

#[test]
fn the_seek_bar_seeks_once_on_release_and_follows_the_drag() {
    let p = playing();
    let mut s = sim(media_player(Some(&p)).on_command(Msg::Player));
    // the bar reports the time it shows: find it by the position
    let bar = s.find("1:42").unwrap().bounds();
    let y = bar.y + 10.0; // inside the thumb's band
    let at = |k: f32| Point::new(bar.x + k * bar.width, y);
    s.point_at(at(0.25));
    let _ = s.simulate([Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))]);
    s.point_at(at(0.75));
    let _ = s.simulate([Event::Mouse(mouse::Event::CursorMoved { position: at(0.75) })]);
    // while held, the player's position (still 1:42 in this view) doesn't move
    // the thumb: the time under it follows the pointer
    assert!(s.find("3:21").is_ok(), "the held thumb shows its own time");
    assert!(s.find("1:42").is_err());
    let _ = s.simulate([Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))]);
    // the seek is on its way: the bar waits for the player instead of jumping back
    assert!(s.find("3:21").is_ok());
    let got = messages(s);
    assert_eq!(got.len(), 1, "one seek, on release: {got:?}");
    let Msg::Player(PlayerCommand::Seek(d)) = got[0] else { panic!("{got:?}") };
    assert!((d.as_secs_f32() - 201.0).abs() < 1.0, "{d:?}");
}

#[test]
fn the_controls_name_what_they_do() {
    let p = playing();
    let mut s = sim(media_player(Some(&p)).on_command(Msg::Player));
    assert!(s.find("Ruins of Light").is_ok());
    assert!(s.find("Kanaan").is_ok());
    // a stream without a length has no seek bar
    let stream = Player { length: None, ..playing() };
    let mut s = sim(media_player(Some(&stream)).on_command(Msg::Player));
    assert!(s.find("1:42").is_err());
    // nothing playing
    let mut s = sim(media_player::<Msg>(None).compact());
    assert!(s.find("Nothing playing").is_ok());
}

// ---------------------------------------------------------------------------
// Wi-Fi picker
// ---------------------------------------------------------------------------

fn networks() -> Vec<Network> {
    vec![
        Network::new("home-5G", 90, true).active(true),
        Network::new("office", 30, true),
        Network::new("neighbour-2.4", 5, true),
    ]
}

#[test]
fn picking_a_network_asks_to_join_it() {
    let nets = networks();
    let mut s = sim(wifi_picker(true, &nets).on_join(Msg::Join));
    assert!(s.find("Connected to home-5G").is_ok());
    s.click("office").unwrap();
    assert_eq!(messages(s), [Msg::Join("office".into(), None)]);
}

#[test]
fn the_password_row_types_joins_and_closes() {
    let nets = networks();
    let asking = WifiState::Password { ssid: "office".into(), password: "hunter22".into(), shown: false };
    let picker = || {
        wifi_picker(true, &nets)
            .state(asking.clone())
            .on_join(Msg::Join)
            .on_input(Msg::Input)
            .on_reveal(Msg::Reveal)
            .on_close(Msg::Close)
    };
    // the row replaced the network being joined
    let mut s = sim(picker());
    assert!(s.find("office").is_err());
    s.click("Join").unwrap();
    assert_eq!(messages(s), [Msg::Join("office".into(), Some("hunter22".into()))]);

    // Tab: the connected row, then the field; type, Enter joins, Esc closes
    let mut s = sim(picker());
    key(&mut s, Named::Tab);
    key(&mut s, Named::Tab);
    let _ = s.typewrite("x");
    key(&mut s, Named::Enter);
    key(&mut s, Named::Escape);
    let got = messages(s);
    assert!(got.contains(&Msg::Input("hunter22x".into())), "{got:?}");
    assert!(got.contains(&Msg::Join("office".into(), Some("hunter22".into()))), "{got:?}");
    assert_eq!(got.last(), Some(&Msg::Close), "{got:?}");
}

#[test]
fn wifi_off_offers_to_turn_it_on() {
    let mut s = sim(wifi_picker::<Msg>(false, &[]).on_enable(Msg::Accept));
    assert!(s.find("Wi-Fi is off").is_ok());
    s.click("Turn on Wi-Fi").unwrap();
    assert_eq!(messages(s), [Msg::Accept]);
}

// ---------------------------------------------------------------------------
// Bluetooth pairing
// ---------------------------------------------------------------------------

#[test]
fn pairing_confirms_with_pair_or_enter_and_cancels_with_esc() {
    let dev = BluetoothDevice::new("WH-1000XM5", "AC:80:0A:3F:12:9C").icon("headphones");
    let ask = || {
        bluetooth_pairing(PairingRequest::Confirm { code: "482 917".into() }, &dev)
            .on_accept(Msg::Accept)
            .on_reject(Msg::Reject)
    };
    let mut s = sim(modal(column![], Some(ask().into())));
    assert!(s.find("Pair with WH-1000XM5?").is_ok());
    assert!(s.find("AC:80:0A:3F:12:9C").is_ok(), "the device box names the address");
    s.click("Pair").unwrap();
    key(&mut s, Named::Enter);
    key(&mut s, Named::Escape);
    assert_eq!(messages(s), [Msg::Accept, Msg::Accept, Msg::Reject]);
}

#[test]
fn a_passkey_that_is_not_six_digits_says_so_and_waits() {
    let dev = BluetoothDevice::new("Galaxy Buds", "AC:80:0A:3F:12:9C");
    let ask = |v: &str| {
        bluetooth_pairing(PairingRequest::Passkey, &dev)
            .value(v)
            .on_input(Msg::Input)
            .on_accept(Msg::Accept)
            .on_reject(Msg::Reject)
    };
    let mut s = sim(modal(column![], Some(ask("12345a").into())));
    assert!(s.find("Use up to 6 digits").is_ok());
    s.click("Pair").unwrap();
    assert_eq!(messages(s), [], "Pair waits for a passkey it can send");
    let mut s = sim(modal(column![], Some(ask("482917").into())));
    assert!(s.find("Use up to 6 digits").is_err());
    s.click("Pair").unwrap();
    assert_eq!(messages(s), [Msg::Accept]);
}

// ---------------------------------------------------------------------------
// Revert countdown
// ---------------------------------------------------------------------------

#[test]
fn the_revert_countdown_keeps_on_request_and_reverts_on_esc() {
    let t0 = Instant::now();
    let r = RevertCountdown::start(t0);
    let mut s = sim(modal(button("Under it").on_press(Msg::Open), Some(r.dialog(t0, Msg::Keep, Msg::Revert))));
    assert!(s.find("Keep these settings?").is_ok());
    assert!(s.find("Reverting in 15 s.").is_ok());
    s.click("Keep settings").unwrap();
    key(&mut s, Named::Escape);
    assert_eq!(messages(s), [Msg::Keep, Msg::Revert]);
    // twelve seconds later it says so; at fifteen it is over
    let later = t0 + Duration::from_millis(3_400);
    let mut s = sim(modal(column![], Some(r.dialog(later, Msg::Keep, Msg::Revert))));
    assert!(s.find("Reverting in 12 s.").is_ok());
    assert!(r.is_over(t0 + RevertCountdown::LENGTH));
}

// ---------------------------------------------------------------------------
// App card
// ---------------------------------------------------------------------------

#[test]
fn an_app_card_is_a_link_and_its_button_a_separate_control() {
    let gimp = AppInfo::new("GIMP", "The GIMP team")
        .summary("Create images and edit photographs.")
        .source(AppSource::Repository("extra".into()))
        .size("92 MB");
    let mut s = sim(app_card(&gimp, AppState::Available).on_press(Msg::Open).on_action(Msg::App));
    s.click("Install").unwrap();
    s.click("GIMP").unwrap();
    assert_eq!(messages(s), [Msg::App(AppAction::Install), Msg::Open]);

    let mut s = sim(app_card(&gimp, AppState::Installing(0.48)).on_action(Msg::App));
    assert!(s.find("Installing… 48%").is_ok());
    key(&mut s, Named::Tab); // the card isn't a link here: Tab reaches the cancel button
    key(&mut s, Named::Enter);
    assert_eq!(messages(s), [Msg::App(AppAction::Cancel)]);

    for (state, row, label, action) in [
        (AppState::Installed, false, "Open", AppAction::Open),
        (AppState::Installed, true, "Remove", AppAction::Remove),
        (AppState::UpdateAvailable, true, "Update", AppAction::Update),
    ] {
        let card = app_card(&gimp, state).removable(label == "Remove").on_action(Msg::App);
        let mut s = sim(if row { card.row() } else { card });
        assert!(s.find(label).is_ok(), "{label}");
        // a row with an update says it twice (a badge, then the button): the
        // button is the one Tab stop
        key(&mut s, Named::Tab);
        key(&mut s, Named::Enter);
        assert_eq!(messages(s), [Msg::App(action)], "{label}");
    }
}

// ---------------------------------------------------------------------------
// Date and time picker
// ---------------------------------------------------------------------------

#[test]
fn the_time_half_changes_the_time_and_stays_inside_the_bounds() {
    let start = date(2026, 9, 17).to_datetime(time(20, 0));
    let mut s = sim(date_time_picker(Some(start)).label("Remind me").today(date(2026, 9, 17)).on_change(Msg::When));
    assert!(s.find("Remind me").is_ok());
    key(&mut s, Named::Tab); // the date field
    key(&mut s, Named::Tab); // the time field, hours
    key(&mut s, Named::ArrowUp);
    assert_eq!(messages(s), [Msg::When(date(2026, 9, 17).to_datetime(time(21, 0)))]);

    let max = date(2026, 9, 17).to_datetime(time(20, 30));
    let mut s = sim(date_time_picker(Some(start)).max(max).today(date(2026, 9, 17)).on_change(Msg::When));
    key(&mut s, Named::Tab);
    key(&mut s, Named::Tab);
    key(&mut s, Named::ArrowUp);
    assert_eq!(messages(s), [Msg::When(max)], "held at the bound");

    // the time alone
    let mut s = sim(date_time_picker(Some(start)).granularity(Granularity::Time).on_change(Msg::When));
    key(&mut s, Named::Tab);
    key(&mut s, Named::ArrowDown);
    assert_eq!(messages(s), [Msg::When(date(2026, 9, 17).to_datetime(time(19, 0)))]);
}

#[test]
fn the_calendar_speaks_the_catalogue() {
    let words = ewe::widget::DateText::localized();
    assert_eq!(words.months[8], "September");
    assert_eq!(words.weekdays[0], "Mo");
    assert_eq!(ewe::widget::keycap_label("Ctrl"), "Ctrl");
}

// ---------------------------------------------------------------------------
// Settings rows
// ---------------------------------------------------------------------------

#[test]
fn a_value_menu_opens_and_picks() {
    let mut s = sim(value_menu([("fill", "Fill"), ("fit", "Fit"), ("tile", "Tile")], "fill").on_change(Msg::Pick));
    assert!(s.find("Tile").is_err(), "closed at first");
    s.click("Fill").unwrap();
    s.click("Tile").unwrap();
    assert_eq!(messages(s), [Msg::Pick("tile")]);
}

#[test]
fn look_presets_send_the_whole_look() {
    let mut s = sim(look_presets(Look::default()).on_change(Msg::Look));
    s.click("Large").unwrap();
    assert_eq!(messages(s), [Msg::Look(Look { corner: CornerPreset::Large, ..Look::default() })]);
}

#[test]
fn accessibility_modes_toggle_one_mode_at_a_time() {
    let mut s = sim(accessibility_modes(AccessibilitySettings::default()).on_change(Msg::Modes));
    assert!(s.find("115%").is_err());
    assert!(s.find("100%").is_ok());
    key(&mut s, Named::Tab); // Reduce motion's switch
    key(&mut s, Named::Space);
    assert_eq!(
        messages(s),
        [Msg::Modes(AccessibilitySettings { reduce_motion: true, ..AccessibilitySettings::default() })]
    );
}

// ---------------------------------------------------------------------------
// Notification
// ---------------------------------------------------------------------------

#[test]
fn a_notification_says_what_the_shells_banner_says() {
    let body = "backup-2026-12-08, photos-from-the-trip-to-the-mountains-and-the-lake, and the projects folder \
                with every archive and every draft we kept for later reading, plus the music and the videos.";
    let card = notification("Slack", "#design: new message")
        .time("now")
        .body(body)
        .group(2)
        .on_press(Msg::Open)
        .on_close(Msg::Close);
    let mut s = sim(card);
    assert!(s.find("Slack").is_ok());
    assert!(s.find("· now").is_ok(), "the dot and the time are one line of words");
    assert!(s.find("3").is_ok(), "the Badge counts the whole group");
    assert!(s.find("2 more from Slack").is_ok());
    // (the body's three-line cut is a picture: the shell's goldens and the
    // parity shots; a selector reads the whole text, as Ellipsis reports it)
    // a click on the card opens the app
    let _ = s.click("#design: new message");
    assert_eq!(messages(s), [Msg::Open]);
    // the reply: nothing to send until something is typed
    let reply = notification("Signal", "Ana")
        .phone("Pixel")
        .reply("", Msg::Input, Msg::Accept)
        .reply_placeholder("Reply to Ana");
    let mut s = sim(reply);
    assert!(s.find("Reply to Ana").is_ok());
    assert!(s.find("Pixel").is_ok(), "the phone chip");
}
