//! How what the encoders and the sound capture make goes out to the headsets: a
//! frame to every headset that takes its stream, each with its own start and numbers,
//! and a slice of sound to every headset on the head, held back while silent.

use std::sync::Arc;
use std::time::Instant;

use log::info;
use prostir_proto::{AUDIO_CHANNELS, MAX_SOUND_PIECE};

use super::{Router, Routes, StreamSlot, big_frame, same_headset};
use crate::cursor::CursorTx;
use crate::encoder::FrameTiming;
use crate::events::{Event, EventSink};
use crate::locks::{self, Ordered};
use crate::outbox::delivery::{Delivered, FrameOut, Taking};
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
        self.sound.send(pcm, frame);
    }
}

/// The PC's sound on its way to the headsets, under a lock of its own
/// (`locks::Level::Stream`, as a stream's sender): its capture waits for no encoder,
/// and no encoder for it.
pub(super) struct SoundTx {
    state: Ordered<Sound>,
}

/// What is under the lock of the [`SoundTx`].
struct Sound {
    /// The PC's sound, held back while silent.
    quiet: Quiet,
    /// Samples (one for both channels) of the PC's sound so far, sent or held back:
    /// the clock of the slices' `at`.
    audio_at: u64,
    /// The control loop's route table, as the router had it last (see
    /// `StreamSlot::routes`).
    routes: Arc<Routes>,
}

impl Default for SoundTx {
    fn default() -> Self {
        Self {
            state: Ordered::new(
                locks::Level::Stream,
                Sound {
                    quiet: Quiet::default(),
                    audio_at: 0,
                    routes: Arc::default(),
                },
            ),
        }
    }
}

impl SoundTx {
    /// A slice of sound of whole samples, `frame` bytes each, at most a message long
    /// (see [`Router::send_audio`]).
    fn send(&self, pcm: Vec<u8>, frame: usize) {
        let mut sound = self.state.lock();
        let samples = (pcm.len() / frame) as u64;
        let at = sound.audio_at;
        sound.audio_at += samples;
        let primed = match sound.quiet.pass(&pcm) {
            Pass::Hold => return,
            Pass::Send => 0,
            Pass::AfterSilence(n) => n,
        };
        // The last headset takes the slice as it is, the others a copy.
        let mut worn = sound
            .routes
            .iter()
            .filter(|(_, route)| route.worn)
            .peekable();
        let mut pcm = Some(pcm);
        while let Some((_, route)) = worn.next() {
            let pcm = if worn.peek().is_some() {
                pcm.clone()
            } else {
                pcm.take()
            };
            if let Some(pcm) = pcm {
                route.tx.deliver_audio(at, samples, primed, pcm);
            }
        }
    }

    /// The control loop's table is `routes` now: each headset that came (see
    /// `same_headset`) gets the sound from here on, its clock starting now. Returns the
    /// table it had, to be let go of once its lock is.
    pub(super) fn follow_routes(&self, routes: &Arc<Routes>) -> Arc<Routes> {
        let mut sound = self.state.lock();
        let before = std::mem::replace(&mut sound.routes, Arc::clone(routes));
        for (session, route) in routes.iter() {
            if before
                .get(session)
                .is_some_and(|old| same_headset(old, route))
            {
                continue;
            }
            route.tx.deliveries(|ds| {
                ds.audio_seq = 0;
                ds.audio_from = sound.audio_at;
            });
        }
        before
    }

    /// Slices held back as silence since the counts were last taken.
    pub(super) fn take_silent(&self) -> u32 {
        std::mem::take(&mut self.state.lock().quiet.held)
    }
}

/// A stream's sender: what its encoder's frames need, under a lock of its own
/// (`locks::Level::Stream`). Its encoder hands it each frame and its size (through
/// [`Router::stream_event`]); the control loop and the desktop's worker read and
/// set it through the router. No other encoder takes its lock, so two encoders never
/// wait for each other's: a frame takes only the outbox of each headset on the head
/// that decodes the stream (one off is marked once, then left alone), for as long as
/// it takes to queue there.
pub struct StreamTx {
    pub(super) id: ScreenId,
    /// Where it tells the control loop what it finds (see `Router::events`).
    events: Option<EventSink>,
    pub(super) slot: Ordered<StreamSlot>,
}

impl StreamTx {
    pub(super) fn new(id: ScreenId, events: Option<EventSink>, slot: StreamSlot) -> Self {
        Self {
            id,
            events,
            slot: Ordered::new(locks::Level::Stream, slot),
        }
    }

    /// Sends `event` to the control loop, if it listens.
    fn tell(&self, event: Event) {
        if let Some(events) = &self.events {
            events.send(event);
        }
    }

