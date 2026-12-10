//! The GNOME desktop against a Mutter of the tests' own: monitors made, placed and
//! scaled, the lock screen, the panel's Stop.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use super::bus::{Cast, CursorMode, Mutter};
use super::config::{Config, Layout, Logical, Mode, Monitor, State, VIRTUAL_PRODUCT};
use super::events::{Events, LOCK_WITHIN};
use super::*;
use crate::platform::linux::pipewire::StreamEnd;
use crate::platform::{Cursor, OutputHealth};
use crate::screen::ScreenId;

/// Mutter as the tests have it: a display `DP-1` of 1920x1080, and the monitors made.
struct FakeMutter {
    state: Mutex<State>,
    /// Sessions: the monitor each made, or `shown CONNECTOR` for a display shown.
    sessions: Mutex<HashMap<String, Option<String>>>,
    next: AtomicU32,
    /// Monitors made appear (else the reader waits in vain).
    appear: AtomicBool,
    locked: AtomicBool,
    events: Arc<Events>,
    applied: AtomicU32,
    /// Sessions of `RecordMonitor`.
    recorded: Mutex<std::collections::HashSet<String>>,
    /// `RecordMonitor` fails while set.
    refuse_record: AtomicBool,
}

fn mode(w: i32, h: i32) -> Mode {
    Mode {
        id: format!("{w}x{h}@60.000"),
        w,
        h,
        refresh: 60.0,
        scales: config::scales_for(w as u32, h as u32)
            .into_iter()
            .map(|p| f64::from(p) / 100.0)
            .collect(),
        current: true,
        preferred: true,
    }
}

fn id(connector: &str, vendor: &str, product: &str, serial: &str) -> config::RawId {
    (
        connector.into(),
        vendor.into(),
        product.into(),
        serial.into(),
    )
}

impl FakeMutter {
    fn new() -> Arc<Self> {
        let dp = id("DP-1", "Dell Inc.", "DELL U2720Q", "ABC");
        Arc::new(Self {
            state: Mutex::new(State {
                serial: 1,
                monitors: vec![Monitor {
                    id: dp.clone(),
                    modes: vec![mode(1920, 1080)],
                    builtin: false,
                    name: Some("Dell 27\"".into()),
                    underscanning: None,
                    color_mode: Some(0),
                    for_lease: false,
                }],
                logical: vec![Logical {
                    x: 0,
                    y: 0,
                    scale: 1.0,
                    transform: 0,
                    primary: true,
                    monitors: vec![dp],
                }],
                layout: Layout::Logical,
                layout_settable: true,
                global_scale: false,
            }),
            sessions: Mutex::default(),
            next: AtomicU32::new(1),
            appear: AtomicBool::new(true),
            locked: AtomicBool::new(false),
            events: Arc::default(),
            applied: AtomicU32::new(0),
            recorded: Mutex::default(),
            refuse_record: AtomicBool::new(false),
        })
    }

    fn changed(&self, state: &mut State) {
        state.serial += 1;
        self.events.monitors_changed();
    }

    /// The session behind the monitor on `connector`.
    fn session_of(&self, connector: &str) -> String {
        self.sessions
            .lock()
            .unwrap()
            .iter()
            .find(|(_, m)| m.as_deref() == Some(connector))
            .map(|(s, _)| s.clone())
            .unwrap()
    }

    /// Mutter closes every session (the lock screen, the panel's Stop): their
    /// monitors go.
    fn close_all(&self) {
        let sessions: Vec<(String, Option<String>)> =
            self.sessions.lock().unwrap().drain().collect();
        let mut state = self.state.lock().unwrap();
        let mut changed = false;
        for (session, monitor) in sessions {
            if let Some(m) = monitor.filter(|m| !m.starts_with("shown ")) {
                state.monitors.retain(|x| x.connector() != m);
                state.logical.retain(|l| l.monitors[0].0 != m);
                changed = true;
            }
            self.events.session_closed(&session);
        }
        // The displays change only where a monitor of ours went.
        if changed {
            self.changed(&mut state);
        }
    }

    /// The displays configured (as `ApplyMonitorsConfig` does): Mutter 46 closes every
    /// `RecordMonitor` session (those of a display, and the second streams of
    /// monitors), and says the displays changed.
    fn configure(&self) {
        let recorded: Vec<String> = self
            .sessions
            .lock()
            .unwrap()
            .iter()
            .filter(|(s, _)| self.recorded.lock().unwrap().contains(*s))
            .map(|(s, _)| s.clone())
            .collect();
        for s in recorded {
            self.close(&s);
        }
        let mut state = self.state.lock().unwrap();
        self.changed(&mut state);
    }

