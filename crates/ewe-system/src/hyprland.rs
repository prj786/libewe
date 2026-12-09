//! Hyprland: its monitors, workspaces, the window in front, the keyboard
//! layout; its events; and asking it to do things.
//!
//! Two sockets in `$XDG_RUNTIME_DIR/hypr/$HYPRLAND_INSTANCE_SIGNATURE/`:
//! `.socket.sock` answers one request per connection (`j/monitors`,
//! `dispatch <lua>`, `eval <lua>` …), `.socket2.sock` streams events, one
//! `name>>data` line each, and nothing while nothing happens. ewe's
//! Hyprland (≥ 0.55) is configured in Lua, so a dispatch is a Lua
//! expression: `dispatch hl.dsp.focus({ window = "address:0x…" })`.
//!
//! The watcher keeps one event connection, re-asks only what an event
//! changed, and patches the front window's title from `windowtitlev2`
//! without asking. The first events of a change are applied the moment
//! they are read (a workspace switch — three events Hyprland writes back to
//! back — reaches the model in the time of its two queries, a few
//! milliseconds); the events of the 50 ms after an applied batch are
//! gathered and applied as one at its end, so a flood costs one look at
//! Hyprland per 50 ms, never one per event.
//! When the socket goes (Hyprland restarting) it says `available: false`
//! and tries again after 0.5 s, then 1, 2 … 10 s — the one retry timer in
//! this crate: a plain socket has no bus name to wait on.
//!
//! The window list ([`Model::clients`]) is read once when the watcher
//! connects and then kept from the events themselves: a window closing,
//! moving, changing its title, floating, pinning, asking for attention or
//! taking the focus is applied as it comes, without asking — and so is the
//! window in front, from the list. The list is read again only when an
//! event cannot be applied from what it carries — a window opening (its
//! process, floating state and monitor are not in the event), fullscreen
//! (no address), a group changing, a monitor coming or going, the config
//! reloading — and on every reconnect.

use serde::Serialize;

/// What Hyprland shows now.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Model {
    /// Hyprland answered.
    pub available: bool,
    /// The outputs, by id.
    pub monitors: Vec<Monitor>,
    /// The workspaces that exist, by id.
    pub workspaces: Vec<Workspace>,
    /// The focused monitor's workspace.
    pub active_workspace: Option<i64>,
    /// The window with the keyboard focus.
    pub active_window: Option<Window>,
    /// The main keyboard's layouts.
    pub keyboard: Option<Keyboard>,
    /// Every window, in the order they appeared (Hyprland's own order is its
    /// stacking order): read once, then kept from the events (see the
    /// [module docs](self)).
    pub clients: Vec<Client>,
}

/// A window in the list ([`Model::clients`]).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Client {
    /// `0x…`: what dispatchers take (`address:0x…`).
    pub address: String,
    /// The app's class.
    pub class: String,
    /// Its title.
    pub title: String,
    /// The class it opened with.
    pub initial_class: String,
    /// Its workspace's id (negative for special ones).
    pub workspace: i64,
    /// Its workspace's name (`special:minimized`).
    pub workspace_name: String,
    /// Its monitor's id (`-1`: none).
    pub monitor: i64,
    /// The process.
    pub pid: i64,
    /// Floating.
    pub floating: bool,
    /// Fullscreen (any mode, maximized included).
    pub fullscreen: bool,
    /// Pinned: shown on every workspace of its monitor.
    pub pinned: bool,
    /// The windows of its group, in the group's order (empty: not grouped).
    pub grouped: Vec<String>,
    /// Hidden: a group member that is not the group's shown tab.
    pub hidden: bool,
    /// It asked for attention (`urgent`) and has not had the focus since.
    pub urgent: bool,
    /// An X11 app.
    pub xwayland: bool,
    /// 0 = the window with the focus, 1 = the one before … (`-1`: never focused).
    pub focus_history: i64,
}

impl Client {
    /// Put away with Super+Z (ewe's `special:minimized`, or the retired Pen).
    pub fn minimized(&self) -> bool {
        matches!(self.workspace_name.as_str(), "special:minimized" | "special:pen")
    }

    /// The same window as [`Model::active_window`] describes one.
    pub fn window(&self) -> Window {
        Window {
            address: self.address.clone(),
            class: self.class.clone(),
            title: self.title.clone(),
            workspace: self.workspace,
            pid: self.pid,
            floating: self.floating,
            fullscreen: self.fullscreen,
            xwayland: self.xwayland,
        }
    }
}

impl Model {
    /// The window at `address`, when it is in the list.
    pub fn client(&self, address: &str) -> Option<&Client> {
        self.clients.iter().find(|c| c.address == address)
    }
}

/// An output.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Monitor {
    /// Hyprland's id.
    pub id: i64,
    /// The connector (`DP-1`).
    pub name: String,
    /// Make, model and serial, as Hyprland puts them together.
    pub description: String,
    /// Pixels.
    pub width: u32,
    /// Pixels.
    pub height: u32,
    /// Its place in the layout (logical pixels).
    pub x: i32,
    /// Its place in the layout.
    pub y: i32,
    /// The scale.
    pub scale: f32,
    /// It has the focus.
    pub focused: bool,
    /// The workspace on it.
    pub active_workspace: i64,
    /// The special workspace shown on it (`special:minimized`), if any.
    pub special_workspace: Option<String>,
    /// Turned off in the config.
    pub disabled: bool,
}

