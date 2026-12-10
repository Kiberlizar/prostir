//! What one session's headset has of each stream the router sends it.

use std::time::Instant;

use prostir_proto::state::Gen;
use prostir_proto::stats::Histogram;

use super::sent::SentFrames;

/// What one headset has of one stream.
pub struct Delivery {
    /// The current size and codec were announced to this headset.
    pub announced: bool,
    /// The headset has this stream (announced on this connection, perhaps by an
    /// encoder since replaced), so it is told when the stream ends.
    pub known: bool,
    /// The generation announced last, and the number of its next frame.
    pub generation: Gen,
    pub seq: u32,
    pub need_keyframe: bool,
    /// The frames queued for sending and not reported shown yet, with when.
    pub sent: SentFrames,
    /// Encoded on the PC → handed to the headset's compositor, as the headset reports
    /// back with `FrameShown` (for some frames only).
    pub shown: Histogram,
    /// Frames not queued because the stream waited for a keyframe.
    pub skipped: u32,
    /// The control loop was told that it waits for a keyframe (see
    /// `Router::fan_out`): not again until a frame is queued for it, it stops or
    /// starts taking the stream, or it needs a keyframe for another reason (frames
    /// dropped, a new size).
    pub waits_told: bool,
    /// Frames came that this headset did not get (its display not in its list yet, or
    /// the headset taken off), so it needs a fresh picture.
    pub held: bool,
    /// The picture is larger than this headset decodes in its codec: nothing of it
    /// goes to it.
    pub too_big: bool,
    /// Since when this headset waits for a fresh picture (it just came, or was put on
    /// again): until a keyframe is queued for it.
    pub fresh_since: Option<Instant>,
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
