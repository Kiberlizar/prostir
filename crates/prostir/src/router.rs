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

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use log::{debug, info};
use prostir_proto::state::{self, Gen};
use prostir_proto::stats::Histogram;
use prostir_proto::{AUDIO_CHANNELS, Codec, HostMsg, MAX_SOUND_PIECE};

use crate::cursor::{self, At, Pointer, Told};
use crate::encoder::{EncoderEvent, FrameTiming, Gate, Level};
use crate::events::SessionId;
use crate::keyframes::{Facts, Taker};
use crate::locks::{self, Ordered};
use crate::outbox::Outbox;
use crate::platform::{CursorEvent, OutputKey};
use crate::priority::Levels;
use crate::screen::ScreenId;
use crate::stats::{Counts, Delivered, GateStats, Made, Shown, StreamStats};

mod sent;

use sent::SentFrames;

/// Slices of sound that are nothing but zeros, in a row, after which no more go out:
/// 200 ms of silence. The first slice with sound goes at once, so nothing waits for
/// it; the headset plays a gap as silence.
const SILENT_SLICES: u32 = 20;
/// Slices of silence sent right before the sound that ends a gap: the headset's
/// player starts from an empty buffer, and these fill it, so the sound does not
/// start with a click or run dry at once.
const PRIME_SLICES: u32 = 2;

/// Whether the sound is worth sending: not after [`SILENT_SLICES`] of silence.
#[derive(Debug, Default)]
struct Quiet {
    /// Slices of silence in a row.
    zeros: u32,
    /// Slices not sent since the counts were last taken, being silence.
    held: u32,
}

/// What goes out of a slice of sound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pass {
    /// The slice, as it is.
    Send,
    /// This many slices of silence first, then the slice: sound after a gap.
    AfterSilence(u32),
    /// Nothing: silence after silence.
    Hold,
}

impl Quiet {
    /// What goes out of `pcm`.
    fn pass(&mut self, pcm: &[u8]) -> Pass {
        // No early exit: the whole slice is looked at in wide steps, about 100 ns.
        if pcm.iter().fold(0, |a, b| a | b) != 0 {
            // The slices held back: priming stands for no more of them than there were,
            // so each priming slice has a time of its own.
            let held = self.zeros.saturating_sub(SILENT_SLICES);
            self.zeros = 0;
            return if held > 0 {
                Pass::AfterSilence(held.min(PRIME_SLICES))
            } else {
                Pass::Send
            };
        }
        self.zeros = self.zeros.saturating_add(1);
        if self.zeros <= SILENT_SLICES {
            Pass::Send
        } else {
            self.held += 1;
            Pass::Hold
        }
    }
}

/// The generation of the next stream start: one counter for every stream of this run
/// of the app, so a frame or a request of an older start is never taken for a new one,
/// across sessions too.
static NEXT_GEN: AtomicU32 = AtomicU32::new(1);

fn next_gen() -> Gen {
    Gen(NEXT_GEN.fetch_add(1, Ordering::Relaxed))
}

/// What a stream's encoder made since the counts were last taken (see
/// [`Router::take_counts`]).
#[derive(Debug, Default)]
struct Tally {
    since: Option<Instant>,
    frames: u32,
    repeats: u32,
    bytes: u64,
    keyframes: u32,
    keyframe_max: u32,
    sharpened: u32,
    timed: u32,
    encode_us: u64,
    encode_us_max: u32,
}

impl Tally {
    fn add(&mut self, keyframe: bool, bytes: usize, timing: Option<FrameTiming>) {
        self.since.get_or_insert_with(Instant::now);
        self.frames += 1;
        self.bytes += bytes as u64;
        if keyframe {
            self.keyframes += 1;
            self.keyframe_max = self.keyframe_max.max(bytes as u32);
        }
        if let Some(t) = timing {
            self.repeats += u32::from(t.repeat);
            self.timed += 1;
            self.encode_us += u64::from(t.encode_us);
            self.encode_us_max = self.encode_us_max.max(t.encode_us);
        }
    }

