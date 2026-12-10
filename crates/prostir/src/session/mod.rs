//! One headset's session on the PC: its connection's two threads (the writer, which
//! paces what goes out, and the reader, which answers what is instant and hands the
//! rest to the control loop as events), what the headset said and was told, and the
//! watchers its preferences ask for. The control loop (`main.rs`) owns every session
//! and calls into it; nothing here waits for the headset.
//!
//! Each session is one headset's, next to the others: its own outbox, what it was
//! told, whether it is worn. What only one headset can have (the desktop's
//! arrangement, the PC's volume, the PC's end of the microphone, "No limits" for the
//! PC's limits) the control loop gives one session at a time (see [`Standing`]).

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use log::{debug, info, warn};
use prostir_proto::link::{Closer, Link, Via};
use prostir_proto::request::{Asked, Command, Outcome};
use prostir_proto::state::{
    self, Access, ErrorCode, HeadsetState, Part, ReqId, UpKind, caps, clip, permission, perms, role,
};
use prostir_proto::stats::Period;
use prostir_proto::volume::{Act, PcVolume};
use prostir_proto::{ClientMsg, HeadsetGoodbye, HostMsg, PcGoodbye};

use crate::api::{self, Answers, ApiError, CtlReply, Reply};
use crate::displays::Displays;
use crate::events::{Event, EventSink, Quota, SessionId};
use crate::input::route::{InputRoute, Places, Route};
use crate::platform::audio::SinkVolume;
use crate::platform::{notifications, sound_source};
use crate::router::Router;
use crate::screen::ScreenId;
use crate::store::Store;
use crate::{i18n, keep_screens, outbox, pacing, pairing, platform, publish, requests};

mod arranged;
mod handle;
mod link;
mod scene;
mod ups;
mod volume;

use link::{spawn_reader, spawn_writer};

/// Longest notification passed to the headset, in bytes.
const MAX_NOTICE: usize = 8 * 1024;

/// How often the writer looks at what TCP measures, while it sends.
const LOOK_AT_THE_LINK: Duration = Duration::from_millis(20);
/// How often the writer logs how it paced.
const PACING_REPORT_EVERY: Duration = Duration::from_secs(10);

/// After a goodbye, how long the headset has to read it and close the connection.
const GOODBYE_WAIT: Duration = Duration::from_secs(1);

/// Nothing at all from the headset for this long (it pings every second): the session
/// is over.
pub const SILENCE: Duration = Duration::from_secs(5);

/// A command the headset does not answer within this is given up (a late answer is
/// let go).
const COMMAND_ANSWER: Duration = Duration::from_secs(30);

/// Bytes a second in Mbit/s, for the log.
fn mbit(bytes_per_sec: u64) -> u64 {
    bytes_per_sec * 8 / 1_000_000
}

/// What the headset's goodbye means, for the log.
pub fn headset_left(reason: u8) -> &'static str {
    match HeadsetGoodbye::from_code(reason) {
        HeadsetGoodbye::Quit => "the headset app was closed",
        HeadsetGoodbye::OtherPc => "the headset chose another PC",
        HeadsetGoodbye::Forgotten => "the headset forgot this PC",
        HeadsetGoodbye::Other => "the headset ended the session",
    }
}

/// How the tray names the way the headset is connected.
pub fn via_name(via: Via) -> &'static str {
    match via {
        Via::Usb => "USB",
        Via::Network => "Wi-Fi",
    }
}

/// What a session has of what only one headset can have at a time, as the control
/// loop gives it (see `brain::roles`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Standing {
    /// The main session: its arrangement is the desktop's, its volume the PC's, and its
    /// "No limits" the PC's limits.
    pub main: bool,
    /// Its microphone is the PC's end of the headset microphone.
    pub mic: bool,
    /// The tray shows this headset, commands go to it, and it says when its battery
    /// is low: the main session, else the first.
    pub lead: bool,
    /// "No limits" of the main session, for the PC's limits.
    pub no_limits: bool,
}

/// What the tray shows of a headset.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrayLine {
    /// How it is connected.
    pub via: Option<&'static str>,
    /// Its "No limits", where it takes commands.
    pub no_limits: Option<bool>,
    /// Its microphone is on, but its system does not let it record.
    pub mic_denied: bool,
    /// Its battery: percent and whether it charges.
    pub battery: Option<(u8, bool)>,
}

