// The Windows platform is a skeleton (`platform/windows`): its desktop, sound, local
// API and sockets' watcher do nothing yet, so much of the core that only they reach
// is unused there. Each part that lands on Windows makes more of it used; once all
// have, this goes.
#![cfg_attr(
    windows,
    expect(
        dead_code,
        reason = "the Windows platform is a skeleton that reaches little of the core yet"
    )
)]
#[cfg(test)]
mod alloc_count;
mod allow_input;
mod api;
mod brain;
mod cli;
mod control;
mod ctl;
mod cursor;
mod deskside;
mod displays;
mod door;
mod encoder;
mod errors;
mod events;
mod find;
mod i18n;
mod input;
mod journal;
mod keyframes;
#[cfg(test)]
mod latency_bench;
mod layout;
mod listen;
mod local;
mod locks;
mod login;
mod mcp;
mod outbox;
mod pacing;
mod pairing;
mod panic_log;
mod platform;
mod priority;
mod publish;
mod requests;
mod router;
mod screen;
mod session;
mod sessions;
mod starved;
mod stats;
mod store;
mod too_big;
mod usage;
mod wake;
mod worker;

use std::collections::{BTreeMap, VecDeque};
use std::io::ErrorKind;
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use log::{error, info, warn};
use prostir_proto::request::{Asked, Command};
use prostir_proto::state::ErrorCode;
use prostir_proto::{ClientMsg, Codec, HostMsg, PcGoodbye};

use brain::{Admit, LastEnded, Phase};
use cli::{Args, Cli, CodecArg, Sub};
use control::Control;
use displays::Displays;
use events::{Accepted, Event, EventSink, SessionId};
use platform::MonitorSpec;
use platform::sound::SoundEvent;
use platform::{TrayCommand, TrayStatus, tray};
use screen::ScreenId;
use session::{Closing, Session, Standing, TrayLine};
use store::Store;

/// Keeps the set and its rows as they are now (`chosen`: the headset changed which
/// monitors there are).
pub fn keep_screens(store: &mut Store, displays: &Displays, chosen: bool) {
    if let Some(set) = displays.saved_screens() {
        store.set_screens(set, chosen);
    }
}

/// While a Quest on USB waits for its `adb reverse`, or a worker puts things back, how
/// often the program looks whether it may leave.
const LOOK_AGAIN: Duration = Duration::from_secs(2);

/// Taken off for this long (awake: it may be put on again soon), the headset counts
/// as gone.
const TAKEN_OFF_GRACE: Duration = Duration::from_secs(5);
/// Asleep for this long (it said `Asleep`: its power button), the headset counts as
/// gone: about a second, so a tap that wakes it again at once keeps the session.
const ASLEEP_GRACE: Duration = Duration::from_secs(1);

/// Events handled one after the other before the next pass of the control loop, at
/// most for this long: what a pass costs never adds up behind a stream of small
/// messages (the microphone sends a hundred a second), and the clocks still run.
const TAKE_AT_ONCE: Duration = Duration::from_millis(50);
/// A pass of the control loop that takes this long is written in the log: the headset
/// waits for it.
const BUSY: Duration = Duration::from_millis(150);

/// The control loop: the one owner of the PC's state (settings, the monitors, the
/// sessions), acting on the events every other thread sends and on its own deadlines.
struct Brain {
    /// How long the monitors stay after the last headset leaves.
    linger: Duration,
    /// Make the middle monitor the desktop's primary one.
    set_primary: bool,
    store: Store,
    control: Control,
    /// For the sessions' readers.
    events: EventSink,
    displays: Option<Displays>,
    /// The sessions, by the headset's key: one each, at most `brain::max_headsets()`.
    sessions: BTreeMap<[u8; 32], Session>,
    /// Which headsets' sessions have the jobs only one can have (see `brain::roles`).
    roles: brain::Roles<[u8; 32]>,
    /// The order the headsets with a session first connected in.
    arrivals: brain::Arrivals<[u8; 32]>,
    /// Sessions that said goodbye, until their headset closes or their moment ends.
    closing: Vec<Closing>,
    phase: Phase,
    last_id: SessionId,
    /// The output that has the mouse, as last looked at.
    focus: Option<ScreenId>,
    quit: bool,
    /// The local API: where the state, events and replies go out.
    api: api::Outlet,
    /// The state as last sent out, and its revision.
    shown: Option<Arc<api::State>>,
    revision: u32,
    /// Replies of the local API that go out after this pass's state.
    answers: api::Answers,
    /// Whether each headset is worn, as last told on the local API.
    worn_told: BTreeMap<[u8; 32], bool>,
    /// The pairing window, the headsets nearby, the settings window, and when the
    /// program leaves (see `door`).
    door: door::Door,
    /// The connections being set up, and accepting them.
    listening: listen::Listening,
    /// Who pairs and who waits, the wrong codes, the code shown, where a code typed in
    /// the settings window goes (see `pairing::PairingDesk`).
    pairing: pairing::PairingDesk,
    /// The settings window typed a code a headset shows: answered once the pairing
    /// attempt ends.
    code_reply: Option<api::Reply>,
    /// Screenshots asked for on the local API, waiting for the desktop's worker.
    shots: local::Shots,
    /// The person asked Prostir to quit (the tray, the local API), not a signal.
    quit_asked: bool,
    /// A signal asked Prostir to quit (the desktop session ending, `kill`).
    quit_signaled: bool,
    /// Connections whose session opens once the desktop's worker connected.
    waiting_desk: Vec<Accepted>,
    /// The desktop did not respond for too long: the program ends with an error.
    desk_gave_up: bool,
    /// Why the desktop cannot be used and what to do about it (see
    /// [`platform::Unusable`]), in the PC's language, from the last try to connect that
    /// failed so, until one succeeds.
    desk_unusable: Option<String>,
    /// Desktop workers let go, until each is gone (see `deskside.rs`).
    retiring: Vec<worker::Retired>,
    /// The PC's Wi-Fi, as found when a headset last connected over the network.
    wifi: Option<api::Wifi>,
    /// How the monitors stood in the main headset's arrangement when it last left (it
    /// said so before), shown with `live` false until another headset says its own.
    kept_scene: Option<api::Scene>,
    /// How the scenes of the main headsets are numbered in the local API, so that `seq`
    /// never goes back (see `local::SceneEpoch`).
    scene_epoch: local::SceneEpoch,
    /// The headsets asked for the input right while Prostir runs (see `allow_input`).
    input_asks: allow_input::Asks,
    /// How the person at the PC is asked (see `allow_input`).
    input_question: allow_input::InputQuestion,
}

