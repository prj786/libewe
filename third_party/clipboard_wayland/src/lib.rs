// Copyright 2017 Avraham Weinstock
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
// http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

//! ewe: clipboard_wayland 0.2.2 with one change (README.ewe.md): a process
//! can serve the Wayland text clipboard itself — [`set_backend`], before its
//! first window connects — instead of smithay-clipboard. Without a backend
//! everything is as upstream.

use std::error::Error;
use std::ffi::c_void;
use std::sync::{Arc, Mutex, OnceLock};

/// ewe: a text clipboard in smithay-clipboard's place. libewe's transfer
/// worker is one: it already owns a `wl_data_device` on the app's
/// connection (for drag and drop and the files clipboard), and a second one
/// from smithay-clipboard is what kept drags away from it on Hyprland, which
/// offers a drag and the selection to the first data device of a client
/// only.
pub trait Backend: Send + Sync {
    /// The text on the clipboard (`primary`: the primary selection).
    fn load(&self, primary: bool) -> Result<String, Box<dyn Error>>;
    /// Put `contents` on the clipboard (`primary`: the primary selection).
    fn store(&self, primary: bool, contents: String) -> Result<(), Box<dyn Error>>;
}

/// ewe: makes the [`Backend`] for a connection — `display` is the
/// `*mut wl_display` a window connects with, valid for as long as the
/// window lives (what [`Clipboard::connect`] is promised) — or `None` to
/// leave this one to smithay-clipboard.
pub type Connect = fn(display: *mut c_void) -> Option<Arc<dyn Backend>>;

static CONNECT: OnceLock<Connect> = OnceLock::new();

/// ewe: serve every later [`Clipboard::connect`] through `connect`. Once per
/// process: `false` (and nothing changes) when a backend was set already.
pub fn set_backend(connect: Connect) -> bool {
    CONNECT.set(connect).is_ok()
}

/// ewe: whether [`set_backend`] was called in this process.
pub fn has_backend() -> bool {
    CONNECT.get().is_some()
}

pub struct Clipboard {
    inner: Inner,
}

enum Inner {
    // ewe: the process's own backend
    Backend(Arc<dyn Backend>),
    Smithay(Arc<Mutex<smithay_clipboard::Clipboard>>),
}

impl Clipboard {
    pub unsafe fn connect(display: *mut c_void) -> Clipboard {
        // ewe: the backend first; smithay-clipboard (and its own data
        // device) only when there is none
        if let Some(backend) = CONNECT.get().and_then(|connect| connect(display)) {
            return Clipboard { inner: Inner::Backend(backend) };
        }

        let context = Arc::new(Mutex::new(smithay_clipboard::Clipboard::new(
            display as *mut _,
        )));

        Clipboard { inner: Inner::Smithay(context) }
    }

    pub fn read(&self) -> Result<String, Box<dyn Error>> {
        match &self.inner {
            Inner::Backend(backend) => backend.load(false),
            Inner::Smithay(context) => Ok(context.lock().unwrap().load()?),
        }
    }

    pub fn read_primary(&self) -> Result<String, Box<dyn Error>> {
        match &self.inner {
            Inner::Backend(backend) => backend.load(true),
            Inner::Smithay(context) => Ok(context.lock().unwrap().load_primary()?),
        }
    }

    pub fn write(&mut self, data: String) -> Result<(), Box<dyn Error>> {
        match &self.inner {
            Inner::Backend(backend) => backend.store(false, data),
            Inner::Smithay(context) => {
                context.lock().unwrap().store(data);

                Ok(())
            }
        }
    }

    pub fn write_primary(&mut self, data: String) -> Result<(), Box<dyn Error>> {
        match &self.inner {
            Inner::Backend(backend) => backend.store(true, data),
            Inner::Smithay(context) => {
                context.lock().unwrap().store_primary(data);

                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A backend that remembers what it was given (no Wayland).
    #[derive(Default)]
    struct Memory {
        standard: Mutex<String>,
        primary: Mutex<String>,
    }

    impl Backend for Memory {
        fn load(&self, primary: bool) -> Result<String, Box<dyn Error>> {
            let slot = if primary { &self.primary } else { &self.standard };
            Ok(slot.lock().unwrap().clone())
        }

        fn store(&self, primary: bool, contents: String) -> Result<(), Box<dyn Error>> {
            let slot = if primary { &self.primary } else { &self.standard };
            *slot.lock().unwrap() = contents;
            Ok(())
        }
    }

    static MEMORY: OnceLock<Arc<Memory>> = OnceLock::new();

    fn memory(_: *mut c_void) -> Option<Arc<dyn Backend>> {
        Some(MEMORY.get_or_init(Default::default).clone())
    }

    #[test]
    fn a_backend_serves_every_connection_and_smithay_is_never_made() {
        assert!(!has_backend());
        assert!(set_backend(memory));
        assert!(!set_backend(memory), "once per process");
        assert!(has_backend());
        // the display is the backend's business: a pointer smithay-clipboard
        // would crash on proves it was never handed one
        let fake = 8 as *mut c_void;
        let mut a = unsafe { Clipboard::connect(fake) };
        let b = unsafe { Clipboard::connect(fake) };
        a.write("standard".into()).unwrap();
        a.write_primary("primary".into()).unwrap();
        assert_eq!(b.read().unwrap(), "standard");
        assert_eq!(b.read_primary().unwrap(), "primary");
    }
}
