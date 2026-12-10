//! What the PC told the fake headset in this session: [`View`], and the rule that takes
//! each message from the PC into it.

use std::collections::BTreeMap;
use std::time::Duration;

use prostir_proto::HostMsg;
use prostir_proto::discovery::FindSecret;
use prostir_proto::request::{Asked, Command, Outcome};
use prostir_proto::state::{Display, DisplayId, DisplayState, Encoding, PcState, ReqId, VolumeAsk};
use prostir_proto::stats::Gaps;

use super::{Arrival, Arrived, Stream, other_name};
use crate::nal;

// Only for the links in the documentation of `View`; the code does not use it.
#[cfg(doc)]
use super::FakeHeadset;

/// What the PC told the headset in this session.
#[derive(Debug, Clone, Default)]
pub struct View {
    /// The PC's state: the snapshot, then every part since.
    pub pc: PcState,
    /// Streams running now, by display.
    pub streams: BTreeMap<DisplayId, Stream>,
    /// Streams the PC ended, in order.
    pub ended: Vec<DisplayId>,
    /// Displays that left `Displays` in this session.
    pub removed: Vec<DisplayId>,
    /// Replies to requests, by number.
    pub replies: BTreeMap<ReqId, Outcome>,
    /// What went wrong, as the PC said: failed replies, problems, errors (the detail).
    pub errors: Vec<String>,
    pub notices: Vec<String>,
    /// How many times `Encoding` came, to tell an answer from what it said before.
    pub encoding_count: u32,
    /// Bytes of PC sound received.
    pub audio_bytes: u64,
    /// How late each slice of sound arrived, in order: from when the fake desktop made
    /// it (the time it starts with) to when it was read here. Only a PC with the fake
    /// desktop stamps its sound so; from any other PC these numbers mean nothing.
    pub sound_delays: Vec<Duration>,
    /// Pauses between slices of sound arriving.
    pub sound_gaps: Gaps,
    /// Pings from the PC (each answered at once).
    pub pings: u32,
    /// The PC ended the session on purpose, with this reason code.
    pub goodbye: Option<u8>,
    /// Round trips of this headset's pings, as their pongs came.
    pub round_trips: Vec<Duration>,
    pub messages: u64,
    /// The PC's find secret, once it sent it (right after the snapshot).
    pub find_secret: Option<FindSecret>,
    /// The PC closed the connection.
    pub closed: bool,
    /// Why reading stopped: `UnexpectedEof` when the PC closed the connection,
    /// `TimedOut` after silence.
    pub end: Option<std::io::ErrorKind>,
    /// Slices of sound that came in while a frame was half way in: they went between
    /// its packets.
    pub sound_between_fragments: u32,
    /// What came, in order.
    pub arrivals: Vec<Arrival>,
    /// Broken rules: a stream started for a display no `Displays` of this session listed, a
    /// frame of a generation that never started, a frame number out of order.
    pub broken: Vec<String>,
    /// Commands from the PC, in order (the reader answers them, see
    /// [`FakeHeadset::stop_answering`]).
    pub commands: Vec<Asked<Command>>,
    /// The PC's requests to take its volume, in order (the reader answers them).
    pub volume_asks: Vec<VolumeAsk>,
    /// Every state each display had, in order, from the snapshot on: a new entry
    /// when its state changes.
    pub states: Vec<(DisplayId, DisplayState)>,
    /// The displays of the last `Displays`.
    pub(super) listed: Vec<DisplayId>,
    /// The name of every display listed in this session, removed since or not.
    pub(super) named: BTreeMap<DisplayId, String>,
    /// The looks of the PC's pointer that came (`CursorShape`), by number, in order:
    /// their sizes.
    pub cursor_shapes: Vec<(u32, (u16, u16))>,
    /// Where the PC said its pointer is (`CursorAt`), in order.
    pub cursor_at: Vec<CursorAt>,
    /// The looks kept as the headset app keeps them: the 64 that came last.
    pub(super) cursor_kept: std::collections::VecDeque<u32>,
    /// The lanes come in an order of their own (see [`FakeHeadset::connect_shuffled`]):
    /// a stream may start before the `Displays` that lists its display.
    pub shuffled: bool,
}

