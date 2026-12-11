//! The local API in the control loop: each request of `prostir ctl`, the settings
//! window or a script carried out (see `crate::api` for what there is), the state
//! they see built from what the control loop owns, and what happens to the headsets
//! told as events.
//!
//! A request that changes the PC's state is answered in the same pass, after the
//! state that shows the change went out; a command for the headset is answered when
//! the headset answers. The person at the PC asks as the owner (every right); a
//! command for the headset goes to the main headset only: a guest is someone else's
//! headset, so with only guests connected it is refused (`NotAllowed`).

use std::sync::Arc;
use std::time::Instant;

use log::{info, warn};
use prostir_proto::Codec;
use prostir_proto::request::{Asked, Command, Request as HeadsetRequest};
use prostir_proto::state::{self as wire, DisplayId, HeadsetCaps, Limits, Mode, caps};

use crate::api::{self, ApiError, CodecChoice, CtlReply, Failure, Reply, Request};
use crate::events::SessionId;
use crate::i18n::t;
use crate::platform::{self, MonitorSpec};
use crate::screen::ScreenId;
use crate::worker::JobId;
use crate::{Brain, brain, errors, publish, requests};

/// The command for the headset a request is, if it is one.
fn command_of(request: &Request) -> Option<Command> {
    Some(match request {
        Request::Recenter => Command::Recenter,
        Request::LineUp => Command::LineUp,
        Request::ShowMouse => Command::ShowMouse,
        Request::ResetArrangement => Command::ResetArrangement,
        Request::Profile { name } => Command::Profile { name: name.clone() },
        Request::RenameProfile { profile, name } => Command::RenameProfile {
            profile: profile.clone(),
            name: name.clone(),
        },
        Request::Cinema { on } => Command::Cinema { on: *on },
        Request::Focus { on } => Command::FocusMode { on: *on },
        Request::Follow { on } => Command::Follow { on: *on },
        Request::NoLimits { on } => Command::NoLimits { on: *on },
        Request::Lock { on } => Command::Lock { on: *on },
        Request::Preset { preset } => Command::Preset { preset: *preset },
        _ => return None,
    })
}

/// Whether `command` can go to the headset as it is: its arguments within what the
/// protocol carries (a profile's name of 64 bytes at most), else why not.
pub fn fits_the_wire(command: &Command) -> Result<(), Failure> {
    let long = |name: &String| name.len() > wire::MAX_DISPLAY_NAME;
    let too_long = match command {
        Command::Profile { name } => long(name),
        Command::RenameProfile { profile, name } => long(profile) || long(name),
        _ => false,
    };
    if too_long {
        return Err(Failure::new(
            ApiError::BadArgument,
            crate::i18n::f(
                "pc-local-a-profile-s-name-is-too",
                &[("max", wire::MAX_DISPLAY_NAME.into())],
            ),
        ));
    }
    let msg = prostir_proto::HostMsg::Command {
        req: wire::ReqId(0),
        asked: Asked::Known(command.clone()),
    };
    msg.encode().map(drop).map_err(|e| {
        Failure::new(
            ApiError::BadArgument,
            crate::i18n::f(
                "pc-local-the-command-does-not-fit",
                &[("why", e.to_string().into())],
            ),
        )
    })
}

/// The most a distance or width in a request may be, metres: far past what a headset
/// takes, so a number that is no millimetres of 32 bits never gets to the headset.
const MOST_METRES: f64 = 1000.0;

/// `m` metres as millimetres, if it is a length a monitor can have (above 0).
fn millimetres(m: f64) -> Option<u32> {
    (m.is_finite() && m > 0.0 && m <= MOST_METRES).then(|| (m * 1000.0).round().max(1.0) as u32)
}

/// `degrees` as hundredths of a degree, if they are within `most` (hundredths) either
/// way.
fn hundredths(degrees: f64, most: i32) -> Option<i32> {
    let h = (degrees * 100.0).round();
    (degrees.is_finite() && h.abs() <= f64::from(most)).then_some(h as i32)
}

/// What the PC itself can show: its own displays and window panels, any codec.
fn pc_caps() -> HeadsetCaps {
    HeadsetCaps {
        features: vec![caps::headset::PHYSICAL, caps::headset::WINDOWS],
        ..HeadsetCaps::default()
    }
}

/// What the PC allows any headset, for a request without one.
fn pc_limits(codec: Codec) -> Limits {
    publish::limits(wire::Prefs::default(), &pc_caps(), codec)
}

fn done() -> CtlReply {
    CtlReply::Done
}

fn unsupported(text: &str) -> CtlReply {
    CtlReply::failed(ApiError::Unsupported, text)
}

/// The failure for `e` (a `UserError` somewhere in its chain names it).
/// The failure for `e`: its name, and the text of the `UserError` in it (in the PC's
/// language); what lay under it (a tool's output, say) goes to the log only.
fn failed(e: &anyhow::Error) -> CtlReply {
    warn!("local API: {e:#}");
    let text = e.downcast_ref::<errors::UserError>().map_or_else(
        || t("pc-local-it-did-not-work").to_owned(),
        ToString::to_string,
    );
    CtlReply::failed(api::of_code(errors::code_of(e)), text)
}

/// A request as the log says it: its JSON, what it asks and with what (`sound_to_headset`
/// with `"on":false`), but a pairing code, which stays out of the log.
fn logged(request: &Request) -> String {
    let Ok(mut json) = serde_json::to_value(request) else {
        return String::new();
    };
    if let Some(code) = json.get_mut("code") {
        *code = "…".into();
    }
    json.to_string()
}

/// The PC's name, as headsets list it: looked up once.
fn hostname() -> &'static str {
    static NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    NAME.get_or_init(platform::hostname)
}

/// The PC's addresses, as a person types one into the headset: looked up again at
/// most every few seconds (they change with the network), not each time the state is
/// made.
fn addresses() -> Vec<String> {
    const AGAIN_AFTER: std::time::Duration = std::time::Duration::from_secs(5);
    static KEPT: std::sync::Mutex<Option<(Instant, Vec<String>)>> = std::sync::Mutex::new(None);
    let mut kept = KEPT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let now = Instant::now();
    match &*kept {
        Some((at, list)) if now.saturating_duration_since(*at) < AGAIN_AFTER => list.clone(),
        _ => {
            let list: Vec<String> = platform::local_addresses()
                .iter()
                .map(ToString::to_string)
                .collect();
            *kept = Some((now, list.clone()));
            list
        }
    }
}

/// Screenshots asked for on the local API, waiting for the desktop's worker: each by
/// the worker's generation and its job (job numbers start again with each worker), with
/// its reply, until when it waits, and whether it must stay clear of a pairing code.
#[derive(Default)]
pub struct Shots(Vec<Waiting>);

struct Waiting {
    generation: u64,
    job: JobId,
    reply: Reply,
    until: Instant,
    no_pairing_code: bool,
}

impl Shots {
    pub fn push(
        &mut self,
        generation: u64,
        job: JobId,
        reply: Reply,
        until: Instant,
        no_pairing_code: bool,
    ) {
        self.0.push(Waiting {
            generation,
            job,
            reply,
            until,
            no_pairing_code,
        });
    }

    /// The reply waiting for job `job` of worker `generation`, taken, and whether the
    /// picture must stay clear of a pairing code.
    pub fn take(&mut self, generation: u64, job: JobId) -> Option<(Reply, bool)> {
        let i = self
            .0
            .iter()
            .position(|w| w.generation == generation && w.job == job)?;
        let waiting = self.0.remove(i);
        Some((waiting.reply, waiting.no_pairing_code))
    }

    /// When the first one has waited long enough.
    pub fn due(&self) -> Option<Instant> {
        self.0.iter().map(|w| w.until).min()
    }

    /// Those that waited until `now` (all of them with `all`), taken.
    pub fn over(&mut self, now: Instant, all: bool) -> Vec<(u64, JobId, Reply)> {
        let (over, still): (Vec<_>, Vec<_>) = std::mem::take(&mut self.0)
            .into_iter()
            .partition(|w| all || w.until <= now);
        self.0 = still;
        over.into_iter()
            .map(|w| (w.generation, w.job, w.reply))
            .collect()
    }
}

