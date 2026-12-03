//! Windows: the skeleton of the platform. Every name the core uses is here, with the
//! signature Linux's has (see `platform/mod.rs`), so `prostir` builds for Windows;
//! none of it does anything yet. The desktop says it is not supported, the sound,
//! the tray and the dialogs are absent, the local API has no transport, and the
//! sockets' watcher does not run. What each will be is in the plan for Windows (the
//! virtual monitors' driver, CCD, DDA, WASAPI, `SendInput`, the named pipe, the
//! sockets' watcher on `WSAEventSelect`); each step fills one part in.

pub mod audio;
pub mod local_api;
pub mod sockets;
pub mod system;
pub mod watcher;

use anyhow::Result;

use crate::i18n;
use crate::platform::{Desktop, GpuDevices, Unusable};

pub use system::*;

/// The desktop: not supported yet, said in the person's language.
pub fn connect(_gpu: &GpuDevices) -> Result<Box<dyn Desktop>> {
    Err(anyhow::Error::new(Unusable(i18n::f(
        "pc-desktop-not-supported-yet",
        &[("desktop", "Windows".into())],
    ))))
}

/// The app whose window plays sound: not followed yet.
pub mod sound_source {
    use std::sync::Arc;

    use crate::platform::{OutputKey, WindowList};

    pub struct Watcher;

    impl Watcher {
        pub fn start(_windows: Option<Arc<dyn WindowList>>) -> Self {
            Self
        }

        pub fn output(&self) -> Option<OutputKey> {
            None
        }
    }
}

/// The PC's notifications (toasts of other programs): Windows does not let a program
/// without a package identity read them, so there are none.
pub mod notifications {
    pub struct Watcher;

    pub fn watch(_show: impl Fn(String) + Send + 'static) -> Option<Watcher> {
        None
    }
}

/// Starting with the session (the `Run` key): not there yet.
pub mod autostart {
    pub fn available() -> bool {
        false
    }

    pub fn enabled() -> bool {
        false
    }

    pub fn set(_on: bool) {}

    pub fn first_start() {}

    pub fn quit_until_login() {}

    /// No autostart entry of 0.1 on Windows.
    pub fn migrate() -> bool {
        false
    }

    pub fn start_service() -> bool {
        false
    }

    pub fn start_in_user_manager(_args: &[&str]) -> bool {
        false
    }

    /// Nothing of the system holds the sockets on Windows: the watcher does.
    pub fn socket_waits() -> bool {
        false
    }
}

/// The tray icon: not there yet.
pub mod tray {
    use crate::events::EventSink;
    use crate::platform::TrayStatus;

    #[derive(Clone)]
    pub struct Handle;

    pub fn spawn(_events: EventSink) -> Option<Handle> {
        None
    }

    #[allow(
        clippy::needless_pass_by_value,
        reason = "the same signature as Linux's tray, which keeps the status"
    )]
    pub fn set_status(_handle: Option<&Handle>, _status: TrayStatus) {}

    pub fn set_battery(_handle: Option<&Handle>, _battery: Option<(u8, bool)>) {}

    pub fn set_settings(_handle: Option<&Handle>, _bitrate: u32, _sharp: bool, _counting: bool) {}

    pub fn set_pairing(_handle: Option<&Handle>, _code: Option<String>) {}
}

/// Dialogs and notifications: none yet (toasts and the code in the settings window
/// come later).
pub mod dialogs {
    use std::time::Duration;

    use crate::platform::{NoCode, Said};

    pub fn ask_code(_gone: &dyn Fn() -> bool) -> Result<String, NoCode> {
        Err(NoCode::NoDialog)
    }

    pub fn notify(_title: &str, _body: &str) {}

    pub fn notify_and_wait(_title: &str, _body: &str) -> bool {
        false
    }

    /// A notification with buttons; never made yet.
    pub struct Notice;

    pub fn notice(_title: &str, _body: &str, _buttons: &[&str], _plain: &str) -> Option<Notice> {
        None
    }

    impl Notice {
        pub fn wait(&self, _limit: Duration) -> bool {
            false
        }

        #[allow(
            clippy::needless_pass_by_ref_mut,
            reason = "the same signature as Linux's, which reads what was said"
        )]
        pub fn check(&mut self) -> Option<Said> {
            Some(Said::Closed)
        }
    }

    /// Closes the notification (once there is one to close).
    impl Drop for Notice {
        fn drop(&mut self) {}
    }
}