    /// What it counted up to `now`, and counts anew from there.
    fn take(&mut self, now: Instant) -> StreamStats {
        let t = std::mem::take(self);
        self.since = Some(now);
        StreamStats {
            window_ms: t
                .since
                .map_or(0, |s| now.duration_since(s).as_millis() as u32),
            frames: t.frames,
            repeats: t.repeats,
            bytes: t.bytes,
            keyframes: t.keyframes,
            keyframe_max: t.keyframe_max,
            sharpened: t.sharpened,
            encode_us_avg: (t.encode_us / u64::from(t.timed.max(1))) as u32,
            encode_us_max: t.encode_us_max,
            gate: None,
        }
    }
}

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

/// One session's headset, as the router sends to it.
struct Receiver {
    tx: Arc<Outbox>,
    /// What it decodes: no stream larger goes to it.
    headset: state::HeadsetCaps,
    /// On the head: frames and sound go to it only then.
    worn: bool,
    /// The displays this headset was told about in its session (`Displays`): a stream
    /// starts only once its display is among them, since the start goes in a lane of
    /// its own and must not overtake the list.
    published: BTreeSet<ScreenId>,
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
    /// A slice of sound whose first sample is `at` in this session: numbered before it
    /// goes into the queue, so one the queue drops leaves a gap in the numbers.
    fn send_audio(&mut self, at: u64, pcm: Vec<u8>) {
        let seq = self.audio_seq;
        self.audio_seq = self.audio_seq.wrapping_add(1);
        self.tx.audio(HostMsg::Audio { seq, at, pcm });
    }

    /// Whether the picture of `slot` is larger than this headset decodes.
    fn too_big(&self, slot: &StreamSlot) -> bool {
        slot.size
            .is_some_and(|(w, h)| !self.headset.fits(slot.codec, w, h))
    }
}

struct RouterInner {
    streams: BTreeMap<ScreenId, StreamSlot>,
    /// Every session's headset, by the session's number.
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
        for (session, r) in receivers.iter_mut() {
            if only.is_some_and(|o| o != *session) || !r.worn {
                continue;
            }
            let at = match on {
                Some((id, (u, v), _))
                    if r.published.contains(&id)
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
                r.tx.control(msg.clone());
            }
            r.tx.cursor(at.msg());
        }
    }
}

/// A frame to queue for one headset.
struct Out {
    session: SessionId,
    /// The stream's first frame for this headset: its start goes before it.
    start: Option<HostMsg>,
    /// The frame goes too (not when the headset waits for a keyframe).
    frame: bool,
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

