//! The system tray: StatusNotifierItem, under the `org.kde.*` names every
//! toolkit uses (GTK's libappindicator / Ayatana, Qt, Electron), and the
//! items' DBusMenu menus.
//!
//! Two ways in:
//! - [`serve`] — the shell's tray. The **watcher**
//!   (`org.kde.StatusNotifierWatcher`, the registry items announce themselves
//!   to) when the name is free — never taken from another owner, taken when
//!   that owner leaves; the **host** (registered, so items know they are
//!   shown), which follows the items' own signals (`NewIcon`, `NewTitle`,
//!   `NewStatus`, `NewToolTip` …); and the item actions (`Activate`, the menu
//!   …) as methods on the [`Server`], each a task of its own so an app that
//!   hangs (3 s timeout) holds nothing else up.
//! - [`watch`] — read-only: an EXISTING watcher's items and their signals,
//!   without registering as a host or claiming any name (a second view of the
//!   live shell's tray: system-watch, the gallery's System page).
//!
//! Keys are always `"<bus name><object path>"`: an item registered as an
//! object path (Ayatana) gets the sender's unique name in front. Menus
//! (`menu`): `Server::open_menu` sends [`Event::Menu`], again on every
//! `LayoutUpdated` / `ItemsPropertiesUpdated` while it is open (those signals
//! are subscribed only then — some apps send `LayoutUpdated` every second
//! with nothing open), and `close_menu` tells the app. `activate` on an item
//! that is only a menu (`ItemIsMenu`, or `Activate` fails) sends its menu.
//!
//! Spec followed: ewe-services' tray (the ewe-ui shell, 2026-11) and
//! Quickshell's `SystemTray` as ewe's `Bar.qml` uses it (`ImeState.qml`
//! watches fcitx5's item, id `Fcitx`, through it).

use std::sync::Arc;

use serde::Serialize;

pub mod menu;
pub use menu::{MenuNode, Toggle};

/// The tray.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Model {
    /// [`serve`]: we are a registered host of a watcher (ours or another's).
    /// [`watch`]: a watcher is there.
    pub available: bool,
    /// The items, in registration order.
    pub items: Vec<Item>,
}

impl Model {
    /// The item with this `id` (`"Fcitx"` is fcitx5's).
    pub fn by_id(&self, id: &str) -> Option<&Item> {
        self.items.iter().find(|i| i.id == id)
    }
}

/// What the tray server tells the shell.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case", tag = "event")]
pub enum Event {
    /// The items changed (one came, went, or changed its icon, title …).
    Model(Model),
    /// A menu to show (asked for with `open_menu`, or what `activate` fell
    /// back to), or a newer layout of the one that is open.
    Menu(Menu),
}

/// An item's menu.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Menu {
    /// The item's key ([`Item::key`]).
    pub item: String,
    /// The menu's root; its children are the first level.
    pub root: MenuNode,
}

/// `Status`: a passive item may be hidden (the bar hides it).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ItemStatus {
    /// Nothing to say; may be hidden.
    Passive,
    /// Shown.
    #[default]
    Active,
    /// Wants the person (the attention icon shows).
    NeedsAttention,
}

/// One pixmap of an icon: ARGB32 in network byte order (the spec's `a(iiay)`).
/// Serialized as its size only (`{"width","height","bytes"}`).
#[derive(Clone, Debug, PartialEq)]
pub struct IconPixmap {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// `width * height * 4` bytes, A R G B per pixel.
    pub argb: Arc<[u8]>,
}

impl Serialize for IconPixmap {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut st = s.serialize_struct("IconPixmap", 3)?;
        st.serialize_field("width", &self.width)?;
        st.serialize_field("height", &self.height)?;
        st.serialize_field("bytes", &self.argb.len())?;
        st.end()
    }
}

/// An item's tooltip.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct ToolTip {
    /// A theme icon name.
    pub icon_name: String,
    /// The first line.
    pub title: String,
    /// The rest, markup stripped.
    pub text: String,
}

