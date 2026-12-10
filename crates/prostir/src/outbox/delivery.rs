//! What one session's headset has of what the router sends it: of each stream, whether
//! it was announced and in which generation, the numbers of its frames, whether it
//! waits for a keyframe and how long its frames took to show; of the sound, the number
//! of its next slice and where its clock starts.
//!
//! It is the session's own, so it lives in the session's outbox, under the same lock as
//! its queues: a frame is numbered and queued in one step, a frame the outbox drops as
//! too late marks its stream as waiting for a keyframe right there, and the session's
//! reader reads it (`FrameShown`, a keyframe asked for an old generation) without
//! anything of the router. Two encoders meet only here, on a headset on the head that
//! decodes both streams, and only for as long as one frame takes to queue (a headset
//! off or too small for a stream has nothing of its frames to change).

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Instant;

use log::{debug, info};
use prostir_proto::state::{DisplayId, Gen};
use prostir_proto::stats::Histogram;
use prostir_proto::{Codec, HostMsg};

use super::sent::SentFrames;
use super::{Outbox, unlock};

/// What one headset has of one stream.
pub struct Delivery {
    /// The encoder of the stream this is of (its number from the router): another
    /// encoder starts it anew for the headset.
    pub epoch: u64,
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
    /// [`Outbox::deliver_frame`]): not again until a frame is queued for it, it stops
    /// or starts taking the stream, or it needs a keyframe for another reason (frames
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
            epoch: 0,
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

impl Delivery {
    /// A stream that starts anew for this headset with the encoder numbered `epoch`:
    /// what the one before left (whether the headset knows the stream, and its last
    /// generation, so it is told when the stream ends) stays.
    pub fn anew(&self, epoch: u64) -> Self {
        Self {
            epoch,
            known: self.known,
            generation: self.generation,
            ..Self::default()
        }
    }
}

/// What a session's headset has of the streams and the sound (see the module's
/// comment).
#[derive(Default)]
pub struct Deliveries {
    /// What it has of each stream, by the stream's display.
    pub streams: BTreeMap<DisplayId, Delivery>,
    /// The number of the next slice of sound made for it (`Audio.seq`).
    pub audio_seq: u32,
    /// The PC's sound clock (samples so far) when it came: its slices' `at` counts
    /// from there.
    pub audio_from: u64,
    /// Its session is over: the outbox refused a message the router sent. Nothing more
    /// goes to it, and the control loop's later tables, which route the session to the
    /// same outbox until it ends, bring nothing back; a new outbox is a headset anew.
    pub cut: bool,
}

impl Deliveries {
    /// What it has of stream `id` of the encoder numbered `epoch`: anew where it had
    /// only an older encoder's (see [`Delivery::anew`]), none where it has a newer one's
    /// (a frame of an encoder replaced since is for nobody).
    pub fn of(&mut self, id: DisplayId, epoch: u64) -> Option<&mut Delivery> {
        let d = self.streams.entry(id).or_insert_with(|| Delivery {
            epoch,
            ..Delivery::default()
        });
        if d.epoch < epoch {
            *d = d.anew(epoch);
        }
        (d.epoch == epoch).then_some(d)
    }
}

/// The generation of the next stream start: one counter for every stream of this run
/// of the app, so a frame or a request of an older start is never taken for a new one,
/// across sessions too.
static NEXT_GEN: AtomicU32 = AtomicU32::new(1);

fn next_gen() -> Gen {
    Gen(NEXT_GEN.fetch_add(1, Ordering::Relaxed))
}

/// A frame of a stream, as it goes to each headset.
pub struct FrameOut<'a> {
    pub id: DisplayId,
    /// The number of the encoder that made it.
    pub epoch: u64,
    /// The stream's size, once its encoder said it, and its codec: its start says them.
    pub size: Option<(u32, u32)>,
    pub codec: Codec,
    pub pts_us: u64,
    pub keyframe: bool,
    /// For the log: the stream's name, and when its encoder started.
    pub name: &'a str,
    pub since: Instant,
}

/// Where a frame goes for one headset, as its route says.
#[derive(Debug, Clone, Copy)]
pub struct Taking {
    /// The headset is on the head.
    pub worn: bool,
    /// On the head, and told of the stream's display: it takes the frame.
    pub listed: bool,
}

