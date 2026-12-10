//! The frames of one stream sent to one headset that it has not reported shown yet,
//! each with when it was queued: what "encoded → shown" is timed from when the
//! headset says it showed one (`FrameShown`, for some frames only, and the frames
//! before it are done too).
//!
//! Its room is taken when the headset gets the stream, and again when its encoder
//! starts over, and never grows: a frame sent takes no memory (AGENTS.md, code rule 5). Frame `seq` has the place
//! `seq % KEPT`, so a frame sent takes the place of the one [`KEPT`] frames older.

use std::time::Instant;

/// Frames kept: the newest this many. The headset reports a frame shown at most every
/// 100 ms for each stream, and a frame that is not a keyframe waits at most 120 ms in
/// the outbox (`MAX_AGE`) before it goes or is dropped, so the frame a report names was sent a fraction of a
/// second before; 256 frames are over 2 seconds even at 120 frames a second. When it
/// is full, the newest frame takes the place of the one 256 frames older, which no
/// report names any more; every newer frame stays.
pub const KEPT: usize = 256;

/// A frame not reported yet: its number and when it was queued.
type Sent = Option<(u32, Instant)>;

pub struct SentFrames {
    /// Frame `seq` at `seq % KEPT`, with its number, so an older frame left there is
    /// told apart.
    places: Box<[Sent; KEPT]>,
}

impl Default for SentFrames {
    fn default() -> Self {
        Self {
            places: Box::new([None; KEPT]),
        }
    }
}

impl SentFrames {
    /// Frame `seq` was queued `at`.
    pub fn sent(&mut self, seq: u32, at: Instant) {
        if let Some(place) = self.places.get_mut(seq as usize % KEPT) {
            *place = Some((seq, at));
        }
    }

    /// The headset showed frame `seq`: when it was queued, if it is kept. It and every
    /// older frame are done.
    pub fn shown(&mut self, seq: u32) -> Option<Instant> {
        let mut found = None;
        for place in &mut *self.places {
            if let Some((s, at)) = *place
                && s <= seq
            {
                *place = None;
                if s == seq {
                    found = Some(at);
                }
            }
        }
        found
    }

    /// None kept: a new generation numbers its frames from 0 again.
    pub fn clear(&mut self) {
        self.places.fill(None);
    }

    /// How many frames are kept.
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.places.iter().flatten().count()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    /// Frames `0..n` sent, frame `seq` at `start + seq` ms.
    fn sent(n: u32, start: Instant) -> SentFrames {
        let mut s = SentFrames::default();
        for seq in 0..n {
            s.sent(seq, start + Duration::from_millis(u64::from(seq)));
        }
        s
    }

    #[test]
    fn a_report_finds_its_frame_and_ends_the_older_ones() {
        let start = Instant::now();
        let mut s = sent(10, start);
        assert_eq!(s.shown(4), Some(start + Duration::from_millis(4)));
        assert_eq!(s.len(), 5, "frames 5 to 9 are still out");
        assert_eq!(s.shown(2), None, "done with the report of frame 4");
        assert_eq!(s.len(), 5);
        // A report of a frame never sent still ends the older ones.
        assert_eq!(s.shown(20), None);
        assert_eq!(s.len(), 0);
        let mut s = sent(10, start);
        s.clear();
        assert_eq!(s.len(), 0);
    }

    /// A headset that reports nothing for long: the room is full, and every one of
    /// the newest `KEPT` frames is still there to be timed, not only some.
    #[test]
    fn when_full_the_newest_frames_stay() {
        let start = Instant::now();
        let n = 4 * KEPT as u32 + 17;
        let mut s = sent(n, start);
        assert_eq!(s.len(), KEPT);
        let oldest = n - KEPT as u32;
        assert_eq!(
            s.shown(oldest - 1),
            None,
            "the frame before the newest KEPT made room"
        );
        assert_eq!(s.len(), KEPT, "a report of a frame gone ends no newer one");
        for seq in oldest..n {
            assert_eq!(
                s.shown(seq),
                Some(start + Duration::from_millis(u64::from(seq))),
                "frame {seq}"
            );
        }
        assert_eq!(s.len(), 0);
    }
}