/// What a screenshot of the local API is answered once the desktop's worker took it:
/// where it was saved. When it must stay clear of a pairing code and one is good now
/// (`code_alive`, which may have come while the desktop took the picture), the picture
/// may show it: it is deleted and the answer is the refusal.
fn shot_result(
    result: &anyhow::Result<DisplayId>,
    answer: &crate::displays::JobAnswer,
    no_pairing_code: bool,
    code_alive: bool,
) -> CtlReply {
    match (result, answer) {
        (Err(e), _) => failed(e),
        (Ok(_), crate::displays::JobAnswer::Saved { path, .. })
            if no_pairing_code && code_alive =>
        {
            if let Err(e) = std::fs::remove_file(path) {
                warn!("cannot remove the screenshot {}: {e}", path.display());
            }
            code_in_the_way()
        }
        (Ok(_), crate::displays::JobAnswer::Saved { path, whole }) => CtlReply::Saved {
            path: path.to_string_lossy().into_owned(),
            whole: *whole,
        },
        (Ok(_), _) => done(),
    }
}

/// What a screenshot that must stay clear of a pairing code is told while one is good.
fn code_in_the_way() -> CtlReply {
    CtlReply::failed(
        ApiError::NotAllowed,
        t("pc-local-no-picture-while-a-pairing-code-is-good"),
    )
}

/// How the local API numbers the scenes of the main headset. A headset numbers its
/// `Scene`s from 0 in each session, but a client's `seen` must not mean one scene in
/// this session and another in the next (the headset reconnected, or another headset
/// became the main one). So each session that is the main one is numbered from a base
/// above every number shown before: `seq` in the state is the base and the headset's
/// own number, and only grows. A `seen` below the base of the session now is `Stale`.
#[derive(Debug, Default)]
pub struct SceneEpoch {
    /// The session numbered from `base`.
    session: Option<SessionId>,
    base: u32,
    /// The largest `seq` shown so far.
    top: Option<u32>,
}

impl SceneEpoch {
    /// What the headset's own 0 is in the local API for session `id`: the base it has,
    /// else the one it will get (above everything shown).
    fn base_of(&self, id: SessionId) -> u32 {
        if self.session == Some(id) {
            self.base
        } else {
            self.top.map_or(0, |top| top.saturating_add(1))
        }
    }

    /// Session `id` is the main one: its base, given to it if it had none.
    pub fn take(&mut self, id: SessionId) -> u32 {
        self.base = self.base_of(id);
        self.session = Some(id);
        self.base
    }

    /// `seq` was shown in the state.
    pub fn shown(&mut self, seq: u32) {
        self.top = Some(self.top.map_or(seq, |top| top.max(seq)));
    }
}

impl Brain {
    /// One request of the local API.
    pub(crate) fn ctl(&mut self, request: Request, reply: Reply) {
        info!("local API: {}", logged(&request));
        if request.for_headset() {
            if self.sessions.is_empty() {
                let text = t("pc-local-no-headset-is-connected");
                return self.answer(reply, CtlReply::failed(ApiError::NotConnected, text));
            }
            if self.roles.main.is_none() {
                let text = t("pc-local-commands-from-the-pc-go-to");
                return self.answer(reply, CtlReply::failed(ApiError::NotAllowed, text));
            }
            let command = match command_of(&request) {
                Some(command) => command,
                None => match self.arrangement_command(&request) {
                    Ok(command) => command,
                    Err(why) => return self.answer(reply, CtlReply::Failed(why)),
                },
            };
            if let Err(why) = fits_the_wire(&command) {
                return self.answer(reply, CtlReply::Failed(why));
            }
            // Answered by the headset (see `Session::commands_due`).
            self.control
                .for_headset
                .push_back((Asked::Known(command), Some(reply)));
            return;
        }
        if let Request::PairingCode { code } = request {
            return self.code_typed(&code, reply);
        }
        if let Request::Screenshot {
            id,
            no_pairing_code,
        } = request
        {
            return self.screenshot(id, no_pairing_code, reply);
        }
        let result = self.carry_out(request);
        if let Some(d) = self.displays.as_mut() {
            d.apply(&self.store.wanted());
        }
        self.answer(reply, result);
    }

    /// The command of the main headset an arrangement request is (`place_around`,
    /// `curve`, `distance`), in the units of the protocol; what is wrong with it
    /// otherwise: a number out of range or nothing to change (`BadArgument`), a headset
    /// that does not show its arrangement to the PC, so that there is nothing to go by
    /// (`Unsupported`), a placement that went by the scene of another session (`Stale`).
    fn arrangement_command(&self, request: &Request) -> Result<Command, Failure> {
        let bad = |text: &'static str| Failure::new(ApiError::BadArgument, t(text));
        let range = || bad("pc-local-an-angle-is-out-of-range");
        let length = || bad("pc-local-a-length-is-a-number-of-metres");
        // The main headset and the arrangement it last said: what a request goes by.
        let main = || {
            let session = self.roles.main.and_then(|key| self.sessions.get(&key));
            session
                .and_then(|s| s.scene().map(|scene| (s.id, scene)))
                .ok_or_else(|| {
                    let text = t("pc-local-the-headset-does-not-show-its-arrangement");
                    Failure::new(ApiError::Unsupported, text)
                })
        };
        match request {
            Request::PlaceAround {
                pc,
                id,
                seen,
                yaw,
                pitch,
                distance_m,
                width_m,
            } => {
                let at = match (yaw, pitch) {
                    (Some(yaw), Some(pitch)) => Some(prostir_proto::request::Angles {
                        yaw: hundredths(*yaw, wire::MAX_YAW).ok_or_else(range)?,
                        pitch: hundredths(*pitch, wire::MAX_PITCH).ok_or_else(range)?,
                    }),
                    (None, None) => None,
                    _ => return Err(bad("pc-local-give-both-angles-or-neither")),
                };
                let mm = |m: &Option<f64>| m.map(|m| millimetres(m).ok_or_else(length)).transpose();
                let (distance, width) = (mm(distance_m)?, mm(width_m)?);
                if at.is_none() && distance.is_none() && width.is_none() {
                    return Err(bad("pc-local-give-the-angles-a-distance-or-a-width"));
                }
                let (session, scene) = main()?;
                // `seen` is in the local API's numbers; the headset counts its own.
                let base = self.scene_epoch.base_of(session);
                let seen = match seen {
                    None => scene.seq,
                    Some(seen) if *seen < base => {
                        let text = t("pc-local-the-arrangement-is-not-the-one-this-went-by");
                        return Err(Failure::new(ApiError::Stale, text));
                    }
                    Some(seen) => *seen - base,
                };
                Ok(Command::Place {
                    pc: *pc,
                    id: DisplayId(*id),
                    seen,
                    at,
                    distance,
                    width,
                    preview: false,
                })
            }
            Request::Curve { curve } => {
                let curve = match curve {
                    api::SceneCurve::Flat => wire::scene::curve::FLAT,
                    api::SceneCurve::Gentle => wire::scene::curve::GENTLE,
                    api::SceneCurve::Strong => wire::scene::curve::STRONG,
                    api::SceneCurve::Other => {
                        return Err(Failure::new(
                            ApiError::BadArgument,
                            "curve: expected flat, gentle or strong",
                        ));
                    }
                };
                main()?;
                Ok(Command::Curve { curve })
            }
            Request::Distance { distance_m } => {
                let radius = millimetres(*distance_m).ok_or_else(length)?;
                let (_, scene) = main()?;
                if !(scene.near..=scene.far).contains(&radius) {
                    return Err(bad(
                        "pc-local-the-distance-is-outside-what-the-headset-allows",
                    ));
                }
                Ok(Command::Radius { radius })
            }
            _ => Err(Failure::new(ApiError::Other, "")),
        }
    }

    /// The code a headset shows, typed in the settings window: it goes to the
    /// connection waiting for it, and the answer comes once that attempt ends.
    /// Starting with the session on or off (the tray, `ctl`, the settings window): set,
    /// and the choice kept, so no later start or update turns it on again.
    pub(crate) fn set_autostart(&mut self, on: bool) {
        info!(
            "starting with the session: {}",
            if on { "on" } else { "off" }
        );
        platform::autostart::set(on);
        self.store.change(|s| s.autostart = Some(on));
    }

    /// The answer to "Count this PC among users?" (the settings window, the tray,
    /// `ctl`), kept; `unasked` puts the question back.
    pub(crate) fn set_counting(&mut self, count: prostir_api::Counting) {
        info!("counting this PC among users: {count:?}");
        self.store.change(|s| s.count = count);
    }

