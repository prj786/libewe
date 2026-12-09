//! The schema of `ewe.conf`, as data in one place: every key's type, default,
//! domain (what a write regenerates), whether it is this machine's own
//! (never synced) or shared, how a list merges item by item, and the notes
//! written above each section. `ewe-conf schema` publishes it as a JSON
//! Schema (draft 2020-12) for ewe Settings' forms, plugins and editors.
//!
//! The tool's behaviour reads these tables: [`theme_map`] (the keys mirrored
//! into the shell's `user-theme.json`), [`enum_values`] (the keys `set`
//! refuses anything else for), [`get_default`], [`domain`], [`is_local_only`],
//! [`list_key`], [`section_note`]. A JSON-Schema `enum` is only given where
//! `set` enforces it; documented choices `set` does not enforce are
//! `examples`, so the schema is never stricter than the tool.

use crate::json;
use crate::obj;
use crate::value::{Map, Value};

/// The document's shape version (`schema = 1`).
pub const SCHEMA: i64 = 1;

/// The top-level tables, in the order the file writes them first.
pub const TOP_ORDER: &[&str] = &["schema", "desktop", "apps", "plugins", "system", "sync"];

/// A key's type.
#[derive(Debug, Clone, Copy)]
pub enum Ty {
    /// `true` / `false`.
    Bool,
    /// An integer.
    Int,
    /// An integer `set` holds to a range.
    IntRange(i64, i64),
    /// One of these integers (`set` refuses others).
    IntEnum(&'static [i64]),
    /// A number (integer or float).
    Number,
    /// A string.
    Str,
    /// A colour `#rrggbb` (`set` normalises `#rgb`, case, a missing `#`).
    Hex,
    /// One of these strings (`set` refuses others).
    Enum(&'static [&'static str]),
    /// A string; these are the documented choices, others are stored.
    Choice(&'static [&'static str]),
    /// A list of strings.
    StrList,
    /// A list of anything.
    List,
    /// A table (the keys below it describe the known ones).
    Table,
    /// A list of tables with these documented fields.
    Records(&'static [&'static str]),
    /// Anything.
    Any,
}

/// One key of the file. `*` in a path stands for any key (an app id, a
/// plugin id, an output name …).
#[derive(Debug, Clone, Copy)]
pub struct Key {
    /// Dotted path.
    pub path: &'static str,
    /// Its type.
    pub ty: Ty,
    /// The default the readers use, as JSON text.
    pub default: Option<&'static str>,
    /// The key in `~/.config/quickshell/user-theme.json` that mirrors it.
    pub ui: Option<&'static str>,
    /// `ewe-conf get` answers the default while the key is unset.
    pub get_default: bool,
    /// What it means.
    pub desc: &'static str,
}

const fn key(path: &'static str, ty: Ty, desc: &'static str) -> Key {
    Key { path, ty, default: None, ui: None, get_default: false, desc }
}

impl Key {
    const fn d(mut self, json: &'static str) -> Key {
        self.default = Some(json);
        self
    }
    /// Mirrored into user-theme.json as `ui` (THEME_MAP); `get` answers the default.
    const fn ui(mut self, ui: &'static str) -> Key {
        self.ui = Some(ui);
        self.get_default = true;
        self
    }
    const fn answered(mut self) -> Key {
        self.get_default = true;
        self
    }
}

const ON_OFF: &str = "true or false (also 1/0, yes/no, on/off)";