/// What became of a frame for one headset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivered {
    /// Queued, after the stream's start where the headset did not have it yet.
    Queued,
    /// Not queued: the headset waits for a keyframe. `began`: it began to wait with
    /// this frame, which the control loop is to hear (once, until a frame is queued for
    /// it again or it stops taking the stream).
    Waits { began: bool },
    /// The stream has no size yet to start with: its encoder is asked for a keyframe
    /// at once.
    NoSize,
    /// Nothing: the headset does not take it (taken off, the display not listed, too
    /// large for it), its session is over, or the frame is of an encoder replaced.
    Nothing,
}

/// A slice of sound whose first sample is `at` in the session of `d`, numbered.
fn numbered(d: &mut Deliveries, at: u64, pcm: Vec<u8>) -> HostMsg {
    let seq = d.audio_seq;
    d.audio_seq = seq.wrapping_add(1);
    HostMsg::Audio { seq, at, pcm }
}

impl Outbox {
    /// What this session's headset has of what the router sends, to read or change
    /// under the outbox's lock: `f` takes no other lock.
    pub fn deliveries<R>(&self, f: impl FnOnce(&mut Deliveries) -> R) -> R {
        f(&mut self.lock().deliveries)
    }

    /// Frame `f` to this session's headset, as `taking` says it takes it: numbered and
    /// queued in one step, after its start if the headset does not have the stream yet
    /// (in a new generation). Its bytes are `data`'s: taken if this is the `last`
    /// headset to get the frame, else a copy.
    pub fn deliver_frame(
        &self,
        f: &FrameOut<'_>,
        taking: Taking,
        data: &mut Option<Vec<u8>>,
        last: bool,
    ) -> Delivered {
        let mut s = self.lock();
        let (start, takes) = {
            if s.deliveries.cut {
                return Delivered::Nothing;
            }
            let Some(d) = s.deliveries.of(f.id, f.epoch) else {
                return Delivered::Nothing;
            };
            // Larger than this headset decodes: nothing of it goes there.
            if d.too_big {
                d.waits_told = false;
                return Delivered::Nothing;
            }
            // Taken off, or its display not in the list it has yet: nothing of it
            // goes, and it gets a fresh picture once it is worn and listed.
            if !taking.listed {
                d.need_keyframe = true;
                d.held = true;
                d.skipped += u32::from(taking.worn);
                d.waits_told = false;
                return Delivered::Nothing;
            }
            let start = if d.announced {
                None
            } else {
                let Some((w, h)) = f.size else {
                    return Delivered::NoSize;
                };
                d.generation = next_gen();
                d.seq = 0;
                d.sent.clear();
                Some(HostMsg::StreamStart {
                    id: f.id,
                    generation: d.generation,
                    w,
                    h,
                    codec: f.codec,
                })
            };
            // Waiting for a keyframe: this frame cannot start its pictures.
            let takes = f.keyframe || !d.need_keyframe;
            if !takes {
                d.skipped += 1;
            }
            (start, takes)
        };
        if let Some(start) = start {
            if !self.control_locked(&mut s, start) {
                s.deliveries.cut = true;
                unlock(s);
                return Delivered::Nothing;
            }
            if let Some(d) = s.deliveries.streams.get_mut(&f.id) {
                let (w, h) = f.size.unwrap_or_default();
                info!(
                    "{}: stream {w}x{h} starts in the headset ({:?}), {} ms after its encoder",
                    f.name,
                    d.generation,
                    f.since.elapsed().as_millis()
                );
                d.announced = true;
                d.known = true;
            }
        }
        let Some(d) = s.deliveries.streams.get_mut(&f.id) else {
            unlock(s);
            return Delivered::Nothing;
        };
        if !takes {
            let began = !std::mem::replace(&mut d.waits_told, true);
            unlock(s);
            return Delivered::Waits { began };
        }
        let (generation, seq) = (d.generation, d.seq);
        let bytes = if last { data.take() } else { data.clone() };
        // Given whole to another already: never so, as the caller asks the last taker
        // first (see `StreamSlot::fan_out`). Dropped as a late one would be, were it.
        let Some(bytes) = bytes else {
            d.need_keyframe = true;
            let began = !std::mem::replace(&mut d.waits_told, true);
            unlock(s);
            return Delivered::Waits { began };
        };
        let msg = HostMsg::Frame {
            id: f.id,
            generation,
            seq,
            pts_us: f.pts_us,
            keyframe: f.keyframe,
            data: bytes,
        };
        let queued = self.video_locked(&mut s, f.id, f.keyframe, msg);
        let Some(d) = s.deliveries.streams.get_mut(&f.id) else {
            unlock(s);
            return Delivered::Nothing;
        };
        let delivered = if queued {
            d.need_keyframe = false;
            d.waits_told = false;
            if f.keyframe {
                d.fresh_since = None;
            }
            d.seq += 1;
            d.sent.sent(seq, Instant::now());
            Delivered::Queued
        } else {
            // Too much waiting already: dropped until the next keyframe so the
            // decoder never sees a broken reference chain.
            d.need_keyframe = true;
            Delivered::Waits {
                began: !std::mem::replace(&mut d.waits_told, true),
            }
        };
        unlock(s);
        delivered
    }

