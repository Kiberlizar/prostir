//! A desktop that exists only inside this process, for the end-to-end tests
//! (`crates/prostir/tests/e2e`): built instead of the real platform with the `fake-desktop`
//! feature, never in a release. The core runs as it is (monitors, router, encoders,
//! the session loop, pairing) without KDE, Hyprland, PipeWire or a tray.
//!
//! What it does differently from a real PC:
//! - Monitors are pictures made here and streamed to the encoder like KWin streams
//!   its outputs (see `screen.rs`): the current picture when the encoder starts, then
//!   only when the picture changes (`PROSTIR_FAKE_FPS` times a second; 0, the
//!   default, is a still screen). `PROSTIR_FAKE_PICTURE=noise` makes the picture
//!   random pixels instead of grey bands, so frames are as big as on a busy screen.
//!   `PROSTIR_FAKE_SLOW_MONITORS_MS` makes each monitor take that long to make, and
//!   `PROSTIR_FAKE_BROKEN_MONITORS=2,3` makes those monitors (by number, from 1)
//!   impossible to make. `PROSTIR_FAKE_SLOW_CONNECT_MS` makes connecting to the
//!   desktop take that long, and `PROSTIR_FAKE_ENCODER_STOP_MS` stopping each
//!   encoder.
//! - Sound is silence, 10 ms at a time, each slice starting with the time it was
//!   made (see [`audio`]), so a fake headset can tell how late it arrives; the
//!   microphone goes nowhere. The sound system says its changes as `pactl subscribe`
//!   lines through a pipe, so the real watcher of the sound system follows it.
//! - No windows, no mouse, no screenshots (its desktop has no [`crate::platform::Windows`]
//!   and no [`crate::platform::Pointer`]), no notifications, no USB, and no outside
//!   programs are run. Its virtual input writes what it is told to the log, with
//!   `PROSTIR_FAKE_INPUT` (see `input.rs`). The tray is a file a test writes menu
//!   items to (see [`tray`]).
//! - Another program can resize a monitor, as sharing it in Discord does on KDE: a
//!   test writes `resize Fake-2 320x240` to `$XDG_RUNTIME_DIR/fake-desktop` (see
//!   `desktop.rs`).
//! - The network is the real one: the connection to the headset is set up as on any
//!   Linux PC (`platform/net.rs`), so the tests measure what a user gets.
//! - It runs only when asked to with `PROSTIR_FAKE_DESKTOP=1`, and its settings live
//!   in `$XDG_CONFIG_HOME` only, which must be set: a fake build started by mistake
//!   never falls back to the user's own `~/.config`.
//! - The person at the PC types the pairing code in `PROSTIR_FAKE_TYPED_CODE`, if
//!   set, taking `PROSTIR_FAKE_TYPED_CODE_DELAY_MS` to do it; otherwise there is no
//!   dialog to type it in.
//!
//! It provides what the core uses of the platform contract (see `platform/mod.rs`);
//! helpers only the Linux platform calls itself (`audio::restore_after_crash`) are
//! left out.

pub mod audio;
pub mod autostart;
mod desktop;
pub mod dialogs;
mod input;
pub mod notifications;
mod screen;
pub mod sound_source;
pub mod tray;

use std::net::Ipv4Addr;
use std::path::PathBuf;

use anyhow::{Context, Result};

pub use desktop::connect;

/// The fake desktop was asked for: `PROSTIR_FAKE_DESKTOP=1`, as the tests set it.
fn asked_for() -> bool {
    std::env::var_os("PROSTIR_FAKE_DESKTOP").is_some_and(|v| v == "1")
}

/// Where per-user settings go: `$XDG_CONFIG_HOME` and nowhere else, and only when the
/// fake desktop was asked for.
pub fn config_home() -> Option<PathBuf> {
    if !asked_for() {
        return None;
    }
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
}

/// One fake PC per settings directory; refuses to start unless asked for and given
/// one, so neither a test nor a fake build started by mistake touches the real settings.
pub fn single_instance(role: &str) -> Result<crate::platform::Lock> {
    anyhow::ensure!(
        asked_for(),
        "this build has a fake desktop for tests; it runs only with PROSTIR_FAKE_DESKTOP=1"
    );
    let dir = config_home().context(
        "the fake desktop needs XDG_CONFIG_HOME set to a directory of its own (a test's)",
    )?;
    std::fs::create_dir_all(&dir)?;
    let file = super::lock::take(&dir.join("prostir-fake.lock"), role)
        .with_context(|| format!("a fake Prostir already runs with {}", dir.display()))?;
    log::warn!("fake desktop (a test build): settings in {}", dir.display());
    Ok(file)
}

