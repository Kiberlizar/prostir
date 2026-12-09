//! The session's core on its own: messages in, [`LinkOut`]s out, with no socket, no
//! thread and the time given by the test.

use std::time::{Duration, Instant};

use prostir_proto::Codec;
use prostir_proto::state::{Displays, Focus, UpKind, UpWanted};

use super::*;
use crate::frames::ASK_AGAIN;
use crate::outbox::Outbox;

const KEY: [u8; 32] = [7; 32];

fn core() -> LinkCore {
    let addr = SocketAddr::new(Ipv4Addr::LOCALHOST.into(), prostir_proto::TCP_PORT);
    let state = PcState {
        displays: Some(Displays {
            displays: Vec::new(),
            primary: None,
            arranged: 0,
        }),
        ..PcState::default()
    };
    let feedback = Feedback {
        outbox: Arc::new(Outbox::default()),
    };
    LinkCore::new(KEY, addr, state, HeadsetCaps::default(), feedback)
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

fn frame(id: u32, seq: u32, keyframe: bool) -> HostMsg {
    HostMsg::Frame {
        id: DisplayId(id),
        generation: Gen(1),
        seq,
        pts_us: 0,
        keyframe,
        data: vec![1; 100],
    }
}

fn mic(on: bool) -> HostMsg {
    HostMsg::UpWanted {
        part: UpWanted {
            kind: UpKind::Mic,
            on,
        },
    }
}

/// What the core said, in words a test compares, and the list emptied as the
/// session's thread empties it.
fn said(out: &mut Vec<LinkOut>) -> Vec<String> {
    out.drain(..)
        .map(|o| match o {
            LinkOut::Tell(NetEvent::StreamStart { id, generation, .. }) => {
                format!("start {} {}", id.0, generation.0)
            }
            LinkOut::Tell(NetEvent::StreamEnd { id, .. }) => format!("end {}", id.0),
            LinkOut::Tell(NetEvent::Part(..)) => "part".into(),
            LinkOut::Tell(NetEvent::TooBig { .. }) => "too big".into(),
            LinkOut::Tell(NetEvent::PairOffer { .. }) => "offer".into(),
            LinkOut::Tell(_) => "tell".into(),
            LinkOut::Note(_) => "note".into(),
            LinkOut::Send(ClientMsg::RequestKeyframe { id, generation }) => {
                format!("ask {} {}", id.0, generation.0)
            }
            LinkOut::Send(ClientMsg::Pong { seq }) => format!("pong {seq}"),
            LinkOut::Send(_) => "send".into(),
            LinkOut::Push { id, frame } => format!("push {} {}", id.0, frame.seq),
            LinkOut::Play(_) => "play".into(),
            LinkOut::Recycle(_) => "recycle".into(),
            LinkOut::Silence => "silence".into(),
            LinkOut::Record(on) => format!("record {on}"),
            LinkOut::Pong(seq) => format!("pc pong {seq}"),
        })
        .collect()
}

/// Feeds `msg` at `now`, expecting the session to go on.
fn go(core: &mut LinkCore, now: Instant, msg: HostMsg, out: &mut Vec<LinkOut>) {
    assert!(matches!(
        core.on_msg(now, msg, out),
        Ok(ControlFlow::Continue(()))
    ));
}

/// The decoder's end of each stream started in `out`, by display, and the list
/// emptied.
fn decoders(out: &mut Vec<LinkOut>) -> Vec<(u32, crate::frames::Frames)> {
    out.drain(..)
        .filter_map(|o| match o {
            LinkOut::Tell(NetEvent::StreamStart { id, frames, .. }) => Some((id.0, frames)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_stream_starts_and_ends() {
    let (mut core, mut out, now) = (core(), Vec::new(), Instant::now());
    go(&mut core, now, start(1, 1), &mut out);
    let mut started = decoders(&mut out);
    assert_eq!(started.len(), 1);
    let (_, frames) = started.remove(0);
    assert!(core.queue(DisplayId(1)).is_some());
    // The end of another generation is not this stream's.
    go(
        &mut core,
        now,
        HostMsg::StreamEnd {
            id: DisplayId(1),
            generation: Gen(0),
        },
        &mut out,
    );
    assert!(said(&mut out).is_empty());
    assert!(!frames.ended());
    go(
        &mut core,
        now,
        HostMsg::StreamEnd {
            id: DisplayId(1),
            generation: Gen(1),
        },
        &mut out,
    );
    assert_eq!(said(&mut out), ["end 1"]);
    assert!(frames.ended(), "the decoder hears the stream is over");
    assert!(core.queue(DisplayId(1)).is_none());
}

/// A new generation ends the stream before it; an older one that comes late is
/// skipped; one too large to decode is told and makes no decoder.
#[test]
fn a_new_start_ends_the_one_before() {
    let (mut core, mut out, now) = (core(), Vec::new(), Instant::now());
    go(&mut core, now, start(1, 2), &mut out);
    go(&mut core, now, start(1, 3), &mut out);
    assert_eq!(said(&mut out), ["start 1 2", "end 1", "start 1 3"]);
    go(&mut core, now, start(1, 2), &mut out);
    assert!(said(&mut out).is_empty());
    let huge = HostMsg::StreamStart {
        id: DisplayId(2),
        generation: Gen(1),
        w: 640,
        h: 360,
        codec: Codec::H265,
    };
    go(&mut core, now, huge, &mut out);
    assert_eq!(said(&mut out), ["too big"]);
    assert!(core.queue(DisplayId(2)).is_none());
}

/// A frame goes to its decoder moved, its bytes where they came: the session copies
/// nothing of a picture.
#[test]
fn a_frame_is_moved_to_its_decoder() {
    let (mut core, mut out, now) = (core(), Vec::new(), Instant::now());
    go(&mut core, now, start(1, 1), &mut out);
    let _decoder = decoders(&mut out);
    let msg = frame(1, 0, true);
    let HostMsg::Frame { data, .. } = &msg else {
        unreachable!()
    };
    let bytes = data.as_ptr();
    go(&mut core, now, msg, &mut out);
    let [LinkOut::Push { id, frame }] = &out[..] else {
        panic!("not one push: {:?}", said(&mut out))
    };
    assert_eq!(*id, DisplayId(1));
    assert!(std::ptr::eq(frame.data.as_ptr(), bytes));
    assert_eq!(frame.received, now);
}

/// Frames before the stream's first keyframe are skipped and a keyframe is asked
/// for, not again within `ASK_AGAIN`, and then once its time comes even with no
/// frame. A decoder behind asks for one too.
#[test]
fn a_keyframe_is_asked_for() {
    let (mut core, mut out, now) = (core(), Vec::new(), Instant::now());
    go(&mut core, now, start(1, 1), &mut out);
    let _decoder = decoders(&mut out);
    go(&mut core, now, frame(1, 1, false), &mut out);
    assert_eq!(said(&mut out), ["ask 1 1"]);
    assert_eq!(core.ask_at(), None);
    let soon = now + Duration::from_millis(100);
    go(&mut core, soon, frame(1, 2, false), &mut out);
    assert!(said(&mut out).is_empty(), "held back");
    assert_eq!(core.ask_at(), Some(now + ASK_AGAIN));
    core.quiet(soon, &mut out);
    assert!(said(&mut out).is_empty());
    core.quiet(now + ASK_AGAIN, &mut out);
    assert_eq!(said(&mut out), ["ask 1 1"]);
    assert_eq!(core.ask_at(), None);
    let later = now + ASK_AGAIN * 2;
    go(&mut core, later, frame(1, 3, true), &mut out);
    assert_eq!(said(&mut out), ["push 1 3"]);
    // Its decoder did not take a frame: frames wait for the next keyframe.
    core.behind(DisplayId(1), later, &mut out);
    assert_eq!(said(&mut out), ["ask 1 1"]);
    go(&mut core, later, frame(1, 4, false), &mut out);
    assert!(said(&mut out).is_empty());
}

/// A frame lost before the snapshot makes its stream ask for a keyframe once it
/// started.
#[test]
fn a_stream_that_lost_a_frame_before_the_snapshot_asks() {
    let (mut core, mut out, now) = (core(), Vec::new(), Instant::now());
    go(&mut core, now, start(1, 1), &mut out);
    let _decoder = decoders(&mut out);
    let mut lost = vec![(DisplayId(1), Gen(1)), (DisplayId(2), Gen(1))];
    core.lost_before(&mut lost, now, &mut out);
    assert_eq!(said(&mut out), ["ask 1 1"]);
    assert!(lost.is_empty());
}

/// The microphone records while the PC wants it, the user's switch is on and the
/// session has the media; it stops when any of them stops, and with the session.
#[test]
fn the_microphone_goes_on_and_off() {
    let (mut core, mut out, now) = (core(), Vec::new(), Instant::now());
    core.media(true, false);
    go(&mut core, now, mic(true), &mut out);
    assert_eq!(said(&mut out), ["part"], "the switch is off");
    core.media(true, true);
    go(&mut core, now, HostMsg::Ping { seq: 1 }, &mut out);
    assert_eq!(said(&mut out), ["record true", "pong 1"]);
    go(&mut core, now, mic(false), &mut out);
    assert_eq!(said(&mut out), ["part", "record false"]);
    go(&mut core, now, mic(true), &mut out);
    assert_eq!(said(&mut out), ["part", "record true"]);
    // Another session took the media.
    core.media(false, true);
    go(&mut core, now, HostMsg::Pong { seq: 2 }, &mut out);
    assert_eq!(said(&mut out), ["record false", "pc pong 2"]);
    core.media(true, true);
    go(&mut core, now, HostMsg::Ping { seq: 3 }, &mut out);
    assert_eq!(said(&mut out), ["record true", "pong 3"]);
    core.end(&mut out);
    assert_eq!(said(&mut out), ["record false"]);
}

/// Only the session with the media plays the PC's sound; another one gives each
/// slice back to be received into.
#[test]
fn sound_plays_in_the_session_with_the_media() {
    let (mut core, mut out, now) = (core(), Vec::new(), Instant::now());
    let audio = || HostMsg::Audio {
        seq: 0,
        at: 0,
        pcm: vec![0; 8],
    };
    go(&mut core, now, audio(), &mut out);
    assert_eq!(said(&mut out), ["recycle"]);
    core.media(true, false);
    go(&mut core, now, audio(), &mut out);
    assert_eq!(said(&mut out), ["play"]);
}

/// A part the state refuses ends the session at once, and every stream and the
/// microphone end with it, in the order of their displays.
#[test]
fn an_early_error_ends_every_stream() {
    let (mut core, mut out, now) = (core(), Vec::new(), Instant::now());
    core.media(true, true);
    go(&mut core, now, mic(true), &mut out);
    go(&mut core, now, start(2, 1), &mut out);
    go(&mut core, now, start(1, 1), &mut out);
    let started = decoders(&mut out);
    let stray = HostMsg::Focus {
        part: Focus {
            display: Some(DisplayId(9)),
        },
    };
    assert!(core.on_msg(now, stray, &mut out).is_err());
    assert_eq!(said(&mut out), ["record false", "end 1", "end 2"]);
    assert!(started.iter().all(|(_, frames)| frames.ended()));
    // Nothing is left to end.
    core.end(&mut out);
    assert!(said(&mut out).is_empty());
}

/// The PC's goodbye ends the session and its streams; a PC that forgot this headset
/// has the user asked before pairing again.
#[test]
fn a_goodbye_ends_every_stream() {
    let (mut core, mut out, now) = (core(), Vec::new(), Instant::now());
    go(&mut core, now, start(1, 1), &mut out);
    let _decoder = decoders(&mut out);
    let bye = HostMsg::Goodbye {
        reason: PcGoodbye::Forgotten.code(),
    };
    assert!(matches!(
        core.on_msg(now, bye, &mut out),
        Ok(ControlFlow::Break(()))
    ));
    assert_eq!(said(&mut out), ["offer", "end 1"]);
    assert_eq!(core.goodbye(), Some(PcGoodbye::Forgotten));
}