    /// Mutter closes session `session` alone (Mutter 46 closes each `RecordMonitor`
    /// session when the displays are configured).
    fn close(&self, session: &str) {
        self.sessions.lock().unwrap().remove(session);
        self.events.session_closed(session);
    }

    /// Display `connector` unplugged: it goes, and Mutter closes the sessions that
    /// showed it.
    fn unplug(&self, connector: &str) {
        let mut state = self.state.lock().unwrap();
        state.monitors.retain(|m| m.connector() != connector);
        state.logical.retain(|l| l.monitors[0].0 != connector);
        if let Some(l) = state.logical.first_mut() {
            l.primary = true;
        }
        self.changed(&mut state);
        drop(state);
        let gone: Vec<String> = self
            .sessions
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, m)| m.as_deref() == Some(format!("shown {connector}").as_str()))
            .map(|(s, _)| s.clone())
            .collect();
        for s in gone {
            self.sessions.lock().unwrap().remove(&s);
            self.events.session_closed(&s);
        }
    }

    fn connectors(&self) -> Vec<String> {
        self.state
            .lock()
            .unwrap()
            .monitors
            .iter()
            .map(|m| m.connector().to_owned())
            .collect()
    }
}

impl Mutter for FakeMutter {
    fn state(&self) -> Result<State> {
        Ok(self.state.lock().unwrap().clone())
    }

    fn apply(&self, c: &Config) -> Result<()> {
        let mut state = self.state.lock().unwrap();
        if c.serial != state.serial {
            bail!("stale serial");
        }
        let monitors = state.monitors.clone();
        assert_eq!(
            c.logical.len(),
            state.logical.len(),
            "a monitor left out of the configuration"
        );
        state.logical = c
            .logical
            .iter()
            .map(|l| Logical {
                x: l.0,
                y: l.1,
                scale: l.2,
                transform: l.3,
                primary: l.4,
                monitors: l
                    .5
                    .iter()
                    .map(|m| {
                        monitors
                            .iter()
                            .find(|x| x.connector() == m.0)
                            .unwrap()
                            .id
                            .clone()
                    })
                    .collect(),
            })
            .collect();
        self.applied.fetch_add(1, Ordering::Relaxed);
        self.changed(&mut state);
        Ok(())
    }

    fn record_virtual(&self, _: CursorMode) -> Result<Cast> {
        if self.locked.load(Ordering::Relaxed) {
            bail!("Session creation inhibited");
        }
        let n = self.next.fetch_add(1, Ordering::Relaxed);
        let session = format!("/s/{n}");
        self.sessions.lock().unwrap().insert(session.clone(), None);
        Ok(Cast { session, node: n })
    }

    fn record_monitor(&self, connector: &str, _: CursorMode) -> Result<Cast> {
        if self.state.lock().unwrap().monitor(connector).is_none() {
            bail!("Unknown monitor");
        }
        if self.refuse_record.load(Ordering::Relaxed) {
            bail!("Failed to record monitor");
        }
        let n = self.next.fetch_add(1, Ordering::Relaxed);
        let session = format!("/s/{n}");
        self.recorded.lock().unwrap().insert(session.clone());
        // A monitor of ours stays when such a session stops; a display is not ours.
        let shows = (!connector.starts_with("Meta-")).then(|| connector.to_owned());
        self.sessions
            .lock()
            .unwrap()
            .insert(session.clone(), shows.map(|c| format!("shown {c}")));
        Ok(Cast { session, node: n })
    }

    fn stop(&self, session: &str) {
        self.events.stopping(session);
        let Some(monitor) = self.sessions.lock().unwrap().remove(session) else {
            return;
        };
        self.events.session_closed(session);
        if let Some(m) = monitor.filter(|m| !m.starts_with("shown ")) {
            let mut state = self.state.lock().unwrap();
            state.monitors.retain(|x| x.connector() != m);
            state.logical.retain(|l| l.monitors[0].0 != m);
            self.changed(&mut state);
        }
    }

