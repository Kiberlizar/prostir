//! Starting with the session, in memory: what is set goes to the log (`fake autostart:
//! on`), for the tests to read, and nothing outside the process changes.

use std::sync::atomic::{AtomicBool, Ordering};

static ON: AtomicBool = AtomicBool::new(false);

pub fn available() -> bool {
    true
}

pub fn enabled() -> bool {
    ON.load(Ordering::Relaxed)
}

pub fn set(on: bool) {
    ON.store(on, Ordering::Relaxed);
    log::info!("fake autostart: {}", if on { "on" } else { "off" });
}

pub fn first_start() {
    log::info!("fake autostart: the first start");
    set(true);
}

pub fn quit_until_login() {}

/// No XDG entry of 0.1 in memory to change.
pub fn migrate() -> bool {
    false
}

pub fn start_service() -> bool {
    false
}

/// A test never starts anything in the real systemd manager of this user.
pub fn start_in_user_manager(_args: &[&str]) -> bool {
    false
}

pub fn socket_waits() -> bool {
    false
}
