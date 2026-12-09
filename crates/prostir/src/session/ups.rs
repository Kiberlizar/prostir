//! The headset's up streams (its microphone), taken by the session's reader thread:
//! a piece of the microphone goes to the PC's end of it as it comes, without waiting
//! for the control loop (which may be in a long pass, while the pipe to the PC's
//! microphone holds only about 40 ms). The control loop only reads which streams there
//! are, and says whether this session's microphone is the PC's.
//!
//! Each piece says its number and its first frame's (`Up.seq`, `Up.at`): a gap in
//! `seq` is pieces lost on the way, a jump in `at` time the headset sent nothing. Both
//! are counted for the log, and nothing is put in their place: the PC's end of the
//! microphone is a live sink, where the time of a gap has already passed (it ran dry
//! then), so silence pushed now would only delay or crowd out the sound after it. The
//! buffer that keeps the headset's time with `at` comes with step 10.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use log::{info, warn};
use prostir_proto::state::{UpFormat, UpKind};
use prostir_proto::stats::not_behind;

use crate::displays::MicTap;

/// An up stream as the PC follows it.
#[derive(Debug)]
struct Stream {
    kind: UpKind,
    channels: u8,
    /// The number and first frame the next piece should have; none before the first.
    next: Option<(u32, u64)>,
    /// Pieces lost on the way (gaps in their numbers).
    lost: u64,
    /// Frames missing between pieces (lost, or not sent).
    missing: u64,
}

impl Stream {
    fn new(kind: UpKind, channels: u8) -> Self {
        Self {
            kind,
            channels,
            next: None,
            lost: 0,
            missing: 0,
        }
    }

    /// Piece `seq`, whose first frame is `at`, of `frames` frames: how many frames are
    /// missing before it (counted, not filled).
    fn place(&mut self, seq: u32, at: u64, frames: u64) -> u64 {
        let missing = match self.next {
            None => 0,
            Some((next_seq, next_at)) if not_behind(seq, next_seq) && at >= next_at => {
                self.lost = self
                    .lost
                    .saturating_add(u64::from(seq.wrapping_sub(next_seq)));
                at - next_at
            }
            // Back in time, or a number again: counted on from here.
            Some((next_seq, next_at)) => {
                info!(
                    "the headset's microphone: piece {seq} at frame {at} where {next_seq} at \
                     {next_at} was due: in step again from it"
                );
                0
            }
        };
        // The numbers come from the headset: counted up to where a `u64` ends, never
        // past it (two jumps of `at` near 2^64 with a step back between them).
        self.missing = self.missing.saturating_add(missing);
        self.next = Some((seq.wrapping_add(1), at.saturating_add(frames)));
        missing
    }
}

/// One session's up streams.
#[derive(Debug, Default)]
pub struct Ups {
    /// Started and not ended: by number, what each carries and in how many channels,
    /// and where it is.
    streams: Mutex<BTreeMap<u8, Stream>>,
    /// The headset has the right to send its microphone (its line in the settings).
    may_mic: bool,
    /// Its microphone is the PC's end of the headset microphone (see `Standing`).
    mic: AtomicBool,
}

impl Ups {
    pub fn new(may_mic: bool, mic: bool) -> Self {
        Self {
            streams: Mutex::default(),
            may_mic,
            mic: AtomicBool::new(mic),
        }
    }

    /// Whether this session's microphone is the PC's, as the control loop says.
    pub fn set_mic(&self, mic: bool) {
        self.mic.store(mic, Ordering::Relaxed);
    }

    /// The headset streams its microphone now.
    pub fn mic_streams(&self) -> bool {
        self.streams
            .lock()
            .unwrap()
            .values()
            .any(|s| s.kind == UpKind::Mic)
    }

