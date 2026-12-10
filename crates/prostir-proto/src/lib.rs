//! Wire protocol between the PC host and the headset client.
//!
//! The client connects over TCP (USB via `adb reverse`, or Wi-Fi after asking which
//! PCs are there, see [`discovery`]), and both
//! sides run an encrypted handshake ([`link::tcp`]); who trusts whom is [`secure`].
//! After it every message is framed as `[tag: u8][len: u32 LE][payload: len bytes]`,
//! and travels in [`packet`]s after the version handshake ([`handshake`]). A payload
//! is the message's fields encoded as [`wire`] describes. A message with a tag a
//! reader does not know is skipped, so a newer peer can add messages without a new
//! protocol version.
//!
//! # The tail
//!
//! A reader reads the fields it knows in order, each as strictly as ever; the bytes
//! after the last one it knows (one or more) are the message's *tail*, fields of a
//! newer peer, which it skips: the message is read. So a newer version may add fields
//! at the end of a message (its late fields, see [`wire`]) where an older one does
//! what it did without them. Where the tail is:
//!
//! * a part (`Displays`, `Prefs`, ...) on its own: the end of the payload; inside
//!   `Snapshot` or `Open`: the end of the part's body, which has a length; and after
//!   the list of parts, for `Snapshot` and `Open` themselves;
//! * [`ClientMsg::Request`], [`HostMsg::Command`] of a known kind: after the kind's
//!   fields (the envelope runs to the end of the message); of an unknown kind
//!   everything after the kind is skipped as before;
//! * a reply: after the fields of its [`request::Outcome`]; any other message: the end
//!   of the payload.
//!
//! Inside values without a length (an item of a list, the fields of an enum's
//! variant, an `Option`'s value) nothing may be added: bytes there make what follows
//! misread, possibly silently, so a new field of a list's item comes as a new part
//! beside it; only a framed item (see [`wire`]: `Spot`, `ScenePc`), which has its
//! length in front, takes a tail of its own. Messages whose last
//! field runs to the end of the payload (the frozen four, [`HostMsg::Frame`],
//! [`HostMsg::Audio`], [`ClientMsg::Up`], [`HostMsg::CursorShape`]) have no tail: more
//! bytes are more data. The tail counts toward the size limit of the message and
//! nowhere else; a reader does nothing with it but say once in a session for each tag,
//! at `debug`, how long it was. A writer writes its fields and nothing more.
//!
//! # The version handshake (frozen)
//!
//! The headset's first message is [`ClientMsg::Hello`], before anything else (pairing
//! too). The PC answers with [`HostMsg::Welcome`] when the versions fit, or with
//! [`HostMsg::Error`] and [`HostMsg::Incompatible`] when they do not, and then closes
//! the connection. These four messages keep the bytes they had in protocol 1 in every
//! version, so any two versions can tell the user which side to update: the fixed
//! fields, then a UTF-8 text running to the end of the payload. They must never
//! change; what a new version needs goes into other messages.
//!
//! Only the media messages ([`HostMsg::Frame`], [`HostMsg::Audio`], [`ClientMsg::Up`],
//! [`HostMsg::CursorShape`]) end in bytes running to the end of the payload too. The
//! first three are read and written by hand, so their data is never copied on the way.
//!
//! # State, requests and replies
//!
//! Each side tells the other its state in parts ([`state`]): a message of its own for
//! each change, always the whole part, and all of them at once at the start of a
//! session, in [`ClientMsg::Open`] and [`HostMsg::Snapshot`] (see [`state::PcState`]).
//! What the headset asks the PC to change goes in [`ClientMsg::Request`], answered by
//! exactly one [`HostMsg::Reply`] ([`request`]); the parts it changed come before it.

// Everything here parses data from the network: no unsafe code at all, and no index
// or slice that can panic (`get`, `split_at_checked` and the like instead), so no bytes
// a peer sends can panic a reader (the fuzz targets in `fuzz/` look for any that
// would). The tests index freely.
#![forbid(unsafe_code)]
#![cfg_attr(not(test), warn(clippy::indexing_slicing))]
// No `unwrap` or `expect` outside tests (a panic is `unreachable!` or `assert!` with a
// message, a poisoned lock is recovered by `sync::lock`), and a clone of an `Arc` or
// `Rc` is written `Arc::clone(&x)`. Tests are exempt through `clippy.toml`.
#![warn(clippy::unwrap_used, clippy::expect_used, clippy::clone_on_ref_ptr)]

pub mod discovery;
pub mod handshake;
pub mod input;
pub mod link;
pub mod packet;
pub mod request;
pub mod secure;
pub mod state;
pub mod stats;
pub mod timecode;
pub mod volume;
pub mod wire;

mod random;
mod sync;

use std::io::{self, Read, Write};

use input::{Button, TouchPhase};
use link::RecordReceiver;
use packet::{Assembler, Encoded, Limits, Message};
use request::{Asked, Command, Outcome, Request};
use state::{
    Access, Battery, DecoderPixels, DisplayId, Displays, Encoding, ErrorCode, Focus, Gen,
    HeadsetCaps, HostCaps, MAX_DETAIL, MAX_DISPLAYS, MAX_GROWING, Part, PcInfo, Prefs, Presence,
    Profiles, ReqId, Row, Scene, Sound, SoundFrom, UpFormat, UpKind, UpState, UpWanted, Volume,
    VolumeAsk,
};
use wire::{Reader, Wire, WireError, wire_enum};

pub const TCP_PORT: u16 = 47830;
pub const DISCOVERY_PORT: u16 = 47831;
/// Newest protocol this build speaks. Messages added later are skipped by older peers,
/// so a new optional message does not need a new version.
pub const PROTOCOL_VERSION: u32 = 2;
/// Oldest peer protocol this build can still talk to. Raise it only for a change an
/// older peer cannot just skip.
pub const MIN_PROTOCOL: u32 = 2;

/// Whether a peer that speaks `version` and still understands down to `min` can talk
/// to this build.
pub fn compatible(version: u32, min: u32) -> bool {
    version >= MIN_PROTOCOL && min <= PROTOCOL_VERSION
}

/// The revision of the messages on a development branch, raised with every change of
/// them there that an older development build cannot skip (a message it knows read
/// differently; a new message it skips is not one), and with every change of how
/// records are encrypted (7: keys change every [`link::tcp::REKEY_EVERY`] records; 10:
/// the hybrid handshake with ML-KEM-768).
/// Two development builds both say [`PROTOCOL_VERSION`] but may read different
/// messages: the revision in their app versions ([`app_version`]) lets the PC turn a
/// build of another revision away with a clear word instead of a session that fails to
/// parse. `None` in released builds, where the protocol version alone decides.
pub const PROTO_REVISION: Option<u32> = Some(11);