/// Every key the tool, the shell and ewe's apps know. The `ui` keys are in
/// THEME_MAP's order: new keys enter user-theme.json in this order.
pub const KEYS: &[Key] = &[
    key("schema", Ty::Int, "Version of the document's shape; bumped only when a key changes meaning").d("1"),
    // ── the look ──
    key("desktop.theme.color_scheme", Ty::Choice(&["dark"]), "Kept because Komble reads colorScheme from user-theme.json; the active scheme's variant decides light or dark").d("\"dark\"").ui("colorScheme"),
    key("desktop.theme.accent", Ty::Hex, "The accent colour; the accent roles and the ramp follow it (a scheme with its own accent wins)").d("\"#eeb407\"").ui("accent"),
    key("desktop.theme.scheme", Ty::Str, "ewe-dark, ewe-light, or the slug of a scheme in [[desktop.theme.schemes]]; the pre-v3 value \"accent\" reads as ewe-dark").d("\"ewe-dark\"").ui("scheme"),
    key("desktop.theme.theme_name", Ty::Str, "Vestigial: ewe has one look; kept so a synced file from an older machine round-trips").d("\"flock\"").ui("themeName"),
    key("desktop.theme.corner", Ty::Enum(&["none", "small", "medium", "large", "round"]), "The radius ramp (Look presets); round (pre-v3) reads as large").d("\"medium\"").ui("themeCorner"),
    key("desktop.theme.density", Ty::Enum(&["compact", "comfortable", "roomy"]), "Control heights: control-md 24 / 28 / 32").d("\"comfortable\"").ui("themeDensity"),
    key("desktop.theme.stroke", Ty::Enum(&["none", "thin", "thick"]), "Components' own outlines (border-width-1 0 / 1 / 2)").d("\"thin\"").ui("themeStroke"),
    key("desktop.theme.neutral_tint", Ty::Int, "0-40; kept for older synced files, the v3 derivation does not read it").d("8").ui("neutralTint"),
    key("desktop.theme.tint_borders", Ty::Bool, "Accent-tinted window borders").d("true").ui("tintBorders"),
    key("desktop.theme.window_transparency", Ty::Bool, "Unfocused windows at opacity-inactive; true or false (also 1/0, yes/no, on/off)").d("false").ui("windowTransparency"),
    key("desktop.theme.avatar_shape", Ty::Choice(&["circle", "rounded"]), "The greeter's and the bar's avatar mask").d("\"circle\"").ui("avatarShape"),
    key("desktop.theme.bar_opacity", Ty::IntRange(0, 100), "Glass on the bar, the dock and the lock card (0-100); below 100 the compositor blurs behind them").d("100").ui("barOpacity"),
    key("desktop.theme.app_blur", Ty::Bool, "Every window at 85 % with blur behind it, fullscreen opaque; true or false (also 1/0, yes/no, on/off)").d("false").ui("appBlur"),
    key("desktop.dock.enabled", Ty::Bool, "Legacy: only keeps an upgrader's one-time migration from installing the Dock").d("true").ui("dockEnabled"),
    key("desktop.dock.autohide", Ty::Bool, "Legacy fallback of the Dock plugin's autohide (intelligent hide)").d("false").ui("dockAutohide"),
    key("desktop.dock.icon_size", Ty::Enum(&["small", "medium", "large"]), "Legacy fallback of the Dock plugin's icon_size").d("\"medium\"").ui("dockIconSize"),
    key("desktop.bar.enabled", Ty::Bool, "The bar is shown").d("true").ui("barEnabled"),
    key("desktop.bar.icon_size", Ty::Enum(&["small", "normal", "large"]), "The bar is its icons plus padding: 36 / 40 / 48 px").d("\"normal\"").ui("barIconSize"),
    key("desktop.bar.show", Ty::Table, "Indicator → shown (bool); a missing key means shown; \"plugin:<id>\" is a plugin's Show in bar").d("{}").ui("barShow"),
    key("desktop.bar.collapse", Ty::Bool, "Fold the tray, plugin buttons and the tiling switch behind a chevron").d("false").ui("barCollapse"),
    key("desktop.bar.layout", Ty::Enum(&["split", "merged"]), "split = the top bar and the dock apart; merged = one full-width bar at the bottom holding the dock").d("\"split\"").ui("barLayout"),
    key("desktop.accessibility.reduce_motion", Ty::Bool, ON_OFF).d("false").ui("reduceMotion"),
    key("desktop.accessibility.reduce_transparency", Ty::Bool, "Also turns the compositor's blur and window opacity off; true or false (also 1/0, yes/no, on/off)").d("false").ui("reduceTransparency"),
    key("desktop.accessibility.increase_contrast", Ty::Bool, ON_OFF).d("false").ui("increaseContrast"),
    key("desktop.accessibility.text_scale", Ty::IntEnum(&[100, 115, 130]), "Type grows, and so do the controls, rows and badges it sits in").d("100").ui("textScale"),
    key("desktop.animations.speed", Ty::Number, "One multiplier over every animation: 0 (off), 0.6 (brisk), 1, 2 (showy)").d("1").ui("animationSpeed"),
    key("desktop.tiling.enabled", Ty::Bool, "The desktop's tiling behaviour as one switch; off floats every window").d("true").ui("tilingEnabled"),
    key("desktop.workspaces.mode", Ty::Enum(&["separate", "shared"]), "With two or more displays: each display its own workspaces, or one set across all").d("\"separate\"").ui("workspacesMode"),
    key("desktop.sound.event_sounds", Ty::Bool, "Sounds for desktop events").d("true").ui("eventSounds"),
    key("desktop.power.low_power", Ty::Bool, "Battery-aware timers").d("true").ui("lowPowerEnabled"),
    key("desktop.power.lid_docked_suspend", Ty::Bool, "false keeps working on external monitors when the lid closes").d("false").ui("lidDockedSuspend"),
    key("desktop.power.saver", Ty::Table, "The screensaver stage: enabled, lock, lockAfterMin, min, style").d("{\"enabled\": true, \"lock\": false, \"lockAfterMin\": 5, \"min\": 5, \"style\": \"clock\"}").ui("saver"),
    key("desktop.cursor.size", Ty::IntEnum(&[24, 36, 48, 60, 72, 96]), "The pointer's size in px (the sizes Mocu draws)").d("24").ui("cursorSize"),
    key("desktop.cursor.color", Ty::Enum(&["auto", "white", "black"]), "auto = white on a dark scheme, black on a light one").d("\"auto\"").ui("cursorColor"),
    key("desktop.game.level", Ty::Enum(&["balanced", "ultra"]), "Game mode's level").d("\"ultra\"").ui("gameLevel"),
    key("desktop.game.auto", Ty::Bool, "On while a game runs").d("true").ui("gameAuto"),
    key("desktop.game.close_apps", Ty::Bool, "Ultra closes ewe's background apps until it ends").d("true").ui("gameCloseApps"),
    // ── the rest of the look ──
    key("desktop.theme.schemes", Ty::Records(&["name", "slug", "variant", "accent", "semantic", "source", "base00"]), "User colour schemes (Base24 palettes); written by `ewe-theme scheme`"),
    key("desktop.theme.surface", Ty::Choice(&["solid", "glass"]), "0.12.8's one-release knob: glass reads as bar_opacity 80 while bar_opacity is unset"),
    key("desktop.animations.detail", Ty::Table, "Per-leaf tuning as the Animations pane writes it: enabled, global {ms, curve}, anims {leaf: {on, ms, curve, style, pct}}; a retired overshooting curve is saved as the default preset"),
    // ── displays, windows, input ──
    key("desktop.displays", Ty::Table, "Per-monitor-set profiles, owned by ewe Settings → Displays"),
    key("desktop.displays.lastKey", Ty::Str, "The monitor set plugged in on this machine"),
    key("desktop.window_rules", Ty::Records(&["name", "class", "workspace", "mode"]), "One per app: class (matched case-insensitively), workspace (0 = any), mode (float | tile | \"\")"),
    key("desktop.input.kb_layout", Ty::Str, "Keyboard layouts, comma-joined").d("\"us\""),
    key("desktop.input.kb_variant", Ty::Str, "Variants, parallel to kb_layout").d("\"\""),
    key("desktop.input.kb_options", Ty::Str, "XKB options").d("\"\""),
    key("desktop.input.repeat_rate", Ty::Number, "Key repeat rate").d("25"),
    key("desktop.input.repeat_delay", Ty::Number, "Key repeat delay (ms)").d("600"),
    key("desktop.input.numlock_by_default", Ty::Bool, "Num Lock on at login").d("false"),
    key("desktop.input.sensitivity", Ty::Number, "Pointer sensitivity, -1..1").d("0"),
    key("desktop.input.accel_profile", Ty::Choice(&["", "flat", "adaptive"]), "Pointer acceleration profile; empty = the default").d("\"\""),
    key("desktop.input.natural_scroll", Ty::Bool, "Mouse natural scrolling").d("false"),
    key("desktop.input.left_handed", Ty::Bool, "Swap the mouse buttons").d("false"),
    key("desktop.input.scroll_factor", Ty::Number, "Mouse scroll factor").d("1"),
    key("desktop.input.tp_natural_scroll", Ty::Bool, "Touchpad natural scrolling").d("true"),
    key("desktop.input.tp_tap", Ty::Bool, "Touchpad tap to click").d("true"),
    key("desktop.input.tp_dwt", Ty::Bool, "Touchpad off while typing").d("true"),
    key("desktop.input.tp_clickfinger", Ty::Bool, "Touchpad click-finger behaviour").d("false"),
    key("desktop.input.tp_scroll_factor", Ty::Number, "Touchpad scroll factor").d("1"),
    key("desktop.input.tp_mbe", Ty::Bool, "Touchpad middle-button emulation").d("false"),
    key("desktop.input.tp_drag_lock", Ty::Bool, "Touchpad drag lock").d("false"),
    key("desktop.input.tp_tap_drag", Ty::Bool, "Touchpad tap and drag").d("true"),
    key("desktop.input.devices", Ty::Table, "This machine's mice and touchpads: name → {sensitivity, natural_scroll, left_handed, accel_profile}"),
    key("desktop.ime.enabled", Ty::Bool, "Typing in other languages (fcitx5) is on; true or false (also 1/0, yes/no, on/off)"),
    key("desktop.ime.engines", Ty::StrList, "fcitx5 input method names, in order (pinyin, mozc, hangul …); `set` refuses anything but plain names"),
    key("desktop.language.spellcheck", Ty::StrList, "Hunspell dictionary names (en_US, ka_GE …), up to 16; unset = the system language's dictionary + en_US"),
    key("desktop.language.check_spelling", Ty::Bool, "Check as you type; true or false (also 1/0, yes/no, on/off)").d("true").answered(),
    key("desktop.layout.gaps_in", Ty::Int, "Gap between windows (px)").d("6"),
    key("desktop.layout.gaps_out", Ty::Int, "Gap to the screen edge (px)").d("14"),
    key("desktop.layout.border_size", Ty::Int, "Window border (px)").d("1"),
    key("desktop.layout.rounding", Ty::Int, "Window corner radius (px)").d("12"),
    key("desktop.layout.mode", Ty::Choice(&["dwindle", "master", "scrolling", "monocle"]), "The tiling style; dwindle is hyprland.lua's own").d("\"dwindle\""),
    key("desktop.lock.widgets", Ty::StrList, "Plugins allowed to draw on THIS machine's lock screen, by id (RFC-016 §5.4, the lock plugin contract); absent = none. Never synced"),
    key("desktop.place", Ty::Table, "ewe-shell's module placement: { slot, order } per module id (quoted), written by `ewe-shell modules place|reset`; absent = the module's default place"),
    key("desktop.layout.column_width", Ty::Number, "The scrolling layout's column width, 0.2-1").d("0.5"),
    key("desktop.keybinds", Ty::Records(&["combo", "exec"]), "Your own launch bindings, e.g. {combo = \"SUPER + T\", exec = \"kitty\"} → generated/keybinds.lua"),
    key("desktop.wallpapers.mode", Ty::Choice(&["fill", "fit", "center", "tile"]), "How a picture fills the screen").d("\"fill\""),
    key("desktop.wallpapers.mute", Ty::Bool, "Video wallpapers play without sound").d("true"),
    key("desktop.wallpapers.backend", Ty::Str, "The wallpaper program, when not the default"),
    key("desktop.wallpapers.default", Ty::Str, "Path of the picture for every output (a path that is not on this computer keeps the one it shows)"),
    key("desktop.wallpapers.outputs", Ty::Table, "Per-output pictures, keyed by this machine's connectors"),
    key("desktop.browser.layout", Ty::Choice(&["vertical", "horizontal"]), "Helium's tab layout (only while Helium is installed)").d("\"vertical\""),
    // ── apps ──
    key("apps.pinned", Ty::StrList, "The dock's pinned launchers (desktop ids), in order"),
    key("apps.startup", Ty::Records(&["name", "exec", "icon", "enabled"]), "Login autostart entries"),
    key("apps.places", Ty::List, "The Places panel's folder shortcuts (paths, or {path, …} records)"),
    key("apps.installed", Ty::Table, "Komble's manifest of THIS machine: packages [{package, version, source = repo | aur | first-party | appimage}], appimages"),
    key("apps.*", Ty::Table, "An app's own settings, under its app id (libewe GUIDE §9): stored, nothing regenerated"),
    // ── plugins ──
    key("plugins.enabled", Ty::StrList, "The plugin ids the shell starts on this machine"),
    key("plugins.sources", Ty::Table, "Plugin id → where it came from: a git URL (credentials stripped), \"bundled\" or \"local\""),
    key("plugins.removed", Ty::StrList, "Bundled plugins removed here, so an update does not bring them back"),
    key("plugins.widgets", Ty::Table, "Desktop widget placement on this machine's screens, by plugin id: {x, y, output, layer, visible, pin_level, locked}"),
    key("plugins.settings", Ty::Table, "Each plugin's settings, by plugin id (quoted: ids carry a dot)"),
    // ── this machine ──
    key("system.gaming", Ty::Bool, "This machine carries the gaming profile (Steam + multilib)"),
    key("system.development", Ty::Bool, "This machine carries the development profile"),
    // ── sync ──
    key("sync.provider", Ty::Choice(&["nextcloud", "google"]), "Where the file syncs; unset = nextcloud once signed in to the ewe account, else google"),
    key("sync.server", Ty::Str, "The Nextcloud server"),
    key("sync.user", Ty::Str, "The account's login"),
    key("sync.folder", Ty::Str, "The account folder that holds ewe.conf").d("\"ewe\""),
    key("sync.enabled", Ty::Bool, "Auto-sync: every write schedules a sync").d("false"),
    key("sync.browser", Ty::Bool, "This computer syncs its browser").d("true"),
    key("sync.folders", Ty::Records(&["remote", "local", "mode", "trigger", "interval", "exclude", "hidden"]), "ewe Sync's folder pairs, shared by every machine; mode two-way | upload | download"),
    // ── network ──
    key("network.ssh.hosts", Ty::Records(&["host", "options"]), "~/.ssh/config host definitions: host (one plain word), options [[keyword, value]…]; options that run something never travel"),
    key("network.vpn", Ty::Records(&["name", "type", "service", "data"]), "NetworkManager VPN profile definitions (no secrets, no *-flags)"),
    // ── services and apps with a table of their own ──
    key("companion", Ty::Table, "The desktop companion's settings (ewe-companiond reads them)"),
    key("safe.place", Ty::Enum(&["local", "nextcloud", "webdav", "folder", "sftp", "dropbox", "gdrive"]), "Where the safe lives"),
    key("safe.location", Ty::Str, "The safe file's path in that place").d("\"ewe/safe/passwords.kdbx\""),
    key("safe.webdav_url", Ty::Str, "For place = webdav"),
    key("safe.webdav_user", Ty::Str, "For place = webdav"),
    key("safe.lock_after_minutes", Ty::Int, "Lock after this many idle minutes (0 = never)").d("0"),
    key("safe.lock_on_screen_lock", Ty::Bool, "Lock with the screen").d("false"),
    key("safe.lock_on_sleep", Ty::Bool, "Lock when the computer sleeps").d("false"),
    key("safe.clipboard_clear_seconds", Ty::Int, "Clear a copied password after this many seconds").d("30"),
    key("safe.generator_length", Ty::Int, "Generated password length").d("20"),
    key("safe.generator_words", Ty::Int, "Generated passphrase words").d("5"),
    key("safe.unlock_at_login", Ty::Bool, "Unlock the safe at login").d("true"),
    key("safe.confirm_cards", Ty::Bool, "Ask for the password before filling a card").d("true"),
    key("safe.ssh_agent", Ty::Bool, "ewe Safe answers ssh and git (the SSH gate)").d("false"),
    key("safe.ssh_confirm", Ty::Enum(&["once", "first-use", "every-time", "never"]), "When the agent asks before a key is used").d("\"once\""),
    key("safe.git_sign", Ty::Str, "Fingerprint of the SSH key that signs Git commits; empty for none").d("\"\""),
    key("passwords.provider", Ty::Choice(&["auto", "ewe", "1password", "bitwarden", "pass"]), "The fill picker's fallback provider").d("\"auto\""),
    key("passwords.press_enter", Ty::Bool, "Press Enter after filling").d("false"),
    key("passwords.type_delay_ms", Ty::Int, "Pause between typed keys").d("8"),
    key("accounts.mail", Ty::Records(&["email", "name", "host", "port", "starttls", "user", "smtp_host", "smtp_port", "smtp_security", "smtp_user"]), "Mail accounts (IMAP in, SMTP out); passwords live in the keyring"),
    key("mail.remote_images", Ty::Choice(&["ask", "always"]), "Whether HTML mail may load pictures from the web").d("\"ask\""),
    key("mail.mark_read", Ty::Choice(&["open", "manual"]), "When a message is marked read").d("\"open\""),
    key("mail.signatures", Ty::Table, "Signature text per sender address"),
    key("remote.sharing", Ty::Bool, "Share this computer; true or false (also 1/0, yes/no, on/off)"),
    key("remote.port", Ty::IntRange(1024, 65535), "The sharing port").d("3933"),
    key("mobile", Ty::Table, "ewe Mobile's settings (older than apps.<id>)"),
];

