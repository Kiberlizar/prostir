//! When an encoder is asked for a keyframe for the headsets.

use std::time::{Duration, Instant};

/// A keyframe is asked of an encoder at most this often, whichever headset waits.
pub(crate) const KEYFRAME_EVERY: Duration = Duration::from_millis(300);
/// A headset that keeps losing frames while others get the same stream asks for a
/// keyframe less and less often, down to once in this (each one costs the others).
const KEYFRAME_SLOWEST: Duration = Duration::from_secs(2);
/// Without asking for this long, such a headset counts as keeping up again.
const KEYFRAME_RECOVERED: Duration = Duration::from_secs(4);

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

/// Keyframes headsets ask for, of one stream, at most this often.
pub(crate) const HEADSET_KEYFRAMES: Duration = Duration::from_millis(300);

#[cfg(test)]
mod tests;