/// What a development build says after its revision when its keys change every 64
/// records (feature `rekey-often`, for the end-to-end tests): `r64`, so that it and
/// any other build turn each other away at `Hello` instead of failing to decrypt at
/// the 64th record. Nothing in every other build.
const REKEY_MARK: &str = if cfg!(feature = "rekey-often") {
    "r64"
} else {
    ""
};

/// The app version this build says in the handshake: `base` (the crate version), with
/// `-dev+pN` on a development branch (see [`PROTO_REVISION`]), and `r64` after it in a
/// build whose keys change often (see `REKEY_MARK`).
pub fn app_version(base: &str) -> String {
    match PROTO_REVISION {
        Some(n) => format!("{base}-dev+p{n}{REKEY_MARK}"),
        None => base.to_owned(),
    }
}

/// A development build's revision and what follows it (`0.2.0-dev+p7r64` gives 7 and
/// `r64`); `None` for a released build.
fn tag_of(app: &str) -> Option<(u32, &str)> {
    let tag = app.rsplit_once("+p")?.1;
    let digits = tag.find(|c: char| !c.is_ascii_digit()).unwrap_or(tag.len());
    let (number, rest) = tag.split_at_checked(digits)?;
    Some((number.parse().ok()?, rest))
}

/// The message revision a peer's app version carries (`0.2.0-dev+p5` gives 5); `None`
/// for a released build.
pub fn revision_of(app: &str) -> Option<u32> {
    tag_of(app).map(|(n, _)| n)
}

/// Whether a peer that said `app` reads the messages this build sends: see
/// [`same_revision_as`].
pub fn same_revision(app: &str) -> bool {
    same_revision_as(PROTO_REVISION, app)
}

/// Whether a peer that said `app` reads the messages of a build of revision `ours`. A
/// development build needs the same revision, and keys that change as often as its
/// own; a released build (`None`) turns every development build away, whose messages
/// may differ from the released ones while the protocol version is the same.
pub fn same_revision_as(ours: Option<u32>, app: &str) -> bool {
    match ours {
        Some(ours) => tag_of(app) == Some((ours, REKEY_MARK)),
        None => tag_of(app).is_none(),
    }
}

/// Whether a peer that turned this build away (its protocol and app version) is the
/// newer one, so this side is the one to update: by the protocol, else by the revision
/// of two development builds.
pub fn peer_is_newer(protocol: u32, app: &str) -> bool {
    match protocol.cmp(&PROTOCOL_VERSION) {
        std::cmp::Ordering::Equal => revision_of(app) > PROTO_REVISION,
        other => other.is_gt(),
    }
}
/// PC sound sent to the headset: interleaved signed 16-bit little-endian stereo.
pub const AUDIO_RATE: u32 = 48_000;
pub const AUDIO_CHANNELS: u32 = 2;
/// Headset microphone sent to the PC (an up stream, [`ClientMsg::UpStart`]):
/// interleaved signed 16-bit little-endian mono.
pub const MIC_CHANNELS: u32 = 1;
/// The most bytes of sound in one [`HostMsg::Audio`] or [`ClientMsg::Up`]: 100 ms of
/// the PC's stereo sound.
pub const MAX_SOUND_PIECE: usize = 19_200;

/// The widest and tallest picture of the mouse pointer ([`HostMsg::CursorShape`]), in
/// pixels.
pub const CURSOR_SIDE_MAX: u16 = 256;
/// How many looks of the pointer a headset keeps for each PC ([`HostMsg::CursorShape`]):
/// with one more, the one that came first goes, and the PC counts the same way, so it
/// sends a look again once the headset may have let it go.
pub const CURSOR_SHAPES: usize = 64;

/// Why the PC ends a session ([`HostMsg::Goodbye`]). A code a reader does not know
/// reads as [`PcGoodbye::Other`], so a new reason needs no new protocol version. The
/// codes go by area: 1..9 the app or the person, 10..19 the headset, 20..29 the desktop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PcGoodbye {
    Other = 0,
    /// The PC app is closing (from its tray, a signal, the PC shutting down).
    Quit = 1,
    /// The PC forgot this headset ("Forget paired headsets"): it has to pair again.
    Forgotten = 2,
    /// A new connection of this headset took the place of this one.
    Replaced = 3,
    /// The person at the PC stopped the PC app's use of the screen (GNOME's Stop in its
    /// top bar): nothing comes back by itself.
    StoppedOnPc = 4,
    /// The headset was not worn for a while: the desktop goes back to the laptop. It
    /// connects again once it is worn.
    TakenOff = 10,
    /// The monitors or encoders stopped working; an [`HostMsg::Error`] said why.
    Failed = 20,
}

impl PcGoodbye {
    pub fn code(self) -> u8 {
        self as u8
    }

    pub fn from_code(code: u8) -> Self {
        match code {
            1 => Self::Quit,
            2 => Self::Forgotten,
            3 => Self::Replaced,
            4 => Self::StoppedOnPc,
            10 => Self::TakenOff,
            20 => Self::Failed,
            _ => Self::Other,
        }
    }
}

/// Why the headset ends a session ([`ClientMsg::Goodbye`]); unknown codes read as
/// [`HeadsetGoodbye::Other`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeadsetGoodbye {
    Other = 0,
    /// The headset app is closing.
    Quit = 1,
    /// The user forgot this PC in the headset.
    Forgotten = 2,
    /// The user chose another PC.
    OtherPc = 3,
}

impl HeadsetGoodbye {
    pub fn code(self) -> u8 {
        self as u8
    }

    pub fn from_code(code: u8) -> Self {
        match code {
            1 => Self::Quit,
            2 => Self::Forgotten,
            3 => Self::OtherPc,
            _ => Self::Other,
        }
    }
}

/// Why the PC made no pairing attempt for a `PairBegin` ([`HostMsg::PairResult`]'s
/// `reason`). A code a reader does not know reads as [`PairRefusal::Other`], so a new
/// reason needs no new protocol version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PairRefusal {
    /// None said: the codes did not match, or the PC gave no reason (no code was
    /// typed there, wrong codes pause pairing), or it is older.
    Other = 0,
    /// Another headset pairs with the PC now: asking again a little later may work.
    Busy = 1,
    /// Pairing is closed on the PC: the person there has to open it first.
    Closed = 2,
}

impl PairRefusal {
    pub fn code(self) -> u8 {
        self as u8
    }

    pub fn from_code(code: u8) -> Self {
        match code {
            1 => Self::Busy,
            2 => Self::Closed,
            _ => Self::Other,
        }
    }
}