    /// The headset of session `session`, which decodes what `headset` says and is on
    /// the head or not (`worn`), gets the streams through `tx`, each only as large as
    /// it decodes. One larger never starts there (no `StreamStart`): its `Displays`
    /// says it failed instead (see `Displays::displays_part`), so one display too big
    /// is not the end of anyone's session. One larger than every headset decodes the
    /// control loop marks failed for all (see `crate::too_big`).
    pub fn attach(
        &self,
        session: SessionId,
        tx: Arc<Outbox>,
        headset: state::HeadsetCaps,
        worn: bool,
    ) {
        let mut inner = self.inner.lock();
        let mut receiver = Receiver {
            tx,
            headset,
            worn,
            published: BTreeSet::new(),
            streams: BTreeMap::new(),
            cursor: Told::default(),
            audio_seq: 0,
            audio_from: inner.audio_at,
        };
        let now = Instant::now();
        for (id, s) in &inner.streams {
            let too_big = receiver.too_big(s);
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
        inner.receivers.insert(session, receiver);
        // Its snapshot is queued: the pointer as it is now comes right after it (the
        // control loop decided with this headset counted, before attaching it).
        inner.tell_cursor(Some(session));
    }

    /// The session ended: nothing more goes to its headset.
    pub fn detach(&self, session: SessionId) {
        self.inner.lock().receivers.remove(&session);
    }

    /// The headset of `session` is on the head (`worn`) or not: frames and sound go to
    /// it only while it is. Put on again, it returns the streams that sent meanwhile,
    /// which it needs a fresh picture of.
    pub fn set_worn(&self, session: SessionId, worn: bool) -> Vec<ScreenId> {
        let mut inner = self.inner.lock();
        let Some(r) = inner.receivers.get_mut(&session) else {
            return Vec::new();
        };
        if r.worn == worn {
            return Vec::new();
        }
        r.worn = worn;
        // Taken off it stops taking the streams, and put on it waits for keyframes: the
        // control loop, which forgets a headset that stops taking, hears again once it
        // skips a frame.
        for d in r.streams.values_mut() {
            d.waits_told = false;
        }
        if !worn {
            return Vec::new();
        }
        let now = Instant::now();
        let fresh = r
            .streams
            .iter_mut()
            .filter(|(_, d)| !d.too_big)
            .filter_map(|(id, d)| {
                d.need_keyframe = true;
                d.fresh_since = Some(now);
                std::mem::take(&mut d.held).then_some(*id)
            })
            .collect();
        // Where the pointer is now: nothing of it went while it was off the head.
        inner.tell_cursor(Some(session));
        fresh
    }

    /// How many headsets have a session.
    pub fn receivers(&self) -> usize {
        self.inner.lock().receivers.len()
    }

    /// What the headset of every session decodes.
    pub fn headsets(&self) -> Vec<state::HeadsetCaps> {
        let inner = self.inner.lock();
        inner
            .receivers
            .values()
            .map(|r| r.headset.clone())
            .collect()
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
                && inner
                    .receivers
                    .values()
                    .any(|r| r.worn && r.streams.get(&id).is_some_and(|d| d.announced))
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
            let since = inner
                .receivers
                .values()
                .filter(|r| r.worn && r.published.contains(id))
                .filter_map(|r| r.streams.get(id))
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

    /// The headset of `session` was told about these displays (`Displays` is queued):
    /// their streams may start for it. Returns the streams that may start only now
    /// and sent frames before: they need a fresh picture.
    pub fn publish(&self, session: SessionId, ids: &BTreeSet<ScreenId>) -> Vec<ScreenId> {
        let mut inner = self.inner.lock();
        let Some(r) = inner.receivers.get_mut(&session) else {
            return Vec::new();
        };
        let new: Vec<ScreenId> = ids.difference(&r.published).copied().collect();
        // A stream it no longer takes, or takes now: the control loop hears again once
        // it skips a frame of it (see `set_worn`).
        for id in r.published.symmetric_difference(ids) {
            if let Some(d) = r.streams.get_mut(id) {
                d.waits_told = false;
            }
        }
        r.published.clone_from(ids);
        let now = Instant::now();
        let fresh: Vec<ScreenId> = new
            .into_iter()
            .filter(|id| {
                r.streams.get_mut(id).is_some_and(|d| {
                    let held = std::mem::take(&mut d.held);
                    if held {
                        d.fresh_since = Some(now);
                    }
                    held
                })
            })
            .collect();
        // The pointer may be on a display it was just told about, or one it lost.
        inner.tell_cursor(Some(session));
        fresh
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
            for r in inner.receivers.values_mut() {
                if r.cursor.told() && r.cursor.news(At::NOWHERE) {
                    r.tx.cursor(At::NOWHERE.msg());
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
        let sessions = receivers
            .iter_mut()
            .map(|(session, r)| Delivered {
                session: *session,
                outbox: r.tx.take_stats(),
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
        for (session, r) in &inner.receivers {
            if !r.tx.control(msg.clone()) {
                over.push(*session);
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
        let (takers, outboxes) = inner
            .receivers
            .iter()
            .filter(|(_, r)| r.worn && r.published.contains(&id))
            .filter_map(|(session, r)| {
                let d = r.streams.get(&id).filter(|d| !d.too_big)?;
                let taker = Taker {
                    session: *session,
                    waits: d.need_keyframe,
                    queued: false,
                };
                Some((taker, Arc::clone(&r.tx)))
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
        for (session, r) in &mut inner.receivers {
            let Some(d) = r.streams.remove(&id) else {
                continue;
            };
            let end = HostMsg::StreamEnd {
                id: id.wire(),
                generation: d.generation,
            };
            if d.known && !r.tx.control(end) {
                over.push(*session);
            }
        }
        for session in over {
            inner.receivers.remove(&session);
        }
        // The pointer may have been on it.
        inner.tell_cursor(None);
    }

    /// Forwards a slice of PC sound to every headset on the head; dropped for one
    /// whose network is backed up (a tiny gap in sound beats growing latency). After
    /// 200 ms of silence nothing goes until there is sound again. Each slice says its
    /// number and its first sample's (`Audio.seq`, `Audio.at`), counted also through
    /// what is held back or dropped, so the headset tells silence from loss. A slice
    /// longer than a message holds goes in several; a half sample at its end is left
    /// out.
    pub fn send_audio(&self, mut pcm: Vec<u8>) {
        let frame = 2 * AUDIO_CHANNELS as usize;
        pcm.truncate(pcm.len() - pcm.len() % frame);
        if pcm.is_empty() {
            return;
        }
        if pcm.len() > MAX_SOUND_PIECE {
            for piece in pcm.chunks(MAX_SOUND_PIECE) {
                self.send_audio(piece.to_vec());
            }
            return;
        }
        let mut inner = self.inner.lock();
        let samples = (pcm.len() / frame) as u64;
        let at = inner.audio_at;
        inner.audio_at += samples;
        let primed = match inner.quiet.pass(&pcm) {
            Pass::Hold => return,
            Pass::Send => 0,
            Pass::AfterSilence(n) => n,
        };
        // The silence that primes a headset's player is the slices held back right
        // before: as far back as it got sound.
        for r in inner.receivers.values_mut().filter(|r| r.worn) {
            let since = at - r.audio_from;
            for i in (1..=u64::from(primed)).rev() {
                if let Some(back) = since.checked_sub(i * samples) {
                    r.send_audio(back, vec![0; pcm.len()]);
                }
            }
        }
        let mut worn = inner.receivers.values_mut().filter(|r| r.worn).peekable();
        let mut pcm = Some(pcm);
        while let Some(r) = worn.next() {
            let pcm = if worn.peek().is_some() {
                pcm.clone()
            } else {
                pcm.take()
            };
            if let Some(pcm) = pcm {
                let since = at - r.audio_from;
                r.send_audio(since, pcm);
            }
        }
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
            streams, receivers, ..
        } = &mut *inner;
        // Streams whose queued frames were too late to send: they need a keyframe.
        for r in receivers.values_mut() {
            for lost in r.tx.take_dropped() {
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
                let mut fit_one = false;
                for r in receivers.values_mut() {
                    let too_big = r.too_big(slot);
                    let d = r.streams.entry(id).or_default();
                    d.announced = false;
                    d.need_keyframe = true;
                    d.waits_told = false;
                    d.too_big = too_big;
                    fit_one |= !too_big;
                }
                // Whether its display stands failed for every headset is the control
                // loop's to say: it hears the size was said.
                self.tell(crate::events::Event::StreamSized(id));
                let too_big = !receivers.is_empty() && !fit_one;
                if !too_big && receivers.values().any(|r| r.too_big(slot)) {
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
                let key_now = Self::fan_out(slot, receivers, id, pts_us, keyframe, data);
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

    /// A frame of stream `id` to every headset that takes it now; whether to ask the
    /// encoder for a keyframe at once (a stream without its size yet). The headsets
    /// that begin to wait for a keyframe with it are left in `slot.waits`: each is
    /// told once, until a frame is queued for it again or it stops taking the stream.
    fn fan_out(
        slot: &mut StreamSlot,
        receivers: &mut BTreeMap<SessionId, Receiver>,
        id: ScreenId,
        pts_us: u64,
        keyframe: bool,
        data: Vec<u8>,
    ) -> bool {
        slot.last_frames = [Some(Instant::now()), slot.last_frames[0]];
        // Asked at once (a stream without its size yet); the headsets that wait for
        // one (`want_key`) the control loop asks for.
        let mut key_now = false;
        let mut want_key = std::mem::take(&mut slot.waits);
        want_key.clear();
        let mut outs = std::mem::take(&mut slot.outs);
        for (session, r) in receivers.iter_mut() {
            let d = r.streams.entry(id).or_default();
            // Larger than this headset decodes: nothing of it goes there.
            if d.too_big {
                d.waits_told = false;
                continue;
            }
            // Taken off, or its display not in the list it has yet: nothing of it
            // goes, and it gets a fresh picture once it is worn and listed.
            if !r.worn || !r.published.contains(&id) {
                d.need_keyframe = true;
                d.held = true;
                d.skipped += u32::from(r.worn);
                d.waits_told = false;
                continue;
            }
            let start = if d.announced {
                None
            } else {
                let Some((w, h)) = slot.size else {
                    key_now = true;
                    continue;
                };
                d.generation = next_gen();
                d.seq = 0;
                d.sent.clear();
                Some(HostMsg::StreamStart {
                    id: id.wire(),
                    generation: d.generation,
                    w,
                    h,
                    codec: slot.codec,
                })
            };
            // Waiting for a keyframe: this frame cannot start its pictures.
            let frame = keyframe || !d.need_keyframe;
            if !frame {
                d.skipped += 1;
                want_key.push(*session);
            }
            if start.is_some() || frame {
                outs.push(Out {
                    session: *session,
                    start,
                    frame,
                });
            }
        }
        let mut data = Some(data);
        let mut frames = outs.iter().filter(|o| o.frame).count();
        let mut over = Vec::new();
        for out in outs.drain(..) {
            let Some(r) = receivers.get_mut(&out.session) else {
                continue;
            };
            let d = r.streams.entry(id).or_default();
            if let Some(start) = out.start {
                if !r.tx.control(start) {
                    over.push(out.session);
                    frames -= usize::from(out.frame);
                    continue;
                }
                let (w, h) = slot.size.unwrap_or_default();
                info!(
                    "{}: stream {w}x{h} starts in the headset ({:?}), {} ms after its encoder",
                    slot.name,
                    d.generation,
                    slot.since.elapsed().as_millis()
                );
                d.announced = true;
                d.known = true;
            }
            if !out.frame {
                continue;
            }
            // The last one takes the frame as it is, the others a copy.
            frames -= 1;
            let bytes = if frames == 0 {
                data.take()
            } else {
                data.clone()
            };
            let seq = d.seq;
            let msg = HostMsg::Frame {
                id: id.wire(),
                generation: d.generation,
                seq,
                pts_us,
                keyframe,
                data: bytes.unwrap_or_default(),
            };
            if r.tx.video(id.wire(), keyframe, msg) {
                d.need_keyframe = false;
                d.waits_told = false;
                if keyframe {
                    d.fresh_since = None;
                }
                d.seq += 1;
                d.sent.sent(seq, Instant::now());
            } else {
                // Too much waiting already: drop until the next keyframe so the
                // decoder never sees a broken reference chain.
                d.need_keyframe = true;
                want_key.push(out.session);
            }
        }
        // Empty again, its room kept for the next frame.
        slot.outs = outs;
        for session in over {
            receivers.remove(&session);
        }
        // Told once, as it begins to wait (a headset gone meanwhile is not told).
        want_key.retain(|session| {
            receivers
                .get_mut(session)
                .and_then(|r| r.streams.get_mut(&id))
                .is_some_and(|d| !std::mem::replace(&mut d.waits_told, true))
        });
        slot.waits = want_key;
        key_now
    }
}

#[cfg(test)]
mod tests;
