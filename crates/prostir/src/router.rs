//! Delivery of what the encoders and the sound capture make to every headset with a
//! session: each session's connection (its outbox) gets the streams on its own terms.
//!
//! A stream is encoded once and fans out. What is shared belongs to the stream (its
//! size and codec, when its last keyframe came); what each headset has of it
//! belongs to the session (whether the stream was announced to it and in which
//! generation, the frame numbers, whether it waits for a keyframe, how long frames took
//! to show). So one headset that drops frames, is taken off, or cannot decode a stream
//! changes nothing for the others: the encoder is asked for a keyframe that all get,
//! and a stream too big for one headset still goes to the rest. When to ask for that
//! keyframe the control loop decides (`keyframes.rs`): the router tells it when a
//! headset begins to wait for one.
//!
//! Which headset gets what (its outbox, what it decodes, whether it is worn, which
//! displays it was told about) the control loop decides too, in its route table
//! (`router/routes.rs`): it hands the router a new one whole when it changed
//! ([`Router::set_routes`]), and the router delivers by the last.
//!
//! The mouse pointer, where the desktop tells it apart from the pictures, fans out
//! here too (see `cursor.rs`): each headset hears where it is across the picture of a
//! display it was told about, in a look it has.
//!
//! Which streams get every frame, from where the headsets look, the control loop
//! decides (`priority.rs`) and hands over: the router sets each encoder's frame gate
//! to it.
//!
//! Whether a display stands failed for being larger than every headset decodes
//! (`too_big.rs`), when a stream starts over for a headset that waits for its picture
//! in vain (`starved.rs`), and what the report of the streams says (`stats.rs`), the
//! control loop decides too: the router says the facts (a size was said, the sizes,
//! since when a headset waits, the counts) and does what it is told.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use log::{debug, info};
use prostir_proto::state::{self, Gen};
use prostir_proto::stats::Histogram;
use prostir_proto::{Codec, HostMsg};

use crate::cursor::{self, At, Pointer, Told};
use crate::encoder::{EncoderEvent, Gate, Level};
use crate::events::SessionId;
use crate::keyframes::{Facts, Taker};
use crate::locks::{self, Ordered};
use crate::outbox::Outbox;
use crate::platform::{CursorEvent, OutputKey};
use crate::priority::Levels;
use crate::screen::ScreenId;
use crate::stats::{Counts, Delivered, GateStats, Made, Shown};

mod fanout;
mod routes;
mod sent;
mod stats;

use fanout::{Out, Quiet};
pub use routes::{Route, Routes};
use sent::SentFrames;
use stats::Tally;

/// A stream as its encoder makes it, the same for every headset.
struct StreamSlot {
    /// The screen's name, for the log.
    name: String,
    /// Its output on the desktop, where the pointer is said to be.
    key: Option<OutputKey>,
    /// Its frames keep the pointer (a window panel): it counts as on none of the
    /// displays there.
    keeps_pointer: bool,
    size: Option<(u32, u32)>,
    /// What the encoder makes, announced with the stream.
    codec: Codec,
    /// When the encoder started, for the log of how long its first picture took (and
    /// for the control loop, which tells one encoder of the stream from the next).
    since: Instant,
    /// When its last two frames came, and its last keyframe.
    last_frames: [Option<Instant>; 2],
    keyframe_at: Option<Instant>,
    /// Asks its encoder for a keyframe, once the encoder runs.
    keyframer: Option<crate::encoder::Keyframer>,
    /// How many keyframes the control loop asked of its encoder (see
    /// [`Router::ask_keyframe`]), for tests.
    #[cfg(test)]
    asked: u32,
    /// Where a frame's deliveries are listed, kept between frames so a frame
    /// allocates nothing for them (see [`Router::fan_out`]).
    outs: Vec<Out>,
    /// The headsets a frame found waiting for a keyframe, and after it those that only
    /// began to wait with it (the control loop hears of them): kept between frames
    /// like `outs`.
    waits: Vec<SessionId>,
    /// What its encoder made since the counts were last taken.
    tally: Tally,
    /// When its picture last changed (a frame that was not a repeat of the one before).
    changed: Option<Instant>,
    /// A frame of a new picture went since the last keyframe, and no keyframe was
    /// asked for since the screen went still (see [`Router::still_keyframes`]).
    unsettled: bool,
    /// Its encoder's bitrate, kbit/s, as it last said (0: not yet).
    kbps: u32,
    /// Its encoder makes a keyframe of a still picture sharper than a big frame (see
    /// `encoder::Tuning::sharpens`): only then is a coarse picture sharpened early. One
    /// that caps its keyframes (VA-API's faster preset: 37 dB of a 2560x1440 picture
    /// against 38.6 of a big frame at 60 Mbit/s) would make it worse.
    sharpens: bool,
    /// A frame of a new picture since the last keyframe was big (a new file or tab:
    /// see [`big_frame`]), so it went out coarse within one frame's budget: a still
    /// picture after it is sharpened soon (see [`Router::still_keyframes`]).
    coarse: bool,
    /// The gate its frames go through, once its encoder runs: set to its level (see
    /// [`Router::set_levels`]).
    gate: Option<Arc<Gate>>,
    /// Raised each time its encoder is tuned anew (a new gate, another bitrate or
    /// preset), for the report: whether it falls behind counts from then (see
    /// `crate::stats`).
    tunings: u32,
    /// It fell back to the faster preset for dropping frames (see
    /// [`Router::slow_down`]).
    slowed: bool,
}

/// A frame larger than this many frames of the stream's bitrate is big: the picture
/// changed a lot at once (another file, another tab), more than one frame's budget
/// holds, and went out coarse. Typing, scrolling and moving windows make frames within
/// about one budget.
const BIG_FRAMES: u64 = 4;
/// The frame rate the budget of a frame is reckoned at: a faster monitor's frames are
/// smaller, so fewer of its changes count as big.
const BUDGET_RATE: u64 = 60;