    /// The monitor shows up at the size read, to the right of the others.
    fn hold(&self, node: u32, w: u32, h: u32) -> Result<Box<dyn Send>> {
        if !self.appear.load(Ordering::Relaxed) {
            return Ok(Box::new(()));
        }
        let mut state = self.state.lock().unwrap();
        let connector = format!("Meta-{node}");
        let m = id(
            &connector,
            "MetaVendor",
            VIRTUAL_PRODUCT,
            &format!("0x{node:06x}"),
        );
        let right = state
            .logical
            .iter()
            .map(|l| l.x + state.size_of(l).0)
            .max()
            .unwrap_or(0);
        state.monitors.push(Monitor {
            id: m.clone(),
            modes: vec![mode(w as i32, h as i32)],
            builtin: false,
            name: Some("MetaVendor".into()),
            underscanning: None,
            color_mode: Some(0),
            for_lease: false,
        });
        state.logical.push(Logical {
            x: right,
            y: 0,
            scale: 1.0,
            transform: 0,
            primary: false,
            monitors: vec![m],
        });
        self.changed(&mut state);
        drop(state);
        let mut sessions = self.sessions.lock().unwrap();
        let session = format!("/s/{node}");
        sessions.insert(session, Some(connector));
        Ok(Box::new(()))
    }

    fn locked_now(&self) -> Option<bool> {
        Some(self.locked.load(Ordering::Relaxed))
    }

    fn events(&self) -> &Arc<Events> {
        &self.events
    }
}

fn gnome(mutter: &Arc<FakeMutter>) -> Gnome {
    Gnome::with(mutter.clone(), None, GpuDevices::default()).unwrap()
}

fn spec(number: u32, w: u32, h: u32, scale: u16) -> VirtualSpec {
    VirtualSpec {
        id: ScreenId::saved(number),
        number,
        w,
        h,
        scale,
        refresh: 60,
    }
}

#[test]
fn a_monitor_is_made_and_listed_under_its_own_name() {
    let mutter = FakeMutter::new();
    let mut g = gnome(&mutter);
    assert_eq!(g.caps().name, "GNOME");
    let out = g.make(&spec(1, 2560, 1440, 100)).unwrap();
    assert_eq!(out.key().as_str(), "Prostir-1");
    assert_eq!(out.health(), OutputHealth::Live);
    let outputs = g.outputs();
    let ours = outputs[out.key()];
    assert!(ours.is_virtual && ours.enabled);
    assert_eq!((ours.x, ours.y, ours.w, ours.h), (1920, 0, 2560, 1440));
    assert!(!outputs["DP-1"].is_virtual);
    assert!(!outputs.contains_key("Meta-1"), "known by our name only");
    let physical = g.physical();
    assert_eq!(physical.len(), 1);
    assert_eq!(physical[0].label, "Dell 27\"");
    assert!(physical[0].default);
    // Dropped, its session stops and Mutter takes the monitor away.
    drop(out);
    assert_eq!(mutter.connectors(), ["DP-1"]);
}

#[test]
fn a_monitor_is_made_at_its_scale() {
    let mutter = FakeMutter::new();
    let mut g = gnome(&mutter);
    let out = g.make(&spec(2, 2560, 1440, 125)).unwrap();
    let ours = g.outputs()[out.key()];
    assert_eq!((ours.w, ours.h), (2048, 1152));
    assert_eq!(out.desk_scale(), Some(125));
    // 150 % is no scale Mutter gives 2560x1440.
    assert!(g.make(&spec(3, 2560, 1440, 150)).is_err());
    assert_eq!(
        g.scales_for(2560, 1440),
        Scales::Steps(vec![100, 125, 200, 250])
    );
}

#[test]
fn a_monitor_that_never_shows_up_is_not_left_behind() {
    let mutter = FakeMutter::new();
    mutter.appear.store(false, Ordering::Relaxed);
    let mut g = gnome(&mutter);
    assert!(g.make(&spec(1, 1920, 1080, 100)).is_err());
    assert!(
        mutter.sessions.lock().unwrap().is_empty(),
        "its session stopped"
    );
}