/// The fake full program with these settings, while it holds the lock itself: its
/// process id.
pub fn serving() -> Option<u32> {
    super::lock::holder(&config_home()?.join("prostir-fake.lock"), "serve")
}

/// The fake sockets' watcher with these settings, if one runs: its process id.
pub fn watcher() -> Option<u32> {
    super::lock::holder(&config_home()?.join("prostir-fake.lock"), "watcher")
}

/// The fake desktop needs nothing of a session.
pub fn import_session_environment() {}

/// Nothing outlives a fake run.
pub fn clean_up_after_crash() {}

pub fn give_memory_back() {}

/// Calls of the desktop that hang the next time they are made, and for how long (a
/// test writes `hang make 20` to `$XDG_RUNTIME_DIR/fake-desktop`, see `desktop.rs`).
static HANGS: std::sync::Mutex<Vec<(String, std::time::Duration)>> =
    std::sync::Mutex::new(Vec::new());

/// The next call at `point` (`make`, `place`, `encoder-stop`) hangs for `long`.
fn hang_next(point: &str, long: std::time::Duration) {
    HANGS.lock().unwrap().push((point.to_owned(), long));
}

/// A call at `point`: it hangs, if a test said so.
pub fn hang(point: &str) {
    let long = {
        let mut hangs = HANGS.lock().unwrap();
        let i = hangs.iter().position(|(p, _)| p == point);
        i.map(|i| hangs.remove(i).1)
    };
    if let Some(long) = long {
        log::info!("fake desktop: {point} hangs for {} s", long.as_secs());
        std::thread::sleep(long);
        log::info!("fake desktop: {point} is back");
    }
}

/// How many of the encoders of each output still break once they sent a frame, and
/// whether any encoder does or only the fake hardware one (`break-encoder Fake-2 3`,
/// `break-encoder Fake-2 3 any`, see `desktop.rs`), by output name.
static BREAK_ENCODERS: std::sync::LazyLock<
    std::sync::Mutex<std::collections::HashMap<String, (u32, bool)>>,
> = std::sync::LazyLock::new(Default::default);

/// The next `n` encoders of output `name` break (any encoder with `any`, else only
/// the fake hardware one).
fn break_encoders(name: &str, n: u32, any: bool) {
    BREAK_ENCODERS
        .lock()
        .unwrap()
        .insert(name.to_owned(), (n, any));
}

/// Whether an encoder of output `name` (the fake hardware one with `fake`) that sent
/// a frame breaks now (one of those a test asked for).
pub fn encoder_breaks(name: &str, fake: bool) -> bool {
    BREAK_ENCODERS
        .lock()
        .unwrap()
        .get_mut(name)
        .is_some_and(|(left, any)| {
            let breaks = *left > 0 && (fake || *any);
            if breaks {
                *left -= 1;
            }
            breaks
        })
}

