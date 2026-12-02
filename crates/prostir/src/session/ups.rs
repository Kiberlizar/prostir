//! The headset's up streams (its microphone), taken by the session's reader thread:
//! a piece of the microphone goes to the PC's end of it as it comes, without waiting
//! for the control loop (which may be in a long pass, while the pipe to the PC's
//! microphone holds only about 40 ms). The control loop only reads which streams there
//! are, and says whether this session's microphone is the PC's.
//!
//! Each piece says its number and its first frame's (`Up.seq`, `Up.at`): a gap in
//! `at` of up to [`MAX_FILL`] is played as silence, so what reaches the PC keeps the
//! headset's time; a longer one starts the stream anew from that piece. A gap in
//! `seq` is pieces lost on the way, counted for the log.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use log::{info, warn};
use prostir_proto::state::{UpFormat, UpKind};

use crate::displays::MicTap;

/// The longest gap between pieces of the microphone played as silence, in frames:
/// 500 ms. A longer one starts anew.
pub const MAX_FILL: u64 = prostir_proto::AUDIO_RATE as u64 / 2;

/// Silence, for gaps: pushed in pieces of this.
const ZEROS: [u8; 4096] = [0; 4096];

/// An up stream as the PC follows it.
#[derive(Debug)]
struct Stream {
    kind: UpKind,
    channels: u8,
    /// The number and first frame the next piece should have; none before the first.
    next: Option<(u32, u64)>,
    /// Pieces lost on the way (gaps in their numbers).
    lost: u64,
    /// Frames of silence played for gaps.
    filled: u64,
}

impl Stream {
    fn new(kind: UpKind, channels: u8) -> Self {
        Self {
            kind,
            channels,
            next: None,
            lost: 0,
            filled: 0,
        }
    }

    /// Piece `seq`, whose first frame is `at`, of `frames` frames: how many frames of
    /// silence go before it.
    fn place(&mut self, seq: u32, at: u64, frames: u64) -> u64 {
        let silence = match self.next {
            None => 0,
            // Back in time, or a number again: the stream starts over from here.
            Some((next_seq, next_at)) if seq < next_seq || at < next_at => {
                info!(
                    "the headset's microphone: piece {seq} at frame {at} where {next_seq} at \
                     {next_at} was due: in step again from it"
                );
                0
            }
            Some((next_seq, next_at)) => {
                let lost = u64::from(seq - next_seq);
                self.lost += lost;
                match at - next_at {
                    gap if gap > MAX_FILL => {
                        info!(
                            "the headset's microphone: {} ms missing ({lost} pieces lost): \
                             starts anew",
                            gap * 1000 / u64::from(prostir_proto::AUDIO_RATE)
                        );
                        0
                    }
                    gap => gap,
                }
            }
        };
        self.filled += silence;
        self.next = Some((seq.wrapping_add(1), at.saturating_add(frames)));
        silence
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
            let filled_ms = s.filled * 1000 / u64::from(prostir_proto::AUDIO_RATE);
            info!(
                "the headset's microphone stopped (up stream {up}); {} pieces lost on the way, \
                 {filled_ms} ms of gaps played as silence",
                s.lost
            );
        }
    }

    /// Piece `seq` of up stream `up`, whose first frame is `at`: the microphone of the
    /// session that has it goes to the PC's end (`tap`), in mono, through `mono` (kept
    /// by the reader between pieces), after the silence of a gap before it. A piece
    /// not of whole frames ends the stream.
    pub fn piece(
        &self,
        up: u8,
        (seq, at): (u32, u64),
        data: &[u8],
        tap: &MicTap,
        mono: &mut Vec<u8>,
    ) {
        let (channels, silence) = {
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
            (s.channels, s.place(seq, at, (data.len() / frame) as u64))
        };
        if !self.mic.load(Ordering::Relaxed) {
            return;
        }
        // In mono, as the PC's end takes it.
        let mut zeros = silence * 2;
        while zeros > 0 {
            let n = zeros.min(ZEROS.len() as u64);
            tap.push(&ZEROS[..n as usize]);
            zeros -= n;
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

    /// A gap in `at` up to 500 ms is that much silence before the piece, whether pieces
    /// were lost (a gap in `seq`) or the headset sent nothing; a longer one, or a piece
    /// back in time, starts anew without silence. Lost pieces are counted.
    #[test]
    fn gaps_are_played_as_silence() {
        let mut s = Stream::new(UpKind::Mic, 1);
        assert_eq!(s.place(0, 0, 480), 0, "the first piece");
        assert_eq!(s.place(1, 480, 480), 0, "in a row");
        // Pieces 2 and 3 lost.
        assert_eq!(s.place(4, 4 * 480, 480), 2 * 480);
        assert_eq!(s.lost, 2);
        // Nothing sent for 100 ms, no piece lost.
        assert_eq!(s.place(5, 5 * 480 + 4800, 480), 4800);
        assert_eq!(s.lost, 2);
        // Exactly 500 ms, then a second more.
        let at = 6 * 480 + 4800;
        assert_eq!(s.place(6, at + MAX_FILL, 480), MAX_FILL);
        let at = at + MAX_FILL + 480;
        assert_eq!(s.place(7, at + MAX_FILL + 1, 480), 0);
        let at = at + MAX_FILL + 1 + 480;
        // Back in time: in step again from it.
        assert_eq!(s.place(8, at - 960, 480), 0);
        assert_eq!(s.place(9, at - 480, 480), 0);
        // A number again.
        assert_eq!(s.place(9, at, 480), 0);
        assert_eq!(s.place(10, at + 480, 480), 0);
        assert_eq!(s.filled, 2 * 480 + 4800 + MAX_FILL);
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
