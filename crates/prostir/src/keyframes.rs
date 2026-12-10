//! When an encoder is asked for a keyframe for the headsets: the control loop's to
//! decide (`Displays` keeps a [`Keyframes`]), with the time passed in.
//!
//! A headset needs a keyframe two ways. It asks for one itself (`RequestKeyframe`: its
//! decoder lost its way), or the router finds it waiting for one (its queue dropped
//! frames, it was put on again, the stream got a new size). The router says the second
//! once, when the headset begins to wait (`Event::KeyframeWait`), and tells the facts
//! when asked (`Router::keyframe_facts`): whether it still waits, when the stream's last
//! keyframe and frame came. A keyframe goes to every headset that gets the stream, and
//! a big one costs all of them, so asks are rationed: a headset's requests of one
//! stream at most every [`HEADSET_KEYFRAMES`], the router's at most every
//! [`KEYFRAME_EVERY`], and a headset that keeps losing frames next to others less and
//! less often ([`KeyAsks`]). No request is lost on the way: one that has to wait is
//! asked for once its time is up, the control loop waking for it ([`Keyframes::due`]).
//!
//! A first frame of a stream whose size is not known yet still asks at once, in the
//! router, as the encoder hands it over: no headset can start the stream without it.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use log::debug;

use crate::events::SessionId;
use crate::screen::ScreenId;

/// A keyframe is asked of an encoder at most this often, whichever headset waits.
pub const KEYFRAME_EVERY: Duration = Duration::from_millis(300);
/// A headset that keeps losing frames while others get the same stream asks for a
/// keyframe less and less often, down to once in this (each one costs the others).
const KEYFRAME_SLOWEST: Duration = Duration::from_secs(2);
/// Without asking for this long, such a headset counts as keeping up again.
const KEYFRAME_RECOVERED: Duration = Duration::from_secs(4);

/// Keyframes headsets ask for, of one stream, at most this often.
pub const HEADSET_KEYFRAMES: Duration = Duration::from_millis(300);

/// While a headset still waits for a keyframe the loop could not ask for, or asked
/// for already, the loop looks again this often: whether its time is up, or a frame
/// came that it skipped too (the router asked again with every such frame before).
/// Every stream with a headset waiting is looked at in the same pass, so however many
/// there are, the loop wakes for them at most once in this.
const LOOK_AGAIN: Duration = Duration::from_millis(100);

/// When one headset asks for keyframes of a stream others get too: every 300 ms at
/// first, then twice as long each time it asks again, up to 2 s, and every 300 ms
/// again once it went 4 s without asking.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct KeyAsks {
    every: Duration,
    last: Option<Instant>,
}

impl Default for KeyAsks {
    fn default() -> Self {
        Self {
            every: KEYFRAME_EVERY,
            last: None,
        }
    }
}

impl KeyAsks {
    /// Whether this headset asks for a keyframe at `now`: `shared` when other headsets
    /// get the stream too (alone, it asks whenever the stream may), `waiting` when its
    /// keyframe asked before still waits to go out to it.
    pub(crate) fn due(&mut self, now: Instant, shared: bool, waiting: bool) -> bool {
        if !shared {
            *self = Self::default();
            return true;
        }
        if waiting {
            return false;
        }
        match self.last {
            Some(t) if now.duration_since(t) >= KEYFRAME_RECOVERED => {
                self.every = KEYFRAME_EVERY;
            }
            Some(t) if now.duration_since(t) < self.every => return false,
            Some(_) => self.every = (self.every * 2).min(KEYFRAME_SLOWEST),
            None => {}
        }
        self.last = Some(now);
        true
    }
}

/// What the router says of one stream when the control loop decides about its
/// keyframes (see `Router::keyframe_facts`).
#[derive(Debug, Clone)]
pub struct Facts {
    /// The screen's name, for the log.
    pub name: String,
    /// When its encoder started: another time means the stream started over.
    pub started: Instant,
    /// When its last keyframe came from the encoder, and its last frame.
    pub keyframe_at: Option<Instant>,
    pub last_frame: Option<Instant>,
    /// Its picture moves, so a keyframe asked of its encoder comes with the next
    /// frame; a still screen has to be asked for its picture too.
    pub flowing: bool,
    /// The headsets it goes to now (on the head, the display in their list, not too
    /// big for them).
    pub takers: Vec<Taker>,
}

/// A headset a stream goes to, as the router has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Taker {
    pub session: SessionId,
    /// It waits for a keyframe of the stream.
    pub waits: bool,
    /// A keyframe of the stream waits in its queue (read only where other headsets
    /// get the stream too, the only time it counts).
    pub queued: bool,
}

/// When the encoders are asked for keyframes for the headsets, stream by stream.
#[derive(Debug, Default)]
pub struct Keyframes {
    streams: BTreeMap<ScreenId, Stream>,
    /// When the loop next looks at every stream with a headset waiting (see
    /// [`LOOK_AGAIN`]).
    look: Option<Instant>,
}