/// One tray item.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Item {
    /// `"<bus name><object path>"` as registered: what the actions take.
    pub key: String,
    /// The bus name it is reached at.
    pub service: String,
    /// Its object path.
    pub path: String,
    /// The unique name (`:1.42`) its signals come from.
    pub unique: String,
    /// `Id`: the app's own name for it ("blueman", "nm-applet", "Fcitx").
    pub id: String,
    /// `Category` (ApplicationStatus, Communications, SystemServices, Hardware).
    pub category: String,
    /// `Title`.
    pub title: String,
    /// `Status`.
    pub status: ItemStatus,
    /// `IconName`.
    pub icon_name: String,
    /// A folder to look for `icon_name` in before the icon theme.
    pub icon_theme_path: String,
    /// `IconPixmap`.
    pub icon_pixmaps: Vec<IconPixmap>,
    /// `AttentionIconName`.
    pub attention_icon_name: String,
    /// `AttentionIconPixmap`.
    pub attention_pixmaps: Vec<IconPixmap>,
    /// `OverlayIconName`.
    pub overlay_icon_name: String,
    /// `OverlayIconPixmap`.
    pub overlay_pixmaps: Vec<IconPixmap>,
    /// `ToolTip`.
    pub tooltip: ToolTip,
    /// Its DBusMenu object path, when it has a menu.
    pub menu: Option<String>,
    /// It is only a menu: a click opens it instead of `Activate`.
    pub item_is_menu: bool,
}

impl Item {
    /// The pixmap to scale to `px` physical pixels: the smallest at least
    /// that big, else the biggest.
    pub fn pixmap_for(pixmaps: &[IconPixmap], px: u32) -> Option<&IconPixmap> {
        pixmaps
            .iter()
            .filter(|p| p.width >= px && p.height >= px)
            .min_by_key(|p| p.width * p.height)
            .or_else(|| pixmaps.iter().max_by_key(|p| p.width * p.height))
    }

    /// The name and pixmaps to show now: the attention icon while it needs
    /// attention (when it has one), else the icon.
    pub fn shown_icon(&self) -> (&str, &[IconPixmap]) {
        if self.status == ItemStatus::NeedsAttention
            && (!self.attention_icon_name.is_empty() || !self.attention_pixmaps.is_empty())
        {
            (&self.attention_icon_name, &self.attention_pixmaps)
        } else {
            (&self.icon_name, &self.icon_pixmaps)
        }
    }
}

/// The watcher's well-known name.
pub const WATCHER: &str = "org.kde.StatusNotifierWatcher";
/// The watcher's object path.
pub const WATCHER_PATH: &str = "/StatusNotifierWatcher";
/// The item interface.
pub const ITEM_IFACE: &str = "org.kde.StatusNotifierItem";
/// An item's default object path.
pub const ITEM_PATH: &str = "/StatusNotifierItem";

/// An item's key from what it registered with: a bus name (its path is the
/// default one), a `name/path`, or an object path (the sender is the name).
pub fn item_key(service: &str, sender: &str) -> String {
    if service.starts_with('/') {
        format!("{sender}{service}")
    } else if service.contains('/') {
        service.to_owned()
    } else {
        format!("{service}{ITEM_PATH}")
    }
}

/// `"<bus name><path>"` → (bus name, path).
pub fn split_key(key: &str) -> (&str, &str) {
    match key.find('/') {
        Some(i) => (&key[..i], &key[i..]),
        None => (key, ITEM_PATH),
    }
}

#[cfg(feature = "tray")]
mod backend;
#[cfg(feature = "tray")]
pub use backend::{Server, serve, serve_on, watch, watch_on};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_follow_what_the_item_registered() {
        assert_eq!(
            item_key("org.kde.StatusNotifierItem-12-1", ":1.5"),
            "org.kde.StatusNotifierItem-12-1/StatusNotifierItem"
        );
        assert_eq!(item_key("/org/ayatana/NotificationItem/nm", ":1.9"), ":1.9/org/ayatana/NotificationItem/nm");
        assert_eq!(item_key(":1.7", ":1.7"), ":1.7/StatusNotifierItem");
        assert_eq!(item_key(":1.7/x/y", ":1.8"), ":1.7/x/y");
        assert_eq!(split_key(":1.9/org/ayatana/NotificationItem/nm"), (":1.9", "/org/ayatana/NotificationItem/nm"));
        assert_eq!(split_key("org.x"), ("org.x", "/StatusNotifierItem"));
    }

    #[test]
    fn pixmaps_serialize_as_their_size() {
        let p = IconPixmap { width: 2, height: 2, argb: vec![255u8; 16].into() };
        assert_eq!(serde_json::to_string(&p).unwrap(), r#"{"width":2,"height":2,"bytes":16}"#);
        assert_eq!(Item::pixmap_for(std::slice::from_ref(&p), 40).map(|p| p.width), Some(2));
    }
}