/// Largest message from the PC (a video frame can be several megabytes).
const MAX_HOST_PAYLOAD: u32 = 64 * 1024 * 1024;
/// Largest message from the PC before the session is open ([`HostMsg::read_setup`]):
/// the PC is not trusted yet, and nothing it sends then is big.
const MAX_SETUP_PAYLOAD: u32 = 64 * 1024;
/// Largest message from the headset before the session (the hello, pairing, `Open`
/// waits for the PC's trust): a peer is not trusted yet when its first messages
/// arrive, so this keeps what it can make the PC allocate small.
const MAX_CLIENT_PAYLOAD: u32 = 64 * 1024;
/// Largest message from the headset in the session, a frozen limit: the biggest real
/// ones are `Open` with the headset's state (about 21 KiB with 255 profiles of the
/// longest names, about 17 KiB of it the `Profiles` part alone, and the largest
/// `Scene`) and a slice of microphone sound
/// (under 1 KiB); the rest is room for what later versions send (large data still goes
/// in pieces).
const MAX_CLIENT_SESSION_PAYLOAD: u32 = 1024 * 1024;
/// The most bytes of messages from the headset being put together at once, in the
/// session.
const MAX_CLIENT_IN_FLIGHT: usize = 4 * 1024 * 1024;
/// Lanes that may hold a message being put together at once, in the session: one for
/// control, one for sound and one for each stream (the sender picks a free one in
/// `2..32` for each), with room to spare. Before the session one is enough.
const SESSION_LANES: usize = 32;
/// Longest name of a headset, in bytes.
const MAX_NAME: usize = 64;
/// Longest notice, in bytes (a desktop notification).
const MAX_TEXT: usize = 8 * 1024;

wire_enum! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub enum Codec {
        0 => H264,
        1 => H265,
        /// On the wire only to a headset that decodes it (see `PROTOCOL.md`,
        /// "Capabilities"); no PC encodes it yet.
        2 => Av1,
    }
}

impl Codec {
    pub fn mime(self) -> &'static str {
        match self {
            Codec::H264 => "video/avc",
            Codec::H265 => "video/hevc",
            Codec::Av1 => "video/av01",
        }
    }
}

wire_enum! {
    message
    /// From the PC to the headset.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum HostMsg {
        /// The versions fit: the answer to [`ClientMsg::Hello`]. Frozen (see the crate
        /// root).
        1 => Welcome {
            /// The PC's [`PROTOCOL_VERSION`].
            version: u32,
            /// The PC's interface language (`uk`, `en`), which the headset follows by
            /// default.
            #[wire(rest)]
            language: String,
        },
        /// The session started: the answer to [`ClientMsg::Open`] from a headset the
        /// PC trusts, with every part of the PC's state (see [`state::PcState`]).
        2 => Snapshot {
            #[wire(max = MAX_GROWING)]
            parts: Vec<Part>,
        },
        /// Part: the PC's displays (see [`state::Displays`]).
        20 => Displays { part: Displays },
        /// Part: how the PC encodes.
        22 => Encoding { part: Encoding },
        /// Part: where the PC's sound goes, and its end of the microphone.
        51 => Sound { part: Sound },
        /// Part: what the PC allows.
        21 => Limits { part: state::Limits },
        /// Part: this headset's role and rights.
        16 => Access { part: Access },
        /// Part: about the PC.
        14 => PcInfo { part: PcInfo },
        /// Part: what the PC can do (in `Snapshot` only).
        15 => HostCaps { part: HostCaps },
        /// Part: the monitors whose scale the main headset chooses ("Auto", from 0.2.0
        /// with feature 22; an older headset skips it).
        23 => ScaleAuto { part: state::ScaleAuto },
        /// Part: the display the mouse is on.
        40 => Focus { part: Focus },
        /// Part: the display the sound comes from, while the headset asks for it.
        52 => SoundFrom { part: SoundFrom },
        /// Part, one for each kind: a program on the PC records from the headset's
        /// microphone (or camera) now, so the headset streams it.
        54 => UpWanted { part: UpWanted },
        /// The PC's volume slider or keys moved: the headset takes the level, unless it
        /// changed its own since the PC last saw (see [`volume`]).
        53 => VolumeAsk { asked: VolumeAsk },
        /// The answer to [`ClientMsg::Request`] `req`, after the parts it changed.
        7 => Reply { req: ReqId, outcome: Outcome },
        /// Something the PC (its tray, later `prostir ctl` and hotkeys) asks the
        /// headset to do, answered by one [`ClientMsg::Reply`]. Only to a headset that
        /// names the capability.
        8 => Command { req: ReqId, asked: Asked<Command> },
        /// Something went wrong that nobody asked for and that does not last (what
        /// lasts is in the state: a display `Failed`, the microphone `Failed`).
        9 => Problem {
            error: ErrorCode,
            #[wire(max = MAX_DETAIL)]
            detail: String,
            display: Option<DisplayId>,
        },
        /// The stream of display `id` starts, or starts over (a new generation): its
        /// size in pixels and codec. In the stream's own lane, after `Displays` lists
        /// the display.
        24 => StreamStart {
            id: DisplayId,
            generation: Gen,
            w: u32,
            h: u32,
            codec: Codec,
        },
        /// One encoded access unit (Annex-B byte stream, parameter sets in-band on
        /// keyframes), number `seq` of its generation, from 0. On the wire `keyframe`
        /// is a byte of flags ([`FRAME_KEYFRAME`] its bit 0; a reader ignores the
        /// others), read and written by hand.
        25 => Frame {
            id: DisplayId,
            generation: Gen,
            seq: u32,
            keyframe: bool,
            pts_us: u64,
            #[wire(rest)]
            data: Vec<u8>,
        },
        /// The stream of this generation stopped (never "the display is gone": only
        /// `Displays` says that).
        26 => StreamEnd { id: DisplayId, generation: Gen },
        /// Something failed before the session (pairing, opening it); shown in the
        /// headset menu. Frozen (see the crate root): it also tells headsets older than
        /// [`HostMsg::Incompatible`] what to update.
        6 => Error {
            #[wire(rest)]
            text: String,
        },
        /// A slice of PC sound (see [`AUDIO_RATE`]): from 4 to [`MAX_SOUND_PIECE`]
        /// bytes, whole samples of both channels.
        50 => Audio {
            /// The slice's number: from 0 in the session, one more for each slice the
            /// PC made for this headset, also one its queue dropped (a gap in `seq` is
            /// sound lost on the way).
            seq: u32,
            /// The number of the slice's first sample (one for both channels) at
            /// [`AUDIO_RATE`], from 0 in the session: it goes on through silence the
            /// PC does not send, so `seq` in a row with a jump in `at` is silence to
            /// play.
            at: u64,
            #[wire(rest)]
            pcm: Vec<u8>,
        },
        /// The headset speaks another protocol version: one side has to be updated.
        /// Sent instead of [`HostMsg::Welcome`], after an [`HostMsg::Error`] saying the
        /// same; the PC closes the connection after it. Frozen (see the crate root).
        17 => Incompatible {
            /// The PC's protocol version.
            protocol: u32,
            /// The PC app's version, e.g. `0.2.0`.
            #[wire(rest)]
            app: String,
        },
        /// A desktop notification of the PC, while the headset asks for them.
        70 => Notice {
            #[wire(max = MAX_TEXT)]
            text: String,
        },
        /// The PC's find secret, which the headset makes its discovery tags for this PC
        /// with (see [`discovery`]): right after the [`HostMsg::Snapshot`] of every
        /// session, so a headset always has the latest (the PC makes a new one when it
        /// forgets a headset). The headset keeps it with the PC's key.
        13 => FindSecret { secret: discovery::FindSecret },
        /// The PC does not know this headset yet: pair first (the answer to
        /// [`ClientMsg::Open`]).
        10 => PairingRequired,
        /// The PC's SPAKE2 message (see [`secure::Pairing`]).
        11 => PairMsg { msg: [u8; secure::PAIR_MSG_LEN] },
        /// Sent every second in the session: answer with [`ClientMsg::Pong`] at once.
        3 => Ping { seq: u32 },
        /// The answer to [`ClientMsg::Ping`] with its `seq`.
        4 => Pong { seq: u32 },
        /// The PC closes the session on purpose, for `reason` (a [`PcGoodbye`] code);
        /// the connection closes after it.
        5 => Goodbye { reason: u8 },
        /// A look of the mouse pointer, numbered `shape` (never 0): a picture of `w`x`h`
        /// pixels (at most [`CURSOR_SIDE_MAX`] each way), 8-bit RGBA in sRGB, not
        /// premultiplied, top row first, whose point at `hot_x`, `hot_y` is where the
        /// pointer points. Sent before the first [`HostMsg::CursorAt`] naming it, and
        /// again only once the headset may have let it go (see [`CURSOR_SHAPES`]).
        /// The same picture has the same number all session long. Only between a PC and
        /// a headset that both name the capability (PC 43, headset 41).
        41 => CursorShape {
            shape: u32,
            w: u16,
            h: u16,
            hot_x: u16,
            hot_y: u16,
            #[wire(rest)]
            rgba: Vec<u8>,
        },
        /// Where the mouse pointer is: on display `display`, its point at `u`, `v`
        /// across the display's picture (0..=65535 from the top left, as in
        /// [`ClientMsg::MouseTo`]), looking as `shape`. `display` none: on none of the
        /// displays streamed to this headset; `shape` 0: hidden. Only the newest one
        /// waits to be sent (a newer one takes its place), never before the
        /// [`HostMsg::CursorShape`] it names.
        42 => CursorAt {
            display: Option<DisplayId>,
            u: u16,
            v: u16,
            shape: u32,
        },
        /// Whether the codes matched: the PC's confirmation tag if they did.
        12 => PairResult {
            tag: Option<[u8; secure::CONFIRM_LEN]>,
            /// Why the PC made no attempt, when it made none (a [`PairRefusal`] code;
            /// 0 when it said none, ran the attempt, or is older). Missing: 0.
            #[wire(late)]
            reason: u8,
        },
    }
}

