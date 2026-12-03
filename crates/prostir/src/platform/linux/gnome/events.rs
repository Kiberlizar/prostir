//! What Mutter and gnome-shell say, heard on a thread of its own (`gnome-events`) over
//! the desktop's connection: each stream's PipeWire node, sessions that closed, the
//! displays changing, the screen locked or unlocked, and Mutter leaving the bus.
//!
//! The screen locked, gnome-shell closes every session of `ScreenCast` (our monitors
//! go, their windows move to the PC's displays) and refuses new ones until it is
//! unlocked. A session closed while the screen is not locked was stopped by the person
//! (the panel's Stop): this is told apart only a moment later, as the two signals come
//! in either order (see [`Events::why_closed`]).
//!
//! Mutter gone from the bus (the person logged out, or it crashed), Prostir quits as on
//! Sway, telling the headsets; systemd's socket starts it again after the next login.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use anyhow::Result;
use log::{debug, info, warn};
use zbus::blocking::{Connection, MessageIterator};
use zbus::message::Type;

use super::bus::{DISPLAY_CONFIG, SCREEN_SAVER, SCREENCAST, SESSION, STREAM, wait_for};

/// How many sessions being stopped by Prostir are kept, waiting for Mutter's word.
const STOPPING_KEPT: usize = 32;

/// How long after a session closed the lock still explains it.
pub const LOCK_WITHIN: Duration = Duration::from_secs(2);

/// Why a session of ours closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Closed {
    /// Not closed (or closed by us).
    No,
    /// Closed a moment ago: why is not known yet.
    NotYet,
    /// The screen is locked.
    Locked,
    /// The person stopped it.
    Stopped,
}

/// What was heard, shared with the desktop and its outputs.
#[derive(Default)]
pub struct Events {
    /// PipeWire nodes said, by stream path, until taken.
    nodes: Mutex<HashMap<String, u32>>,
    node_said: Condvar,
    /// Sessions closed by Mutter, by path, and when.
    closed: Mutex<HashMap<String, Instant>>,
    /// Sessions being stopped by Prostir itself.
    ours_stopping: Mutex<Vec<String>>,
    /// How many times the displays changed.
    changes: AtomicU64,
    locked: AtomicBool,
    /// When the screen was last unlocked.
    unlocked_at: Mutex<Option<Instant>>,
    /// A session closed while the screen was not locked: the person stopped Prostir.
    stopped: AtomicBool,
    /// The desktop is being let go: the end of the events is no news.
    leaving: AtomicBool,
}

impl Events {
    /// Starts hearing Mutter on `conn`.
    pub fn start(conn: &Connection) -> Result<Arc<Self>> {
        let events = Arc::new(Self::default());
        // Every message to this connection: the streams' nodes come to it alone.
        let messages = MessageIterator::from(conn.clone());
        let dbus = zbus::blocking::fdo::DBusProxy::new(conn)?;
        for rule in [
            format!("type='signal',interface='{DISPLAY_CONFIG}',member='MonitorsChanged'"),
            format!("type='signal',interface='{SESSION}',member='Closed'"),
            format!("type='signal',interface='{STREAM}',member='PipeWireStreamAdded'"),
            format!("type='signal',interface='{SCREEN_SAVER}',member='ActiveChanged'"),
            format!(
                "type='signal',sender='org.freedesktop.DBus',member='NameOwnerChanged',\
                 arg0='{SCREENCAST}'"
            ),
        ] {
            dbus.add_match_rule(zbus::MatchRule::try_from(rule.as_str())?)?;
        }
        let heard = events.clone();
        std::thread::Builder::new()
            .name("gnome-events".into())
            .spawn(move || heard.hear(messages))?;
        Ok(events)
    }

