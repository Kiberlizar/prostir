use std::collections::BTreeMap;
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use prostir_files::TrustFile;
use prostir_proto::discovery::FindSecret;
use prostir_proto::handshake::{self, Answer};
use prostir_proto::link::tcp::{NoiseTcp, Plain, SocketOptions};
use prostir_proto::link::{Class, Closer, Link, PeerInfo, RecordReceiver, RecordSender};
use prostir_proto::packet::{self, Assembler, FRAGMENT, lane};
use prostir_proto::request::{Asked, Command, Outcome, Request};
use prostir_proto::secure::{Identity, Pairing, confirmation, tags_match};
use prostir_proto::state::{
    Decoder, Display, DisplayId, DisplayState, Encoding, ErrorCode, Gen, HeadsetCaps, HeadsetState,
    OtherSpot, PcState, PixelBudget, Prefs, Presence, ReqId, Scene, ScenePc, Spot, UpFormat,
    UpKind, UpState, VolumeAsk, caps, permission, scene,
};
use prostir_proto::stats::{Gaps, Pings};
use prostir_proto::volume::{self, HeadsetVolume, Steps};
use prostir_proto::{ClientMsg, Codec, HostMsg};

use crate::{lock, nal};

/// The headset reports a shown frame at most this often per stream, like the Quest app.
const ACK_EVERY: Duration = Duration::from_millis(100);
/// The PC answers within this, and takes what is sent within this.
const REPLY: Duration = Duration::from_secs(10);
/// In a session, nothing at all from the PC for this long ends it, as in the Quest app.
const SILENCE: Duration = Duration::from_secs(5);
/// Pairing waits for a person typing the code on the PC.
const PAIRING: Duration = Duration::from_secs(300);
/// The headset pings the PC this often in a session, like the Quest app.
const PING_EVERY: Duration = Duration::from_secs(1);
/// After a goodbye, how long the PC has to close the connection.
const GOODBYE_WAIT: Duration = Duration::from_secs(1);
/// The fake headset's volume when it connects, percent.
pub const FIRST_VOLUME: u8 = 40;

/// The fake headset's volume steps above silence, unless a test sets others
/// ([`FakeHeadset::set_volume_steps`]): the first headset's, 15 (16 levels with
/// silence).
pub const VOLUME_STEPS: u8 = 15;

/// The level a headset at `from` with `steps` above silence goes to when the PC asks
/// for `asked`, as the fake headset and the headset app take a request at rest (see
/// [`prostir_proto::volume::toward`]).
pub fn stepped(from: u8, asked: u8, steps: u8) -> u8 {
    volume::toward(from, asked, steps).unwrap_or(from)
}

/// A headset's long-term key, the PCs it trusts, and their find secrets (what its
/// discovery queries for each are made with), kept in a directory.
pub struct Keys {
    pub identity: Identity,
    pub trusted: TrustFile,
    /// Each PC's find secret, by the PC's key (`find_secrets`: `key secret` in hex,
    /// a line each).
    pub find_secrets: BTreeMap<[u8; 32], FindSecret>,
    dir: std::path::PathBuf,
}

/// 32 bytes from 64 hex digits.
fn from_hex32(s: &str) -> Option<[u8; 32]> {
    let mut out = [0; 32];
    for (i, o) in out.iter_mut().enumerate() {
        *o = u8::from_str_radix(s.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    (s.len() == 64).then_some(out)
}

impl Keys {
    /// The keys in `dir` (`identity`, `paired_hosts`, `find_secrets`), made on first
    /// use.
    pub fn load(dir: &Path) -> Result<Self> {
        let identity = prostir_files::identity(&dir.join("identity"))
            .with_context(|| format!("headset key in {}", dir.display()))?;
        let find_secrets = std::fs::read_to_string(dir.join("find_secrets"))
            .unwrap_or_default()
            .lines()
            .filter_map(|l| {
                let (key, secret) = l.split_once(' ')?;
                Some((from_hex32(key)?, from_hex32(secret.trim())?))
            })
            .collect();
        Ok(Self {
            identity,
            trusted: TrustFile::load(&dir.join("paired_hosts")),
            find_secrets,
            dir: dir.to_owned(),
        })
    }

    /// Keeps `secret` as the find secret of the PC whose key is `pc`.
    pub fn learn_find_secret(&mut self, pc: [u8; 32], secret: FindSecret) -> Result<()> {
        use prostir_proto::secure::to_hex;
        use std::fmt::Write as _;
        self.find_secrets.insert(pc, secret);
        let text = self
            .find_secrets
            .iter()
            .fold(String::new(), |mut text, (k, s)| {
                let _ = writeln!(text, "{} {}", to_hex(k), to_hex(s));
                text
            });
        prostir_files::write_atomic(&self.dir.join("find_secrets"), text.as_bytes())?;
        Ok(())
    }
}

/// Why there is no session.
#[derive(Debug)]
pub enum ConnectError {
    /// The PC does not know this headset, and no pairing code was given.
    NotPaired,
    /// The PC tried pairing and gave up, or the codes did not match.
    PairingFailed(String),
    /// The PC speaks another protocol version.
    Incompatible {
        protocol: u32,
        app: String,
    },
    /// The PC cannot open the session, and said why.
    Refused(String),
    Other(anyhow::Error),
}

impl std::fmt::Display for ConnectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotPaired => write!(f, "the PC does not know this headset"),
            Self::Refused(why) => write!(f, "the PC cannot open the session: {why}"),
            Self::PairingFailed(why) => write!(f, "pairing failed: {why}"),
            Self::Incompatible { protocol, app } => {
                write!(f, "the PC speaks protocol v{protocol} (app {app})")
            }
            Self::Other(e) => write!(f, "{e:#}"),
        }
    }
}

impl std::error::Error for ConnectError {}

impl From<std::io::Error> for ConnectError {
    fn from(e: std::io::Error) -> Self {
        Self::Other(e.into())
    }
}

impl From<anyhow::Error> for ConnectError {
    fn from(e: anyhow::Error) -> Self {
        Self::Other(e)
    }
}

/// One stream as the headset sees it: a monitor, a window panel or a display of the PC.
#[derive(Debug, Clone)]
pub struct Stream {
    /// The display's name, as `Displays` had it when the stream started.
    pub name: String,
    pub generation: Gen,
    pub width: u32,
    pub height: u32,
    pub codec: Codec,
    /// `StreamStart`s for this id in this session (it starts over with a new encoder).
    pub starts: u32,
    /// Since the last start.
    pub frames: u64,
    pub keyframes: u64,
    pub bytes: u64,
    /// Bytes of the keyframes among them, and of the biggest one.
    pub keyframe_bytes: u64,
    pub keyframe_max: u64,
    pub first_is_key: Option<bool>,
    /// Keyframes a decoder could not start from (no parameter sets or no IDR).
    pub bad_keyframes: u64,
    /// The number of the last frame; frames of a generation count from 0.
    pub last_seq: Option<u32>,
}

impl Stream {
    /// A decoder would show a picture: a good keyframe came since the last start.
    pub fn has_picture(&self) -> bool {
        self.keyframes > self.bad_keyframes
    }
}