/// Whether a frame of `bytes` is big for a stream at `kbps` (see [`BIG_FRAMES`]).
fn big_frame(bytes: usize, kbps: u32) -> bool {
    kbps > 0 && bytes as u64 * 8 * BUDGET_RATE > BIG_FRAMES * u64::from(kbps) * 1000
}

/// Two frames within this: the picture moves, so a keyframe asked for comes soon.
const FLOWING: Duration = Duration::from_millis(500);

impl StreamSlot {
    /// When it is to get the keyframe of a still screen (see
    /// [`Router::still_keyframes`]): `early` after a big change, else `after`.
    fn still_due(&self, after: Duration, early: Duration) -> Option<Instant> {
        let wait = if self.coarse { early } else { after };
        self.changed.filter(|_| self.unsettled).map(|t| t + wait)
    }

    /// Its picture moves: it sends frames now, and a keyframe asked of it comes with
    /// the next.
    fn flowing(&self, now: Instant) -> bool {
        self.last_frames
            .iter()
            .all(|t| t.is_some_and(|t| now.duration_since(t) < FLOWING))
    }
}

/// What one headset has of one stream.
struct Delivery {
    /// The current size and codec were announced to this headset.
    announced: bool,
    /// The headset has this stream (announced on this connection, perhaps by an
    /// encoder since replaced), so it is told when the stream ends.
    known: bool,
    /// The generation announced last, and the number of its next frame.
    generation: Gen,
    seq: u32,
    need_keyframe: bool,
    /// The frames queued for sending and not reported shown yet, with when.
    sent: SentFrames,
    /// Encoded on the PC → handed to the headset's compositor, as the headset reports
    /// back with `FrameShown` (for some frames only).
    shown: Histogram,
    /// Frames not queued because the stream waited for a keyframe.
    skipped: u32,
    /// The control loop was told that it waits for a keyframe (see
    /// [`Router::fan_out`]): not again until a frame is queued for it, it stops or
    /// starts taking the stream, or it needs a keyframe for another reason (frames
    /// dropped, a new size).
    waits_told: bool,
    /// Frames came that this headset did not get (its display not in its list yet, or
    /// the headset taken off), so it needs a fresh picture.
    held: bool,
    /// The picture is larger than this headset decodes in its codec: nothing of it
    /// goes to it.
    too_big: bool,
    /// Since when this headset waits for a fresh picture (it just came, or was put on
    /// again): until a keyframe is queued for it.
    fresh_since: Option<Instant>,
}

impl Default for Delivery {
    fn default() -> Self {
        Self {
            announced: false,
            known: false,
            generation: Gen(0),
            seq: 0,
            need_keyframe: true,
            sent: SentFrames::default(),
            shown: Histogram::default(),
            skipped: 0,
            waits_told: false,
            held: false,
            too_big: false,
            fresh_since: None,
        }
    }
}

/// What one session's headset has of what the router sends: where it goes (its
/// outbox, whether it is worn, which displays it may get) is its route in the
/// control loop's table (see [`Routes`]).
struct Receiver {
    /// What it has of each stream.
    streams: BTreeMap<ScreenId, Delivery>,
    /// What it was sent of the mouse pointer.
    cursor: Told,
    /// The number of the next slice of sound made for it (`Audio.seq`).
    audio_seq: u32,
    /// [`RouterInner::audio_at`] when it came: its slices' `at` counts from there.
    audio_from: u64,
}

impl Receiver {
    /// A session's headset that came by `route`, which gets the streams there are
    /// from their next keyframe, and the sound from `audio_at` on.
    fn new(
        route: &Route,
        streams: &BTreeMap<ScreenId, StreamSlot>,
        audio_at: u64,
        now: Instant,
    ) -> Self {
        let mut receiver = Receiver {
            streams: BTreeMap::new(),
            cursor: Told::default(),
            audio_seq: 0,
            audio_from: audio_at,
        };
        for (id, s) in streams {
            let too_big = too_big(&route.headset, s);
            if let (true, Some((w, h))) = (too_big, s.size) {
                info!(
                    "{}: {w}x{h} in {:?} is larger than one headset decodes: not sent to it",
                    s.name, s.codec
                );
            }
            let delivery = Delivery {
                too_big,
                fresh_since: Some(now),
                ..Delivery::default()
            };
            receiver.streams.insert(*id, delivery);
        }
        receiver
    }

    /// Its route went from `before` to `route` (the same outbox and headset): put on
    /// again, it waits for keyframes, and a stream it may get only now and that sent
    /// frames meanwhile goes into `fresh`, which it needs a fresh picture of. Taken off,
    /// or a display listed or not any more, the control loop hears again that it waits
    /// for a keyframe once it skips a frame (see [`Router::fan_out`]).
    fn follow(&mut self, before: &Route, route: &Route, now: Instant, fresh: &mut Vec<ScreenId>) {
        if before.worn != route.worn {
            for d in self.streams.values_mut() {
                d.waits_told = false;
            }
            if route.worn {
                for (id, d) in self.streams.iter_mut().filter(|(_, d)| !d.too_big) {
                    d.need_keyframe = true;
                    d.fresh_since = Some(now);
                    if std::mem::take(&mut d.held) {
                        fresh.push(*id);
                    }
                }
            }
        }
        for id in before.published.symmetric_difference(&route.published) {
            if let Some(d) = self.streams.get_mut(id) {
                d.waits_told = false;
            }
        }
        for id in route.published.difference(&before.published) {
            if let Some(d) = self.streams.get_mut(id)
                && std::mem::take(&mut d.held)
            {
                d.fresh_since = Some(now);
                fresh.push(*id);
            }
        }
    }
}

