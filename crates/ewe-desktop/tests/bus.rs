//! The portal and notification round trips against a fake server on a
//! PRIVATE bus. Never the person's own session (no picker opens, no
//! notification shows):
//!
//! ```sh
//! EWE_DESKTOP_PRIVATE_BUS=1 dbus-run-session -- cargo test -p ewe-desktop --test bus -- --ignored
//! ```
#![cfg(feature = "dbus")]

use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use ewe_desktop::notify::{self, Closed, Event, Notification};
use ewe_desktop::portal::{self, FileFilter, OpenRequest, OpenUriOptions, SaveRequest};
use futures_lite::StreamExt;
use futures_lite::future::block_on;

#[test]
#[ignore = "needs a private bus: EWE_DESKTOP_PRIVATE_BUS=1 dbus-run-session -- cargo test --test bus -- --ignored"]
fn portal_and_notifications_round_trip() {
    if std::env::var_os("EWE_DESKTOP_PRIVATE_BUS").is_none() {
        eprintln!("skipped: not on a private bus");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("calls.jsonl");
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fake_bus.py");
    let mut server = Command::new("python3")
        .arg("-I")
        .arg(&script)
        .env("FAKE_BUS_LOG", &log)
        .stdout(Stdio::piped())
        .spawn()
        .expect("python3");
    let mut ready = String::new();
    BufReader::new(server.stdout.take().unwrap()).read_line(&mut ready).unwrap();
    assert_eq!(ready.trim(), "ready");

    ewe_desktop::init(ewe_desktop::Identity { id: "ewe-desktop-test", name: "ewe Desktop Test", version: "0" });

    // file chooser
    let picked = block_on(portal::open_file(
        OpenRequest::new("Pick").multiple(true).filter(FileFilter::new("Pictures").mime("image/*")).folder("/tmp"),
    ))
    .unwrap()
    .unwrap();
    assert_eq!(picked.paths, vec![PathBuf::from("/tmp/picked one.txt"), PathBuf::from("/tmp/two.png")]);
    assert_eq!(picked.filter.as_deref(), Some("Pictures"));
    assert_eq!(block_on(portal::open_file(OpenRequest::new("cancel"))).unwrap(), None);
    let saved = block_on(portal::save_file(SaveRequest::new("Save").name("out.txt"))).unwrap().unwrap();
    assert_eq!(saved.paths, vec![PathBuf::from("/tmp/out.txt")]);
    assert!(
        block_on(portal::open_uri("https://example.org", OpenUriOptions { ask: true, ..Default::default() })).unwrap()
    );
    block_on(portal::show_items(&[PathBuf::from("/tmp/a b.txt")])).unwrap();

    // notifications: listen first, then send
    let (tx, rx) = mpsc::channel();
    let mut events = block_on(notify::events()).unwrap();
    std::thread::spawn(move || {
        block_on(async {
            while let Some(e) = events.next().await {
                if tx.send(e).is_err() {
                    break;
                }
            }
        })
    });
    let id = block_on(Notification::new("Export finished").body("photos.zip").action("show", "Show in folder").send())
        .unwrap();
    assert_eq!(id, 7);
    let wait = || rx.recv_timeout(Duration::from_secs(5)).expect("an event");
    assert_eq!(wait(), Event::ActivationToken { id: 7, token: "tok".into() });
    assert_eq!(wait(), Event::Action { id: 7, key: "show".into() });
    block_on(notify::close(7)).unwrap();
    assert_eq!(wait(), Event::Closed { id: 7, reason: Closed::Closed }, "id 99 is someone else's");
    assert_eq!(block_on(notify::capabilities()).unwrap(), vec!["actions", "body"]);

    let _ = server.kill();
    let _ = server.wait();

    let calls: Vec<serde_json::Value> =
        std::fs::read_to_string(&log).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    let open = &calls[0];
    assert_eq!(open["call"], "OpenFile");
    assert_eq!(open["options"]["multiple"], "1");
    assert!(open["options"]["handle_token"].as_str().unwrap().starts_with("ewe"));
    assert!(open["options"]["filters"].as_str().unwrap().contains("image/*"));
    let notify = calls.iter().find(|c| c["call"] == "Notify").unwrap();
    assert_eq!(notify["app"], "ewe Desktop Test");
    assert_eq!(notify["hints"]["desktop-entry"], "ewe-desktop-test");
    assert_eq!(notify["actions"], serde_json::json!(["show", "Show in folder"]));
    let show = calls.iter().find(|c| c["call"] == "ShowItems").unwrap();
    assert_eq!(show["uris"], serde_json::json!(["file:///tmp/a%20b.txt"]));
}