/// A message from the PC, in short, in the order it came: for tests of the order of
/// messages within a lane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Arrival {
    /// `Displays` with these displays.
    Displays(Vec<DisplayId>),
    Reply(ReqId),
    StreamStart(DisplayId, Gen),
    StreamEnd(DisplayId, Gen),
    /// The first frame after a start.
    FirstFrame(DisplayId, Gen),
    Other(&'static str),
}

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
    listed: Vec<DisplayId>,
    /// The name of every display listed in this session, removed since or not.
    named: BTreeMap<DisplayId, String>,
    /// The looks of the PC's pointer that came (`CursorShape`), by number, in order:
    /// their sizes.
    pub cursor_shapes: Vec<(u32, (u16, u16))>,
    /// Where the PC said its pointer is (`CursorAt`), in order.
    pub cursor_at: Vec<CursorAt>,
    /// The looks kept as the headset app keeps them: the 64 that came last.
    cursor_kept: std::collections::VecDeque<u32>,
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
    fn apply(&mut self, arrived: &Arrived) {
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
    fn note_displays(&mut self, displays: &prostir_proto::state::Displays) {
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

/// A message's name, for [`Arrival::Other`].
fn other_name(msg: &HostMsg) -> &'static str {
    match msg {
        HostMsg::Displays { .. } => "Displays",
        HostMsg::Encoding { .. } => "Encoding",
        HostMsg::Sound { .. } => "Sound",
        HostMsg::Limits { .. } => "Limits",
        HostMsg::Access { .. } => "Access",
        HostMsg::PcInfo { .. } => "PcInfo",
        HostMsg::HostCaps { .. } => "HostCaps",
        HostMsg::Focus { .. } => "Focus",
        HostMsg::SoundFrom { .. } => "SoundFrom",
        HostMsg::Snapshot { .. } => "Snapshot",
        HostMsg::Command { .. } => "Command",
        HostMsg::Problem { .. } => "Problem",
        _ => "other",
    }
}

/// A message from the PC and when it was read off the connection.
struct Arrived {
    msg: HostMsg,
    at: Instant,
    /// `CLOCK_MONOTONIC` at the same moment, in nanoseconds.
    monotonic_ns: u64,
    /// For a pong: how long since its ping went out.
    round_trip: Option<Duration>,
    /// Another message was half way in when this one completed.
    between_fragments: bool,
}

/// The arrangement a fake headset keeps for the PC's editor, and how it answers the
/// commands that change it: the rules a real headset has (its limits, `BUSY`, `STALE`)
/// in their plainest form, so a test sees what the PC does with each answer. It puts
/// a monitor where it is asked (within the limits) and nowhere else: no magnet, no
/// neighbours making room.
struct Arrangement {
    scene: Scene,
    /// The `seq` of the `Scene` that showed the last change made in the headset itself
    /// (not by a command of the PC) to each monitor, by its PC (0: the PC the headset
    /// is connected to) and number: what a `Place`'s `seen` is compared with.
    moved: BTreeMap<(u8, u32), u32>,
}

impl Arrangement {
    fn new(scene: Scene) -> Self {
        Self {
            scene,
            moved: BTreeMap::new(),
        }
    }

    fn flag(&self, bit: u8) -> bool {
        self.scene.flags & bit != 0
    }

    fn set_flag(&mut self, bit: u8, on: bool) {
        if on {
            self.scene.flags |= bit;
        } else {
            self.scene.flags &= !bit;
        }
    }

    fn spot_mut(&mut self, pc: u8, id: DisplayId) -> Option<&mut Spot> {
        if pc == 0 {
            self.scene.spots.iter_mut().find(|s| s.id == id)
        } else {
            self.scene
                .others
                .iter_mut()
                .find(|o| o.pc == pc && o.spot.id == id)
                .map(|o| &mut o.spot)
        }
    }

    /// Every monitor, of this PC and the others'.
    fn all(&self) -> impl Iterator<Item = &Spot> {
        self.scene
            .spots
            .iter()
            .chain(self.scene.others.iter().map(|o| &o.spot))
    }

    fn all_mut(&mut self) -> impl Iterator<Item = &mut Spot> {
        self.scene
            .spots
            .iter_mut()
            .chain(self.scene.others.iter_mut().map(|o| &mut o.spot))
    }

    fn held(&self) -> bool {
        self.all().any(|s| s.flags & scene::spot::HELD != 0)
    }

    /// The next `Scene`, saying it answers command `ask`.
    fn next(&mut self, ask: u32) -> Scene {
        self.scene.seq += 1;
        self.scene.ask = ask;
        self.scene.clone()
    }

    /// What a command does here: its outcome, and the `Scene` to say before the reply
    /// when it changed anything. `None` for a command that is not about the arrangement.
    fn command(&mut self, req: ReqId, command: &Command) -> Option<(Outcome, Option<Scene>)> {
        let failed = |code| Some((Outcome::failed(code, "the fake headset"), None));
        let changed = |this: &mut Self| Some((Outcome::Done, Some(this.next(req.0))));
        match command {
            Command::Place {
                pc,
                id,
                seen,
                at,
                distance,
                width,
                ..
            } => {
                let (near, far) = (self.scene.near, self.scene.far);
                let (min, max) = (self.scene.width_min, self.scene.width_max);
                let newest = self.scene.seq;
                let cinema = self.flag(scene::flags::CINEMA);
                let moved = self.moved.get(&(*pc, id.0)).copied().unwrap_or(0);
                let Some(spot) = self.spot_mut(*pc, *id) else {
                    return failed(ErrorCode::UNKNOWN_DISPLAY);
                };
                if *seen > newest
                    || at.is_some_and(|a| !a.in_range())
                    || *distance == Some(0)
                    || *width == Some(0)
                {
                    return failed(ErrorCode::BAD_ARGUMENT);
                }
                if at.is_none() && distance.is_none() && width.is_none() {
                    return Some((Outcome::Done, None));
                }
                if spot.flags & scene::spot::HELD != 0 || cinema {
                    return failed(ErrorCode::BUSY);
                }
                if moved > *seen {
                    return failed(ErrorCode::STALE);
                }
                if let Some(a) = at {
                    spot.yaw = a.yaw;
                    spot.pitch = a.pitch;
                }
                // The distance alone: the size it looks stays, so its size grows with it.
                if let (Some(d), None) = (distance, width) {
                    let d = (*d).clamp(near, far);
                    let grow = f64::from(d) / f64::from(spot.distance);
                    spot.width = ((f64::from(spot.width) * grow).round() as u32).clamp(min, max);
                    spot.height = ((f64::from(spot.height) * grow).round() as u32).max(1);
                    spot.distance = d;
                } else if let Some(d) = distance {
                    spot.distance = (*d).clamp(near, far);
                }
                if let Some(w) = width {
                    let w = (*w).clamp(min, max);
                    let ratio = f64::from(spot.height) / f64::from(spot.width);
                    spot.height = ((f64::from(w) * ratio).round() as u32).max(1);
                    spot.width = w;
                }
                changed(self)
            }
            Command::Curve { curve } => {
                if *curve > scene::curve::STRONG {
                    return failed(ErrorCode::BAD_ARGUMENT);
                }
                if !self.flag(scene::flags::CURVES) {
                    return failed(ErrorCode::UNSUPPORTED);
                }
                self.scene.curve = *curve;
                changed(self)
            }
            Command::Radius { radius } => {
                let (near, far) = (self.scene.near, self.scene.far);
                if *radius == 0 || *radius < near || *radius > far {
                    return failed(ErrorCode::BAD_ARGUMENT);
                }
                if self.flag(scene::flags::CINEMA) || self.held() {
                    return failed(ErrorCode::BUSY);
                }
                // Everything about the eye, cut short where a monitor would leave its
                // limits.
                let (min, max) = (self.scene.width_min, self.scene.width_max);
                let (mut lowest, mut highest) = (0.0f64, f64::INFINITY);
                for spot in self.all() {
                    let (d, w) = (f64::from(spot.distance), f64::from(spot.width));
                    lowest = lowest.max(f64::from(near) / d).max(f64::from(min) / w);
                    highest = highest.min(f64::from(far) / d).min(f64::from(max) / w);
                }
                let wanted = f64::from(*radius) / f64::from(self.scene.radius);
                let grow = wanted.clamp(lowest, highest.max(lowest));
                let scaled = |n: u32| ((f64::from(n) * grow).round() as u32).max(1);
                for spot in self.all_mut() {
                    spot.distance = scaled(spot.distance);
                    spot.width = scaled(spot.width);
                    spot.height = scaled(spot.height);
                }
                self.scene.radius = scaled(self.scene.radius);
                changed(self)
            }
            Command::Preset { preset } => {
                if *preset > scene::mode::LYING {
                    return failed(ErrorCode::BAD_ARGUMENT);
                }
                self.scene.mode = *preset;
                changed(self)
            }
            Command::Follow { on } => {
                self.set_flag(scene::flags::FOLLOW, *on);
                changed(self)
            }
            Command::Cinema { on } => {
                self.set_flag(scene::flags::CINEMA, *on);
                changed(self)
            }
            Command::Lock { on } => {
                self.set_flag(scene::flags::LOCKED, *on);
                changed(self)
            }
            _ => None,
        }
    }
}

/// A scene for a fake headset to start from: two monitors of the PC it connects to
/// (numbers 1 and 2, 15° left and right of straight ahead, 1.4 m away, 1 m by 0.56 m),
/// one of another PC, "Laptop" (number 1 there, its headset number 1), the arrangement
/// around the user and following the head, flat, with a headset that shows curved
/// monitors. The numbers are not those of the PC's displays: the PC does not compare.
pub fn sample_scene() -> Scene {
    let spot = |id, yaw, pitch| Spot {
        id: DisplayId(id),
        yaw,
        pitch,
        distance: 1_400,
        width: 1_000,
        height: 560,
        turn: 0,
        lean: 0,
        bend: 0,
        flags: 0,
    };
    Scene {
        seq: 0,
        ask: 0,
        mode: scene::mode::AROUND,
        curve: scene::curve::FLAT,
        flags: scene::flags::FOLLOW | scene::flags::CURVES,
        radius: 1_400,
        tilt: 0,
        near: 350,
        far: 6_000,
        width_min: 200,
        width_max: 8_000,
        spots: vec![spot(1, -1_500, 0), spot(2, 1_500, 0)],
        pcs: vec![ScenePc {
            pc: 1,
            name: "Laptop".into(),
        }],
        others: vec![OtherSpot {
            pc: 1,
            spot: spot(1, 4_500, 1_000),
        }],
    }
}

/// What a test asks of the headset's threads, and what they found.
#[derive(Default)]
struct Shared {
    /// The arrangement it shows the PC's editor (see [`FakeHeadset::state_with_scene`]).
    arrangement: Mutex<Option<Arrangement>>,
    /// Neither reading nor sending until then, as when Wi-Fi freezes.
    stalled_until: Mutex<Option<Instant>>,
    /// Hang up as soon as a message is half way in.
    cut_mid_message: AtomicBool,
    /// Leave the PC's commands unanswered.
    silent: AtomicBool,
    /// Answer the PC's commands with this failure.
    refuse: Mutex<Option<ErrorCode>>,
    /// Bytes after the fields of its replies to commands (see
    /// [`FakeHeadset::reply_with_tail`]).
    reply_tail: Mutex<Vec<u8>>,
    /// The headset's volume, which the PC asks to change, and its steps.
    volume: Mutex<Option<(HeadsetVolume, Steps)>>,
    /// The profiles it has, which the PC renames.
    profiles: Mutex<Option<prostir_proto::state::Profiles>>,
    /// Why reading stopped.
    end: Mutex<Option<std::io::ErrorKind>>,
    pings: Mutex<Pings>,
}

impl Shared {
    fn wait_while_stalled(&self) {
        loop {
            let until = *lock(&self.stalled_until);
            match until.map(|t| t.saturating_duration_since(Instant::now())) {
                Some(left) if !left.is_zero() => std::thread::sleep(left),
                _ => return,
            }
        }
    }
}

/// Keeps the receive buffer small, so a headset that reads slowly holds the PC back
/// at once instead of after megabytes.
struct SmallReceiveBuffer;

impl SocketOptions for SmallReceiveBuffer {
    #[cfg(not(unix))]
    fn prepare(&self, _stream: &TcpStream) {}

    #[cfg(unix)]
    fn prepare(&self, stream: &TcpStream) {
        use std::os::fd::AsRawFd;
        let size: libc::c_int = 64 * 1024;
        // SAFETY: a valid socket and a c_int option value that lives through the call.
        unsafe {
            libc::setsockopt(
                stream.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_RCVBUF,
                (&raw const size).cast(),
                size_of::<libc::c_int>() as libc::socklen_t,
            );
        }
    }

    fn set_pace(&self, _stream: &TcpStream, _bytes_per_sec: u64) {}
}

/// A TCP connection to `to` from the address `from` of this machine (127.0.0.2, say),
/// which the standard library cannot make: the PC tells devices apart by address, and
/// every connection to a loopback address would come from 127.0.0.1. Linux only, where
/// the whole of 127.0.0.0/8 is this machine and the end-to-end tests run.
#[cfg(target_os = "linux")]
pub fn connect_from(from: Ipv4Addr, to: SocketAddr) -> std::io::Result<TcpStream> {
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    let SocketAddr::V4(to) = to else {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "connecting from an IPv4 address to an IPv6 one",
        ));
    };
    let at = |ip: Ipv4Addr, port: u16| libc::sockaddr_in {
        sin_family: libc::AF_INET as libc::sa_family_t,
        sin_port: port.to_be(),
        sin_addr: libc::in_addr {
            s_addr: u32::from(ip).to_be(),
        },
        sin_zero: [0; 8],
    };
    let len = size_of::<libc::sockaddr_in>() as libc::socklen_t;
    // Closed on exec, so that a PC the test starts does not keep it open.
    // SAFETY: socket takes no pointers; a negative result is an error, checked below.
    let fd = unsafe { libc::socket(libc::AF_INET, libc::SOCK_STREAM | libc::SOCK_CLOEXEC, 0) };
    if fd < 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: `fd` is a socket just made, and nothing else owns or closes it.
    let socket = unsafe { OwnedFd::from_raw_fd(fd) };
    let local = at(from, 0);
    // SAFETY: an open socket, and a sockaddr_in of `len` bytes that lives through the
    // call.
    if unsafe { libc::bind(socket.as_raw_fd(), (&raw const local).cast(), len) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    let remote = at(*to.ip(), to.port());
    // SAFETY: as for bind just above.
    if unsafe { libc::connect(socket.as_raw_fd(), (&raw const remote).cast(), len) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(TcpStream::from(socket))
}

/// Elsewhere a connection comes from the address the system picks.
#[cfg(not(target_os = "linux"))]
pub fn connect_from(_from: Ipv4Addr, _to: SocketAddr) -> std::io::Result<TcpStream> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "connecting from a chosen address needs Linux",
    ))
}