/// A slice of sound whose first sample is `at` in this session, to the headset of
/// `tx`: numbered before it goes into the queue, so one the queue drops leaves a gap
/// in the numbers.
fn send_audio(tx: &Outbox, r: &mut Receiver, at: u64, pcm: Vec<u8>) {
    let seq = r.audio_seq;
    r.audio_seq = r.audio_seq.wrapping_add(1);
    tx.audio(HostMsg::Audio { seq, at, pcm });
}

/// Whether the picture of `slot` is larger than a headset that decodes what `headset`
/// says decodes.
fn too_big(headset: &state::HeadsetCaps, slot: &StreamSlot) -> bool {
    slot.size
        .is_some_and(|(w, h)| !headset.fits(slot.codec, w, h))
}

/// Each session's route with what its headset has of the streams, by the session's
/// number. A session the router cut off (its queue full) keeps its route until it
/// ends, but nothing more goes to it: the control loop's later tables route it to the
/// same outbox, and that brings no headset back (see [`Router::set_routes`]).
fn joined<'a>(
    routes: &'a Routes,
    receivers: &'a mut BTreeMap<SessionId, Receiver>,
) -> impl Iterator<Item = (SessionId, &'a Route, &'a mut Receiver)> {
    receivers
        .iter_mut()
        .filter_map(|(session, r)| Some((*session, routes.get(*session)?, r)))
}

/// The same as [`joined`], to read.
fn routed<'a>(
    routes: &'a Routes,
    receivers: &'a BTreeMap<SessionId, Receiver>,
) -> impl Iterator<Item = (SessionId, &'a Route, &'a Receiver)> {
    receivers
        .iter()
        .filter_map(|(session, r)| Some((*session, routes.get(*session)?, r)))
}

struct RouterInner {
    streams: BTreeMap<ScreenId, StreamSlot>,
    /// Where everything goes, as the control loop said last (see
    /// [`Router::set_routes`]).
    routes: Arc<Routes>,
    /// What each session's headset of the table has of the streams, by the session's
    /// number: one for every route, but those cut off.
    receivers: BTreeMap<SessionId, Receiver>,
    /// The PC's sound, held back while silent.
    quiet: Quiet,
    /// Samples (one for both channels) of the PC's sound so far, sent or held back:
    /// the clock of the slices' `at`.
    audio_at: u64,
    /// The mouse pointer as the desktop said it last.
    pointer: Pointer,
    /// The pointer goes to the headsets apart from the pictures, as the control loop
    /// decided (see `Displays::cursor_follow`): without it, nothing of the pointer goes
    /// to any headset.
    cursor_apart: bool,
    /// How many frames each stream gets, as the control loop last said (see
    /// `Displays::levels_follow`).
    levels: Levels,
}

impl RouterInner {
    /// Sets every stream's frame gate to its level; said where it changed.
    fn set_levels(&self) {
        for (id, s) in &self.streams {
            let Some(gate) = &s.gate else {
                continue;
            };
            let (level, why) = self.levels.of(*id);
            let Some(before) = gate.set_level(level) else {
                continue;
            };
            // More frames: the one waiting at the gate goes now.
            if level > before
                && let Some(k) = &s.keyframer
            {
                k.speed_up();
            }
            let fps = f64::from(gate.fps_mhz()) / 1e3;
            let why = why.says();
            match level {
                Level::Full => info!("{}: every frame, {fps:.0} a second ({why})", s.name),
                Level::Side => info!("{}: half its frames, {fps:.0} a second ({why})", s.name),
                Level::Glance => info!("{}: {fps:.0} frames a second, Focus ({why})", s.name),
            }
        }
    }

    /// Tells the headsets on the head where the pointer is now and how it looks, where
    /// that is news to them (`only`: to that one). Nothing while it is in the pictures.
    fn tell_cursor(&mut self, only: Option<SessionId>) {
        if !self.cursor_apart {
            return;
        }
        let RouterInner {
            streams,
            routes,
            receivers,
            pointer,
            ..
        } = self;
        // The stream of the output it is on (not a window panel, whose frames keep the
        // pointer), its point across that picture, and the picture's size as streamed.
        let on = pointer.at().and_then(|(key, x, y, native)| {
            streams.iter().find_map(|(id, s)| {
                (s.key.as_ref() == Some(key) && !s.keeps_pointer)
                    .then(|| Some((*id, cursor::uv_of(x, y, native), s.size?)))
                    .flatten()
            })
        });
        let look = pointer.look(on.map(|(_, _, size)| size));
        let shape = look.map_or(0, |(id, _)| id);
        for (session, route, r) in joined(routes, receivers) {
            if only.is_some_and(|o| o != session) || !route.worn {
                continue;
            }
            let at = match on {
                Some((id, (u, v), _))
                    if route.published.contains(&id)
                        && r.streams.get(&id).is_some_and(|d| !d.too_big) =>
                {
                    At {
                        display: Some(id.wire()),
                        u,
                        v,
                        shape,
                    }
                }
                _ => At {
                    shape,
                    ..At::NOWHERE
                },
            };
            if !r.cursor.news(at) {
                continue;
            }
            if r.cursor.needs(shape)
                && let Some((_, msg)) = look
            {
                route.tx.control(msg.clone());
            }
            route.tx.cursor(at.msg());
        }
    }
}

