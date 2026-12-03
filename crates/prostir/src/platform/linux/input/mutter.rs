//! Mutter's own RemoteDesktop (`org.gnome.Mutter.RemoteDesktop`), without the portal:
//! a session that starts without a dialog, and libei's socket from its `ConnectToEIS`
//! (see `ei.rs`). With no screen cast tied to it, its devices span every monitor, in
//! the desktop's logical pixels, as the portal's do.
//!
//! The session belongs to the connection that made it: each opening has a connection
//! of its own, kept with the devices. Mutter closes it when the screen is locked or
//! the person presses Stop in the panel: the devices go (an error of the next event),
//! which is no refusal (the lock ends, and Stop ends the headsets' sessions anyway):
//! the core opens them again when they are needed.

use std::collections::HashMap;
use std::os::unix::net::UnixStream;
use std::time::Duration;

use anyhow::{Context, Result};
use log::{debug, info};
use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::{OwnedFd, OwnedObjectPath, Value};

use super::ei::Ei;
use crate::platform::{Injector, InputStopped, MouseButton, OpenInput, Spot, TouchPhase};

const DEST: &str = "org.gnome.Mutter.RemoteDesktop";
const PATH: &str = "/org/gnome/Mutter/RemoteDesktop";
const SESSION: &str = "org.gnome.Mutter.RemoteDesktop.Session";

/// `SupportedDeviceTypes`: the keyboard, the mouse, touch.
const KEYBOARD: u32 = 1;
const POINTER: u32 = 2;
const TOUCHSCREEN: u32 = 4;

/// How long libei may take to give its devices once the session started.
const DEVICES_WITHIN: Duration = Duration::from_secs(5);
/// How long a call may take.
const CALL_LIMIT: Duration = Duration::from_secs(5);

/// The device types Mutter's RemoteDesktop gives, where it is on the session bus and
/// gives the mouse.
pub fn available() -> Option<u32> {
    let types = (|| -> Result<u32> {
        let conn = Connection::session()?;
        let rd = Proxy::new(&conn, DEST, PATH, DEST)?;
        Ok(rd.get_property::<u32>("SupportedDeviceTypes")?)
    })();
    match types {
        Ok(t) if t & POINTER != 0 => Some(t),
        Ok(t) => {
            info!("input: Mutter's RemoteDesktop gives no mouse ({t})");
            None
        }
        Err(e) => {
            info!("input: no RemoteDesktop of Mutter: {e}");
            None
        }
    }
}

/// Opens Mutter's input.
pub struct MutterOpen {
    pub types: u32,
}

impl OpenInput for MutterOpen {
    fn open(&self) -> Result<Box<dyn Injector>> {
        let conn = zbus::blocking::connection::Builder::session()?
            .method_timeout(CALL_LIMIT)
            .build()
            .context("the session bus")?;
        let session: OwnedObjectPath = conn
            .call_method(Some(DEST), PATH, Some(DEST), "CreateSession", &())
            .context("RemoteDesktop.CreateSession")?
            .body()
            .deserialize()?;
        let session = session.as_str().to_owned();
        let opened = (|| -> Result<Ei> {
            conn.call_method(Some(DEST), session.as_str(), Some(SESSION), "Start", &())
                .context("RemoteDesktop.Session.Start")?;
            let options = HashMap::from([(
                "device-types",
                Value::from(self.types & (KEYBOARD | POINTER | TOUCHSCREEN)),
            )]);
            let fd: OwnedFd = conn
                .call_method(
                    Some(DEST),
                    session.as_str(),
                    Some(SESSION),
                    "ConnectToEIS",
                    &(options,),
                )
                .context("RemoteDesktop.Session.ConnectToEIS")?
                .body()
                .deserialize()?;
            let socket = UnixStream::from(std::os::fd::OwnedFd::from(fd));
            Ei::connect(socket, DEVICES_WITHIN)
        })();
        match opened {
            Ok(ei) => {
                info!("input: through Mutter's RemoteDesktop and libei");
                Ok(Box::new(MutterInput { conn, session, ei }))
            }
            Err(e) => {
                stop(&conn, &session);
                Err(e)
            }
        }
    }
}

/// Stops session `session` (closed already, it says so: no matter).
fn stop(conn: &Connection, session: &str) {
    if let Err(e) = conn.call_method(Some(DEST), session, Some(SESSION), "Stop", &()) {
        debug!("input: stopping Mutter's session: {e}");
    }
}

/// Mutter's session and libei's devices in it. Dropped, the session stops.
struct MutterInput {
    conn: Connection,
    session: String,
    ei: Ei,
}

impl Drop for MutterInput {
    fn drop(&mut self) {
        stop(&self.conn, &self.session);
    }
}

/// The devices closed by Mutter are gone, not refused (see the top).
fn gone<T>(r: Result<T>) -> Result<T> {
    r.map_err(|e| {
        if e.downcast_ref::<InputStopped>().is_some() {
            anyhow::anyhow!("Mutter closed the input session: {e:#}")
        } else {
            e
        }
    })
}

impl Injector for MutterInput {
    fn touches(&self) -> bool {
        self.ei.touches()
    }
    fn relative(&self) -> bool {
        self.ei.relative()
    }
    fn pointer_to(&mut self, at: &Spot) -> Result<()> {
        gone(self.ei.pointer_to(at))
    }
    fn pointer_by(&mut self, dx: f64, dy: f64) -> Result<()> {
        gone(self.ei.pointer_by(dx, dy))
    }
    fn button(&mut self, button: MouseButton, down: bool) -> Result<()> {
        gone(self.ei.button(button, down))
    }
    fn scroll(&mut self, dx: i32, dy: i32) -> Result<()> {
        gone(self.ei.scroll(dx, dy))
    }
    fn touch(&mut self, id: u32, phase: TouchPhase, at: &Spot) -> Result<()> {
        gone(self.ei.touch(id, phase, at))
    }
    fn key(&mut self, code: u16, down: bool) -> Result<()> {
        gone(self.ei.key(code, down))
    }
    fn pump(&mut self) -> Result<()> {
        gone(self.ei.pump())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mutter closing the devices (the lock screen) is no refusal: they open again.
    #[test]
    fn closed_by_mutter_is_not_refused() {
        let e = gone::<()>(Err(anyhow::Error::new(InputStopped).context("libei"))).unwrap_err();
        assert!(e.downcast_ref::<InputStopped>().is_none(), "{e:#}");
        let other = gone::<()>(Err(anyhow::anyhow!("other"))).unwrap_err();
        assert_eq!(format!("{other}"), "other");
    }
}