wire_enum! {
    message
    /// From the headset to the PC.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum ClientMsg {
        /// The first message of every connection. Frozen (see the crate root).
        101 => Hello {
            /// Newest protocol the headset speaks ([`PROTOCOL_VERSION`]).
            version: u32,
            /// Oldest protocol it still understands ([`MIN_PROTOCOL`]).
            min: u32,
            /// The headset app's version (e.g. `0.2.0`), to say what to update.
            #[wire(rest)]
            app: String,
        },
        /// Start the session, once the headset trusts the PC, with every part of the
        /// headset's state (see [`state::HeadsetState`]; `HeadsetCaps` always).
        /// Answered with [`HostMsg::Snapshot`], or [`HostMsg::PairingRequired`].
        102 => Open {
            #[wire(max = MAX_GROWING)]
            parts: Vec<Part>,
        },
        /// Part: what the headset can do (in `Open` only).
        111 => HeadsetCaps { part: HeadsetCaps },
        /// Part: the headset's settings the PC acts on.
        112 => Prefs { part: Prefs },
        /// Part: whether the headset is worn; streaming pauses while it is not.
        113 => Presence { part: Presence },
        /// Part: the headset's battery, for the PC's tray.
        114 => Battery { part: Battery },
        /// Part: the headset's volume (see [`volume`]): on its buttons, and in answer to
        /// [`HostMsg::VolumeAsk`].
        150 => Volume { part: Volume },
        /// Part, one for each kind: the headset's switch for its microphone (or camera),
        /// and whether the system lets it record.
        151 => UpState { part: UpState },
        /// Part: the profiles saved in the headset, their names and the one in use (from
        /// 0.2.0 step 7.10; an older PC skips it).
        161 => Profiles { part: Profiles },
        /// Part: how the monitors stand around the user and the arrangement's settings,
        /// for the PC's editor (see [`state::Scene`]; from a headset with feature 80, an
        /// older PC skips it). Before the reply to a command that changed it.
        162 => Scene { part: Scene },
        /// Part: the pixel budget of the headset's decoders (in `Open` only, from 0.2.0
        /// B6; an older PC skips it and goes by the decoders' sides alone).
        122 => DecoderPixels { part: DecoderPixels },
        /// The headset starts an up stream `up` (the microphone) of `kind`, in `format`.
        /// In the sound lane, so it never overtakes the stream's data.
        152 => UpStart { up: u8, kind: UpKind, format: UpFormat },
        /// A piece of up stream `up` (10 ms of the microphone): from 2 to
        /// [`MAX_SOUND_PIECE`] bytes, whole samples (whole frames of its channels the
        /// PC checks by its `UpStart`).
        153 => Up {
            up: u8,
            /// The piece's number: from 0 after the stream's `UpStart`, one more for each
            /// piece made, also one the headset's queue dropped.
            seq: u32,
            /// The number of the piece's first frame at the stream's rate, from 0 after
            /// its `UpStart`, going on while nothing is sent.
            at: u64,
            #[wire(rest)]
            data: Vec<u8>,
        },
        /// Up stream `up` ended.
        154 => UpEnd { up: u8 },
        /// Where the person wants the displays on the PC's desktop, from how they stand
        /// around the user: rows from top to bottom (see [`state::Row`]) and where each
        /// display would go. What the desktop became is the PC's to say
        /// ([`state::Display::desk`]); [`state::Displays::arranged`] names the newest
        /// `Arrange` it answers. At most [`MAX_DISPLAYS`] displays in all rows together,
        /// each once.
        160 => Arrange {
            /// This `Arrange`'s number in the session: 1 for the first, one more for
            /// each after it.
            seq: u32,
            #[wire(max = MAX_DISPLAYS)]
            rows: Vec<Row>,
        },
        /// The display the user looks at, and where on it (0..=65535 from the top left).
        140 => Gaze {
            display: Option<DisplayId>,
            u: u16,
            v: u16,
        },
        /// A change of the PC's state from the menu, answered by one [`HostMsg::Reply`].
        106 => Request { req: ReqId, asked: Asked<Request> },
        /// The answer to [`HostMsg::Command`] `req`, after the parts it changed.
        107 => Reply { req: ReqId, outcome: Outcome },
        /// Put the mouse on display `id`, at `u`/`v` across its image (0..=65535).
        141 => MouseTo { id: DisplayId, u: u16, v: u16 },
        /// Mouse button `button` pressed (`down`) or let go with the mouse on display
        /// `id` at `u`/`v` (as in [`ClientMsg::MouseTo`]): the PC moves it there first.
        /// Only to a PC that names feature 42, in the same lane as `MouseTo` (from 0.2.0
        /// step 8; an older PC skips it).
        142 => MouseButton {
            id: DisplayId,
            u: u16,
            v: u16,
            button: Button,
            down: bool,
        },
        /// The wheel turned with the mouse on display `id`, in 1/120 of a notch
        /// ([`input::SCROLL_NOTCH`]): `dy` above 0 scrolls down, `dx` above 0 right.
        /// Only to a PC that names feature 42.
        143 => MouseScroll { id: DisplayId, dx: i32, dy: i32 },
        /// Finger `slot` (from 0, one number for each finger touching at once) on display
        /// `id` at `u`/`v` (as in [`ClientMsg::MouseTo`]). Only to a PC that names
        /// feature 42; where the PC's desktop has no touch, the PC makes mouse actions of
        /// it.
        144 => Touch {
            id: DisplayId,
            slot: u8,
            u: u16,
            v: u16,
            phase: TouchPhase,
        },
        /// The decoder lost frames of this generation: a keyframe, please.
        120 => RequestKeyframe { id: DisplayId, generation: Gen },
        /// The decoder handed frame `seq` of this generation to the compositor.
        121 => FrameShown { id: DisplayId, generation: Gen, seq: u32 },
        /// Start pairing. `headset_shows`: the headset displays the code and the PC
        /// asks for it; otherwise the PC displays it and the headset asks.
        108 => PairBegin {
            headset_shows: bool,
            #[wire(max = MAX_NAME)]
            name: String,
        },
        /// The headset's SPAKE2 message.
        109 => PairMsg { msg: [u8; secure::PAIR_MSG_LEN] },
        /// Proof that the headset derived the same pairing key.
        110 => PairConfirm { tag: [u8; secure::CONFIRM_LEN] },
        /// Sent every second in the session: answer with [`HostMsg::Pong`] at once.
        103 => Ping { seq: u32 },
        /// The answer to [`HostMsg::Ping`] with its `seq`.
        104 => Pong { seq: u32 },
        /// The headset closes the session on purpose, for `reason` (a
        /// [`HeadsetGoodbye`] code); the connection closes after it.
        105 => Goodbye { reason: u8 },
        /// Right after [`Presence`] `worn: false`: the headset went to sleep, or the
        /// system put the app away, so it does not come back by itself soon. The PC
        /// may end the session at once instead of waiting for it; the next `worn: true`
        /// undoes it. An older PC skips it and waits as for any headset taken off.
        115 => Asleep,
    }
}

