//! `ewe-desktop-probe`: what ewe-desktop sees on this machine, as one JSON
//! object (house rule 5: JSON, exit 0). Read only — it writes nothing, runs no
//! `ewe-conf set`, sends no notification, opens no portal.
//!
//! cargo run -p ewe-desktop --example ewe-desktop-probe

use std::path::Path;
use std::time::Instant;

use ewe_desktop::{conf, entry, icon, locale, mime, recent, xdg};
use serde_json::json;

fn id(e: Option<entry::DesktopEntry>) -> serde_json::Value {
    e.map(|e| json!({"id": e.id, "name": e.name()})).unwrap_or(serde_json::Value::Null)
}

fn main() {
    let started = Instant::now();
    let c = conf::Conf::load();
    let entries = entry::all();
    let visible = entries.iter().filter(|e| e.should_show()).count();
    let browser = mime::default_browser();
    let browser_icon = browser.as_ref().and_then(|b| b.icon()).and_then(|i| icon::lookup(&i, 48, 1));
    let langs: Vec<String> = locale::languages().iter().map(locale::Locale::bcp47).collect();
    let catalogue = ewe_desktop::i18n::Localizer::new(
        &ewe_desktop::i18n::Catalogue::new("ewe-desktop-probe").embed("en", "x = x\n").embed("ka", "x = ქ\n"),
        &locale::languages(),
    );
    let out = json!({
        "ok": true,
        "paths": {
            "config_home": xdg::config_home(),
            "data_home": xdg::data_home(),
            "state_home": xdg::state_home(),
            "cache_home": xdg::cache_home(),
            "runtime_dir": xdg::runtime_dir(),
            "data_dirs": xdg::data_dirs(),
            "current_desktop": xdg::current_desktops(),
            "downloads": xdg::user_dir(xdg::UserDir::Download),
        },
        "conf": {
            "path": conf::path(),
            "exists": conf::path().is_file(),
            "ewe_conf_tool": conf::find_tool(conf::TOOL),
            "desktop.theme.color_scheme": c.json("desktop.theme.color_scheme"),
            "desktop.theme.accent": c.json("desktop.theme.accent"),
            "desktop.bar.layout": c.json("desktop.bar.layout"),
            "desktop.language.spellcheck": c.json("desktop.language.spellcheck"),
            "plugins.settings.\"ewe.dock\".display": c.json("plugins.settings.\"ewe.dock\".display"),
            "desktop.window_rules (count)": c.get::<Vec<serde_json::Value>>("desktop.window_rules").map(|r| r.len()),
        },
        "language": {
            "messages": locale::messages().map(|l| l.bcp47()),
            "languages": langs,
            "probe_catalogue_chain": catalogue.chain(),
        },
        "apps": {
            "entries": entries.len(),
            "visible": visible,
            "default_browser": id(browser),
            "default_browser_icon": browser_icon,
            "default_file_manager": id(mime::default_file_manager()),
            "default_text": id(mime::default_app("text/plain")),
            "default_png": id(mime::default_app("image/png")),
            "default_pdf": id(mime::default_app("application/pdf")),
            "mailto": id(mime::default_for_scheme("mailto")),
        },
        "icons": {
            "theme": icon::theme_name(),
            "folder_48": icon::lookup("folder", 48, 1),
        },
        "mime": {
            "/etc/os-release": mime::guess(Path::new("/etc/os-release")),
            "/usr/share": mime::guess(Path::new("/usr/share")),
            "x.tar.gz": mime::db().type_for_name("x.tar.gz"),
            "GIMP.eep": mime::db().type_for_name("GIMP.eep"),
        },
        "recent_files": recent::list().len(),
        "ms": started.elapsed().as_millis(),
    });
    println!("{out}");
}