/// The role and rights a headset has in its session: those of its line in
/// `settings.txt` (`configured`), but the main role only in the main session.
fn access_in(configured: Access, main: bool) -> Access {
    Access {
        role: if main && configured.is_main() {
            role::MAIN
        } else {
            role::GUEST
        },
        perms: configured.perms,
    }
}

/// One session's state on the PC: what the headset said and was told, the watchers
/// its preferences ask for, and the replies waiting for this pass's state to go first.
pub struct Session {
    pub id: SessionId,
    publisher: publish::Publisher,
    /// The role and rights of its line in `settings.txt`.
    pub configured: Access,
    standing: Standing,
    outbox: Arc<outbox::Outbox>,
    closer: Closer,
    writer: Option<JoinHandle<()>>,
    /// How the headset is connected, for the tray.
    via: &'static str,
    /// When the headset was taken off (as last reported by it).
    taken_off_at: Option<Instant>,
    /// Off the head and asleep (it said `Asleep`), until it says it is worn again.
    asleep: bool,
    /// The PC's volume is shared with this headset.
    shares_volume: bool,
    /// PC notifications passed to the headset, while it asks for them.
    notifications: Option<notifications::Watcher>,
    /// Which monitor the sound comes from, while the headset wants to know.
    sound_source: Option<sound_source::Watcher>,
    /// The monitor the sound comes from, as last looked at.
    sound_from: Option<ScreenId>,
    battery_warned: bool,
    /// Its microphone is on, but its system does not let it record.
    mic_denied: bool,
    /// Replies to send once the parts they changed went out.
    replies: Vec<HostMsg>,
    /// Requests whose answer waits for a job of the desktop's worker: the request,
    /// the job, and until when it may take.
    waiting: Vec<(ReqId, crate::worker::JobId, Instant)>,
    /// Commands sent to the headset without an answer yet: what each was, who waits
    /// for what came of it, and since when.
    commands: BTreeMap<ReqId, (String, Option<Reply>, Instant)>,
    /// Where the answers to them wait for the control loop's pass (see `set_answers`).
    answers: Answers,
    last_command: u32,
    /// The headset's sound device and the logic of one volume, where both can.
    volume: Option<(SinkVolume, PcVolume)>,
    /// Up streams the headset started, which its reader takes (see `ups.rs`).
    ups: Arc<ups::Ups>,
    /// It tried to use the mouse without the right since the control loop last looked
    /// (see `allow_input`).
    wants_input: bool,
    /// The log said it has no right to the mouse.
    no_input_said: bool,
    /// Where its reader hands the headset's input, and the displays as the route has
    /// them (see `input::route`): published again whenever its rights, whether it is
    /// worn or the displays change, before anything is let go for that.
    route: Arc<Route>,
    places: Arc<Places>,
    /// Its places in the control loop's queue and the input thread's (see
    /// `events::Quota`).
    quota: Arc<Quota>,
    input_quota: Arc<Quota>,
    /// Its newest gaze and battery, waiting for the control loop (see `link::Latest`).
    latest: Arc<link::Latest>,
    /// Its newest `Arrange`, and the newest the desktop's layout answers.
    arranged: arranged::Arranged<crate::worker::Mark>,
}

/// A session that said goodbye: the headset has a moment to read it and close the
/// connection, and what it still sends is read and dropped meanwhile, so a reset
/// cannot throw the goodbye away.
pub struct Closing {
    pub id: SessionId,
    /// Closed by then whatever the headset does.
    pub until: Instant,
    closer: Closer,
    writer: Option<JoinHandle<()>>,
}

impl Closing {
    /// Closes the connection and waits for the writer, which has nothing left to send.
    pub fn done(mut self) {
        self.closer.close();
        if let Some(w) = self.writer.take() {
            let _ = w.join();
        }
    }
}

/// The headset's battery is low: say so on the PC, where the user is looking.
fn notify_battery(percent: u8) {
    let body = i18n::f("pc-session-headset-battery", &[("percent", percent.into())]);
    platform::dialogs::notify(i18n::t("pc-session-the-headset-battery-is-low"), &body);
}