/// `CLOCK_MONOTONIC` now, in nanoseconds (the clock the fake desktop stamps sound with).
#[cfg(unix)]
fn monotonic_ns() -> u64 {
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: clock_gettime writes into the timespec it is given.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &raw mut ts) };
    ts.tv_sec as u64 * 1_000_000_000 + ts.tv_nsec as u64
}

/// No fake desktop stamps sound outside Linux: no clock to compare with.
#[cfg(not(unix))]
fn monotonic_ns() -> u64 {
    0
}

/// A connected fake headset. A reader thread takes everything the PC sends (so the
/// PC never waits on this side) and acknowledges shown frames like the Quest app;
/// [`FakeHeadset::recv`] and [`FakeHeadset::wait`] go through what it took.
pub struct FakeHeadset {
    closer: Closer,
    writer: Arc<Mutex<Box<dyn RecordSender>>>,
    shared: Arc<Shared>,
    incoming: Receiver<Arrived>,
    view: View,
    /// The number of the last request sent.
    last_req: u32,
    /// The PC's protocol version and language, from its welcome.
    pub version: u32,
    pub language: String,
    /// The PC's key, as the handshake showed it.
    pub pc_key: [u8; 32],
}

impl FakeHeadset {
    /// Waits up to `timeout` for the PC's find secret (sent right after the snapshot)
    /// and keeps it in `keys`, as the Quest app keeps it to ask for this PC.
    pub fn learn_find_secret(&mut self, keys: &mut Keys, timeout: Duration) -> Result<()> {
        self.wait(timeout, "the find secret", |v| v.find_secret.is_some())?;
        let Some(secret) = self.view.find_secret else {
            unreachable!("`wait` says it only once the secret has come");
        };
        keys.learn_find_secret(self.pc_key, secret)
    }