    fn code_typed(&mut self, code: &str, reply: Reply) {
        let digits = code
            .chars()
            .filter(char::is_ascii_digit)
            .collect::<String>();
        if digits.len() != 6 || code.chars().any(|c| !c.is_ascii_digit() && c != ' ') {
            let text = t("pc-local-the-code-six-digits");
            return self.answer(reply, CtlReply::failed(ApiError::BadArgument, text));
        }
        if self.code_reply.is_some() || !self.pairing.type_code(digits) {
            let text = t("pc-local-no-headset-is-waiting-for-a");
            return self.answer(reply, CtlReply::failed(ApiError::NotAllowed, text));
        }
        self.code_reply = Some(reply);
    }

    /// The attempt with the code the settings window typed ended (or its headset
    /// went): its answer, now the state shows how it ended.
    pub(crate) fn code_tried(&mut self) {
        if let Some(reply) = self.code_reply.take() {
            self.answer(reply, done());
        }
    }

    /// A picture of monitor `n`, as the headset's screenshot: the desktop's worker
    /// takes it, and the answer comes once it did (see [`Brain::shot_taken`]).
    /// `no_pairing_code`: not while a pairing code is good, and not after one came
    /// meanwhile either (a picture of the desktop may show it).
    fn screenshot(&mut self, n: u32, no_pairing_code: bool, reply: Reply) {
        if no_pairing_code && self.pairing.code_alive(Instant::now()) {
            return self.answer(reply, code_in_the_way());
        }
        let Some(displays) = self.displays.as_mut() else {
            let text = t("pc-local-a-screenshot-is-taken-while-the");
            return self.answer(reply, unsupported(text));
        };
        if displays.desk_stuck() {
            let text = crate::session::desktop_not_responding();
            return self.answer(reply, CtlReply::failed(ApiError::Desktop, text));
        }
        match displays.screenshot(ScreenId::from_wire(DisplayId(n))) {
            Ok(job) => {
                let until = Instant::now() + crate::worker::answer_within();
                let generation = displays.generation();
                self.shots
                    .push(generation, job, reply, until, no_pairing_code);
            }
            Err(e) => self.answer(reply, failed(&e)),
        }
    }

    /// The answer to job `job` of the desktop's worker `generation`, if a screenshot
    /// of the local API waits for it: whether one did.
    pub(crate) fn shot_taken(
        &mut self,
        generation: u64,
        job: JobId,
        result: &anyhow::Result<DisplayId>,
        answer: &crate::displays::JobAnswer,
    ) -> bool {
        let Some((reply, no_pairing_code)) = self.shots.take(generation, job) else {
            return false;
        };
        let alive = self.pairing.code_alive(Instant::now());
        let result = shot_result(result, answer, no_pairing_code, alive);
        self.answer(reply, result);
        true
    }

    /// Screenshots that waited for the desktop until `now` (all of them with `all`:
    /// the desktop does not respond) fail with `Desktop`; the worker is told to drop
    /// their jobs, which nobody waits for now.
    pub(crate) fn give_up_shots(&mut self, now: Instant, all: bool) {
        for (generation, job, reply) in self.shots.over(now, all) {
            let text = crate::session::desktop_not_responding();
            self.answer(reply, CtlReply::failed(ApiError::Desktop, text));
            if let Some(d) = self
                .displays
                .as_ref()
                .filter(|d| d.generation() == generation)
            {
                d.desk().cancel(job);
            }
        }
    }

    /// The monitors leave the desktop (their worker is let go): screenshots still
    /// waiting for it are answered now, as no answer comes any more.
    pub(crate) fn shots_without_monitors(&mut self) {
        for (_, _, reply) in self.shots.over(Instant::now(), true) {
            let text = t("pc-local-the-monitors-left-the-desktop-before");
            self.answer(reply, unsupported(text));
        }
    }

    /// Shows the notice of a new headset nearby; its button opens the pairing window
    /// (`Event::Notice`). A thread waits for it, asleep in the kernel.
    pub(crate) fn notice_new_headset(&mut self) {
        let Some(mut notice) = crate::wake::new_headset_notice() else {
            return;
        };
        info!("a new headset asked for this PC: telling the person at the PC");
        let now = Instant::now();
        self.door.notice_up(true, now);
        let until = now + crate::door::NOTICE_TIME;
        let spawned = watch_notice(self.events.clone(), move || {
            let mut pressed = false;
            while let Some(left) = until.checked_duration_since(Instant::now()) {
                if !notice.wait(left) {
                    break;
                }
                if let Some(said) = notice.check() {
                    pressed = said == platform::Said::Button(0);
                    break;
                }
            }
            drop(notice);
            pressed
        });
        if let Err(e) = spawned {
            warn!("no notice of the new headset: {e}");
            self.door.notice_up(false, now);
        }
    }

    fn answer(&self, reply: Reply, result: CtlReply) {
        if let CtlReply::Failed(f) = &result {
            info!("local API: {f}");
        }
        self.answers.push(reply, result);
    }

    fn carry_out(&mut self, request: Request) -> CtlReply {
        let id = |n: u32| DisplayId(n);
        match request {
            Request::AddMonitor { w, h, scale } => {
                let mode = Mode { w, h, scale };
                if self.displays.is_some() {
                    let added = self.pc_request(HeadsetRequest::AddDisplay { mode });
                    // A scale asked for is kept: not in Auto.
                    if let (CtlReply::Added(n), true, Some(d)) =
                        (&added, scale != 100, self.displays.as_mut())
                        && d.set_scale_auto(ScreenId::saved(*n), false)
                            .unwrap_or(false)
                    {
                        crate::keep_screens(&mut self.store, d, false);
                    }
                    added
                } else {
                    self.add_saved(mode)
                }
            }
            Request::SetScaleAuto { id: n, on } => {
                if self.displays.is_some() {
                    self.pc_request(HeadsetRequest::SetScaleAuto { id: id(n), on })
                } else {
                    self.change_saved(ScreenId::saved(n), |set, key| {
                        set.specs.get(&key)?;
                        if on {
                            set.auto.insert(key);
                        } else {
                            set.auto.remove(&key);
                        }
                        Some(())
                    })
                }
            }
            Request::RemoveMonitor { id: n } => {
                if self.displays.is_some() {
                    self.pc_request(HeadsetRequest::RemoveDisplay { id: id(n) })
                } else {
                    self.remove_saved(ScreenId::saved(n))
                }
            }
            Request::RetryMonitor { id: n } => match self.displays.as_mut() {
                Some(d) => d
                    .retry(ScreenId::saved(n))
                    .map_or_else(|e| failed(&e), |()| done()),
                // Every monitor is made anew for the next headset anyway.
                None if self.store.screens().specs.contains_key(&ScreenId::saved(n)) => done(),
                None => failed(&anyhow::Error::new(errors::UserError::UnknownDisplay)),
            },
            Request::ShowPhysical { id: n, shown } => {
                if self.displays.is_some() {
                    self.pc_request(HeadsetRequest::ShowPhysical { id: id(n), shown })
                } else {
                    self.change_saved(ScreenId::saved(n), |set, key| {
                        let physical = set.physical.get_mut(&key)?;
                        physical.shown = shown;
                        Some(())
                    })
                }
            }
            Request::SetPrimary { id: n } => {
                if self.displays.is_some() {
                    self.pc_request(HeadsetRequest::SetPrimary { id: id(n) })
                } else {
                    self.change_saved(ScreenId::saved(n), |set, key| {
                        let known = set.specs.contains_key(&key) || set.physical.contains_key(&key);
                        known.then(|| set.primary = Some(key))
                    })
                }
            }
            Request::SetQuality { mbit } => {
                if !crate::store::BITRATES.contains(&mbit) {
                    return CtlReply::failed(
                        ApiError::BadArgument,
                        t("pc-local-quality-5-to-100-mbit-s"),
                    );
                }
                self.store.set_bitrate(mbit);
                done()
            }
            Request::SetSharp { on } => {
                self.store.change(|s| s.choose_clear_text(on));
                done()
            }
            Request::SetCodec { codec, cpu } => {
                let codec = match codec {
                    CodecChoice::H264 => Codec::H264,
                    CodecChoice::H265 | CodecChoice::Auto => Codec::H265,
                };
                self.set_codec(codec, cpu)
            }
            Request::SoundToHeadset { on } => {
                self.store.change(|s| s.audio = on);
                done()
            }
            Request::SetCounting { counting } => {
                self.set_counting(counting);
                done()
            }
            Request::Autostart { on } => {
                if !platform::autostart::available() {
                    return unsupported(t("pc-local-starting-with-the-session-is-not"));
                }
                self.set_autostart(on);
                done()
            }
            Request::WindowLook {
                theme,
                palette,
                language,
            } => {
                let words = crate::store::is_word(&palette)
                    && language.as_deref().is_none_or(crate::store::is_word);
                if !words || theme == api::ThemeMode::Other {
                    return CtlReply::failed(ApiError::BadArgument, "theme, palette or language");
                }
                self.store.change(|s| {
                    s.window = api::WindowLook {
                        theme,
                        palette,
                        language,
                    }
                });
                done()
            }
            Request::ForgetHeadset { headset } => self.forget(&headset),
            Request::SetInput { headset, on } => self.input_of(&headset, on),
            Request::ForgetAll => {
                // As the tray's item, which waits for the disk: said done only once it
                // is there, as forgetting one headset is.
                self.tray(platform::TrayCommand::ForgetHeadsets);
                if !self.store.trust_saved() {
                    return CtlReply::failed(
                        ApiError::Other,
                        t("pc-control-headsets-forgotten-not-saved"),
                    );
                }
                done()
            }
            Request::ShowSettings => match open_settings() {
                Ok(()) => done(),
                Err(f) => CtlReply::Failed(f),
            },
            Request::Quit => {
                // As the tray's "Quit": nothing waits for the headset afterwards either.
                self.quit = true;
                self.quit_asked = true;
                done()
            }
            Request::SetMic { .. } => unsupported(t("pc-local-the-headset-microphone-is-switched")),
            Request::PairNewHeadset => {
                let seconds = self.open_pairing();
                info!("pairing a new headset: from the local API");
                CtlReply::Pairing(seconds)
            }
            Request::StopPairing => {
                self.stop_pairing();
                done()
            }
            Request::StopPairingAttempt => {
                if self.pairing.stop_attempt() {
                    info!("the person at the PC stopped the attempt to pair");
                }
                done()
            }
            // Handled in `ctl`: answered once the attempt ends, or once the desktop
            // took the picture.
            Request::PairingCode { .. } | Request::Screenshot { .. } => unsupported(""),
            Request::SetScale { id: n, scale } => self.rescale(ScreenId::saved(n), scale),
            Request::Place { id: n, x, y } => match self.displays.as_mut() {
                Some(d) => match d.move_to(ScreenId::saved(n), x, y) {
                    Ok(()) => {
                        crate::keep_screens(&mut self.store, d, false);
                        done()
                    }
                    Err(e) => failed(&e),
                },
                None => unsupported(t("pc-local-monitors-are-placed-while-they-are")),
            },
            Request::Volume { level } if level > 100 => {
                CtlReply::failed(ApiError::BadArgument, t("pc-local-volume-0-to-100"))
            }
            Request::Volume { level } => match self.lead_mut().map(|s| s.volume_from_pc(level)) {
                None => unsupported(t("pc-local-the-headset-s-volume-is-changed")),
                Some(true) => done(),
                Some(false) => unsupported(t("pc-local-this-headset-s-volume-is-not")),
            },
            // Handled above.
            Request::Recenter
            | Request::LineUp
            | Request::ShowMouse
            | Request::ResetArrangement
            | Request::Profile { .. }
            | Request::RenameProfile { .. }
            | Request::Cinema { .. }
            | Request::Focus { .. }
            | Request::Follow { .. }
            | Request::NoLimits { .. }
            | Request::Lock { .. }
            | Request::Preset { .. }
            | Request::PlaceAround { .. }
            | Request::Curve { .. }
            | Request::Distance { .. } => unsupported(""),
        }
    }