    /// Its encoder says its size, bitrate and whether it sharpens a still picture:
    /// every headset gets the stream announced anew, from a keyframe, if it decodes it,
    /// and the pointer on it can be told across its picture (`cursor`). Whether to ask
    /// the encoder for a keyframe at once (not when no headset takes it); none when it
    /// is not the stream's encoder any more.
    pub(super) fn sized(
        &self,
        width: u32,
        height: u32,
        kbps: u32,
        sharpens: bool,
        cursor: &CursorTx,
    ) -> Option<bool> {
        let id = self.id;
        let mut slot = self.slot.lock();
        if slot.retired {
            return None;
        }
        info!(
            "{}: streaming {width}x{height} at {} Mbit/s",
            slot.name,
            kbps / 1000
        );
        slot.size = Some((width, height));
        slot.kbps = kbps;
        slot.sharpens = sharpens;
        slot.refit();
        let (mut fit_one, mut one_too_big) = (false, false);
        for (session, route) in slot.routes.iter() {
            let too_big = slot.too_big_for.contains(&session);
            let counted = route.tx.deliveries(|ds| {
                if ds.cut {
                    return false;
                }
                let Some(d) = ds.of(id.wire(), slot.epoch) else {
                    return false;
                };
                d.announced = false;
                d.need_keyframe = true;
                d.waits_told = false;
                d.too_big = too_big;
                true
            });
            fit_one |= counted && !too_big;
            one_too_big |= counted && too_big;
        }
        // The pointer on it can be told across its picture now. Under this stream's
        // lock, so only its encoder now says it: one retired (in its lock too) before
        // the router starts the stream over says nothing there.
        cursor.stream_sized(id, (width, height));
        // Whether its display stands failed for every headset is the control loop's
        // to say: it hears the size was said.
        self.tell(Event::StreamSized(id));
        let too_big = one_too_big && !fit_one;
        if !too_big && one_too_big {
            info!(
                "{}: {width}x{height} in {:?} is larger than one headset decodes: not sent to it",
                slot.name, slot.codec
            );
        }
        // A keyframe at once, unless no headset takes it.
        Some(!too_big)
    }

    /// A frame its encoder made: to every headset that takes it, each numbered and
    /// queued under its own outbox's lock, one after the other. Returns whether the
    /// encoder should make a keyframe at once (a stream without its size yet).
    pub(super) fn frame(
        &self,
        pts_us: u64,
        keyframe: bool,
        data: Vec<u8>,
        timing: Option<FrameTiming>,
    ) -> bool {
        let id = self.id;
        let mut slot = self.slot.lock();
        if slot.retired {
            return false;
        }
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
            if let Some(tx) = slot.snapshot.take() {
                let _ = tx.try_send(data.clone());
            }
        }
        let key_now = slot.fan_out(id, pts_us, keyframe, data);
        // Headsets that began to wait for a keyframe with this frame: the control loop
        // decides when one is asked for (see `crate::keyframes`).
        for session in &slot.waits {
            self.tell(Event::KeyframeWait(*session, id, now));
        }
        // The keyframe comes with the next frame: on a still screen, now. A capture
        // pushing its own frames (KWin's stream through the feed, Hyprland's capture)
        // sends its last one again; one that sends its picture only when it starts is
        // started over by the control loop, which hears so. On a still screen the
        // source sends nothing until its keepalive (750 ms on KDE, 2 s on Hyprland).
        if key_now && !slot.flowing(now) {
            if let Some(k) = &slot.keyframer {
                k.picture_again();
            }
            self.tell(Event::StillPicture(id));
        }
        key_now
    }
}

impl StreamSlot {
    /// A frame of stream `id` to every headset that takes it now (each numbered and
    /// queued under its own outbox's lock, one after the other); whether to ask the
    /// encoder for a keyframe at once (a stream without its size yet). The headsets
    /// that begin to wait for a keyframe with it are left in `waits`: each is told
    /// once, until a frame is queued for it again or it stops taking the stream.
    fn fan_out(&mut self, id: ScreenId, pts_us: u64, keyframe: bool, data: Vec<u8>) -> bool {
        self.last_frames = [Some(Instant::now()), self.last_frames[0]];
        let mut waits = std::mem::take(&mut self.waits);
        waits.clear();
        let frame = FrameOut {
            id: id.wire(),
            epoch: self.epoch,
            size: self.size,
            codec: self.codec,
            pts_us,
            keyframe,
            name: &self.name,
            since: self.since,
        };
        let taking = |route: &super::Route| Taking {
            worn: route.worn,
            listed: route.worn && route.published.contains(&id),
        };
        let fits = |session| !self.too_big_for.contains(&session);
        // The last headset that takes the frame gets it as it is, the others a copy.
        // With more than one that may, each from the end is asked whether it would, up
        // to the first that would. Meanwhile a headset can only stop taking it (its
        // outbox drops a late frame, its session ends), never begin: the one asked
        // gets the frame whole, or nobody does and the copies were all there was.
        let mut may = self
            .routes
            .iter()
            .filter(|(session, route)| taking(route).listed && fits(*session));
        let last_taker = match (may.next(), may.next()) {
            (None, _) => None,
            (Some((session, _)), None) => Some(session),
            (Some(_), Some(_)) => self
                .routes
                .iter()
                .rev()
                .filter(|(session, route)| taking(route).listed && fits(*session))
                .find(|(_, route)| route.tx.would_take(&frame))
                .map(|(session, _)| session),
        };
        let mut data = Some(data);
        // Asked at once (a stream without its size yet); the headsets that wait for
        // one the control loop asks for.
        let mut key_now = false;
        for (session, route) in self.routes.iter() {
            // Nothing of it goes to a headset too small for it, nor changes there; one
            // that is off is marked once (it waits for a fresh picture), then nothing
            // changes there either. Their outboxes are not touched.
            if !fits(session) || (!route.worn && self.marked_off.contains(&session)) {
                continue;
            }
            let taking = taking(route);
            let last = last_taker == Some(session);
            if !route.worn {
                self.marked_off.push(session);
            }
            match route.tx.deliver_frame(&frame, taking, &mut data, last) {
                Delivered::NoSize => key_now = true,
                // Told once, as it begins to wait.
                Delivered::Waits { began: true } => waits.push(session),
                Delivered::Queued | Delivered::Waits { began: false } | Delivered::Nothing => {}
            }
        }
        self.waits = waits;
        key_now
    }
}