    /// The headset starts up stream `up` of `kind` in `format`.
    pub fn start(&self, up: u8, kind: UpKind, format: UpFormat) {
        let pcm = match format {
            UpFormat::Pcm16 { rate, channels } if rate == prostir_proto::AUDIO_RATE => {
                Some(channels)
            }
            _ => None,
        };
        match pcm {
            _ if kind != UpKind::Mic || !self.may_mic => {
                info!("an up stream of {kind:?} this PC does not take");
            }
            Some(channels @ (1 | 2)) => {
                info!("the headset's microphone streams ({format:?}, up stream {up})");
                // A new recording replaces the one before, whose end may still be on
                // its way: that end then ends nothing.
                let mut streams = self.streams.lock().unwrap();
                streams.retain(|_, s| s.kind != UpKind::Mic);
                streams.insert(up, Stream::new(kind, channels));
            }
            _ => warn!("the headset's microphone in {format:?}, which this PC does not take"),
        }
    }

    /// The headset ended up stream `up`.
    pub fn end(&self, up: u8) {
        let ended = self.streams.lock().unwrap().remove(&up);
        if let Some(s) = ended {
            // Not `missing * 1000`, which overflows for a jump the headset's numbers
            // can make: 48 frames a millisecond.
            let missing_ms = s.missing / u64::from(prostir_proto::AUDIO_RATE / 1000);
            info!(
                "the headset's microphone stopped (up stream {up}); {} pieces lost on the way, \
                 {missing_ms} ms missing between pieces",
                s.lost
            );
        }
    }

    /// Piece `seq` of up stream `up`, whose first frame is `at`: the microphone of the
    /// session that has it goes to the PC's end (`tap`), in mono, through `mono` (kept
    /// by the reader between pieces). A gap before it is counted, not filled. A piece
    /// not of whole frames ends the stream.
    pub fn piece(
        &self,
        up: u8,
        (seq, at): (u32, u64),
        data: &[u8],
        tap: &MicTap,
        mono: &mut Vec<u8>,
    ) {
        let channels = {
            let mut streams = self.streams.lock().unwrap();
            let Some(s) = streams.get_mut(&up).filter(|s| s.kind == UpKind::Mic) else {
                return;
            };
            let frame = 2 * usize::from(s.channels);
            if !data.len().is_multiple_of(frame) {
                warn!(
                    "the headset's microphone sent {} bytes, not whole frames of {} channels: \
                     up stream {up} dropped",
                    data.len(),
                    s.channels
                );
                streams.remove(&up);
                return;
            }
            // Followed also while it is not the PC's microphone, so a gap is only ever
            // the headset's.
            s.place(seq, at, (data.len() / frame) as u64);
            s.channels
        };
        if !self.mic.load(Ordering::Relaxed) {
            return;
        }
        if channels == 2 {
            to_mono(data, mono);
            tap.push(mono);
        } else {
            tap.push(data);
        }
    }
}

