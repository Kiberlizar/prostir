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

//!
//! What each frame needs is the stream's own, under a lock of its own ([`StreamTx`]):
//! the encoder's thread takes that lock and, for each headset, the lock of its outbox
//! (which keeps what that headset has of the stream, `outbox/delivery.rs`), never a
//! lock another encoder takes for its frames. The router itself is the list of the
//! streams, the control loop's route table and the pointer; the control loop and the
//! desktop's worker take its lock, an encoder only when it says a new size.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use log::{debug, info};
use prostir_proto::state;
use prostir_proto::{Codec, HostMsg};

use crate::cursor::{self, At, Pointer, Told};
use crate::encoder::{EncoderEvent, Gate, Level};
use crate::events::{EventSink, SessionId};
use crate::keyframes::{Facts, Taker};
use crate::locks::{self, Ordered};
use crate::outbox::Outbox;
use crate::outbox::delivery::Delivery;
use crate::platform::{CursorEvent, OutputKey};
use crate::priority::{Levels, Why};
use crate::screen::ScreenId;
use crate::stats::{Counts, Delivered, GateStats, Made, Shown};

mod fanout;
mod routes;
mod stats;

use fanout::SoundTx;
pub use fanout::StreamTx;
pub use routes::{Route, Routes};
use stats::Tally;

/// A stream as its encoder makes it, the same for every headset: what is under the
/// lock of its [`StreamTx`].
struct StreamSlot {
    /// The number of its encoder: each encoder of a stream starts it anew for every
    /// headset (see `outbox/delivery.rs`).
    epoch: u64,
    /// Another encoder took the stream over, or it stopped: nothing of this one goes
    /// anywhere any more.
    retired: bool,
    /// The control loop's route table, as the router had it last: whom its frames go
    /// to. A copy of its own, so a frame reads no lock of anyone else's.
    routes: Arc<Routes>,
    /// The screen's name, for the log.
    name: String,
    size: Option<(u32, u32)>,
    /// What the encoder makes, announced with the stream.
    codec: Codec,
    /// The sessions whose headset does not decode its picture (see [`too_big`]), as of
    /// its size and the route table: a frame does not touch their outboxes.
    too_big_for: Vec<SessionId>,
    /// The sessions whose headset is off that have the stream marked as waiting for a
    /// fresh picture (see `Outbox::deliver_frame`): nothing changes there until the
    /// table or the size does, so a frame does not touch their outboxes either.
    marked_off: Vec<SessionId>,
    /// When the encoder started, for the log of how long its first picture took (and
    /// for the control loop, which tells one encoder of the stream from the next).
    since: Instant,
    /// When its last two frames came, and its last keyframe.
    last_frames: [Option<Instant>; 2],
    keyframe_at: Option<Instant>,
    /// Asks its encoder for a keyframe, once the encoder runs.
    keyframer: Option<crate::encoder::Keyframer>,
    /// A screenshot waiting for its next keyframe (see [`Router::want_snapshot`]).
    snapshot: Option<std::sync::mpsc::SyncSender<Vec<u8>>>,
    /// How many keyframes the control loop asked of its encoder (see
    /// [`Router::ask_keyframe`]), for tests.
    #[cfg(test)]
    asked: u32,
    /// The headsets that began to wait for a keyframe with the last frame (the control
    /// loop hears of them): kept between frames so a frame allocates nothing for them
    /// (see [`StreamSlot::fan_out`]).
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

    /// Finds again which sessions of its route table its picture is too large for, and
    /// has each headset that is off marked anew with the next frame.
    fn refit(&mut self) {
        let (size, codec) = (self.size, self.codec);
        self.marked_off.clear();
        self.too_big_for.clear();
        for (session, route) in self.routes.iter() {
            if size.is_some_and(|(w, h)| !route.headset.fits(codec, w, h)) {
                self.too_big_for.push(session);
            }
        }
    }

