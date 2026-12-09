//! # ewe-theme — the ONE writer of what ewe looks like
//!
//! There is no theme file to edit. What a look IS — every colour role, the
//! accent ramp, the type scale, spacing, radii, sizes, shadows, motion — is
//! DERIVED here from the Ewe design system (ewe's `design/system/`, version
//! 3). What a person can CHANGE lives in `ewe.conf` `[desktop.theme]`
//! (scheme, accent, look presets), `[desktop.bar]`, `[desktop.accessibility]`
//! and `[desktop.animations]`, with user schemes in
//! `[[desktop.theme.schemes]]`.
//!
//! One scheme + one accent in, the whole token set out, as the artefacts the
//! desktop reads: `~/.config/quickshell/theme-tokens.json` (the shell, ewe
//! Web's chrome) and `design/tokens.css` (the apps) — and, through
//! [`toolkits`], every toolkit ewe does not draw (GTK, Qt, KDE, kitty, Zed,
//! zathura, mpv, fcitx5, the cursor, Helium).
//!
//! This is the Rust port of ewe's Python `bin/ewe-theme` (RFC-016 §7), held
//! byte-identical to it: the same JSON, CSS and YAML for every input, down to
//! float formatting and key order ([`py`] carries the CPython semantics that
//! takes). libewe's `ewe-tokens` builds its built-in fallback with it
//! ([`builtin_tokens_json`]), so there is one derivation, not two.
//!
//! No UI toolkit in here: the shell, the apps, the greeter and CLIs link it.

#![warn(missing_docs)]

pub mod artefacts;
pub mod cli;
pub mod color;
pub mod engine;
pub mod paths;
pub mod py;
mod py_unicode;
pub mod schemes;
pub mod toml;
pub mod toolkits;

pub use engine::{Config, Tokens, design_tokens, read_conf, tokens};

/// `theme-tokens.json` for a built-in scheme at the defaults (`ewe-dark` or
/// `ewe-light`) — exactly what a fresh ewe writes. `None` for another slug.
pub fn builtin_tokens_json(slug: &str) -> Option<String> {
    if !engine::is_builtin_slug(slug) {
        return None;
    }
    let mut cfg = Config::defaults();
    cfg.scheme = slug.to_string();
    Some(artefacts::gen_json(&tokens(&cfg)))
}

/// `theme-tokens.json` for the surfaces that are always Ewe Dark — the lock
/// screen and the power menu ("always use Ewe Dark roles, whatever scheme is
/// active", the brand book) — in the person's own look: the accent the
/// active scheme wears, the corner, density and stroke presets, the text
/// size and the accessibility modes of `cfg`. Someone on Ewe Dark gets what
/// their own `theme-tokens.json` says.
pub fn ewe_dark_look_json(cfg: &Config) -> String {
    let mut dark = cfg.clone();
    dark.accent = cfg.scheme_accent(cfg.active_scheme());
    dark.scheme = "ewe-dark".to_string();
    artefacts::gen_json(&tokens(&dark))
}