    /// What this fake headset says about itself in `Open`: it shows everything the
    /// Quest app shows and decodes what it decodes, worn.
    pub fn state() -> HeadsetState {
        HeadsetState {
            caps: Some(HeadsetCaps {
                features: vec![
                    caps::headset::PHYSICAL,
                    caps::headset::WINDOWS,
                    caps::headset::COMMANDS,
                    caps::headset::MIC,
                    caps::headset::VOLUME,
                    caps::headset::GAZE,
                ],
                decoders: vec![
                    Decoder {
                        codec: 0,
                        max_w: 4096,
                        max_h: 4096,
                    },
                    Decoder {
                        codec: 1,
                        max_w: 8192,
                        max_h: 4320,
                    },
                ],
                streams_max: 30,
                layers_max: 16,
                model: "prostir-testkit".into(),
                // As the Quest app says them (in `DecoderPixels`): H.264 keeps up with
                // its whole box at 60 frames a second, H.265 with 8192x1600 worth.
                pixels: vec![
                    PixelBudget {
                        codec: 0,
                        max_pixels: 4096 * 4096,
                    },
                    PixelBudget {
                        codec: 1,
                        max_pixels: 8192 * 1600,
                    },
                ],
            }),
            prefs: Some(Prefs::default()),
            presence: Some(Presence { worn: true }),
            battery: None,
            volume: Some(HeadsetVolume::new(FIRST_VOLUME, false).now()),
            up: std::iter::once((
                UpKind::Mic,
                UpState {
                    kind: UpKind::Mic,
                    switch: true,
                    permission: permission::GRANTED,
                },
            ))
            .collect(),
            // Two profiles, the second one named and in use.
            profiles: Some(prostir_proto::state::Profiles {
                list: vec![
                    prostir_proto::state::ProfileName::default(),
                    prostir_proto::state::ProfileName {
                        name: "Робота".into(),
                    },
                ],
                active: Some(1),
            }),
            scene: None,
        }
    }

    /// As [`FakeHeadset::state`], and it shows the arrangement `scene` to the PC (feature
    /// 80, the part `Scene` in `Open`), and takes the commands of the PC's editor:
    /// `Place`, `Curve` and `Radius` (and `Preset`, `Follow`, `Cinema` and `Lock`, which
    /// change the scene too), each with its `Scene` before the reply. See
    /// [`sample_scene`].
    pub fn state_with_scene(scene: Scene) -> HeadsetState {
        let mut state = Self::state();
        if let Some(caps) = state.caps.as_mut() {
            caps.features.push(caps::headset::SCENE);
        }
        state.scene = Some(Box::new(scene));
        state
    }

    /// Connects to the PC at `addr`, says hello and opens the session. A PC this
    /// headset does not know, or one that does not know this headset, is paired with
    /// the code `pairing` gives (shown by the headset, typed on the PC); without it a
    /// PC that does not know the headset is [`ConnectError::NotPaired`].
    pub fn connect(
        addr: SocketAddr,
        keys: &mut Keys,
        pairing: Option<&mut dyn FnMut() -> String>,
    ) -> Result<Self, ConnectError> {
        let app = prostir_proto::app_version(env!("CARGO_PKG_VERSION"));
        let state = Self::state();
        let how = How {
            pairing,
            ..How::new(&app, &state)
        };
        Self::open(addr, keys, how)
    }

    /// As [`FakeHeadset::connect`] from the address `from` of this machine (127.0.0.2,
    /// say), so that the PC sees it come from another device than 127.0.0.1. Linux
    /// only (see [`connect_from`]).
    pub fn connect_from(
        from: Ipv4Addr,
        addr: SocketAddr,
        keys: &mut Keys,
        pairing: Option<&mut dyn FnMut() -> String>,
    ) -> Result<Self, ConnectError> {
        let app = prostir_proto::app_version(env!("CARGO_PKG_VERSION"));
        let state = Self::state();
        let how = How {
            pairing,
            from: Some(from),
            ..How::new(&app, &state)
        };
        Self::open(addr, keys, how)
    }

    /// As [`FakeHeadset::connect`] for a trusted headset whose connection delivers the
    /// lanes in an order of their own both ways, from the welcome on, as a transport
    /// with a stream for each lane may (see `prostir_proto::link::shuffle`): the
    /// order of each lane is kept, none between lanes. The PC's messages of other
    /// lanes that come before its snapshot are taken after it.
    pub fn connect_shuffled(
        addr: SocketAddr,
        keys: &mut Keys,
        seed: u64,
    ) -> Result<Self, ConnectError> {
        let app = prostir_proto::app_version(env!("CARGO_PKG_VERSION"));
        let state = Self::state();
        let how = How {
            shuffle: Some(seed),
            ..How::new(&app, &state)
        };
        Self::open(addr, keys, how)
    }

    /// As [`FakeHeadset::connect`] for a trusted headset whose `Prefs` part in `Open`
    /// has `tail` after its fields, as a newer headset's would (see `prostir_proto`,
    /// "The tail").
    pub fn connect_with_tail(
        addr: SocketAddr,
        keys: &mut Keys,
        tail: &[u8],
    ) -> Result<Self, ConnectError> {
        let app = prostir_proto::app_version(env!("CARGO_PKG_VERSION"));
        let state = Self::state();
        let how = How {
            prefs_tail: tail,
            ..How::new(&app, &state)
        };
        Self::open(addr, keys, how)
    }

    /// As [`FakeHeadset::connect`] for a trusted headset whose app says it is `app` in
    /// its hello (another build, say).
    pub fn connect_as(addr: SocketAddr, keys: &mut Keys, app: &str) -> Result<Self, ConnectError> {
        Self::open(addr, keys, How::new(app, &Self::state()))
    }

    /// As [`FakeHeadset::connect`] for a trusted headset that says `state` about
    /// itself in `Open` (fewer capabilities, say).
    pub fn connect_saying(
        addr: SocketAddr,
        keys: &mut Keys,
        state: &HeadsetState,
    ) -> Result<Self, ConnectError> {
        let app = prostir_proto::app_version(env!("CARGO_PKG_VERSION"));
        Self::open(addr, keys, How::new(&app, state))
    }

    /// As [`FakeHeadset::connect`] for a trusted headset that reads at most
    /// `bytes_per_sec` (a slow link), with a small receive buffer.
    pub fn connect_reading_at(
        addr: SocketAddr,
        keys: &mut Keys,
        bytes_per_sec: u64,
    ) -> Result<Self, ConnectError> {
        let app = prostir_proto::app_version(env!("CARGO_PKG_VERSION"));
        let state = Self::state();
        let how = How {
            read_rate: Some(bytes_per_sec),
            ..How::new(&app, &state)
        };
        Self::open(addr, keys, how)
    }