impl Session {
    /// Opens session `id` on a connection set up and trusted, with what it has of the
    /// jobs only one headset can have (`standing`): the snapshot first, then the writer
    /// and the reader, and every stream starts over for this headset. The streams go
    /// in a codec this headset and those of the other sessions (`others`) decode.
    #[expect(
        clippy::too_many_arguments,
        reason = "what a session starts from, each from its own owner"
    )]
    pub fn start(
        id: SessionId,
        conn: pairing::Connection,
        open: &[Part],
        standing: Standing,
        others: &[state::HeadsetCaps],
        displays: &mut Displays,
        store: &Store,
        events: &EventSink,
    ) -> Result<Self> {
        let pairing::Connection {
            link:
                Link {
                    sender,
                    receiver,
                    closer,
                    peer,
                },
            mut packets,
            ..
        } = conn;
        let via = via_name(peer.via);
        // What the headset said about itself; without it there is no session.
        let headset = HeadsetState::from_open(open).context("the headset's Open")?;
        let configured = store.access_of(&peer.key);
        let main = standing.main && configured.is_main();
        let standing = Standing {
            main,
            // The main session's own.
            no_limits: if main {
                headset.prefs.unwrap_or_default().no_limits
            } else {
                standing.no_limits
            },
            ..standing
        };
        let mut publisher = publish::Publisher::new(headset, access_in(configured, main));
        let mut headsets = others.to_vec();
        headsets.push(publisher.caps().clone());
        displays.fit_codec(&headsets);
        let outbox = Arc::new(outbox::Outbox::default());
        // The session opens now that it can be served: the monitors exist, and the
        // writer (which also pings) starts below. The headset counts silence from
        // here. The snapshot is the first message, before any stream can start.
        // The headset's sound device, where the PC can follow its volume: with the main
        // headset only (a guest's volume does not move the PC's, nor is it asked to).
        let sink = SinkVolume::open().filter(|_| main);
        let shares_volume = sink.is_some();
        let snapshot = publisher.snapshot(&publish::Sources {
            displays,
            wanted: &store.wanted(),
            focus: None,
            sound_from: None,
            volume: shares_volume,
            mic: standing.mic,
            no_limits: standing.no_limits,
            arranged: 0,
        })?;
        outbox.control(snapshot);
        packets.set_limits(ClientMsg::limits(true));
        // The input goes from the reader's first message on, as the snapshot has it.
        let places = displays.input_places();
        let route = Arc::new(Route::new(displays.input_sender()));
        route.publish(InputRoute {
            places: Arc::clone(&places),
            input: publisher.access.may(perms::INPUT),
            worn: worn(&publisher.headset),
        });
        let quota = Quota::new();
        let input_quota = Quota::with(crate::input::INPUT_IN_FLIGHT);
        let latest = Arc::new(link::Latest::default());
        let writer = spawn_writer(outbox.clone(), sender, closer.clone(), peer.via)?;
        let ups = Arc::new(ups::Ups::new(
            publisher.access.may(perms::MIC),
            standing.mic,
        ));
        let reader = spawn_reader(
            id,
            receiver,
            packets,
            link::Shared {
                outbox: outbox.clone(),
                router: displays.router.clone(),
                ups: ups.clone(),
                mic: displays.mic_tap(),
                route: Arc::clone(&route),
                quota: Arc::clone(&quota),
                input_quota: Arc::clone(&input_quota),
                latest: Arc::clone(&latest),
            },
            events.clone(),
        );
        if let Err(e) = reader {
            outbox.close();
            closer.close();
            let _ = writer.join();
            return Err(e);
        }

        let worn = worn(&publisher.headset);
        // Whether the pointer goes apart from the pictures, with this headset counted:
        // decided before it has a route, so a headset that does not draw the pointer
        // is never told where it is.
        displays.cursor_follow(&headsets);
        // Until it says where it looks, every stream gets every frame.
        displays.levels_attach(id, publisher.caps(), worn);
        // The first headset: the report counts from now.
        displays.reports_attach();
        // Streams too big for every headset stand failed in the first `Displays` after
        // the snapshot, before anything of them could go. The streams go to it once
        // the control loop has its route (see `sessions::routes`), and every stream
        // starts over for it then (`Displays::headset_connected`).
        displays.fits_attach(id, publisher.caps());
        let mut session = Session {
            id,
            publisher,
            configured,
            standing,
            outbox,
            closer,
            writer: Some(writer),
            via,
            taken_off_at: (!worn).then(Instant::now),
            asleep: false,
            shares_volume,
            notifications: None,
            sound_source: None,
            sound_from: None,
            battery_warned: false,
            mic_denied: false,
            replies: Vec::new(),
            waiting: Vec::new(),
            commands: BTreeMap::new(),
            answers: Answers::default(),
            last_command: 0,
            volume: None,
            ups,
            wants_input: false,
            no_input_said: false,
            route,
            places,
            quota,
            input_quota,
            latest,
            arranged: arranged::Arranged::default(),
        };
        // One volume for the PC's slider and the headset's buttons, where both can.
        if session.publisher.caps().has(caps::headset::VOLUME) {
            session.volume = sink.map(|sink| (sink, PcVolume::default()));
        }
        // The first headset brings its level to the PC; one that comes while others
        // listen takes the PC's instead, so their sound does not jump.
        let opened_with = session.publisher.headset.volume;
        match opened_with {
            Some(v) if others.is_empty() => session.volume_from_headset(v),
            _ => session.take_pc_volume(),
        }
        session.headset_changed(displays);
        let _ = session.publish(displays, store, None);
        crate::usage::headset_connected(store.wanted().count);
        Ok(session)
    }

    /// The headset's own "No limits".
    pub fn no_limits(&self) -> bool {
        self.publisher.prefs().no_limits
    }

    /// Its microphone's switch is on (it reaches the PC only in the session the
    /// control loop gives the microphone, and with the right to it).
    pub fn mic_on(&self) -> bool {
        self.publisher
            .headset
            .up
            .get(&UpKind::Mic)
            .is_some_and(|m| m.switch)
    }

    /// The headset streams its microphone now.
    pub fn mic_streams(&self) -> bool {
        self.ups.mic_streams()
    }

    /// What the headset can do.
    pub fn caps(&self) -> &state::HeadsetCaps {
        self.publisher.caps()
    }

    /// How the monitors stand, as the headset last said, if it shows its arrangement to
    /// the PC (feature 80).
    pub fn scene(&self) -> Option<&state::Scene> {
        self.publisher
            .headset
            .scene
            .as_deref()
            .filter(|_| self.publisher.caps().has(caps::headset::SCENE))
    }

    /// The scene as the local API shows it, while this session is connected: its `seq`
    /// counted from `base`, the number the local API gives the headset's own 0 (see
    /// `local::SceneEpoch`).
    pub fn api_scene(&self, base: u32) -> Option<api::Scene> {
        self.scene().map(|s| scene::api_scene(s, base, true))
    }

    /// The main session: its arrangement is the desktop's, the PC's editor works on it.
    pub fn is_main(&self) -> bool {
        self.standing.main
    }

    /// It places a monitor added from the PC itself once it shows it, also before its
    /// first `Arrange` (see `places_monitors`).
    pub fn places_monitors(&self) -> bool {
        places_monitors(self.standing.main, self.worn(), self.publisher.caps())
    }

    /// The headset is connected over USB.
    pub fn by_usb(&self) -> bool {
        self.via == via_name(Via::Usb)
    }

    /// On the head (a headset that never said counts as worn).
    pub fn worn(&self) -> bool {
        self.taken_off_at.is_none()
    }

    /// Off the head and asleep: it does not come back by itself soon.
    pub fn asleep(&self) -> bool {
        self.asleep
    }

    /// How long the headset has been off the head, if it is.
    pub fn taken_off_for(&self) -> Option<Duration> {
        self.taken_off_at.map(|t| t.elapsed())
    }

    /// Since when the headset has been off the head, if it is.
    pub fn taken_off_at(&self) -> Option<Instant> {
        self.taken_off_at
    }

    /// Where what the PC makes goes for this headset, as the session stands now: its
    /// outbox, what it decodes, whether it is on the head, and the displays it was told
    /// of (see `sessions::routes`).
    pub fn streams_route(&self) -> crate::router::Route {
        crate::router::Route {
            tx: Arc::clone(&self.outbox),
            headset: self.publisher.caps().clone(),
            worn: self.worn(),
            published: self
                .publisher
                .streamable()
                .map(ScreenId::from_wire)
                .collect(),
        }
    }

    /// Where the answers to commands go: they wait for the end of the control loop's
    /// pass, so a reply never goes out before the state that shows what it changed.
    pub fn set_answers(&mut self, answers: Answers) {
        self.answers = answers;
    }

    /// Whether the headset has right `perm` now.
    pub fn may(&self, perm: u32) -> bool {
        self.publisher.access.may(perm)
    }

    /// Sends `msg` to the headset in the control lane, after what went before it.
    pub fn send(&self, msg: HostMsg) {
        self.outbox.control(msg);
    }

    /// What the PC allows this headset, as its limits say now.
    pub fn limits(&self, displays: &Displays) -> state::Limits {
        self.publisher.limits(displays, self.standing.no_limits)
    }

    /// The session as the local API shows it.
    pub fn api_session(&self) -> api::Session {
        let headset = &self.publisher.headset;
        let line = self.tray_line();
        let mic = headset.up.get(&UpKind::Mic);
        let profiles: Vec<String> = headset
            .profiles
            .iter()
            .flat_map(|p| &p.list)
            .map(|p| p.name.clone())
            .collect();
        // The one in use by what `profile` takes: its name, else its number.
        let profile = headset
            .profiles
            .as_ref()
            .and_then(|p| p.active)
            .map(usize::from)
            .filter(|i| *i < profiles.len())
            .map(|i| match profiles[i].as_str() {
                "" => (i + 1).to_string(),
                name => name.to_owned(),
            });
        api::Session {
            via: match self.via {
                "USB" => api::Via::Usb,
                _ => api::Via::Wifi,
            },
            worn: self.worn(),
            battery: line
                .battery
                .map(|(percent, charging)| api::Battery { percent, charging }),
            profile,
            profiles,
            mic_allowed: mic.and_then(|m| match m.permission {
                permission::GRANTED => Some(true),
                permission::DENIED => Some(false),
                _ => None,
            }),
            mic_on: self.mic_on(),
            main: self.standing.main,
            commands: self.publisher.caps().has(caps::headset::COMMANDS),
            no_limits: line.no_limits,
        }
    }

    /// The headset's volume, while the PC's follows it.
    pub fn shared_volume(&self) -> Option<api::Volume> {
        self.volume.as_ref()?;
        let v = self.publisher.headset.volume?;
        Some(api::Volume {
            level: v.level,
            muted: v.muted,
        })
    }

    /// What the tray shows of this headset.
    pub fn tray_line(&self) -> TrayLine {
        let headset = &self.publisher.headset;
        let mic = headset.up.get(&UpKind::Mic);
        TrayLine {
            via: Some(self.via),
            no_limits: self
                .publisher
                .caps()
                .has(caps::headset::COMMANDS)
                .then(|| self.no_limits()),
            mic_denied: mic.is_some_and(|m| m.switch && m.permission == permission::DENIED),
            battery: headset.battery.map(|b| (b.percent, b.charging)),
        }
    }

    /// What the session has now of the jobs only one headset can have. Made the main
    /// one, it takes the PC's volume over (from its own level); no longer the main
    /// one, its volume is its own again. Its `Access` and the PC's capabilities go out
    /// with the next pass.
    pub fn set_standing(&mut self, standing: Standing) {
        let main = standing.main && self.configured.is_main();
        let standing = Standing { main, ..standing };
        if standing == self.standing {
            return;
        }
        let was_main = self.standing.main;
        self.standing = standing;
        self.ups.set_mic(standing.mic);
        self.publisher.access = access_in(self.configured, main);
        self.publish_route();
        if main == was_main {
            return;
        }
        info!(
            "session {}: {}",
            self.id,
            if main {
                "the main headset now"
            } else {
                "a guest now"
            }
        );
        let sink = SinkVolume::open().filter(|_| main);
        self.shares_volume = sink.is_some();
        self.volume = sink
            .filter(|_| self.publisher.caps().has(caps::headset::VOLUME))
            .map(|sink| (sink, PcVolume::default()));
        // The PC's sound does not jump to this headset's level: the headset is asked
        // to take the PC's.
        self.take_pc_volume();
    }

    /// Its line in `settings.txt` changed (the input right given or taken at the PC):
    /// its rights from now on. Its `Access` and the PC's capabilities go out with the
    /// next pass.
    ///
    /// The input route has them at once: the reader's next event is checked against
    /// them, before the control loop lets go of what the session holds.
    pub fn set_configured(&mut self, configured: Access) {
        self.configured = configured;
        self.publisher.access = access_in(configured, self.standing.main);
        self.no_input_said = false;
        self.publish_route();
    }

    /// The newest gaze and battery its reader kept (see `Event::Latest`), to handle as
    /// its messages.
    pub fn take_latest(&self) -> [Option<ClientMsg>; 2] {
        self.latest.take()
    }

    /// Whether it tried to use the mouse without the right since the last look.
    pub fn take_input_wish(&mut self) -> bool {
        std::mem::take(&mut self.wants_input)
    }

    /// Its reader refused the headset's input for want of the right (see
    /// `Event::InputWish`): said in the log once a session, as a ray sends many a
    /// second.
    pub fn no_input_right(&mut self) {
        if !std::mem::replace(&mut self.no_input_said, true) {
            info!("the headset has no right to move the mouse");
        }
    }

    /// The displays the headsets are shown, on the desktop, as `places` has them now
    /// (see `Displays::input_places`): the input route has them at once.
    pub fn set_places(&mut self, places: &Arc<Places>) {
        if !Arc::ptr_eq(&self.places, places) {
            self.places = Arc::clone(places);
            self.publish_route();
        }
    }

    /// The input route as the session stands now, for its reader's next event.
    fn publish_route(&self) {
        self.route.publish(InputRoute {
            places: Arc::clone(&self.places),
            input: self.may(perms::INPUT),
            worn: self.worn(),
        });
    }

    /// Ends the session. With `goodbye` the headset is told why and gets a moment to
    /// read it (the [`Closing`] returned); without, the connection closes now. The
    /// other sessions go on: only this one's headset leaves the router.
    pub fn finish(
        mut self,
        goodbye: Option<PcGoodbye>,
        displays: &mut Displays,
    ) -> Option<Closing> {
        self.end();
        // Its input stops from the reader's next event, before what it holds is let
        // go; its reader stops waiting for the control loop.
        self.route.close();
        self.quota.close();
        self.input_quota.close();
        displays.fits_detach(self.id);
        displays.levels_detach(self.id);
        displays.keyframes_detach(self.id);
        displays.input(crate::input::Ev::Release { from: self.id });
        let closing = Closing {
            id: self.id,
            until: Instant::now() + GOODBYE_WAIT,
            closer: self.closer.clone(),
            writer: self.writer.take(),
        };
        match goodbye {
            Some(reason) => {
                info!("saying goodbye to the headset ({reason:?})");
                self.outbox.say_goodbye(reason);
                Some(closing)
            }
            None => {
                self.outbox.close();
                closing.done();
                None
            }
        }
    }

    /// Sends the commands waiting for the headset; gives up on those it did not answer
    /// in time.
    pub fn commands_due(&mut self, waiting: &mut VecDeque<(Asked<Command>, Option<Reply>)>) {
        let takes = self.publisher.caps().has(caps::headset::COMMANDS);
        for (asked, reply) in waiting.drain(..) {
            let what = format!("{asked:?}");
            if !takes {
                info!("{what}: the headset takes no commands");
                if let Some(r) = reply {
                    self.answers.push(
                        r,
                        CtlReply::failed(
                            ApiError::Unsupported,
                            i18n::t("pc-session-the-headset-takes-no-commands"),
                        ),
                    );
                }
                continue;
            }
            // The editor's commands go only to a headset that shows its arrangement (an
            // older one would answer `UNSUPPORTED` as well).
            if matches!(
                &asked,
                Asked::Known(
                    Command::Place { .. } | Command::Curve { .. } | Command::Radius { .. }
                )
            ) && !self.publisher.caps().has(caps::headset::SCENE)
            {
                info!("{what}: the headset does not show its arrangement to the PC");
                if let Some(r) = reply {
                    self.answers.push(
                        r,
                        CtlReply::failed(
                            ApiError::Unsupported,
                            i18n::t("pc-local-the-headset-does-not-show-its-arrangement"),
                        ),
                    );
                }
                continue;
            }
            // One that cannot go as it is gets an answer, and the session goes on.
            if let Asked::Known(command) = &asked
                && let Err(why) = crate::local::fits_the_wire(command)
            {
                warn!("{what}: {}", why.text);
                if let Some(r) = reply {
                    self.answers.push(r, CtlReply::Failed(why));
                }
                continue;
            }
            self.last_command += 1;
            let req = ReqId(self.last_command);
            info!("command {} for the headset: {what}", req.0);
            self.outbox.control(HostMsg::Command { req, asked });
            self.commands.insert(req, (what, reply, Instant::now()));
        }
        let late: Vec<ReqId> = self
            .commands
            .iter()
            .filter(|(_, (_, _, at))| at.elapsed() >= COMMAND_ANSWER)
            .map(|(req, _)| *req)
            .collect();
        for req in late {
            if let Some((what, reply, _)) = self.commands.remove(&req) {
                warn!("command {} ({what}): the headset does not answer", req.0);
                if let Some(r) = reply {
                    self.answers.push(
                        r,
                        CtlReply::failed(
                            ApiError::TimedOut,
                            i18n::t("pc-session-the-headset-does-not-answer"),
                        ),
                    );
                }
            }
        }
    }

    /// The session is over: commands still waiting get no answer.
    fn end(&mut self) {
        for (_, (what, reply, _)) in std::mem::take(&mut self.commands) {
            info!("{what}: the headset left");
            if let Some(r) = reply {
                self.answers.push(
                    r,
                    CtlReply::failed(
                        ApiError::Disconnected,
                        i18n::t("pc-session-the-headset-disconnected"),
                    ),
                );
            }
        }
    }

    /// The answer to a request that waited for job `job` of the desktop's worker:
    /// whether it was this session's.
    pub fn job_done(&mut self, job: crate::worker::JobId, outcome: &Outcome) -> bool {
        let Some(i) = self.waiting.iter().position(|(_, j, _)| *j == job) else {
            return false;
        };
        let (req, _, _) = self.waiting.remove(i);
        if let Outcome::Failed { detail, .. } = outcome {
            warn!("request {}: {detail}", req.0);
        }
        info!("request {}: answered", req.0);
        self.replies.push(HostMsg::Reply {
            req,
            outcome: outcome.clone(),
        });
        true
    }

    /// When a request waiting for the desktop has waited long enough.
    pub fn waiting_until(&self) -> Option<Instant> {
        self.waiting.iter().map(|(_, _, until)| *until).min()
    }

    /// Requests that waited for the desktop until `now` (all of them with `all`, the
    /// desktop not responding) fail with `DESKTOP`: their jobs, which nobody waits for
    /// now.
    pub fn give_up_waiting(&mut self, now: Instant, all: bool) -> Vec<crate::worker::JobId> {
        let (over, still): (Vec<_>, Vec<_>) = std::mem::take(&mut self.waiting)
            .into_iter()
            .partition(|(_, _, until)| all || *until <= now);
        self.waiting = still;
        let jobs = over.iter().map(|(_, job, _)| *job).collect();
        for (req, _, _) in over {
            warn!("request {}: the desktop does not respond", req.0);
            self.replies.push(HostMsg::Reply {
                req,
                outcome: Outcome::failed(ErrorCode::DESKTOP, &desktop_not_responding()),
            });
        }
        jobs
    }

    /// Tells the headset what changed, then the replies: whether anything changed (its
    /// route may have, see [`Session::streams_route`]).
    pub fn publish(&mut self, displays: &Displays, store: &Store, focus: Option<ScreenId>) -> bool {
        let arranged = self.arranged.answered(|mark| displays.desk().did(mark));
        let sources = publish::Sources {
            displays,
            wanted: &store.wanted(),
            focus,
            sound_from: self.sound_from,
            volume: self.shares_volume,
            mic: self.standing.mic,
            no_limits: self.standing.no_limits,
            arranged,
        };
        // The streams of displays listed only now go to it once the control loop has
        // its route again (see `sessions::routes`): after the list, which their start
        // must not overtake.
        let changed = self.publisher.changed(&sources);
        let told = !changed.is_empty();
        for msg in changed {
            self.outbox.control(msg);
        }
        for reply in self.replies.drain(..) {
            self.outbox.control(reply);
        }
        told
    }
}

