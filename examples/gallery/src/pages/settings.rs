//! Settings blocks: Settings page and the revert countdown, the Appearance
//! pieces (Scheme card, Wallpaper picker, Look presets), Accessibility modes,
//! the Wi-Fi picker and the Bluetooth pairing dialog. The data follows the
//! design system's views; the app supplies it — no widget reads ewe.conf.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use ewe::app::Core;
use ewe::iced::widget::image;
use ewe::prelude::*;
use ewe::theme::{Container, Rgba, Text as TextClass};
use ewe::widget::{
    AccessibilitySettings, BluetoothDevice, ColorScheme, CornerPreset, DateTime, DensityPreset, Look, Network,
    PairingRequest, RevertCountdown, SchemePalette, Segment, StrokePreset, Wallpaper, WallpaperSettings, WifiState,
    accessibility_modes, bluetooth_pairing, button, column, container, inline_alert, list_row, look_presets,
    look_preview, modal, new_scheme_card, page, row, scheme_card, section_header, segmented, settings_group,
    settings_page, slider, switch, value_menu, wallpaper_picker, wifi_picker,
};

use crate::{Gallery, Message};

/// What the page's controls send.
#[derive(Debug, Clone, PartialEq)]
pub enum Msg {
    Resolution(&'static str),
    Scale(u16),
    Refresh(&'static str),
    Vrr(bool),
    Night(bool),
    Warmth(f32),
    Advanced(bool),
    /// A risky change: apply it and start the countdown.
    ChangeResolution,
    Keep,
    Revert,
    Tick(Instant),
    Scheme(&'static str),
    SchemeMenu(&'static str, &'static str),
    NewScheme,
    Wallpaper(WallpaperSettings),
    AddWallpaper,
    Look(Look),
    Modes(AccessibilitySettings),
    WifiJoin(String, Option<String>),
    WifiInput(String),
    WifiReveal(bool),
    WifiClose,
    WifiOn,
    /// Open the live pairing dialog for request `n` of the previews.
    Pair(usize),
    PairInput(String),
    PairAccept,
    PairReject,
    DateTime(&'static str, DateTime),
}

/// The page's demo state.
pub struct State {
    pub resolution: &'static str,
    pub scale: u16,
    pub refresh: &'static str,
    pub vrr: bool,
    pub night: bool,
    pub warmth: f32,
    pub advanced: bool,
    pub revert: Option<RevertCountdown>,
    pub now: Instant,
    pub scheme: &'static str,
    pub schemes: Vec<(&'static str, ColorScheme, bool)>,
    pub wallpapers: Vec<Wallpaper>,
    pub wallpaper: WallpaperSettings,
    pub look: Look,
    pub modes: AccessibilitySettings,
    pub wifi_on: bool,
    pub networks: Vec<Network>,
    pub wifi: WifiState,
    pub wifi_error: Option<String>,
    pub devices: Vec<BluetoothDevice>,
    pub requests: Vec<PairingRequest>,
    /// The live pairing dialog: which request, and what is typed.
    pub pairing: Option<usize>,
    pub pin: String,
    pub datetimes: HashMap<&'static str, DateTime>,
    /// The last thing a control asked for (tests read it).
    pub last: Option<Msg>,
}

fn palette(hex: [&str; 9]) -> SchemePalette {
    let c = |i: usize| Rgba::parse(hex[i]).unwrap_or(Rgba::TRANSPARENT);
    SchemePalette {
        base: c(0),
        raised: c(1),
        overlay: c(2),
        border: c(3),
        text: c(4),
        muted: c(5),
        accent: c(6),
        success: c(7),
        danger: c(8),
    }
}

/// A demo wallpaper: a dark ground with a soft glow (no image files needed).
fn wall(ground: [f32; 3], glow: [f32; 3], at: (f32, f32)) -> image::Handle {
    let (w, h) = (320u32, 200u32);
    let mut px = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let dx = x as f32 / w as f32 - at.0;
            let dy = (y as f32 / h as f32 - at.1) * 0.62;
            let k = (1.0 - (dx * dx + dy * dy).sqrt() * 1.6).clamp(0.0, 1.0).powi(2);
            for i in 0..3 {
                px.push(((ground[i] + glow[i] * k) * 255.0).clamp(0.0, 255.0) as u8);
            }
            px.push(255);
        }
    }
    image::Handle::from_rgba(w, h, px)
}

impl Default for State {
    fn default() -> Self {
        let dark = ColorScheme::from_tokens(ewe::tokens::Tokens::ewe_dark());
        let light = ColorScheme::from_tokens(ewe::tokens::Tokens::ewe_light());
        let kanagawa = ColorScheme {
            slug: "kanagawa".into(),
            name: "Kanagawa".into(),
            variant: ewe::theme::Mode::Dark,
            palette: palette([
                "#1f1f28", "#2a2a37", "#363646", "#54546d", "#dcd7ba", "#727169", "#7e9cd8", "#98bb6c", "#e82424",
            ]),
        };
        let solarized = ColorScheme {
            slug: "solarized-light".into(),
            name: "Solarized Light".into(),
            variant: ewe::theme::Mode::Light,
            palette: palette([
                "#fdf6e3", "#eee8d5", "#ffffff", "#d3cbb7", "#073642", "#93a1a1", "#268bd2", "#859900", "#dc322f",
            ]),
        };
        let g = 0.045;
        State {
            resolution: "3840 × 2160",
            scale: 150,
            refresh: "60 Hz",
            vrr: true,
            night: true,
            warmth: 4000.0,
            advanced: false,
            revert: None,
            now: Instant::now(),
            scheme: "ewe-dark",
            schemes: vec![
                ("ewe-dark", dark, true),
                ("ewe-light", light, true),
                ("kanagawa", kanagawa, false),
                ("solarized-light", solarized, false),
            ],
            wallpapers: vec![
                Wallpaper::new("flock.jpg", "Flock", Some(wall([g, g, g + 0.01], [0.03, 0.03, 0.035], (0.9, 0.9)))),
                Wallpaper::new(
                    "dawn.jpg",
                    "Dawn",
                    Some(wall([g + 0.01, g, g + 0.005], [0.22, 0.08, 0.04], (0.5, 0.95))),
                ),
                Wallpaper::new("blue.jpg", "Blue", Some(wall([0.02, 0.03, 0.05], [0.02, 0.12, 0.25], (0.25, 0.05)))),
                Wallpaper::new("indigo.jpg", "Indigo", Some(wall([0.03, 0.03, 0.06], [0.08, 0.06, 0.25], (0.75, 0.8)))),
                Wallpaper::new("meadow.jpg", "Meadow", Some(wall([0.02, 0.04, 0.03], [0.03, 0.16, 0.06], (0.7, 0.2)))),
                Wallpaper::new("dark.jpg", "Dark", Some(wall([0.04, 0.045, 0.05], [0.02, 0.02, 0.03], (0.8, 0.85)))),
            ],
            wallpaper: WallpaperSettings {
                value: Some("dawn.jpg".into()),
                fit: ewe::widget::WallpaperFit::Fill,
                follow_scheme: false,
                interval: None,
            },
            look: Look::default(),
            modes: AccessibilitySettings {
                reduce_transparency: true,
                text_scale: 115,
                ..AccessibilitySettings::default()
            },
            wifi_on: true,
            networks: vec![
                Network::new("home-5G", 90, true).active(true),
                Network::new("Tbilisi Free WiFi", 60, false),
                Network::new("office", 30, true),
                Network::new("neighbour-2.4", 5, true),
            ],
            wifi: WifiState::Idle,
            wifi_error: None,
            devices: vec![
                BluetoothDevice::new("WH-1000XM5", "AC:80:0A:3F:12:9C").icon("headphones"),
                BluetoothDevice::new("Car audio", "AC:80:0A:3F:12:9C").icon("car"),
                BluetoothDevice::new("MX Keys", "AC:80:0A:3F:12:9C").icon("keyboard"),
                BluetoothDevice::new("Pixel 9", "AC:80:0A:3F:12:9C").icon("smartphone"),
                BluetoothDevice::new("Galaxy Buds", "AC:80:0A:3F:12:9C").icon("headphones"),
            ],
            requests: vec![
                PairingRequest::Confirm { code: "482 917".into() },
                PairingRequest::Pin,
                PairingRequest::Display { code: "305162".into(), typed: 4 },
                PairingRequest::Authorize { service: "file transfer".into() },
                PairingRequest::Passkey,
            ],
            pairing: None,
            pin: String::new(),
            datetimes: HashMap::from([(
                "remind",
                ewe::widget::calendar::date(2026, 9, 17).to_datetime(ewe::widget::calendar::time(20, 0)),
            )]),
            last: None,
        }
    }
}

impl State {
    pub fn update(&mut self, m: Msg) {
        self.last = Some(m.clone());
        match m {
            Msg::Resolution(r) => self.resolution = r,
            Msg::Scale(s) => self.scale = s,
            Msg::Refresh(r) => self.refresh = r,
            Msg::Vrr(on) => self.vrr = on,
            Msg::Night(on) => self.night = on,
            Msg::Warmth(k) => self.warmth = k,
            Msg::Advanced(open) => self.advanced = open,
            Msg::ChangeResolution => {
                self.now = Instant::now();
                self.revert = Some(RevertCountdown::start(self.now));
            }
            Msg::Keep => self.revert = None,
            Msg::Revert => {
                self.revert = None;
                self.resolution = "3840 × 2160";
            }
            Msg::Tick(now) => {
                self.now = now;
                if self.revert.is_some_and(|r| r.is_over(now)) {
                    self.update(Msg::Revert);
                }
            }
            Msg::Scheme(s) => self.scheme = s,
            Msg::SchemeMenu(..) | Msg::NewScheme | Msg::AddWallpaper => {}
            Msg::Wallpaper(w) => self.wallpaper = w,
            Msg::Look(l) => self.look = l,
            Msg::Modes(m) => self.modes = m,
            Msg::WifiJoin(ssid, password) => {
                let secured = self.networks.iter().any(|n| n.ssid == ssid && n.secured && !n.active);
                self.wifi_error = None;
                self.wifi = match password {
                    None if secured => WifiState::Password { ssid, password: String::new(), shown: false },
                    _ => WifiState::Joining(ssid),
                };
            }
            Msg::WifiInput(p) => {
                if let WifiState::Password { password, .. } = &mut self.wifi {
                    *password = p;
                }
            }
            Msg::WifiReveal(on) => {
                if let WifiState::Password { shown, .. } = &mut self.wifi {
                    *shown = on;
                }
            }
            Msg::WifiClose => self.wifi = WifiState::Idle,
            Msg::WifiOn => self.wifi_on = true,
            Msg::Pair(n) => {
                self.pairing = Some(n);
                self.pin.clear();
            }
            Msg::PairInput(p) => self.pin = p,
            Msg::PairAccept | Msg::PairReject => self.pairing = None,
            Msg::DateTime(k, v) => {
                self.datetimes.insert(k, v);
            }
        }
    }

    /// A tick a second while a countdown runs.
    pub fn subscription(&self) -> Subscription<Msg> {
        match &self.revert {
            Some(r) => r.subscription().map(Msg::Tick),
            None => Subscription::none(),
        }
    }
}

fn card<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    container(content).padding(t.size.space_md).width(Length::Fill).class(Container::Card).into()
}

fn shown<'a>(e: impl Into<Element<'a, Message>>, caption_text: impl Into<String>) -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    column![e.into(), caption(caption_text.into()).class(TextClass::Muted)].spacing(t.size.space_s).into()
}