/// Interleaved 16-bit stereo as mono into `mono`: each pair of samples is their mean.
pub fn to_mono(stereo: &[u8], mono: &mut Vec<u8>) {
    mono.clear();
    mono.extend(
        stereo
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|[l0, l1, r0, r1]| {
                let l = i32::from(i16::from_le_bytes([*l0, *l1]));
                let r = i32::from(i16::from_le_bytes([*r0, *r1]));
                (((l + r) / 2) as i16).to_le_bytes()
            }),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mono_of(stereo: &[u8]) -> Vec<u8> {
        let mut mono = Vec::new();
        to_mono(stereo, &mut mono);
        mono
    }

    /// A stereo microphone reaches the PC's mono end as the mean of its channels.
    #[test]
    fn stereo_becomes_mono() {
        let frame = |l: i16, r: i16| [l.to_le_bytes(), r.to_le_bytes()].concat();
        let stereo = [frame(100, 300), frame(-32768, -32768), frame(32767, -32767)].concat();
        let mono: Vec<i16> = mono_of(&stereo)
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| i16::from_le_bytes(*b))
            .collect();
        assert_eq!(mono, [200, -32768, 0]);
        assert!(mono_of(&[1, 2, 3]).is_empty(), "no half frame");
    }

    /// Only a microphone the headset may send, in a format the PC takes, of the
    /// session whose microphone is the PC's, counts; a new one replaces the old.
    #[test]
    fn which_microphone_counts() {
        let pcm = |channels| UpFormat::Pcm16 {
            rate: prostir_proto::AUDIO_RATE,
            channels,
        };
        let refused = Ups::new(false, true);
        refused.start(1, UpKind::Mic, pcm(1));
        assert!(!refused.mic_streams(), "no right to it");
        let ups = Ups::new(true, true);
        ups.start(1, UpKind::Mic, pcm(3));
        assert!(!ups.mic_streams(), "three channels");
        ups.start(
            1,
            UpKind::Mic,
            UpFormat::Pcm16 {
                rate: 44_100,
                channels: 1,
            },
        );
        assert!(!ups.mic_streams(), "another rate");
        ups.start(1, UpKind::Mic, pcm(2));
        ups.start(2, UpKind::Mic, pcm(1));
        assert!(ups.mic_streams());
        ups.end(1);
        assert!(ups.mic_streams(), "the old recording's end ends nothing");
        ups.end(2);
        assert!(!ups.mic_streams());
    }

    /// Gaps are counted, never filled: pieces lost (a gap in `seq`, numbers wrapping
    /// round at 2^32) and time not sent (a jump in `at`); a piece back in time, or a
    /// number again, is counted on from.
    #[test]
    fn gaps_are_counted() {
        let mut s = Stream::new(UpKind::Mic, 1);
        assert_eq!(s.place(0, 0, 480), 0, "the first piece");
        assert_eq!(s.place(1, 480, 480), 0, "in a row");
        // Pieces 2 and 3 lost.
        assert_eq!(s.place(4, 4 * 480, 480), 2 * 480);
        assert_eq!(s.lost, 2);
        // Nothing sent for 100 ms, no piece lost.
        assert_eq!(s.place(5, 5 * 480 + 4800, 480), 4800);
        assert_eq!(s.lost, 2);
        let at = 6 * 480 + 4800;
        // Back in time: in step again from it.
        assert_eq!(s.place(6, at - 960, 480), 0);
        assert_eq!(s.place(7, at - 480, 480), 0);
        // A number again.
        assert_eq!(s.place(7, at, 480), 0);
        assert_eq!(s.place(8, at + 480, 480), 0);
        assert_eq!((s.lost, s.missing), (2, 2 * 480 + 4800));
        // Round the end of the numbers: in a row, then one lost across it.
        let mut w = Stream::new(UpKind::Mic, 1);
        w.place(u32::MAX - 1, 0, 480);
        assert_eq!(w.place(u32::MAX, 480, 480), 0);
        assert_eq!(w.place(1, 3 * 480, 480), 480);
        assert_eq!(w.lost, 1);
    }

    /// Numbers far apart (a jump of `at` near 2^64, twice, with a step back between
    /// them) are counted up to where a `u64` ends, and so is the stream's end.
    #[test]
    fn gaps_of_any_numbers_never_overflow() {
        let ups = Ups::new(true, true);
        ups.start(
            0,
            UpKind::Mic,
            UpFormat::Pcm16 {
                rate: prostir_proto::AUDIO_RATE,
                channels: 1,
            },
        );
        let mut streams = ups.streams.lock().unwrap();
        let s = streams.get_mut(&0).unwrap();
        s.place(0, 0, 480);
        assert_eq!(s.place(1, u64::MAX - 1, 480), u64::MAX - 1 - 480);
        assert_eq!(s.place(2, 0, 480), 0, "back in time");
        s.place(3, u64::MAX - 1, 480);
        assert_eq!(s.missing, u64::MAX);
        s.place(1 << 30, u64::MAX, 480);
        drop(streams);
        ups.end(0);
    }

    /// A piece that is not of whole frames of its stream's channels ends the stream.
    #[test]
    fn a_piece_of_half_a_frame_drops_the_stream() {
        let ups = Ups::new(true, true);
        ups.start(
            3,
            UpKind::Mic,
            UpFormat::Pcm16 {
                rate: prostir_proto::AUDIO_RATE,
                channels: 2,
            },
        );
        let tap = MicTap::default();
        let mut mono = Vec::new();
        ups.piece(3, (0, 0), &[0; 8], &tap, &mut mono);
        assert!(ups.mic_streams());
        ups.piece(3, (1, 2), &[0; 6], &tap, &mut mono);
        assert!(!ups.mic_streams());
    }
}