/// The notes written above each section of the file (and the descriptions
/// of the tables in the JSON Schema).
pub const SECTION_NOTES: &[(&str, &str)] = &[
    ("desktop", "everything the Settings surfaces manage"),
    (
        "desktop.theme",
        "scheme + accent + look presets (corner/density/stroke) + bar_opacity; every token is derived by ewe-theme",
    ),
    (
        "desktop.bar",
        "the top bar: icon_size = small | normal | large (the bar is its icons plus padding: 36 / 40 / 48px); show = per-indicator visibility; collapse = fold the tray, plugin buttons and the tiling switch behind a chevron; layout = split | merged (one full-width bar at the bottom holding the dock)",
    ),
    (
        "desktop.accessibility",
        "reduce_motion, reduce_transparency, increase_contrast (bools); text_scale = 100 | 115 | 130",
    ),
    ("desktop.dock", "the bottom dock (autohide = intelligent hide)"),
    ("desktop.animations", "speed multiplies every duration; detail = per-leaf tuning"),
    ("desktop.displays", "per-monitor-set profiles (ewe Settings → Displays owns this)"),
    (
        "desktop.workspaces",
        "with two or more displays: mode = separate (each display has its own workspaces 1, 2, 3 …) | shared (one set across every display; switching one switches all)",
    ),
    ("desktop.window_rules", "per-app workspace/float rules"),
    ("desktop.input", "keyboard layouts + mouse/touchpad; devices = per-device overrides"),
    ("desktop.layout", "gaps/border/corner radius — user.lua is generated from these + theme"),
    ("desktop.keybinds", "your own launch bindings: {combo, exec} records"),
    (
        "desktop.cursor",
        "the pointer: size = 24 | 36 | 48 | 60 | 72 | 96 (px); color = auto (white on dark, black on light) | white | black",
    ),
    (
        "desktop.language",
        "spelling: spellcheck = the dictionaries apps check with (hunspell names, e.g. [\"en_US\", \"ka_GE\"]; unset = the system language's dictionary + en_US; a name with no dictionary on this machine is skipped there); check_spelling = check as you type (bool, default true). The display language and the regional formats are the machine's locale (localectl), never here",
    ),
    (
        "desktop.game",
        "Game mode (ewe-game): level = ultra | balanced; auto = on while a game runs; close_apps = Ultra closes ewe's background apps until it ends",
    ),
    (
        "passwords",
        "the fill picker (Super+P): provider = auto | ewe | 1password | bitwarden | pass; press_enter; type_delay_ms",
    ),
    ("desktop.wallpapers", "per-output wallpaper map (image/GIF/video)"),
    ("desktop.power", "lid/idle/screensaver behaviour"),
    ("apps", "pins, startup entries, places, and Komble's installed manifest"),
    ("apps.installed", "what Komble manages here — a fresh machine reinstalls from this"),
    ("system", "what this MACHINE is — read by the installer/OS tooling only"),
    (
        "sync",
        "where the file syncs: provider (nextcloud | google), server, user, folder; enabled; browser (this computer syncs its browser, default true); folders = the folder pairs ewe Sync keeps in step, shared by every machine; credentials never live here",
    ),
    ("network", "connection DEFINITIONS only — keys and passwords never sync"),
    ("network.ssh", "~/.ssh/config host aliases (the ewe-managed block)"),
    ("network.vpn", "NM VPN profile definitions; secrets re-prompt after restore"),
    ("plugins", "third-party shell plugins (ewe-plugin): which ids are on, and where each came from"),
    ("plugins.sources", "id → git URL, so a fresh machine can `ewe-plugin add` what this one has"),
    (
        "companion",
        "the desktop companion's brain (ewe-companiond, RFC-007): proactive, quiet hours, providers; API keys live in the keyring, never here",
    ),
    (
        "safe",
        "ewe Safe, the password manager (ewe-safed, RFC-008): place = local | nextcloud | webdav | folder | sftp | dropbox | gdrive; location; webdav_url, webdav_user; lock_after_minutes, lock_on_screen_lock, lock_on_sleep; clipboard_clear_seconds; generator_length, generator_words; ssh_agent (ewe Safe answers ssh and git), ssh_confirm = once | first-use | every-time | never; unlock_at_login (unlock the safe at login), confirm_cards (ask for the password before filling a card) — both bools, default true. The safe itself and every password live elsewhere, never here",
    ),
    ("accounts", "accounts other apps own; the passwords are in the keyring, never here"),
    (
        "accounts.mail",
        "mail accounts (ewe Sync adds them, ewe Mail and the mail plugin read them): email, name, host, port, starttls, user (incoming IMAP); smtp_host, smtp_port, smtp_security = tls | starttls, smtp_user (outgoing). A single [accounts.mail] table from older versions still reads as one account. Passwords live in the keyring",
    ),
    (
        "mail",
        "ewe Mail's settings: remote_images = ask | always; mark_read = open | manual; signatures = per-address text. Nothing secret",
    ),
    (
        "remote",
        "Remote (RFC-009, ewe-remote): THIS computer only — sharing (bool: Share this computer), port (int, default 3933). Keys, the code and who may log in live in ~/.local/share/ewe/remote, never here",
    ),
];