/// A workspace.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Workspace {
    /// Hyprland's id (ewe gives each display a block of ten:
    /// `ewe::workspaces` shows 1, 2, 3 …).
    pub id: i64,
    /// Its name.
    pub name: String,
    /// The monitor it is on.
    pub monitor: String,
    /// How many windows.
    pub windows: u32,
    /// A window on it is fullscreen.
    pub fullscreen: bool,
}

/// A window.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Window {
    /// `0x…`: what dispatchers take (`address:0x…`).
    pub address: String,
    /// The app's class.
    pub class: String,
    /// Its title.
    pub title: String,
    /// The workspace it is on.
    pub workspace: i64,
    /// The process.
    pub pid: i64,
    /// Floating.
    pub floating: bool,
    /// Fullscreen (any mode).
    pub fullscreen: bool,
    /// An X11 app.
    pub xwayland: bool,
}

/// The main keyboard's layouts.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Keyboard {
    /// The device.
    pub name: String,
    /// The active layout's name ("English (US)").
    pub layout: String,
    /// The layouts' codes ("us", "ge").
    pub layouts: Vec<String>,
    /// Which one is active.
    pub index: usize,
}

/// An event from `.socket2.sock`. Hyprland sends most events twice (`v1`
/// and `v2`); the typed ones here are the `v2` forms, the `v1` twins come
/// as [`Event::Other`].
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case", tag = "event")]
pub enum Event {
    /// `workspacev2`: the focused workspace changed.
    Workspace {
        /// Its id.
        id: i64,
        /// Its name.
        name: String,
    },
    /// `focusedmonv2`: the focused monitor changed.
    FocusedMonitor {
        /// The monitor.
        monitor: String,
        /// Its workspace.
        workspace: i64,
    },
    /// `activewindowv2`: the focused window changed (`None`: none).
    ActiveWindow {
        /// Its address.
        address: Option<String>,
    },
    /// `openwindow`.
    OpenWindow {
        /// Its address.
        address: String,
        /// The workspace's name.
        workspace: String,
        /// Its class.
        class: String,
        /// Its title.
        title: String,
    },
    /// `closewindow`.
    CloseWindow {
        /// Its address.
        address: String,
    },
    /// `movewindowv2`: a window went to another workspace.
    MoveWindow {
        /// Its address.
        address: String,
        /// The workspace's id.
        workspace: i64,
    },
    /// `createworkspacev2`.
    CreateWorkspace {
        /// Its id.
        id: i64,
        /// Its name.
        name: String,
    },
    /// `destroyworkspacev2`.
    DestroyWorkspace {
        /// Its id.
        id: i64,
        /// Its name.
        name: String,
    },
    /// `monitoraddedv2`.
    MonitorAdded {
        /// Its id.
        id: i64,
        /// The connector.
        name: String,
        /// Its description.
        description: String,
    },
    /// `monitorremovedv2`.
    MonitorRemoved {
        /// Its id.
        id: i64,
        /// The connector.
        name: String,
        /// Its description.
        description: String,
    },
    /// `activelayout`: a keyboard's layout changed.
    ActiveLayout {
        /// The keyboard.
        keyboard: String,
        /// The layout's name.
        layout: String,
    },
    /// `fullscreen`: the active window went fullscreen or back.
    Fullscreen {
        /// Fullscreen now.
        on: bool,
    },
    /// `urgent`: a window asks for attention.
    Urgent {
        /// Its address.
        address: String,
    },
    /// `submap`: a keybind submap was entered (`""`: left).
    Submap {
        /// Its name.
        name: String,
    },
    /// `configreloaded`.
    ConfigReloaded,
    /// `windowtitlev2`: a window's title changed.
    WindowTitle {
        /// Its address.
        address: String,
        /// The new title.
        title: String,
    },
    /// `screencast`: something started or stopped capturing (owner 0: a
    /// monitor, 1: a window).
    Screencast {
        /// Capturing now.
        on: bool,
        /// What is captured.
        owner: i64,
    },
    /// Anything else, as sent.
    Other {
        /// The event's name.
        name: String,
        /// Its data.
        data: String,
    },
}

/// Addresses come as bare hex in events and `0x…` in queries.
fn address(a: &str) -> String {
    let a = a.trim();
    if a.starts_with("0x") || a.is_empty() { a.to_owned() } else { format!("0x{a}") }
}