#[test]
fn outputs_are_placed_with_the_primary() {
    let mutter = FakeMutter::new();
    let mut g = gnome(&mutter);
    let out = g.make(&spec(1, 2560, 1440, 100)).unwrap();
    let key = out.key().clone();
    let plan = DeskPlan {
        positions: vec![(key.clone(), 0, 0), (OutputKey::new("DP-1"), 2560, 360)],
        primary: Some(key.clone()),
        scales: vec![],
    };
    g.place(&plan, &g.outputs()).unwrap();
    let outputs = g.outputs();
    assert_eq!((outputs[&key].x, outputs[&key].priority), (0, Some(1)));
    assert_eq!((outputs["DP-1"].x, outputs["DP-1"].y), (2560, 360));
    // Placed again as it is: nothing is sent.
    let applied = mutter.applied.load(Ordering::Relaxed);
    g.place(&plan, &g.outputs()).unwrap();
    assert_eq!(mutter.applied.load(Ordering::Relaxed), applied);
    // A scale in place, and the places for the new size.
    let plan = DeskPlan {
        positions: vec![(key.clone(), 0, 0), (OutputKey::new("DP-1"), 2048, 0)],
        primary: Some(key.clone()),
        scales: vec![(key.clone(), 125)],
    };
    g.place(&plan, &g.outputs()).unwrap();
    assert_eq!(out.desk_scale(), Some(125));
    // Not touching: refused before Mutter is asked.
    let apart = DeskPlan {
        positions: vec![(key, 0, 0), (OutputKey::new("DP-1"), 5000, 0)],
        ..DeskPlan::default()
    };
    assert!(g.place(&apart, &g.outputs()).is_err());
}

#[test]
fn the_primary_is_kept_ours() {
    let mutter = FakeMutter::new();
    let mut g = gnome(&mutter);
    let out = g.make(&spec(1, 1920, 1080, 100)).unwrap();
    out.make_primary();
    assert_eq!(g.outputs()[out.key()].priority, Some(1));
    // Mutter gives it back to the display.
    {
        let mut state = mutter.state.lock().unwrap();
        for l in &mut state.logical {
            l.primary = l.monitors[0].0 == "DP-1";
        }
        mutter.changed(&mut state);
    }
    g.primary_looked = (0, None);
    g.keep_primary(out.key());
    assert_eq!(g.outputs()[out.key()].priority, Some(1));
}

/// The lock screen closes the streams: the output is paused (locked), no new monitor
/// is made; unlocked, it is made again under the same name, back in its place.
#[test]
fn the_lock_screen_pauses_and_the_monitor_comes_back() {
    let mutter = FakeMutter::new();
    let mut g = gnome(&mutter);
    let out = g.make(&spec(1, 2560, 1440, 100)).unwrap();
    let key = out.key().clone();
    let plan = DeskPlan {
        positions: vec![(key.clone(), 0, 0), (OutputKey::new("DP-1"), 2560, 0)],
        primary: Some(key.clone()),
        scales: vec![],
    };
    g.place(&plan, &g.outputs()).unwrap();
    let before = mutter.connectors();

    mutter.locked.store(true, Ordering::Relaxed);
    mutter.events.set_locked(true);
    mutter.close_all();
    assert!(matches!(
        out.health(),
        OutputHealth::Paused { error, .. } if error == prostir_proto::state::ErrorCode::LOCKED
    ));
    let Err(refused) = g.make(&spec(2, 1920, 1080, 100)) else {
        panic!("made while locked");
    };
    assert_eq!(
        crate::errors::code_of(&refused),
        prostir_proto::state::ErrorCode::LOCKED
    );
    assert!(!g.stopped_on_pc());

    assert!(!g.outputs().contains_key(&key), "gone while locked");

    mutter.locked.store(false, Ordering::Relaxed);
    mutter.events.set_locked(false);
    assert_eq!(out.health(), OutputHealth::Live);
    assert_ne!(mutter.connectors(), before, "a new monitor");
    let outputs = g.outputs();
    assert_eq!((outputs[&key].x, outputs[&key].priority), (0, Some(1)));
    assert_eq!(outputs["DP-1"].x, 2560);
    drop(out);
    assert_eq!(mutter.connectors(), ["DP-1"]);
}

/// The panel's Stop: the streams closed without a lock. A moment later the output
/// is closed, the desktop says the person stopped it, and nothing new is made.
#[test]
fn the_panels_stop_ends_it() {
    let mutter = FakeMutter::new();
    let mut g = gnome(&mutter);
    let out = g.make(&spec(1, 1920, 1080, 100)).unwrap();
    let shown = g.show(&OutputKey::new("DP-1")).unwrap();
    mutter.close_all();
    assert!(
        matches!(out.health(), OutputHealth::Paused { .. }),
        "a lock may still be said: nothing is made anew meanwhile"
    );
    mutter.events.age_closings();
    assert_eq!(out.health(), OutputHealth::Closed);
    assert!(g.stopped_on_pc(), "DP-1, shown, is still there");
    assert_eq!(shown.health(), OutputHealth::Closed);
    assert!(g.make(&spec(2, 1920, 1080, 100)).is_err());
}