    /// A request on the monitors, as the headset's requests are carried out (they
    /// stay in step with each other): with every right, within the main headset's
    /// limits (else what any headset gets).
    fn pc_request(&mut self, request: HeadsetRequest) -> CtlReply {
        let Some(displays) = self.displays.as_mut() else {
            return CtlReply::failed(ApiError::Other, t("pc-local-no-monitors-yet"));
        };
        let lead = self
            .roles
            .main
            .and_then(|key| self.sessions.get(&key))
            .or_else(|| self.sessions.values().min_by_key(|s| s.id));
        let (caps, limits) = match lead {
            Some(s) => (s.caps().clone(), s.limits(displays)),
            None => (pc_caps(), pc_limits(displays.codec())),
        };
        let asker = requests::Asker {
            caps: &caps,
            limits: &limits,
            access: wire::Access::MAIN,
        };
        match requests::handle_checked(request, displays, &mut self.store, &asker) {
            Ok(requests::Answer::Now(outcome)) => CtlReply::of_outcome(&outcome),
            // None of the requests the PC makes waits for the desktop.
            Ok(requests::Answer::Later(_)) => done(),
            Err(e) => failed(&e),
        }
    }

    /// Another scale for monitor `id`: made anew at it while there are monitors, else
    /// kept for the next headset.
    fn rescale(&mut self, id: ScreenId, scale: u16) -> CtlReply {
        if let Some(d) = self.displays.as_mut() {
            let result = d.rescale(id, scale);
            crate::keep_screens(&mut self.store, d, true);
            return result.map_or_else(|e| failed(&e), |()| done());
        }
        let limits = pc_limits(self.store.wanted().codec);
        if !limits.scales.contains(&scale) {
            let spec = self.store.screens().specs.get(&id).cloned();
            let (w, h) = spec.map_or((0, 0), |s| (s.width, s.height));
            return failed(&anyhow::Error::new(errors::UserError::BadSize {
                w,
                h,
                scale,
            }));
        }
        self.change_saved(id, |set, key| {
            let spec = set.specs.get_mut(&key)?;
            spec.scale = f64::from(scale) / 100.0;
            // Chosen by hand: not in Auto any more.
            set.auto.remove(&key);
            Some(())
        })
    }

    /// The codec, and whether on the CPU, for now and later.
    fn set_codec(&mut self, codec: Codec, cpu: bool) -> CtlReply {
        if self.displays.is_some() && !self.sessions.is_empty() {
            return self.pc_request(HeadsetRequest::SetEncoding {
                bitrate: None,
                codec: Some(codec),
                software: Some(cpu),
                sharp: None,
            });
        }
        let now = self.store.wanted();
        self.store
            .set_encoding(now.bitrate, now.clear_text(), codec, cpu);
        match self.displays.as_mut() {
            Some(d) => {
                d.apply(&self.store.wanted());
                d.encode_with(codec, cpu)
                    .map_or_else(|e| failed(&e), |()| done())
            }
            None => done(),
        }
    }

    /// A monitor added to the set kept for the next headset.
    fn add_saved(&mut self, mode: Mode) -> CtlReply {
        let limits = pc_limits(self.store.wanted().codec);
        let spec = MonitorSpec {
            width: mode.w,
            height: mode.h,
            scale: f64::from(mode.scale) / 100.0,
        };
        let fits = (limits.min.0..=limits.max.0).contains(&mode.w)
            && (limits.min.1..=limits.max.1).contains(&mode.h)
            && limits.scales.contains(&mode.scale)
            && spec.validate().is_ok();
        if !fits {
            let e = errors::UserError::BadSize {
                w: mode.w,
                h: mode.h,
                scale: mode.scale,
            };
            return CtlReply::failed(ApiError::BadSize, e.to_string());
        }
        let mut set = self.store.screens().clone();
        let max = usize::from(limits.virtual_max);
        if set.specs.len() >= max {
            let e = errors::UserError::Limit {
                max,
                of: errors::Counted::Monitors,
            };
            return CtlReply::failed(ApiError::Limit, e.to_string());
        }
        let id = self.store.new_id();
        set.specs.insert(id, spec);
        // In Auto, unless a scale was asked for.
        if mode.scale == 100 {
            set.auto.insert(id);
        }
        match set.rows.last_mut() {
            Some(row) => row.push(prostir_layout::desk::Entry::new(id)),
            None => set.rows.push(vec![prostir_layout::desk::Entry::new(id)]),
        }
        self.store.set_screens(set, true);
        CtlReply::Added(id.number())
    }

    /// A monitor taken out of the set kept for the next headset (never the last).
    fn remove_saved(&mut self, id: ScreenId) -> CtlReply {
        let mut set = self.store.screens().clone();
        if !set.specs.contains_key(&id) {
            let e = errors::UserError::UnknownDisplay;
            return CtlReply::failed(ApiError::UnknownDisplay, e.to_string());
        }
        if set.specs.len() == 1 {
            let e = errors::UserError::LastDisplay;
            return CtlReply::failed(ApiError::LastDisplay, e.to_string());
        }
        set.specs.remove(&id);
        set.auto.remove(&id);
        for row in &mut set.rows {
            row.retain(|e| e.id != id);
        }
        set.rows.retain(|row| !row.is_empty());
        if set.primary == Some(id) {
            set.primary = None;
        }
        self.store.set_screens(set, true);
        done()
    }