impl Event {
    /// One `name>>data` line.
    pub fn parse(line: &str) -> Option<Event> {
        let (name, data) = line.split_once(">>")?;
        let f = |n: usize| -> Vec<&str> { data.splitn(n, ',').collect() };
        let num = |s: &str| s.trim().parse::<i64>().unwrap_or(-1);
        let other = || Event::Other { name: name.to_owned(), data: data.to_owned() };
        Some(match name {
            "workspacev2" => match f(2)[..] {
                [id, n] => Event::Workspace { id: num(id), name: n.to_owned() },
                _ => other(),
            },
            "focusedmonv2" => match f(2)[..] {
                [m, ws] => Event::FocusedMonitor { monitor: m.to_owned(), workspace: num(ws) },
                _ => other(),
            },
            "activewindowv2" => {
                let a = data.trim();
                Event::ActiveWindow { address: (!a.is_empty() && a != ",").then(|| address(a)) }
            }
            "openwindow" => match f(4)[..] {
                [a, ws, c, t] => Event::OpenWindow {
                    address: address(a),
                    workspace: ws.to_owned(),
                    class: c.to_owned(),
                    title: t.to_owned(),
                },
                _ => other(),
            },
            "closewindow" => Event::CloseWindow { address: address(data) },
            "movewindowv2" => match f(3)[..] {
                [a, ws, _] => Event::MoveWindow { address: address(a), workspace: num(ws) },
                _ => other(),
            },
            "createworkspacev2" | "destroyworkspacev2" => match f(2)[..] {
                [id, n] if name == "createworkspacev2" => Event::CreateWorkspace { id: num(id), name: n.to_owned() },
                [id, n] => Event::DestroyWorkspace { id: num(id), name: n.to_owned() },
                _ => other(),
            },
            "monitoraddedv2" | "monitorremovedv2" => match f(3)[..] {
                [id, n, d] if name == "monitoraddedv2" => {
                    Event::MonitorAdded { id: num(id), name: n.to_owned(), description: d.to_owned() }
                }
                [id, n, d] => Event::MonitorRemoved { id: num(id), name: n.to_owned(), description: d.to_owned() },
                _ => other(),
            },
            "activelayout" => match f(2)[..] {
                [k, l] => Event::ActiveLayout { keyboard: k.to_owned(), layout: l.to_owned() },
                _ => other(),
            },
            "fullscreen" => Event::Fullscreen { on: data.trim() == "1" },
            "urgent" => Event::Urgent { address: address(data) },
            "submap" => Event::Submap { name: data.to_owned() },
            "configreloaded" => Event::ConfigReloaded,
            "windowtitlev2" => match f(2)[..] {
                [a, t] => Event::WindowTitle { address: address(a), title: t.to_owned() },
                _ => other(),
            },
            "screencast" => match f(2)[..] {
                [s, o] => Event::Screencast { on: s.trim() == "1", owner: num(o) },
                _ => other(),
            },
            _ => other(),
        })
    }
}

#[cfg(feature = "hyprland")]
mod client;
#[cfg(feature = "hyprland")]
pub use client::{Instance, dispatch, eval, events, query, request, watch};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_parse() {
        assert_eq!(Event::parse("workspacev2>>13,13"), Some(Event::Workspace { id: 13, name: "13".into() }));
        assert_eq!(
            Event::parse("focusedmonv2>>DP-1,2"),
            Some(Event::FocusedMonitor { monitor: "DP-1".into(), workspace: 2 })
        );
        assert_eq!(
            Event::parse("activewindowv2>>55b795bb9cc0"),
            Some(Event::ActiveWindow { address: Some("0x55b795bb9cc0".into()) })
        );
        assert_eq!(Event::parse("activewindowv2>>"), Some(Event::ActiveWindow { address: None }));
        assert_eq!(
            Event::parse("openwindow>>55b7,3,kitty,a, title, with commas"),
            Some(Event::OpenWindow {
                address: "0x55b7".into(),
                workspace: "3".into(),
                class: "kitty".into(),
                title: "a, title, with commas".into()
            })
        );
        assert_eq!(
            Event::parse("movewindowv2>>55b7,13,13"),
            Some(Event::MoveWindow { address: "0x55b7".into(), workspace: 13 })
        );
        assert_eq!(Event::parse("destroyworkspacev2>>4,4"), Some(Event::DestroyWorkspace { id: 4, name: "4".into() }));
        assert_eq!(
            Event::parse("monitoraddedv2>>2,HDMI-A-2,Dell Inc. U2720Q, ABC"),
            Some(Event::MonitorAdded { id: 2, name: "HDMI-A-2".into(), description: "Dell Inc. U2720Q, ABC".into() })
        );
        assert_eq!(
            Event::parse("activelayout>>logitech-wireless-keyboard-pid:4023,Georgian"),
            Some(Event::ActiveLayout {
                keyboard: "logitech-wireless-keyboard-pid:4023".into(),
                layout: "Georgian".into()
            })
        );
        assert_eq!(
            Event::parse("windowtitlev2>>55b7,vim: a,b"),
            Some(Event::WindowTitle { address: "0x55b7".into(), title: "vim: a,b".into() })
        );
        assert_eq!(Event::parse("screencast>>1,0"), Some(Event::Screencast { on: true, owner: 0 }));
        assert_eq!(Event::parse("configreloaded>>"), Some(Event::ConfigReloaded));
        // the v1 twins are Other, so nobody handles a switch twice
        assert_eq!(Event::parse("workspace>>13"), Some(Event::Other { name: "workspace".into(), data: "13".into() }));
        assert_eq!(Event::parse("no separator"), None);
    }
}