/// Whether `e` says "not yet": asked again after a while (up to [`LOCK_WITHIN`]).
fn not_yet(e: &anyhow::Error) -> bool {
    e.downcast_ref::<NotYet>()
        .is_some_and(|n| n.0 > Duration::ZERO && n.0 <= LOCK_WITHIN)
}

/// The panel's Stop: a monitor asked for while why the streams closed is not known
/// yet is not made yet, at once (the core goes on with the other outputs, never
/// waiting here); once that is known, it is refused as stopped. No session is started
/// meanwhile (it would not close with the others, and the Stop would look like each
/// stream's end alone).
#[test]
fn a_monitor_asked_for_during_the_stop_is_not_made_yet_then_refused() {
    let mutter = FakeMutter::new();
    let mut g = gnome(&mutter);
    let out = g.make(&spec(1, 1920, 1080, 100)).unwrap();
    mutter.close_all();
    let asked = Instant::now();
    let Err(later) = g.make(&spec(2, 1920, 1080, 100)) else {
        panic!("made during the Stop");
    };
    assert!(asked.elapsed() < LOCK_WITHIN / 4, "{:?}", asked.elapsed());
    assert!(not_yet(&later), "{later:#}");
    let Err(later) = g.show(&OutputKey::new("DP-1")) else {
        panic!("shown during the Stop");
    };
    assert!(not_yet(&later), "{later:#}");
    assert!(
        mutter.sessions.lock().unwrap().is_empty(),
        "no session started"
    );
    mutter.events.age_closings();
    let Err(refused) = g.make(&spec(2, 1920, 1080, 100)) else {
        panic!("made after the Stop");
    };
    assert!(!not_yet(&refused));
    assert!(format!("{refused:#}").contains("stopped"), "{refused:#}");
    assert!(g.stopped_on_pc(), "told apart before answering");
    assert!(g.show(&OutputKey::new("DP-1")).is_err());
    assert!(mutter.sessions.lock().unwrap().is_empty());
    assert_eq!(out.health(), OutputHealth::Closed);
}

/// A shown display unplugged: a monitor asked for meanwhile is not made yet, until
/// that is told apart from the panel's Stop; then it is.
#[test]
fn a_monitor_asked_for_after_an_unplug_is_made_a_moment_later() {
    let mutter = FakeMutter::new();
    let mut g = gnome(&mutter);
    let out = g.make(&spec(1, 1920, 1080, 100)).unwrap();
    let shown = g.show(&OutputKey::new("DP-1")).unwrap();
    mutter.unplug("DP-1");
    let asked = Instant::now();
    let Err(later) = g.make(&spec(2, 1920, 1080, 100)) else {
        panic!("made while a closing is told apart");
    };
    assert!(asked.elapsed() < LOCK_WITHIN / 4, "{:?}", asked.elapsed());
    assert!(not_yet(&later), "{later:#}");
    mutter.events.age_closings();
    let made = g.make(&spec(2, 1920, 1080, 100)).unwrap();
    assert!(!g.stopped_on_pc());
    assert_eq!(shown.health(), OutputHealth::Closed);
    assert_eq!(out.health(), OutputHealth::Live);
    assert_eq!(made.health(), OutputHealth::Live);
}

/// A display shown with the pointer apart wants a second stream: asked for while a
/// closing is told apart, it waits (the output paused, the stream not made), and is
/// fed once that is over.
#[test]
fn a_second_stream_waits_while_a_closing_is_told_apart() {
    let mutter = FakeMutter::new();
    let g = gnome(&mutter);
    let cast = mutter.record_monitor("DP-1", CursorMode::Embedded).unwrap();
    let mut out = GnomeOutput::new(
        OutputKey::new("DP-1"),
        Made::Display,
        cast,
        "DP-1".into(),
        &g,
    );
    // Another stream of ours closed a moment ago, why not known yet.
    mutter.events.ours("/s/other", None);
    mutter.events.session_closed("/s/other");
    out.set_cursor_apart(true);
    let sessions = mutter.sessions.lock().unwrap().len();
    {
        let mut live = out.live.borrow_mut();
        out.feed(&mut live).unwrap();
        assert!(live.other_due && live.other.is_none());
    }
    assert_eq!(out.source().cursor, Cursor::Separate);
    assert!(matches!(
        out.health(),
        OutputHealth::Paused { error, .. } if error == prostir_proto::state::ErrorCode::OTHER
    ));
    assert_eq!(mutter.sessions.lock().unwrap().len(), sessions);
    mutter.events.age_closings();
    assert_eq!(out.health(), OutputHealth::Live);
    assert!(!out.live.borrow().other_due, "fed once it is over");
    assert!(!g.stopped_on_pc());
}

