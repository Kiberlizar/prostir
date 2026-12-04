//! What Mutter and gnome-shell say, heard on a thread of its own (`gnome-events`) over
//! the desktop's connection: each stream's PipeWire node, sessions that closed, the
//! displays changing, the screen locked or unlocked, and Mutter leaving the bus.
//!
//! The screen locked, gnome-shell closes every session of `ScreenCast` (our monitors
//! go, their windows move to the PC's displays) and refuses new ones until it is
//! unlocked. Every session of ours closed at once while the screen is not locked, the
//! displays they show still there, was stopped by the person (the panel's Stop); one
//! closed alone (a display unplugged) is that output's end only. This is told apart a
//! moment later, as the signals come in any order (see [`Events::why_closed`]). Only
//! Prostir's own sessions count: other programs' are not heard.
//!
//! Mutter gone from the bus (the person logged out, or it crashed), Prostir quits as on
//! Sway, telling the headsets; systemd's socket starts it again after the next login.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use anyhow::Result;
use log::{debug, info, warn};
use zbus::blocking::{Connection, MessageIterator};
use zbus::message::Type;

use super::bus::{DISPLAY_CONFIG, SCREEN_SAVER, SCREENCAST, SESSION, STREAM, wait_for};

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
    /// The person stopped every session of ours.
    Stopped,
    /// It alone closed (the display it showed is gone): its output's end.
    Gone,
}

/// What was heard, shared with the desktop and its outputs.
#[derive(Default)]
pub struct Events {
    /// PipeWire nodes said, by stream path, until taken; and the streams of ours
    /// whose node is awaited.
    nodes: Mutex<HashMap<String, u32>>,
    awaited: Mutex<HashSet<String>>,
    node_said: Condvar,
    /// Prostir's sessions now, by path, each with the display it shows (which a
    /// panel's Stop leaves where it is), if it shows one.
    ours: Mutex<HashMap<String, Option<String>>>,
    /// Those of them that are a monitor of ours (`RecordVirtual`): only the person's
    /// Stop (and the lock screen) closes them, never a configuration.
    virtuals: Mutex<HashSet<String>>,
    /// Sessions of ours closed by Mutter, by path, and when.
    closed: Mutex<HashMap<String, Instant>>,
    /// How many times the displays changed, and when last.
    changes: AtomicU64,
    changed_at: Mutex<Option<Instant>>,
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

    /// Stream `stream` of ours will say its node.
    pub fn await_node(&self, stream: &str) {
        self.awaited.lock().unwrap().insert(stream.to_owned());
    }

    pub fn node_said(&self, stream: &str, node: u32) {
        if !self.awaited.lock().unwrap().remove(stream) {
            return;
        }
        self.nodes.lock().unwrap().insert(stream.to_owned(), node);
        self.node_said.notify_all();
    }

    /// The node said for `stream`, waited for up to `within`.
    pub fn node_of(&self, stream: &str, within: Duration) -> Option<u32> {
        wait_for(&self.nodes, &self.node_said, stream, within)
    }

    /// Session `path` is Prostir's, showing display `shows` if it shows one.
    pub fn ours(&self, path: &str, shows: Option<&str>) {
        self.ours
            .lock()
            .unwrap()
            .insert(path.to_owned(), shows.map(str::to_owned));
    }

    /// Session `path` of ours is a monitor of ours (`RecordVirtual`).
    pub fn ours_virtual(&self, path: &str) {
        self.ours(path, None);
        self.virtuals.lock().unwrap().insert(path.to_owned());
    }

    /// Session `path` closed: news when it is one of ours that Prostir did not stop.
    pub fn session_closed(&self, path: &str) {
        if !self.ours.lock().unwrap().contains_key(path) {
            return;
        }
        debug!("GNOME: Mutter closed {path}");
        self.closed
            .lock()
            .unwrap()
            .insert(path.to_owned(), Instant::now());
    }

    /// Prostir stops session `path` itself: it is no longer one of ours, and its
    /// closing is no news.
    pub fn stopping(&self, path: &str) {
        self.forget(path);
    }

