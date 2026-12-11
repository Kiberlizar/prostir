//! The person at the PC types the pairing code, as a test sets it up.

use crate::platform::NoCode;

/// The code the test's person at the PC types (`PROSTIR_FAKE_TYPED_CODE`), after
/// thinking for `PROSTIR_FAKE_TYPED_CODE_DELAY_MS`; the dialog closes once `gone`
/// says the headset is gone, as a real one does.
pub fn ask_code(gone: &dyn Fn() -> bool) -> Result<String, NoCode> {
    let code = std::env::var("PROSTIR_FAKE_TYPED_CODE").map_err(|_| NoCode::NoDialog)?;
    let delay: u64 = std::env::var("PROSTIR_FAKE_TYPED_CODE_DELAY_MS")
        .ok()
        .and_then(|ms| ms.parse().ok())
        .unwrap_or(0);
    log::info!("fake desktop: the person at the PC types the code in {delay} ms");
    let typed = std::time::Instant::now() + std::time::Duration::from_millis(delay);
    while let Some(left) = typed.checked_duration_since(std::time::Instant::now()) {
        if gone() {
            log::info!("fake desktop: the dialog for the code closes");
            return Err(NoCode::Gone);
        }
        std::thread::sleep(left.min(std::time::Duration::from_millis(20)));
    }
    Ok(code)
}

/// Into the log instead of onto a screen.
pub fn notify(title: &str, body: &str) {
    log::info!("notification: {title}: {body}");
}

pub fn notify_and_wait(title: &str, body: &str) -> bool {
    notify(title, body);
    false
}

pub fn notify_within(title: &str, body: &str, _within: std::time::Duration) -> bool {
    notify(title, body);
    false
}

/// A notification with buttons: in the log, and a test "presses" the first button
/// by writing `click` to `$XDG_RUNTIME_DIR/fake-notice` (another with `click N`,
/// from 0), or closes it with `close`.
pub struct Notice {
    read: std::fs::File,
}

pub fn notice(title: &str, body: &str, buttons: &[&str], _plain: &str) -> Option<Notice> {
    use std::os::fd::OwnedFd;
    // Close-on-exec, as std makes every descriptor.
    let (read, write) = std::io::pipe().ok()?;
    let (read, write) = (
        std::fs::File::from(OwnedFd::from(read)),
        std::fs::File::from(OwnedFd::from(write)),
    );
    let write = std::sync::Mutex::new(Some(write));
    let watched = super::watch_file("fake-notice", move |text| {
        use std::io::Write;
        let mut write = write.lock().unwrap();
        let text = text.trim();
        let button = match text.strip_prefix("click") {
            Some("") => Some(0),
            Some(n) => n.trim().parse::<usize>().ok(),
            None => None,
        };
        match (text, button) {
            (_, Some(n)) => {
                if let Some(w) = write.as_mut() {
                    let _ = w.write_all(format!("b{n}\n").as_bytes());
                }
            }
            ("close", _) => {}
            (other, None) => {
                log::warn!("fake notice: no {other:?}");
                return true;
            }
        }
        // The notice is done: its end closes.
        *write = None;
        false
    });
    if !watched {
        return None;
    }
    log::info!("notification: {title}: {body} [{}]", buttons.join("] ["));
    Some(Notice { read })
}

impl Notice {
    pub fn fd(&self) -> std::os::fd::RawFd {
        use std::os::fd::AsRawFd;
        self.read.as_raw_fd()
    }

    pub fn wait(&self, limit: std::time::Duration) -> bool {
        crate::platform::sockets::readable(&[self.fd()], Some(limit)).is_ok_and(|r| r[0])
    }

    pub fn check(&mut self) -> Option<crate::platform::Said> {
        use crate::platform::Said;
        use std::io::Read;
        let mut buf = [0u8; 16];
        match self.read.read(&mut buf) {
            Ok(n) if n > 0 => Some(
                String::from_utf8_lossy(&buf[..n])
                    .trim()
                    .strip_prefix('b')
                    .and_then(|n| n.parse().ok())
                    .map_or(Said::Closed, Said::Button),
            ),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => None,
            _ => Some(Said::Closed),
        }
    }
}
