//! How what the encoders and the sound capture make goes out to the headsets: a
//! frame to every headset that takes its stream, each with its own start and numbers,
//! and a slice of sound to every headset on the head, held back while silent.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Instant;

use log::info;
use prostir_proto::state::Gen;
use prostir_proto::{AUDIO_CHANNELS, HostMsg, MAX_SOUND_PIECE};

use super::{Receiver, Router, RouterInner, Routes, StreamSlot, joined, send_audio};
use crate::events::SessionId;
use crate::screen::ScreenId;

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
pub(super) struct Quiet {
    /// Slices of silence in a row.
    zeros: u32,
    /// Slices not sent since the counts were last taken, being silence.
    pub(super) held: u32,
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

/// A frame to queue for one headset.
pub(super) struct Out {
    session: SessionId,
    /// The stream's first frame for this headset: its start goes before it.
    start: Option<HostMsg>,
    /// The frame goes too (not when the headset waits for a keyframe).
    frame: bool,
}

impl Router {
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
        let RouterInner {
            routes,
            receivers,
            quiet,
            ..
        } = &mut *inner;
        let primed = match quiet.pass(&pcm) {
            Pass::Hold => return,
            Pass::Send => 0,
            Pass::AfterSilence(n) => n,
        };
        // The silence that primes a headset's player is the slices held back right
        // before: as far back as it got sound.
        for (_, route, r) in joined(routes, receivers).filter(|(_, route, _)| route.worn) {
            let since = at - r.audio_from;
            for i in (1..=u64::from(primed)).rev() {
                if let Some(back) = since.checked_sub(i * samples) {
                    send_audio(&route.tx, r, back, vec![0; pcm.len()]);
                }
            }
        }
        let mut worn = joined(routes, receivers)
            .filter(|(_, route, _)| route.worn)
            .peekable();
        let mut pcm = Some(pcm);
        while let Some((_, route, r)) = worn.next() {
            let pcm = if worn.peek().is_some() {
                pcm.clone()
            } else {
                pcm.take()
            };
            if let Some(pcm) = pcm {
                let since = at - r.audio_from;
                send_audio(&route.tx, r, since, pcm);
            }
        }
    }

    /// A frame of stream `id` to every headset that takes it now; whether to ask the
    /// encoder for a keyframe at once (a stream without its size yet). The headsets
    /// that begin to wait for a keyframe with it are left in `slot.waits`: each is
    /// told once, until a frame is queued for it again or it stops taking the stream.
    pub(super) fn fan_out(
        slot: &mut StreamSlot,
        routes: &Routes,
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
        for (session, route, r) in joined(routes, receivers) {
            let d = r.streams.entry(id).or_default();
            // Larger than this headset decodes: nothing of it goes there.
            if d.too_big {
                d.waits_told = false;
                continue;
            }
            // Taken off, or its display not in the list it has yet: nothing of it
            // goes, and it gets a fresh picture once it is worn and listed.
            if !route.worn || !route.published.contains(&id) {
                d.need_keyframe = true;
                d.held = true;
                d.skipped += u32::from(route.worn);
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
                want_key.push(session);
            }
            if start.is_some() || frame {
                outs.push(Out {
                    session,
                    start,
                    frame,
                });
            }
        }
        let mut data = Some(data);
        let mut frames = outs.iter().filter(|o| o.frame).count();
        let mut over = Vec::new();
        for out in outs.drain(..) {
            let (Some(route), Some(r)) = (routes.get(out.session), receivers.get_mut(&out.session))
            else {
                continue;
            };
            let d = r.streams.entry(id).or_default();
            if let Some(start) = out.start {
                if !route.tx.control(start) {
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
            if route.tx.video(id.wire(), keyframe, msg) {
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