    pub fn monitors_changed(&self) {
        self.changes.fetch_add(1, Ordering::Relaxed);
        *self.changed_at.lock().unwrap() = Some(Instant::now());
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

    /// When the screen was last unlocked.
    pub fn unlocked_at(&self) -> Option<Instant> {
        *self.unlocked_at.lock().unwrap()
    }

    /// Why session `path` closed, as far as is known now; `locked_now` asks whether
    /// the screen is locked, where the signal did not say it yet; `still_there`
    /// whether all the displays given are still connected. Sessions Mutter closed
    /// while the screen was neither locked nor just unlocked were stopped by the
    /// person when every session of ours closed within [`LOCK_WITHIN`] and the
    /// displays they showed are still there: from then on every session counts as
    /// stopped. Else the session alone is gone.
    pub fn why_closed(
        &self,
        path: &str,
        locked_now: impl FnOnce() -> Option<bool>,
        still_there: impl FnOnce(&[String]) -> bool,
    ) -> Closed {
        let Some(at) = self.closed.lock().unwrap().get(path).copied() else {
            return Closed::No;
        };
        if self.stopped() {
            return Closed::Stopped;
        }
        if self.locked() {
            return Closed::Locked;
        }
        if locked_now() == Some(true) {
            self.set_locked(true);
            return Closed::Locked;
        }
        if at.elapsed() < LOCK_WITHIN {
            return Closed::NotYet;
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
        let shown: Option<Vec<String>> = {
            let ours = self.ours.lock().unwrap();
            let closed = self.closed.lock().unwrap();
            let times: Option<Vec<Instant>> = ours.keys().map(|s| closed.get(s).copied()).collect();
            let span = times.and_then(|t| t.iter().min().copied().zip(t.iter().max().copied()));
            let together = span.is_some_and(|(f, l)| l - f < LOCK_WITHIN);
            // Mutter 46 closes every `RecordMonitor` session when the displays are
            // configured, and says they changed: where all of ours are such (only
            // displays of the PC shown), that is no Stop. A Stop changes no display
            // unless a monitor of ours goes with it.
            let configured = span.is_some_and(|(f, l)| {
                let virtuals = self.virtuals.lock().unwrap();
                ours.keys().all(|s| !virtuals.contains(s))
                    && self
                        .changed_at
                        .lock()
                        .unwrap()
                        .is_some_and(|c| c + LOCK_WITHIN >= f && c <= l + LOCK_WITHIN)
            });
            if together && configured {
                info!("GNOME: Mutter closed {path} as the displays were configured");
                return Closed::Gone;
            }
            together.then(|| ours.values().flatten().cloned().collect())
        };
        match shown {
            Some(shown) if shown.is_empty() || still_there(&shown) => {
                if !self.stopped.swap(true, Ordering::Relaxed) {
                    info!("GNOME: the screen sharing was stopped on the PC");
                }
                Closed::Stopped
            }
            _ => {
                info!("GNOME: Mutter closed {path} alone");
                Closed::Gone
            }
        }
    }

    /// Whether a session of ours closed a moment ago and why is not known yet (see
    /// [`Events::why_closed`]): no new session then. One started meanwhile is not
    /// closed by the person's Stop, which would then look like each session's end
    /// alone. Closings of a lock that is over since are the lock's.
    pub fn deciding(&self) -> bool {
        self.deciding_for().is_some()
    }

    /// How long [`Events::deciding`] lasts yet, if it does.
    pub fn deciding_for(&self) -> Option<Duration> {
        let unlocked = *self.unlocked_at.lock().unwrap();
        self.closed
            .lock()
            .unwrap()
            .values()
            .filter(|at| unlocked.is_none_or(|u| u < **at))
            .map(|at| LOCK_WITHIN.saturating_sub(at.elapsed()))
            .filter(|left| !left.is_zero())
            .max()
    }

    /// Whether Mutter closed session `path` of ours (not forgotten yet).
    pub fn has_closed(&self, path: &str) -> bool {
        self.closed.lock().unwrap().contains_key(path)
    }

    /// The sessions of ours Mutter closed, whose closing is not forgotten yet.
    pub fn closings(&self) -> Vec<String> {
        self.closed.lock().unwrap().keys().cloned().collect()
    }

    /// Forgets session `path` (stopped, or made anew).
    pub fn forget(&self, path: &str) {
        self.ours.lock().unwrap().remove(path);
        self.virtuals.lock().unwrap().remove(path);
        self.closed.lock().unwrap().remove(path);
    }

    /// The person stopped Prostir's sessions on the PC.
    pub fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Relaxed)
    }