impl Brain {
    /// A control loop with no session and no monitors, from what is made apart from it
    /// (the files, the tray, the listening socket, the local API's outlet).
    #[expect(
        clippy::too_many_arguments,
        reason = "what the loop starts from, each from its own owner"
    )]
    fn new(
        linger: Duration,
        set_primary: bool,
        store: Store,
        control: Control,
        events: EventSink,
        api: api::Outlet,
        door: door::Door,
        listening: listen::Listening,
        input_question: allow_input::InputQuestion,
    ) -> Self {
        let mut pairing = pairing::PairingDesk::new(events.clone());
        // Opened at the start (the notice's button that started this program).
        if door.pairing_open() {
            pairing.pairing_opened();
        }
        Self {
            linger,
            set_primary,
            store,
            control,
            pairing,
            events,
            displays: None,
            sessions: BTreeMap::new(),
            roles: brain::Roles::NONE,
            arrivals: brain::Arrivals::default(),
            closing: Vec::new(),
            phase: Phase::Idle,
            last_id: 0,
            focus: None,
            quit: false,
            api,
            shown: None,
            revision: 0,
            answers: api::Answers::default(),
            worn_told: BTreeMap::new(),
            door,
            listening,
            code_reply: None,
            shots: local::Shots::default(),
            quit_asked: false,
            quit_signaled: false,
            waiting_desk: Vec::new(),
            desk_gave_up: false,
            desk_unusable: None,
            retiring: Vec::new(),
            wifi: None,
            kept_scene: None,
            scene_epoch: local::SceneEpoch::default(),
            input_asks: allow_input::Asks::default(),
            input_question,
        }
    }

    /// Waits for events and deadlines until asked to quit (or, with sockets from
    /// outside, until nothing needs it), then ends every session with a goodbye and
    /// puts everything back. Whether the program is to end at once with an error (the
    /// desktop did not respond), or without waiting for anything more (the desktop's
    /// worker did not finish putting everything back): its exit code then; whether
    /// the person asked Prostir to quit; and whether it quits for good (see
    /// [`quits_for_good`]).
    fn run(mut self, events: &Receiver<Event>) -> (Option<i32>, bool, bool) {
        loop {
            let next = self.next_deadline();
            let first = match next {
                // Nothing to do until something happens: no wakeups at all.
                None => events.recv().ok(),
                Some(at) => events
                    .recv_timeout(at.saturating_duration_since(Instant::now()))
                    .ok(),
            };
            let passed = self.turn(first, events, next);
            if self.quit {
                break;
            }
            // Nothing that makes the program leave changed unless the pass ran: its
            // time is a deadline of its own (`door.due`).
            if passed && self.leaves_now() {
                // Nothing may slip in as it leaves: a connection accepted meanwhile,
                // or an event already sent, keeps it.
                self.listening.stop();
                // In this order: a connection set up meanwhile sends its event before
                // it stops counting as busy, so a look at the events after it misses
                // nothing.
                let busy = self.listening.busy();
                // The listening thread's own word that it stopped, as asked just now,
                // keeps nothing.
                let event = loop {
                    match events.try_recv() {
                        Ok(Event::ListenEnded { asked: true }) => {}
                        other => break other,
                    }
                };
                if event.is_err() && !busy {
                    info!("nothing needs Prostir now: leaving until a headset comes");
                    break;
                }
                if let Err(e) = self.listening.resume() {
                    error!("cannot accept connections again: {e}");
                    self.quit = true;
                }
                if let Ok(event) = event {
                    // The pass below follows whatever the event is.
                    self.handle(event);
                }
                if self.quit {
                    break;
                }
                self.pass();
            }
        }
        let asked = self.quit_asked;
        let for_good = quits_for_good(asked, self.quit_signaled, self.desk_gave_up);
        (self.shut_down(events), asked, for_good)
    }

    /// One turn of the loop after it woke: `first` is the event it woke for (none: a
    /// deadline fell due), the events waiting after it are taken too, for a short while
    /// at most, and then the pass runs, unless every event was one that cannot change
    /// what the pass publishes (see [`Event::may_change_published_state`]) and no
    /// deadline fell due: `next` is the earliest deadline the loop waited for. Whether
    /// the pass ran.
    ///
    /// The pass builds the state of every part for comparison, so a headset's pointer
    /// positions (up to a hundred a second) must not each cost one.
    fn turn(
        &mut self,
        first: Option<Event>,
        events: &Receiver<Event>,
        next: Option<Instant>,
    ) -> bool {
        let mut due = first.is_none();
        if let Some(event) = first {
            due |= self.handle(event);
            let until = Instant::now() + TAKE_AT_ONCE;
            while !self.quit && Instant::now() < until {
                match events.try_recv() {
                    Ok(event) => due |= self.handle(event),
                    Err(_) => break,
                }
            }
        }
        if self.quit {
            return false;
        }
        // A stream of events that change nothing must not hold back a deadline that
        // fell due while it was taken: the loop waits for events first.
        due |= next.is_some_and(|at| at <= Instant::now());
        if due {
            self.pass();
        }
        due
    }

    /// When the loop is next to wake without an event: the earliest of its deadlines.
    fn next_deadline(&self) -> Option<Instant> {
        brain::earliest([
            self.phase.due(),
            self.closing.iter().map(|c| c.until).min(),
            self.sessions.values().filter_map(Session::volume_at).min(),
            // A headset off the head counts as gone at its time, not at the next
            // housekeeping after it.
            self.sessions.values().filter_map(gone_at).min(),
            self.desk_due(),
            // A still screen's keyframe on time: the one that sharpens a coarse
            // picture is due 0.65 s after it, not at the next housekeeping.
            self.displays
                .as_ref()
                .filter(|_| !self.sessions.is_empty())
                .and_then(Displays::still_due),
            // A stream a headset waits for a fresh picture of in vain starts over
            // 3 s after, on time.
            self.displays
                .as_ref()
                .filter(|_| !self.sessions.is_empty())
                .and_then(Displays::starved_due),
            // A monitor the gaze left gets fewer frames 2 s later, on time.
            self.displays
                .as_ref()
                .filter(|_| !self.sessions.is_empty())
                .and_then(Displays::levels_due),
            // A keyframe a headset waits for, asked for once its time is up.
            self.displays
                .as_ref()
                .filter(|_| !self.sessions.is_empty())
                .and_then(Displays::keyframes_due),
            self.door.due(),
            // A connection waiting for its turn to pair is told on time that another
            // headset pairs.
            self.pairing.due(),
            // A program that leaves when idle stays while it remembers wrong pairing
            // codes, and leaves once it may.
            self.pairing
                .remember_until()
                .filter(|at| self.door.leaves() && *at > Instant::now()),
            // Looked at again now and then, by a program that leaves when idle,
            // while a Quest on USB waits for its `adb reverse` or, with nothing
            // else to do, a worker puts things back (only then).
            (self.door.leaves()
                && (platform::usb_waiting()
                    || (matches!(self.phase, Phase::Idle) && self.workers_busy())))
            .then(|| Instant::now() + LOOK_AGAIN),
        ])
    }

    /// Whether the desktop's worker or the sound thread still has work: a session
    /// waiting for the desktop, a worker putting things back, the sound going back.
    fn workers_busy(&self) -> bool {
        !self.waiting_desk.is_empty()
            || !self.retiring.is_empty()
            || !worker::wait_gone(Duration::ZERO)
            || !worker::sound::wait_gone(Duration::ZERO)
    }

    /// Whether the program leaves now, its sockets having come from outside (see
    /// `door`).
    fn leaves_now(&mut self) -> bool {
        self.leaves_at(Instant::now())
    }

    /// Whether the program leaves at `now` (see [`Brain::leaves_now`]).
    fn leaves_at(&mut self, now: Instant) -> bool {
        let busy = !self.sessions.is_empty()
            || !matches!(self.phase, Phase::Idle)
            || !self.closing.is_empty()
            || self.listening.busy()
            || self.code_reply.is_some()
            || self.pairing.code_shown().is_some()
            // Wrong pairing codes are not forgotten by leaving: a fresh start would let
            // a guesser start over.
            || self.pairing.remember_until().is_some_and(|at| now < at)
            || self.workers_busy()
            // A Quest on USB waits for its `adb reverse` (USB debugging not allowed yet,
            // say): the program it starts must not leave before it connects.
            || platform::usb_waiting();
        self.door.leave_at(now, busy).is_some_and(|at| now >= at)
    }

    /// One event. Whether it could have changed what the pass publishes: by its kind
    /// ([`Event::may_change_published_state`], decided before the event is taken
    /// apart), and for a message of a headset also by what its session answered.
    /// Whatever it changed of where the displays are, the sessions' input routes have
    /// before the next event (see `input::route`).
    fn handle(&mut self, event: Event) -> bool {
        let may_change = self.handle_event(event);
        self.publish_input_places();
        may_change
    }

    /// The sessions' input routes, with the displays where they are now: each session
    /// publishes its own when they moved (its rights and whether it is worn it
    /// publishes itself as they change).
    fn publish_input_places(&mut self) {
        let Some(displays) = self.displays.as_mut() else {
            return;
        };
        let places = displays.input_places();
        for s in self.sessions.values_mut() {
            s.set_places(&places);
        }
    }

    /// What [`Brain::handle`] does with the event itself.
    fn handle_event(&mut self, event: Event) -> bool {
        let mut may_change = event.may_change_published_state();
        match event {
            Event::Accepted(accepted) => self.accepted(*accepted),
            Event::Headset(id, came, msg, place) => {
                // Its place in the queue is free as the loop takes it.
                drop(place);
                let Some(key) = self.key_of(id) else {
                    // From a session that said goodbye or gave way: read and dropped.
                    return may_change;
                };
                if let ClientMsg::Goodbye { reason } = msg {
                    info!("{}", session::headset_left(reason));
                    let why = match prostir_proto::HeadsetGoodbye::from_code(reason) {
                        prostir_proto::HeadsetGoodbye::Quit => api::Reason::Quit,
                        prostir_proto::HeadsetGoodbye::Forgotten => api::Reason::Forgotten,
                        _ => api::Reason::Other,
                    };
                    self.end_session(key, None, why, Ok(()));
                    return may_change;
                }
                may_change |= self.headset_said(key, came, msg);
            }
            Event::Latest(id) => {
                let Some(key) = self.key_of(id) else {
                    return may_change;
                };
                let latest = match self.sessions.get(&key) {
                    Some(s) => s.take_latest(),
                    None => return may_change,
                };
                for msg in latest.into_iter().flatten() {
                    may_change |= self.headset_said(key, Instant::now(), msg);
                }
            }
            Event::InputWish(id) => {
                let Some(key) = self.key_of(id) else {
                    return may_change;
                };
                if let Some(s) = self.sessions.get_mut(&key) {
                    s.no_input_right();
                }
                // The person at the PC is asked the first time (the tray and the
                // settings window show it), though a wish, by its kind, changes
                // nothing. Asked before, it changes nothing either.
                may_change |= self.ask_input(key);
            }
            Event::SessionEnded(id, e) => {
                if let Some(i) = self.closing.iter().position(|c| c.id == id) {
                    // The headset read the goodbye and closed.
                    self.closing.swap_remove(i).done();
                    return may_change;
                }
                let Some(key) = self.key_of(id) else {
                    return may_change;
                };
                let why = match e.kind() {
                    ErrorKind::TimedOut => api::Reason::Silence,
                    _ => api::Reason::Other,
                };
                let result = match e.kind() {
                    ErrorKind::UnexpectedEof => Ok(()),
                    ErrorKind::TimedOut => Err(anyhow::anyhow!(
                        "silence: nothing from the headset for {} s",
                        session::SILENCE.as_secs()
                    )),
                    _ => Err(e.into()),
                };
                self.end_session(key, None, why, result);
            }
            Event::Sound(sound) => self.sound(sound),
            Event::SoundWatchEnded { generation, asked } => {
                if let Some(displays) = &mut self.displays {
                    displays.sound_watch_ended(generation, asked);
                }
            }
            Event::Tray(command) => self.tray(command),
            Event::Ctl(request, reply) => self.ctl(request, reply),
            Event::PairTurn { ask, reply } => self.pairing.ask(ask, reply, Instant::now()),
            Event::PairEnded { ticket, outcome } => self.pair_ended(ticket, outcome),
            Event::TurnedAway { app, reply } => {
                let _ = reply.try_send(self.pairing.turned_away(&app, Instant::now()));
            }
            Event::Asked(asker) => {
                if self.door.asked(&asker, Instant::now())
                    && !self.door.notice_waits()
                    && door::notice_due(&platform::notice_mark(), std::time::SystemTime::now())
                {
                    self.notice_new_headset();
                }
            }
            Event::Notice(true) => {
                self.open_pairing();
                info!("pairing a new headset: from the notice");
            }
            Event::Notice(false) => self.door.notice_up(false, Instant::now()),
            Event::InputAnswer(key, answer) => self.input_answered(key, answer),
            Event::Window(on) => {
                info!(
                    "the settings window {} the session bus",
                    if on { "is on" } else { "left" }
                );
                self.door.window(on);
                // The headset whose code the settings window was to type: its answer.
                if self.pairing.window(on) {
                    self.code_tried();
                }
            }
            Event::Desk(generation, done) => self.desk(generation, done),
            Event::SoundDevices(generation, done) => self.sound_devices(generation, done),
            Event::Input(news) => self.input_news(news),
            Event::StillPicture(id) => {
                if let Some(d) = &mut self.displays {
                    d.fresh_picture(id);
                }
            }
            Event::KeyframeWait(session, id, since) => {
                if let Some(d) = &mut self.displays {
                    d.keyframe_waits(session, id, since);
                }
            }
            Event::StreamSized(id) => {
                if let Some(d) = &mut self.displays {
                    d.too_big(id);
                }
            }
            // The timer closed every connection being set up, and closes each new one at
            // once: a setup without its deadline could hold a place for hours. It is not
            // started again, as a timer that panicked may do so again.
            Event::DeadlinesEnded { asked } => {
                if !asked {
                    error!(
                        "the timer of connection setups stopped: Prostir refuses every new \
                         connection, trusted headsets too, until it is started again"
                    );
                }
            }
            // Started again once only (see `listen`): it may panic with each connection.
            Event::ListenEnded { asked: true } => {}
            Event::ListenEnded { asked: false } => match self.listening.restart() {
                Ok(true) => warn!("the thread accepting connections stopped: started again"),
                Ok(false) => error!(
                    "the thread accepting connections stopped again: Prostir accepts no new \
                     connection, trusted headsets too, until it is started again"
                ),
                Err(e) => error!(
                    "the thread accepting connections stopped and cannot start again ({e}): \
                     Prostir accepts no new connection, trusted headsets too, until it is \
                     started again"
                ),
            },
            Event::Quit => {
                self.quit = true;
                self.quit_signaled = true;
            }
        }
        may_change
    }

    /// Message `msg` of the headset `key`, which came at `came`, handled by its session:
    /// whether what the pass publishes changed besides what the message's kind says.
    fn headset_said(&mut self, key: [u8; 32], came: Instant, msg: ClientMsg) -> bool {
        let (Some(session), Some(displays)) = (self.sessions.get_mut(&key), self.displays.as_mut())
        else {
            return false;
        };
        let changed = session.handle(msg, came, displays, &mut self.store);
        let wants_input = session.take_input_wish();
        if changed {
            self.headsets_changed();
        }
        // A request that needs the input right, from a headset without it, asks the
        // person at the PC the first time.
        let asked = wants_input && self.ask_input(key);
        changed || asked
    }

    /// Opens the pairing window (again from now if it is open): the seconds it stays
    /// open. The desk takes a headset's turn from now on, and the pause after wrong
    /// codes is lifted.
    fn open_pairing(&mut self) -> u32 {
        self.pairing.pairing_opened();
        self.door.open_pairing(Instant::now(), door::pairing_time())
    }

    /// Closes the pairing window: a headset that asks to pair is told so, and the
    /// attempt under way stops (a window that runs out lets it finish).
    fn stop_pairing(&mut self) {
        self.door.stop_pairing();
        self.pairing.pairing_closed();
        if self.pairing.stop_attempt() {
            info!("pairing stopped: the attempt under way too");
        }
    }

    /// The pairing attempt of ticket `ticket` ended so: the next connection gets its
    /// turn, a headset paired is kept and closes the pairing window, and the settings
    /// window that typed the code hears how it ended.
    fn pair_ended(&mut self, ticket: u64, outcome: pairing::Outcome) {
        if self.pairing.ended(ticket, &outcome, Instant::now()) {
            platform::dialogs::notify(
                i18n::t("pc-pairing-wrong-pairing-codes"),
                i18n::t("pc-pairing-someone-typed-wrong-codes-several"),
            );
        }
        match outcome {
            pairing::Outcome::Paired { key, name } => {
                info!("a headset paired: the pairing window closes");
                self.store.pair(key, &name);
                self.door.paired(if name.is_empty() {
                    i18n::t("pc-pairing-headset").into()
                } else {
                    name
                });
            }
            pairing::Outcome::WrongCode => self.door.wrong_code(),
            pairing::Outcome::Failed | pairing::Outcome::NotAttempted => {}
        }
        self.code_tried();
    }

    /// The input from the headset was not allowed or does not open: said to the
    /// headsets that may use it.
    fn input_news(&self, news: input::News) {
        let (error, detail) = match news {
            input::News::Refused => (ErrorCode::NOT_ALLOWED, i18n::t("pc-input-not-allowed")),
            input::News::Unavailable => (ErrorCode::DESKTOP, i18n::t("pc-input-unavailable")),
        };
        for s in self.sessions.values() {
            if s.may(prostir_proto::state::perms::INPUT) {
                s.send(HostMsg::Problem {
                    error,
                    detail: detail.into(),
                    display: None,
                });
            }
        }
    }

    /// What the sound system said: the device's level goes to the session that shares
    /// the PC's volume; a program recording or not, to the microphone.
    fn sound(&mut self, event: SoundEvent) {
        let Some(displays) = self.displays.as_mut() else {
            return;
        };
        match event {
            SoundEvent::Volume {
                level,
                muted,
                at,
                writes,
                new_device,
            } => {
                for s in self.sessions.values_mut() {
                    s.device_volume(level, muted, at, writes, new_device);
                }
            }
            SoundEvent::Recording(on) => {
                displays.set_recording(on);
                // The microphone may be free to go to the main headset now.
                self.headsets_changed();
            }
        }
    }

    /// What changed since the last pass goes out: to the headsets, the desktop, the
    /// tray and the files. Live, the clocks' work too.
    fn pass(&mut self) {
        let now = Instant::now();
        // Sessions that said goodbye and whose headset did not close in time.
        let (over, waiting) = std::mem::take(&mut self.closing)
            .into_iter()
            .partition(|c| c.until <= now);
        self.closing = waiting;
        over.into_iter().for_each(Closing::done);
        if self.phase.expire(now) {
            info!("the headset did not come back: removing virtual monitors");
            self.drop_displays();
        }
        self.door.expire(now);
        if !self.door.pairing_open() {
            self.pairing.pairing_closed();
        }
        self.pairing.expire(now);
        self.desk_answers_due(now);
        self.end_taken_off(now);
        if self.sessions.is_empty() {
            if let Some(d) = self.displays.as_mut() {
                d.push();
            }
        } else {
            self.live_pass(now);
        }
        self.look_at_desk(now);
        self.publish_input_places();
        self.show();
        self.store.flush();
        self.publish_api();
    }

    /// A pass with sessions: the headsets told what changed (the replies after it), the
    /// state wanted of the desktop handed to its worker (which can take it a while: the
    /// headsets know already); the clocks' work.
    fn live_pass(&mut self, now: Instant) {
        let Some(displays) = self.displays.as_mut() else {
            return;
        };
        let started = Instant::now();
        let mut told = false;
        for s in self.sessions.values_mut() {
            s.volume_due();
            told |= s.publish(displays, &self.store, self.focus);
        }
        // What each headset was told it may get goes to the router once told.
        if told {
            displays.follow_routes(sessions::routes(self.sessions.values()));
        }
        displays.still_keyframes();
        displays.restart_starved();
        // A monitor the gaze left a moment ago gets fewer frames once its time is up.
        displays.levels_in_time();
        // A keyframe a headset waits for, once it may be asked for.
        displays.keyframes_in_time();
        displays.push();
        self.store.flush();
        let busy = started.elapsed();
        if busy >= BUSY {
            info!(
                "the control loop was busy for {} ms telling the headset",
                busy.as_millis()
            );
        }
        // Commands for the headset go to the main one, else the first.
        let mut waiting = std::mem::take(&mut self.control.for_headset);
        if let Some(s) = self.lead_mut() {
            s.commands_due(&mut waiting);
        }
        self.control.for_headset = waiting;
        let Some(displays) = self.displays.as_mut() else {
            return;
        };
        let Phase::Live(clocks) = &mut self.phase else {
            return;
        };
        if clocks.focus(now) {
            self.focus = displays.active_output();
            // The active monitor (the mouse or the focused window) gets every frame.
            displays.levels_active(self.focus);
            displays.look_at_focus();
            for s in self.sessions.values_mut() {
                s.look_at_sound(displays);
            }
        }
        if !clocks.housekeeping(now) {
            return;
        }
        displays.tick();
        let healthy = displays.healthy();
        // The microphone may be free to go to the main headset now.
        self.headsets_changed();
        self.show();
        let Some(displays) = self.displays.as_mut() else {
            return;
        };
        if !healthy && !self.sessions.is_empty() {
            // Why no monitor could start, where none could; else one that stopped.
            let why = displays
                .why_none_started()
                .unwrap_or_else(|| i18n::t("pc-main-a-monitor-or-encoder-stopped").into());
            warn!("{why}");
            displays.router.send_all(&HostMsg::Problem {
                error: ErrorCode::ENCODER,
                detail: prostir_proto::state::clip(&why, prostir_proto::state::MAX_DETAIL),
                display: None,
            });
            let keys: Vec<[u8; 32]> = self.sessions.keys().copied().collect();
            self.end_sessions(keys, PcGoodbye::Failed, api::Reason::Other, || {
                Err(anyhow::anyhow!("virtual monitor or encoder stopped"))
            });
        }
    }

    /// Each headset off the head for long enough (see [`gone_at`]) counts as gone: its
    /// session ends; the others go on.
    fn end_taken_off(&mut self, now: Instant) {
        let taken_off: Vec<[u8; 32]> = self
            .sessions
            .iter()
            .filter(|(_, s)| gone_at(s).is_some_and(|t| t <= now))
            .map(|(key, _)| *key)
            .collect();
        if taken_off.is_empty() {
            return;
        }
        let asleep = taken_off
            .iter()
            .any(|k| self.sessions.get(k).is_some_and(Session::asleep));
        info!("headset {}", if asleep { "asleep" } else { "taken off" });
        self.end_sessions(
            taken_off,
            PcGoodbye::TakenOff,
            api::Reason::TakenOff,
            || Ok(()),
        );
    }

    /// Asked to quit: every session ends with a goodbye, which each headset gets a
    /// moment to read; the monitors go, the files are written. Whether to end at once,
    /// and with which code (see [`Brain::run`]).
    fn shut_down(mut self, events: &Receiver<Event>) -> Option<i32> {
        let keys: Vec<[u8; 32]> = self.sessions.keys().copied().collect();
        let goodbye = if self.desk_gave_up {
            PcGoodbye::Failed
        } else {
            PcGoodbye::Quit
        };
        self.end_sessions(keys, goodbye, api::Reason::Quit, || Ok(()));
        info!("quitting");
        // Whoever asked to quit hears it was done.
        self.publish_api();
        while let Some(until) = self.closing.iter().map(|c| c.until).max() {
            let left = until.saturating_duration_since(Instant::now());
            match events.recv_timeout(left) {
                Ok(Event::SessionEnded(id, _)) => {
                    if let Some(i) = self.closing.iter().position(|c| c.id == id) {
                        self.closing.swap_remove(i).done();
                    }
                }
                // What else comes is too late now.
                Ok(_) => {}
                Err(_) => break,
            }
        }
        self.closing.drain(..).for_each(Closing::done);
        if let Some(d) = self.displays.as_mut() {
            d.note_connected();
            keep_screens(&mut self.store, d, false);
        }
        drop(self.displays.take());
        // The files are written while the desktop's worker puts everything back.
        let saving = self.store.closing();
        if self.desk_gave_up {
            wait_saved(saving);
            return Some(1);
        }
        // The desktop's worker puts the monitors and windows back, the sound thread the
        // sound. Their time runs while the files are waited for.
        let until = Instant::now() + DESK_GONE;
        wait_saved(saving);
        let sound_back = worker::sound::wait_gone(until.saturating_duration_since(Instant::now()));
        if !sound_back {
            warn!("the sound did not go back to the PC in time");
        }
        if !worker::wait_gone(until.saturating_duration_since(Instant::now())) {
            warn!("the desktop did not take the monitors back in time: quitting without them");
            return Some(0);
        }
        None
    }
}