    /// Changes the set kept for the next headset with `change`, which gives `None`
    /// when display `id` is not in it.
    fn change_saved(
        &mut self,
        id: ScreenId,
        change: impl FnOnce(&mut crate::store::SavedScreens, ScreenId) -> Option<()>,
    ) -> CtlReply {
        let mut set = self.store.screens().clone();
        if change(&mut set, id).is_none() {
            let e = errors::UserError::UnknownDisplay;
            return CtlReply::failed(ApiError::UnknownDisplay, e.to_string());
        }
        self.store.set_screens(set, false);
        done()
    }

    /// Forgets the paired headset `which` names (its fingerprint, its whole key or its
    /// name); its session ends.
    fn forget(&mut self, which: &str) -> CtlReply {
        let key = match self.paired_headset(which) {
            Ok(key) => key,
            // Forgotten already, maybe by a forget that was not saved yet: asked again,
            // the person hears whether it is on disk now.
            Err(_) if !self.store.headsets_saved() => {
                return CtlReply::failed(ApiError::Other, t("pc-local-forgetting-not-saved"));
            }
            Err(reply) => return reply,
        };
        // It can no longer find the PC; the headsets still trusted get the new secret
        // now, in their sessions, or at their next (the one they have stays valid for
        // them until then).
        let sessions = &self.sessions;
        let secret = self.store.forget(&key, |k| sessions.contains_key(k));
        if let Some(secret) = secret {
            for (other, session) in &self.sessions {
                if *other != key {
                    session.send(prostir_proto::HostMsg::FindSecret { secret });
                }
            }
        }
        self.end_session(
            key,
            Some(prostir_proto::PcGoodbye::Forgotten),
            api::Reason::Forgotten,
            Ok(()),
        );
        // Said done only once it is on disk: a headset said forgotten (a stolen one)
        // must not be trusted again at the next start. Not saved, it stays forgotten
        // while Prostir runs, and the writer tries again until it is.
        if !self.store.headsets_saved() {
            warn!("forgetting the headset was not saved");
            return CtlReply::failed(ApiError::Other, t("pc-local-forgetting-not-saved"));
        }
        done()
    }

    /// The input right of the paired headset `which` names, as the person chose.
    fn input_of(&mut self, which: &str, on: bool) -> CtlReply {
        let key = match self.paired_headset(which) {
            Ok(key) => key,
            Err(reply) => return reply,
        };
        if self.set_input(&key, on).is_none() {
            return CtlReply::failed(ApiError::BadArgument, t("pc-local-access-line-mistyped"));
        }
        // Turned off, said done only once it is on disk, like forgetting: else a restart
        // would give the headset the mouse and keyboard again. Asked again while it is
        // off already, the person hears whether it is on disk now. Not saved, it stays
        // off while Prostir runs, and the writer tries again until it is.
        if !on && !self.store.headsets_saved() {
            warn!("turning the headset's mouse and keyboard off was not saved");
            return CtlReply::failed(ApiError::Other, t("pc-local-input-off-not-saved"));
        }
        done()
    }

    /// The paired headset `which` names: its fingerprint, its whole key, or else its
    /// name; why there is none otherwise.
    fn paired_headset(&self, which: &str) -> Result<[u8; 32], CtlReply> {
        let which = which.trim();
        let found: Vec<[u8; 32]> = {
            let peers = self.store.peers();
            let by_key: Vec<[u8; 32]> = peers
                .iter()
                .filter(|p| {
                    prostir_proto::secure::fingerprint(&p.key).eq_ignore_ascii_case(which)
                        || prostir_proto::secure::to_hex(&p.key).eq_ignore_ascii_case(which)
                })
                .map(|p| p.key)
                .collect();
            if by_key.is_empty() {
                peers
                    .iter()
                    .filter(|p| p.name == which)
                    .map(|p| p.key)
                    .collect()
            } else {
                by_key
            }
        };
        match found.as_slice() {
            [key] => Ok(*key),
            [] => Err(CtlReply::failed(
                ApiError::BadArgument,
                crate::i18n::f("pc-local-no-paired-headset", &[("which", which.into())]),
            )),
            _ => Err(CtlReply::failed(
                ApiError::BadArgument,
                t("pc-local-several-headsets-have-this-name-give"),
            )),
        }
    }

    /// A headset's name as it was paired.
    pub(crate) fn headset_name(&self, key: &[u8; 32]) -> String {
        self.store.peers().name(key).unwrap_or_default().to_owned()
    }

    /// A headset's session ended: said on the local API.
    pub(crate) fn headset_left(&mut self, key: &[u8; 32], why: api::Reason) {
        self.worn_told.remove(key);
        // Its question, if any, is not shown any more (nor asked again).
        self.input_asks.done(key);
        self.api
            .send(api::Note::Event(api::Event::HeadsetDisconnected {
                headset: prostir_proto::secure::fingerprint(key),
                reason: why,
            }));
    }

    /// End of a pass: a headset put on or taken off is told, the state goes out if it
    /// changed, then the replies waiting for it.
    pub(crate) fn publish_api(&mut self) {
        for (key, session) in &self.sessions {
            let worn = session.worn();
            if self
                .worn_told
                .insert(*key, worn)
                .is_some_and(|was| was != worn)
            {
                self.api.send(api::Note::Event(api::Event::HeadsetWorn {
                    headset: prostir_proto::secure::fingerprint(key),
                    worn,
                }));
            }
        }
        let scene = self.shown_scene();
        let state = self.api_state(scene);
        if self.shown.as_deref() != Some(&state) {
            let state = Arc::new(state);
            self.revision += 1;
            self.api
                .send(api::Note::State(self.revision, state.clone()));
            self.shown = Some(state);
        }
        for (reply, result) in self.answers.take() {
            reply.send(result);
        }
    }

    /// What `scene` of the state is now: the main headset's own while it is connected
    /// (numbered above every scene shown before, see [`SceneEpoch`]); after it left,
    /// what it last said.
    fn shown_scene(&mut self) -> Option<api::Scene> {
        let Some(main) = self.roles.main.and_then(|key| self.sessions.get(&key)) else {
            return self.kept_scene.clone();
        };
        let base = self.scene_epoch.take(main.id);
        let scene = main.api_scene(base)?;
        self.scene_epoch.shown(scene.seq);
        Some(scene)
    }