/// After the lock screen, a display not yet shown again waits while the panel's
/// Stop closes the others: shown again meanwhile, its session would make the Stop
/// look like their end alone.
#[test]
fn an_output_lost_to_the_lock_waits_while_a_closing_is_told_apart() {
    let mutter = FakeMutter::new();
    let mut g = gnome(&mutter);
    let out = g.make(&spec(1, 1920, 1080, 100)).unwrap();
    let shown = g.show(&OutputKey::new("DP-1")).unwrap();
    mutter.locked.store(true, Ordering::Relaxed);
    mutter.events.set_locked(true);
    mutter.close_all();
    assert!(matches!(out.health(), OutputHealth::Paused { .. }));
    assert!(matches!(shown.health(), OutputHealth::Paused { .. }));
    mutter.locked.store(false, Ordering::Relaxed);
    mutter.events.set_locked(false);
    assert_eq!(out.health(), OutputHealth::Live);
    // The person stops it before the display is shown again.
    mutter.close_all();
    assert!(matches!(shown.health(), OutputHealth::Paused { .. }));
    assert!(
        mutter.sessions.lock().unwrap().is_empty(),
        "not shown again"
    );
    mutter.events.age_closings();
    assert_eq!(out.health(), OutputHealth::Closed);
    assert!(g.stopped_on_pc());
    assert_eq!(shown.health(), OutputHealth::Closed);
}

/// A monitor of ours as `make` makes it, its stream's end at hand.
fn monitor(g: &Gnome, number: u32) -> (GnomeOutput, StreamEnd) {
    let key = OutputKey::new(format!("Prostir-{number}"));
    let made = Made::Monitor {
        w: 1920,
        h: 1080,
        scale: 100,
    };
    let (cast, connector) = make_monitor(&*g.mutter, &g.book, made, &key).unwrap();
    let out = GnomeOutput::new(key, made, cast, connector, g);
    let end = StreamEnd::default();
    out.live.borrow_mut().end = end.clone();
    (out, end)
}

/// Its stream ended (its encoder broke as the source's) before Mutter said it closed
/// the session: the output is paused, not made anew, until why is known; the panel's
/// Stop then ends it.
#[test]
fn a_stream_ended_before_mutter_says_why_waits() {
    let mutter = FakeMutter::new();
    let g = gnome(&mutter);
    let (out, end) = monitor(&g, 1);
    end.ended(true);
    assert!(matches!(
        out.health(),
        OutputHealth::Paused { error, .. } if error == prostir_proto::state::ErrorCode::OTHER
    ));
    mutter.close_all();
    assert!(matches!(out.health(), OutputHealth::Paused { .. }));
    mutter.events.age_closings();
    assert_eq!(out.health(), OutputHealth::Closed);
    assert!(g.stopped_on_pc());
}

/// Its stream broke (an error on its encoder's bus) with no word from Mutter a while
/// after: it goes on (its encoder starts over on the stream).
#[test]
fn a_stream_ended_without_mutters_word_goes_on() {
    let mutter = FakeMutter::new();
    let g = gnome(&mutter);
    let (out, end) = monitor(&g, 1);
    end.set_at(Instant::now() - LOCK_WITHIN, true);
    assert_eq!(out.health(), OutputHealth::Live);
}