/// Delivers encoder output and sound to every headset with a session.
pub struct Router {
    /// A screenshot waiting for the next keyframe of stream `id` (see `screenshot`).
    pub snapshot: Ordered<Option<(ScreenId, std::sync::mpsc::SyncSender<Vec<u8>>)>>,
    inner: Ordered<RouterInner>,
    /// The control loop, told when a keyframe is asked of a still screen (its source
    /// then has to send a picture: see [`Router::on_event`]), when a headset begins to
    /// wait for a keyframe (`Event::KeyframeWait`: when to ask for one is the control
    /// loop's to say) and when an encoder said its size (`Event::StreamSized`: whether
    /// its display stands failed for being larger than every headset decodes is the
    /// control loop's to say, see `crate::too_big`).
    events: Ordered<Option<crate::events::EventSink>>,
}

impl Router {
    pub fn new() -> Self {
        Self {
            inner: Ordered::new(
                locks::Level::Router,
                RouterInner {
                    streams: BTreeMap::new(),
                    routes: Arc::default(),
                    receivers: BTreeMap::new(),
                    quiet: Quiet::default(),
                    audio_at: 0,
                    pointer: Pointer::default(),
                    cursor_apart: false,
                    levels: Levels::default(),
                },
            ),
            snapshot: Ordered::new(locks::Level::RouterNote, None),
            events: Ordered::new(locks::Level::RouterNote, None),
        }
    }

    /// The control loop's route table (see [`Routes`]) in place of the one before,
    /// whole. A headset that came gets the streams there are, each only as large as it
    /// decodes: one larger never starts there (no `StreamStart`), and its `Displays`
    /// says it failed instead (see `Displays::displays_part`), so one display too big
    /// is not the end of anyone's session (one larger than every headset decodes the
    /// control loop marks failed for all, see `crate::too_big`). One gone gets nothing
    /// more. Returns the streams a headset put on again, or given a display it was not
    /// before, needs a fresh picture of: they sent frames it did not get.
    pub fn set_routes(&self, routes: Arc<Routes>) -> Vec<ScreenId> {
        let now = Instant::now();
        let mut inner = self.inner.lock();
        let before = std::mem::replace(&mut inner.routes, routes);
        let RouterInner {
            streams,
            routes,
            receivers,
            audio_at,
            ..
        } = &mut *inner;
        receivers.retain(|session, _| routes.get(*session).is_some());
        let mut fresh = Vec::new();
        for (session, route) in routes.iter() {
            match before.get(session) {
                // A session's outbox and headset come with it and stay: another is
                // another headset, which starts anew.
                Some(old) if Arc::ptr_eq(&old.tx, &route.tx) && old.headset == route.headset => {
                    if let Some(r) = receivers.get_mut(&session) {
                        r.follow(old, route, now, &mut fresh);
                    }
                }
                _ => {
                    receivers.insert(session, Receiver::new(route, streams, *audio_at, now));
                }
            }
        }
        // The pointer as it is now, to each headset to which that is news: one that
        // came (its snapshot is queued, the control loop decided whether the pointer
        // goes apart with it counted), one put on again, one told of other displays.
        inner.tell_cursor(None);
        fresh.sort_unstable();
        fresh.dedup();
        fresh
    }

    /// The route table the router has now, as the control loop gave it last.
    #[cfg(test)]
    pub fn routes(&self) -> Arc<Routes> {
        Arc::clone(&self.inner.lock().routes)
    }

    /// Whether stream `id` sends frames now (its picture moves), so a keyframe asked of
    /// its encoder comes with the next one.
    pub fn flowing(&self, id: ScreenId) -> bool {
        self.inner
            .lock()
            .streams
            .get(&id)
            .is_some_and(|s| s.flowing(Instant::now()))
    }

    /// Whether stream `id` goes to a headset on the head already and sends frames now
    /// (its picture moves), so a keyframe asked of its encoder comes with the next
    /// one: starting it over would only make that headset miss a moment.
    pub fn live(&self, id: ScreenId) -> bool {
        let inner = self.inner.lock();
        inner.streams.get(&id).is_some_and(|s| {
            s.flowing(Instant::now())
                && routed(&inner.routes, &inner.receivers).any(|(_, route, r)| {
                    route.worn && r.streams.get(&id).is_some_and(|d| d.announced)
                })
        })
    }

    /// The streams a headset on the head waits for a fresh picture of while nothing at
    /// all came of them since it began to wait (a still picture: a keyframe asked for
    /// may never come), each with since when, the earliest such headset's. Whether
    /// one starts over for it is the control loop's to say (see `crate::starved`).
    pub fn fresh_waits(&self) -> Vec<(ScreenId, Instant)> {
        let inner = self.inner.lock();
        let mut waits = Vec::new();
        for (id, slot) in &inner.streams {
            // One that never sent a frame is starting: its first is a keyframe.
            let Some(last) = slot.last_frames[0] else {
                continue;
            };
            let since = routed(&inner.routes, &inner.receivers)
                .filter(|(_, route, _)| route.worn && route.published.contains(id))
                .filter_map(|(_, _, r)| r.streams.get(id))
                .filter(|d| !d.too_big)
                .filter_map(|d| d.fresh_since.filter(|t| last < *t))
                .min();
            if let Some(since) = since {
                waits.push((*id, since));
            }
        }
        waits
    }

    /// Stream `id`'s last frames, and since when the headset of `session` waits for a
    /// fresh picture of it, `ago` earlier than they were: for tests of a long wait.
    #[cfg(test)]
    pub fn earlier_by(&self, session: SessionId, id: ScreenId, ago: Duration) {
        let mut inner = self.inner.lock();
        if let Some(slot) = inner.streams.get_mut(&id) {
            for t in slot.last_frames.iter_mut().flatten() {
                *t -= ago;
            }
        }
        if let Some(d) = inner
            .receivers
            .get_mut(&session)
            .and_then(|r| r.streams.get_mut(&id))
        {
            d.fresh_since = d.fresh_since.map(|t| t - ago);
        }
    }