/// What one stream's keyframes wait for.
#[derive(Debug, Default)]
struct Stream {
    /// When its encoder started, as the facts last said: the rest is of that encoder.
    started: Option<Instant>,
    /// When a keyframe was last asked for headsets that wait for one: asking again on
    /// every frame while they wait would make the encoder emit one huge keyframe after
    /// another.
    keyframe_asked: Option<Instant>,
    /// When a headset last asked for a keyframe of it, and when one asked again within
    /// [`HEADSET_KEYFRAMES`] of that, last: one keyframe is asked for once the time is
    /// up (every request within it counts as this one), unless a keyframe came since.
    headset_asked: Option<Instant>,
    headset_pending: Option<Instant>,
    /// The headsets the router found waiting for a keyframe of it, each since when.
    waiting: BTreeMap<SessionId, Instant>,
    /// A headset began to wait since the loop last tried to ask for one: a keyframe
    /// is to be asked for as soon as the stream may.
    fresh: bool,
    /// The last try asked for nothing (not yet that headset's turn, or its keyframe
    /// still in its queue): tried again at the next look.
    retry: bool,
    /// When the loop last looked at the waiting headsets to ask for them.
    tried: Option<Instant>,
    /// How often each headset asks for keyframes of it.
    key_asks: BTreeMap<SessionId, KeyAsks>,
}

impl Keyframes {
    /// A headset asked for a keyframe of stream `id` at `now`: whether to ask its
    /// encoder now. At most every [`HEADSET_KEYFRAMES`] for each stream, whoever asks,
    /// or keyframes would follow one another. A request within that time is never
    /// lost (no keyframe comes on its own any more): it waits, together with any
    /// others, and one keyframe is asked for once the time is up (see
    /// [`Keyframes::decide`]).
    pub fn headset_asked(&mut self, id: ScreenId, now: Instant, facts: &Facts) -> bool {
        let s = self.stream(id, facts);
        if s.headset_asked
            .is_some_and(|t| now.duration_since(t) < HEADSET_KEYFRAMES)
        {
            debug!(
                "{}: a keyframe asked for: within {} ms of the one before, it waits",
                facts.name,
                HEADSET_KEYFRAMES.as_millis()
            );
            s.headset_pending = Some(now);
            return false;
        }
        match s.headset_asked {
            Some(t) => debug!(
                "{}: a keyframe asked for: at once, {} ms after the one before",
                facts.name,
                now.duration_since(t).as_millis()
            ),
            None => debug!("{}: a keyframe asked for: at once, the first", facts.name),
        }
        s.headset_asked = Some(now);
        s.headset_pending = None;
        true
    }

    /// The router found the headset of `session` waiting for a keyframe of stream `id`
    /// since `since`: one is asked for once the stream may (see [`Keyframes::decide`]).
    pub fn waits(&mut self, session: SessionId, id: ScreenId, since: Instant) {
        let s = self.streams.entry(id).or_default();
        s.waiting.insert(session, since);
        s.fresh = true;
        self.look.get_or_insert(since + LOOK_AGAIN);
    }

    /// Whether to ask the encoder of stream `id` for a keyframe at `now`, as the router
    /// says it is (`facts`; none: the stream is gone): for a headset's request that
    /// waited for its time, or for the headsets that wait for one. While other
    /// headsets get the stream too, each of those asks at most as often as its
    /// [`KeyAsks`] lets it, and not while its last keyframe still waits to go to it:
    /// one headset that keeps losing frames does not make keyframes for all.
    pub fn decide(&mut self, id: ScreenId, now: Instant, facts: Option<&Facts>) -> bool {
        let Some(facts) = facts else {
            self.streams.remove(&id);
            return false;
        };
        let s = self.stream(id, facts);
        let headset = s.headset_due(now, facts);
        let waiting = s.waiting_due(now, facts);
        headset || waiting
    }

    /// When a stream is next to be decided (see [`Keyframes::due_streams`]): the
    /// control loop wakes then.
    pub fn due(&self, now: Instant) -> Option<Instant> {
        let own = self.streams.values().filter_map(|s| s.due(now)).min();
        let look = self.look.filter(|_| self.anyone_waits());
        own.into_iter().chain(look).min()
    }

    /// The streams to decide at `now` (see [`Keyframes::decide`]): each whose own time
    /// came, and at a look, every one with a headset waiting.
    pub fn due_streams(&mut self, now: Instant) -> Vec<ScreenId> {
        let look = self.anyone_waits() && self.look.is_none_or(|at| at <= now);
        if look {
            self.look = Some(now + LOOK_AGAIN);
        } else if !self.anyone_waits() {
            self.look = None;
        }
        self.streams
            .iter()
            .filter(|(_, s)| {
                s.due(now).is_some_and(|at| at <= now) || (look && !s.waiting.is_empty())
            })
            .map(|(id, _)| *id)
            .collect()
    }