/// Tags kept for a later way to number messages past what a `u8` holds ("an extension:
/// a `u16` number follows"), never to be given to a message: 100 from the PC, 255 from
/// the headset. A reader skips them as any tag it does not know.
pub const RESERVED_HOST_TAGS: &[u8] = &[100];
pub const RESERVED_CLIENT_TAGS: &[u8] = &[255];

/// The areas tags are given out in (see `PROTOCOL.md`, "Numbers"): the PC's from 1 to
/// 99, the headset's the same area's plus 100. A new message takes the next free tag of
/// its area.
pub mod area {
    use std::ops::RangeInclusive;
    pub const SESSION: RangeInclusive<u8> = 1..=19;
    pub const DISPLAYS: RangeInclusive<u8> = 20..=39;
    pub const INPUT: RangeInclusive<u8> = 40..=49;
    pub const SOUND: RangeInclusive<u8> = 50..=59;
    pub const LAYOUT: RangeInclusive<u8> = 60..=69;
    pub const WINDOWS: RangeInclusive<u8> = 70..=79;
    pub const MULTI_PC: RangeInclusive<u8> = 80..=94;
    pub const DIAGNOSTICS: RangeInclusive<u8> = 95..=99;
    /// The headset's tag of the same area as the PC's `tag`.
    pub const HEADSET: u8 = 100;
}

impl ClientMsg {
    /// Request `asked`, numbered `req`.
    pub fn request(req: ReqId, asked: Request) -> Self {
        Self::Request {
            req,
            asked: Asked::Known(asked),
        }
    }
}

impl HostMsg {
    /// Command `asked`, numbered `req`.
    pub fn command(req: ReqId, asked: Command) -> Self {
        Self::Command {
            req,
            asked: Asked::Known(asked),
        }
    }
}

/// Tags the code below needs by name (the tests check them against the
/// declarations): the media messages, read and written by hand, the hello, and the
/// input's small messages.
mod tag {
    pub const FRAME: u8 = 25;
    pub const AUDIO: u8 = 50;
    pub const UP: u8 = 153;
    pub const HELLO: u8 = 101;
    pub const MOUSE_TO: u8 = 141;
    pub const MOUSE_BUTTON: u8 = 142;
    pub const MOUSE_SCROLL: u8 = 143;
    pub const TOUCH: u8 = 144;
}

/// [`HostMsg::Frame`] before its data: id, generation, seq, flags, pts_us.
const FRAME_HEAD: usize = 4 + 4 + 4 + 1 + 8;
/// The bit of a frame's flags that makes it a keyframe. The other bits a reader skips:
/// a new bit that changes how a frame decodes goes only to a headset that names the
/// capability for it.
pub const FRAME_KEYFRAME: u8 = 1;
/// [`HostMsg::Audio`] before its sound: seq, at.
const AUDIO_HEAD: usize = 4 + 8;
/// [`ClientMsg::Up`] before its data: up, seq, at.
const UP_HEAD: usize = 1 + 4 + 8;

