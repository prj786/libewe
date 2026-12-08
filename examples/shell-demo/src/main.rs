//! ewe-shell-demo: the RFC-016 spike (`ewe-shell/spike`) rebuilt on
//! `ewe::shell` and libewe's shell parts.
//!
//! - a bar per output (hotplug: a monitor plugged in gets one): the workspace
//!   chip (fake workspaces 1–4; a click moves on), the focused app, a tray
//!   item that opens an xdg_popup menu anchored to it, and the Quick
//!   settings button with the status glyphs and the clock inside it;
//! - Quick settings: a panel sized to its content, input only in its box
//!   (the shadow lets clicks through), Esc and a click outside close it;
//! - a dock per output with launchers and app icons from the icon theme;
//! - the merged taskbar (the tray menu's "Merged bar"): the bars move to the
//!   bottom edge, the docks close, the bar carries the apps — switched live;
//! - the lock (the tray menu's "Lock"): a lock surface on every output;
//! - the volume OSD on an Overlay surface for 1.5 s after a change.
//!
//! `EWE_DEMO_CTL=<fifo>` drives it without a pointer (the nest has no pointer
//! injection): one command a line — `qs`, `menu`, `merged`, `lock`,
//! `unlock`, `osd`, `volume-up`, `animate` (the volume moves 10× a second),
//! `quit`. `EWE_SHELL_TRACE=1` prints what the
//! runtime does.

use std::time::{Duration, Instant};

use ewe::iced::{self, Padding};
use ewe::prelude::*;
use ewe::shell::{self, Core, Edges, Extent, OutputId, Placement, Shell, Surface, SurfaceId, Zone, anchor, floating};
use ewe::theme::{Button as Btn, Container as Ctr, Text as Txt};
use ewe::widget::{
    BarSize, DockSize, Indicator, OsdKind, SoundOutput, bar_module, bar_separator, bar_strip, button, column,
    container, dock, dock_app, dock_item, dock_separator, osd, quick_settings_button, quick_tile, quick_tiles, row,
    slider, space, status_glyph, tray, tray_item, workspace_chip,
};

/// Pinned apps: Icon names from the icon theme (the dock falls back to a
/// glyph for one that is not installed).
const DOCK_APPS: &[(&str, &str)] = &[
    ("ewe-files-app", "ewe Files"),
    ("ewe-browser", "ewe Web"),
    ("kitty", "kitty"),
    ("ewe-settings", "ewe Settings"),
    ("komble", "Komble"),
    ("ewe-player", "ewe Player"),
];

#[derive(Default)]
struct Demo {
    qs: Option<OutputId>,
    menu: Option<OutputId>,
    merged: bool,
    locked: bool,
    clock: String,
    wifi: bool,
    bluetooth: bool,
    volume: f32,
    brightness: f32,
    workspace: u32,
    osd_until: Option<Instant>,
    /// `animate`: the volume slider moves 10× a second (a live value in a
    /// panel with a shadow: what the renderer pays per frame).
    animating: bool,
    /// Quick settings' search field (typing and input methods on a layer surface).
    search: String,
}