#[cfg(test)]
impl Session {
    /// A session that is open on no connection, with `access`, for tests of the
    /// control loop: the headset is worn, nothing is sent anywhere, and no watcher
    /// of the PC's notifications or sound runs.
    pub(crate) fn idle(id: SessionId, access: Access) -> Self {
        Session {
            id,
            publisher: publish::Publisher::new(HeadsetState::default(), access),
            configured: access,
            standing: Standing::default(),
            outbox: Arc::new(outbox::Outbox::default()),
            closer: Closer::new(|| {}),
            writer: None,
            via: "test",
            taken_off_at: None,
            asleep: false,
            shares_volume: false,
            notifications: None,
            sound_source: None,
            sound_from: None,
            battery_warned: false,
            mic_denied: false,
            replies: Vec::new(),
            waiting: Vec::new(),
            commands: BTreeMap::new(),
            answers: Answers::default(),
            last_command: 0,
            volume: None,
            ups: Arc::new(ups::Ups::new(false, false)),
            wants_input: false,
            no_input_said: false,
            route: Arc::new(Route::new(crate::input::InputSender::watched().0)),
            places: Arc::default(),
            quota: Quota::new(),
            input_quota: Quota::with(crate::input::INPUT_IN_FLIGHT),
            latest: Arc::default(),
            arranged: arranged::Arranged::default(),
        }
    }

