//! The system part on Windows: places, the one Prostir of a user, the name and
//! addresses of the PC, processes, the request to quit. Not there yet: nothing is
//! kept, nothing is found, and nothing is started.

use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::process::{Child, Command};

use anyhow::{Result, bail};

use crate::i18n::t;

/// Where per-user settings go: the user's roaming application data (`%APPDATA%`), as
/// the system's known folder says (not the environment, which a parent may change).
/// None if the system has none for this user.
pub fn config_home() -> Option<PathBuf> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;

    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{FOLDERID_RoamingAppData, SHGetKnownFolderPath};

    let mut path: *mut u16 = std::ptr::null_mut();
    // SAFETY: the folder's id is a constant the call only reads; flags 0 are the
    // defaults and no token means the current user; `path` is where it puts a string
    // it allocates (or null), freed below whatever the result.
    let result = unsafe {
        SHGetKnownFolderPath(
            &FOLDERID_RoamingAppData,
            0,
            std::ptr::null_mut(),
            &raw mut path,
        )
    };
    let dir = (result >= 0 && !path.is_null()).then(|| {
        // SAFETY: on success `path` is a string of UTF-16 units ending in a 0, so each
        // unit up to that 0 can be read.
        let len = (0..).take_while(|&i| unsafe { *path.add(i) } != 0).count();
        // SAFETY: those `len` units are initialised and stay allocated until freed
        // below, after the copy into the `OsString`.
        let wide = unsafe { std::slice::from_raw_parts(path, len) };
        PathBuf::from(OsString::from_wide(wide))
    });
    // SAFETY: frees the string the call allocated; freeing null does nothing.
    unsafe { CoTaskMemFree(path.cast()) };
    dir
}

/// Where caches go (`%LOCALAPPDATA%\Prostir` later): nowhere yet.
pub fn cache_home() -> Option<PathBuf> {
    None
}

/// Held for the life of the one Prostir of a user (a named mutex later).
pub struct Lock;

/// Lets go of the lock (once there is one to let go of).
impl Drop for Lock {
    fn drop(&mut self) {}
}

/// The one Prostir of a user: cannot be taken yet, so `serve` does not start.
pub fn single_instance(_role: &str) -> Result<Lock> {
    bail!("{}", t("pc-windows-does-not-run-yet"))
}

/// Whether `e` says Prostir runs already.
pub fn runs_already(_e: &anyhow::Error) -> bool {
    false
}

/// Who holds the lock, from `e`.
pub fn held_by(_e: &anyhow::Error) -> Option<u32> {
    None
}

/// The full program of this user while it holds the lock itself.
pub fn serving() -> Option<u32> {
    None
}

/// The sockets' watcher of this user, if one runs.
pub fn watcher() -> Option<u32> {
    None
}

/// Wakes the sockets' watcher for the settings window (a named event later).
pub fn wake_watcher() -> bool {
    false
}

/// Starts `command` apart from this console.
pub fn start_detached(mut command: Command) -> std::io::Result<Child> {
    command.spawn()
}

/// Who started this process: Windows' autostart runs `prostir serve` itself, so a
/// bare `prostir` is never taken for one started at login.
pub fn launch_context() -> crate::login::Started {
    crate::login::Started::default()
}

/// What asks the program to quit (console events, `WM_ENDSESSION`): not followed yet.
pub fn on_quit_request(
    _on_quit: impl FnOnce(&'static str) + Send + 'static,
    _on_window: impl Fn() + Send + 'static,
) {
}

/// Ends the process at once (see the Linux one): `ExitProcess` runs the libraries'
/// handlers, so this is the plain exit until a thread stuck in a driver needs more.
pub fn end_now(code: i32) -> ! {
    std::process::exit(code)
}

/// No session to take variables from.
pub fn import_session_environment() {}

/// Nothing is left behind yet.
pub fn clean_up_after_crash() {}

pub fn give_memory_back() {}

/// The graphics drivers the encoders' probe is kept for: none known yet.
pub fn encoder_drivers() -> Vec<String> {
    Vec::new()
}

/// The PC's name, as Windows gives it to programs.
pub fn hostname() -> String {
    std::env::var("COMPUTERNAME").unwrap_or_default()
}

/// The PC's addresses on its networks (`GetAdaptersAddresses` later): none yet.
pub fn local_addresses() -> Vec<Ipv4Addr> {
    Vec::new()
}

/// Where the time of the last notice of a new headset is kept.
pub fn notice_mark() -> PathBuf {
    std::env::temp_dir().join("prostir-notice")
}

/// Where screenshots go (the Pictures folder later).
pub fn screenshot_dir() -> PathBuf {
    std::env::temp_dir()
}

/// A new file for a screenshot: none yet.
pub fn screenshot_path() -> Result<PathBuf> {
    bail!("{}", t("pc-windows-no-screenshots-yet"))
}

/// Whether `path` is a file with something in it.
pub fn has_picture(path: &std::path::Path) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() > 0)
}

/// A headset on USB (`adb reverse`): not looked for yet.
pub fn keep_adb_reverse(_port: u16) {}

pub fn drop_adb_reverse() {}

pub fn usb_waiting() -> bool {
    false
}
