//! One settings window per person: the window owns
//! `io.github.prostir_app.Prostir.Settings` on the session bus, and a second start
//! asks the first one to come forward (`Present`) and quits. The service also sees the
//! window by this name (it keeps the service running while the window is open), and
//! closes it as it quits (`Close`): with the tray's "Quit", or with the desktop session.
//! A service that ended without quitting (it crashed) leaves the window open, which
//! says so and can start it again.
//! [`Presented`] is the window's side, the same on every system; claiming the name
//! is the session bus's (Linux).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use eframe::egui;
#[cfg(unix)]
use zbus::blocking::Connection;
#[cfg(unix)]
use zbus::blocking::connection::Builder;
#[cfg(unix)]
use zbus::fdo::{RequestNameFlags, RequestNameReply};

use crate::sync::lock;

pub const NAME: &str = "io.github.prostir_app.Prostir.Settings";
/// The window on the made-up service (`--mock`): its own name, so it neither takes
/// the real window's place nor brings the real one forward.
pub const MOCK_NAME: &str = "io.github.prostir_app.Prostir.Settings.Mock";
pub const PATH: &str = "/io/github/prostir_app/Prostir/Settings";
pub const INTERFACE: &str = "io.github.prostir_app.Prostir.Settings1";

/// Set when someone asked the window to come forward; the window clears it.
#[derive(Clone, Default)]
pub struct Presented {
    asked: Arc<AtomicBool>,
    ctx: Arc<Mutex<Option<egui::Context>>>,
    /// The XDG activation token the second start brought, if any.
    token: Arc<Mutex<Option<String>>>,
    /// Prostir quits and asked the window to close (for good).
    closing: Arc<AtomicBool>,
    /// Told once when the window is asked to close ([`Presented::when_closed`]).
    closed: Arc<Mutex<Option<Sender<()>>>>,
}

impl Presented {
    /// The window's context, to wake it when asked.
    pub fn attach(&self, ctx: &egui::Context) {
        *lock(&self.ctx) = Some(ctx.clone());
    }

    /// Whether the window was asked to come forward since the last look.
    pub fn take(&self) -> bool {
        self.asked.swap(false, Ordering::Relaxed)
    }

    /// The activation token that came with the last request, if any.
    pub fn token(&self) -> Option<String> {
        lock(&self.token).take()
    }

    /// Whether Prostir asked the window to close.
    pub fn closing(&self) -> bool {
        self.closing.load(Ordering::Relaxed)
    }

    /// What says once that the window was asked to close; a newer one replaces it.
    pub fn when_closed(&self) -> Receiver<()> {
        let (tx, rx) = channel();
        *lock(&self.closed) = Some(tx);
        rx
    }

    /// Asks the window to close: Prostir quits (`Close` on the bus).
    pub fn close(&self) {
        self.closing.store(true, Ordering::Relaxed);
        let tx = lock(&self.closed).take();
        if let Some(tx) = tx {
            let _ = tx.send(());
        }
        if let Some(ctx) = &*lock(&self.ctx) {
            ctx.request_repaint();
        }
    }

    #[cfg_attr(not(unix), expect(dead_code, reason = "asked over the session bus"))]
    fn ask(&self, token: &str) {
        *lock(&self.token) = (!token.is_empty()).then(|| token.to_owned());
        self.asked.store(true, Ordering::Relaxed);
        if let Some(ctx) = &*lock(&self.ctx) {
            ctx.request_repaint();
        }
    }
}

#[cfg(unix)]
struct Window {
    presented: Presented,
    /// The name it owns.
    name: String,
}

#[cfg(unix)]
#[zbus::interface(name = "io.github.prostir_app.Prostir.Settings1")]
impl Window {
    /// Brings the window forward. `activation_token`: the XDG activation token the
    /// caller was started with (empty if none), which lets a Wayland compositor give
    /// the window the focus.
    fn present(&self, activation_token: &str) {
        self.presented.ask(activation_token);
    }