/// Where the PC said its pointer is: on a display (none: on none of them), its point
/// across the display's picture, in a look (0: hidden).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CursorAt {
    pub display: Option<DisplayId>,
    pub u: u16,
    pub v: u16,
    pub shape: u32,
}

impl View {
    pub(super) fn apply(&mut self, arrived: &Arrived) {
        self.messages += 1;
        let msg = arrived.msg.clone();
        let msg = match self.pc.take(msg) {
            Ok(None) => {
                self.part(&arrived.msg);
                self.round_trips.extend(arrived.round_trip);
                return;
            }
            Ok(Some(msg)) => msg,
            Err(e) => {
                self.broken.push(format!("{e}: {:?}", arrived.msg));
                return;
            }
        };
        match msg {
            HostMsg::StreamStart {
                id,
                generation,
                w,
                h,
                codec,
            } => {
                self.arrivals.push(Arrival::StreamStart(id, generation));
                // Lanes are not ordered with each other: a start the PC queued while
                // the display was listed can come after the `Displays` that removed it
                // (its `StreamEnd` follows in the same lane). Only a display never
                // listed breaks the rule.
                let name = match self.named.get(&id) {
                    Some(name) => name.clone(),
                    // Named once the `Displays` that lists it comes.
                    None if self.shuffled => String::new(),
                    None => {
                        self.broken
                            .push(format!("{id} started before it was listed"));
                        format!("{id}")
                    }
                };
                let starts = self.streams.get(&id).map_or(0, |s| s.starts) + 1;
                self.streams.insert(
                    id,
                    Stream {
                        name,
                        generation,
                        width: w,
                        height: h,
                        codec,
                        starts,
                        frames: 0,
                        keyframes: 0,
                        bytes: 0,
                        keyframe_bytes: 0,
                        keyframe_max: 0,
                        first_is_key: None,
                        bad_keyframes: 0,
                        last_seq: None,
                    },
                );
            }
            HostMsg::Frame {
                id,
                generation,
                seq,
                keyframe,
                data,
                ..
            } => {
                let Some(s) = self
                    .streams
                    .get_mut(&id)
                    .filter(|s| s.generation == generation)
                else {
                    self.broken.push(format!(
                        "a frame of {id} {generation:?}, which never started"
                    ));
                    return;
                };
                if s.last_seq.is_none() {
                    self.arrivals.push(Arrival::FirstFrame(id, generation));
                }
                // Numbers only go up; the first to come may be above 0 only where a
                // newer keyframe replaced the first on the PC: then it is that keyframe.
                if s.last_seq.is_some_and(|last| seq <= last)
                    || (s.last_seq.is_none() && seq != 0 && !keyframe)
                {
                    self.broken
                        .push(format!("frame {seq} of {id} out of order"));
                }
                s.last_seq = Some(seq);
                s.first_is_key.get_or_insert(keyframe);
                s.frames += 1;
                s.bytes += data.len() as u64;
                if keyframe {
                    s.keyframes += 1;
                    s.keyframe_bytes += data.len() as u64;
                    s.keyframe_max = s.keyframe_max.max(data.len() as u64);
                    if !nal::starts_decoder(&data, s.codec) {
                        s.bad_keyframes += 1;
                    }
                }
            }
            HostMsg::StreamEnd { id, generation } => {
                self.arrivals.push(Arrival::StreamEnd(id, generation));
                if self
                    .streams
                    .get(&id)
                    .is_some_and(|s| s.generation == generation)
                {
                    self.streams.remove(&id);
                }
                self.ended.push(id);
            }
            HostMsg::Reply { req, outcome } => {
                self.arrivals.push(Arrival::Reply(req));
                if let Outcome::Failed { detail, .. } = &outcome {
                    self.errors.push(detail.clone());
                }
                self.replies.insert(req, outcome);
            }
            HostMsg::Problem { detail, .. } => self.errors.push(detail),
            HostMsg::Command { asked, .. } => self.commands.push(asked),
            HostMsg::VolumeAsk { asked } => self.volume_asks.push(asked),
            HostMsg::Audio { pcm, .. } => {
                self.audio_bytes += pcm.len() as u64;
                self.sound_between_fragments += u32::from(arrived.between_fragments);
                if let Some(made) = pcm.first_chunk::<8>() {
                    let made = u64::from_le_bytes(*made);
                    let late = arrived.monotonic_ns.saturating_sub(made);
                    self.sound_delays.push(Duration::from_nanos(late));
                }
                self.sound_gaps.event(arrived.at);
            }
            HostMsg::Error { text } => self.errors.push(text),
            HostMsg::Notice { text } => self.notices.push(text),
            HostMsg::FindSecret { secret } => self.find_secret = Some(secret),
            HostMsg::Ping { .. } => self.pings += 1,
            HostMsg::Goodbye { reason } => self.goodbye = Some(reason),
            HostMsg::CursorShape { shape, w, h, .. } => {
                self.arrivals.push(Arrival::Other("CursorShape"));
                self.cursor_shapes.push((shape, (w, h)));
                self.cursor_kept.retain(|s| *s != shape);
                if self.cursor_kept.len() >= prostir_proto::CURSOR_SHAPES {
                    self.cursor_kept.pop_front();
                }
                self.cursor_kept.push_back(shape);
            }
            HostMsg::CursorAt {
                display,
                u,
                v,
                shape,
            } => {
                self.arrivals.push(Arrival::Other("CursorAt"));
                // The PC sends a look before the place that names it, and again once
                // the headset may have let it go.
                if shape != 0 && !self.cursor_kept.contains(&shape) {
                    self.broken
                        .push(format!("the pointer in look {shape}, which never came"));
                }
                self.cursor_at.push(CursorAt {
                    display,
                    u,
                    v,
                    shape,
                });
            }
            other => self.arrivals.push(Arrival::Other(other_name(&other))),
        }
        self.round_trips.extend(arrived.round_trip);
    }