#[derive(Debug, Clone)]
enum Msg {
    Tick,
    ToggleQs(OutputId),
    CloseQs,
    OpenMenu(OutputId),
    CloseMenu,
    Pick(&'static str),
    Wifi(bool),
    Bluetooth(bool),
    Volume(f32),
    Brightness(f32),
    Launch(&'static str),
    NextWorkspace,
    Unlock,
    Ctl(String),
    OsdDone,
    Animate,
    Search(String),
}

fn clock_now() -> String {
    jiff::ZonedDateTime::now().strftime("%a %-d %b  %H:%M").to_string()
}

impl Demo {
    fn first_output(core: &Core) -> Option<OutputId> {
        core.outputs.first().map(|o| o.id)
    }

    fn show_osd(&mut self) {
        self.osd_until = Some(Instant::now() + ewe::widget::osd::TIMEOUT);
    }

    fn bar<'a>(&'a self, out: OutputId) -> Element<'a, Msg> {
        let s = ewe::theme::tokens().size;
        let size = BarSize::Normal;
        let start = row![
            workspace_chip(self.workspace).size(size).on_press(Msg::NextWorkspace),
            bar_module(
                row![icon("terminal").size(size.glyph()).class(Txt::Accent), label("kitty").class(Txt::Accent)]
                    .spacing(s.space_s)
                    .align_y(Alignment::Center)
            )
            .size(size)
            .label("kitty"),
        ]
        .spacing(s.space_s)
        .align_y(Alignment::Center);
        let glyphs = [
            Indicator::Notifications { unread: 3 },
            Indicator::Wifi { network: self.wifi.then(|| "ewe-lab".to_string()) },
            Indicator::Sound { output: SoundOutput::Speakers, level: self.volume as u8, muted: self.volume <= 0.0 },
            Indicator::Bluetooth { device: self.bluetooth.then(|| "Buds".to_string()) },
            Indicator::Battery { percent: 72, charging: true },
        ];
        let glyphs: Vec<_> =
            glyphs.into_iter().filter(|g| !matches!(g, Indicator::Wifi { network: None })).map(status_glyph).collect();
        let end = row![
            tray([anchor(
                tray_item("message-circle", "Slack").on_press(Msg::OpenMenu(out)).on_menu(Msg::OpenMenu(out)),
                "tray"
            )
            .into()]),
            bar_separator(),
            quick_settings_button(glyphs, self.clock.clone())
                .size(size)
                .open(self.qs == Some(out))
                .on_press(Msg::ToggleQs(out)),
        ]
        .spacing(s.space_xs)
        .align_y(Alignment::Center);
        let strip = bar_strip(start, end).bottom(self.merged);
        // merged: the dock's apps sit in the middle of the bar (Dock 1.6.0's barSlot)
        if self.merged { strip.center(self.dock_items(DockSize::Small)).into() } else { strip.into() }
    }

    fn dock_items<'a>(&'a self, size: DockSize) -> Element<'a, Msg> {
        let s = ewe::theme::tokens().size;
        let mut items: Vec<Element<'a, Msg>> = vec![
            dock_item("layout-grid", "Apps").size(size).on_press(Msg::Launch("apps")).into(),
            dock_item("store", "Komble").size(size).on_press(Msg::Launch("komble")).into(),
            dock_separator(size),
        ];
        for (id, name) in DOCK_APPS {
            items.push(dock_app(*id, *name).size(size).on_press(Msg::Launch(id)).into());
        }
        row(items).spacing(s.space_s).align_y(Alignment::Center).into()
    }

    fn dock_surface<'a>(&'a self) -> Element<'a, Msg> {
        let s = ewe::theme::tokens().size;
        let room = shell::shadow_room();
        let items = self.dock_items(DockSize::Normal);
        // the box with room for its shadow above and beside it, and the
        // window gap below
        container(shell::input_mask(dock([items]))).padding(Padding { bottom: s.window_gap, ..room }).into()
    }

    fn quick_settings<'a>(&'a self) -> Element<'a, Msg> {
        let t = ewe::theme::tokens();
        let s = &t.size;
        let head = row![
            heading("Quick settings"),
            space().width(Length::Fill),
            caption(self.clock.clone()).class(Txt::Secondary)
        ]
        .align_y(Alignment::Center);
        let tiles = quick_tiles(vec![
            quick_tile("wifi", "Wi-Fi")
                .status(if self.wifi { "ewe-lab" } else { "Off" })
                .on(self.wifi)
                .on_toggle(Msg::Wifi)
                .on_details(Msg::Launch("wifi-page")),
            quick_tile("bluetooth", "Bluetooth")
                .status(if self.bluetooth { "Buds" } else { "Off" })
                .on(self.bluetooth)
                .on_toggle(Msg::Bluetooth),
        ]);
        let sliders = column![
            label("Sound"),
            slider(0.0..=100.0, self.volume).icons("volume-1", "volume-2").on_change(Msg::Volume),
            label("Brightness"),
            slider(0.0..=100.0, self.brightness).icons("sun-dim", "sun").on_change(Msg::Brightness),
        ]
        .spacing(s.space_s);
        let search = ewe::widget::search_field("Search settings", &self.search).on_input(Msg::Search);
        let panel = column![head, search, tiles, sliders].spacing(s.space_s + s.space_xs).width(s.panel_sm);
        floating(container(panel).padding(s.space_s + s.space_xs).class(Ctr::Popover))
    }

    fn menu<'a>(&'a self) -> Element<'a, Msg> {
        let s = ewe::theme::tokens().size;
        let item = |text: &'static str, glyph: &'static str| -> Element<'a, Msg> {
            iced::widget::button(
                row![icon(glyph).size(IconSize::Md), body(text)].spacing(s.space_s).align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .height(s.control_md)
            .padding([s.space_xs, s.space_s])
            .class(Btn::MenuItem { danger: false })
            .on_press(Msg::Pick(text))
            .into()
        };
        let merged = if self.merged { "Split bar and dock" } else { "Merged bar" };
        container(column![item("Open ewe Files", "folder"), item(merged, "panel-bottom"), item("Lock", "lock")])
            .padding(s.space_xs)
            .width(s.panel_sm * 0.66)
            .class(Ctr::Menu)
            .into()
    }

    fn lock<'a>(&'a self) -> Element<'a, Msg> {
        let s = ewe::theme::tokens().size;
        container(
            column![
                ewe::widget::shell::mark(s.icon_4xl, true, Txt::Primary),
                ewe::typography::title(self.clock.clone()),
                button("Unlock").primary().on_press(Msg::Unlock),
            ]
            .spacing(s.space_lg)
            .align_x(Alignment::Center),
        )
        .center(Length::Fill)
        .class(Ctr::Window)
        .into()
    }
}