    /// Everything the local API shows, as it is now, with the `scene` it shows.
    fn api_state(&self, scene: Option<api::Scene>) -> api::State {
        #[cfg(test)]
        STATES_BUILT.with(|n| n.set(n.get() + 1));
        let wanted = self.store.wanted();
        let peers = self.store.peers();
        let mut order: Vec<_> = self.sessions.iter().collect();
        order.sort_by_key(|(_, s)| s.id);
        let lead = self
            .roles
            .main
            .and_then(|key| self.sessions.get(&key))
            .or_else(|| order.first().map(|(_, s)| *s));
        let headsets = {
            let mut keys: Vec<[u8; 32]> = order.iter().map(|(key, _)| **key).collect();
            keys.extend(
                peers
                    .iter()
                    .map(|p| p.key)
                    .filter(|key| !self.sessions.contains_key(key)),
            );
            keys.iter()
                .map(|key| {
                    let access = peers.access_of(key);
                    let session = self.sessions.get(key);
                    let seen = self.store.last_seen(key);
                    api::Headset {
                        key: prostir_proto::secure::fingerprint(key),
                        name: peers.name(key).unwrap_or_default().to_owned(),
                        model: session.map(|s| s.caps().model.clone()).unwrap_or_default(),
                        app: seen.map(|s| s.app.clone()).unwrap_or_default(),
                        last_seen: seen.map(|s| s.at),
                        role: if access.is_main() {
                            api::Role::Main
                        } else {
                            api::Role::Guest
                        },
                        rights: crate::store::perm_words(access.perms),
                        asks_input: self.input_asks.waits(key),
                        session: session.map(crate::session::Session::api_session),
                    }
                })
                .collect()
        };
        let (displays, primary) = match &self.displays {
            Some(d) => {
                // As it is on the PC; what the leading headset cannot show, as it was
                // told, failed (by its own decoders and streams, never by a stand-in).
                let part = d.pc_view();
                let lead_part = lead.map(|s| d.displays_part(s.caps()));
                let now = Instant::now();
                let list = part
                    .displays
                    .iter()
                    .map(|w| {
                        let id = ScreenId::from_wire(w.id);
                        let output = d.output_of(id);
                        let failed_there = lead_part
                            .as_ref()
                            .and_then(|p| p.get(w.id))
                            .filter(|t| matches!(t.state, wire::DisplayState::Failed { .. }));
                        let mut w = w.clone();
                        if let Some(t) = failed_there {
                            w.state = t.state.clone();
                        }
                        // A monitor just added stands nowhere until the headset placed
                        // it: a map then shows it once, where it stays.
                        let placing = !d.desk_known(id, now);
                        if placing {
                            w.desk = None;
                        }
                        api::Display {
                            placing,
                            auto_scale: d.is_auto(id),
                            ..api_display(&w, output.unwrap_or_default())
                        }
                    })
                    .collect();
                (list, part.primary.map(|p| p.0))
            }
            None => self.saved_displays(),
        };
        let limits = match (&self.displays, lead) {
            (Some(d), Some(s)) => s.limits(d),
            (Some(d), None) => pc_limits(d.codec()),
            (None, _) => pc_limits(wanted.codec),
        };
        let mut sizes: Vec<[u32; 2]> = Vec::new();
        for m in &limits.sizes {
            if !sizes.contains(&[m.w, m.h]) {
                sizes.push([m.w, m.h]);
            }
        }
        let mic_session = self
            .roles
            .mic
            .and_then(|key| self.sessions.get(&key))
            .filter(|s| s.mic_on());
        let mic = self
            .displays
            .as_ref()
            .map(|d| d.sound_part(mic_session.is_some()).mic);
        let (mic, mic_failure) = match mic {
            Some(wire::MicDevice::Ready) => (api::MicState::Ready, None),
            Some(wire::MicDevice::Failed { error, detail }) => (
                api::MicState::Failed,
                Some(api::Problem {
                    code: api::of_code(error),
                    text: detail,
                }),
            ),
            _ => (api::MicState::Off, None),
        };
        let mut problems = Vec::new();
        if self
            .sessions
            .values()
            .any(|s| s.api_session().mic_allowed == Some(false) && s.mic_on())
        {
            problems.push(api::Problem {
                code: ApiError::NotAllowed,
                text: t("pc-local-the-headset-s-system-does-not").into(),
            });
        }
        if let Some(f) = &mic_failure {
            problems.push(f.clone());
        }
        if self
            .displays
            .as_ref()
            .is_some_and(crate::displays::Displays::desk_stuck)
        {
            problems.push(api::Problem {
                code: ApiError::Desktop,
                text: crate::session::desktop_not_responding(),
            });
        }
        if let Some(text) = &self.desk_unusable {
            problems.push(api::Problem {
                code: ApiError::Desktop,
                text: text.clone(),
            });
        }
        let codec = |c: Codec| match c {
            Codec::H264 => api::Codec::H264,
            Codec::H265 => api::Codec::H265,
            Codec::Av1 => api::Codec::Av1,
        };
        // How each display that streams encodes, in the order of `displays`.
        let mut outputs: Vec<api::OutputEncoding> = self
            .displays
            .as_ref()
            .map_or_else(Vec::new, crate::displays::Displays::encoding_report)
            .into_iter()
            .map(|o| api::OutputEncoding {
                display: o.id.wire().0,
                encoder: o.encoder.to_owned(),
                codec: codec(o.codec),
                hardware: o.hardware,
                copies: o.copies,
                note: o.note,
                slowed: o.slowed,
                stats: o.stats.map(|s| api::StreamStats {
                    window_ms: s.window_ms,
                    frames: s.frames,
                    repeats: s.repeats,
                    bytes: s.bytes,
                    keyframes: s.keyframes,
                    keyframe_max: s.keyframe_max,
                    encode_us_avg: s.encode_us_avg,
                    encode_us_max: s.encode_us_max,
                }),
            })
            .collect();
        outputs.sort_by_key(|o| displays.iter().position(|d| d.id == o.display));
        api::State {
            v: api::STATE_VERSION,
            pc: api::Pc {
                name: hostname().to_owned(),
                app: prostir_proto::app_version(env!("CARGO_PKG_VERSION")),
                desktop: self
                    .displays
                    .as_ref()
                    .map(|d| d.desktop_name().to_owned())
                    .unwrap_or_default(),
                phase: match self.phase {
                    brain::Phase::Idle => api::Phase::Idle,
                    brain::Phase::Live(_) => api::Phase::Live,
                    brain::Phase::Lingering { .. } => api::Phase::Lingering,
                },
                addresses: addresses(),
            },
            window: wanted.window.clone(),
            autostart: platform::autostart::available().then(platform::autostart::enabled),
            headsets,
            connecting: None,
            displays,
            primary,
            limits: api::Limits {
                sizes,
                scales: limits.scales.clone(),
                displays_max: Some(u32::from(limits.virtual_max)),
                physical_max: Some(u32::from(limits.physical_max)),
                streams_max: Some(u32::from(limits.streams_max)),
                min: Some([limits.min.0, limits.min.1]),
                max: Some([limits.max.0, limits.max.1]),
            },
            encoding: api::Encoding {
                bitrate: wanted.bitrate,
                large: self
                    .displays
                    .as_ref()
                    .and_then(crate::displays::Displays::large_mbit),
                sharp: wanted.clear_text(),
                sharp_by_size: wanted.sharp.is_none(),
                codec: codec(wanted.codec),
                cpu: wanted.software,
                using: self.displays.as_ref().map(|d| {
                    let (c, software) = d.encoding_now();
                    api::Using {
                        codec: codec(c),
                        hardware: !software,
                    }
                }),
                outputs,
            },
            sound: api::Sound {
                to_headset: wanted.audio,
                volume: lead.and_then(crate::session::Session::shared_volume),
                mic_on: mic_session.is_some(),
                mic,
                mic_failure,
            },
            pairing: self.door.pairing_state(
                Instant::now(),
                self.pairing.code_shown(),
                self.pairing.code_for(),
                self.pairing.pairing_now(),
            ),
            nearby: self.door.nearby(),
            counting: crate::usage::possible().then_some(wanted.count),
            problems,
            wifi: self.wifi.clone(),
            scene,
        }
    }

    /// The displays of the set kept for the next headset, none of them on the desktop
    /// now, in the order of the rows.
    fn saved_displays(&self) -> (Vec<api::Display>, Option<u32>) {
        let set = self.store.screens();
        let mut order: Vec<ScreenId> = set.rows.iter().flatten().map(|e| e.id).collect();
        for id in set.specs.keys().chain(set.physical.keys()) {
            if !order.contains(id) {
                order.push(*id);
            }
        }
        let mut monitors = 0;
        let list = order
            .into_iter()
            .filter_map(|id| {
                if let Some(spec) = set.specs.get(&id) {
                    monitors += 1;
                    return Some(api::Display {
                        id: id.number(),
                        kind: api::DisplayKind::Virtual,
                        name: format!("Prostir-{monitors}"),
                        mode: api::Mode {
                            w: spec.width,
                            h: spec.height,
                            scale: spec.percent(),
                        },
                        state: api::DisplayState::Kept,
                        auto_scale: set.auto.contains(&id),
                        ..api::Display::default()
                    });
                }
                let physical = set.physical.get(&id)?;
                Some(api::Display {
                    id: id.number(),
                    kind: api::DisplayKind::Physical,
                    name: physical.key.connector.clone(),
                    output: physical.key.connector.clone(),
                    builtin: physical.builtin,
                    shown: physical.shown,
                    state: api::DisplayState::Absent,
                    ..api::Display::default()
                })
            })
            .collect();
        (list, set.primary.map(ScreenId::number))
    }
}

/// A display as the headset protocol has it, for the local API.
fn api_display(d: &wire::Display, output: String) -> api::Display {
    let (kind, builtin, shown) = match &d.kind {
        wire::DisplayKind::Virtual => (api::DisplayKind::Virtual, false, true),
        wire::DisplayKind::Window { .. } => (api::DisplayKind::Window, false, true),
        wire::DisplayKind::Physical { builtin, shown, .. } => {
            (api::DisplayKind::Physical, *builtin, *shown)
        }
    };
    let (state, failure) = match &d.state {
        wire::DisplayState::Starting => (api::DisplayState::Starting, None),
        wire::DisplayState::Running => (api::DisplayState::Running, None),
        wire::DisplayState::Absent => (api::DisplayState::Absent, None),
        wire::DisplayState::Paused { error } => (
            api::DisplayState::Paused,
            Some(api::Problem {
                code: api::of_code(*error),
                text: String::new(),
            }),
        ),
        wire::DisplayState::Failed { error, detail } => (
            api::DisplayState::Failed,
            Some(api::Problem {
                code: api::of_code(*error),
                text: detail.clone(),
            }),
        ),
    };
    api::Display {
        id: d.id.0,
        kind,
        name: d.name.clone(),
        output,
        builtin,
        shown,
        mode: api::Mode {
            w: d.mode.w,
            h: d.mode.h,
            scale: d.mode.scale,
        },
        desk: d.desk.map(|r| api::DeskRect {
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
        }),
        placing: false,
        auto_scale: false,
        state,
        failure,
    }
}