    /// Every closing heard so far, and the last unlock, as if [`LOCK_WITHIN`] ago.
    #[cfg(test)]
    pub fn age_closings(&self) {
        for at in self.closed.lock().unwrap().values_mut() {
            *at -= LOCK_WITHIN;
        }
        if let Some(at) = self.unlocked_at.lock().unwrap().as_mut() {
            *at -= LOCK_WITHIN;
        }
        if let Some(at) = self.changed_at.lock().unwrap().as_mut() {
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

    /// Every closing of `e` as if it were `ago` back.
    fn age(e: &Events, ago: Duration) {
        for at in e.closed.lock().unwrap().values_mut() {
            *at = Instant::now() - ago;
        }
    }

    const NEVER: fn(&[String]) -> bool = |_| panic!("no display to look for");

    #[test]
    fn a_node_said_before_it_is_asked_for_is_kept() {
        let e = Events::default();
        e.await_node("/s/1");
        e.node_said("/s/1", 41);
        assert_eq!(e.node_of("/s/1", Duration::ZERO), Some(41));
        assert_eq!(e.node_of("/s/1", Duration::ZERO), None, "taken once");
        assert_eq!(e.node_of("/s/2", Duration::from_millis(10)), None);
    }

    #[test]
    fn a_node_said_while_waiting_is_heard() {
        let e = Arc::new(Events::default());
        e.await_node("/s/1");
        let said = e.clone();
        let t = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            said.node_said("/s/1", 7);
        });
        assert_eq!(e.node_of("/s/1", Duration::from_secs(5)), Some(7));
        t.join().unwrap();
    }

    /// Other programs' streams and sessions are not kept.
    #[test]
    fn other_programs_are_not_heard() {
        let e = Events::default();
        e.node_said("/s/other", 9);
        assert!(e.nodes.lock().unwrap().is_empty());
        e.session_closed("/s/other");
        assert!(e.closed.lock().unwrap().is_empty());
        assert_eq!(e.why_closed("/s/other", || None, NEVER), Closed::No);
    }

    #[test]
    fn our_own_stop_is_no_news() {
        let e = Events::default();
        e.ours("/s/1", None);
        e.stopping("/s/1");
        e.session_closed("/s/1");
        assert_eq!(e.why_closed("/s/1", || None, NEVER), Closed::No);
        assert!(!e.stopped());
    }

    #[test]
    fn closed_while_locked_is_the_lock() {
        let e = Events::default();
        e.ours("/s/1", None);
        e.set_locked(true);
        e.session_closed("/s/1");
        assert_eq!(e.why_closed("/s/1", || None, NEVER), Closed::Locked);
        assert!(!e.stopped());
    }

    /// The lock said after the sessions closed: gnome-shell is asked, and a moment
    /// is waited for it.
    #[test]
    fn closed_before_the_lock_is_said() {
        let e = Events::default();
        e.ours("/s/1", None);
        e.session_closed("/s/1");
        assert_eq!(e.why_closed("/s/1", || Some(false), NEVER), Closed::NotYet);
        assert_eq!(e.why_closed("/s/1", || Some(true), NEVER), Closed::Locked);
        assert!(e.locked());
    }

    /// Every session of ours closed at once with the screen unlocked, the display
    /// shown still there: the person stopped it, and every session counts as stopped.
    #[test]
    fn all_closed_at_once_is_the_persons_stop() {
        let e = Events::default();
        e.ours("/s/1", None);
        e.ours("/s/2", Some("DP-1"));
        e.session_closed("/s/1");
        e.session_closed("/s/2");
        age(&e, LOCK_WITHIN);
        let asked = std::cell::RefCell::new(Vec::new());
        let there = |d: &[String]| {
            asked.borrow_mut().extend_from_slice(d);
            true
        };
        assert_eq!(e.why_closed("/s/1", || Some(false), there), Closed::Stopped);
        assert_eq!(*asked.borrow(), ["DP-1"]);
        assert!(e.stopped());
        assert_eq!(e.why_closed("/s/2", || Some(false), NEVER), Closed::Stopped);
    }