    /// Sends `event` to the control loop, once it listens.
    fn tell(&self, event: crate::events::Event) {
        if let Some(events) = &*self.events.lock() {
            events.send(event);
        }
    }

    /// Whether the pointer goes apart from the pictures now, as the control loop last
    /// said (for tests: the control loop keeps its own decision).
    #[cfg(test)]
    pub fn cursor_apart(&self) -> bool {
        self.inner.lock().cursor_apart
    }

    /// The control loop decided whether the pointer goes apart from the pictures
    /// (see `Displays::cursor_follow`): while it does, the headsets on the head hear
    /// where it is; back into the pictures, each headset told where it was hears that
    /// it is nowhere (the pictures have it now).
    pub fn set_cursor_apart(&self, apart: bool) {
        let mut inner = self.inner.lock();
        if apart == inner.cursor_apart {
            return;
        }
        inner.cursor_apart = apart;
        if !apart {
            let RouterInner {
                routes, receivers, ..
            } = &mut *inner;
            for (_, route, r) in joined(routes, receivers) {
                if r.cursor.told() && r.cursor.news(At::NOWHERE) {
                    route.tx.cursor(At::NOWHERE.msg());
                }
            }
        }
    }

    /// What the desktop says of the pointer (from its own thread): each headset hears
    /// what is news to it, while the pointer is apart from the pictures.
    pub fn cursor(&self, event: CursorEvent) {
        let moved = matches!(event, CursorEvent::Moved { .. });
        let mut inner = self.inner.lock();
        if inner.pointer.take(event) {
            if moved {
                inner.pointer.desktop_moved(Instant::now());
            }
            inner.tell_cursor(None);
        }
    }

    /// What the input did to the pointer (from its thread): real touches hide it
    /// until the mouse moves, and the headsets drawing it hear so.
    pub fn pointing(&self, p: crate::input::Pointing) {
        let mut inner = self.inner.lock();
        if inner.pointer.touch(p, Instant::now()) {
            let how = if inner.pointer.touch_hides() {
                "hides for touch"
            } else {
                "shows again"
            };
            info!("the mouse pointer {how}");
            inner.tell_cursor(None);
        }
    }

    /// Forgets the pointer: the desktop stops telling it, or is about to tell it anew.
    pub fn cursor_forget(&self) {
        self.inner.lock().pointer.clear();
    }

    /// Stream `id` is of output `key`, where the desktop says the pointer is; one
    /// whose frames keep the pointer (`keeps_pointer`: a window panel) counts as on
    /// none of the displays.
    pub fn set_stream_output(&self, id: ScreenId, key: OutputKey, keeps_pointer: bool) {
        let mut inner = self.inner.lock();
        if let Some(slot) = inner.streams.get_mut(&id) {
            slot.key = Some(key);
            slot.keeps_pointer = keeps_pointer;
            inner.tell_cursor(None);
        }
    }

    /// What each stream's encoder made, its gate let through, and each headset got of
    /// it since the counts were last taken, up to `now`; they count anew from there.
    /// What to make of them is the control loop's (see `crate::stats`).
    pub fn take_counts(&self, now: Instant) -> Counts {
        let mut inner = self.inner.lock();
        let RouterInner {
            streams,
            routes,
            receivers,
            quiet,
            ..
        } = &mut *inner;
        let made = streams
            .iter_mut()
            .map(|(id, s)| {
                let mut stats = s.tally.take(now);
                stats.gate = s.gate.as_ref().map(|g| {
                    let counts = g.take_counts();
                    GateStats {
                        level: g.level(),
                        rate_mhz: g.rate_mhz(),
                        fps_mhz: g.fps_mhz(),
                        held: counts.held,
                        unchanged: counts.unchanged,
                        dropped: counts.dropped,
                    }
                });
                Made {
                    id: *id,
                    name: s.name.clone(),
                    started: s.since,
                    tunings: s.tunings,
                    sharpens: s.sharpens,
                    slowed: s.slowed,
                    stats,
                }
            })
            .collect();
        let sessions = joined(routes, receivers)
            .map(|(session, route, r)| Delivered {
                session,
                outbox: route.tx.take_stats(),
                streams: r
                    .streams
                    .iter_mut()
                    .map(|(id, d)| Shown {
                        id: *id,
                        name: streams.get(id).map_or_else(String::new, |s| s.name.clone()),
                        shown: std::mem::take(&mut d.shown),
                        skipped: std::mem::take(&mut d.skipped),
                    })
                    .collect(),
            })
            .collect();
        Counts {
            streams: made,
            sessions,
            silent: std::mem::take(&mut quiet.held),
        }
    }

    /// Has the encoder of stream `id` that started at `started` (see
    /// [`Router::take_counts`]) go to the faster preset, at a keyframe asked for now,
    /// as the control loop decided for one that keeps dropping frames: whether it did
    /// (not another encoder of the stream since, nor one on it already).
    pub fn slow_down(&self, id: ScreenId, started: Instant) -> bool {
        let keyframer = self
            .inner
            .lock()
            .streams
            .get(&id)
            .filter(|s| s.since == started)
            .and_then(|s| s.keyframer.clone());
        // Asked without the router's lock, as every ask of an encoder is.
        if !keyframer.is_some_and(|k| k.slow_down()) {
            return false;
        }
        self.mark_slowed(id, started);
        true
    }

    /// The encoder of stream `id` that started at `started` went to the faster preset:
    /// it no longer sharpens a still picture. Whether it is still the stream's encoder
    /// (another that started the stream over since keeps its own tuning).
    fn mark_slowed(&self, id: ScreenId, started: Instant) -> bool {
        let mut inner = self.inner.lock();
        let Some(slot) = inner.streams.get_mut(&id).filter(|s| s.since == started) else {
            return false;
        };
        slot.slowed = true;
        slot.sharpens = false;
        slot.coarse = false;
        true
    }