/// Tells the control loop that the notice of a new headset is gone once its thread
/// ends, however it ends: also when it panics, or the notice would count as up until
/// its time ran out (no other notice meanwhile, and the program would not leave). It
/// writes nothing to the log: a panic is there already (the panic hook), and the notice
/// leaves nothing behind that the person would miss.
struct NoticeGone(crate::events::EventSink);

impl Drop for NoticeGone {
    fn drop(&mut self) {
        // Once the control loop is gone (the program quits), this goes nowhere.
        self.0.send(crate::events::Event::Notice(false));
    }
}

/// The thread that waits for the notice of a new headset: `pressed` waits for its
/// button, and says whether it was pressed (`Event::Notice(true)`). Then, however it
/// ends, `Event::Notice(false)`.
fn watch_notice(
    events: crate::events::EventSink,
    pressed: impl FnOnce() -> bool + Send + 'static,
) -> std::io::Result<()> {
    std::thread::Builder::new()
        .name("notice".into())
        .spawn(move || {
            let gone = NoticeGone(events);
            if pressed() {
                gone.0.send(crate::events::Event::Notice(true));
            }
        })
        .map(drop)
}

/// This program, to start again (the window, the service): as a wrapper (Nix) names
/// it, else this very file, also after an update replaced it.
use prostir_window::launch::this_program;

/// Opens the settings window (one per user: a second start brings the first one
/// forward): `prostir window`, a process of its own, so the service never starts the
/// window's toolkit or loads its graphics libraries (EGL, X11), and a window that
/// crashes takes nothing else down. Its process is waited for on a thread of its own,
/// which sleeps until it closes.
pub fn open_settings() -> Result<(), Failure> {
    // A test build never opens a real window on the desktop the tests run on.
    if cfg!(feature = "fake-desktop") {
        info!("fake desktop: the settings window opens");
        return Ok(());
    }
    let failed = |e: std::io::Error| Failure::new(ApiError::Other, format!("prostir window: {e}"));
    let mut window = std::process::Command::new(this_program().map_err(failed)?);
    window.arg("window").stdin(std::process::Stdio::null());
    let mut child = window.spawn().map_err(failed)?;
    std::thread::Builder::new()
        .name("settings-window".into())
        .spawn(move || {
            let _ = child.wait();
        })
        .map_err(|e| Failure::new(ApiError::Other, e.to_string()))?;
    Ok(())
}

/// Wakes Prostir for the settings window (`prostir`, Prostir not on the bus): the
/// sockets' watcher starts it for the window (SIGUSR1); else systemd starts it, when
/// its socket waits for the headset; else it starts anew, its errors where this
/// program's go.
pub fn wake_for_window() -> std::io::Result<crate::ctl::Woken> {
    wake(|| start_detached(std::process::Stdio::inherit()).map(crate::ctl::Woken::Started))
}

/// Wakes the Prostir that holds the lock of this user (`pid`, where known) for the
/// settings window: `prostir` or `prostir serve` while it runs, or sleeps. Never starts
/// another: one that runs but is not on this session bus (started from another
/// session, say) only says so, since a new one would find it running too, and start
/// one more.
pub fn wake_running(pid: Option<u32>) -> std::io::Result<crate::ctl::Woken> {
    wake(|| Err(std::io::Error::other(not_on_this_bus(pid))))
}

/// What says that Prostir (`pid`, where known) runs, but not on this session bus.
pub fn not_on_this_bus(pid: Option<u32>) -> String {
    match pid {
        Some(pid) => crate::i18n::f(
            "pc-local-prostir-is-already-running-pid",
            &[("pid", pid.into())],
        ),
        None => t("pc-local-prostir-is-already-running").to_owned(),
    }
}

/// Wakes Prostir for an agent (the tool `start` of `prostir mcp`), as for the window,
/// but nothing it starts writes to the agent's pipes: a new Prostir starts in the
/// user's systemd manager (`systemd-run --user`, its log in the journal) where there
/// is one, else on its own with nothing on its stdio. Without a systemd user manager
/// and without the desktop session's variables, nothing could show its monitors, so
/// it is not started at all.
pub fn wake_for_agent() -> std::io::Result<crate::ctl::Woken> {
    use crate::ctl::Woken;
    wake(|| {
        if platform::autostart::start_in_user_manager(&["serve", "--open-settings"]) {
            return Ok(Woken::Asleep { opens_window: true });
        }
        let has = |var: &str| std::env::var_os(var).is_some_and(|v| !v.is_empty());
        if !has("XDG_RUNTIME_DIR") || !(has("WAYLAND_DISPLAY") || has("DISPLAY")) {
            return Err(std::io::Error::other(
                "this program has no desktop session (no XDG_RUNTIME_DIR, or no \
                 WAYLAND_DISPLAY nor DISPLAY) and there is no systemd user manager: \
                 give the MCP server the session's variables, or start Prostir from the \
                 desktop",
            ));
        }
        start_detached(std::process::Stdio::null()).map(Woken::Started)
    })
}

/// Wakes a sleeping Prostir (its sockets' watcher, systemd's socket), else `start`s
/// it.
fn wake(
    start: impl FnOnce() -> std::io::Result<crate::ctl::Woken>,
) -> std::io::Result<crate::ctl::Woken> {
    use crate::ctl::Woken;
    if platform::wake_watcher() {
        return Ok(Woken::Asleep { opens_window: true });
    }
    if platform::autostart::start_service() {
        return Ok(Woken::Asleep {
            opens_window: false,
        });
    }
    start()
}

/// Set on a Prostir started by [`start_detached`] until it takes the lock of the one
/// Prostir of the user: one that finds the lock taken never starts another.
pub const STARTED_TO_OPEN: &str = "PROSTIR_STARTED_TO_OPEN";

/// Starts `prostir serve --open-settings` on its own, apart from this terminal, its
/// stderr to `errors` (nothing goes to stdin and stdout). Never from a Prostir started
/// so that did not become the one Prostir of the user ([`STARTED_TO_OPEN`]): a chain of
/// programs each starting the next would never end.
fn start_detached(errors: std::process::Stdio) -> std::io::Result<std::process::Child> {
    if std::env::var_os(STARTED_TO_OPEN).is_some() {
        return Err(std::io::Error::other(t(
            "pc-local-this-prostir-was-started-by-another",
        )));
    }
    let mut command = std::process::Command::new(this_program()?);
    command
        .args(["serve", "--open-settings"])
        .env(STARTED_TO_OPEN, "1")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(errors);
    platform::start_detached(command)
}

