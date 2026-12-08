//! What an action says when it could not do what was asked.

use serde::Serialize;

/// Why an action failed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case", tag = "kind")]
pub enum Error {
    /// The service is not there: not running, not installed, no bus, no
    /// Hyprland. Nothing was changed.
    Unavailable {
        /// Why, for a log line.
        message: String,
    },
    /// The service said no, or the tool failed.
    Failed {
        /// The D-Bus error name (`org.bluez.Error.AuthenticationFailed`), or
        /// the tool's own code; empty when there is none.
        name: String,
        /// What happened, in words a person can read where the module has
        /// them (BlueZ's errors), else the service's own message.
        message: String,
    },
    /// The request itself was wrong (no such device, a value out of range).
    Invalid {
        /// What was wrong.
        message: String,
    },
}

impl Error {
    pub(crate) fn unavailable(m: impl Into<String>) -> Self {
        Error::Unavailable { message: m.into() }
    }
    pub(crate) fn failed(name: impl Into<String>, m: impl Into<String>) -> Self {
        Error::Failed { name: name.into(), message: m.into() }
    }
    pub(crate) fn invalid(m: impl Into<String>) -> Self {
        Error::Invalid { message: m.into() }
    }

    /// The message alone.
    pub fn message(&self) -> &str {
        match self {
            Error::Unavailable { message } | Error::Failed { message, .. } | Error::Invalid { message } => message,
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Failed { name, message } if !name.is_empty() => write!(f, "{message} ({name})"),
            e => f.write_str(e.message()),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        match e.kind() {
            std::io::ErrorKind::NotFound
            | std::io::ErrorKind::ConnectionRefused
            | std::io::ErrorKind::PermissionDenied => Error::unavailable(e.to_string()),
            _ => Error::failed("", e.to_string()),
        }
    }
}

#[cfg(feature = "dbus")]
impl From<zbus::Error> for Error {
    fn from(e: zbus::Error) -> Self {
        match &e {
            zbus::Error::MethodError(name, message, _) => {
                let n = name.as_str();
                let message = message.clone().unwrap_or_else(|| n.rsplit('.').next().unwrap_or(n).to_owned());
                if n.ends_with(".ServiceUnknown") || n.ends_with(".NameHasNoOwner") {
                    Error::unavailable(message)
                } else {
                    Error::failed(n, message)
                }
            }
            zbus::Error::FDO(fdo) => match fdo.as_ref() {
                zbus::fdo::Error::ServiceUnknown(m) | zbus::fdo::Error::NameHasNoOwner(m) => {
                    Error::unavailable(m.clone())
                }
                other => {
                    use zbus::DBusError;
                    Error::failed(other.name().to_string(), other.description().unwrap_or_default().to_owned())
                }
            },
            zbus::Error::Address(_) | zbus::Error::InputOutput(_) | zbus::Error::Handshake(_) => {
                Error::unavailable(e.to_string())
            }
            _ => Error::failed("", e.to_string()),
        }
    }
}