    /// Sends a control message to every headset with a session. Never blocks.
    pub fn send_all(&self, msg: &HostMsg) {
        let mut inner = self.inner.lock();
        let mut over = Vec::new();
        for (session, route, _) in routed(&inner.routes, &inner.receivers) {
            if !route.tx.control(msg.clone()) {
                over.push(session);
            }
        }
        for session in over {
            inner.receivers.remove(&session);
        }
    }

    /// The size and codec stream `id` goes out in, once its encoder has said its size.
    pub fn stream_format(&self, id: ScreenId) -> Option<((u32, u32), Codec)> {
        let inner = self.inner.lock();
        let slot = inner.streams.get(&id)?;
        Some((slot.size?, slot.codec))
    }

    /// When the encoder of stream `id` started (none: no stream): one encoder of the
    /// stream told from the next.
    pub fn stream_started(&self, id: ScreenId) -> Option<Instant> {
        self.inner.lock().streams.get(&id).map(|s| s.since)
    }

    /// The size and codec of every stream whose encoder has said its size.
    pub fn stream_formats(&self) -> Vec<(ScreenId, (u32, u32), Codec)> {
        self.inner
            .lock()
            .streams
            .iter()
            .filter_map(|(id, s)| Some((*id, s.size?, s.codec)))
            .collect()
    }

    /// Whether the encoder of stream `id` fell back to the faster preset for dropping
    /// frames with the slower one.
    pub fn slowed(&self, id: ScreenId) -> bool {
        self.inner.lock().streams.get(&id).is_some_and(|s| s.slowed)
    }

    /// The size stream `id` goes out at, once its encoder has said.
    pub fn stream_size(&self, id: ScreenId) -> Option<(u32, u32)> {
        self.inner.lock().streams.get(&id)?.size
    }

    /// Whether `generation` is what stream `id` sends now to the headset of `session`
    /// (a request about an older one is for frames long gone).
    pub fn is_current(&self, session: SessionId, id: ScreenId, generation: Gen) -> bool {
        self.inner
            .lock()
            .receivers
            .get(&session)
            .and_then(|r| r.streams.get(&id))
            .is_some_and(|d| d.announced && d.generation == generation)
    }

    /// Stream `id` (named `name`) starts, or starts over with a new encoder making
    /// `codec`: every headset gets it announced anew, and one that had it is told when
    /// it ends.
    pub fn add_stream(&self, id: ScreenId, codec: Codec, name: String) {
        let mut inner = self.inner.lock();
        let slot = StreamSlot {
            name,
            key: None,
            keeps_pointer: false,
            size: None,
            codec,
            since: Instant::now(),
            last_frames: [None; 2],
            keyframe_at: None,
            keyframer: None,
            #[cfg(test)]
            asked: 0,
            outs: Vec::new(),
            waits: Vec::new(),
            tally: Tally::default(),
            changed: None,
            unsettled: false,
            kbps: 0,
            sharpens: false,
            coarse: false,
            gate: None,
            tunings: 0,
            slowed: false,
        };
        inner.streams.insert(id, slot);
        for r in inner.receivers.values_mut() {
            let (known, generation) = r
                .streams
                .get(&id)
                .map_or((false, Gen(0)), |d| (d.known, d.generation));
            let delivery = Delivery {
                known,
                generation,
                ..Delivery::default()
            };
            r.streams.insert(id, delivery);
        }
    }

    /// The encoder of stream `id` runs: keyframes are asked of it through `keyframer`
    /// (see [`Router::force_keyframe`]), and its frames go through its gate at the
    /// stream's level.
    pub fn set_keyframer(&self, id: ScreenId, keyframer: crate::encoder::Keyframer) {
        let gate = keyframer.gate().clone();
        if let Some(slot) = self.inner.lock().streams.get_mut(&id) {
            slot.keyframer = Some(keyframer);
        }
        self.set_gate(id, gate);
    }

    /// The frames of stream `id` go through `gate`, set to the stream's level now.
    pub fn set_gate(&self, id: ScreenId, gate: Arc<Gate>) {
        let mut inner = self.inner.lock();
        if let Some(slot) = inner.streams.get_mut(&id) {
            slot.gate = Some(gate);
            slot.tunings = slot.tunings.wrapping_add(1);
            slot.slowed = false;
            inner.set_levels();
        }
    }

    /// The control loop decided how many frames each stream gets (see
    /// `Displays::levels_follow`): every encoder's gate is set to it, and each one
    /// that starts later.
    pub fn set_levels(&self, levels: Levels) {
        let mut inner = self.inner.lock();
        inner.levels = levels;
        inner.set_levels();
    }

    /// Asks the encoder of stream `id` for a keyframe now, if it runs: from any thread,
    /// without waiting for the desktop's worker that owns the encoder.
    pub fn force_keyframe(&self, id: ScreenId) {
        let keyframer = self
            .inner
            .lock()
            .streams
            .get(&id)
            .and_then(|s| s.keyframer.clone());
        if let Some(k) = keyframer {
            k.ask();
        }
    }

    /// Where to say that a keyframe was asked of a still screen, that a headset waits
    /// for one, or that an encoder said its size.
    pub fn send_events_to(&self, events: crate::events::EventSink) {
        *self.events.lock() = Some(events);
    }