    fn open(addr: SocketAddr, keys: &mut Keys, how: How<'_, '_>) -> Result<Self, ConnectError> {
        let How {
            mut pairing,
            read_rate,
            app,
            state,
            prefs_tail,
            shuffle: shuffled,
            from,
        } = how;
        let mut opening = state.open().map_err(|e| anyhow!("{e}"))?;
        if let ClientMsg::Open { parts } = &mut opening {
            let prefs = prefs_tag();
            for part in parts.iter_mut().filter(|p| p.tag == prefs) {
                part.body.extend_from_slice(prefs_tail);
            }
        }
        let stream = match from {
            Some(from) => connect_from(from, addr)?,
            None => TcpStream::connect_timeout(&addr, Duration::from_secs(5))?,
        };
        stream.set_read_timeout(Some(REPLY))?;
        let options: Arc<dyn SocketOptions> = match read_rate {
            Some(_) => Arc::new(SmallReceiveBuffer),
            None => Arc::new(Plain),
        };
        // A tool to test the PC with: it goes on with any PC, also one it is to pair
        // with or to be refused by, unlike the headset app.
        let Link {
            mut sender,
            mut receiver,
            closer,
            peer,
        } = NoiseTcp::connect(stream, &keys.identity, options, |_| true)?;
        // Versions first, before pairing.
        handshake::send_hello(&mut *sender, app)?;
        let (version, language) = match handshake::read_answer(&mut *receiver)? {
            Answer::Welcome { version, language } => (version, language),
            Answer::Incompatible { protocol, app } => {
                return Err(ConnectError::Incompatible { protocol, app });
            }
        };
        // Packets from here on: lanes to shuffle.
        if let Some(seed) = shuffled {
            (sender, receiver) = crate::shuffled(sender, receiver, seed, REPLY)?;
        }
        let mut packets = HostMsg::assembler();
        let mut ends = Ends {
            rx: &mut *receiver,
            tx: &mut *sender,
            packets: &mut packets,
        };
        let (pc, early) = open(&mut ends, keys, &peer, addr, &mut pairing, &opening)?;
        receiver.set_idle_limit(Some(SILENCE));
        let writer = Arc::new(Mutex::new(sender));
        let shared = Arc::new(Shared::default());
        lock(&shared.profiles).clone_from(&state.profiles);
        *lock(&shared.arrangement) = state
            .scene
            .as_deref()
            .filter(|_| {
                state
                    .caps
                    .as_ref()
                    .is_some_and(|c| c.features.contains(&caps::headset::SCENE))
            })
            .cloned()
            .map(Arrangement::new);
        if let Some(v) = state.volume {
            *lock(&shared.volume) = Some((
                HeadsetVolume::new(v.level, v.muted),
                Steps::new(VOLUME_STEPS),
            ));
        }
        let incoming = spawn_reader(
            Reading {
                receiver,
                packets,
                early,
            },
            Arc::clone(&writer),
            Arc::clone(&shared),
            closer.clone(),
            read_rate,
        )?;
        spawn_pinger(Arc::clone(&writer), Arc::clone(&shared))?;
        let listed = pc
            .displays
            .iter()
            .flat_map(prostir_proto::state::Displays::ids)
            .collect();
        Ok(Self {
            closer,
            writer,
            shared,
            incoming,
            view: {
                let mut view = View {
                    pc,
                    listed,
                    shuffled: shuffled.is_some(),
                    ..View::default()
                };
                if let Some(displays) = view.pc.displays.clone() {
                    view.note_displays(&displays);
                }
                view
            },
            last_req: 0,
            version,
            language,
            pc_key: peer.key,
        })
    }

    /// Sends request `asked`, numbered after the last one: its number.
    pub fn request(&mut self, asked: Request) -> Result<ReqId> {
        self.last_req += 1;
        let req = ReqId(self.last_req);
        self.send(&ClientMsg::request(req, asked))?;
        Ok(req)
    }

    /// Takes what the PC sends until it answers request `req`, for up to `timeout`.
    pub fn reply(&mut self, req: ReqId, timeout: Duration) -> Result<Outcome> {
        self.wait(timeout, &format!("the reply to request {}", req.0), |v| {
            v.replies.contains_key(&req)
        })?;
        Ok(self.view.replies[&req].clone())
    }

    /// Sends request `asked` and waits for its reply.
    pub fn ask(&mut self, asked: Request) -> Result<Outcome> {
        let req = self.request(asked)?;
        self.reply(req, REPLY)
    }

    /// Sends `msg` to the PC.
    pub fn send(&mut self, msg: &ClientMsg) -> Result<()> {
        send(&mut **lock(&self.writer), msg.clone())?;
        Ok(())
    }

    /// Sends `msg` with `tail` after its fields, as a newer headset would send a
    /// message with fields this build does not know (see `prostir_proto`, "The tail"),
    /// in the lane `msg` goes in.
    pub fn send_with_tail(&mut self, msg: &ClientMsg, tail: &[u8]) -> Result<()> {
        send_with_tail(&mut **lock(&self.writer), msg, tail)?;
        Ok(())
    }

    /// Goes to sleep as the Quest app does (the power button): not worn, then asleep.
    pub fn sleep(&mut self) -> Result<()> {
        self.send(&ClientMsg::Presence {
            part: Presence { worn: false },
        })?;
        self.send(&ClientMsg::Asleep)
    }

    /// What the PC said so far in this session.
    pub fn view(&self) -> &View {
        &self.view
    }

    /// The next message from the PC, within `timeout`. `None`: nothing came in time.
    /// Once the PC closed the connection, an error.
    pub fn recv(&mut self, timeout: Duration) -> Result<Option<HostMsg>> {
        match self.incoming.recv_timeout(timeout) {
            Ok(arrived) => {
                self.view.apply(&arrived);
                Ok(Some(arrived.msg))
            }
            Err(RecvTimeoutError::Timeout) => Ok(None),
            Err(RecvTimeoutError::Disconnected) => {
                self.view.closed = true;
                self.view.end = *lock(&self.shared.end);
                bail!("the PC closed the connection")
            }
        }
    }