/// Its stream ended quietly (Mutter disconnected it: nothing on the encoder's bus, no
/// `Closed`): paused a moment as any end, then closed, so the core makes it again
/// instead of the headset keeping its last picture for ever. A display of the PC too.
#[test]
fn a_stream_ended_quietly_without_mutters_word_closes() {
    let mutter = FakeMutter::new();
    let g = gnome(&mutter);
    let (out, end) = monitor(&g, 1);
    end.ended(false);
    assert!(matches!(out.health(), OutputHealth::Paused { .. }));
    end.set_at(Instant::now() - LOCK_WITHIN, false);
    assert_eq!(out.health(), OutputHealth::Closed);
    let cast = mutter.record_monitor("DP-1", CursorMode::Embedded).unwrap();
    let shown = GnomeOutput::new(
        OutputKey::new("DP-1"),
        Made::Display,
        cast,
        "DP-1".into(),
        &g,
    );
    shown
        .live
        .borrow_mut()
        .end
        .set_at(Instant::now() - LOCK_WITHIN, false);
    assert_eq!(shown.health(), OutputHealth::Closed);
    assert!(!g.stopped_on_pc());
}

/// A display of the PC unplugged while shown: Mutter closes its session alone. Its
/// output ends; nothing else does.
#[test]
fn a_shown_display_unplugged_is_no_stop() {
    let mutter = FakeMutter::new();
    let mut g = gnome(&mutter);
    let out = g.make(&spec(1, 1920, 1080, 100)).unwrap();
    let shown = g.show(&OutputKey::new("DP-1")).unwrap();
    mutter.unplug("DP-1");
    mutter.events.age_closings();
    assert_eq!(shown.health(), OutputHealth::Closed);
    assert_eq!(out.health(), OutputHealth::Live);
    assert!(!g.stopped_on_pc());
    assert!(g.make(&spec(2, 1920, 1080, 100)).is_ok());
}

/// Mutter 46 closes every `RecordMonitor` session when the displays are configured (as
/// a layout placed does): a display of the PC shown, still there, is streamed again
/// once that is told apart from a Stop, not closed (its going would lay the desktop out
/// again, which would close it again); the monitors of ours go on. Unplugged, it is
/// closed.
#[test]
fn a_display_closed_by_a_configuration_is_streamed_again() {
    let mutter = FakeMutter::new();
    let mut g = gnome(&mutter);
    let out = g.make(&spec(1, 1920, 1080, 100)).unwrap();
    let shown = g.show(&OutputKey::new("DP-1")).unwrap();
    let before = mutter.session_of("shown DP-1");
    mutter.close(&before);
    assert!(matches!(shown.health(), OutputHealth::Paused { .. }));
    mutter.events.age_closings();
    assert_eq!(shown.health(), OutputHealth::Live);
    let again = mutter.session_of("shown DP-1");
    assert_ne!(again, before, "a new session");
    assert_eq!(shown.health(), OutputHealth::Live);
    assert_eq!(out.health(), OutputHealth::Live);
    assert!(!g.stopped_on_pc());
    mutter.unplug("DP-1");
    mutter.events.age_closings();
    assert_eq!(shown.health(), OutputHealth::Closed);
    assert_eq!(out.health(), OutputHealth::Live);
}

/// Only displays of the PC shown, Mutter 46 closes all of ours as the displays are
/// configured (a layout placed): no Stop, each display is streamed again.
#[test]
fn displays_alone_closed_by_a_configuration_are_streamed_again() {
    let mutter = FakeMutter::new();
    let mut g = gnome(&mutter);
    let shown = g.show(&OutputKey::new("DP-1")).unwrap();
    let before = mutter.session_of("shown DP-1");
    mutter.configure();
    assert!(matches!(shown.health(), OutputHealth::Paused { .. }));
    mutter.events.age_closings();
    assert_eq!(shown.health(), OutputHealth::Live);
    assert!(!g.stopped_on_pc());
    assert_ne!(mutter.session_of("shown DP-1"), before);
    // The panel's Stop changes no display: it is the Stop.
    mutter.close_all();
    mutter.events.age_closings();
    assert_eq!(shown.health(), OutputHealth::Closed);
    assert!(g.stopped_on_pc());
}

/// A monitor of ours whose second stream (`RecordMonitor`, the pointer the other way)
/// Mutter closed as the displays were configured: the monitor goes on, the second
/// stream is let go (made anew as its encoder is fed).
#[test]
fn a_monitors_second_stream_closed_by_a_configuration_goes_on() {
    let mutter = FakeMutter::new();
    let g = gnome(&mutter);
    let (out, _) = monitor(&g, 1);
    let connector = out.live.borrow().connector.clone();
    let other = mutter
        .record_monitor(&connector, CursorMode::Embedded)
        .unwrap();
    out.own(&other, &connector, false);
    out.live.borrow_mut().other = Some(other.clone());
    mutter.configure();
    assert!(matches!(out.health(), OutputHealth::Paused { .. }));
    mutter.events.age_closings();
    assert_eq!(out.health(), OutputHealth::Live);
    assert!(out.live.borrow().other.is_none());
    assert!(!mutter.events.has_closed(&other.session));
    assert!(
        mutter.connectors().contains(&connector),
        "the monitor stays"
    );
    assert!(!g.stopped_on_pc());
}