    /// A keyframe was asked of stream `id`, whose screen is still: on a still screen
    /// the source sends nothing until its keepalive (750 ms on KDE, 2 s on Hyprland),
    /// so it is asked for a picture now. A capture pushing its own frames (KWin's
    /// stream through the feed, Hyprland's capture) sends its last one again
    /// (`keyframer`); one that sends its picture only when it starts is started over
    /// by the control loop.
    fn picture_now(&self, id: ScreenId, keyframer: Option<&crate::encoder::Keyframer>) {
        if let Some(k) = keyframer {
            k.picture_again();
        }
        self.tell(crate::events::Event::StillPicture(id));
    }

    /// What the control loop decides stream `id`'s keyframes by (see
    /// `crate::keyframes`), and the outbox of each headset it goes to, in the order of
    /// `Facts::takers`. Only the router's lock is taken: whether a keyframe still
    /// waits in an outbox, the caller reads after letting it go.
    pub fn keyframe_facts(&self, id: ScreenId) -> Option<(Facts, Vec<Arc<Outbox>>)> {
        let now = Instant::now();
        let inner = self.inner.lock();
        let slot = inner.streams.get(&id)?;
        let (takers, outboxes) = routed(&inner.routes, &inner.receivers)
            .filter(|(_, route, _)| route.worn && route.published.contains(&id))
            .filter_map(|(session, route, r)| {
                let d = r.streams.get(&id).filter(|d| !d.too_big)?;
                let taker = Taker {
                    session,
                    waits: d.need_keyframe,
                    queued: false,
                };
                Some((taker, Arc::clone(&route.tx)))
            })
            .unzip();
        let facts = Facts {
            name: slot.name.clone(),
            started: slot.since,
            keyframe_at: slot.keyframe_at,
            last_frame: slot.last_frames[0],
            flowing: slot.flowing(now),
            takers,
        };
        Some((facts, outboxes))
    }

    /// Asks the encoder of stream `id` for a keyframe, as the control loop decided for
    /// the headsets, and on a still screen (`still`) for its picture too: a capture
    /// pushing its own frames sends its last one again (the control loop starts over
    /// one that sends its picture only when it starts).
    pub fn ask_keyframe(&self, id: ScreenId, still: bool) {
        let keyframer = {
            let mut inner = self.inner.lock();
            let Some(slot) = inner.streams.get_mut(&id) else {
                return;
            };
            #[cfg(test)]
            {
                slot.asked += 1;
            }
            slot.keyframer.clone()
        };
        if let Some(k) = keyframer {
            k.ask();
            if still {
                k.picture_again();
            }
        }
    }

    /// How many keyframes the control loop asked of the encoder of stream `id`.
    #[cfg(test)]
    pub fn keyframes_asked(&self, id: ScreenId) -> u32 {
        self.inner.lock().streams.get(&id).map_or(0, |s| s.asked)
    }

    /// Takes frames of stream `id` from the queue of the headset of `session` as too
    /// late to send, as its outbox does when its network is backed up: it waits for a
    /// keyframe.
    #[cfg(test)]
    pub fn lose_frames(&self, session: SessionId, id: ScreenId) {
        let mut inner = self.inner.lock();
        if let Some(d) = inner
            .receivers
            .get_mut(&session)
            .and_then(|r| r.streams.get_mut(&id))
        {
            d.need_keyframe = true;
            d.waits_told = false;
        }
    }

    /// Asks for one keyframe of each stream whose screen went still `after` ago and
    /// that sent new pictures since its last keyframe: nobody sees it (nothing moves),
    /// and it clears whatever errors the pictures since then may have left in a
    /// decoder. Keyframes come no other way but this and on request (see
    /// `encoder::X264_GOP`). It comes with the next frame the source sends (its
    /// keepalive on a still screen).
    ///
    /// After a big frame (see [`big_frame`]) the picture on the screen is coarse, and
    /// would stay so until then: the keyframe is asked for `early` instead, which
    /// sharpens it (once a pause: then it is settled), and the source is asked for its
    /// picture at once (a capture that pushes its own frames, KWin's stream through
    /// the feed among them). Small frames (typing, scrolling)
    /// wait `after` as before.
    /// Returns how many it asked for.
    pub fn still_keyframes(&self, after: Duration, early: Duration) -> usize {
        let now = Instant::now();
        let keyframers: Vec<_> = self
            .inner
            .lock()
            .streams
            .values_mut()
            .filter(|s| s.still_due(after, early).is_some_and(|t| now >= t))
            .map(|s| {
                s.unsettled = false;
                let sharpen = std::mem::take(&mut s.coarse);
                if sharpen {
                    s.tally.sharpened += 1;
                    debug!(
                        "{}: still after a big change, a keyframe to sharpen it",
                        s.name
                    );
                } else {
                    debug!("{}: still, a keyframe", s.name);
                }
                (s.keyframer.clone(), sharpen)
            })
            .collect();
        let n = keyframers.len();
        for (k, sharpen) in keyframers {
            if let Some(k) = k {
                k.ask();
                if sharpen {
                    k.picture_again();
                }
            }
        }
        n
    }

    /// When [`Router::still_keyframes`] next has a keyframe to ask for, with the same
    /// `after` and `early`: the control loop wakes then, so a coarse picture is
    /// sharpened on time, not at its next housekeeping.
    pub fn still_due(&self, after: Duration, early: Duration) -> Option<Instant> {
        self.inner
            .lock()
            .streams
            .values()
            .filter_map(|s| s.still_due(after, early))
            .min()
    }

    /// The encoder of stream `id` encodes at `kbps` from now on, sharpens a still
    /// picture with a keyframe or not (see `StreamSlot::sharpens`), and fell back to
    /// the faster preset for dropping frames or not.
    pub fn set_tuning(&self, id: ScreenId, kbps: u32, sharpens: bool, slowed: bool) {
        if let Some(slot) = self.inner.lock().streams.get_mut(&id) {
            slot.kbps = kbps;
            slot.sharpens = sharpens;
            slot.slowed = slowed;
            slot.tunings = slot.tunings.wrapping_add(1);
            slot.coarse &= sharpens;
        }
    }