    /// Takes what the PC sends until `done` holds for the view, for up to `timeout`.
    /// The error says `what` was awaited and what the headset saw.
    pub fn wait(
        &mut self,
        timeout: Duration,
        what: &str,
        done: impl Fn(&View) -> bool,
    ) -> Result<()> {
        let until = Instant::now() + timeout;
        while !done(&self.view) {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                bail!(
                    "no {what} within {timeout:?}; the headset saw {:#?}",
                    self.view
                );
            }
            self.recv(left)
                .with_context(|| format!("waiting for {what}; saw {:#?}", self.view))?;
        }
        Ok(())
    }

    /// Takes what the PC sends for `time` (the session must stay open).
    pub fn take_for(&mut self, time: Duration) -> Result<()> {
        let until = Instant::now() + time;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(());
            }
            self.recv(left)?;
        }
    }

    /// Waits up to `timeout` for the PC to close the connection.
    pub fn wait_closed(&mut self, timeout: Duration) -> Result<()> {
        let until = Instant::now() + timeout;
        while !self.view.closed {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                bail!("the PC kept the connection open for {timeout:?}");
            }
            let _ = self.recv(left);
        }
        Ok(())
    }

    /// Counts start again from here: frames, sound, ended streams, errors and notices.
    /// What the headset knows stays: the streams, the PC's state.
    pub fn reset_counts(&mut self) {
        let v = &mut self.view;
        for s in v.streams.values_mut() {
            (s.frames, s.keyframes, s.bad_keyframes, s.bytes) = (0, 0, 0, 0);
            (s.keyframe_bytes, s.keyframe_max) = (0, 0);
        }
        v.ended.clear();
        v.removed.clear();
        v.arrivals.clear();
        v.errors.clear();
        v.notices.clear();
        v.pings = 0;
        v.round_trips.clear();
        v.audio_bytes = 0;
        v.sound_between_fragments = 0;
        v.sound_delays.clear();
        v.sound_gaps.restart();
        v.messages = 0;
    }

    /// Neither reads nor sends for `time` from now, as when its Wi-Fi freezes.
    pub fn stall(&self, time: Duration) {
        *lock(&self.shared.stalled_until) = Some(Instant::now() + time);
    }

    /// The volume buttons of the headset: its own change, told to the PC.
    pub fn press_volume(&mut self, level: u8) -> Result<()> {
        let changed = lock(&self.shared.volume)
            .as_mut()
            .and_then(|(v, _)| v.changed_here(level, false));
        if let Some(part) = changed {
            self.send(&ClientMsg::Volume { part })?;
        }
        Ok(())
    }

    /// The headset's volume now.
    pub fn volume(&self) -> Option<u8> {
        lock(&self.shared.volume)
            .as_ref()
            .map(|(v, _)| v.now().level)
    }

    /// The headset's system volume has `steps` above silence from now on
    /// ([`VOLUME_STEPS`] until then).
    pub fn set_volume_steps(&self, steps: u8) {
        if let Some((_, s)) = lock(&self.shared.volume).as_mut() {
            *s = Steps::new(steps);
        }
    }

    /// Streams `slices` of 10 ms of silence as the microphone: its start, the slices,
    /// its end.
    pub fn send_mic(&mut self, slices: usize) -> Result<()> {
        let rate = prostir_proto::AUDIO_RATE;
        self.send(&ClientMsg::UpStart {
            up: 0,
            kind: UpKind::Mic,
            format: UpFormat::Pcm16 { rate, channels: 1 },
        })?;
        for seq in 0..slices as u32 {
            let data = vec![0; (rate / 100 * 2) as usize];
            let at = u64::from(seq) * u64::from(rate / 100);
            self.send(&ClientMsg::Up {
                up: 0,
                seq,
                at,
                data,
            })?;
        }
        self.send(&ClientMsg::UpEnd { up: 0 })
    }

    /// Answers the PC's commands with `code` from now on (a profile it does not have,
    /// say).
    pub fn refuse_commands(&self, code: ErrorCode) {
        *lock(&self.shared.refuse) = Some(code);
    }

    /// Answers the PC's commands with `tail` after the reply's fields from now on, as a
    /// newer headset would (see `prostir_proto`, "The tail").
    pub fn reply_with_tail(&self, tail: &[u8]) {
        tail.clone_into(&mut lock(&self.shared.reply_tail));
    }

    /// Leaves the PC's commands unanswered from now on, as a headset that hangs would.
    pub fn stop_answering(&self) {
        self.shared.silent.store(true, Ordering::Relaxed);
    }

    /// Hangs up as soon as the next message is half way in (a frame, mostly).
    pub fn cut_mid_message(&self) {
        self.shared.cut_mid_message.store(true, Ordering::Relaxed);
    }

    /// Sends `record` as it is, a broken packet say, in the lane it names.
    pub fn send_record(&self, record: &[u8]) -> Result<()> {
        let lane = record.get(1).copied().unwrap_or(lane::CONTROL);
        lock(&self.writer).send(lane, Class::Reliable, &[record])?;
        Ok(())
    }

    /// The arrangement the headset keeps now, with what the PC's editor changed in it
    /// (see [`FakeHeadset::state_with_scene`]); `None` for a headset that shows none.
    pub fn scene(&self) -> Option<Scene> {
        let kept = lock(&self.shared.arrangement);
        kept.as_ref().map(|a| a.scene.clone())
    }

    /// A hand in the headset moves monitor `id` of PC `pc` (0: the PC this headset is
    /// connected to) to `yaw`, `pitch` (hundredths of a degree) and lets go: the headset
    /// says it in a `Scene` of its own, and a `Place` of the PC that went by an earlier
    /// `Scene` for this monitor is `STALE` from then on.
    pub fn move_in_headset(&mut self, pc: u8, id: DisplayId, yaw: i32, pitch: i32) -> Result<()> {
        let part = self.change_scene(pc, id, |a, spot| {
            spot.yaw = yaw;
            spot.pitch = pitch;
            a.moved.insert((pc, id.0), a.scene.seq + 1);
        })?;
        self.send(&ClientMsg::Scene { part })
    }

    /// A hand in the headset takes monitor `id` of PC `pc` (`held`) or lets it go
    /// where it is; while one is held, the `Scene` says so (more are coming), and the
    /// monitor is `BUSY` for the PC.
    pub fn hold(&mut self, pc: u8, id: DisplayId, held: bool) -> Result<()> {
        let part = self.change_scene(pc, id, |a, spot| {
            if held {
                spot.flags |= scene::spot::HELD;
            } else {
                spot.flags &= !scene::spot::HELD;
            }
            a.moved.insert((pc, id.0), a.scene.seq + 1);
        })?;
        self.send(&ClientMsg::Scene { part })
    }

    /// Changes monitor `id` of PC `pc` with `change` as the headset itself does (not
    /// for a command of the PC): its next `Scene`.
    fn change_scene(
        &self,
        pc: u8,
        id: DisplayId,
        change: impl FnOnce(&mut Arrangement, &mut Spot),
    ) -> Result<Scene> {
        let mut kept = lock(&self.shared.arrangement);
        let Some(a) = kept.as_mut() else {
            bail!("this fake headset shows no arrangement");
        };
        let Some(mut spot) = a.spot_mut(pc, id).map(|s| *s) else {
            bail!("no monitor {id} of PC {pc} in the arrangement");
        };
        change(a, &mut spot);
        let Some(place) = a.spot_mut(pc, id) else {
            bail!("monitor {id} of PC {pc} left the arrangement while it was being changed");
        };
        *place = spot;
        // A hand moves a monitor while any is in one.
        let moving = a.held();
        a.set_flag(scene::flags::MOVING, moving);
        Ok(a.next(0))
    }

    /// Hangs up, as a headset that lost the network would.
    pub fn disconnect(self) {
        self.closer.close();
    }

    /// Leaves as the Quest app does: a goodbye saying `reason`, nothing after it, and
    /// the connection closed once the PC closed it (or after `GOODBYE_WAIT`).
    pub fn leave(mut self, reason: prostir_proto::HeadsetGoodbye) -> Result<()> {
        {
            let mut w = lock(&self.writer);
            send(
                &mut **w,
                ClientMsg::Goodbye {
                    reason: reason.code(),
                },
            )?;
            match w.finish() {
                // The PC closed the connection on the goodbye already.
                Err(e) if e.kind() == std::io::ErrorKind::NotConnected => {}
                finished => finished?,
            }
        }
        self.wait_closed(GOODBYE_WAIT)
    }
}

impl Drop for FakeHeadset {
    fn drop(&mut self) {
        self.closer.close();
    }
}

/// Sends `msg` whole in its lane and class.
fn send(tx: &mut dyn RecordSender, msg: ClientMsg) -> std::io::Result<()> {
    let (lane, class) = (lane_of(&msg), class_of(&msg));
    packet::send_whole(tx, lane, class, msg.encode()?, FRAGMENT)
}

/// Sends `msg` whole with `tail` after its fields, in the lane it goes in.
fn send_with_tail(tx: &mut dyn RecordSender, msg: &ClientMsg, tail: &[u8]) -> std::io::Result<()> {
    let mut bytes = Vec::new();
    msg.write(&mut bytes)?;
    bytes.extend_from_slice(tail);
    let longer = packet::Encoded::new(bytes[0], &[], bytes.split_off(5))?;
    packet::send_whole(tx, lane_of(msg), class_of(msg), longer, FRAGMENT)
}

/// The lane `msg` goes in, as the headset app has it: up streams and the frames shown
/// in the sound lane, everything else in the control one.
fn lane_of(msg: &ClientMsg) -> u8 {
    match msg {
        ClientMsg::UpStart { .. }
        | ClientMsg::Up { .. }
        | ClientMsg::UpEnd { .. }
        | ClientMsg::FrameShown { .. } => lane::SOUND,
        _ => lane::CONTROL,
    }
}

/// What `msg` may go through on the way, as the headset app says it.
fn class_of(msg: &ClientMsg) -> Class {
    match msg {
        ClientMsg::Up { .. } => Class::Droppable,
        ClientMsg::FrameShown { id, .. } => Class::Latest(id.0),
        _ => Class::Reliable,
    }
}