    /// The same, of a headset that can do what `caps` says.
    pub(crate) fn idle_as(id: SessionId, access: Access, caps: state::HeadsetCaps) -> Self {
        let headset = HeadsetState {
            caps: Some(caps),
            ..HeadsetState::default()
        };
        Session {
            publisher: publish::Publisher::new(headset, access),
            ..Self::idle(id, access)
        }
    }

    /// Its input route, as its reader has it.
    pub(crate) fn route(&self) -> &Arc<Route> {
        &self.route
    }

    /// Keeps `msg` as its reader does a gaze or a battery (see `link::Latest`).
    pub(crate) fn keep_latest(&self, msg: ClientMsg) -> bool {
        self.latest.keep(msg)
    }
}

/// What the headset and the person at the PC are told while the desktop does not
/// respond.
pub fn desktop_not_responding() -> String {
    i18n::t("pc-session-the-desktop-does-not-respond").into()
}

/// Whether a headset (the main one if `main`, on the head if `worn`, able to do what
/// `can` says) places a monitor added from the PC itself: the PC then waits for that
/// place before it shows the monitor on the desktop. The current headset app shows its
/// arrangement to the PC (feature 80) and sends an `Arrange` with every monitor's place
/// once the arrangement held still, the first one only after every monitor streams. A
/// guest's arrangement does not move the desktop; a headset off the head or without
/// feature 80 (another app, a tool) may never send one, and is waited for only once it
/// sent where the monitors stand (see `Displays::set_layout`).
fn places_monitors(main: bool, worn: bool, can: &state::HeadsetCaps) -> bool {
    main && worn && can.has(caps::headset::SCENE)
}

