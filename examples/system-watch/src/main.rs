//! system-watch — every ewe-system model as JSON lines, as it changes.
//!
//! ```sh
//! cargo run -p example-system-watch --                 # every model, live
//! cargo run -p example-system-watch -- network power   # only these
//! cargo run -p example-system-watch -- --list          # the names
//! cargo run -p example-system-watch -- --fake          # the scripted models, once each
//! cargo run -p example-system-watch -- --for 60        # stop after 60 s (measuring idle wakeups)
//! ```
//!
//! One line per model change: `{"model":"network","ms":1234,"value":{…}}`
//! (`ms` since start). Read-only: it only watches; it never acts, and it never
//! claims a name (no notification server, tray watcher or agent — those are
//! the shell's). Runs until Ctrl+C, or `--for N` seconds.

use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use ewe_system::Watch;
use serde::Serialize;

type Out = Arc<Mutex<(std::io::Stdout, Instant)>>;

fn print<M: Serialize>(out: &Out, model: &str, value: &M) {
    let mut o = out.lock().unwrap_or_else(|e| e.into_inner());
    let ms = o.1.elapsed().as_millis();
    let line = serde_json::json!({ "model": model, "ms": ms, "value": value });
    let _ = writeln!(o.0, "{line}");
    let _ = o.0.flush();
}

/// Starts one watcher, printing what it sends.
type Start = Box<dyn Fn(Out) -> Watch>;

/// Every model this tool knows, with the function that watches it live.
fn watchers() -> Vec<(&'static str, Start)> {
    macro_rules! w {
        ($name:literal, $watch:path) => {
            ($name, Box::new(|o: Out| $watch(move |m| print(&o, $name, &m))) as Start)
        };
    }
    vec![
        w!("power", ewe_system::power::watch),
        w!("sound", ewe_system::sound::watch),
        w!("privacy", ewe_system::privacy::watch),
        w!("hyprland", ewe_system::hyprland::watch),
        w!("hyprland-events", ewe_system::hyprland::events),
        w!("sharing", ewe_system::sharing::watch),
        w!("ssh", ewe_system::ssh::watch),
        w!("network", ewe_system::network::watch),
        w!("session", ewe_system::session::watch),
        w!("session-events", ewe_system::session::events),
        w!("bluetooth", ewe_system::bluetooth::watch),
        w!("game", ewe_system::game::watch),
        w!("sync", ewe_system::sync::watch),
        w!("updates", ewe_system::updates::watch),
        w!("ime", ewe_system::ime::watch),
        // read-only views of the live shell's servers (never the servers themselves)
        w!("mpris", ewe_system::mpris::watch),
        w!("tray", ewe_system::tray::watch),
        w!("notifications", ewe_system::notifications::observe),
    ]
}

/// The scripted models (`ewe_system::fake`), once each.
fn fakes(out: &Out) {
    use ewe_system::fake;
    print(out, "power", &fake::battery(64.0, ewe_system::power::ChargeState::Discharging));
    print(out, "network", &fake::wifi("Home", 72));
    print(out, "session", &fake::laptop_session(false));
    print(
        out,
        "bluetooth",
        &fake::bluetooth_on(&[("WH-1000XM5", ewe_system::bluetooth::DeviceKind::Headphones, Some(73))]),
    );
    print(out, "game", &fake::game(ewe_system::game::Level::Ultra));
    print(out, "sync", &fake::sync(ewe_system::sync::SyncState::Syncing, 0));
    print(out, "updates", &fake::updates(11, 8));
    print(out, "hyprland", &fake::hyprland());
    print(out, "sound", &fake::headphones());
    print(out, "privacy", &fake::mic_in_use("Zoom"));
    print(out, "sharing", &fake::sharing(&["laptop"]));
    print(out, "ssh", &fake::ssh_session("build.example.org"));
    print(out, "mpris", &fake::playing("Spotify", "Weightless", "Marconi Union"));
    print(
        out,
        "tray",
        &fake::tray(&[("nm-applet", "Network", "network-wireless"), ("Fcitx", "Input method", "fcitx")]),
    );
    print(
        out,
        "notifications",
        &fake::notifications(vec![
            fake::notification(1, "Firefox", "Download finished", "photos.zip"),
            fake::phone_message(2, "Pixel 8", "Signal", "Ana", "See you at 8"),
        ]),
    );
    print(out, "polkit", &fake::polkit_prompt("Komble", "/usr/bin/pacman -Syu"));
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out: Out = Arc::new(Mutex::new((std::io::stdout(), Instant::now())));
    let all = watchers();
    if args.iter().any(|a| a == "--list") {
        for (name, _) in &all {
            println!("{name}");
        }
        return;
    }
    if args.iter().any(|a| a == "--fake") {
        fakes(&out);
        return;
    }
    let secs: Option<u64> = args.iter().position(|a| a == "--for").and_then(|i| args.get(i + 1)?.parse().ok());
    let names: Vec<&String> = args.iter().filter(|a| !a.starts_with('-') && a.parse::<u64>().is_err()).collect();
    for n in &names {
        if !all.iter().any(|(name, _)| name == n) {
            eprintln!("system-watch: no model called {n:?} (--list shows them)");
            std::process::exit(2);
        }
    }
    let watches: Vec<Watch> = all
        .iter()
        .filter(|(name, _)| names.is_empty() || names.iter().any(|n| n == name))
        .map(|(_, start)| start(out.clone()))
        .collect();
    // The main thread only waits: no wakeups of its own.
    match secs {
        Some(s) => std::thread::sleep(std::time::Duration::from_secs(s)),
        None => loop {
            std::thread::park();
        },
    }
    drop(watches);
}