/// The first payload bytes of a message from the PC kept apart from its data, so
/// the data of a frame or a slice of sound is the body as it came (see
/// [`packet::Assembler`]).
fn host_head(tag: u8) -> usize {
    match tag {
        tag::FRAME => FRAME_HEAD,
        tag::AUDIO => AUDIO_HEAD,
        _ => 0,
    }
}

/// [`ClientMsg::Up`] keeps its stream's number, the piece's number and time apart from
/// its data.
fn client_head(tag: u8) -> usize {
    if tag == tag::UP { UP_HEAD } else { 0 }
}

/// Whether a slice of the PC's sound has a length the protocol allows: 4 to
/// [`MAX_SOUND_PIECE`] bytes, whole samples of both channels.
pub fn check_audio(pcm: &[u8]) -> Result<(), WireError> {
    let frame = 2 * AUDIO_CHANNELS as usize;
    if !(frame..=MAX_SOUND_PIECE).contains(&pcm.len()) || !pcm.len().is_multiple_of(frame) {
        return Err(WireError::Invalid(
            "a slice of sound of no length, too long or not of whole samples",
        ));
    }
    Ok(())
}

/// Whether a piece of an up stream has a length the protocol allows: 2 to
/// [`MAX_SOUND_PIECE`] bytes, whole 16-bit samples.
pub fn check_up(data: &[u8]) -> Result<(), WireError> {
    if !(2..=MAX_SOUND_PIECE).contains(&data.len()) || !data.len().is_multiple_of(2) {
        return Err(WireError::Invalid(
            "a piece of an up stream of no length, too long or not of whole samples",
        ));
    }
    Ok(())
}

/// Says once for each tag in a connection (`seen` keeps which tags it said) that a
/// message came with a tail: a newer peer.
fn note_tail(seen: &mut Assembler, tag: u8, tail: usize) {
    if tail > 0 && seen.first_tail(tag) {
        log::debug!("tag {tag}: a tail of {tail} bytes (a newer peer), skipped");
    }
}

/// Whether a look of the pointer is one the protocol allows: numbered, of a size within
/// [`CURSOR_SIDE_MAX`], its point on the picture, with every pixel's four bytes.
pub fn check_cursor_shape(
    shape: u32,
    (w, h): (u16, u16),
    (hot_x, hot_y): (u16, u16),
    bytes: usize,
) -> Result<(), WireError> {
    if shape == 0 {
        return Err(WireError::Invalid("a pointer's look numbered 0"));
    }
    if !(1..=CURSOR_SIDE_MAX).contains(&w) || !(1..=CURSOR_SIDE_MAX).contains(&h) {
        return Err(WireError::Invalid(
            "a pointer's picture of no size or too large",
        ));
    }
    if hot_x >= w || hot_y >= h {
        return Err(WireError::Invalid("a pointer's point off its picture"));
    }
    if bytes != usize::from(w) * usize::from(h) * 4 {
        return Err(WireError::Invalid("a pointer's picture not of its size"));
    }
    Ok(())
}

/// A message this side cannot send: a field over its limit, or too large as a whole.
/// The sender's mistake, so it ends this connection and nothing else.
fn unsendable(e: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, e)
}

/// The tag and payload length of the next message.
fn read_header(r: &mut impl Read, max: u32) -> io::Result<(u8, usize)> {
    let mut header = [0u8; 5];
    r.read_exact(&mut header)?;
    let [tag, len @ ..] = header;
    let len = u32::from_le_bytes(len);
    if len > max {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "message too large",
        ));
    }
    Ok((tag, len as usize))
}

fn read_bytes(r: &mut impl Read, len: usize) -> io::Result<Vec<u8>> {
    let mut bytes = vec![0u8; len];
    r.read_exact(&mut bytes)?;
    Ok(bytes)
}