    /// Sets its frame gate to `level`, as the control loop decided for `why`; said
    /// where it changed.
    fn set_level(&self, (level, why): (Level, Why)) {
        let Some(gate) = &self.gate else {
            return;
        };
        let Some(before) = gate.set_level(level) else {
            return;
        };
        // More frames: the one waiting at the gate goes now.
        if level > before
            && let Some(k) = &self.keyframer
        {
            k.speed_up();
        }
        let fps = f64::from(gate.fps_mhz()) / 1e3;
        let why = why.says();
        match level {
            Level::Full => info!("{}: every frame, {fps:.0} a second ({why})", self.name),
            Level::Side => info!("{}: half its frames, {fps:.0} a second ({why})", self.name),
            Level::Glance => info!("{}: {fps:.0} frames a second, Focus ({why})", self.name),
        }
    }

    /// The control loop's table is `routes` now, in place of the one it had: each
    /// headset that came (a session, or a session's new outbox or headset) gets stream
    /// `id` from its next keyframe, only if it decodes it; each that stays follows its
    /// route (see [`follow`]), and where it needs a fresh picture of the stream, the
    /// stream goes into `fresh`. Returns the table it had.
    fn follow_routes(
        &mut self,
        id: ScreenId,
        routes: &Arc<Routes>,
        now: Instant,
        fresh: &mut Vec<ScreenId>,
    ) -> Arc<Routes> {
        let before = std::mem::replace(&mut self.routes, Arc::clone(routes));
        for (session, route) in routes.iter() {
            if let Some(old) = before.get(session).filter(|old| same_headset(old, route)) {
                route.tx.deliveries(|ds| {
                    if !ds.cut
                        && let Some(d) = ds.streams.get_mut(&id.wire())
                    {
                        follow(d, id, old, route, now, fresh);
                    }
                });
                continue;
            }
            let too_big = too_big(&route.headset, self);
            if let (true, Some((w, h))) = (too_big, self.size) {
                info!(
                    "{}: {w}x{h} in {:?} is larger than one headset decodes: not sent to it",
                    self.name, self.codec
                );
            }
            let delivery = Delivery {
                epoch: self.epoch,
                too_big,
                fresh_since: Some(now),
                ..Delivery::default()
            };
            route
                .tx
                .deliveries(|ds| ds.streams.insert(id.wire(), delivery));
        }
        self.refit();
        before
    }

    /// Nothing of this encoder goes anywhere any more: returns the route table it had,
    /// to be let go of once its lock is (an outbox it holds the last of goes with it).
    fn retire(&mut self) -> Arc<Routes> {
        self.retired = true;
        std::mem::take(&mut self.routes)
    }
}

/// Whether `route` goes to the headset `before` went to: the same outbox and headset.
/// A session's outbox and headset come with it and stay: another is another headset,
/// which starts anew.
fn same_headset(before: &Route, route: &Route) -> bool {
    Arc::ptr_eq(&before.tx, &route.tx) && before.headset == route.headset
}

/// A headset's route went from `before` to `route` (the same outbox and headset), `d`
/// being what it has of stream `id`: put on again, it waits for a keyframe, and if it
/// may get the stream only now and the stream sent frames meanwhile, `id` goes into
/// `fresh`, which it needs a fresh picture of. Taken off, or the display listed or not
/// any more, the control loop hears again that it waits for a keyframe once it skips a
/// frame (see [`StreamSlot::fan_out`]).
fn follow(
    d: &mut Delivery,
    id: ScreenId,
    before: &Route,
    route: &Route,
    now: Instant,
    fresh: &mut Vec<ScreenId>,
) {
    if before.worn != route.worn {
        d.waits_told = false;
        if route.worn && !d.too_big {
            d.need_keyframe = true;
            d.fresh_since = Some(now);
            if std::mem::take(&mut d.held) {
                fresh.push(id);
            }
        }
    }
    let (was, is) = (
        before.published.contains(&id),
        route.published.contains(&id),
    );
    if was != is {
        d.waits_told = false;
    }
    if is && !was && std::mem::take(&mut d.held) {
        d.fresh_since = Some(now);
        fresh.push(id);
    }
}