/// The note above a section (`desktop.theme`), if it has one.
pub fn section_note(path: &str) -> Option<&'static str> {
    SECTION_NOTES.iter().find(|(p, _)| *p == path).map(|(_, n)| *n)
}

/// The paths that are this machine's own: never taken from the account,
/// never a reason to upload. `[[sync.folders]]` is NOT here — the folders
/// you sync follow you to every machine.
pub const LOCAL_ONLY: &[&[&str]] = &[
    &["sync", "enabled"],
    &["sync", "provider"],
    &["sync", "server"],
    &["sync", "user"],
    &["sync", "folder"],
    &["sync", "browser"],
    &["system"],
    &["apps", "installed"],
    &["desktop", "displays", "lastKey"],
    &["desktop", "input", "devices"],
    &["desktop", "wallpapers", "outputs"],
    &["plugins", "enabled"],
    &["plugins", "sources"],
    &["plugins", "removed"],
    &["plugins", "widgets"],
    &["desktop", "lock", "widgets"],
    &["remote"],
];

/// `true` for a [`LOCAL_ONLY`] path.
pub fn is_local_only<S: AsRef<str>>(path: &[S]) -> bool {
    LOCAL_ONLY.iter().any(|p| p.len() == path.len() && p.iter().zip(path).all(|(a, b)| *a == b.as_ref()))
}