    /// Asks every running encoder for a keyframe.
    pub fn force_keyframes(&self) {
        let keyframers: Vec<_> = self
            .inner
            .lock()
            .streams
            .values()
            .filter_map(|s| s.keyframer.clone())
            .collect();
        for k in keyframers {
            k.ask();
        }
    }

    /// Stream `id` stops: every headset that had it hears so.
    pub fn remove_stream(&self, id: ScreenId) {
        let mut inner = self.inner.lock();
        if inner.streams.remove(&id).is_none() {
            return;
        }
        let mut over = Vec::new();
        let RouterInner {
            routes, receivers, ..
        } = &mut *inner;
        for (session, route, r) in joined(routes, receivers) {
            let Some(d) = r.streams.remove(&id) else {
                continue;
            };
            let end = HostMsg::StreamEnd {
                id: id.wire(),
                generation: d.generation,
            };
            if d.known && !route.tx.control(end) {
                over.push(session);
            }
        }
        for session in over {
            inner.receivers.remove(&session);
        }
        // The pointer may have been on it.
        inner.tell_cursor(None);
    }

    /// The headset of `session` showed frame `seq` of `generation` of stream `id`.
    pub fn frame_shown(&self, session: SessionId, id: ScreenId, generation: Gen, seq: u32) {
        let mut inner = self.inner.lock();
        let Some(d) = inner
            .receivers
            .get_mut(&session)
            .and_then(|r| r.streams.get_mut(&id))
        else {
            return;
        };
        if d.generation != generation {
            return;
        }
        // The headset reports only some frames: older ones are done too.
        match d.sent.shown(seq) {
            Some(sent) => d.shown.add(sent.elapsed()),
            None => debug!("shown frame {seq} of {id} is unknown"),
        }
    }

    /// What the encoder of stream `id` says. Returns `true` when it should produce a
    /// keyframe.
    pub fn on_event(&self, id: ScreenId, event: EncoderEvent) -> bool {
        let mut inner = self.inner.lock();
        let RouterInner {
            streams,
            routes,
            receivers,
            ..
        } = &mut *inner;
        // Streams whose queued frames were too late to send: they need a keyframe.
        for (_, route, r) in joined(routes, receivers) {
            for lost in route.tx.take_dropped() {
                if let Some(d) = r.streams.get_mut(&ScreenId::from_wire(lost)) {
                    d.need_keyframe = true;
                    d.waits_told = false;
                }
            }
        }
        let Some(slot) = streams.get_mut(&id) else {
            return false;
        };
        match event {
            EncoderEvent::Size {
                width,
                height,
                kbps,
                sharpens,
            } => {
                info!(
                    "{}: streaming {width}x{height} at {} Mbit/s",
                    slot.name,
                    kbps / 1000
                );
                slot.size = Some((width, height));
                slot.kbps = kbps;
                slot.sharpens = sharpens;
                let (mut fit_one, mut one_too_big) = (false, false);
                for (_, route, r) in joined(routes, receivers) {
                    let too_big = too_big(&route.headset, slot);
                    let d = r.streams.entry(id).or_default();
                    d.announced = false;
                    d.need_keyframe = true;
                    d.waits_told = false;
                    d.too_big = too_big;
                    fit_one |= !too_big;
                    one_too_big |= too_big;
                }
                // Whether its display stands failed for every headset is the control
                // loop's to say: it hears the size was said.
                self.tell(crate::events::Event::StreamSized(id));
                let too_big = one_too_big && !fit_one;
                if !too_big && one_too_big {
                    info!(
                        "{}: {width}x{height} in {:?} is larger than one headset decodes: not sent to it",
                        slot.name, slot.codec
                    );
                }
                // The pointer on it can be told across its picture now.
                inner.tell_cursor(None);
                // A keyframe at once, unless no headset takes it.
                !too_big
            }
            // Said straight to the desktop's worker, which owns the encoder (see
            // `worker::run::encoders::encoder_sink`): nothing of it is the router's.
            EncoderEvent::Failed(_) | EncoderEvent::SourceLost(_) | EncoderEvent::Unopened(_) => {
                false
            }
            EncoderEvent::Frame {
                pts_us,
                keyframe,
                data,
                timing,
            } => {
                slot.tally.add(keyframe, data.len(), timing);
                if !timing.is_some_and(|t| t.repeat) {
                    slot.changed = Some(Instant::now());
                    slot.unsettled = !keyframe;
                } else if keyframe {
                    slot.unsettled = false;
                }
                // A keyframe is sharp; a big frame after it is not.
                slot.coarse =
                    !keyframe && slot.sharpens && (slot.coarse || big_frame(data.len(), slot.kbps));
                let now = Instant::now();
                if keyframe {
                    slot.keyframe_at = Some(now);
                    let mut wanted = self.snapshot.lock();
                    if wanted.as_ref().is_some_and(|(want, _)| *want == id)
                        && let Some((_, tx)) = wanted.take()
                    {
                        let _ = tx.try_send(data.clone());
                    }
                }
                let key_now = Self::fan_out(slot, routes, receivers, id, pts_us, keyframe, data);
                // Headsets that began to wait for a keyframe with this frame: the
                // control loop decides when one is asked for (see `crate::keyframes`).
                for session in &slot.waits {
                    self.tell(crate::events::Event::KeyframeWait(*session, id, now));
                }
                // The keyframe comes with the next frame: on a still screen, now.
                if key_now && !slot.flowing(now) {
                    self.picture_now(id, slot.keyframer.as_ref());
                }
                key_now
            }
        }
    }
}

#[cfg(test)]
mod tests;