/// How a fake headset connects, apart from where to and with which keys.
struct How<'a, 'p> {
    /// Pairs with the code this gives where the PC does not know the headset.
    pairing: Option<&'p mut dyn FnMut() -> String>,
    /// Reads at most this many bytes a second.
    read_rate: Option<u64>,
    /// The app version its hello says.
    app: &'a str,
    /// What it says about itself in `Open`.
    state: &'a HeadsetState,
    /// Bytes after the fields of its `Prefs` in `Open`.
    prefs_tail: &'a [u8],
    /// The seed of the lanes' order, when they are shuffled.
    shuffle: Option<u64>,
    /// The address of this machine it connects from, if not the one the system picks.
    from: Option<Ipv4Addr>,
}

impl<'a> How<'a, '_> {
    fn new(app: &'a str, state: &'a HeadsetState) -> Self {
        Self {
            pairing: None,
            read_rate: None,
            app,
            state,
            prefs_tail: &[],
            shuffle: None,
            from: None,
        }
    }
}

/// The two halves of a connection before the session, and the PC's packets put
/// together so far.
struct Ends<'a> {
    rx: &'a mut dyn RecordReceiver,
    tx: &'a mut dyn RecordSender,
    packets: &'a mut Assembler,
}

impl Ends<'_> {
    fn send(&mut self, msg: ClientMsg) -> std::io::Result<()> {
        send(self.tx, msg)
    }

    fn recv(&mut self) -> std::io::Result<HostMsg> {
        HostMsg::recv(self.rx, self.packets)
    }
}

/// The tag of the `Prefs` part, as the protocol gives it.
fn prefs_tag() -> u8 {
    ClientMsg::Prefs {
        part: Prefs::default(),
    }
    .to_part()
    .and_then(Result::ok)
    .map_or_else(
        || unreachable!("Prefs is a part of the headset's state"),
        |part| part.tag,
    )
}

/// After the versions, pairs if asked to and possible, and opens the session with
/// `open` (the headset's state): the PC's state (its snapshot), and the messages of
/// its streams and sound that came before it. The PC sends those after the snapshot,
/// but in lanes of their own, which may overtake the control lane: they are taken
/// once the snapshot is, as the headset app takes them.
fn open(
    ends: &mut Ends<'_>,
    keys: &mut Keys,
    peer: &PeerInfo,
    addr: SocketAddr,
    pairing: &mut Option<&mut dyn FnMut() -> String>,
    open: &ClientMsg,
) -> Result<(PcState, Vec<HostMsg>), ConnectError> {
    if !keys.trusted.contains(&peer.key)
        && let Some(code) = pairing.as_mut()
    {
        pair(ends, &keys.identity, peer, &code())?;
        keys.trusted.add(peer.key, &addr.to_string())?;
    }
    ends.send(open.clone())?;
    // The PC is trusted from here: its snapshot may be as big as it needs.
    ends.packets.set_limits(HostMsg::limits(true));
    let mut refused = None;
    let mut early = Vec::new();
    loop {
        let msg = match ends.recv() {
            Ok(msg) => msg,
            // Said why, then closed the connection.
            Err(e) => {
                return Err(match refused {
                    Some(why) => ConnectError::Refused(why),
                    None => e.into(),
                });
            }
        };
        match msg {
            HostMsg::Snapshot { parts } => {
                let pc = PcState::from_snapshot(&parts).map_err(|e| anyhow!("snapshot: {e}"))?;
                return Ok((pc, early));
            }
            HostMsg::StreamStart { .. }
            | HostMsg::Frame { .. }
            | HostMsg::StreamEnd { .. }
            | HostMsg::Audio { .. } => early.push(msg),
            HostMsg::Error { text } => refused = Some(text),
            HostMsg::PairingRequired => {
                let Some(code) = pairing.as_mut() else {
                    return Err(ConnectError::NotPaired);
                };
                ends.packets.set_limits(HostMsg::limits(false));
                pair(ends, &keys.identity, peer, &code())?;
                keys.trusted.add(peer.key, &addr.to_string())?;
                ends.send(open.clone())?;
                ends.packets.set_limits(HostMsg::limits(true));
            }
            other => return Err(anyhow!("unexpected {other:?} before the snapshot").into()),
        }
    }
}

/// What the reader reads: the PC's messages that came before the snapshot, then the
/// connection.
struct Reading {
    receiver: Box<dyn RecordReceiver>,
    packets: Assembler,
    early: Vec<HostMsg>,
}

