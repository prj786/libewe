//! Notifications: the shell's `org.freedesktop.Notifications` server (spec
//! 1.2), and a read-only view of whoever serves it now.
//!
//! [`serve`] claims the name (never taking it from another server — then the
//! model says `available: false` and why) and keeps the history:
//! notifications stay until dismissed, even after their banner timed out.
//! Close reasons follow the spec ([`CloseReason`]). The shell draws banners
//! from [`Event::Notified`] and the list from [`Model::notifications`].
//!
//! Over the spec, as ewe's `Notifications.qml` and `Globals.qml` do today:
//! - **Inline reply** (KDE's extension, what KDE Connect uses): capability
//!   `inline-reply`; an action keyed `inline-reply` becomes [`Notification::reply`]
//!   (with `x-kde-reply-placeholder-text` / `x-kde-reply-submit-button-text`)
//!   instead of a button; [`Server::reply`] sends `NotificationReplied(id, text)`.
//! - **`x-kde-display-appname`** is advertised (kdeconnectd checks for it):
//!   a phone's notification carries the sender as its title and the phone
//!   app's name apart.
//! - **Phone notifications** ([`Notification::phone`], `Globals.phoneNote`):
//!   one is the phone's when it has `x-kdeconnect-source-device` or
//!   `x-kde-origin-name`, or comes from `org.kde.kdeconnect.daemon` / "KDE
//!   Connect"; its app is `x-kde-display-appname` ("ewe Mobile" when none),
//!   its phone the origin name, else the device, else "Phone"; grouped by
//!   `phone + U+001F + app`.
//! - **Pictures**: `image-data` (`image_data`, `icon_data`) decoded to RGBA,
//!   `image-path` kept; the body both as sent (markup) and as plain text.
//! - **Do not disturb and game mode**: everything enters the history; a
//!   banner (`popup`) is held while game mode holds them (`set_held`, without
//!   touching the person's own DND switch) and under DND except for critical
//!   ones.
//! - **Activation tokens**: [`Server::invoke`] sends `ActivationToken` (when
//!   the shell has one) before `ActionInvoked`, so the app may take focus.

use std::sync::Arc;

use serde::Serialize;

/// The notification server and its history.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Model {
    /// We are the notification server (or, for [`observe`], one is running).
    pub available: bool,
    /// Why not, in plain words (empty while available).
    pub reason: String,
    /// Do not disturb: banners only for critical notifications.
    pub dnd: bool,
    /// Game mode holds every banner (they still go into the history).
    pub held: bool,
    /// The history, oldest first.
    pub notifications: Vec<Notification>,
}

/// What the server tells the shell.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case", tag = "event")]
#[allow(clippy::large_enum_variant)] // one per notification; a Box would only add friction
pub enum Event {
    /// The whole model, after any change.
    Model(Model),
    /// New, or replaced in place (same id): show a banner when `popup`.
    Notified {
        /// The notification.
        notification: Notification,
        /// Show a banner (false under DND or game mode).
        popup: bool,
    },
    /// It closed (`NotificationClosed` went out).
    Closed {
        /// Its id.
        id: u32,
        /// Why.
        reason: CloseReason,
    },
}

/// Why a notification closed (the spec's numbers).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum CloseReason {
    /// 1: its banner timed out (it stays in the history).
    Expired,
    /// 2: the person dismissed it (or chose an action).
    Dismissed,
    /// 3: the app closed it (`CloseNotification`).
    Closed,
    /// 4: anything else.
    Undefined,
}

impl CloseReason {
    /// The spec's number.
    pub fn code(self) -> u32 {
        match self {
            CloseReason::Expired => 1,
            CloseReason::Dismissed => 2,
            CloseReason::Closed => 3,
            CloseReason::Undefined => 4,
        }
    }

    /// From the spec's number.
    pub fn from_code(n: u32) -> CloseReason {
        match n {
            1 => CloseReason::Expired,
            2 => CloseReason::Dismissed,
            3 => CloseReason::Closed,
            _ => CloseReason::Undefined,
        }
    }
}