    fn hear(&self, messages: MessageIterator) {
        for message in messages {
            let Ok(message) = message else {
                continue;
            };
            let header = message.header();
            if header.message_type() != Type::Signal {
                continue;
            }
            let (Some(iface), Some(member), Some(path)) =
                (header.interface(), header.member(), header.path())
            else {
                continue;
            };
            let body = message.body();
            match (iface.as_str(), member.as_str()) {
                (STREAM, "PipeWireStreamAdded") => {
                    if let Ok(node) = body.deserialize::<u32>() {
                        self.node_said(path.as_str(), node);
                    }
                }
                (SESSION, "Closed") => self.session_closed(path.as_str()),
                (DISPLAY_CONFIG, "MonitorsChanged") => self.monitors_changed(),
                (SCREEN_SAVER, "ActiveChanged") => {
                    if let Ok(active) = body.deserialize::<bool>() {
                        info!(
                            "GNOME: the screen is {}",
                            if active { "locked" } else { "unlocked" }
                        );
                        self.set_locked(active);
                    }
                }
                ("org.freedesktop.DBus", "NameOwnerChanged") => {
                    if let Ok((name, _, new)) = body.deserialize::<(String, String, String)>()
                        && name == SCREENCAST
                        && new.is_empty()
                    {
                        self.mutter_gone();
                        return;
                    }
                }
                _ => {}
            }
        }
        if !self.leaving.load(Ordering::Relaxed) {
            warn!("GNOME: the session bus went away");
            self.mutter_gone();
        }
        debug!("GNOME: no more events");
    }

    pub fn node_said(&self, stream: &str, node: u32) {
        self.nodes.lock().unwrap().insert(stream.to_owned(), node);
        self.node_said.notify_all();
    }

    /// The node said for `stream`, waited for up to `within`.
    pub fn node_of(&self, stream: &str, within: Duration) -> Option<u32> {
        wait_for(&self.nodes, &self.node_said, stream, within)
    }

    /// Session `path` closed: Prostir's own doing, or Mutter's.
    pub fn session_closed(&self, path: &str) {
        let mut stopping = self.ours_stopping.lock().unwrap();
        if let Some(i) = stopping.iter().position(|p| p == path) {
            stopping.swap_remove(i);
            return;
        }
        drop(stopping);
        debug!("GNOME: Mutter closed {path}");
        self.closed
            .lock()
            .unwrap()
            .insert(path.to_owned(), Instant::now());
    }

    /// Prostir stops session `path` itself: its closing is no news. The newest few
    /// are kept (a session Mutter closed already says nothing more).
    pub fn stopping(&self, path: &str) {
        if self.closed.lock().unwrap().remove(path).is_none() {
            let mut stopping = self.ours_stopping.lock().unwrap();
            if stopping.len() >= STOPPING_KEPT {
                stopping.remove(0);
            }
            stopping.push(path.to_owned());
        }
    }

    pub fn monitors_changed(&self) {
        self.changes.fetch_add(1, Ordering::Relaxed);
    }

    /// How many times the displays changed so far.
    pub fn changes(&self) -> u64 {
        self.changes.load(Ordering::Relaxed)
    }

    pub fn set_locked(&self, locked: bool) {
        let was = self.locked.swap(locked, Ordering::Relaxed);
        if was && !locked {
            *self.unlocked_at.lock().unwrap() = Some(Instant::now());
        }
    }

    pub fn locked(&self) -> bool {
        self.locked.load(Ordering::Relaxed)
    }

    /// Why session `path` closed, as far as is known now; `locked_now` asks whether
    /// the screen is locked, where the signal did not say it yet. A session Mutter
    /// closed while the screen was neither locked nor just unlocked was stopped by
    /// the person: from then on every session counts as stopped.
    pub fn why_closed(&self, path: &str, locked_now: impl FnOnce() -> Option<bool>) -> Closed {
        let Some(at) = self.closed.lock().unwrap().get(path).copied() else {
            return Closed::No;
        };
        if self.stopped() {
            return Closed::Stopped;
        }
        if self.locked() {
            return Closed::Locked;
        }
        if at.elapsed() < LOCK_WITHIN {
            return Closed::NotYet;
        }
        if locked_now() == Some(true) {
            self.set_locked(true);
            return Closed::Locked;
        }
        // Closed by the lock that ended since: still the lock's.
        if self
            .unlocked_at
            .lock()
            .unwrap()
            .is_some_and(|unlocked| unlocked >= at)
        {
            return Closed::Locked;
        }
        if !self.stopped.swap(true, Ordering::Relaxed) {
            info!("GNOME: the screen sharing was stopped on the PC");
        }
        Closed::Stopped
    }