/// What a quit signal's time leaves after the files' last writes: the notice below,
/// and the log written out.
const NOTICE_ROOM: Duration = Duration::from_secs(2);

/// Waits for the files' last writes at quit, ending in time for the notice before a
/// quit signal's time is up; the person hears when a change that took trust away from
/// a headset may be lost (the log says which), as a restart would undo it.
fn wait_saved(saving: store::Saving) {
    let by = platform::quit_by().map(|t| t.checked_sub(NOTICE_ROOM).unwrap_or(t));
    if !saving.wait(by) {
        // Waited for, briefly: a notification still being handed over could go with
        // the program's processes.
        platform::dialogs::notify_within(
            i18n::t("pc-control-headsets-forgotten-not-saved-title"),
            i18n::t("pc-main-headsets-not-saved-at-quit"),
            Duration::from_secs(1),
        );
    }
}

/// Whether the control loop ended because Prostir quits for good: the person asked
/// (`asked`), or a signal did (`signaled`: the desktop session ending), and not because
/// the desktop stopped responding (`desk_gave_up`: it ends with an error, to be started
/// again). Only then does the settings window go with it: a Prostir that leaves when
/// idle, gives up on the desktop or cannot listen any more is started again, and the
/// window waits for it.
fn quits_for_good(asked: bool, signaled: bool, desk_gave_up: bool) -> bool {
    (asked || signaled) && !desk_gave_up
}

/// When the headset of `session`, off the head, counts as gone: after the grace of
/// one taken off while awake, or the short one of one asleep (its power button).
fn gone_at(session: &Session) -> Option<Instant> {
    let grace = if session.asleep() {
        ASLEEP_GRACE
    } else {
        TAKEN_OFF_GRACE
    };
    session.taken_off_at().map(|t| t + grace)
}

/// How long quitting waits for the desktop's worker to put everything back: with the
/// headsets' moment to read the goodbye, within the time a quit signal gives
/// (`signals.rs`).
const DESK_GONE: Duration = Duration::from_secs(8);

/// Tells a headset why it gets no session, instead of a snapshot, and closes its
/// connection gently (on a thread of its own: that takes a moment).
fn turn_away(mut conn: pairing::Connection, text: String) {
    let spawned = std::thread::Builder::new()
        .name("turn-away".into())
        .spawn(move || {
            let _ = conn.send(HostMsg::Error { text });
            conn.link.close_gently();
        });
    if let Err(e) = spawned {
        warn!("cannot tell the headset why: {e}");
    }
}

/// The screens of the saved set; the desktop's worker starts connecting.
fn create_displays(set_primary: bool, store: &mut Store, events: &EventSink) -> Displays {
    let set = store.screens().clone();
    let displays = Displays::create(&set, &store.wanted(), set_primary, events);
    keep_screens(store, &displays, false);
    displays
}

/// Seconds since 1970, now.
fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// The log filter unless `RUST_LOG` says otherwise: Prostir's own lines from `level`
/// on, other crates' only from warnings (zbus logs every call of the local API at
/// info).
fn log_filter(level: &str) -> String {
    format!("warn,prostir={level}")
}

/// Starts the log with Prostir's own lines from `level` on (see [`log_filter`]), each
/// with its time to the millisecond: a session starts within a second, and its steps
/// are only told apart so. Where stderr is systemd's journal, each line also starts
/// with its priority, so `journalctl -p warning` finds the warnings (see [`journal`]).
fn init_log(level: &str) {
    let env = env_logger::Env::default().default_filter_or(log_filter(level));
    let mut log = env_logger::Builder::from_env(env);
    if journal::stderr_is_journal() {
        log.format(journal::journal_format);
    } else {
        log.format_timestamp_millis();
    }
    log.init();
}

/// `Prostir 0.2.0` (with its message revision in a development build), as `--version`
/// prints it and the log starts with it.
fn version_line() -> String {
    format!(
        "Prostir {}",
        prostir_proto::app_version(env!("CARGO_PKG_VERSION"))
    )
}

/// `prostir ctl -v` and `prostir ctl --version`, which the commands of `ctl` take whole.
fn asks_version(cli: &Cli) -> bool {
    cli.version
        || matches!(&cli.command, Some(Sub::Ctl { args })
            if args.first().is_some_and(|a| a == "-v" || a == "--version"))
}