/// How urgent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Urgency {
    /// 0.
    Low,
    /// 1.
    #[default]
    Normal,
    /// 2: never expires, shows under DND.
    Critical,
}

/// A button.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Action {
    /// What `ActionInvoked` sends back (`"default"` is a click on the card).
    pub key: String,
    /// What the button says.
    pub label: String,
}

/// The inline reply field (KDE's `inline-reply` action).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Reply {
    /// The action's label ("Reply").
    pub label: String,
    /// `x-kde-reply-placeholder-text`.
    pub placeholder: String,
    /// `x-kde-reply-submit-button-text`.
    pub submit: String,
}

/// A notification from a phone (KDE Connect), as `Globals.phoneNote` reads it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Phone {
    /// The phone app ("ewe Mobile" when the phone does not say).
    pub app: String,
    /// The phone's name.
    pub phone: String,
    /// What the shell groups by: `phone + U+001F + app`.
    pub key: String,
}

/// A picture sent with a notification (`image-data`), as RGBA8.
/// Serialized as its size only.
#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// `width * height * 4` bytes, R G B A.
    pub rgba: Arc<[u8]>,
}

impl Serialize for Image {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut st = s.serialize_struct("Image", 3)?;
        st.serialize_field("width", &self.width)?;
        st.serialize_field("height", &self.height)?;
        st.serialize_field("bytes", &self.rgba.len())?;
        st.end()
    }
}

/// One notification.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Notification {
    /// The server's id.
    pub id: u32,
    /// `app_name` as sent.
    pub app_name: String,
    /// `app_icon` as sent (a theme name, a path or a file:// URI).
    pub app_icon: String,
    /// The title.
    pub summary: String,
    /// The body as sent (it may hold the spec's markup).
    pub body: String,
    /// The body as plain text: markup stripped, entities decoded.
    pub body_text: String,
    /// The buttons, in order (`inline-reply` is not one: see `reply`).
    pub actions: Vec<Action>,
    /// How urgent.
    pub urgency: Urgency,
    /// As sent: -1 server default, 0 never, otherwise milliseconds.
    pub timeout_ms: i32,
    /// Unix seconds when it arrived (or was last replaced).
    pub time: i64,
    /// `desktop-entry` hint: the app's desktop id.
    pub desktop_entry: String,
    /// `category` hint ("im.received", "device.added" …).
    pub category: String,
    /// `resident`: stays after an action.
    pub resident: bool,
    /// `transient`: never kept in a history (the shell may still list it now).
    pub transient: bool,
    /// The picture it carried (`image-data`, `image_data`, `icon_data`).
    pub image: Option<Image>,
    /// `image-path` (or `image_path`): a file, a URI or an icon name.
    pub image_path: String,
    /// `x-kde-display-appname`: the app on the other side (a phone app).
    pub display_app_name: String,
    /// The inline reply field, when the app offers one.
    pub reply: Option<Reply>,
    /// From a phone (KDE Connect).
    pub phone: Option<Phone>,
}

impl Notification {
    /// How long its banner should stay: `None` = until dismissed. Critical
    /// ones and `timeout 0` never expire; -1 uses `default_ms`.
    pub fn popup_timeout(&self, default_ms: u64) -> Option<std::time::Duration> {
        if self.urgency == Urgency::Critical || self.timeout_ms == 0 {
            return None;
        }
        let ms = if self.timeout_ms < 0 { default_ms } else { self.timeout_ms as u64 };
        Some(std::time::Duration::from_millis(ms))
    }

    /// It carries a picture of its own (not only the app's icon).
    pub fn has_picture(&self) -> bool {
        self.image.is_some() || !self.image_path.is_empty()
    }

    /// The `default` action (a click on the card) is offered.
    pub fn has_default_action(&self) -> bool {
        self.actions.iter().any(|a| a.key == "default")
    }

    /// The app's name the shell shows and groups by (the phone app for a
    /// phone's notification).
    pub fn shown_app_name(&self) -> &str {
        match &self.phone {
            Some(p) => &p.app,
            None if self.app_name.is_empty() => "Notification",
            None => &self.app_name,
        }
    }
}