impl Shell for Demo {
    type Message = Msg;
    const ID: &'static str = "ewe-shell-demo";
    const NAME: &'static str = "ewe shell demo";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    fn init(_core: &Core) -> (Self, Task<Msg>) {
        let demo =
            Demo { clock: clock_now(), wifi: true, volume: 60.0, brightness: 80.0, workspace: 1, ..Demo::default() };
        (demo, Task::none())
    }

    fn update(&mut self, core: &Core, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::Tick => self.clock = clock_now(),
            Msg::ToggleQs(out) => {
                self.menu = None;
                self.qs = if self.qs == Some(out) { None } else { Some(out) };
            }
            Msg::CloseQs => self.qs = None,
            Msg::OpenMenu(out) => {
                self.qs = None;
                self.menu = if self.menu == Some(out) { None } else { Some(out) };
            }
            Msg::CloseMenu => self.menu = None,
            Msg::Pick(what) => {
                self.menu = None;
                eprintln!("[demo] menu: {what}");
                match what {
                    "Lock" => self.locked = true,
                    "Merged bar" | "Split bar and dock" => self.merged = !self.merged,
                    _ => {}
                }
            }
            Msg::Wifi(on) => self.wifi = on,
            Msg::Bluetooth(on) => self.bluetooth = on,
            Msg::Volume(v) => {
                self.volume = v;
                self.show_osd();
            }
            Msg::Brightness(v) => self.brightness = v,
            Msg::Launch(app) => eprintln!("[demo] launch {app}"),
            Msg::NextWorkspace => self.workspace = self.workspace % 4 + 1,
            Msg::Unlock => self.locked = false,
            Msg::Animate => self.volume = (self.volume + 3.0) % 100.0,
            Msg::Search(text) => self.search = text,
            Msg::OsdDone => {
                if self.osd_until.is_some_and(|t| t <= Instant::now()) {
                    self.osd_until = None;
                }
            }
            Msg::Ctl(line) => {
                eprintln!("[demo] ctl {line}");
                let out = Self::first_output(core);
                match line.trim() {
                    "qs" => {
                        if let Some(o) = out {
                            return self.update(core, Msg::ToggleQs(o));
                        }
                    }
                    "menu" => {
                        if let Some(o) = out {
                            return self.update(core, Msg::OpenMenu(o));
                        }
                    }
                    "merged" => self.merged = !self.merged,
                    "lock" => self.locked = true,
                    "unlock" => self.locked = false,
                    "osd" => self.show_osd(),
                    "animate" => self.animating = !self.animating,
                    "volume-up" => return self.update(core, Msg::Volume((self.volume + 10.0).min(100.0))),
                    "quit" => return iced::exit(),
                    _ => {}
                }
            }
        }
        Task::none()
    }

    fn surfaces(&self, core: &Core) -> Vec<Surface<Msg>> {
        let t = ewe::theme::tokens();
        let s = &t.size;
        let mut v = Vec::new();
        for o in &core.outputs {
            let bar = Surface::bar(o.id);
            v.push(if self.merged { bar.anchor(Edges::BOTTOM | Edges::LEFT | Edges::RIGHT) } else { bar });
            if !self.merged {
                // the dock's own strip: the box and the gap under it (the
                // shadow room above it is not reserved)
                let reserved = DockSize::Normal.cell() + 2.0 * s.space_s + 2.0 * t.shape.border_1 + s.window_gap;
                v.push(Surface::dock(o.id).margin(Padding::ZERO).exclusive_zone(Zone::Px(reserved)));
            }
        }
        if let Some(o) = self.qs {
            let edge = if self.merged { Edges::BOTTOM | Edges::RIGHT } else { Edges::TOP | Edges::RIGHT };
            let screen = core.output(o).map(|o| o.size.height).unwrap_or(1080.0);
            v.push(
                Surface::panel("quick-settings")
                    .on(o)
                    .anchor(edge)
                    .margin(Padding::ZERO)
                    .max_size(Size::new(s.panel_md * 2.0, screen * 0.8))
                    .on_close(Msg::CloseQs)
                    .close_on_outside_click(true),
            );
        }
        if let Some(o) = self.menu {
            v.push(
                Surface::popup("tray-menu", SurfaceId::on("bar", o), "tray")
                    .placement(if self.merged { Placement::AboveEnd } else { Placement::Below })
                    .on_close(Msg::CloseMenu),
            );
        }
        if self.osd_until.is_some() {
            v.push(
                Surface::overlay("osd")
                    .click_through(true)
                    .margin(Padding { bottom: s.control_2xl, ..Padding::ZERO })
                    .size(Extent::Content, Extent::Content),
            );
        }
        v
    }

    fn view<'a>(&'a self, _core: &'a Core, surface: &'a SurfaceId) -> Element<'a, Msg> {
        match (surface.name.as_str(), surface.output) {
            ("bar", Some(o)) => self.bar(o),
            ("dock", _) => self.dock_surface(),
            ("quick-settings", _) => self.quick_settings(),
            ("tray-menu", _) => self.menu(),
            ("osd", _) => floating(osd(OsdKind::Volume, self.volume).on_change(Msg::Volume)),
            _ => space().into(),
        }
    }

    fn locked(&self) -> bool {
        self.locked
    }

    fn view_lock<'a>(&'a self, _core: &'a Core, _output: Option<&'a shell::Output>) -> Element<'a, Msg> {
        self.lock()
    }

    fn lock_changed(&mut self, _core: &Core, event: shell::LockEvent) -> Task<Msg> {
        eprintln!("[demo] lock: {event:?}");
        if event != shell::LockEvent::Locked {
            self.locked = false;
        }
        Task::none()
    }

    fn subscription(&self) -> Subscription<Msg> {
        let to_minute = 60 - jiff::ZonedDateTime::now().second() as u64;
        let mut subs = vec![
            // one tick at the next minute boundary, re-planned after each
            iced::time::every(Duration::from_secs(to_minute.max(1))).map(|_| Msg::Tick),
            Subscription::run(control).map(Msg::Ctl),
        ];
        if self.animating {
            subs.push(iced::time::every(Duration::from_millis(100)).map(|_| Msg::Animate));
        }
        if let Some(until) = self.osd_until {
            let left = until.saturating_duration_since(Instant::now()).max(Duration::from_millis(1));
            subs.push(iced::time::every(left).map(|_| Msg::OsdDone));
        }
        Subscription::batch(subs)
    }
}

/// Lines from `EWE_DEMO_CTL` (a FIFO), read on a thread of their own; nothing
/// when it is not set.
fn control() -> impl iced::futures::Stream<Item = String> {
    use iced::futures::{SinkExt, StreamExt};
    iced::stream::channel(8, async |mut out: iced::futures::channel::mpsc::Sender<String>| {
        let Some(path) = std::env::var_os("EWE_DEMO_CTL") else { return std::future::pending().await };
        let (tx, mut rx) = iced::futures::channel::mpsc::unbounded();
        std::thread::spawn(move || {
            use std::io::BufRead;
            // a FIFO ends at every writer's close: open it again
            loop {
                let Ok(f) = std::fs::File::open(&path) else { return };
                for line in std::io::BufReader::new(f).lines().map_while(Result::ok) {
                    if tx.unbounded_send(line).is_err() {
                        return;
                    }
                }
            }
        });
        while let Some(line) = rx.next().await {
            if out.send(line).await.is_err() {
                break;
            }
        }
    })
}

fn main() -> shell::Result {
    shell::run::<Demo>()
}