/// An encoder stops: it hangs, if a test said so (`hang encoder-stop 20`), and takes
/// `PROSTIR_FAKE_ENCODER_STOP_MS` in any case, as a graphics driver letting its
/// encoder go does.
pub fn encoder_stops() {
    hang("encoder-stop");
    let ms = std::env::var("PROSTIR_FAKE_ENCODER_STOP_MS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    std::thread::sleep(std::time::Duration::from_millis(ms));
}

/// Where caches go: `$XDG_CACHE_HOME` and nowhere else, and only when the fake desktop
/// was asked for (as [`config_home`]).
pub fn cache_home() -> Option<PathBuf> {
    if !asked_for() {
        return None;
    }
    std::env::var_os("XDG_CACHE_HOME")
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
}

/// What the fake hardware encoder is told to do (`PROSTIR_FAKE_ENCODER`): another
/// setting is another PC, probed anew.
pub fn encoder_drivers() -> Vec<String> {
    vec![format!(
        "fake encoder {}",
        std::env::var("PROSTIR_FAKE_ENCODER").unwrap_or_default()
    )]
}

pub fn hostname() -> String {
    "fake-pc".into()
}

/// An address for the tests to see shown (`192.0.2.10`, an address for
/// documentation only: nothing is ever sent there).
pub fn local_addresses() -> Vec<Ipv4Addr> {
    vec![Ipv4Addr::new(192, 0, 2, 10)]
}

/// Calls `on_text` with what a test writes to `$XDG_RUNTIME_DIR/NAME`, on a thread
/// that sleeps in the kernel until a file there is written (inotify), and removes the
/// file once read. A test makes the file under another name and moves it there, so it
/// is never read half written. `on_text` returns `false` to stop. Whether the thread
/// started.
fn watch_file(name: &'static str, on_text: impl Fn(String) -> bool + Send + 'static) -> bool {
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::os::unix::ffi::OsStrExt;

    let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from) else {
        return false;
    };
    let path = dir.join(name);
    let Ok(dir_c) = std::ffi::CString::new(dir.as_os_str().as_bytes()) else {
        return false;
    };
    // SAFETY: a plain system call; the descriptor it returns is owned right below.
    let fd = unsafe { libc::inotify_init1(libc::IN_CLOEXEC) };
    if fd < 0 {
        log::warn!("fake desktop: no inotify for {name}");
        return false;
    }
    // SAFETY: `fd` is a new descriptor nothing else owns.
    let inotify = unsafe { OwnedFd::from_raw_fd(fd) };
    // SAFETY: a valid descriptor and a NUL-terminated path.
    let watch = unsafe {
        libc::inotify_add_watch(
            inotify.as_raw_fd(),
            dir_c.as_ptr(),
            libc::IN_CLOSE_WRITE | libc::IN_MOVED_TO,
        )
    };
    if watch < 0 {
        log::warn!("fake desktop: cannot watch {}", dir.display());
        return false;
    }
    // Moved aside before it is read, so a command written meanwhile is a file of its
    // own, not removed unread with this one.
    let taken = dir.join(format!("{name}.taken"));
    let take = move |path: &std::path::Path| {
        std::fs::rename(path, &taken).ok()?;
        let text = std::fs::read_to_string(&taken).ok();
        let _ = std::fs::remove_file(&taken);
        text
    };
    std::thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            // Written before the watch began.
            if let Some(text) = take(&path)
                && !on_text(text)
            {
                return;
            }
            let mut buf = [0u8; 4096];
            loop {
                // SAFETY: reads into a buffer of the length given.
                let n =
                    unsafe { libc::read(inotify.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) };
                if n < 0 {
                    if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                        continue;
                    }
                    return;
                }
                // Each event: wd (4 bytes), mask (4), cookie (4), len (4), then a name
                // of `len` bytes padded with NULs.
                let mut named = false;
                let mut at = 0;
                let n = n as usize;
                while at + 16 <= n {
                    let len =
                        u32::from_ne_bytes(buf[at + 12..at + 16].try_into().unwrap()) as usize;
                    let raw = &buf[at + 16..(at + 16 + len).min(n)];
                    let event_name = raw.split(|b| *b == 0).next().unwrap_or_default();
                    named |= event_name == name.as_bytes();
                    at += 16 + len;
                }
                if named
                    && let Some(text) = take(&path)
                    && !on_text(text)
                {
                    return;
                }
            }
        })
        .is_ok()
}

/// No headset is ever plugged in by USB.
pub fn keep_adb_reverse(_port: u16) {}

/// Nothing was reversed.
pub fn drop_adb_reverse() {}

/// No headset waits on USB.
pub fn usb_waiting() -> bool {
    false
}

/// In the test's runtime directory, shared by the watcher and its child as on a real
/// PC.
pub fn notice_mark() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .or_else(config_home)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("prostir-notice")
}

/// In the settings directory (the fake PC has no Pictures folder).
pub fn screenshot_dir() -> PathBuf {
    config_home()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("screenshots")
}

/// A new, empty file there, of a name no other file has (as on a real PC).
pub fn screenshot_path() -> Result<PathBuf> {
    let dir = screenshot_dir();
    std::fs::create_dir_all(&dir)?;
    for n in 1..100 {
        let path = dir.join(format!("screenshot-{n}.png"));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(_) => return Ok(path),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
    }
    anyhow::bail!("no free name for a screenshot in {dir:?}")
}

/// Whether `path` is a file with something in it.
pub fn has_picture(path: &std::path::Path) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() > 0)
}