    /// Forgets that session `path` closed (it is made anew).
    pub fn forget(&self, path: &str) {
        self.closed.lock().unwrap().remove(path);
    }

    /// The person stopped Prostir's sessions on the PC.
    pub fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Relaxed)
    }

    /// Every closing heard so far as if it were [`LOCK_WITHIN`] ago.
    #[cfg(test)]
    pub fn age_closings(&self) {
        for at in self.closed.lock().unwrap().values_mut() {
            *at -= LOCK_WITHIN;
        }
    }

    /// The desktop is being let go.
    pub fn leaving(&self) {
        self.leaving.store(true, Ordering::Relaxed);
    }

    fn mutter_gone(&self) {
        if self.leaving.load(Ordering::Relaxed) {
            return;
        }
        info!("GNOME: Mutter left the session bus (the session ended): Prostir quits with it");
        #[cfg(not(test))]
        // SAFETY: sends this process a signal whose handler `quit_on_signals` installed;
        // without one it ends the process, which the session ending asks too.
        unsafe {
            libc::kill(libc::getpid(), libc::SIGTERM);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_node_said_before_it_is_asked_for_is_kept() {
        let e = Events::default();
        e.node_said("/s/1", 41);
        assert_eq!(e.node_of("/s/1", Duration::ZERO), Some(41));
        assert_eq!(e.node_of("/s/1", Duration::ZERO), None, "taken once");
        assert_eq!(e.node_of("/s/2", Duration::from_millis(10)), None);
    }

    #[test]
    fn a_node_said_while_waiting_is_heard() {
        let e = Arc::new(Events::default());
        let said = e.clone();
        let t = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            said.node_said("/s/1", 7);
        });
        assert_eq!(e.node_of("/s/1", Duration::from_secs(5)), Some(7));
        t.join().unwrap();
    }

    #[test]
    fn our_own_stop_is_no_news() {
        let e = Events::default();
        e.stopping("/s/1");
        e.session_closed("/s/1");
        assert_eq!(e.why_closed("/s/1", || None), Closed::No);
        assert!(!e.stopped());
    }

    #[test]
    fn closed_while_locked_is_the_lock() {
        let e = Events::default();
        e.set_locked(true);
        e.session_closed("/s/1");
        assert_eq!(e.why_closed("/s/1", || None), Closed::Locked);
        assert!(!e.stopped());
    }

    /// The lock said after the sessions closed: a moment is waited for it, and
    /// gnome-shell is asked.
    #[test]
    fn closed_before_the_lock_is_said() {
        let e = Events::default();
        e.session_closed("/s/1");
        assert_eq!(e.why_closed("/s/1", || Some(false)), Closed::NotYet);
        e.closed
            .lock()
            .unwrap()
            .insert("/s/1".into(), Instant::now() - LOCK_WITHIN);
        assert_eq!(e.why_closed("/s/1", || Some(true)), Closed::Locked);
        assert!(e.locked());
    }

    /// Closed with the screen unlocked, and no lock said: the person stopped it, and
    /// every other session counts as stopped too.
    #[test]
    fn closed_without_a_lock_is_the_persons_stop() {
        let e = Events::default();
        e.session_closed("/s/1");
        e.session_closed("/s/2");
        e.closed
            .lock()
            .unwrap()
            .insert("/s/1".into(), Instant::now() - LOCK_WITHIN);
        assert_eq!(e.why_closed("/s/1", || Some(false)), Closed::Stopped);
        assert!(e.stopped());
        assert_eq!(e.why_closed("/s/2", || Some(false)), Closed::Stopped);
    }

    /// Closed by a lock that ended before it was looked at: still the lock's.
    #[test]
    fn closed_by_a_lock_already_over() {
        let e = Events::default();
        e.set_locked(true);
        e.session_closed("/s/1");
        e.set_locked(false);
        e.closed
            .lock()
            .unwrap()
            .insert("/s/1".into(), Instant::now() - LOCK_WITHIN);
        assert_eq!(e.why_closed("/s/1", || Some(false)), Closed::Locked);
        assert!(!e.stopped());
    }
}