/// Reads past a payload without keeping it.
fn skip(r: &mut impl Read, len: usize) -> io::Result<()> {
    let skipped = io::copy(&mut r.by_ref().take(len as u64), &mut io::sink())?;
    if skipped < len as u64 {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(())
}

impl HostMsg {
    /// The tag of [`HostMsg::Audio`] as encoded: a played slice's body is handed back
    /// with it (see [`Assembler::recycle`]).
    pub const AUDIO_TAG: u8 = tag::AUDIO;

    /// What a headset accepts from the PC: before the session (when the PC may not
    /// be trusted yet), or in it (`opened`, from the moment the headset sends `Open`
    /// to a PC it trusts, so the snapshot of the PC's state has no ceiling of its own).
    pub fn limits(opened: bool) -> Limits {
        match opened {
            false => Limits {
                message: MAX_SETUP_PAYLOAD,
                lanes: 1,
                in_flight: MAX_SETUP_PAYLOAD as usize,
            },
            // Room for the largest frame and another one beside it.
            true => Limits {
                message: MAX_HOST_PAYLOAD,
                lanes: SESSION_LANES,
                in_flight: 2 * MAX_HOST_PAYLOAD as usize,
            },
        }
    }

    /// Puts messages from the PC together, with the limits from before the session.
    pub fn assembler() -> Assembler {
        Assembler::new(Self::limits(false), host_head)
    }

    /// The message's bytes, to send in packets. Frame data and sound move into them
    /// as they are, and the fields before them are written in place, so a frame or a
    /// slice of sound takes no new memory.
    pub fn encode(self) -> io::Result<Encoded> {
        match self {
            HostMsg::Frame {
                id,
                generation,
                seq,
                keyframe,
                pts_us,
                data,
            } => {
                // The fields as `Wire` writes them, in an array: no memory taken.
                let mut head = [0u8; FRAME_HEAD];
                let flags = if keyframe { FRAME_KEYFRAME } else { 0 };
                let fields =
                    id.0.to_le_bytes()
                        .into_iter()
                        .chain(generation.0.to_le_bytes())
                        .chain(seq.to_le_bytes())
                        .chain([flags])
                        .chain(pts_us.to_le_bytes());
                for (h, b) in head.iter_mut().zip(fields) {
                    *h = b;
                }
                Encoded::new(tag::FRAME, &head, data)
            }
            HostMsg::Audio { seq, at, pcm } => {
                let mut head = [0u8; AUDIO_HEAD];
                let fields = seq.to_le_bytes().into_iter().chain(at.to_le_bytes());
                for (h, b) in head.iter_mut().zip(fields) {
                    *h = b;
                }
                Encoded::new(tag::AUDIO, &head, pcm)
            }
            other => {
                let mut fields = Vec::new();
                other.put_fields(&mut fields).map_err(unsendable)?;
                Encoded::new(other.wire_tag(), &[], fields)
            }
        }
    }

    /// The message put together in `m`; `None` for a tag this build does not know
    /// (skipped, so a newer PC can add messages).
    pub fn from_message(m: Message) -> io::Result<Option<Self>> {
        Ok(Self::read_message(m)?.map(|(msg, _)| msg))
    }

    /// The message put together in `m` and the length of its tail.
    fn read_message(m: Message) -> io::Result<Option<(Self, usize)>> {
        Ok(Some(match m.tag {
            tag::FRAME => {
                let mut h = Reader::new(m.head());
                let (id, generation, seq) = (
                    DisplayId::get(&mut h)?,
                    Gen::get(&mut h)?,
                    u32::get(&mut h)?,
                );
                let (flags, pts_us) = (u8::get(&mut h)?, u64::get(&mut h)?);
                h.finish()?;
                let frame = HostMsg::Frame {
                    id,
                    generation,
                    seq,
                    keyframe: flags & FRAME_KEYFRAME != 0,
                    pts_us,
                    data: m.body,
                };
                (frame, 0)
            }
            tag::AUDIO => {
                let mut h = Reader::new(m.head());
                let (seq, at) = (u32::get(&mut h)?, u64::get(&mut h)?);
                h.finish()?;
                check_audio(&m.body)?;
                let audio = HostMsg::Audio {
                    seq,
                    at,
                    pcm: m.body,
                };
                (audio, 0)
            }
            tag if Self::TAGS.contains(&tag) => Self::decode_tail(tag, &m.body)?,
            _ => return Ok(None),
        }))
    }

    /// The next message from the PC this build knows: records from `rx`, put
    /// together by `packets`.
    pub fn recv(rx: &mut dyn RecordReceiver, packets: &mut Assembler) -> io::Result<Self> {
        loop {
            if let Some(m) = packets.push(rx.recv()?)? {
                let tag = m.tag;
                if let Some((msg, tail)) = Self::read_message(m)? {
                    note_tail(packets, tag, tail);
                    return Ok(msg);
                }
            }
        }
    }

    /// Writes the message as one stream, the frozen handshake's format: the same bytes
    /// its packets carry.
    pub fn write(&self, w: &mut impl Write) -> io::Result<()> {
        self.clone().encode()?.write_to(w)
    }

    /// The next message from the PC read as one stream, during the version handshake:
    /// the PC may not be trusted yet, so a message over 64 KiB is an error. Messages
    /// from a newer PC are skipped.
    pub fn read_setup(r: &mut impl Read) -> io::Result<Self> {
        loop {
            if let Some(msg) = Self::read_setup_one(r)? {
                return Ok(msg);
            }
        }
    }

    /// The next message from the PC as [`HostMsg::read_setup`] reads it, `None` for
    /// one of a newer PC, skipped: a reader that must not wait for ever counts them.
    pub fn read_setup_one(r: &mut impl Read) -> io::Result<Option<Self>> {
        Self::read_one_within(r, MAX_SETUP_PAYLOAD)
    }

    /// Any message from the PC read as one stream, of at most `max` bytes: for the
    /// tests, which read the session's messages so too.
    #[cfg(test)]
    fn read_within(r: &mut impl Read, max: u32) -> io::Result<Self> {
        loop {
            if let Some(msg) = Self::read_one_within(r, max)? {
                return Ok(msg);
            }
        }
    }

    fn read_one_within(r: &mut impl Read, max: u32) -> io::Result<Option<Self>> {
        let (tag, len) = read_header(r, max)?;
        if !Self::TAGS.contains(&tag) {
            skip(r, len)?;
            return Ok(None);
        }
        let m = Message::from_payload(tag, read_bytes(r, len)?, host_head(tag));
        Self::from_message(m)
    }

    /// The message with `tag` whose fields are `payload`, checked (see
    /// [`HostMsg::check`]); a tail after its fields is skipped (see the crate root).
    #[cfg(test)]
    pub(crate) fn decode(tag: u8, payload: &[u8]) -> Result<Self, WireError> {
        Ok(Self::decode_tail(tag, payload)?.0)
    }

    /// The same as [`HostMsg::decode`], with the length of the tail.
    pub(crate) fn decode_tail(tag: u8, payload: &[u8]) -> Result<(Self, usize), WireError> {
        let mut r = Reader::new(payload);
        let msg = Self::get_fields(tag, &mut r)?.ok_or(WireError::UnknownTag {
            what: "HostMsg",
            tag,
        })?;
        msg.check()?;
        Ok((msg, r.remaining()))
    }

    /// The message with `tag` whose fields are all of `payload`: no tail. For the
    /// tests, so that what this build writes is exactly what it reads.
    #[cfg(test)]
    pub(crate) fn decode_exact(tag: u8, payload: &[u8]) -> Result<Self, WireError> {
        match Self::decode_tail(tag, payload)? {
            (msg, 0) => Ok(msg),
            (_, tail) => Err(WireError::Trailing(tail)),
        }
    }

    /// Values the format allows but the protocol does not: a bug of the PC, which
    /// ends the session like any message that does not parse.
    fn check(&self) -> Result<(), WireError> {
        match self {
            Self::Displays { part } => part.check(),
            Self::Limits { part } => part.check(),
            Self::VolumeAsk { asked } => asked.check(),
            Self::Audio { pcm, .. } => check_audio(pcm),
            Self::CursorShape {
                shape,
                w,
                h,
                hot_x,
                hot_y,
                rgba,
            } => check_cursor_shape(*shape, (*w, *h), (*hot_x, *hot_y), rgba.len()),
            _ => Ok(()),
        }
    }

    /// The part this message carries, as a part of `Snapshot`; `None` for a message
    /// that is not a part of the PC's state.
    pub fn to_part(&self) -> Option<Result<Part, WireError>> {
        state::PcState::is_part(self.wire_tag()).then(|| {
            let mut body = Vec::new();
            self.put_fields(&mut body)?;
            Ok(Part {
                tag: self.wire_tag(),
                body,
            })
        })
    }
}

impl ClientMsg {
    /// The tag of [`ClientMsg::Up`] as encoded: a sent slice's body can be told by it
    /// and filled again (see [`Encoded::into_body`]).
    pub const UP_TAG: u8 = tag::UP;
    /// The tags of the input's small messages, sent up to once a frame (`MouseTo`,
    /// `MouseButton`, `MouseScroll`, `Touch`): a sent one's body can be told by them
    /// and filled again (see [`ClientMsg::encode_into`]).
    pub const INPUT_TAGS: [u8; 4] = [
        tag::MOUSE_TO,
        tag::MOUSE_BUTTON,
        tag::MOUSE_SCROLL,
        tag::TOUCH,
    ];

    /// What the PC accepts from a headset: before the session, or in it (`opened`,
    /// once the PC trusts it).
    pub fn limits(opened: bool) -> Limits {
        match opened {
            false => Limits {
                message: MAX_CLIENT_PAYLOAD,
                lanes: 1,
                in_flight: MAX_CLIENT_PAYLOAD as usize,
            },
            true => Limits {
                message: MAX_CLIENT_SESSION_PAYLOAD,
                lanes: SESSION_LANES,
                in_flight: MAX_CLIENT_IN_FLIGHT,
            },
        }
    }

    /// Puts messages from a headset together, with the limits from before the session.
    pub fn assembler() -> Assembler {
        Assembler::new(Self::limits(false), client_head)
    }

    /// The message's bytes, to send in packets. The data of an up stream moves into
    /// them as it is.
    pub fn encode(self) -> io::Result<Encoded> {
        self.encode_into(Vec::new())
    }

    /// The same as [`ClientMsg::encode`], its fields written into `body` (emptied
    /// first, its memory kept): the body of a message sent before filled again (see
    /// [`Encoded::into_body`]), so a stream of small messages needs no new memory for
    /// each. An up stream's data is its body as it is (`body` goes unused).
    pub fn encode_into(self, mut body: Vec<u8>) -> io::Result<Encoded> {
        match self {
            ClientMsg::Up { up, seq, at, data } => {
                let mut head = [0u8; UP_HEAD];
                let fields = std::iter::once(up)
                    .chain(seq.to_le_bytes())
                    .chain(at.to_le_bytes());
                for (h, b) in head.iter_mut().zip(fields) {
                    *h = b;
                }
                Encoded::new(tag::UP, &head, data)
            }
            other => {
                body.clear();
                other.put_fields(&mut body).map_err(unsendable)?;
                Encoded::new(other.wire_tag(), &[], body)
            }
        }
    }

    /// The message put together in `m`; `None` for a tag this build does not know.
    pub fn from_message(m: Message) -> io::Result<Option<Self>> {
        Ok(Self::read_message(m)?.map(|(msg, _)| msg))
    }

    /// The message put together in `m` and the length of its tail.
    fn read_message(m: Message) -> io::Result<Option<(Self, usize)>> {
        Ok(Some(match m.tag {
            tag::UP => {
                let mut h = Reader::new(m.head());
                let (up, seq, at) = (u8::get(&mut h)?, u32::get(&mut h)?, u64::get(&mut h)?);
                h.finish()?;
                check_up(&m.body)?;
                let piece = ClientMsg::Up {
                    up,
                    seq,
                    at,
                    data: m.body,
                };
                (piece, 0)
            }
            tag if Self::TAGS.contains(&tag) => Self::decode_tail(tag, &m.body)?,
            _ => return Ok(None),
        }))
    }

    /// The next message from the headset this build knows.
    pub fn recv(rx: &mut dyn RecordReceiver, packets: &mut Assembler) -> io::Result<Self> {
        loop {
            if let Some(m) = packets.push(rx.recv()?)? {
                let tag = m.tag;
                if let Some((msg, tail)) = Self::read_message(m)? {
                    note_tail(packets, tag, tail);
                    return Ok(msg);
                }
            }
        }
    }

    /// Writes the message as one stream, the frozen handshake's format: the same bytes
    /// its packets carry.
    pub fn write(&self, w: &mut impl Write) -> io::Result<()> {
        self.clone().encode()?.write_to(w)
    }

    /// The first message of a connection, which every headset since protocol 2 makes
    /// [`ClientMsg::Hello`]. Any other gives `None`, skipped unread: a headset from
    /// before protocol 2 may ask to pair before saying hello, in messages this build
    /// cannot read.
    pub fn read_first(r: &mut impl Read) -> io::Result<Option<Self>> {
        let (tag, len) = read_header(r, MAX_CLIENT_PAYLOAD)?;
        if tag != tag::HELLO {
            skip(r, len)?;
            return Ok(None);
        }
        Ok(Some(Self::decode(tag, &read_bytes(r, len)?)?))
    }

    /// Any message from a headset read as one stream, as packets would carry it: for
    /// the tests, which compare the two formats.
    #[cfg(test)]
    fn read_within(r: &mut impl Read, max: u32) -> io::Result<Self> {
        loop {
            let (tag, len) = read_header(r, max)?;
            if !Self::TAGS.contains(&tag) {
                skip(r, len)?;
                continue;
            }
            let m = Message::from_payload(tag, read_bytes(r, len)?, client_head(tag));
            if let Some(msg) = Self::from_message(m)? {
                return Ok(msg);
            }
        }
    }

    /// The message with `tag` whose fields are `payload`, checked (see
    /// [`ClientMsg::check`]); a tail after its fields is skipped (see the crate root).
    pub(crate) fn decode(tag: u8, payload: &[u8]) -> Result<Self, WireError> {
        Ok(Self::decode_tail(tag, payload)?.0)
    }

    /// The same as [`ClientMsg::decode`], with the length of the tail.
    pub(crate) fn decode_tail(tag: u8, payload: &[u8]) -> Result<(Self, usize), WireError> {
        let mut r = Reader::new(payload);
        let msg = Self::get_fields(tag, &mut r)?.ok_or(WireError::UnknownTag {
            what: "ClientMsg",
            tag,
        })?;
        msg.check()?;
        Ok((msg, r.remaining()))
    }

    /// The message with `tag` whose fields are all of `payload`: no tail (for the
    /// tests).
    #[cfg(test)]
    pub(crate) fn decode_exact(tag: u8, payload: &[u8]) -> Result<Self, WireError> {
        match Self::decode_tail(tag, payload)? {
            (msg, 0) => Ok(msg),
            (_, tail) => Err(WireError::Trailing(tail)),
        }
    }

    /// Values the format allows but the protocol does not: a bug of the headset,
    /// which ends the session like any message that does not parse. Bad arguments
    /// of a request are not this: they get a failed reply.
    fn check(&self) -> Result<(), WireError> {
        match self {
            // Each display once, so the order the PC makes from it fits in a message.
            Self::Arrange { rows, .. } => state::check_rows(rows),
            Self::HeadsetCaps { part } => part.check(),
            Self::DecoderPixels { part } => part.check(),
            Self::Volume { part } => part.check(),
            Self::Scene { part } => part.check(),
            Self::UpStart { format, .. } => format.check(),
            Self::Up { data, .. } => check_up(data),
            _ => Ok(()),
        }
    }

    /// The part this message carries, as a part of `Open`; `None` for a message that
    /// is not a part of the headset's state.
    pub fn to_part(&self) -> Option<Result<Part, WireError>> {
        state::HeadsetState::is_part(self.wire_tag()).then(|| {
            let mut body = Vec::new();
            self.put_fields(&mut body)?;
            Ok(Part {
                tag: self.wire_tag(),
                body,
            })
        })
    }
}

#[cfg(test)]
mod tests;