fn m(msg: Msg) -> Message {
    Message::Settings(msg)
}

fn displays<'a>(st: &'a State) -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    let resolutions = ["3840 × 2160", "2560 × 1440", "1920 × 1080"].map(|r| (r, r));
    let scale = segmented([100u16, 150, 200].map(|v| Segment::new(v, format!("{v}%"))), st.scale)
        .size(ControlSize::Sm)
        .on_change(|v| m(Msg::Scale(v)));
    let warmth = slider(2500.0..=6500.0, st.warmth)
        .step(100.0)
        .value_label(format!("{:.0}K", st.warmth))
        .on_change(|v| m(Msg::Warmth(v)))
        .width(Length::Fixed(240.0 + s.space_lg + s.space_xs + s.space_s));
    settings_page("Displays")
        .description("Arrange monitors and choose how they look.")
        .action(button("Identify").icon("scan").on_press(Message::Press("identify")))
        .alert(
            inline_alert(ewe::theme::Tone::Info, "Changes are kept for 15 seconds")
                .description("If the new resolution doesn’t work, the old one comes back on its own."),
        )
        .group(settings_group(
            "DP-1 · Dell U2723QE",
            [
                list_row("Resolution")
                    .description("Recommended")
                    .tile("monitor")
                    .trailing(value_menu(resolutions, st.resolution).on_change(|r| m(Msg::Resolution(r))))
                    .into(),
                list_row("Scale").description("Text and apps look bigger").tile("zoom-in").trailing(scale).into(),
                list_row("Refresh rate")
                    .tile("activity")
                    .trailing(
                        value_menu(["60 Hz", "120 Hz", "144 Hz"].map(|r| (r, r)), st.refresh)
                            .on_change(|r| m(Msg::Refresh(r))),
                    )
                    .into(),
                list_row("Variable refresh rate")
                    .description("Smoother games and video")
                    .tile("gauge")
                    .trailing(switch(st.vrr).on_toggle(|on| m(Msg::Vrr(on))))
                    .into(),
            ],
        ))
        .group(settings_group(
            "Night light",
            [
                list_row("Night light")
                    .description("Warmer colors in the evening")
                    .tile("moon")
                    .trailing(switch(st.night).on_toggle(|on| m(Msg::Night(on))))
                    .into(),
                list_row("Warmth").tile("thermometer").trailing(warmth).into(),
            ],
        ))
        .advanced([
            list_row("Color profile").description("How colors are matched to the panel").trailing_value("sRGB").into(),
            list_row("Change resolution")
                .description("Try 2560 × 1440 — it reverts by itself unless you keep it")
                .trailing(button("Change resolution").size(ControlSize::Sm).on_press(m(Msg::ChangeResolution)))
                .into(),
        ])
        .advanced_open(st.advanced)
        .on_toggle(|open| m(Msg::Advanced(open)))
        .embedded(true)
        .max_width(640.0)
        .into()
}