/// How the items of a list are told apart in the item-by-item merge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListKey {
    /// These fields of a table item, stripped (and lower-cased with `fold`);
    /// the first field must be present.
    By(&'static [&'static str], bool),
    /// ewe Sync's pair key: `remote` (slashes stripped) + `mode` (default two-way).
    Folder,
    /// The item itself (strings, numbers, booleans).
    Scalar,
    /// A table's `path`, or the item itself.
    Place,
}

/// The lists merged item by item (0.56); every other list is one value.
pub const LIST_KEYS: &[(&[&str], ListKey)] = &[
    (&["sync", "folders"], ListKey::Folder),
    (&["accounts", "mail"], ListKey::By(&["email"], true)),
    (&["network", "ssh", "hosts"], ListKey::By(&["host"], false)),
    (&["network", "vpn"], ListKey::By(&["name"], false)),
    (&["desktop", "keybinds"], ListKey::By(&["combo"], false)),
    (&["desktop", "window_rules"], ListKey::By(&["class"], false)),
    (&["desktop", "theme", "schemes"], ListKey::By(&["slug"], false)),
    (&["apps", "startup"], ListKey::By(&["name", "exec"], false)),
    (&["apps", "pinned"], ListKey::Scalar),
    (&["apps", "places"], ListKey::Place),
    (&["desktop", "language", "spellcheck"], ListKey::Scalar),
    (&["desktop", "ime", "engines"], ListKey::Scalar),
];