/// A display closed alone that cannot be streamed again: closed, and still closed at
/// every look after (the core may look more than once before it lets it go).
#[test]
fn a_display_not_streamed_again_stays_closed() {
    let mutter = FakeMutter::new();
    let mut g = gnome(&mutter);
    let _out = g.make(&spec(1, 1920, 1080, 100)).unwrap();
    let shown = g.show(&OutputKey::new("DP-1")).unwrap();
    mutter.refuse_record.store(true, Ordering::Relaxed);
    mutter.configure();
    mutter.events.age_closings();
    assert_eq!(shown.health(), OutputHealth::Closed);
    assert_eq!(shown.health(), OutputHealth::Closed, "again");
    assert!(!g.stopped_on_pc());
}

/// The only session a shown display's, the display unplugged: all of ours closed at
/// once, but the display is gone: no Stop.
#[test]
fn the_only_display_unplugged_is_no_stop() {
    let mutter = FakeMutter::new();
    let mut g = gnome(&mutter);
    let shown = g.show(&OutputKey::new("DP-1")).unwrap();
    mutter.unplug("DP-1");
    mutter.events.age_closings();
    assert_eq!(shown.health(), OutputHealth::Closed);
    assert!(!g.stopped_on_pc());
}

/// A display of the PC shown, unplugged while the screen is locked: once it is
/// unlocked, its output is closed at once, not after the 30 s of trying again.
#[test]
fn a_display_unplugged_while_locked_closes_on_unlock() {
    let mutter = FakeMutter::new();
    let mut g = gnome(&mutter);
    let shown = g.show(&OutputKey::new("DP-1")).unwrap();
    mutter.locked.store(true, Ordering::Relaxed);
    mutter.events.set_locked(true);
    mutter.close_all();
    assert!(matches!(
        shown.health(),
        OutputHealth::Paused { error, .. } if error == prostir_proto::state::ErrorCode::LOCKED
    ));
    mutter.unplug("DP-1");
    mutter.locked.store(false, Ordering::Relaxed);
    mutter.events.set_locked(false);
    assert_eq!(shown.health(), OutputHealth::Closed);
    assert!(!g.stopped_on_pc());
}

/// Made again after the lock screen is given up on 30 s from the unlock, however long
/// the lock lasted.
#[test]
fn giving_up_counts_from_the_unlock() {
    let now = Instant::now();
    let lost = now - Duration::from_secs(600);
    assert!(!given_up(lost, Some(now - Duration::from_secs(5)), now));
    assert!(given_up(lost, Some(now - REMAKE_GIVE_UP), now));
    assert!(given_up(lost, None, now), "unlocked before it was lost");
    assert!(!given_up(now, Some(lost), now));
}

/// Another program read our monitor's stream at another size: Mutter resized it.
#[test]
fn a_monitor_resized_by_another_reader() {
    let mutter = FakeMutter::new();
    let mut g = gnome(&mutter);
    let out = g.make(&spec(1, 1920, 1080, 100)).unwrap();
    let connector = mutter.connectors().pop().unwrap();
    {
        let mut state = mutter.state.lock().unwrap();
        let m = state
            .monitors
            .iter_mut()
            .find(|m| m.connector() == connector)
            .unwrap();
        m.modes = vec![mode(1280, 720)];
        mutter.changed(&mut state);
    }
    assert_eq!(out.health(), OutputHealth::Resized { w: 1280, h: 720 });
    assert!(mutter.session_of(&connector).starts_with("/s/"));
}

/// A display of the PC is streamed as it is, by its connector.
#[test]
fn a_display_of_the_pc_is_shown() {
    let mutter = FakeMutter::new();
    let mut g = gnome(&mutter);
    let out = g.show(&OutputKey::new("DP-1")).unwrap();
    assert_eq!(out.key().as_str(), "DP-1");
    assert_eq!(out.health(), OutputHealth::Live);
    assert!(g.show(&OutputKey::new("HDMI-9")).is_err());
}