fn main() -> Result<()> {
    // A panic in any thread goes to the log too, once there is one (`init_log`).
    panic_log::log_panics();
    // How it was started, before anything changes the environment.
    let signs = login::Signs::take();
    // This program's file, found now: a package update may replace it while it runs.
    let _ = prostir_window::launch::this_program();
    let cli = Cli::read();
    if asks_version(&cli) {
        println!("{}", version_line());
        return Ok(());
    }
    let quiet = || init_log("warn");
    let code = match cli.command {
        None => {
            // An autostart entry of 0.1 (`Exec=prostir`) runs `prostir serve` from the
            // next login on.
            let moved = platform::autostart::migrate();
            match signs.login() {
                _ if cli.old_options => serve(cli.serve, Why::OldOptions, moved)?,
                // 0.1's autostart at this login: the background part, not the window.
                Some(by) => serve(cli.serve, Why::Login(by), moved)?,
                None => {
                    quiet();
                    open_window()
                }
            }
        }
        Some(Sub::Serve(args)) => {
            let moved = platform::autostart::migrate();
            serve(args, Why::Asked, moved)?
        }
        Some(Sub::Window { mock }) => match prostir_window::run(mock) {
            Ok(()) => 0,
            Err(e) => {
                let why = [("why", e.to_string().into())];
                eprintln!("prostir: {}", i18n::f("pc-main-window-failed", &why));
                1
            }
        },
        Some(Sub::Ctl { args }) => {
            quiet();
            let client = platform::local_api::Client::connect(ctl::WAIT);
            let client = client.as_ref().map(|c| -> &dyn ctl::CtlClient { c });
            let (mut out, mut err) = (std::io::stdout(), std::io::stderr());
            let mut io = ctl::Output {
                out: &mut out,
                err: &mut err,
            };
            ctl::run(&args, client.map_err(Clone::clone), &mut io)
        }
        Some(Sub::Mcp { allow_pairing }) => {
            quiet();
            mcp::run(allow_pairing)
        }
    };
    std::process::exit(code);
}

/// What a terminal says when there is no session bus to ask Prostir on.
fn no_bus(e: &impl std::fmt::Debug) -> String {
    i18n::f("pc-ctl-no-session-bus", &[("why", format!("{e:?}").into())])
}

/// `prostir` (the menu entry): the settings window, from the running Prostir, which is
/// woken or started first when it is not running. Its exit code.
fn open_window() -> i32 {
    // Prostir runs (not asleep in its watcher): its window, and nothing is started.
    if let Some(pid) = platform::serving() {
        return open_the_running_one(Some(pid), true);
    }
    match platform::local_api::Client::connect(ctl::WAIT) {
        Ok(client) => ctl::open(&client, &local::wake_for_window),
        Err(e) => {
            eprintln!("prostir: {}", no_bus(&e));
            ctl::NOT_RUNNING
        }
    }
}

/// Where the program's sockets came from, which says how it ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Origin {
    /// Opened here (`--stay`): it runs until asked to quit.
    Own,
    /// From the sockets' watcher, its parent: it leaves when nothing needs it, and
    /// tells the watcher when the person asked Prostir to quit.
    Watcher,
    /// From systemd (`prostir.socket`): it leaves when nothing needs it, and stops the
    /// socket when the person asked Prostir to quit.
    Systemd,
}

/// What started `serve`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Why {
    /// `prostir serve`.
    Asked,
    /// `serve`'s options without a command, as 0.1 took them (`prostir -m 2560x1440`).
    OldOptions,
    /// A bare `prostir` started with the session, as 0.1's autostart started it.
    Login(login::Login),
}

/// `prostir serve`: waits for the headset and serves it; `moved`: an autostart entry
/// of 0.1 was changed to `prostir serve` just now. Its exit code.
fn serve(args: Args, why: Why, moved: bool) -> Result<i32> {
    // Before any thread starts: it clears the variables that passed them.
    let passed = platform::sockets::take()?;
    init_log("info");
    // Before the key is read: a crash leaves no file with it (see the function).
    platform::no_core_dumps();
    if moved {
        info!("the autostart entry of 0.1 runs `prostir serve` from now on");
    }
    match why {
        Why::Asked => {}
        Why::OldOptions => warn!(
            "options without a command are 0.1's way: this runs as `prostir serve` with them; \
             write `prostir serve ...`, a later version takes them only so"
        ),
        Why::Login(by) => {
            info!(
                "a bare `prostir` started with the session ({by:?}), as 0.1's autostart \
                 starts it: this runs as `prostir serve`, without the window"
            );
            // Hyprland's config is the person's own: what to change is only said.
            if by == login::Login::Hyprland {
                platform::dialogs::notify(
                    i18n::t("pc-main-prostir-in-the-hyprland-config"),
                    i18n::t("pc-main-change-exec-once-prostir-to-exec"),
                );
            }
        }
    }
    let discovery = (!args.no_discovery).then_some(args.discovery_port);
    match passed {
        Some(mut sockets) => {
            if args.no_discovery {
                sockets.udp = None;
            }
            if args.woken {
                return full(&args, sockets, Origin::Watcher, None);
            }
            // systemd started it for what came: sorted first, light.
            match platform::watcher::sort(&sockets)? {
                Some(sorted) => {
                    platform::import_session_environment();
                    sockets.first = sorted.first;
                    full(&args, sockets, Origin::Systemd, Some(sorted.why))
                }
                None => {
                    info!("nothing for Prostir to do: back to sleep");
                    Ok(0)
                }
            }
        }
        None if args.stay => {
            let args = window_at_first_start(args);
            let instance = match platform::single_instance("serve") {
                Err(e) if platform::runs_already(&e) => {
                    return Ok(open_the_running_one(platform::held_by(&e), false));
                }
                taken => taken?,
            };
            the_one_prostir();
            let sockets = open_sockets(&args, discovery)?;
            full_with(&args, sockets, Origin::Own, None, Some(instance))
        }
        None => {
            let args = window_at_first_start(args);
            let instance = match platform::single_instance("watcher") {
                Err(e) if platform::runs_already(&e) => {
                    return Ok(open_the_running_one(platform::held_by(&e), false));
                }
                taken => taken?,
            };
            let sockets = match open_sockets(&args, discovery) {
                // systemd's socket waits for the headset: Prostir is there, asleep.
                Err(_) if platform::autostart::socket_waits() => {
                    drop(instance);
                    return Ok(open_the_running_one(None, false));
                }
                opened => opened?,
            };
            let _instance = instance;
            the_one_prostir();
            if !args.no_adb {
                platform::keep_adb_reverse(sockets.port());
            }
            let code =
                platform::watcher::watch(sockets, wake::Start::this_program()?, args.open_settings);
            // Nothing listens on the port any more.
            platform::drop_adb_reverse();
            code
        }
    }
}

/// The settings window opens at the very first start (the menu, a terminal): Prostir
/// shows it is there. A start at login is never the first, which turns autostart on,
/// so it stays silent.
fn window_at_first_start(mut args: Args) -> Args {
    if !args.open_settings && store::config_dir().is_some_and(|d| store::first_start(&d)) {
        info!("the first start: the settings window opens");
        args.open_settings = true;
    }
    args
}

/// Whether the first start of this version turns starting with the session on: yes on
/// a new install, and where it is not set from here (Hyprland's config, which the
/// notification of [`platform::autostart::first_start`] is about). After an update
/// from 0.1 (`ran_before`), which kept no choice of its own, as 0.1 had it: on when
/// its autostart entry or systemd's socket is there (`enabled`), else off for good.
fn autostart_at_first_start(ran_before: bool, available: bool, enabled: bool) -> bool {
    !(ran_before && available && !enabled)
}