/// The item key of a [`LIST_KEYS`] path.
pub fn list_key<S: AsRef<str>>(path: &[S]) -> Option<ListKey> {
    LIST_KEYS
        .iter()
        .find(|(p, _)| p.len() == path.len() && p.iter().zip(path).all(|(a, b)| *a == b.as_ref()))
        .map(|(_, k)| *k)
}

/// `desktop.<table>` → the domain a write to it applies (`None`: a full apply).
pub const DESKTOP_DOMAINS: &[(&str, &str)] = &[
    ("theme", "theme"),
    ("dock", "theme"),
    ("bar", "theme"),
    ("tiling", "theme"),
    ("power", "theme"),
    ("accessibility", "theme"),
    ("animations", "animations"),
    ("displays", "displays"),
    ("window_rules", "window_rules"),
    ("wallpapers", "wallpapers"),
    ("input", "input"),
    ("layout", "layout"),
    ("keybinds", "keybinds"),
    ("workspaces", "workspaces"),
    // typing in other languages: bin/ewe-ime applies it
    ("ime", "ime"),
    // cursor: the theme hook runs colorscheme.sh, its one writer;
    // game: user-theme.json carries it to the shell
    ("cursor", "theme"),
    ("game", "theme"),
    // spelling: read by the apps themselves — nothing to generate
    ("language", "language"),
    // RFC-016: ewe-shell's module placement (the shell watches the file) —
    // store only; without it a `modules place` rebuilt the theme and
    // reloaded Hyprland (an unknown desktop table applies everything)
    ("place", "place"),
];

/// Top-level tables with a domain of their own. Each is stored and applies
/// nothing but its own (none of these has a generator): a service or an app
/// reads the file itself. An app's own settings go under `apps.<app id>.*`
/// (the `apps` domain), never a table here.
pub const TOP_DOMAINS: &[&str] = &[
    "apps",
    "network",
    "plugins",
    "companion",
    "safe",
    "accounts",
    "mail",
    // store-only (0.56): ewe's own services
    "sync",
    "remote",
    "passwords",
    "system",
    "mobile",
];

/// The domain a write to `parts` applies (`--only`); `None` = everything.
pub fn domain<S: AsRef<str>>(parts: &[S]) -> Option<&'static str> {
    let first = parts.first()?.as_ref();
    if first == "desktop" {
        let second = parts.get(1)?.as_ref();
        return DESKTOP_DOMAINS.iter().find(|(t, _)| *t == second).map(|(_, d)| *d);
    }
    TOP_DOMAINS.iter().find(|t| **t == first).copied()
}

/// The keys mirrored into user-theme.json: (ewe.conf key, JSON key, default).
pub fn theme_map() -> &'static [(&'static str, &'static str, Value)] {
    static MAP: std::sync::OnceLock<Vec<(&'static str, &'static str, Value)>> = std::sync::OnceLock::new();
    MAP.get_or_init(|| {
        KEYS.iter()
            .filter_map(|k| Some((k.path, k.ui?, json::loads(k.default.unwrap_or("null")).unwrap_or(Value::Null))))
            .collect()
    })
}

/// The default `ewe-conf get` answers for a key never written.
pub fn get_default(path: &str) -> Option<Value> {
    let k = KEYS.iter().find(|k| k.path == path && k.get_default)?;
    json::loads(k.default?)
}

