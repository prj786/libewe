//! One process per app, over the session bus.
//!
//! The first launch owns `org.ewe.<id>` (dashes become underscores) and serves
//! `org.ewe.App1.Activate(argv, cwd)` at `/org/ewe/App`. A later launch finds
//! the name taken, calls `Activate` with its own arguments and exits; the
//! running app receives them as [`super::App::activate`]. With no session bus
//! (a bare TTY, a test) every launch simply runs on its own.

use std::path::PathBuf;

use tokio::sync::mpsc;
use zbus::blocking::{Connection, connection};
use zbus::interface;

use super::Args;

pub(crate) enum Claim {
    /// We own the name; later launches arrive on this channel.
    Primary(mpsc::UnboundedReceiver<Args>),
    /// Another instance took our arguments: exit now.
    Forwarded,
    /// No session bus: run without single instance.
    NoBus,
}

pub(crate) const PATH: &str = "/org/ewe/App";

/// The bus name for an app id: `ewe-files` → `org.ewe.ewe_files`.
pub(crate) fn bus_name(id: &str) -> String {
    let clean: String =
        id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' }).collect();
    format!("org.ewe.{clean}")
}

struct Activator {
    tx: mpsc::UnboundedSender<Args>,
}

#[interface(name = "org.ewe.App1")]
impl Activator {
    /// Hand the running instance a launch's arguments and working directory.
    fn activate(&self, argv: Vec<String>, cwd: String) {
        let _ = self.tx.send(Args::parse(argv, PathBuf::from(cwd)));
    }
}

pub(crate) fn claim(id: &str, args: &Args) -> Claim {
    let name = bus_name(id);
    let (tx, rx) = mpsc::unbounded_channel();
    // zbus's default name flags are AllowReplacement | ReplaceExisting |
    // DoNotQueue: every new launch would silently take the name from the running
    // one (seen in the nest, 2026-12-05). One instance means neither flag.
    let served = connection::Builder::session()
        .map(|b| b.allow_name_replacements(false).replace_existing_names(false))
        .and_then(|b| b.name(name.as_str()))
        .and_then(|b| b.serve_at(PATH, Activator { tx }))
        .and_then(|b| b.build());
    match served {
        Ok(conn) => {
            // The connection must outlive main(); it serves on its own thread.
            std::mem::forget(conn);
            Claim::Primary(rx)
        }
        Err(zbus::Error::NameTaken) => forward(&name, args),
        Err(e) => {
            // Name already owned shows up as a NameTaken on `RequestName`; any
            // other failure means no usable bus. Try forwarding once anyway, so a
            // racing second launch still lands in the first.
            match Connection::session() {
                Ok(_) if matches!(e, zbus::Error::FDO(_)) => forward(&name, args),
                _ => Claim::NoBus,
            }
        }
    }
}

/// How long a second launch waits for the first to answer `Activate` before
/// it gives up and opens its own window (a wedged primary must not swallow
/// every later launch).
const FORWARD_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3);

fn forward(name: &str, args: &Args) -> Claim {
    let name = name.to_string();
    let argv = args.raw.clone();
    let cwd = args.cwd.to_string_lossy().into_owned();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let sent = Connection::session()
            .and_then(|c| c.call_method(Some(name.as_str()), PATH, Some("org.ewe.App1"), "Activate", &(argv, cwd)))
            .map(|_| ());
        let _ = tx.send(sent.is_ok());
    });
    match rx.recv_timeout(FORWARD_TIMEOUT) {
        Ok(true) => Claim::Forwarded,
        _ => Claim::NoBus,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bus_names_are_valid() {
        assert_eq!(bus_name("ewe-files"), "org.ewe.ewe_files");
        assert_eq!(bus_name("komble"), "org.ewe.komble");
        assert_eq!(bus_name("a.b c"), "org.ewe.a_b_c");
        assert!(zbus::names::WellKnownName::try_from(bus_name("ewe-gallery")).is_ok());
    }
}