    /// The names of `displays`, and their states that changed since they were last
    /// seen.
    pub(super) fn note_displays(&mut self, displays: &prostir_proto::state::Displays) {
        for d in &displays.displays {
            self.named.insert(d.id, d.name.clone());
            if let Some(s) = self.streams.get_mut(&d.id).filter(|s| s.name.is_empty()) {
                s.name.clone_from(&d.name);
            }
            let last = self.states.iter().rev().find(|(id, _)| *id == d.id);
            if last.is_none_or(|(_, s)| *s != d.state) {
                self.states.push((d.id, d.state.clone()));
            }
        }
    }

    /// A part of the state came (already in `pc`).
    fn part(&mut self, msg: &HostMsg) {
        match msg {
            HostMsg::Displays { part } => {
                self.note_displays(part);
                let ids: Vec<DisplayId> = part.ids().collect();
                self.arrivals.push(Arrival::Displays(ids.clone()));
                let listed: Vec<DisplayId> = self.listed.clone();
                for id in listed.iter().filter(|id| !ids.contains(id)) {
                    self.removed.push(*id);
                }
                self.listed = ids;
            }
            HostMsg::Encoding { .. } => {
                self.encoding_count += 1;
                self.arrivals.push(Arrival::Other("Encoding"));
            }
            other => self.arrivals.push(Arrival::Other(other_name(other))),
        }
    }

    /// The displays the PC has, as it listed them.
    pub fn displays(&self) -> &[Display] {
        self.pc.displays.as_ref().map_or(&[], |d| &d.displays)
    }

    pub fn display(&self, id: DisplayId) -> Option<&Display> {
        self.displays().iter().find(|d| d.id == id)
    }

    /// The virtual monitors, in the order of the rows.
    pub fn order(&self) -> Vec<DisplayId> {
        self.displays()
            .iter()
            .filter(|d| d.is_virtual())
            .map(|d| d.id)
            .collect()
    }

    pub fn primary(&self) -> Option<DisplayId> {
        self.pc.displays.as_ref()?.primary
    }

    pub fn encoding(&self) -> Option<&Encoding> {
        self.pc.encoding.as_ref()
    }

    /// Every virtual monitor streams and shows a picture.
    pub fn all_monitors_show(&self) -> bool {
        let order = self.order();
        !order.is_empty()
            && order
                .iter()
                .all(|id| self.streams.get(id).is_some_and(Stream::has_picture))
    }
}