/// The values `set` accepts for a key with a fixed vocabulary (strings or
/// integers); `None` for any other key.
pub fn enum_values(path: &str) -> Option<EnumValues> {
    KEYS.iter().find(|k| k.path == path).and_then(|k| match k.ty {
        Ty::Enum(v) => Some(EnumValues::Str(v)),
        Ty::IntEnum(v) => Some(EnumValues::Int(v)),
        _ => None,
    })
}

/// The vocabulary of a key `set` holds to.
#[derive(Debug, Clone, Copy)]
pub enum EnumValues {
    /// Strings (compared lower-case, stripped).
    Str(&'static [&'static str]),
    /// Integers.
    Int(&'static [i64]),
}

/// `[desktop.layout]`'s four numbers, as `import` seeds them on a fresh machine.
pub const LAYOUT_DEFAULTS: &[(&str, i64)] = &[("gaps_in", 6), ("gaps_out", 14), ("border_size", 1), ("rounding", 12)];

/// `[desktop.input]`'s defaults (what input.lua says for a key never written).
pub fn input_defaults() -> &'static Map {
    static MAP: std::sync::OnceLock<Map> = std::sync::OnceLock::new();
    MAP.get_or_init(|| {
        KEYS.iter()
            .filter_map(|k| {
                let name = k.path.strip_prefix("desktop.input.")?;
                Some((name.to_string(), json::loads(k.default?)?))
            })
            .collect()
    })
}

// ── the JSON Schema ─────────────────────────────────────────────────────────

fn ty_schema(k: &Key) -> Map {
    let mut s = Map::new();
    let strs = |v: &[&str]| Value::List(v.iter().map(|x| Value::str(*x)).collect());
    match k.ty {
        Ty::Bool => {
            s.insert("type".into(), "boolean".into());
        }
        Ty::Int => {
            s.insert("type".into(), "integer".into());
        }
        Ty::IntRange(a, b) => {
            s.insert("type".into(), "integer".into());
            s.insert("minimum".into(), a.into());
            s.insert("maximum".into(), b.into());
        }
        Ty::IntEnum(v) => {
            s.insert("type".into(), "integer".into());
            s.insert("enum".into(), Value::List(v.iter().map(|x| Value::Int(*x)).collect()));
        }
        Ty::Number => {
            s.insert("type".into(), "number".into());
        }
        Ty::Str => {
            s.insert("type".into(), "string".into());
        }
        Ty::Hex => {
            s.insert("type".into(), "string".into());
            s.insert("pattern".into(), "^#[0-9a-f]{6}$".into());
        }
        Ty::Enum(v) => {
            s.insert("type".into(), "string".into());
            s.insert("enum".into(), strs(v));
        }
        Ty::Choice(v) => {
            s.insert("type".into(), "string".into());
            s.insert("examples".into(), strs(v));
        }
        Ty::StrList => {
            s.insert("type".into(), "array".into());
            s.insert("items".into(), Value::Table(obj![("type", "string")]));
        }
        Ty::List => {
            s.insert("type".into(), "array".into());
        }
        Ty::Table => {
            s.insert("type".into(), "object".into());
        }
        Ty::Records(fields) => {
            s.insert("type".into(), "array".into());
            let mut item = obj![("type", "object")];
            if !fields.is_empty() {
                item.insert(
                    "properties".into(),
                    Value::Table(fields.iter().map(|f| (f.to_string(), Value::Table(Map::new()))).collect()),
                );
            }
            s.insert("items".into(), Value::Table(item));
        }
        Ty::Any => {}
    }
    s
}

fn annotate(node: &mut Map, path: &[&str]) {
    let dotted = path.join(".");
    if let Some(n) = section_note(&dotted)
        && !node.contains_key("description")
    {
        node.insert("description".into(), n.into());
    }
    if is_local_only(path) {
        node.insert("x-ewe-local".into(), true.into());
    }
    if let Some(lk) = list_key(path) {
        let v: Value = match lk {
            ListKey::By(fields, fold) => {
                let mut m = obj![("fields", Value::List(fields.iter().map(|f| Value::str(*f)).collect()))];
                if fold {
                    m.insert("fold_case".into(), true.into());
                }
                Value::Table(m)
            }
            ListKey::Folder => Value::Table(obj![("fields", Value::List(vec!["remote".into(), "mode".into()]))]),
            ListKey::Scalar => "item".into(),
            ListKey::Place => Value::Table(obj![("fields", Value::List(vec!["path".into()])), ("or", "item")]),
        };
        node.insert("x-ewe-list-key".into(), v);
    }
    // a domain is a top-level table's, or a `desktop.<table>`'s
    let routed = (path.len() == 1 && path[0] != "desktop") || (path.len() == 2 && path[0] == "desktop");
    let dom = if routed { domain(path) } else { None };
    if let Some(d) = dom {
        node.insert("x-ewe-domain".into(), d.into());
    }
}

fn object_node() -> Map {
    obj![("type", "object")]
}

/// The node for `path` under `root`, created as objects on the way down
/// (`*` → `additionalProperties`).
fn node_at<'a>(root: &'a mut Map, path: &[&str]) -> &'a mut Map {
    let mut node = root;
    for (i, part) in path.iter().enumerate() {
        let here = &path[..=i];
        let slot = if *part == "*" {
            node.entry("additionalProperties".to_string()).or_insert_with(|| Value::Table(object_node()))
        } else {
            let props = node.entry("properties".to_string()).or_insert_with(|| Value::Table(Map::new()));
            let props = props.as_table_mut().expect("properties is a table");
            let fresh = !props.contains_key(*part);
            let v = props.entry(part.to_string()).or_insert_with(|| Value::Table(object_node()));
            if fresh {
                annotate(v.as_table_mut().expect("a node is a table"), here);
            }
            v
        };
        node = slot.as_table_mut().expect("a node is a table");
    }
    node
}