    /// Whether a headset waits for a keyframe of any stream.
    fn anyone_waits(&self) -> bool {
        self.streams.values().any(|s| !s.waiting.is_empty())
    }

    /// The session of `session` ended: nothing of it waits, and it counts no more.
    pub fn forget(&mut self, session: SessionId) {
        for s in self.streams.values_mut() {
            s.waiting.remove(&session);
            s.key_asks.remove(&session);
        }
    }

    /// Stream `id` as it is now, by `facts`: started over, it keeps only the headsets
    /// that began to wait for the new encoder's frames. One that waited for the old
    /// encoder gets the new one's first frame, a keyframe, or says again that it waits.
    fn stream(&mut self, id: ScreenId, facts: &Facts) -> &mut Stream {
        let s = self.streams.entry(id).or_default();
        if s.started.is_some_and(|t| t != facts.started) {
            let waiting: BTreeMap<SessionId, Instant> = std::mem::take(&mut s.waiting)
                .into_iter()
                .filter(|(_, since)| *since >= facts.started)
                .collect();
            *s = Stream {
                fresh: !waiting.is_empty(),
                waiting,
                ..Stream::default()
            };
        }
        s.started = Some(facts.started);
        s
    }
}

impl Stream {
    /// Whether a headset's request that waited for its time is to be asked for now;
    /// then it counts as asked. A keyframe that came since answers it.
    fn headset_due(&mut self, now: Instant, facts: &Facts) -> bool {
        let Some(since) = self.headset_pending else {
            return false;
        };
        if facts.keyframe_at.is_some_and(|k| k >= since) {
            self.headset_pending = None;
            return false;
        }
        if self
            .headset_asked
            .is_some_and(|t| now.duration_since(t) < HEADSET_KEYFRAMES)
        {
            return false;
        }
        self.headset_pending = None;
        self.headset_asked = Some(now);
        debug!(
            "{}: a keyframe asked for within {} ms of the one before, asked for now",
            facts.name,
            HEADSET_KEYFRAMES.as_millis()
        );
        true
    }

    /// Whether a keyframe is to be asked for the headsets that wait for one now.
    fn waiting_due(&mut self, now: Instant, facts: &Facts) -> bool {
        // Nobody waits any more who does not get the stream, or got a keyframe since.
        self.waiting.retain(|session, _| {
            facts
                .takers
                .iter()
                .any(|t| t.session == *session && t.waits)
        });
        // A keyframe came since the last one asked for, and every headset that waits
        // began to wait after it (none was refused it): the next one may be asked for
        // at once.
        if let (Some(k), Some(asked)) = (facts.keyframe_at, self.keyframe_asked)
            && k >= asked
            && self.waiting.values().all(|since| *since > k)
        {
            self.keyframe_asked = None;
        }
        if self.waiting.is_empty() {
            self.fresh = false;
            self.retry = false;
            self.tried = None;
            return false;
        }
        if self
            .keyframe_asked
            .is_some_and(|t| now.duration_since(t) < KEYFRAME_EVERY)
        {
            return false;
        }
        // A frame came since the loop last looked: they skipped it too, as when the
        // router asked with every frame such a headset skipped.
        let frame_since = facts
            .last_frame
            .is_some_and(|f| self.tried.is_none_or(|t| f > t));
        self.tried = Some(now);
        if !self.fresh && !self.retry && !frame_since {
            return false;
        }
        self.fresh = false;
        let shared = facts.takers.len() > 1;
        let mut ask = false;
        for session in self.waiting.keys() {
            let queued = facts
                .takers
                .iter()
                .any(|t| t.session == *session && t.queued);
            ask |= self
                .key_asks
                .entry(*session)
                .or_default()
                .due(now, shared, queued);
        }
        // Not asked now, it waits: on a still screen no frame comes to ask again.
        self.retry = !ask;
        if ask {
            self.keyframe_asked = Some(now);
            let waited = self
                .waiting
                .values()
                .map(|since| now.saturating_duration_since(*since))
                .max()
                .unwrap_or_default();
            debug!(
                "{}: a keyframe asked for headsets that wait for one, {} us after the first \
                 began to wait",
                facts.name,
                waited.as_micros()
            );
        }
        ask
    }

    /// When it is next to be decided by itself, at `now`: a headset's request once its
    /// time is up, and a headset that began to wait once the stream may ask again.
    /// The rest waits for the next look of every stream (see [`LOOK_AGAIN`]).
    fn due(&self, now: Instant) -> Option<Instant> {
        let headset = self
            .headset_pending
            .map(|_| self.headset_asked.map_or(now, |t| t + HEADSET_KEYFRAMES));
        let fresh = (self.fresh && !self.waiting.is_empty())
            .then(|| self.keyframe_asked.map_or(now, |t| t + KEYFRAME_EVERY));
        headset.into_iter().chain(fresh).min()
    }
}

#[cfg(test)]
mod tests;