pub fn view<'a>(g: &'a Gallery, _core: &'a Core) -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    let st = &g.settings;

    // ── Settings page + revert countdown ─────────────────────────────────
    let countdown_preview = RevertCountdown::with_length(st.now, Duration::from_secs(12))
        .dialog(st.now, m(Msg::Keep), m(Msg::Revert))
        .icon("monitor");
    let settings = row![
        container(displays(st)).padding([0.0, s.space_lg]).width(640.0 + 2.0 * s.space_lg).class(Container::Pane),
        column![
            shown(countdown_preview, "Revert countdown · Esc and the timer revert"),
            button("Change resolution").on_press(m(Msg::ChangeResolution)),
        ]
        .spacing(s.space_md),
    ]
    .spacing(s.space_lg)
    .align_y(Alignment::Start)
    .wrap()
    .vertical_spacing(s.space_lg);

    // ── Appearance ───────────────────────────────────────────────────────
    let mut schemes = row![].spacing(s.space_md).align_y(Alignment::Start);
    for (slug, scheme, builtin) in &st.schemes {
        let slug: &'static str = slug;
        let mut c = scheme_card(scheme).builtin(*builtin).selected(st.scheme == slug).on_press(m(Msg::Scheme(slug)));
        if !builtin {
            c = c
                .on_duplicate(m(Msg::SchemeMenu("duplicate", slug)))
                .on_export(m(Msg::SchemeMenu("export", slug)))
                .on_remove(m(Msg::SchemeMenu("remove", slug)));
        }
        schemes = schemes.push(c);
    }
    schemes = schemes.push(new_scheme_card().on_press(m(Msg::NewScheme)));
    let schemes = ewe::focus::group(schemes.wrap().vertical_spacing(s.space_md)).axis(ewe::focus::Axis::Horizontal);

    let walls = wallpaper_picker(&st.wallpapers, st.wallpaper.clone())
        .on_change(|w| m(Msg::Wallpaper(w)))
        .on_add(m(Msg::AddWallpaper));

    let preview = |l: Look, cap: &str| shown(look_preview(l), cap.to_string());
    let corners = row![
        preview(Look { corner: CornerPreset::None, ..Look::default() }, "none · 0"),
        preview(Look { corner: CornerPreset::Small, ..Look::default() }, "small · 4 / 6"),
        preview(Look::default(), "medium · 8 / 10 · default"),
        preview(Look { corner: CornerPreset::Large, ..Look::default() }, "large · 12 / 16"),
    ]
    .spacing(s.space_md)
    .align_y(Alignment::Start)
    .wrap()
    .vertical_spacing(s.space_md);
    let density = row![
        preview(Look { density: DensityPreset::Compact, ..Look::default() }, "compact · 24px controls"),
        preview(Look::default(), "comfortable · 28px · default"),
        preview(Look { density: DensityPreset::Roomy, ..Look::default() }, "roomy · 32px"),
    ]
    .spacing(s.space_md)
    .align_y(Alignment::Start)
    .wrap()
    .vertical_spacing(s.space_md);
    let stroke = row![
        preview(Look { stroke: StrokePreset::None, ..Look::default() }, "none · no outlines"),
        preview(Look::default(), "thin · 1px · default"),
        preview(Look { stroke: StrokePreset::Thick, ..Look::default() }, "thick · 2px"),
    ]
    .spacing(s.space_md)
    .align_y(Alignment::Start)
    .wrap()
    .vertical_spacing(s.space_md);
    let look = column![
        container(look_presets(st.look).on_change(|l| m(Msg::Look(l)))).max_width(640.0),
        shown(look_preview(st.look), "The look you picked"),
        corners,
        density,
        stroke
    ]
    .spacing(s.space_md);

    // ── Wi-Fi ────────────────────────────────────────────────────────────
    let w = Length::Fixed(s.panel_sm);
    let live = wifi_picker(st.wifi_on, &st.networks)
        .state(st.wifi.clone())
        .error(st.wifi_error.clone())
        .on_join(|ssid, pw| m(Msg::WifiJoin(ssid, pw)))
        .on_input(|p| m(Msg::WifiInput(p)))
        .on_reveal(|on| m(Msg::WifiReveal(on)))
        .on_close(m(Msg::WifiClose))
        .on_enable(m(Msg::WifiOn))
        .width(w);
    let off_net = &st.networks[1..];
    let wifi = column![
        row![
            shown(live, "Connected · pick office or Tbilisi Free WiFi"),
            shown(
                wifi_picker::<Message>(true, off_net)
                    .state(WifiState::Password { ssid: "office".into(), password: "hunter22".into(), shown: false })
                    .on_join(|ssid, pw| m(Msg::WifiJoin(ssid, pw)))
                    .width(w),
                "Password",
            ),
        ]
        .spacing(s.space_lg)
        .align_y(Alignment::Start),
        row![
            shown(
                wifi_picker::<Message>(true, &st.networks[2..3])
                    .state(WifiState::Joining("office".into()))
                    .error(Some("Couldn’t join office: the password was rejected.".into()))
                    .width(w),
                "Joining failed",
            ),
            shown(wifi_picker::<Message>(true, &[]).state(WifiState::Scanning).width(w), "Scanning"),
            shown(wifi_picker::<Message>(false, &[]).on_enable(m(Msg::WifiOn)).width(w), "Wi-Fi off"),
        ]
        .spacing(s.space_lg)
        .align_y(Alignment::Start)
        .wrap()
        .vertical_spacing(s.space_lg),
    ]
    .spacing(s.space_lg);

    // ── Bluetooth ────────────────────────────────────────────────────────
    let request = |i: usize, value: &str| -> Element<'a, Message> {
        bluetooth_pairing(st.requests[i].clone(), &st.devices[i])
            .value(value)
            .on_input(|v| m(Msg::PairInput(v)))
            .on_accept(m(Msg::PairAccept))
            .on_reject(m(Msg::PairReject))
            .into()
    };
    let bluetooth = column![
        row![shown(request(0, ""), "Confirm a code"), shown(request(1, "0000"), "Enter a PIN"),]
            .spacing(s.space_lg)
            .align_y(Alignment::Start),
        row![shown(request(2, ""), "Type a code on the device"), shown(request(3, ""), "Allow a service"),]
            .spacing(s.space_lg)
            .align_y(Alignment::Start),
        row![
            shown(request(4, "12345a"), "A passkey that isn’t 1–6 digits"),
            column![
                button("Pair Galaxy Buds").on_press(m(Msg::Pair(4))),
                caption("Opens the passkey request as a modal: Enter pairs, Esc cancels").class(TextClass::Muted),
            ]
            .spacing(s.space_s),
        ]
        .spacing(s.space_lg)
        .align_y(Alignment::Start),
    ]
    .spacing(s.space_lg);

    let content: Element<'a, Message> = page()
        .title("Settings blocks")
        .description("Settings page, revert countdown, Appearance, Accessibility, Wi-Fi and Bluetooth")
        .push(section_header("Settings page").overline())
        .push(card(settings))
        .push(section_header("Color schemes").overline())
        .push(card(schemes))
        .push(section_header("Wallpaper").overline())
        .push(card(walls))
        .push(section_header("Look").overline())
        .push(card(look))
        .push(section_header("Accessibility").overline())
        .push(card(container(accessibility_modes(st.modes).on_change(|v| m(Msg::Modes(v)))).max_width(440.0)))
        .push(section_header("Wi-Fi picker").overline())
        .push(card(wifi))
        .push(section_header("Bluetooth pairing").overline())
        .push(card(bluetooth))
        .max_width(1100.0)
        .into();

    // the risky change's question, and the live pairing request, over the page
    let dialog = match (&st.revert, st.pairing) {
        (Some(r), _) => Some(r.dialog(st.now, m(Msg::Keep), m(Msg::Revert)).icon("monitor")),
        (None, Some(i)) => Some(
            bluetooth_pairing(st.requests[i].clone(), &st.devices[i])
                .value(st.pin.clone())
                .on_input(|v| m(Msg::PairInput(v)))
                .on_accept(m(Msg::PairAccept))
                .on_reject(m(Msg::PairReject))
                .into(),
        ),
        (None, None) => None,
    };
    modal(content, dialog)
}