#[cfg(test)]
thread_local! {
    /// How many times the state of the local API was built on this thread: what the
    /// control loop's tests count, to see which events cost a pass.
    pub(crate) static STATES_BUILT: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::sync::mpsc::{Receiver, RecvTimeoutError};

    use crate::events::Event;

    /// Whether the next event within 5 s is the notice's `Notice(pressed)`; panics on
    /// any other event, or none.
    fn notice_said(told: &Receiver<Event>) -> bool {
        match told.recv_timeout(std::time::Duration::from_secs(5)) {
            Ok(Event::Notice(pressed)) => pressed,
            Ok(_) => panic!("another event"),
            Err(e) => panic!("the control loop was not told: {e}"),
        }
    }

    /// The thread is gone with its sink: nothing more comes.
    fn nothing_more(told: &Receiver<Event>) {
        assert_eq!(
            told.recv_timeout(std::time::Duration::from_secs(5)).err(),
            Some(RecvTimeoutError::Disconnected)
        );
    }

    /// A notice whose thread panics still tells the control loop that it is gone.
    #[test]
    fn a_notice_that_panics_is_gone_for_the_control_loop() {
        let (events, told) = crate::events::channel();
        watch_notice(events, || panic!("a bug while waiting for the notice")).unwrap();
        assert!(!notice_said(&told), "gone");
        nothing_more(&told);
    }

    /// A notice that ends says once that it is gone, after its button when that was
    /// pressed.
    #[test]
    fn a_notice_that_ends_says_so_once() {
        let (events, told) = crate::events::channel();
        watch_notice(events, || false).unwrap();
        assert!(!notice_said(&told), "gone");
        nothing_more(&told);

        let (events, told) = crate::events::channel();
        watch_notice(events, || true).unwrap();
        assert!(notice_said(&told), "pressed");
        assert!(!notice_said(&told), "gone");
        nothing_more(&told);
    }

    /// The log says what a request asks and with what, never a pairing code.
    #[test]
    fn the_log_says_what_was_asked() {
        let sound = logged(&Request::SoundToHeadset { on: false });
        assert!(sound.contains(r#""request":"sound_to_headset""#), "{sound}");
        assert!(sound.contains(r#""on":false"#), "{sound}");
        let code = logged(&Request::PairingCode {
            code: "482913".into(),
        });
        assert!(
            code.contains("pairing_code") && !code.contains("482913"),
            "{code}"
        );
    }

    /// A screenshot waits for its job of its own worker: the same job number of the
    /// next worker is another job. Those over their time are taken, then all.
    #[test]
    fn screenshots_wait_for_their_own_worker() {
        let (tx, rx) = std::sync::mpsc::channel();
        let reply = |n: u32| {
            let tx = tx.clone();
            Reply::new(move |_| tx.send(n).unwrap())
        };
        let now = Instant::now();
        let later = now + std::time::Duration::from_secs(20);
        let mut shots = Shots::default();
        shots.push(1, JobId(5), reply(1), later, false);
        shots.push(2, JobId(6), reply(2), now, false);
        shots.push(2, JobId(7), reply(3), later, true);
        assert_eq!(shots.due(), Some(now));
        assert!(
            shots.take(2, JobId(5)).is_none(),
            "worker 2 has no job 5 here"
        );
        let (waiting, clear) = shots.take(1, JobId(5)).unwrap();
        assert!(!clear);
        waiting.send(CtlReply::Done);
        assert_eq!(rx.try_recv(), Ok(1));
        assert!(shots.take(1, JobId(5)).is_none(), "answered once");
        let over = shots.over(now, false);
        assert_eq!(
            over.iter().map(|(g, j, _)| (*g, j.0)).collect::<Vec<_>>(),
            [(2, 6)]
        );
        drop(over);
        assert_eq!(rx.try_recv(), Ok(2), "a reply dropped still answers");
        let (_, clear) = shots.take(2, JobId(7)).unwrap();
        assert!(clear, "asked to stay clear of a pairing code");
        assert_eq!(shots.over(now, true).len(), 0);
        assert_eq!(shots.due(), None);
    }

    /// A picture taken while a pairing code is good, or once one came meanwhile, is not
    /// given to a request that asked to stay clear of it: the file is deleted and the
    /// answer is `NotAllowed`. Any other picture is kept and told, a failure stays one.
    #[test]
    fn a_picture_taken_with_a_pairing_code_good_is_deleted() {
        let dir = std::env::temp_dir().join(format!("prostir-shot-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let picture = |name: &str| {
            let path = dir.join(name);
            std::fs::write(&path, b"\x89PNG\r\n\x1a\n").unwrap();
            path
        };
        let saved = |path: &std::path::Path| crate::displays::JobAnswer::Saved {
            path: path.to_owned(),
            whole: true,
        };
        let ok: anyhow::Result<DisplayId> = Ok(DisplayId(103));
        let told = |path: &std::path::Path| CtlReply::Saved {
            path: path.to_string_lossy().into_owned(),
            whole: true,
        };

        // The request's flag goes with its shot, from the push to the answer.
        let (tx, _rx) = std::sync::mpsc::channel();
        let mut shots = Shots::default();
        let until = Instant::now() + std::time::Duration::from_secs(20);
        shots.push(
            1,
            JobId(1),
            Reply::new(move |_| tx.send(()).unwrap()),
            until,
            true,
        );
        let (_, no_pairing_code) = shots.take(1, JobId(1)).unwrap();
        assert!(no_pairing_code);

        // A code that came while the desktop took it.
        let late = picture("late.png");
        let reply = shot_result(&ok, &saved(&late), no_pairing_code, true);
        let CtlReply::Failed(f) = reply else {
            panic!("the picture was given: {reply:?}");
        };
        assert_eq!(f.error, ApiError::NotAllowed);
        assert!(!late.exists(), "deleted");

        // No code good: kept, and told.
        let kept = picture("kept.png");
        assert_eq!(
            shot_result(&ok, &saved(&kept), no_pairing_code, false),
            told(&kept)
        );
        assert!(kept.exists());
        // Not asked to stay clear (`ctl`): kept even while a code is good.
        let mine = picture("mine.png");
        assert_eq!(shot_result(&ok, &saved(&mine), false, true), told(&mine));
        assert!(mine.exists());
        // A failure of the desktop stays one, and nothing is deleted for it.
        let failure: anyhow::Result<DisplayId> = Err(anyhow::anyhow!("no picture"));
        let other = picture("other.png");
        assert!(matches!(
            shot_result(&failure, &saved(&other), no_pairing_code, true),
            CtlReply::Failed(f) if f.error != ApiError::NotAllowed
        ));
        assert!(other.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A request's lengths and angles in the units of the protocol: rounded, never 0
    /// millimetres, and only what a monitor can have.
    #[test]
    fn lengths_and_angles_in_the_units_of_the_protocol() {
        assert_eq!(millimetres(1.4), Some(1400));
        assert_eq!(millimetres(0.0004), Some(1), "at least a millimetre");
        assert_eq!(millimetres(1000.0), Some(1_000_000));
        for none in [
            0.0,
            -1.0,
            1000.1,
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
        ] {
            assert_eq!(millimetres(none), None, "{none}");
        }
        assert_eq!(hundredths(-15.5, wire::MAX_YAW), Some(-1550));
        assert_eq!(hundredths(180.0, wire::MAX_YAW), Some(18_000));
        assert_eq!(hundredths(-180.0, wire::MAX_YAW), Some(-18_000));
        assert_eq!(hundredths(90.0, wire::MAX_PITCH), Some(9_000));
        for none in [180.01, -181.0, f64::NAN, f64::INFINITY] {
            assert_eq!(hundredths(none, wire::MAX_YAW), None, "{none}");
        }
        assert_eq!(hundredths(-90.01, wire::MAX_PITCH), None);
        // What a request carries fits the wire.
        let place = Command::Place {
            pc: 255,
            id: DisplayId(u32::MAX),
            seen: u32::MAX,
            at: Some(prostir_proto::request::Angles {
                yaw: -18_000,
                pitch: 9_000,
            }),
            distance: Some(1_000_000),
            width: Some(1),
            preview: false,
        };
        assert!(fits_the_wire(&place).is_ok());
        assert!(fits_the_wire(&Command::Radius { radius: 1_000_000 }).is_ok());
        assert!(fits_the_wire(&Command::Curve { curve: 2 }).is_ok());
    }

    /// A scene's number only grows: each session that is the main one is numbered above
    /// every number shown before, also when an earlier session is the main one again.
    #[test]
    fn scene_numbers_only_grow() {
        let mut epoch = SceneEpoch::default();
        // The first session starts at 0, and keeps its base.
        assert_eq!(epoch.base_of(1), 0);
        assert_eq!(epoch.take(1), 0);
        epoch.shown(0);
        epoch.shown(7);
        epoch.shown(3);
        assert_eq!(epoch.take(1), 0, "its own base while it is the main one");
        // Another session, or the same headset connected again: above 7.
        assert_eq!(epoch.base_of(2), 8, "known before it is taken");
        assert_eq!(epoch.take(2), 8);
        epoch.shown(8 + 2);
        // The first one the main headset again (it was not the main one): above all.
        assert_eq!(epoch.take(1), 11);
        assert_eq!(epoch.base_of(1), 11);
        epoch.shown(11);
        assert_eq!(epoch.take(3), 12);
        // Without end: the top does not wrap.
        epoch.shown(u32::MAX);
        assert_eq!(epoch.take(4), u32::MAX);
    }

    /// A command whose arguments the protocol does not carry is refused before it
    /// goes; the longest that fits goes.
    #[test]
    fn commands_fit_the_wire() {
        let profile = |n: usize| Command::Profile {
            name: "я".repeat(n),
        };
        assert!(fits_the_wire(&profile(32)).is_ok(), "64 bytes");
        let long = fits_the_wire(&profile(33)).unwrap_err();
        assert_eq!(long.error, ApiError::BadArgument);
        assert!(fits_the_wire(&Command::Recenter).is_ok());
    }
}