/// Whether a notification is a phone's, and how to show it
/// (`Globals.phoneNote`). `source_device` is `x-kdeconnect-source-device`,
/// `origin` `x-kde-origin-name`, `display_app` `x-kde-display-appname`.
pub fn phone_note(
    app_name: &str,
    desktop_entry: &str,
    source_device: &str,
    origin: &str,
    display_app: &str,
) -> Option<Phone> {
    let from = !source_device.is_empty()
        || !origin.is_empty()
        || desktop_entry == "org.kde.kdeconnect.daemon"
        || app_name == "KDE Connect";
    if !from {
        return None;
    }
    let app = if display_app.is_empty() { "ewe Mobile" } else { display_app };
    let phone = if !origin.is_empty() {
        origin
    } else if !source_device.is_empty() {
        source_device
    } else {
        "Phone"
    };
    Some(Phone { app: app.to_owned(), phone: phone.to_owned(), key: format!("{phone}\u{1f}{app}") })
}

/// Notification body markup (`<b> <i> <u> <a href> <img alt>`) → plain text.
/// Tags are removed, `<br>` becomes a newline, `<img alt="x">` becomes `x`,
/// entities are decoded. A `<` that doesn't start a tag stays (apps send
/// "a < b" unescaped all the time).
pub fn strip_markup(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(pos) = rest.find('<') {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + 1..];
        let looks_like_tag = after.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '/');
        match (looks_like_tag, after.find('>')) {
            (true, Some(end)) if !after[..end].contains('<') => {
                let tag = &after[..end];
                let name =
                    tag.trim_start_matches('/').split(|c: char| c.is_whitespace() || c == '/').next().unwrap_or("");
                if name.eq_ignore_ascii_case("br") {
                    out.push('\n');
                } else if name.eq_ignore_ascii_case("img")
                    && let Some(alt) = attr(tag, "alt")
                {
                    out.push_str(&alt);
                }
                rest = &after[end + 1..];
            }
            _ => {
                out.push('<');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    decode_entities(&out)
}

fn attr(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let start = lower.find(&format!("{name}="))? + name.len() + 1;
    let value = tag.get(start..)?;
    let quote = value.chars().next().filter(|c| *c == '"' || *c == '\'')?;
    let value = &value[1..];
    Some(value[..value.find(quote)?].to_owned())
}

fn decode_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + 1..];
        let decoded = after.find(';').filter(|e| *e <= 8).and_then(|end| {
            let name = &after[..end];
            let ch = match name {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                _ => {
                    let num = name.strip_prefix('#')?;
                    let code = match num.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                        None => num.parse().ok()?,
                    };
                    char::from_u32(code)?
                }
            };
            Some((ch, end + 1))
        });
        match decoded {
            Some((ch, used)) => {
                out.push(ch);
                rest = &after[used..];
            }
            None => {
                out.push('&');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// `image-data` (`(iiibiiay)`: width, height, rowstride, has alpha, bits per
/// sample, channels, bytes) → RGBA8. `None` for anything that doesn't add up
/// (only 8 bits per sample, 3 or 4 channels, rows that fit the bytes).
pub fn image_from_raw(
    width: i32,
    height: i32,
    rowstride: i32,
    has_alpha: bool,
    bits: i32,
    channels: i32,
    data: &[u8],
) -> Option<Image> {
    if width <= 0 || height <= 0 || width > 8192 || height > 8192 || bits != 8 {
        return None;
    }
    let (w, h, stride, ch) = (width as usize, height as usize, rowstride as usize, channels as usize);
    if !(ch == 3 || ch == 4) || has_alpha != (ch == 4) || rowstride < (w * ch) as i32 {
        return None;
    }
    if data.len() < stride * (h - 1) + w * ch {
        return None;
    }
    let mut rgba = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        let row = &data[y * stride..];
        for x in 0..w {
            let px = &row[x * ch..x * ch + ch];
            rgba.extend_from_slice(&[px[0], px[1], px[2], if ch == 4 { px[3] } else { 255 }]);
        }
    }
    Some(Image { width: width as u32, height: height as u32, rgba: rgba.into() })
}

/// The server's well-known name.
pub const NAME: &str = "org.freedesktop.Notifications";
/// The server's object path.
pub const PATH: &str = "/org/freedesktop/Notifications";

#[cfg(feature = "notifications")]
mod backend;
#[cfg(feature = "notifications")]
pub use backend::{Server, observe, observe_on, serve, serve_on};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markup_is_stripped() {
        assert_eq!(strip_markup("<b>Bold</b> and <i>italic</i>"), "Bold and italic");
        assert_eq!(strip_markup(r#"see <a href="http://x.org/?a=1&amp;b=2">this</a>"#), "see this");
        assert_eq!(strip_markup("line<br/>two<br>three"), "line\ntwo\nthree");
        assert_eq!(strip_markup(r#"<img src="a.png" alt="a cat"/> hi"#), "a cat hi");
        assert_eq!(strip_markup("a &lt; b &amp;&amp; c &gt; d &quot;q&quot; &#39;x&#x41;"), "a < b && c > d \"q\" 'xA");
        assert_eq!(strip_markup("1 < 2 and 3 > 2"), "1 < 2 and 3 > 2");
        assert_eq!(strip_markup("a <3 b"), "a <3 b");
        assert_eq!(strip_markup("fish & chips; &unknown;"), "fish & chips; &unknown;");
        assert_eq!(strip_markup("<b>unclosed"), "unclosed");
        assert_eq!(strip_markup("ünï <u>cödé</u> ✓"), "ünï cödé ✓");
    }

    #[test]
    fn phone_notes_follow_globals_phone_note() {
        // not a phone
        assert_eq!(phone_note("Firefox", "firefox", "", "", ""), None);
        // the device id alone
        let p = phone_note("KDE Connect", "", "a1b2c3", "", "WhatsApp").unwrap();
        assert_eq!((p.app.as_str(), p.phone.as_str(), p.key.as_str()), ("WhatsApp", "a1b2c3", "a1b2c3\u{1f}WhatsApp"));
        // the origin name beats the device id; no app → ewe Mobile
        let p = phone_note("x", "", "a1b2c3", "Pixel 8", "").unwrap();
        assert_eq!(
            (p.app.as_str(), p.phone.as_str(), p.key.as_str()),
            ("ewe Mobile", "Pixel 8", "Pixel 8\u{1f}ewe Mobile")
        );
        // only the daemon's desktop entry, or only the app name
        assert_eq!(phone_note("x", "org.kde.kdeconnect.daemon", "", "", "").unwrap().phone, "Phone");
        assert_eq!(phone_note("KDE Connect", "", "", "", "").unwrap().key, "Phone\u{1f}ewe Mobile");
    }

    #[test]
    fn image_data_becomes_rgba() {
        // 2×1 RGB with a padded row stride of 8
        let img = image_from_raw(2, 1, 8, false, 8, 3, &[1, 2, 3, 4, 5, 6, 0, 0]).unwrap();
        assert_eq!((img.width, img.height), (2, 1));
        assert_eq!(&*img.rgba, &[1, 2, 3, 255, 4, 5, 6, 255]);
        // 1×2 RGBA
        let img = image_from_raw(1, 2, 4, true, 8, 4, &[9, 8, 7, 6, 5, 4, 3, 2]).unwrap();
        assert_eq!(&*img.rgba, &[9, 8, 7, 6, 5, 4, 3, 2]);
        // too short, wrong bits, alpha that disagrees with the channels
        assert!(image_from_raw(2, 2, 6, false, 8, 3, &[0; 7]).is_none());
        assert!(image_from_raw(1, 1, 3, false, 16, 3, &[0; 6]).is_none());
        assert!(image_from_raw(1, 1, 4, false, 8, 4, &[0; 4]).is_none());
        assert_eq!(
            serde_json::to_string(&image_from_raw(1, 1, 3, false, 8, 3, &[0; 3]).unwrap()).unwrap(),
            r#"{"width":1,"height":1,"bytes":4}"#
        );
    }
}