    /// Whether frame `f` would be queued here now (see [`Outbox::deliver_frame`], to a
    /// headset that is worn and listed it): nothing changes. One whose stream starts
    /// anew with it (another encoder) is said to take it.
    pub fn would_take(&self, f: &FrameOut<'_>) -> bool {
        let s = self.lock();
        let ds = &s.deliveries;
        let takes = !ds.cut
            && ds.streams.get(&f.id).is_none_or(|d| {
                d.epoch != f.epoch
                    || (!d.too_big
                        && (d.announced || f.size.is_some())
                        && (f.keyframe || !d.need_keyframe))
            });
        unlock(s);
        takes
    }

    /// Stream `id` ends for this headset: told so if it has it (`StreamEnd` of the
    /// generation it has); what it had of it goes. `false` once its session is over.
    pub fn end_stream(&self, id: DisplayId) -> bool {
        let mut s = self.lock();
        if s.deliveries.cut {
            return false;
        }
        let Some(d) = s.deliveries.streams.remove(&id) else {
            return true;
        };
        if !d.known {
            return true;
        }
        let end = HostMsg::StreamEnd {
            id,
            generation: d.generation,
        };
        let queued = self.control_locked(&mut s, end);
        s.deliveries.cut |= !queued;
        unlock(s);
        queued
    }

    /// A control message for this headset; nothing more goes to it once its session
    /// is over (the message refused). `false` then.
    pub fn control_or_cut(&self, msg: HostMsg) -> bool {
        let mut s = self.lock();
        if s.deliveries.cut {
            return false;
        }
        let queued = self.control_locked(&mut s, msg);
        s.deliveries.cut |= !queued;
        unlock(s);
        queued
    }

    /// A slice of the PC's sound whose first sample is `at` on the PC's sound clock
    /// (`samples` long), after `primed` slices of silence that stand for those held
    /// back right before it, as far back as this headset got sound: they fill its
    /// player. Each is numbered before it goes into the queue, so one the queue drops
    /// leaves a gap in the numbers, and its `at` counts from when the headset came.
    pub fn deliver_audio(&self, at: u64, samples: u64, primed: u32, pcm: Vec<u8>) {
        let mut s = self.lock();
        if s.deliveries.cut {
            return;
        }
        let since = at.saturating_sub(s.deliveries.audio_from);
        for i in (1..=u64::from(primed)).rev() {
            if let Some(back) = since.checked_sub(i * samples) {
                let silence = vec![0; pcm.len()];
                let msg = numbered(&mut s.deliveries, back, silence);
                self.audio_locked(&mut s, msg);
            }
        }
        let msg = numbered(&mut s.deliveries, since, pcm);
        self.audio_locked(&mut s, msg);
        unlock(s);
    }

    /// The headset showed frame `seq` of `generation` of stream `id`: how long it took
    /// since it was queued counts (a report of another generation does not).
    pub fn frame_shown(&self, id: DisplayId, generation: Gen, seq: u32) {
        let mut s = self.lock();
        if s.deliveries.cut {
            return;
        }
        let Some(d) = s.deliveries.streams.get_mut(&id) else {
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

    /// Whether `generation` is what stream `id` sends now to this headset (a request
    /// about an older one is for frames long gone).
    pub fn is_current(&self, id: DisplayId, generation: Gen) -> bool {
        let s = self.lock();
        !s.deliveries.cut
            && s.deliveries
                .streams
                .get(&id)
                .is_some_and(|d| d.announced && d.generation == generation)
    }
}