    /// Closes the window: Prostir quits, and the window goes with it. Its name goes at
    /// once, so a window opened meanwhile (Prostir started again) is a new one, not
    /// this one that is closing.
    async fn close(&self, #[zbus(connection)] conn: &zbus::Connection) {
        self.presented.close();
        if let Err(e) = conn.release_name(self.name.as_str()).await {
            log::warn!("could not let go of {}: {e}", self.name);
        }
    }
}

#[cfg(unix)]
pub enum Start {
    /// This is the window; it comes forward when `Presented` says so. The connection
    /// owns the name and answers for the window: keep it while the window is open.
    First(Presented, Connection),
    /// Another window was there and has been asked to come forward.
    Second,
}

/// Claims `name` on a connection of its own made from `bus`, or hands over to the
/// window that has it.
#[cfg(unix)]
pub fn claim(bus: Builder<'_>, name: &str) -> zbus::Result<Start> {
    let presented = Presented::default();
    // The object first, so a window found by its name always answers. zbus answers
    // calls from a task of its own and drops a call that comes before that task
    // listens. `build()` waits until it listens; `object_server().at()` on an open
    // connection does not, so a `Present` or `Close` sent as soon as the name appeared
    // could be lost and time out.
    let conn = bus
        .serve_at(
            PATH,
            Window {
                presented: presented.clone(),
                name: name.to_owned(),
            },
        )?
        .build()?;
    // Not the builder's `name()`: it asks without `DoNotQueue`, so for a name another
    // window has it would wait in the queue and report no error, where this window must
    // hand over instead. zbus reports a name someone else has as an error rather than
    // as `Exists`.
    match conn.request_name_with_flags(name, RequestNameFlags::DoNotQueue.into()) {
        Ok(RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner) => {
            Ok(Start::First(presented, conn))
        }
        Ok(RequestNameReply::Exists | RequestNameReply::InQueue) | Err(zbus::Error::NameTaken) => {
            let token = std::env::var("XDG_ACTIVATION_TOKEN").unwrap_or_default();
            conn.call_method(Some(name), PATH, Some(INTERFACE), "Present", &(token,))?;
            Ok(Start::Second)
        }
        Err(e) => Err(e),
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::dbus::tests::builder;

    #[test]
    fn a_second_window_brings_the_first_forward() {
        let Some(bus) = crate::dbus::tests::bus() else {
            return;
        };
        let Start::First(presented, _first) = claim(builder(&bus), NAME).unwrap() else {
            panic!("the first window owns the name");
        };
        assert!(!presented.take());
        assert!(matches!(claim(builder(&bus), NAME).unwrap(), Start::Second));
        assert!(presented.take(), "asked to come forward");
        assert!(!presented.take());
        // A window on the made-up service is a window of its own.
        assert!(matches!(
            claim(builder(&bus), MOCK_NAME).unwrap(),
            Start::First(..)
        ));
    }

    /// Prostir quitting closes the window by its name, once.
    #[test]
    fn prostir_quitting_closes_the_window() {
        let Some(bus) = crate::dbus::tests::bus() else {
            return;
        };
        let Start::First(presented, _window) = claim(builder(&bus), NAME).unwrap() else {
            panic!("the first window owns the name");
        };
        let closed = presented.when_closed();
        assert!(!presented.closing());
        let service = crate::dbus::tests::connect(&bus);
        service
            .call_method(Some(NAME), PATH, Some(INTERFACE), "Close", &())
            .unwrap();
        assert!(presented.closing());
        assert!(closed.try_recv().is_ok());
        // Asked again, it is closing still; told only once.
        presented.close();
        assert!(presented.closing());
        assert!(closed.try_recv().is_err());
        // Coming forward is no closing.
        assert!(!presented.take());
        // The name went with the closing: a window opened now is a new one.
        assert!(matches!(
            claim(builder(&bus), NAME).unwrap(),
            Start::First(..)
        ));
    }
}