/// Whether the headset is on the head, as it last said (one that never said counts as
/// worn).
fn worn(headset: &HeadsetState) -> bool {
    headset.presence.is_none_or(|p| p.worn)
}

#[cfg(test)]
mod tests {
    use prostir_proto::state::Presence;

    use super::*;
    use crate::input::route::Carried;
    use crate::input::route::tests::{one_display, to};

    fn with(perms: u32) -> Access {
        Access {
            role: role::GUEST,
            perms,
        }
    }

    /// Only the main headset, on the head, that shows its arrangement to the PC places
    /// a monitor added from the PC before its first arrangement.
    #[test]
    fn who_places_a_monitor_added_from_the_pc() {
        let scene = state::HeadsetCaps {
            features: vec![caps::headset::SCENE],
            ..state::HeadsetCaps::default()
        };
        let plain = state::HeadsetCaps::default();
        assert!(places_monitors(true, true, &scene));
        assert!(!places_monitors(false, true, &scene), "a guest");
        assert!(!places_monitors(true, false, &scene), "taken off");
        assert!(!places_monitors(true, true, &plain), "without feature 80");
    }

    /// The session's input route has its rights, whether its headset is worn and
    /// whether it goes on as soon as they change: the reader's next move is checked
    /// against them, before anything is let go.
    #[test]
    fn the_input_route_follows_the_session() {
        let (events, _rx) = crate::events::channel();
        let mut displays = Displays::idle(&events);
        let mut s = Session::idle(1, with(perms::INPUT));
        s.set_places(&one_display());
        let route = Arc::clone(&s.route);
        let now = Instant::now();
        assert_eq!(route.carry(1, &to(1), now, None), Carried::Sent);

        s.set_configured(with(0));
        assert_eq!(
            route.carry(1, &to(1), now, None),
            Carried::Wish,
            "taken away"
        );
        s.set_configured(with(perms::INPUT));
        assert_eq!(
            route.carry(1, &to(1), now, None),
            Carried::Sent,
            "given back"
        );

        s.publisher.headset.presence = Some(Presence { worn: false });
        s.headset_changed(&mut displays);
        assert_eq!(
            route.carry(1, &to(1), now, None),
            Carried::Dropped,
            "taken off"
        );
        s.publisher.headset.presence = Some(Presence { worn: true });
        s.headset_changed(&mut displays);
        assert_eq!(
            route.carry(1, &to(1), now, None),
            Carried::Sent,
            "worn again"
        );

        let quota = Arc::clone(&s.quota);
        let input_quota = Arc::clone(&s.input_quota);
        assert!(s.finish(None, &mut displays).is_none());
        assert_eq!(route.carry(1, &to(1), now, None), Carried::Dropped, "ended");
        assert!(quota.take().is_none(), "its reader waits for nothing");
        assert!(matches!(
            input_quota.take_within(Duration::ZERO),
            crate::events::Took::Closed
        ));
    }
}