/// Reads everything the PC sends on a thread of its own, acknowledging frames as
/// shown (at most every [`ACK_EVERY`] per stream). The channel closes with the
/// connection.
fn spawn_reader(
    reading: Reading,
    writer: Arc<Mutex<Box<dyn RecordSender>>>,
    shared: Arc<Shared>,
    closer: Closer,
    read_rate: Option<u64>,
) -> std::io::Result<Receiver<Arrived>> {
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("fake-headset".into())
        .spawn(move || {
            // However reading stops, the connection closes with it, as in the Quest app.
            struct Close(Closer);
            impl Drop for Close {
                fn drop(&mut self) {
                    self.0.close();
                }
            }
            let _close = Close(closer.clone());
            let mut acked: BTreeMap<DisplayId, Instant> = BTreeMap::new();
            // Bytes read but not yet waited for, when reading at a set rate.
            let mut unpaid = 0u64;
            let Reading {
                mut receiver,
                mut packets,
                early,
            } = reading;
            let mut early = early.into_iter();
            loop {
                let (msg, between_fragments) = if let Some(msg) = early.next() {
                    (msg, false)
                } else {
                    shared.wait_while_stalled();
                    let record = match receiver.recv() {
                        Ok(record) => record,
                        Err(e) => {
                            *lock(&shared.end) = Some(e.kind());
                            return;
                        }
                    };
                    if let Some(rate) = read_rate {
                        unpaid += record.len() as u64;
                        let owed = Duration::from_secs_f64(unpaid as f64 / rate as f64);
                        if owed >= Duration::from_millis(2) {
                            std::thread::sleep(owed);
                            unpaid = 0;
                        }
                    }
                    let complete = match packets.push(record) {
                        Ok(complete) => complete,
                        Err(e) => {
                            *lock(&shared.end) = Some(std::io::Error::from(e).kind());
                            return;
                        }
                    };
                    let Some(m) = complete else {
                        // Half a message in: hang up now if asked to.
                        if shared.cut_mid_message.load(Ordering::Relaxed) {
                            *lock(&shared.end) = Some(std::io::ErrorKind::ConnectionAborted);
                            return;
                        }
                        continue;
                    };
                    let between_fragments = packets.assembling() > 0;
                    let msg = match HostMsg::from_message(m) {
                        Ok(Some(msg)) => msg,
                        Ok(None) => continue,
                        Err(e) => {
                            *lock(&shared.end) = Some(e.kind());
                            return;
                        }
                    };
                    (msg, between_fragments)
                };
                let (at, monotonic_ns) = (Instant::now(), monotonic_ns());
                let mut round_trip = None;
                match &msg {
                    // Answered at once, from here, as the Quest app does.
                    HostMsg::Ping { seq } => {
                        let pong = ClientMsg::Pong { seq: *seq };
                        let _ = send(&mut **lock(&writer), pong);
                    }
                    HostMsg::Pong { seq } => {
                        round_trip = lock(&shared.pings).pong(*seq, at);
                    }
                    // Takes the PC's level as the headset app does (to its next step
                    // the way the slider moved), unless its own change crossed it.
                    HostMsg::VolumeAsk { asked } => {
                        let answer = lock(&shared.volume).as_mut().map(|(v, s)| {
                            let level = v.now().level;
                            v.asked(asked, |to, muted| (s.take(level, to, at), muted))
                        });
                        if let Some(part) = answer {
                            let _ = send(&mut **lock(&writer), ClientMsg::Volume { part });
                        }
                    }
                    // Done, as far as a fake headset does anything; a kind it does not
                    // know is unsupported, as the Quest app answers it.
                    HostMsg::Command { req, asked } if !shared.silent.load(Ordering::Relaxed) => {
                        let refused = *lock(&shared.refuse);
                        let outcome = match asked {
                            Asked::Known(_) if let Some(code) = refused => {
                                Outcome::failed(code, "refused by the fake headset")
                            }
                            // The arrangement's commands: the scene first, then the reply.
                            Asked::Known(command) => {
                                let done = lock(&shared.arrangement)
                                    .as_mut()
                                    .and_then(|a| a.command(*req, command));
                                match done {
                                    Some((outcome, scene)) => {
                                        if let Some(part) = scene {
                                            let msg = ClientMsg::Scene { part };
                                            let _ = send(&mut **lock(&writer), msg);
                                        }
                                        outcome
                                    }
                                    None => Outcome::Done,
                                }
                            }
                            Asked::Unknown { .. } => Outcome::failed(ErrorCode::UNSUPPORTED, ""),
                        };
                        // "No limits" changes its preferences, which it says first, as
                        // the Quest app does.
                        if let (Asked::Known(Command::NoLimits { on }), Outcome::Done) =
                            (asked, &outcome)
                        {
                            let part = Prefs {
                                no_limits: *on,
                                ..Prefs::default()
                            };
                            let _ = send(&mut **lock(&writer), ClientMsg::Prefs { part });
                        }
                        // A profile named anew (by its number), said before the answer.
                        let renamed = match (asked, &outcome) {
                            (
                                Asked::Known(Command::RenameProfile { profile, name }),
                                Outcome::Done,
                            ) => {
                                let mut profiles = lock(&shared.profiles);
                                profile
                                    .parse::<usize>()
                                    .ok()
                                    .and_then(|n| {
                                        profiles.as_mut()?.list.get_mut(n.checked_sub(1)?)
                                    })
                                    .map(|p| name.trim().clone_into(&mut p.name))
                                    .and_then(|()| profiles.clone())
                            }
                            _ => None,
                        };
                        let outcome = match (asked, renamed) {
                            (_, Some(part)) => {
                                let _ = send(&mut **lock(&writer), ClientMsg::Profiles { part });
                                outcome
                            }
                            (Asked::Known(Command::RenameProfile { profile, .. }), None)
                                if outcome == Outcome::Done =>
                            {
                                Outcome::failed(ErrorCode::NO_SUCH_PROFILE, profile)
                            }
                            _ => outcome,
                        };
                        let reply = ClientMsg::Reply { req: *req, outcome };
                        let tail = lock(&shared.reply_tail).clone();
                        let _ = send_with_tail(&mut **lock(&writer), &reply, &tail);
                    }
                    _ => {}
                }
                if let HostMsg::Frame {
                    id,
                    generation,
                    seq,
                    ..
                } = &msg
                    && acked.get(id).is_none_or(|t| t.elapsed() >= ACK_EVERY)
                {
                    acked.insert(*id, Instant::now());
                    let shown = ClientMsg::FrameShown {
                        id: *id,
                        generation: *generation,
                        seq: *seq,
                    };
                    let _ = send(&mut **lock(&writer), shown);
                }
                let arrived = Arrived {
                    msg,
                    at,
                    monotonic_ns,
                    round_trip,
                    between_fragments,
                };
                if tx.send(arrived).is_err() {
                    return;
                }
            }
        })?;
    Ok(rx)
}

/// Pings the PC every [`PING_EVERY`] (but not while stalled) until the connection
/// closes.
fn spawn_pinger(
    writer: Arc<Mutex<Box<dyn RecordSender>>>,
    shared: Arc<Shared>,
) -> std::io::Result<()> {
    std::thread::Builder::new()
        .name("fake-headset-ping".into())
        .spawn(move || {
            loop {
                std::thread::sleep(PING_EVERY);
                shared.wait_while_stalled();
                let seq = lock(&shared.pings).ping(Instant::now());
                if send(&mut **lock(&writer), ClientMsg::Ping { seq }).is_err() {
                    return;
                }
            }
        })?;
    Ok(())
}

/// Pairs with the code this headset shows (the person at the PC types it), waiting
/// for the PC's answers as long as a person may take.
fn pair(
    ends: &mut Ends<'_>,
    identity: &Identity,
    peer: &PeerInfo,
    code: &str,
) -> Result<(), ConnectError> {
    ends.rx.set_idle_limit(Some(PAIRING));
    let paired = exchange_codes(ends, identity, peer, code);
    ends.rx.set_idle_limit(Some(REPLY));
    paired
}

fn exchange_codes(
    ends: &mut Ends<'_>,
    identity: &Identity,
    peer: &PeerInfo,
    code: &str,
) -> Result<(), ConnectError> {
    ends.send(ClientMsg::PairBegin {
        headset_shows: true,
        name: "prostir-testkit".into(),
    })?;
    let (pairing, msg) = Pairing::start(code);
    ends.send(ClientMsg::PairMsg { msg })?;
    let mut said = String::new();
    let theirs = loop {
        match ends.recv()? {
            HostMsg::PairMsg { msg } => break msg,
            HostMsg::PairResult { .. } => {
                return Err(ConnectError::PairingFailed(format!(
                    "the PC gave up: {said}"
                )));
            }
            HostMsg::Error { text } => said = text,
            other => return Err(anyhow!("unexpected {other:?} while pairing").into()),
        }
    };
    let key = pairing.finish(&theirs)?;
    ends.send(ClientMsg::PairConfirm {
        tag: confirmation(&key, "headset", peer, &identity.public),
    })?;
    match ends.recv()? {
        HostMsg::PairResult { tag: Some(tag), .. }
            if tags_match(&tag, &confirmation(&key, "pc", peer, &identity.public)) =>
        {
            Ok(())
        }
        HostMsg::PairResult { .. } => Err(ConnectError::PairingFailed(
            "the codes did not match".into(),
        )),
        other => Err(anyhow!("unexpected {other:?} after pairing").into()),
    }
}

#[cfg(test)]
mod tests {
    use prostir_proto::state::{DisplayKind, Displays, Mode};

    use super::*;

    fn arrived(msg: HostMsg) -> Arrived {
        Arrived {
            msg,
            at: Instant::now(),
            monotonic_ns: 0,
            round_trip: None,
            between_fragments: false,
        }
    }

    fn listing(ids: &[u32]) -> HostMsg {
        let displays = ids
            .iter()
            .map(|&id| Display {
                id: DisplayId(id),
                kind: DisplayKind::Virtual,
                name: format!("Prostir-{id}"),
                mode: Mode::new(640, 360),
                desk: None,
                state: DisplayState::Running,
            })
            .collect();
        HostMsg::Displays {
            part: Displays {
                displays,
                primary: None,
                arranged: 0,
            },
        }
    }

    fn start(id: u32, generation: u32) -> HostMsg {
        HostMsg::StreamStart {
            id: DisplayId(id),
            generation: Gen(generation),
            w: 640,
            h: 360,
            codec: Codec::H264,
        }
    }

    /// A start queued while its display was listed may come after the `Displays` that
    /// removed it (lanes are not ordered with each other); one for a display never
    /// listed is the PC's bug.
    #[test]
    fn only_a_display_never_listed_breaks_a_start() {
        let mut view = View::default();
        for msg in [listing(&[0, 5]), listing(&[0]), start(5, 1)] {
            view.apply(&arrived(msg));
        }
        assert!(view.broken.is_empty(), "{:?}", view.broken);
        assert_eq!(view.streams[&DisplayId(5)].name, "Prostir-5");
        view.apply(&arrived(start(7, 2)));
        assert_eq!(view.broken, ["display 7 started before it was listed"]);
    }
}