/// `ewe-conf schema`: the whole file as a JSON Schema (draft 2020-12), with
/// ewe's own annotations: `x-ewe-domain` (what a write regenerates),
/// `x-ewe-local` (this machine's own, never synced), `x-ewe-list-key` (how a
/// list merges item by item), `x-ewe-user-theme` (the user-theme.json key),
/// `x-ewe-get-default` (`get` answers the default while unset).
pub fn json_schema() -> Value {
    let mut root = obj![
        ("$schema", "https://json-schema.org/draft/2020-12/schema"),
        ("$id", "https://github.com/prj786/ewe/blob/main/docs/EWE-CONF.md"),
        ("title", "ewe.conf"),
        (
            "description",
            "The machine as one file (~/.config/ewe/ewe.conf, TOML). Data, never code; written only by ewe-conf; never a secret."
        ),
        ("type", "object"),
    ];
    for k in KEYS {
        let path: Vec<&str> = k.path.split('.').collect();
        let node = node_at(&mut root, &path);
        let leaf_is_object = matches!(k.ty, Ty::Table);
        for (key, v) in ty_schema(k) {
            if key == "type" && leaf_is_object && node.contains_key("properties") {
                continue;
            }
            node.insert(key, v);
        }
        node.insert("description".into(), k.desc.into());
        if let Some(d) = k.default.and_then(json::loads) {
            node.insert("default".into(), d);
        }
        if let Some(ui) = k.ui {
            node.insert("x-ewe-user-theme".into(), ui.into());
        }
        if k.get_default {
            node.insert("x-ewe-get-default".into(), true.into());
        }
    }
    Value::Table(root)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tables_hold_what_the_tool_enforces() {
        // exactly the keys `set` holds to a vocabulary (0.56's ENUMS)
        let mut enums: Vec<&str> = KEYS.iter().filter(|k| enum_values(k.path).is_some()).map(|k| k.path).collect();
        enums.sort();
        let mut want = vec![
            "desktop.theme.corner",
            "desktop.theme.density",
            "desktop.theme.stroke",
            "desktop.bar.icon_size",
            "desktop.bar.layout",
            "desktop.dock.icon_size",
            "desktop.accessibility.text_scale",
            "desktop.workspaces.mode",
            "desktop.cursor.size",
            "desktop.cursor.color",
            "desktop.game.level",
            "safe.place",
            "safe.ssh_confirm",
        ];
        want.sort();
        assert_eq!(enums, want);
        // RFC-016: ewe-shell's placement is store-only
        assert_eq!(domain(&["desktop", "place", "ewe.bar.keyboard"]), Some("place"));
        // THEME_MAP: 37 keys, in order, with their defaults
        let tm = theme_map();
        assert_eq!(tm.len(), 37);
        assert_eq!((tm[0].0, tm[0].1), ("desktop.theme.color_scheme", "colorScheme"));
        assert_eq!((tm[36].0, tm[36].1), ("desktop.game.close_apps", "gameCloseApps"));
        assert!(matches!(tm.iter().find(|t| t.1 == "accent").unwrap().2, Value::Str(ref s) if s == "#eeb407"));
        assert_eq!(get_default("desktop.language.check_spelling"), Some(Value::Bool(true)));
        assert_eq!(get_default("desktop.layout.gaps_in"), None);
        // the layout defaults agree with the keys
        for (k, v) in LAYOUT_DEFAULTS {
            let key = KEYS.iter().find(|x| x.path == format!("desktop.layout.{k}")).unwrap();
            assert_eq!(key.default, Some(v.to_string().as_str()));
        }
        assert_eq!(input_defaults().len(), 19);
    }

    #[test]
    fn domains_route_like_the_python_tool() {
        let d = |k: &str| domain(&k.split('.').collect::<Vec<_>>());
        assert_eq!(d("desktop.theme.accent"), Some("theme"));
        assert_eq!(d("desktop.cursor.size"), Some("theme"));
        assert_eq!(d("desktop.sound.event_sounds"), None);
        assert_eq!(d("desktop"), None);
        assert_eq!(d("apps.komble.x"), Some("apps"));
        assert_eq!(d("mobile.launcher_apps"), Some("mobile"));
        assert_eq!(d("schema"), None);
        assert_eq!(d("brook.x"), None);
    }

    #[test]
    fn the_json_schema_is_complete() {
        let s = json_schema();
        let props = |v: &Value, k: &str| v.as_table().unwrap()["properties"].as_table().unwrap()[k].clone();
        let theme = props(&props(&s, "desktop"), "theme");
        let corner = props(&theme, "corner");
        assert_eq!(corner.as_table().unwrap()["enum"].as_list().unwrap().len(), 5);
        assert_eq!(theme.as_table().unwrap()["x-ewe-domain"], Value::str("theme"));
        let sync = props(&s, "sync");
        assert_eq!(props(&sync, "enabled").as_table().unwrap()["x-ewe-local"], Value::Bool(true));
        assert!(props(&sync, "folders").as_table().unwrap().contains_key("x-ewe-list-key"));
        let apps = props(&s, "apps");
        assert!(apps.as_table().unwrap().contains_key("additionalProperties"));
        assert_eq!(props(&s, "remote").as_table().unwrap()["x-ewe-local"], Value::Bool(true));
    }
}
