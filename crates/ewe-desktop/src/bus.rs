//! One session-bus connection per process for the portals and notifications
//! (a notification's actions come back on the connection that sent it).

use std::sync::Mutex;

use zbus::Connection;

static SHARED: Mutex<Option<Connection>> = Mutex::new(None);

/// The shared session connection, made on first use. zbus runs it on its own
/// executor thread, so its futures can be awaited from any runtime.
pub(crate) async fn session() -> zbus::Result<Connection> {
    if let Some(c) = SHARED.lock().unwrap_or_else(|e| e.into_inner()).clone() {
        return Ok(c);
    }
    let c = Connection::session().await?;
    let mut slot = SHARED.lock().unwrap_or_else(|e| e.into_inner());
    Ok(slot.get_or_insert(c).clone())
}

/// Whether a D-Bus error means "nobody serves this here" (no portal, no
/// notification server) rather than a failure of the service.
pub(crate) fn is_absent(e: &zbus::Error) -> bool {
    match e {
        zbus::Error::MethodError(name, _, _) => {
            let n = name.as_str();
            n.ends_with(".ServiceUnknown")
                || n.ends_with(".NameHasNoOwner")
                || n.ends_with(".UnknownMethod")
                || n.ends_with(".UnknownInterface")
                || n.ends_with(".UnknownObject")
        }
        zbus::Error::Address(_) | zbus::Error::InputOutput(_) | zbus::Error::Handshake(_) => true,
        _ => false,
    }
}
