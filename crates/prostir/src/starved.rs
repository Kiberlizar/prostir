//! When a stream starts over because a headset waits for a fresh picture of it in
//! vain: the control loop's to decide (`Displays` keeps a [`Starved`]), with the time
//! passed in.
//!
//! A headset waits for a fresh picture of a stream when it came, was put on again, or
//! was told about the stream's display. A keyframe is asked for then, but a still
//! screen sends nothing until its keepalive, and some sources never send a picture
//! again unless they start over. So a stream a headset has waited [`STARVED`] for,
//! with no frame at all since it began to wait, starts over. The router says only the
//! facts (`Router::fresh_waits`): for each stream, since when a headset on the head
//! waits so, the earliest.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use crate::screen::ScreenId;

/// How long a headset waits for a fresh picture of a stream that sends nothing before
/// the stream starts over.
pub const STARVED: Duration = Duration::from_secs(3);

/// The streams started over for a headset waiting in vain, and when: each waits anew
/// from then.
#[derive(Debug, Default)]
pub struct Starved {
    started_over: BTreeMap<ScreenId, Instant>,
}

impl Starved {
    /// When the next of the streams in `waits` (each with since when a headset waits
    /// for a fresh picture of it) will have been waited for `after`: the control loop
    /// wakes then. None while nothing waits.
    pub fn due(&self, waits: &[(ScreenId, Instant)], after: Duration) -> Option<Instant> {
        waits.iter().map(|w| self.since(w) + after).min()
    }

    /// The streams in `waits` waited for `after` or longer at `now`: each starts over,
    /// and waits anew from `now`. A stream no longer in `waits` (its picture came, its
    /// encoder started over, nobody waits) is forgotten.
    pub fn take(
        &mut self,
        waits: &[(ScreenId, Instant)],
        now: Instant,
        after: Duration,
    ) -> Vec<ScreenId> {
        self.started_over
            .retain(|id, _| waits.iter().any(|(waits, _)| waits == id));
        let starved: Vec<ScreenId> = waits
            .iter()
            .filter(|w| now.saturating_duration_since(self.since(w)) >= after)
            .map(|(id, _)| *id)
            .collect();
        for id in &starved {
            self.started_over.insert(*id, now);
        }
        starved
    }

    /// Since when stream `id` is waited for: since a headset began to wait, or since
    /// it last started over for one, whichever came later.
    fn since(&self, &(id, since): &(ScreenId, Instant)) -> Instant {
        self.started_over
            .get(&id)
            .map_or(since, |over| since.max(*over))
    }
}

#[cfg(test)]
mod tests {
    use prostir_proto::state;

    use super::*;

    fn id(n: u32) -> ScreenId {
        ScreenId::from_wire(state::DisplayId(n))
    }

    /// A stream waited for in vain is due `after` the wait began, starts over then,
    /// once, and waits anew from then; one that no longer waits is forgotten, so a new
    /// wait counts from its own start.
    #[test]
    fn a_stream_waited_for_in_vain_starts_over_once_a_wait() {
        let mut starved = Starved::default();
        let t0 = Instant::now();
        let after = Duration::from_secs(3);
        assert_eq!(starved.due(&[], after), None, "nothing waits");
        let waits = [(id(1), t0), (id(2), t0 + Duration::from_secs(1))];
        assert_eq!(starved.due(&waits, after), Some(t0 + after));
        assert!(
            starved
                .take(&waits, t0 + Duration::from_secs(2), after)
                .is_empty()
        );
        let at = t0 + after;
        assert_eq!(starved.take(&waits, at, after), [id(1)]);
        assert_eq!(
            starved.due(&waits, after),
            Some(t0 + Duration::from_secs(4)),
            "the other is next"
        );
        let later = at + Duration::from_secs(1);
        assert_eq!(starved.take(&waits, later, after), [id(2)]);
        assert_eq!(
            starved.due(&waits, after),
            Some(at + after),
            "the first waits anew from when it started over"
        );
        assert!(
            starved
                .take(&waits, at + Duration::from_secs(2), after)
                .is_empty()
        );
        // Its picture came: forgotten, and a new wait counts from its own start.
        assert!(
            starved
                .take(&waits[1..], at + Duration::from_secs(2), after)
                .is_empty()
        );
        let anew = at + Duration::from_secs(2);
        assert_eq!(starved.due(&[(id(1), anew)], after), Some(anew + after));
        // A wait that began before the stream started over counts from then.
        assert_eq!(
            starved.due(&[(id(2), t0)], after),
            Some(later + after),
            "started over at `later`"
        );
    }
}