    /// A display of the PC unplugged closes its session alone: that output ends,
    /// the others go on.
    #[test]
    fn one_closed_alone_is_its_end() {
        let e = Events::default();
        e.ours("/s/1", None);
        e.ours("/s/2", Some("DP-1"));
        e.session_closed("/s/2");
        age(&e, LOCK_WITHIN);
        assert_eq!(e.why_closed("/s/2", || Some(false), NEVER), Closed::Gone);
        assert!(!e.stopped());
        assert_eq!(e.why_closed("/s/1", || Some(false), NEVER), Closed::No);
    }

    /// The only session a display's, closed with the display gone (unplugged): its
    /// end, no Stop.
    #[test]
    fn the_only_display_unplugged_is_no_stop() {
        let e = Events::default();
        e.ours("/s/1", Some("HDMI-A-1"));
        e.session_closed("/s/1");
        age(&e, LOCK_WITHIN);
        assert_eq!(
            e.why_closed("/s/1", || Some(false), |_| false),
            Closed::Gone
        );
        assert!(!e.stopped());
    }

    /// A closing a moment ago holds new sessions back until why is known; one of a
    /// lock that is over does not.
    #[test]
    fn a_fresh_closing_holds_new_sessions_back() {
        let e = Events::default();
        assert!(!e.deciding());
        e.ours("/s/1", None);
        e.session_closed("/s/1");
        assert!(e.deciding());
        age(&e, LOCK_WITHIN);
        assert!(!e.deciding());
        e.ours("/s/2", None);
        e.set_locked(true);
        e.session_closed("/s/2");
        e.set_locked(false);
        assert!(!e.deciding(), "the lock's, over");
    }

    /// Only displays of the PC shown, Mutter closes them all as the displays are
    /// configured (Mutter 46 does at each `ApplyMonitorsConfig`), saying they changed:
    /// each its own end (shown again), no Stop. Without the change, it is the Stop; and
    /// with a monitor of ours closed too, a change is no excuse.
    #[test]
    fn displays_closed_by_a_configuration_are_no_stop() {
        let configured = |virtual_too: bool, changed: bool| {
            let e = Events::default();
            e.ours("/s/1", Some("DP-1"));
            e.ours("/s/2", Some("HDMI-A-1"));
            if virtual_too {
                e.ours_virtual("/s/3");
                e.session_closed("/s/3");
            }
            e.session_closed("/s/1");
            e.session_closed("/s/2");
            if changed {
                e.monitors_changed();
            }
            e.age_closings();
            (e.why_closed("/s/1", || Some(false), |_| true), e.stopped())
        };
        assert_eq!(configured(false, true), (Closed::Gone, false));
        assert_eq!(configured(false, false), (Closed::Stopped, true));
        assert_eq!(configured(true, true), (Closed::Stopped, true));
    }

    /// Sessions closed far apart are no Stop either.
    #[test]
    fn closed_apart_is_no_stop() {
        let e = Events::default();
        e.ours("/s/1", None);
        e.ours("/s/2", None);
        e.session_closed("/s/1");
        age(&e, LOCK_WITHIN * 3);
        e.session_closed("/s/2");
        e.closed
            .lock()
            .unwrap()
            .insert("/s/2".into(), Instant::now() - LOCK_WITHIN);
        assert_eq!(e.why_closed("/s/2", || Some(false), NEVER), Closed::Gone);
        assert!(!e.stopped());
    }

    /// Closed by a lock that ended before it was looked at: still the lock's.
    #[test]
    fn closed_by_a_lock_already_over() {
        let e = Events::default();
        e.ours("/s/1", None);
        e.set_locked(true);
        e.session_closed("/s/1");
        e.set_locked(false);
        age(&e, LOCK_WITHIN);
        assert_eq!(e.why_closed("/s/1", || Some(false), NEVER), Closed::Locked);
        assert!(!e.stopped());
    }
}