/// Whether the picture of `slot` is larger than a headset that decodes what `headset`
/// says decodes.
fn too_big(headset: &state::HeadsetCaps, slot: &StreamSlot) -> bool {
    slot.size
        .is_some_and(|(w, h)| !headset.fits(slot.codec, w, h))
}

/// Where a stream's picture is on the desktop, for the pointer (see `cursor.rs`).
struct Place {
    /// Its output on the desktop, where the pointer is said to be.
    key: Option<OutputKey>,
    /// Its frames keep the pointer (a window panel): it counts as on none of the
    /// displays there.
    keeps_pointer: bool,
    /// Its size as streamed, once its encoder said it, and its codec: a headset that
    /// does not decode it is told the pointer is on none of its displays.
    size: Option<(u32, u32)>,
    codec: Codec,
}

/// What the router's lock keeps (`locks::Level::Router`): no frame takes it.
struct RouterInner {
    /// Every stream's sender, the one of its encoder now.
    streams: BTreeMap<ScreenId, Arc<StreamTx>>,
    /// Where everything goes, as the control loop said last (see
    /// [`Router::set_routes`]). What each headset has of what goes to it is in its
    /// outbox (see `outbox/delivery.rs`).
    routes: Arc<Routes>,
    /// Where each stream's picture is, for the pointer.
    places: BTreeMap<ScreenId, Place>,
    /// What each session's headset was sent of the mouse pointer.
    told: BTreeMap<SessionId, Told>,
    /// Encoders started: the number of the last (see [`StreamSlot::epoch`]).
    encoders: u64,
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
    /// Tells the headsets on the head where the pointer is now and how it looks, where
    /// that is news to them (`only`: to that one). Nothing while it is in the pictures.
    fn tell_cursor(&mut self, only: Option<SessionId>) {
        if !self.cursor_apart {
            return;
        }
        let RouterInner {
            places,
            routes,
            told,
            pointer,
            ..
        } = self;
        // The stream of the output it is on (not a window panel, whose frames keep the
        // pointer), its point across that picture, and the picture's size as streamed.
        let on = pointer.at().and_then(|(key, x, y, native)| {
            places.iter().find_map(|(id, p)| {
                (p.key.as_ref() == Some(key) && !p.keeps_pointer)
                    .then(|| Some((*id, cursor::uv_of(x, y, native), p.size?, p.codec)))
                    .flatten()
            })
        });
        let look = pointer.look(on.map(|(_, _, size, _)| size));
        let shape = look.map_or(0, |(id, _)| id);
        for (session, route) in routes.iter() {
            if only.is_some_and(|o| o != session) || !route.worn {
                continue;
            }
            let at = match on {
                Some((id, (u, v), (w, h), codec))
                    if route.published.contains(&id) && route.headset.fits(codec, w, h) =>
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
            let told = told.entry(session).or_default();
            if !told.news(at) {
                continue;
            }
            if told.needs(shape)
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
    inner: Ordered<RouterInner>,
    /// The PC's sound on its way, under its own lock.
    sound: SoundTx,
    /// The control loop, told when a keyframe is asked of a still screen (its source
    /// then has to send a picture: see [`Router::stream_event`]), when a headset begins
    /// to wait for a keyframe (`Event::KeyframeWait`: when to ask for one is the
    /// control loop's to say) and when an encoder said its size (`Event::StreamSized`:
    /// whether its display stands failed for being larger than every headset decodes
    /// is the control loop's to say, see `crate::too_big`). Each stream has a copy.
    events: Option<EventSink>,
}

impl Router {
    /// A router that tells nobody what it finds, for tests.
    #[cfg(test)]
    pub fn new() -> Self {
        Self::telling(None)
    }

    /// A router that tells the control loop what it finds through `events`.
    pub fn with_events(events: EventSink) -> Self {
        Self::telling(Some(events))
    }

    fn telling(events: Option<EventSink>) -> Self {
        Self {
            inner: Ordered::new(
                locks::Level::Router,
                RouterInner {
                    streams: BTreeMap::new(),
                    routes: Arc::default(),
                    places: BTreeMap::new(),
                    told: BTreeMap::new(),
                    encoders: 0,
                    pointer: Pointer::default(),
                    cursor_apart: false,
                    levels: Levels::default(),
                },
            ),
            sound: SoundTx::default(),
            events,
        }
    }

    /// The sender of stream `id` now, taken out of the router's lock at once.
    fn stream(&self, id: ScreenId) -> Option<Arc<StreamTx>> {
        self.inner.lock().streams.get(&id).map(Arc::clone)
    }

    /// The sender of stream `id` now, for tests that stand for its encoder.
    #[cfg(test)]
    pub fn sender(&self, id: ScreenId) -> Option<Arc<StreamTx>> {
        self.stream(id)
    }

    /// Every stream's sender now, taken out of the router's lock at once.
    fn streams(&self) -> Vec<(ScreenId, Arc<StreamTx>)> {
        let inner = self.inner.lock();
        inner
            .streams
            .iter()
            .map(|(id, s)| (*id, Arc::clone(s)))
            .collect()
    }

    /// The control loop's route table (see [`Routes`]) in place of the one before,
    /// whole. A headset that came gets the streams there are, each only as large as it
    /// decodes: one larger never starts there (no `StreamStart`), and its `Displays`
    /// says it failed instead (see `Displays::displays_part`), so one display too big
    /// is not the end of anyone's session (one larger than every headset decodes the
    /// control loop marks failed for all, see `crate::too_big`). One gone gets nothing
    /// more. Returns the streams a headset put on again, or given a display it was not
    /// before, needs a fresh picture of: they sent frames it did not get.
    ///
    /// Each stream takes the table at the end of a frame (its lock): a frame goes
    /// whole by the old table or by the new.
    pub fn set_routes(&self, routes: Arc<Routes>) -> Vec<ScreenId> {
        let now = Instant::now();
        let mut inner = self.inner.lock();
        let before = std::mem::replace(&mut inner.routes, routes);
        let routes = Arc::clone(&inner.routes);
        let RouterInner { streams, told, .. } = &mut *inner;
        told.retain(|session, _| routes.get(*session).is_some());
        for (session, route) in routes.iter() {
            // A headset that came: the pointer anew.
            if !before
                .get(session)
                .is_some_and(|old| same_headset(old, route))
            {
                told.insert(session, Told::default());
            }
        }
        // It gets the sound from now on.
        let sound_before = self.sound.follow_routes(&routes);
        let mut fresh = Vec::new();
        for (id, stream) in streams.iter() {
            let mut slot = stream.slot.lock();
            let old = slot.follow_routes(*id, &routes, now, &mut fresh);
            // An outbox this held the last of goes once the stream's lock is let go.
            drop(slot);
            drop(old);
        }
        // The pointer as it is now, to each headset to which that is news: one that
        // came (its snapshot is queued, the control loop decided whether the pointer
        // goes apart with it counted), one put on again, one told of other displays.
        inner.tell_cursor(None);
        drop(inner);
        drop(before);
        drop(sound_before);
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
        self.stream(id)
            .is_some_and(|s| s.slot.lock().flowing(Instant::now()))
    }

    /// Whether stream `id` goes to a headset on the head already and sends frames now
    /// (its picture moves), so a keyframe asked of its encoder comes with the next
    /// one: starting it over would only make that headset miss a moment.
    pub fn live(&self, id: ScreenId) -> bool {
        let Some(stream) = self.stream(id) else {
            return false;
        };
        let slot = stream.slot.lock();
        slot.flowing(Instant::now())
            && slot.routes.iter().any(|(_, route)| {
                route.worn
                    && route.tx.deliveries(|ds| {
                        !ds.cut && ds.streams.get(&id.wire()).is_some_and(|d| d.announced)
                    })
            })
    }

    /// The streams a headset on the head waits for a fresh picture of while nothing at
    /// all came of them since it began to wait (a still picture: a keyframe asked for
    /// may never come), each with since when, the earliest such headset's. Whether
    /// one starts over for it is the control loop's to say (see `crate::starved`).
    pub fn fresh_waits(&self) -> Vec<(ScreenId, Instant)> {
        let mut waits = Vec::new();
        for (id, stream) in self.streams() {
            let slot = stream.slot.lock();
            // One that never sent a frame is starting: its first is a keyframe.
            let Some(last) = slot.last_frames[0] else {
                continue;
            };
            let since = slot
                .routes
                .iter()
                .filter(|(_, route)| route.worn && route.published.contains(&id))
                .filter_map(|(_, route)| {
                    route.tx.deliveries(|ds| {
                        let d = ds
                            .streams
                            .get(&id.wire())
                            .filter(|d| !ds.cut && !d.too_big)?;
                        d.fresh_since.filter(|t| last < *t)
                    })
                })
                .min();
            if let Some(since) = since {
                waits.push((id, since));
            }
        }
        waits
    }

    /// Stream `id`'s last frames, and since when the headset of `session` waits for a
    /// fresh picture of it, `ago` earlier than they were: for tests of a long wait.
    #[cfg(test)]
    pub fn earlier_by(&self, session: SessionId, id: ScreenId, ago: Duration) {
        if let Some(stream) = self.stream(id) {
            let mut slot = stream.slot.lock();
            for t in slot.last_frames.iter_mut().flatten() {
                *t -= ago;
            }
        }
        if let Some(route) = self.routes().get(session) {
            route.tx.deliveries(|ds| {
                if let Some(d) = ds.streams.get_mut(&id.wire()) {
                    d.fresh_since = d.fresh_since.map(|t| t - ago);
                }
            });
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
            let RouterInner { routes, told, .. } = &mut *inner;
            for (session, route) in routes.iter() {
                if let Some(told) = told.get_mut(&session)
                    && told.told()
                    && told.news(At::NOWHERE)
                {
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
        if let Some(place) = inner.places.get_mut(&id) {
            place.key = Some(key);
            place.keeps_pointer = keeps_pointer;
            inner.tell_cursor(None);
        }
    }

    /// What each stream's encoder made, its gate let through, and each headset got of
    /// it since the counts were last taken, up to `now`; they count anew from there.
    /// What to make of them is the control loop's (see `crate::stats`).
    pub fn take_counts(&self, now: Instant) -> Counts {
        let made: Vec<Made> = self
            .streams()
            .into_iter()
            .map(|(id, stream)| {
                let mut s = stream.slot.lock();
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
                    id,
                    name: s.name.clone(),
                    started: s.since,
                    tunings: s.tunings,
                    sharpens: s.sharpens,
                    slowed: s.slowed,
                    stats,
                }
            })
            .collect();
        let name = |id: ScreenId| {
            made.iter()
                .find(|m| m.id == id)
                .map_or_else(String::new, |m| m.name.clone())
        };
        let inner = self.inner.lock();
        let sessions = inner
            .routes
            .iter()
            .filter_map(|(session, route)| {
                let shown = route.tx.deliveries(|ds| {
                    (!ds.cut).then(|| {
                        ds.streams
                            .iter_mut()
                            .map(|(id, d)| {
                                let id = ScreenId::from_wire(*id);
                                Shown {
                                    id,
                                    name: name(id),
                                    shown: std::mem::take(&mut d.shown),
                                    skipped: std::mem::take(&mut d.skipped),
                                }
                            })
                            .collect()
                    })
                })?;
                Some(Delivered {
                    session,
                    outbox: route.tx.take_stats(),
                    streams: shown,
                })
            })
            .collect();
        drop(inner);
        let silent = self.sound.take_silent();
        Counts {
            streams: made,
            sessions,
            silent,
        }
    }

    /// Has the encoder of stream `id` that started at `started` (see
    /// [`Router::take_counts`]) go to the faster preset, at a keyframe asked for now,
    /// as the control loop decided for one that keeps dropping frames: whether it did
    /// (not another encoder of the stream since, nor one on it already).
    pub fn slow_down(&self, id: ScreenId, started: Instant) -> bool {
        let keyframer = self.stream(id).and_then(|stream| {
            let slot = stream.slot.lock();
            slot.keyframer.clone().filter(|_| slot.since == started)
        });
        // Asked without the stream's lock, as every ask of an encoder is.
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
        let Some(stream) = self.stream(id) else {
            return false;
        };
        let mut slot = stream.slot.lock();
        if slot.since != started {
            return false;
        }
        slot.slowed = true;
        slot.sharpens = false;
        slot.coarse = false;
        true
    }

    /// Sends a control message to every headset with a session. Never blocks.
    pub fn send_all(&self, msg: &HostMsg) {
        let inner = self.inner.lock();
        for (_, route) in inner.routes.iter() {
            route.tx.control_or_cut(msg.clone());
        }
    }

    /// The size and codec stream `id` goes out in, once its encoder has said its size.
    pub fn stream_format(&self, id: ScreenId) -> Option<((u32, u32), Codec)> {
        let stream = self.stream(id)?;
        let slot = stream.slot.lock();
        Some((slot.size?, slot.codec))
    }

    /// When the encoder of stream `id` started (none: no stream): one encoder of the
    /// stream told from the next.
    pub fn stream_started(&self, id: ScreenId) -> Option<Instant> {
        Some(self.stream(id)?.slot.lock().since)
    }

    /// The size and codec of every stream whose encoder has said its size.
    pub fn stream_formats(&self) -> Vec<(ScreenId, (u32, u32), Codec)> {
        self.streams()
            .into_iter()
            .filter_map(|(id, stream)| {
                let slot = stream.slot.lock();
                Some((id, slot.size?, slot.codec))
            })
            .collect()
    }

    /// Whether the encoder of stream `id` fell back to the faster preset for dropping
    /// frames with the slower one.
    pub fn slowed(&self, id: ScreenId) -> bool {
        self.stream(id).is_some_and(|s| s.slot.lock().slowed)
    }

    /// The size stream `id` goes out at, once its encoder has said.
    pub fn stream_size(&self, id: ScreenId) -> Option<(u32, u32)> {
        self.stream(id)?.slot.lock().size
    }

    /// Stream `id` (named `name`) starts, or starts over with a new encoder making
    /// `codec`: every headset gets it announced anew, and one that had it is told when
    /// it ends. Returns the stream's sender, which the encoder hands its frames and
    /// size to (see [`Router::stream_event`]); the one before is retired.
    pub fn add_stream(&self, id: ScreenId, codec: Codec, name: String) -> Arc<StreamTx> {
        let mut inner = self.inner.lock();
        inner.encoders += 1;
        let epoch = inner.encoders;
        let mut slot = StreamSlot {
            epoch,
            retired: false,
            routes: Arc::clone(&inner.routes),
            name,
            size: None,
            codec,
            too_big_for: Vec::new(),
            marked_off: Vec::new(),
            since: Instant::now(),
            last_frames: [None; 2],
            keyframe_at: None,
            keyframer: None,
            snapshot: None,
            #[cfg(test)]
            asked: 0,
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
        // The encoder before is done with: a screenshot that waited for its keyframe
        // waits for this one's.
        let before = inner.streams.get(&id).map(|old| {
            let mut old = old.slot.lock();
            slot.snapshot = old.snapshot.take();
            old.retire()
        });
        let stream = Arc::new(StreamTx::new(id, self.events.clone(), slot));
        inner.streams.insert(id, Arc::clone(&stream));
        inner.places.insert(
            id,
            Place {
                key: None,
                keeps_pointer: false,
                size: None,
                codec,
            },
        );
        for (_, route) in inner.routes.iter() {
            route.tx.deliveries(|ds| {
                if !ds.cut {
                    ds.of(id.wire(), epoch);
                }
            });
        }
        drop(inner);
        drop(before);
        stream
    }

    /// The encoder of stream `id` runs: keyframes are asked of it through `keyframer`
    /// (see [`Router::force_keyframe`]), and its frames go through its gate at the
    /// stream's level.
    pub fn set_keyframer(&self, id: ScreenId, keyframer: crate::encoder::Keyframer) {
        let gate = keyframer.gate().clone();
        if let Some(stream) = self.stream(id) {
            stream.slot.lock().keyframer = Some(keyframer);
        }
        self.set_gate(id, gate);
    }

    /// The frames of stream `id` go through `gate`, set to the stream's level now.
    pub fn set_gate(&self, id: ScreenId, gate: Arc<Gate>) {
        let inner = self.inner.lock();
        let Some(stream) = inner.streams.get(&id) else {
            return;
        };
        let mut slot = stream.slot.lock();
        slot.gate = Some(gate);
        slot.tunings = slot.tunings.wrapping_add(1);
        slot.slowed = false;
        slot.set_level(inner.levels.of(id));
    }

    /// The control loop decided how many frames each stream gets (see
    /// `Displays::levels_follow`): every encoder's gate is set to it, and each one
    /// that starts later.
    pub fn set_levels(&self, levels: Levels) {
        let mut inner = self.inner.lock();
        inner.levels = levels;
        for (id, stream) in &inner.streams {
            stream.slot.lock().set_level(inner.levels.of(*id));
        }
    }

    /// Asks the encoder of stream `id` for a keyframe now, if it runs: from any thread,
    /// without waiting for the desktop's worker that owns the encoder.
    pub fn force_keyframe(&self, id: ScreenId) {
        let keyframer = self
            .stream(id)
            .and_then(|s| s.slot.lock().keyframer.clone());
        if let Some(k) = keyframer {
            k.ask();
        }
    }

    /// A screenshot of stream `id` waits for its next keyframe, which goes to `tx`
    /// (once): the screenshot of a display the desktop cannot take alone.
    pub fn want_snapshot(&self, id: ScreenId, tx: std::sync::mpsc::SyncSender<Vec<u8>>) {
        if let Some(stream) = self.stream(id) {
            stream.slot.lock().snapshot = Some(tx);
        }
    }

    /// The screenshot of stream `id` waits no more.
    pub fn drop_snapshot(&self, id: ScreenId) {
        if let Some(stream) = self.stream(id) {
            stream.slot.lock().snapshot = None;
        }
    }

    /// What the control loop decides stream `id`'s keyframes by (see
    /// `crate::keyframes`), and the outbox of each headset it goes to, in the order of
    /// `Facts::takers`. Only the stream's lock and each outbox's in turn are taken:
    /// whether a keyframe still waits in an outbox, the caller reads after.
    pub fn keyframe_facts(&self, id: ScreenId) -> Option<(Facts, Vec<Arc<Outbox>>)> {
        let now = Instant::now();
        let stream = self.stream(id)?;
        let slot = stream.slot.lock();
        let (takers, outboxes) = slot
            .routes
            .iter()
            .filter(|(_, route)| route.worn && route.published.contains(&id))
            .filter_map(|(session, route)| {
                let waits = route.tx.deliveries(|ds| {
                    let d = ds
                        .streams
                        .get(&id.wire())
                        .filter(|d| !ds.cut && !d.too_big)?;
                    Some(d.need_keyframe)
                })?;
                let taker = Taker {
                    session,
                    waits,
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
        let Some(stream) = self.stream(id) else {
            return;
        };
        #[cfg(test)]
        {
            stream.slot.lock().asked += 1;
        }
        let keyframer = stream.slot.lock().keyframer.clone();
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
        self.stream(id).map_or(0, |s| s.slot.lock().asked)
    }

    /// Takes frames of stream `id` from the queue of the headset of `session` as too
    /// late to send, as its outbox does when its network is backed up: it waits for a
    /// keyframe.
    #[cfg(test)]
    pub fn lose_frames(&self, session: SessionId, id: ScreenId) {
        if let Some(route) = self.routes().get(session) {
            route.tx.deliveries(|ds| {
                if let Some(d) = ds.streams.get_mut(&id.wire()) {
                    d.need_keyframe = true;
                    d.waits_told = false;
                }
            });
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
            .streams()
            .into_iter()
            .filter_map(|(_, stream)| {
                let mut s = stream.slot.lock();
                if !s.still_due(after, early).is_some_and(|t| now >= t) {
                    return None;
                }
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
                Some((s.keyframer.clone(), sharpen))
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
        self.streams()
            .into_iter()
            .filter_map(|(_, s)| s.slot.lock().still_due(after, early))
            .min()
    }

    /// The encoder of stream `id` encodes at `kbps` from now on, sharpens a still
    /// picture with a keyframe or not (see `StreamSlot::sharpens`), and fell back to
    /// the faster preset for dropping frames or not.
    pub fn set_tuning(&self, id: ScreenId, kbps: u32, sharpens: bool, slowed: bool) {
        if let Some(stream) = self.stream(id) {
            let mut slot = stream.slot.lock();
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
            .streams()
            .into_iter()
            .filter_map(|(_, s)| s.slot.lock().keyframer.clone())
            .collect();
        for k in keyframers {
            k.ask();
        }
    }

    /// Stream `id` stops: every headset that had it hears so.
    pub fn remove_stream(&self, id: ScreenId) {
        let mut inner = self.inner.lock();
        let Some(stream) = inner.streams.remove(&id) else {
            return;
        };
        inner.places.remove(&id);
        // Its encoder sends nothing more from here on: what it has sent is queued
        // already, so the end goes after it.
        let before = stream.slot.lock().retire();
        for (_, route) in inner.routes.iter() {
            route.tx.end_stream(id.wire());
        }
        // The pointer may have been on it.
        inner.tell_cursor(None);
        drop(inner);
        drop(before);
    }

    /// What the encoder of `stream` says (from its thread). Returns `true` when it
    /// should produce a keyframe. A frame takes the stream's lock and each headset's
    /// outbox in turn, not the router's: only a new size does, for the pointer.
    pub fn stream_event(&self, stream: &StreamTx, event: EncoderEvent) -> bool {
        match event {
            EncoderEvent::Size {
                width,
                height,
                kbps,
                sharpens,
            } => {
                let Some(key_now) = stream.sized(width, height, kbps, sharpens) else {
                    return false;
                };
                // The pointer on it can be told across its picture now.
                let mut inner = self.inner.lock();
                if inner
                    .streams
                    .get(&stream.id)
                    .is_some_and(|s| std::ptr::eq(Arc::as_ptr(s), stream))
                    && let Some(place) = inner.places.get_mut(&stream.id)
                {
                    place.size = Some((width, height));
                    inner.tell_cursor(None);
                }
                key_now
            }
            EncoderEvent::Frame {
                pts_us,
                keyframe,
                data,
                timing,
            } => stream.frame(pts_us, keyframe, data, timing),
            // Said straight to the desktop's worker, which owns the encoder (see
            // `worker::run::encoders::encoder_sink`): nothing of it is the router's.
            EncoderEvent::Failed(_) | EncoderEvent::SourceLost(_) | EncoderEvent::Unopened(_) => {
                false
            }
        }
    }

    /// What the encoder of stream `id` says, as [`Router::stream_event`] for its
    /// stream now: for tests, which hold no stream's sender.
    #[cfg(test)]
    pub fn on_event(&self, id: ScreenId, event: EncoderEvent) -> bool {
        self.stream(id)
            .is_some_and(|stream| self.stream_event(&stream, event))
    }
}

#[cfg(test)]
mod tests;