/// The service started again while it runs (`prostir serve` by hand, or an autostart
/// line while the menu started it): the running one (`pid`, where known) opens its
/// settings window, or brings it forward, as `prostir` does, and this one ends. Its
/// exit code. Nothing is started: a Prostir that runs but is not on this session bus
/// is only named, also in a notification from the menu (`menu`), where no terminal
/// shows what went wrong.
fn open_the_running_one(pid: Option<u32>, menu: bool) -> i32 {
    use ctl::CtlClient as _;
    info!("Prostir runs already: its settings window opens");
    let client = match platform::local_api::Client::connect(ctl::WAIT) {
        Ok(client) => client,
        Err(e) => {
            eprintln!("prostir: {}", no_bus(&e));
            return ctl::NOT_RUNNING;
        }
    };
    // One that runs, not asleep in its watcher, may be starting: a moment for it to
    // come on the bus.
    if pid.is_some() && platform::watcher().is_none() {
        let until = Instant::now() + ON_THE_BUS_SOON;
        while !client.running() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    let code = ctl::open(&client, &|| local::wake_running(pid));
    if menu && code == ctl::NOT_RUNNING && !client.running() {
        platform::dialogs::notify("Prostir", &local::not_on_this_bus(pid));
    }
    code
}

/// How long a Prostir that runs, but is not on the session bus yet, is waited for.
const ON_THE_BUS_SOON: Duration = Duration::from_secs(2);

/// This program took the lock of the one Prostir of the user: what it starts from now
/// on (the window, the full program again) may start Prostir.
fn the_one_prostir() {
    // SAFETY: `serve` starts no thread before it takes the lock, and this runs right
    // after, so nothing reads or writes the environment meanwhile.
    unsafe { std::env::remove_var(local::STARTED_TO_OPEN) };
}

/// Opens the sockets here; when systemd's socket holds the port, says so.
fn open_sockets(args: &Args, discovery: Option<u16>) -> Result<platform::sockets::Sockets> {
    platform::sockets::open(args.port, discovery).map_err(|e| {
        if platform::autostart::socket_waits() {
            e.context(
                "Prostir already waits for the headset through systemd (prostir.socket): \
                 `prostir` opens its window, `systemctl --user stop prostir.socket` stops it",
            )
        } else {
            // Another program (another user's Prostir, say): there is no tray to say
            // so, a notification does.
            let taken = e.chain().any(|c| {
                c.downcast_ref::<std::io::Error>()
                    .is_some_and(|io| io.kind() == ErrorKind::AddrInUse)
            });
            if taken {
                platform::dialogs::notify_and_wait(
                    i18n::t("pc-main-prostir-is-not-running"),
                    &i18n::f("pc-main-port-taken", &[("port", args.port.into())]),
                );
            }
            e
        }
    })
}

/// The full program, with sockets from outside.
fn full(
    args: &Args,
    sockets: platform::sockets::Sockets,
    origin: Origin,
    why: Option<wake::Wake>,
) -> Result<i32> {
    // Under the watcher, the watcher holds the one instance.
    let instance = match origin {
        Origin::Watcher => None,
        _ => Some(platform::single_instance("serve")?),
    };
    full_with(args, sockets, origin, why, instance)
}

/// The full program: waits for the headset and serves it until asked to quit, or
/// (with sockets from outside) until nothing needs it. Its exit code.
fn full_with(
    args: &Args,
    sockets: platform::sockets::Sockets,
    origin: Origin,
    why: Option<wake::Wake>,
    _instance: Option<platform::Lock>,
) -> Result<i32> {
    let (events, received) = events::channel();
    // A signal from here on quits the usual way, putting everything back.
    {
        let (quit, window) = (events.clone(), events.clone());
        platform::on_quit_request(
            move |_| {
                quit.send(Event::Quit);
            },
            move || {
                window.tray(TrayCommand::ShowSettings);
            },
        );
    }
    if let Some(why) = why {
        info!("started: {why:?}");
    }
    if args.time_code {
        encoder::draw_time_codes();
    }
    // Whether the PC can share its volume, found out meanwhile.
    platform::audio::prepare();
    // The command line holds for this run only.
    let run = store::Run {
        bitrate: args.bitrate,
        codec: args.codec.map(|c| match c {
            CodecArg::H264 => Codec::H264,
            CodecArg::H265 => Codec::H265,
        }),
        software: args.software.then_some(true),
        screens: None,
    };
    // Prostir ran for this user before (0.1, which kept no choice about autostart),
    // looked at before the store writes anything.
    let ran_before = store::config_dir().is_some_and(|d| !store::first_start(&d));
    let mut store = Store::open(store::config_dir(), run)?;
    store.start_with(&args.monitors);
    // Starting with the session is on by default: the first start turns it on, and
    // the choice is kept, so turned off it stays off through every update.
    if store.wanted().autostart.is_none() {
        let on = autostart_at_first_start(
            ran_before,
            platform::autostart::available(),
            platform::autostart::enabled(),
        );
        if on {
            platform::autostart::first_start();
        } else {
            info!("an update from 0.1, which did not start with the session: autostart stays off");
        }
        store.change(|s| s.autostart = Some(on));
    }
    // Monitors from a run that crashed: without the headset nobody sees their windows.
    platform::clean_up_after_crash();

    let port = sockets.port();
    info!("{} waiting for the headset on port {port}", version_line());
    // Under the watcher, the watcher keeps `adb reverse` (it runs all along).
    if !args.no_adb && origin != Origin::Watcher {
        platform::keep_adb_reverse(port);
    }

    let security = Arc::new(pairing::Security {
        identity: store.identity(),
        trust: store.trust(),
    });
    let pairing_open = find::PairingOpen::default();
    if let Some(udp) = sockets.udp {
        let responder = find::Responder::new(port, platform::hostname());
        find::spawn(
            udp,
            responder,
            security.clone(),
            pairing_open.clone(),
            events.clone(),
        )?;
    }
    let tray = tray::spawn(events.clone());
    // The local API: requests come in as events, what the control loop says goes out.
    let (outlet, notes) = api::channel();
    let listening = listen::spawn(sockets.tcp, sockets.first, security, events.clone())?;
    let mut control = Control {
        tray,
        shown: None,
        shown_settings: None,
        shown_battery: None,
        for_headset: VecDeque::new(),
        input_ask: None,
        shown_code: None,
    };
    control.show(None, &store, &TrayLine::default(), 0, false, false);
    let now = Instant::now();
    let mut door = door::Door::new(pairing_open, origin != Origin::Own, now);
    if args.pair || why == Some(wake::Wake::Pair) {
        door.open_pairing(now, door::pairing_time());
        info!("pairing a new headset: from the notice");
    }
    let input_question = allow_input::notice_question(events.clone());
    let mut brain = Brain::new(
        Duration::from_secs(args.linger),
        !args.keep_primary,
        store,
        control,
        events,
        outlet,
        door,
        listening,
        input_question,
    );

    // The local API has a state to give from the moment it is on the bus.
    brain.publish_api();
    let api = platform::local_api::serve(brain.events.clone(), brain.api.clone(), notes);
    // On the bus as early as the state can be: GStreamer's start (a scan of its
    // plugins, the first time) comes after.
    gstreamer::init().context("GStreamer init")?;
    // GStreamer's streaming threads come from GLib's pool, which would keep up to eight
    // of them after a pipeline stops, each waking to end 15 s later: an idle PC would
    // wake once more long after the encoders' probe or a session. They end half a
    // second after their last task instead; a pipeline starts new ones.
    gstreamer::glib::ThreadPool::set_max_unused_threads(Some(0));
    // What the encoders can do, found on a thread of its own before a headset needs it.
    encoder::start_probing();
    if args.open_settings
        && let Err(e) = local::open_settings()
    {
        warn!("{e}");
    }
    let (end_now, quit_asked, for_good) = brain.run(&received);
    if let Some(api) = api {
        api.finish(for_good);
    }
    // Nothing listens on the port any more, but where systemd's socket keeps waiting
    // for the headset (it wakes this program again); under the watcher, the watcher
    // keeps the reverse.
    if origin == Origin::Own || (origin == Origin::Systemd && quit_asked) {
        platform::drop_adb_reverse();
    }
    let code = match origin {
        Origin::Watcher if quit_asked => wake::QUIT_ALL,
        Origin::Systemd if quit_asked => {
            // Asked to quit: nothing waits for the headset until the next login.
            platform::autostart::quit_until_login();
            0
        }
        _ => 0,
    };
    if let Some(end) = end_now {
        // What a run that ends this way leaves behind (Hyprland's outputs, the sound
        // devices), as after a crash.
        platform::clean_up_after_crash();
        // An error stays one; otherwise as the run asked (the watcher quits too).
        platform::end_now(if end == 0 { code } else { end });
    }
    // A probe of the encoders still under way (quitting right after the start) is
    // inside a driver whose library the exit tears down: the process crashed so on
    // the way out. Each probe ends within its time limit; one that hangs is left
    // behind, and then the process ends without the libraries' exit handlers.
    if !encoder::settle(encoder::probe_timeout()) {
        warn!("a probe of the encoders did not end: quitting without waiting for it");
        platform::end_now(code);
    }
    Ok(code)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::rc::Rc;
    use std::sync::Arc;
    use std::sync::mpsc::Receiver;
    use std::time::{Duration, Instant};

    use log::{Level, Log, Metadata};
    use prostir_proto::ClientMsg;
    use prostir_proto::input::Button;
    use prostir_proto::state::{Access, DisplayId, perms, role};

    use super::{
        Brain, Cli, Control, Displays, Event, EventSink, Session, Sub, api, door, events, find,
        listen, local, pairing, store,
    };

    /// The control loop of a PC with no desktop, run in the test's own thread, so the
    /// times the state of the local API was built (what every pass does, whatever came
    /// before it) are counted by `local::STATES_BUILT`.
    struct Loop {
        brain: Brain,
        events: EventSink,
        received: Receiver<Event>,
        /// The PC's keys, made for the test.
        dir: std::path::PathBuf,
        /// The headsets the person at the PC was asked about, and the name each had.
        asked: Asked,
    }

    /// The headsets the person at the PC was asked about, with the name each had.
    type Asked = Rc<RefCell<Vec<([u8; 32], String)>>>;

    /// The headset of the session `Loop::with_session` opens.
    const HEADSET: [u8; 32] = [7; 32];

    impl Loop {
        /// With no headset: what a message of session 1 does is to be dropped, as for
        /// one of a session that ended.
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("prostir-loop-{name}-{}", std::process::id()));
            let (events, received) = events::channel();
            let asked = Asked::default();
            let run = store::Run {
                bitrate: None,
                codec: None,
                software: None,
                screens: None,
            };
            // The PC's key and its paired headsets (none), in the test's own directory.
            std::fs::create_dir_all(&dir).unwrap();
            let store = store::Store::open(Some(dir.clone()), run).unwrap();
            let security = Arc::new(pairing::Security {
                identity: store.identity(),
                trust: store.trust(),
            });
            let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
            let listening = listen::spawn(listener, None, security, events.clone()).unwrap();
            let control = Control {
                tray: None,
                shown: None,
                shown_settings: None,
                shown_battery: None,
                for_headset: VecDeque::new(),
                input_ask: None,
                shown_code: None,
            };
            let brain = Brain::new(
                Duration::ZERO,
                false,
                store,
                control,
                events.clone(),
                api::channel().0,
                door::Door::new(find::PairingOpen::default(), false, Instant::now()),
                listening,
                {
                    let asked = Rc::clone(&asked);
                    Box::new(move |key, name| asked.borrow_mut().push((key, name.to_owned())))
                },
            );
            Self {
                brain,
                events,
                received,
                dir,
                asked,
            }
        }

        /// With session 1, of a headset on the head that has the rights `perms`
        /// (`perms::INPUT` for the mouse), on a desktop with no screens: its messages
        /// reach `Session::handle`.
        fn with_session(name: &str, perms: u32) -> Self {
            let mut the_loop = Self::new(name);
            let access = Access {
                role: role::GUEST,
                perms,
            };
            the_loop.brain.displays = Some(Displays::idle(&the_loop.events));
            the_loop
                .brain
                .sessions
                .insert(HEADSET, Session::idle(1, access));
            the_loop
        }

        /// A headset of the router's own, session 2, given stream `s`, apart from the
        /// loop's session 1 (which lists no displays: the desktop has none). The loop
        /// hands the router its table first, as its first pass would, then the router
        /// gets that table with this headset too: the loop hands it another only when
        /// its sessions change.
        fn router_headset(&mut self, s: crate::screen::ScreenId) {
            use prostir_proto::state::{Decoder, HeadsetCaps};

            let headset = HeadsetCaps {
                decoders: vec![Decoder {
                    codec: 0,
                    max_w: 7680,
                    max_h: 4320,
                }],
                ..HeadsetCaps::default()
            };
            let displays = self.brain.displays.as_mut().unwrap();
            displays.set_routes(crate::sessions::routes(self.brain.sessions.values()));
            let route = crate::router::Route {
                tx: Arc::new(crate::outbox::Outbox::default()),
                headset,
                worn: true,
                published: [s].into(),
            };
            let routes = displays.routes().with(2, route);
            displays.router.set_routes(Arc::new(routes));
        }

        /// A message of the headset of session 1.
        fn say(&self, msg: ClientMsg) {
            self.events.send(Event::Headset(
                1,
                Instant::now(),
                msg,
                events::InFlight::untracked(),
            ));
        }

        /// Takes the events sent, each turn as `Brain::run` makes it when an event woke
        /// it: how many passes ran, and how many times the state was built.
        fn settle(&mut self) -> (u32, u32) {
            let built = local::STATES_BUILT.with(std::cell::Cell::get);
            let mut passes = 0;
            while let Ok(first) = self.received.try_recv() {
                passes += u32::from(self.brain.turn(Some(first), &self.received, None));
            }
            (
                passes,
                local::STATES_BUILT.with(std::cell::Cell::get) - built,
            )
        }
    }

    impl Drop for Loop {
        fn drop(&mut self) {
            self.brain.listening.stop();
            // What the store still had to write lands before its directory goes.
            let _ = self.brain.store.headsets_saved();
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    /// A headset on the head waits for a fresh picture of a still stream: the loop
    /// wakes when its time is up (`Displays::starved_due` among its deadlines), and the
    /// pass then starts the stream over (`Displays::restart_starved`), after which the
    /// headset waits anew from then.
    #[test]
    fn the_loop_wakes_for_a_stream_a_headset_waits_for_in_vain() {
        use prostir_proto::Codec;

        use crate::encoder::EncoderEvent;
        use crate::screen::ScreenId;

        let mut the_loop = Loop::with_session("starved", 0);
        let displays = the_loop.brain.displays.as_mut().unwrap();
        displays.set_streaming(true);
        let router = Arc::clone(&displays.router);
        let s = ScreenId::saved(3);
        router.add_stream(s, Codec::H264, "test".into());
        router.on_event(
            s,
            EncoderEvent::Size {
                width: 64,
                height: 32,
                kbps: 30_000,
                sharpens: false,
            },
        );
        router.on_event(
            s,
            EncoderEvent::Frame {
                pts_us: 0,
                keyframe: true,
                data: vec![0],
                timing: None,
            },
        );
        // Its stream sent its keyframe before the headset came: it waits for one.
        std::thread::sleep(Duration::from_millis(2));
        the_loop.router_headset(s);
        let starved = the_loop.brain.displays.as_ref().unwrap().starved_due();
        assert!(starved.is_some());
        assert_eq!(
            the_loop.brain.next_deadline(),
            starved,
            "the loop wakes then"
        );

        // Its time is up: the loop wakes, and the pass starts the stream over.
        router.earlier_by(2, s, Duration::from_secs(10));
        let due = the_loop.brain.next_deadline();
        assert!(due.is_some_and(|at| at <= Instant::now()), "{due:?}");
        assert!(the_loop.brain.turn(None, &the_loop.received, due));
        let anew = the_loop.brain.displays.as_ref().unwrap().starved_due();
        assert!(
            anew.is_some_and(|at| at > Instant::now() + Duration::from_secs(2)),
            "it waits anew from the pass: {anew:?}"
        );
    }

    /// What a desktop that tells the pointer apart from the pictures (`cursor`) or not
    /// says as its worker connects, with nothing else.
    fn connected(cursor: bool) -> crate::worker::Connected {
        use crate::platform::{AddModel, DesktopCaps, Injects, Scales};

        crate::worker::Connected {
            caps: DesktopCaps {
                name: "test",
                virtual_monitors: Ok(AddModel::OneByOne),
                has_primary: false,
                origin_is_primary: false,
                scales: Scales::Any { min: 50, max: 400 },
                scales_in_place: true,
                refresh: vec![60],
                screenshot_one_output: true,
                injects: Injects::NONE,
                cleans_up_after_crash: true,
            },
            scales: Vec::new(),
            window_list: None,
            has_windows: false,
            no_windows_why: None,
            backend: crate::encoder::Backend::X264,
            codec: prostir_proto::Codec::H264,
            choices: Vec::new(),
            physical: Vec::new(),
            cursor,
            input: None,
        }
    }

    /// Whether the pointer goes apart from the pictures is the control loop's to say
    /// (`Displays::cursor_follow`), from whether the desktop tells it and what the
    /// headsets with a session draw: it follows sessions opening and ending, and the
    /// router and the desktop's worker get each change.
    #[test]
    fn the_loop_decides_whether_the_pointer_goes_apart_from_the_pictures() {
        use prostir_proto::state::{HeadsetCaps, caps};

        use crate::worker::Done;

        let access = Access {
            role: role::GUEST,
            perms: 0,
        };
        let drawing = HeadsetCaps {
            features: vec![caps::headset::CURSOR],
            ..HeadsetCaps::default()
        };
        let plain = HeadsetCaps::default();
        let end = |the_loop: &mut Loop, session: u8| {
            let eof = std::io::Error::from(std::io::ErrorKind::UnexpectedEof);
            the_loop
                .events
                .send(Event::SessionEnded(session.into(), eof));
            the_loop.settle();
            assert!(!the_loop.brain.sessions.contains_key(&[session; 32]));
        };
        // Whether the pointer's sender (`CursorTx`) and the desktop's worker have the
        // pointer apart.
        let apart = |the_loop: &Loop| {
            let displays = the_loop.brain.displays.as_ref().unwrap();
            let wanted = displays.desk().sent().unwrap().cursor_apart;
            assert_eq!(displays.router.cursor().apart(), wanted);
            wanted
        };

        // The desktop, which tells the pointer, connects before any session opens.
        let mut the_loop = Loop::new("pointer-apart");
        the_loop.brain.displays = Some(Displays::idle(&the_loop.events));
        let done = Done::Connected(Box::new(connected(true)));
        the_loop.events.send(Event::Desk(0, done));
        the_loop.settle();
        assert!(!apart(&the_loop), "no headset yet");

        // Sessions 1 and 2, whose headsets draw the pointer, open, then session 3,
        // whose headset does not. Each counts its headset before it is attached to the
        // router, as `Session::start` does (a session cannot open in a unit test: the
        // e2e test `cursor.rs` covers that a headset that does not draw the pointer is
        // never told where it is).
        for (n, caps) in [(1_u8, &drawing), (2, &drawing), (3, &plain)] {
            let brain = &mut the_loop.brain;
            let others = brain.sessions.values().map(Session::caps);
            let displays = brain.displays.as_mut().unwrap();
            displays.cursor_follow(others.chain([caps]));
            displays.push();
            assert_eq!(apart(&the_loop), n < 3, "session {n}");
            let session = Session::idle_as(n.into(), access, caps.clone());
            the_loop.brain.sessions.insert([n; 32], session);
        }

        // Through the loop: apart once the headset that does not draw it leaves, and
        // kept apart as long as the headsets left draw it.
        end(&mut the_loop, 3);
        assert!(apart(&the_loop), "every headset left draws it");
        end(&mut the_loop, 2);
        assert!(apart(&the_loop));
        // With no headset nothing changes: one that comes back starts nothing over.
        let displays = the_loop.brain.displays.as_mut().unwrap();
        displays.cursor_follow([]);
        displays.push();
        assert!(apart(&the_loop));
    }

    /// How many frames each stream gets is the control loop's to say (`priority.rs`,
    /// kept by `Displays`): where the headset looks reaches it as a message of its
    /// session, the session ending reaches it as an event, and the router sets the
    /// streams' frame gates to what it decided each time.
    #[test]
    fn the_loop_decides_the_priority_levels_and_the_router_gets_them() {
        use prostir_proto::state::{DisplayId, HeadsetCaps, caps};

        use crate::encoder::{Gate, Level as Rate};
        use crate::screen::ScreenId;

        let access = Access {
            role: role::GUEST,
            perms: 0,
        };
        let gazing = HeadsetCaps {
            features: vec![caps::headset::GAZE],
            ..HeadsetCaps::default()
        };
        let mut the_loop = Loop::new("priority-levels");
        let displays = Displays::idle(&the_loop.events);
        let router = Arc::clone(&displays.router);
        the_loop.brain.displays = Some(displays);
        let [(a, gate_a), (b, gate_b)] = [1, 2].map(|n| {
            let s = ScreenId::from_wire(DisplayId(n));
            router.add_stream(s, prostir_proto::Codec::H264, "test".into());
            let gate = Arc::new(Gate::default());
            router.set_gate(s, Arc::clone(&gate));
            (s, gate)
        });
        let gates = || (gate_a.level(), gate_b.level());

        // Sessions open with their headset counted as `Session::start` does (a
        // session cannot open in a unit test): nothing is known of where it looks.
        let open = |the_loop: &mut Loop, n: u8, key: [u8; 32]| {
            let displays = the_loop.brain.displays.as_mut().unwrap();
            displays.levels_attach(n.into(), &gazing, true);
            let session = Session::idle_as(n.into(), access, gazing.clone());
            the_loop.brain.sessions.insert(key, session);
        };
        let gaze = |at: ScreenId| ClientMsg::Gaze {
            display: Some(at.wire()),
            u: 0,
            v: 0,
        };
        open(&mut the_loop, 1, HEADSET);
        assert_eq!(gates(), (Rate::Full, Rate::Full), "nothing said yet");

        // Session 1 looks at one display: the other gets half its frames.
        the_loop.say(gaze(a));
        the_loop.settle();
        assert_eq!(gates(), (Rate::Full, Rate::Side));
        assert_eq!(the_loop.brain.displays.as_ref().unwrap().levels_due(), None);

        // Session 2 opens and says nothing of where it looks: every frame, until it
        // ends through the loop and counts for nothing.
        open(&mut the_loop, 2, [2; 32]);
        assert_eq!(gates(), (Rate::Full, Rate::Full), "the second said nothing");
        let eof = std::io::Error::from(std::io::ErrorKind::UnexpectedEof);
        the_loop.events.send(Event::SessionEnded(2, eof));
        the_loop.settle();
        assert!(!the_loop.brain.sessions.contains_key(&[2; 32]));
        assert_eq!(gates(), (Rate::Full, Rate::Side), "the second is gone");

        // Session 1 looks at the other display: up at once, down later, and the loop
        // wakes for that by itself.
        the_loop.say(gaze(b));
        the_loop.settle();
        assert_eq!(gates(), (Rate::Full, Rate::Full));
        let due = the_loop.brain.displays.as_ref().unwrap().levels_due();
        let due = due.expect("the first comes down");
        assert!(
            the_loop.brain.next_deadline().is_some_and(|at| at <= due),
            "the loop wakes by then"
        );
    }

    /// A headset whose frames were dropped waits for a keyframe: the router only says
    /// so (`Event::KeyframeWait`), and the control loop asks the encoder for one as it
    /// takes that event, within one pass. A headset's own request comes as its message;
    /// asked again within 300 ms, it waits, and the loop wakes for it.
    #[test]
    fn a_keyframe_after_a_loss_is_asked_for_within_one_pass() {
        use prostir_proto::Codec;
        use prostir_proto::state::{DisplayId, Gen};

        use crate::encoder::EncoderEvent;
        use crate::screen::ScreenId;

        let mut the_loop = Loop::with_session("keyframe-after-loss", 0);
        // Its events go to the loop, as `Displays::create` has them.
        let router = Arc::clone(&the_loop.brain.displays.as_ref().unwrap().router);
        let s = ScreenId::from_wire(DisplayId(3));
        the_loop.router_headset(s);
        router.add_stream(s, Codec::H264, "test".into());
        router.on_event(
            s,
            EncoderEvent::Size {
                width: 64,
                height: 32,
                kbps: 30_000,
                sharpens: false,
            },
        );
        let frame = |keyframe| {
            router.on_event(
                s,
                EncoderEvent::Frame {
                    pts_us: 0,
                    keyframe,
                    data: vec![0],
                    timing: None,
                },
            )
        };
        frame(true);
        the_loop.settle();
        assert_eq!(router.keyframes_asked(s), 0, "nothing waits");

        // Its queue dropped frames: the next frame cannot go to it.
        router.lose_frames(2, s);
        assert!(!frame(false), "the router itself asks for nothing");
        assert_eq!(router.keyframes_asked(s), 0);
        let (passes, _) = the_loop.settle();
        assert_eq!(
            router.keyframes_asked(s),
            1,
            "asked as the loop took the event"
        );
        assert_eq!(passes, 1);

        // The headset asks twice: the first at once, the second once 300 ms passed.
        let ask = ClientMsg::RequestKeyframe {
            id: s.wire(),
            generation: Gen(1),
        };
        the_loop.say(ask.clone());
        the_loop.settle();
        assert_eq!(router.keyframes_asked(s), 2, "at once");
        the_loop.say(ask);
        the_loop.settle();
        assert_eq!(
            router.keyframes_asked(s),
            2,
            "within 300 ms of the one before"
        );
        let due = the_loop.brain.displays.as_ref().unwrap().keyframes_due();
        let due = due.expect("the second waits");
        assert!(
            the_loop.brain.next_deadline().is_some_and(|at| at <= due),
            "the loop wakes by then"
        );
    }

    fn pointer() -> ClientMsg {
        ClientMsg::MouseTo {
            id: DisplayId(1),
            u: 30_000,
            v: 20_000,
        }
    }

    /// The headset sends its pointer up to once a frame, and each used to cost a pass,
    /// which builds the whole state of the local API only to find it the same: now
    /// none of a thousand does. The pass still runs for a click, and for an event that
    /// is not a headset's message at all, and builds the state once each.
    #[test]
    fn pointer_positions_do_not_build_the_state() {
        let mut the_loop = Loop::new("pointer");
        the_loop.say(ClientMsg::Asleep);
        assert_eq!(the_loop.settle(), (1, 1), "a message of another kind");

        for _ in 0..1000 {
            the_loop.say(pointer());
        }
        assert_eq!(the_loop.settle(), (0, 0), "1000 pointer positions");

        the_loop.say(ClientMsg::MouseButton {
            id: DisplayId(1),
            u: 30_000,
            v: 20_000,
            button: Button::Left,
            down: true,
        });
        assert_eq!(the_loop.settle(), (1, 1), "a click");

        // The notice about a new headset going away is an event of another thread: it
        // leaves the state as it is here, but its pass runs.
        the_loop.events.send(Event::Notice(false));
        assert_eq!(the_loop.settle(), (1, 1), "an event of another thread");
    }

    /// A click among the pointer positions still gets its pass, and the positions
    /// taken in the same turn do not take it away.
    #[test]
    fn a_click_among_pointer_positions_publishes() {
        let mut the_loop = Loop::new("among");
        for _ in 0..10 {
            the_loop.say(pointer());
        }
        the_loop.say(ClientMsg::MouseButton {
            id: DisplayId(1),
            u: 0,
            v: 0,
            button: Button::Right,
            down: false,
        });
        for _ in 0..10 {
            the_loop.say(pointer());
        }
        assert_eq!(the_loop.settle(), (1, 1));
    }

    /// A deadline that falls due while only pointer positions come is not held back
    /// until they stop (the loop waits for an event first): the pass runs once after
    /// them, and a deadline that has not fallen due costs nothing.
    #[test]
    fn a_stream_of_pointer_positions_does_not_hold_back_a_deadline() {
        let mut the_loop = Loop::new("deadline");
        let now = Instant::now();
        let hour = Duration::from_secs(3600);
        the_loop.say(pointer());
        let first = the_loop.received.try_recv().ok();
        assert!(
            !the_loop
                .brain
                .turn(first, &the_loop.received, Some(now + hour))
        );
        the_loop.say(pointer());
        let first = the_loop.received.try_recv().ok();
        assert!(the_loop.brain.turn(first, &the_loop.received, Some(now)));
        // Woken by a deadline, with no event: the pass is what it is for.
        assert!(the_loop.brain.turn(None, &the_loop.received, Some(now)));
    }

    /// With a headset that has the input right and is on the head, its input goes to
    /// the input thread from its reader (see `input::route`); a pointer position that
    /// came to the loop all the same would move nothing and leave nothing for the pass:
    /// a thousand of them build the state 0 times. A click still gets its pass.
    #[test]
    fn pointer_positions_of_a_headset_with_the_right_build_no_state() {
        let mut the_loop = Loop::with_session("right", perms::INPUT);
        for _ in 0..1000 {
            the_loop.say(pointer());
        }
        assert_eq!(the_loop.settle(), (0, 0), "1000 pointer positions");
        assert!(!the_loop.brain.input_asks.asked(&HEADSET));
        assert!(the_loop.asked.borrow().is_empty(), "nobody was asked");
        the_loop.say(ClientMsg::MouseButton {
            id: DisplayId(1),
            u: 0,
            v: 0,
            button: Button::Left,
            down: true,
        });
        assert_eq!(the_loop.settle(), (1, 1), "a click");
    }

    /// A headset without the input right that moves its pointer asks the person at the
    /// PC, which the tray and the settings window show: its reader's first wish gets a
    /// pass (and one build of the state, which now says the headset asks). The ones
    /// after it ask nothing more, so they cost none, and its pointer positions that
    /// came to the loop all the same ask nothing either.
    #[test]
    fn the_first_input_wish_of_a_headset_without_the_right_publishes() {
        let mut the_loop = Loop::with_session("no-right", 0);
        the_loop.events.send(Event::InputWish(1));
        assert_eq!(the_loop.settle(), (1, 1), "the first");
        assert!(the_loop.brain.input_asks.waits(&HEADSET), "asked");
        for _ in 0..1000 {
            the_loop.events.send(Event::InputWish(1));
            the_loop.say(pointer());
        }
        assert_eq!(the_loop.settle(), (0, 0), "the next 1000");
        let asked = the_loop.asked.borrow();
        assert_eq!(asked.len(), 1, "the person was asked once: {asked:?}");
        assert_eq!(asked[0].0, HEADSET);
    }

    /// The newest battery its reader kept is the session's once the loop is told.
    #[test]
    fn the_newest_battery_kept_by_the_reader_reaches_the_session() {
        use prostir_proto::state::Battery;

        let mut the_loop = Loop::with_session("latest", 0);
        let battery = |percent| ClientMsg::Battery {
            part: Battery {
                percent,
                charging: false,
            },
        };
        let session = &the_loop.brain.sessions[&HEADSET];
        assert!(session.keep_latest(battery(80)));
        assert!(!session.keep_latest(battery(70)), "told once");
        the_loop.events.send(Event::Latest(1));
        the_loop.settle();
        let line = the_loop.brain.sessions[&HEADSET].tray_line();
        assert_eq!(line.battery, Some((70, false)));
    }

    /// The displays the input routes have follow the desktop after every event, before
    /// the next: a display no longer there takes no move from the reader's next one.
    #[test]
    fn the_input_routes_follow_the_displays_after_each_event() {
        use crate::input::route::Carried;
        use crate::input::route::tests::one_display;

        let mut the_loop = Loop::with_session("places", perms::INPUT);
        let session = the_loop.brain.sessions.get_mut(&HEADSET).unwrap();
        // Display 1 as the session's route had it, though the desktop has none now.
        session.set_places(&one_display());
        let route = Arc::clone(session.route());
        assert_eq!(
            route.carry(1, &pointer(), Instant::now(), None),
            Carried::Sent
        );
        // An event that runs no pass: the routes follow all the same.
        the_loop.events.send(Event::InputWish(9));
        assert_eq!(the_loop.settle(), (0, 0));
        assert_eq!(
            route.carry(1, &pointer(), Instant::now(), None),
            Carried::Dropped
        );
    }

    /// A message that the headset of session 1 is on the head (`worn`) or not.
    fn presence(worn: bool) -> ClientMsg {
        ClientMsg::Presence {
            part: prostir_proto::state::Presence { worn },
        }
    }

    /// The loop builds its route table after the events and hands it to the router
    /// whole, a new one, only when it routes anything otherwise: the table before is
    /// left as it was, and one alike is not handed over at all.
    #[test]
    fn the_loop_replaces_the_route_table_whole_and_only_on_a_change() {
        let mut the_loop = Loop::with_session("routes-replaced", 0);
        let router = Arc::clone(&the_loop.brain.displays.as_ref().unwrap().router);
        assert_eq!(router.routes().version(), 0, "none yet");
        the_loop.say(presence(true));
        the_loop.settle();
        let first = router.routes();
        assert_eq!(first.version(), 1);
        assert!(first.get(1).is_some_and(|r| r.worn));
        assert!(Arc::ptr_eq(
            the_loop.brain.displays.as_ref().unwrap().routes(),
            &first
        ));

        // Nothing changed: the router keeps the very table it has.
        the_loop.say(presence(true));
        the_loop.settle();
        assert!(Arc::ptr_eq(&router.routes(), &first));

        // Taken off: a new table, the next; the one before is as it was.
        the_loop.say(presence(false));
        the_loop.settle();
        let off = router.routes();
        assert_eq!(off.version(), 2);
        assert!(off.get(1).is_some_and(|r| !r.worn));
        assert!(first.get(1).is_some_and(|r| r.worn), "not changed in place");
    }

    /// After every event of a sequence, the routes the router delivers by are those
    /// the loop builds from its sessions now: a headset taken off and put on, a monitor
    /// it is told of, a second session that opens (its route there before every stream
    /// starts over for it), whose headset the monitor is too big for, that ends and
    /// whose headset comes back in a session of its own, and the first that ends.
    #[test]
    fn the_routes_of_the_router_are_the_loops_after_every_event() {
        use prostir_proto::state::{Decoder, HeadsetCaps};

        use crate::platform::MonitorSpec;
        use crate::screen::ScreenId;

        let mut the_loop = Loop::with_session("routes-follow", 0);
        let router = Arc::clone(&the_loop.brain.displays.as_ref().unwrap().router);
        let follows = |the_loop: &Loop, what: &str| {
            let now = crate::sessions::routes(the_loop.brain.sessions.values());
            assert!(now.same(&router.routes()), "{what}");
        };
        let pass = |the_loop: &mut Loop| {
            assert!(the_loop.brain.turn(None, &the_loop.received, None));
        };
        let told = |session, id| {
            let routes = router.routes();
            let route = routes.get(session).expect("a session of the test");
            route.published.contains(&id)
        };
        for (worn, what) in [(false, "taken off"), (true, "put on"), (false, "off")] {
            the_loop.say(presence(worn));
            the_loop.settle();
            follows(&the_loop, what);
        }
        the_loop.say(presence(true));
        the_loop.settle();

        // A monitor that streams 1920 pixels wide: the pass tells the headset of it,
        // and it may get its stream.
        let monitor = ScreenId::saved(5);
        let spec = MonitorSpec {
            width: 1920,
            height: 1080,
            scale: 1.0,
        };
        let displays = the_loop.brain.displays.as_mut().unwrap();
        displays
            .add(monitor, spec, crate::displays::MONITORS_MAX)
            .unwrap();
        router.add_stream(monitor, prostir_proto::Codec::H264, "Prostir-1".into());
        router.on_event(
            monitor,
            crate::encoder::EncoderEvent::Size {
                width: 1920,
                height: 1080,
                kbps: 30_000,
                sharpens: false,
            },
        );
        let encoding = crate::worker::Encoding {
            encoder: "x264",
            codec: prostir_proto::Codec::H264,
            hardware: false,
            copies: false,
            note: None,
        };
        let started = crate::worker::Done::Started {
            id: monitor,
            attempt: 0,
            encoding,
        };
        the_loop.events.send(Event::Desk(0, started));
        the_loop.settle();
        pass(&mut the_loop);
        follows(&the_loop, "a monitor");
        assert!(told(1, monitor));

        // A second headset, which decodes no picture as wide, opens through the loop.
        let access = Access {
            role: role::GUEST,
            perms: 0,
        };
        let narrow = HeadsetCaps {
            decoders: vec![Decoder {
                codec: 0,
                max_w: 1280,
                max_h: 1080,
            }],
            ..HeadsetCaps::default()
        };
        let second = [8; 32];
        let session = Session::idle_as(2, access, narrow.clone());
        the_loop.brain.session_opened(second, session);
        follows(&the_loop, "a second session");
        let connected = || {
            let displays = the_loop.brain.displays.as_ref().unwrap();
            displays.connected_routed().last().copied()
        };
        assert_eq!(connected(), Some((2, true)), "routed before it connected");
        pass(&mut the_loop);
        follows(&the_loop, "the second told");
        assert!(!told(2, monitor), "too big for it");
        assert!(told(1, monitor));

        // It ends, and its headset comes back in a new session.
        the_loop
            .brain
            .end_session(second, None, api::Reason::Other, Ok(()));
        follows(&the_loop, "the second ended");
        assert!(router.routes().get(2).is_none());
        let session = Session::idle_as(3, access, narrow);
        the_loop.brain.session_opened(second, session);
        follows(&the_loop, "it came back");
        let connected = the_loop.brain.displays.as_ref().unwrap().connected_routed();
        assert_eq!(connected.last(), Some(&(3, true)));
        pass(&mut the_loop);
        follows(&the_loop, "the third told");

        // The first ends: nothing more goes to it.
        the_loop
            .brain
            .end_session(HEADSET, None, api::Reason::Other, Ok(()));
        follows(&the_loop, "the first ended");
        assert!(router.routes().get(1).is_none());
    }

    fn read(args: &[&str]) -> Result<Cli, clap::Error> {
        Cli::read_from(std::iter::once("prostir").chain(args.iter().copied()))
    }

    /// A new install starts with the session; an update from 0.1 as 0.1 did (its entry
    /// or socket there, or not); Hyprland's config is not set from here.
    #[test]
    fn autostart_at_the_first_start_of_0_2() {
        use super::autostart_at_first_start as on;
        // (ran before, available here, on now)
        assert!(on(false, true, false), "a new install");
        assert!(on(false, false, false), "a new install on Hyprland");
        assert!(on(true, true, true), "0.1 started with the session");
        assert!(!on(true, true, false), "0.1 did not: it stays off");
        assert!(
            on(true, false, false),
            "Hyprland: its config, and the notification"
        );
    }

    /// The settings window goes only with a Prostir that quits for good: asked to, or
    /// by a signal (the session ending); not one that gave up on the desktop or could
    /// not listen any more, which is started again.
    #[test]
    fn only_quitting_for_good_closes_the_window() {
        use super::quits_for_good as for_good;
        // (asked, signaled, desk gave up)
        assert!(for_good(true, false, false), "the tray's Quit, ctl quit");
        assert!(for_good(false, true, false), "a signal: the session ends");
        assert!(!for_good(false, false, true), "gave up on the desktop");
        assert!(!for_good(false, true, true), "gave up, then a signal");
        assert!(!for_good(true, false, true), "gave up, then asked");
        assert!(!for_good(false, false, false), "idle, or cannot listen");
    }

    /// `-v` and `--version` from every way in; `-m` stays the monitor.
    #[test]
    fn the_version_from_every_way_in() {
        let asks = |args: &[&str]| {
            let cli = read(args).unwrap_or_else(|e| panic!("{args:?}: {e}"));
            super::asks_version(&cli)
        };
        for args in [
            &["-v"][..],
            &["--version"],
            &["serve", "-v"],
            &["serve", "--version"],
            &["window", "--version"],
            &["ctl", "--version"],
            &["ctl", "-v"],
        ] {
            assert!(asks(args), "{args:?}");
        }
        for args in [
            &[][..],
            &["serve"],
            &["ctl", "status"],
            &["serve", "-m", "1920x1080"],
        ] {
            assert!(!asks(args), "{args:?}");
        }
        assert!(super::version_line().starts_with("Prostir 0."));
    }

    /// 0.1's `prostir -m 2560x1440` is `prostir serve -m 2560x1440`; a bare `prostir`
    /// and the commands are as they are; the help shows the options under `serve` only.
    #[test]
    fn serve_options_without_a_command_mean_serve() {
        let cli = read(&["-m", "2560x1440", "--software", "--linger", "5"]).unwrap();
        assert!(cli.old_options && cli.command.is_none());
        assert_eq!(cli.serve.monitors.len(), 1);
        assert!(cli.serve.software);
        assert_eq!(cli.serve.linger, 5);
        for args in [
            &[][..],
            &["-v"],
            &["serve", "-m", "2560x1440"],
            &["ctl", "status"],
        ] {
            assert!(!read(args).unwrap().old_options, "{args:?}");
        }
        // HEVC as people read it, h265 as before.
        for codec in ["hevc", "h265"] {
            let cli = read(&["serve", "--codec", codec]).unwrap();
            assert!(
                matches!(&cli.command, Some(Sub::Serve(a)) if matches!(a.codec, Some(super::CodecArg::H265))),
                "{codec}"
            );
        }
        let serve = read(&["serve", "--port", "1"]).unwrap();
        assert!(matches!(serve.command, Some(Sub::Serve(a)) if a.port == 1));
        assert!(
            read(&["-m", "2560x1440", "serve"]).is_err(),
            "one or the other"
        );
        let help = super::cli::command_line().render_long_help().to_string();
        assert!(!help.contains("--monitor"), "{help}");
        let mut line = super::cli::command_line();
        let serve_help = line
            .find_subcommand_mut("serve")
            .unwrap()
            .render_long_help();
        assert!(serve_help.to_string().contains("--monitor"));
    }

    /// Prostir's own lines at info, a dependency's only from warnings: zbus logs
    /// every call of the local API at info.
    #[test]
    fn dependencies_log_only_warnings() {
        let logger = env_logger::Builder::new()
            .parse_filters(&super::log_filter("info"))
            .build();
        let on = |target: &str, level: Level| {
            logger.enabled(&Metadata::builder().target(target).level(level).build())
        };
        assert!(on("prostir::session", Level::Info));
        assert!(on("prostir", Level::Info));
        // The window's and the translations' crates: their own names, Prostir's lines.
        assert!(on("prostir_window::run", Level::Info));
        assert!(on("prostir_lang", Level::Info));
        assert!(!on("prostir::session", Level::Debug));
        assert!(!on("zbus::object_server", Level::Info));
        assert!(!on("tracing::span", Level::Info));
        assert!(on("zbus::connection", Level::Warn));
    }

    /// The tray and the local API show the code of the pairing desk the control loop
    /// owns, from the turn of a headset that asks for the PC's code to the end of its
    /// attempt.
    #[test]
    fn the_tray_and_the_local_api_show_the_code_of_the_loops_desk() {
        let mut the_loop = Loop::new("pairing-code");
        the_loop.brain.open_pairing();
        let api_code = |the_loop: &Loop| {
            the_loop
                .brain
                .shown
                .as_ref()
                .and_then(|state| state.pairing.as_ref())
                .and_then(|pairing| pairing.pc_code.clone())
        };
        let (reply, answer) = std::sync::mpsc::sync_channel(1);
        let ask = pairing::Ask {
            headset_shows: false,
            name: "test headset".into(),
            typed_to: None,
            key: [0; 32],
            from: std::net::Ipv4Addr::LOCALHOST.into(),
            stop: prostir_proto::link::Closer::new(|| {}),
        };
        the_loop.events.send(Event::PairTurn { ask, reply });
        the_loop.settle();
        let Ok(pairing::Turn::Go(ticket)) = answer.try_recv() else {
            panic!("its turn")
        };
        let pairing::Code::Shown { code, .. } = ticket.code() else {
            panic!("the PC's code")
        };
        let shown = Some(format!("{} {}", &code[..3], &code[3..]));
        assert_eq!(the_loop.brain.control.shown_code, shown, "the tray");
        assert_eq!(api_code(&the_loop), shown, "the local API");
        assert!(ticket.end(pairing::Outcome::Failed));
        the_loop.settle();
        assert_eq!(the_loop.brain.control.shown_code, None, "the tray");
        assert_eq!(api_code(&the_loop), None, "the local API");
    }

    /// A headset asks the control loop for its turn to pair: the answer, in words.
    fn turn_asked(the_loop: &mut Loop, key: u8) -> &'static str {
        let (reply, answer) = std::sync::mpsc::sync_channel(1);
        let ask = pairing::Ask {
            headset_shows: false,
            name: "test headset".into(),
            typed_to: None,
            key: [key; 32],
            from: std::net::Ipv4Addr::LOCALHOST.into(),
            stop: prostir_proto::link::Closer::new(|| {}),
        };
        the_loop.events.send(Event::PairTurn { ask, reply });
        the_loop.settle();
        match answer.try_recv() {
            Ok(pairing::Turn::Go(ticket)) => {
                assert!(ticket.end(pairing::Outcome::NotAttempted));
                the_loop.settle();
                "go"
            }
            Ok(pairing::Turn::Closed) => "closed",
            Ok(pairing::Turn::Busy) => "busy",
            Ok(pairing::Turn::Paused(_)) => "paused",
            Err(_) => "none",
        }
    }

    /// The pairing window running out closes pairing as the control loop sees it: a
    /// headset that asks after it is told that pairing is closed.
    #[test]
    fn pairing_closes_when_its_window_runs_out() {
        let mut the_loop = Loop::new("pairing-runs-out");
        assert_eq!(turn_asked(&mut the_loop, 1), "closed");
        the_loop.brain.open_pairing();
        assert_eq!(turn_asked(&mut the_loop, 1), "go");
        // Its time is over now: the next pass closes it.
        the_loop
            .brain
            .door
            .open_pairing(Instant::now(), Duration::ZERO);
        the_loop.brain.pass();
        assert!(!the_loop.brain.door.pairing_open());
        assert_eq!(turn_asked(&mut the_loop, 1), "closed");
    }

    /// "Stop pairing" in the tray closes pairing as the control loop sees it, at once
    /// (a headset asking right after it is told so before the loop's next pass), and
    /// stops the attempt under way: its connection is closed.
    #[test]
    fn stop_pairing_in_the_tray_closes_pairing() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};
        let asking = |key: u8, stop: prostir_proto::link::Closer| pairing::Ask {
            headset_shows: false,
            name: "test headset".into(),
            typed_to: None,
            key: [key; 32],
            from: std::net::Ipv4Addr::LOCALHOST.into(),
            stop,
        };
        let mut the_loop = Loop::new("pairing-stopped");
        the_loop
            .events
            .send(Event::Tray(crate::platform::TrayCommand::PairNewHeadset));
        the_loop.settle();
        let closed = Arc::new(AtomicBool::new(false));
        let mark = Arc::clone(&closed);
        let (reply, answer) = std::sync::mpsc::sync_channel(1);
        let stop = prostir_proto::link::Closer::new(move || mark.store(true, Ordering::SeqCst));
        the_loop.events.send(Event::PairTurn {
            ask: asking(1, stop),
            reply,
        });
        the_loop.settle();
        let Ok(pairing::Turn::Go(mut ticket)) = answer.try_recv() else {
            panic!("its turn")
        };
        ticket.hold();
        the_loop
            .events
            .send(Event::Tray(crate::platform::TrayCommand::StopPairing));
        let (reply, answer) = std::sync::mpsc::sync_channel(1);
        the_loop.events.send(Event::PairTurn {
            ask: asking(2, prostir_proto::link::Closer::new(|| {})),
            reply,
        });
        the_loop.settle();
        assert!(closed.load(Ordering::SeqCst), "the attempt is stopped");
        assert!(
            matches!(answer.try_recv(), Ok(pairing::Turn::Closed)),
            "told at once"
        );
        drop(ticket);
        the_loop.settle();
        assert_eq!(turn_asked(&mut the_loop, 3), "closed");
        // Stopped, the desk is closed at once, not only at the loop's next pass.
        the_loop.brain.open_pairing();
        the_loop.brain.stop_pairing();
        let (reply, answer) = std::sync::mpsc::sync_channel(1);
        let ask = asking(4, prostir_proto::link::Closer::new(|| {}));
        the_loop.brain.pairing.ask(ask, reply, Instant::now());
        assert!(matches!(answer.try_recv(), Ok(pairing::Turn::Closed)));
    }

    /// A program that leaves when idle does not leave while it remembers wrong pairing
    /// codes: started afresh for the next connection, it would forget them and let a
    /// guesser start over. It leaves once the longest pause after the last one is over.
    #[test]
    fn wrong_pairing_codes_keep_the_program_until_their_pause_is_over() {
        let mut the_loop = Loop::new("remember-codes");
        let start = Instant::now();
        the_loop.brain.door = door::Door::new(find::PairingOpen::default(), true, start);
        let first_wait = Duration::from_secs(60);
        assert!(!the_loop.brain.leaves_at(start + first_wait));
        assert!(
            the_loop.brain.leaves_at(start + first_wait * 2),
            "with nothing to remember, it leaves"
        );
        the_loop.brain.open_pairing();
        for _ in 0..4 {
            let (reply, answer) = std::sync::mpsc::sync_channel(1);
            let ask = pairing::Ask {
                headset_shows: false,
                name: "guesser".into(),
                typed_to: None,
                key: [0; 32],
                from: std::net::Ipv4Addr::LOCALHOST.into(),
                stop: prostir_proto::link::Closer::new(|| {}),
            };
            the_loop.events.send(Event::PairTurn { ask, reply });
            the_loop.settle();
            let Ok(pairing::Turn::Go(ticket)) = answer.try_recv() else {
                panic!("a turn")
            };
            assert!(ticket.end(pairing::Outcome::Failed));
            the_loop.settle();
        }
        // Closed: the pairing window alone would keep the program.
        the_loop.brain.stop_pairing();
        let failed = Instant::now();
        let until = the_loop.brain.pairing.remember_until().unwrap();
        let longest = Duration::from_secs(900);
        assert!(until >= failed + longest - Duration::from_secs(1));
        for after in [Duration::ZERO, first_wait, longest - Duration::from_secs(1)] {
            assert!(!the_loop.brain.leaves_at(failed + after), "{after:?} after");
        }
        assert!(!the_loop.brain.leaves_at(until + first_wait));
        assert!(
            the_loop.brain.leaves_at(until + first_wait * 2),
            "it leaves once the pause is over"
        );
    }

    /// The control loop ends the program, to be started again, when the desktop's
    /// worker of its screens panics; not when one let go before does, nor when one
    /// ends without a panic (no desktop).
    #[test]
    fn the_loop_quits_when_the_desktop_worker_panics() {
        let mut the_loop = Loop::new("desk-panics");
        let displays = Displays::idle(&the_loop.events);
        // A headset's connection, as the router has it.
        let outbox = Arc::new(crate::outbox::Outbox::default());
        let route = crate::router::Route {
            tx: Arc::clone(&outbox),
            headset: prostir_proto::state::HeadsetCaps::default(),
            worn: true,
            published: std::collections::BTreeSet::new(),
        };
        let routes = displays.router.routes().with(1, route);
        displays.router.set_routes(Arc::new(routes));
        the_loop.brain.displays = Some(displays);
        let gone = |panicked| crate::worker::Done::Gone { panicked };
        the_loop.events.send(Event::Desk(1, gone(true)));
        the_loop.events.send(Event::Desk(0, gone(false)));
        the_loop.settle();
        assert!(
            !the_loop.brain.quit,
            "not the worker of its screens, or no panic"
        );
        assert!(outbox.sent().is_empty(), "nothing said");
        the_loop.events.send(Event::Desk(0, gone(true)));
        the_loop.settle();
        assert!(the_loop.brain.quit && the_loop.brain.desk_gave_up);
        // Said before the loop leaves, and so before the goodbye.
        let sent = outbox.sent();
        assert!(
            matches!(
                sent.as_slice(),
                [prostir_proto::HostMsg::Problem {
                    error: prostir_proto::state::ErrorCode::DESKTOP,
                    ..
                }]
            ),
            "{sent:?}"
        );
    }
}
