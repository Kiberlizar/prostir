//! What the PC's video and sound allocate on their way from the router to the socket,
//! counted for every frame and slice. The headset has the same kind of test
//! (`crates/prostir-client/tests/frame_allocations.rs`); here the rule is the PC's
//! (AGENTS.md, code rule 5: no new `Vec`, `String` or `Box` for each frame, packet or
//! sound slice), and the numbers below are what the code takes today: each limit
//! that is not zero says which copy it is and which issue removes it. When a change lowers a
//! number, lower its limit in the same change, so nothing can take the room it frees.
//!
//! Where it starts: an encoded frame enters at [`Router::stream_event`] with its
//! stream's sender, as the appsink's callback in `encoder.rs` gives it
//! (`EncoderEvent::Frame`, its bytes in a `Vec`),
//! and a slice of sound at [`Router::send_audio`], as the capture gives it. That
//! callback needs a GStreamer pipeline and runs on a thread of GStreamer's, so it is not
//! driven here: its own copy (`map.as_slice().to_vec()`, one allocation of the frame's
//! size for every frame, #385) happens before the point where counting starts and is
//! not in any number below. The test makes each input before it takes the first
//! reading, as the callback has made it by then.
//!
//! Where it ends: the socket. The writer of each session (`session/link.rs`) takes the
//! next packet from the outbox with [`Outbox::next`] and sends it with [`Lanes::send`];
//! most cases here give it a fake socket that takes the packets and counts them. One
//! case (`video_through_the_encrypting_socket`) gives it the program's own: Noise
//! encryption over a connection to a thread of the test. That sender copies each
//! packet into one buffer made for the connection and seals it into another, so it
//! takes no memory for a packet and no allocator sees the copy: the two give the same
//! numbers, and the copy at encryption is not a number of its own.
//!
//! How the counting is kept to the measured part: the allocator of the unit tests
//! (`alloc_count.rs`) counts on the thread that allocates, and the test reads the
//! count of its own thread just before and just after the work of one frame. The other
//! tests' threads, GStreamer's threads and the test harness cannot add to it, and
//! neither can the test's own building of inputs and checking of results, which happen
//! outside the two readings. In the program the router's part (the encoder's thread)
//! and the writer's part (the session's writer thread) run on two threads; here one
//! thread runs both, one after the other, and a frame costs what both took.
//!
//! The outbox's `try_next` is what the writer's `next` is without waiting and without
//! the ping that comes every second, so the test drives the writer through it: a
//! module under `outbox` can reach it, which is why the test lives here.
//!
//! A frame that is not a keyframe and waits more than `MAX_AGE` (120 ms) between the
//! router and `try_next` is dropped by the outbox, so a stall that long on a loaded
//! machine would fail `assert_delivered`; it cannot make the test pass wrongly.

use std::collections::BTreeSet;
use std::io;
use std::sync::Arc;

use prostir_proto::link::{Class, LinkInfo, RecordSender};
use prostir_proto::state::{Decoder, Gen, HeadsetCaps};
use prostir_proto::{AUDIO_CHANNELS, AUDIO_RATE, Codec, HostMsg};

use super::{Lanes, Outbox};
use crate::alloc_count::Tally;
use crate::encoder::{EncoderEvent, FrameTiming};
use crate::events::SessionId;
use crate::router::{Route, Router, Routes, StreamTx};
use crate::screen::ScreenId;

/// The size of an encoded frame in these tests: about what 2560x1440 at 60 frames a
/// second takes at 20 Mbit/s. A copy of one is far more than every other number
/// below, so a bytes limit tells it from the small allocations at a glance.
const FRAME: usize = 40_000;
/// Frames pushed before counting starts, so what grows to its size (the queues, the
/// maps, the router's list of the streams' sessions) has grown. It is more than two
/// turns of the room for sent frames (`outbox/sent.rs`, 256 of them), so
/// counting starts with frames taking the place of older ones.
const WARM_UP: usize = 600;
/// Frames or slices counted.
const COUNTED: usize = 600;
/// Every this many frames is a keyframe, as a stream of a desktop sends them.
const KEYFRAME_EVERY: usize = 60;
/// Every this many frames each headset reports one shown (`FrameShown`): about every
/// 100 ms at 120 frames a second, as often as a headset reports.
const SHOWN_EVERY: usize = 12;
/// A slice of 10 ms of the PC's sound: 16-bit samples of both channels.
const SLICE: usize = AUDIO_RATE as usize / 100 * 2 * AUDIO_CHANNELS as usize;

/// Flag of a packet's first byte: its last packet of a message (`prostir_proto::packet`).
const LAST: u8 = 2;

/// The socket of a session as the writer sees it: it takes each packet, counts it, and
/// hands it on to `to` if there is one (a real connection, in one test).
#[derive(Default)]
struct Socket {
    /// Packets taken.
    packets: u64,
    /// Messages whose last packet came.
    messages: u64,
    /// Bytes of all packets, their headers too.
    bytes: u64,
    to: Option<Box<dyn RecordSender>>,
}

impl RecordSender for Socket {
    fn send(&mut self, lane: u8, class: Class, parts: &[&[u8]]) -> io::Result<()> {
        self.packets += 1;
        self.bytes += parts.iter().map(|p| p.len() as u64).sum::<u64>();
        // The first part is the packet's header: its flags, then its lane.
        if parts
            .first()
            .and_then(|header| header.first())
            .is_some_and(|flags| flags & LAST != 0)
        {
            self.messages += 1;
        }
        match &mut self.to {
            Some(to) => to.send(lane, class, parts),
            None => Ok(()),
        }
    }

    fn finish(&mut self) -> io::Result<()> {
        self.to.as_mut().map_or(Ok(()), |to| to.finish())
    }

    fn set_pace(&mut self, _bytes_per_sec: u64) {}

    fn link_info(&mut self) -> Option<LinkInfo> {
        None
    }
}

/// What a session's writer thread holds: the outbox it takes from, the messages it
/// has started, and its socket.
struct Session {
    outbox: Arc<Outbox>,
    lanes: Lanes,
    socket: Socket,
}

impl Session {
    /// Sends everything queued, packet after packet, as the writer does.
    fn write(&mut self) {
        while let Some(pick) = self.outbox.try_next(&mut self.lanes) {
            self.lanes
                .send(pick, &mut self.socket)
                .expect("the fake socket takes every packet");
        }
    }
}

/// A router with one stream and some sessions of worn headsets, each with an outbox
/// of its own.
struct Rig {
    router: Router,
    id: ScreenId,
    /// The stream's sender, as its encoder holds it.
    stream: Arc<StreamTx>,
    sessions: Vec<Session>,
}

impl Rig {
    fn new(sessions: u64) -> Self {
        let router = Router::new();
        let id = ScreenId::saved(1);
        let stream = router.add_stream(id, Codec::H264, "test".into());
        router.stream_event(
            &stream,
            EncoderEvent::Size {
                width: 2560,
                height: 1440,
                kbps: 20_000,
                sharpens: false,
            },
        );
        let sessions: Vec<Session> = (1..=sessions)
            .map(|_| Session {
                outbox: Arc::new(Outbox::default()),
                lanes: Lanes::default(),
                socket: Socket::default(),
            })
            .collect();
        let rig = Self {
            router,
            id,
            stream,
            sessions,
        };
        rig.route(|_| false);
        rig
    }

    /// The control loop's route table for the sessions, each headset on the head and
    /// told of the stream's display, and of another that does not stream where `more`
    /// says (by the session's number, from 1).
    fn route(&self, more: impl Fn(SessionId) -> bool) {
        let caps = HeadsetCaps {
            decoders: vec![Decoder {
                codec: 0,
                max_w: 7680,
                max_h: 4320,
            }],
            ..HeadsetCaps::default()
        };
        let routes = (1..)
            .zip(&self.sessions)
            .map(|(session, s)| {
                let mut published = BTreeSet::from([self.id]);
                if more(session) {
                    published.insert(ScreenId::saved(2));
                }
                let route = Route {
                    tx: Arc::clone(&s.outbox),
                    headset: caps.clone(),
                    worn: true,
                    published,
                };
                (session, route)
            })
            .collect();
        let _ = self.router.set_routes(Arc::new(Routes::new(routes)));
    }

    /// Frame `n` of the stream, as the encoder's callback gives it to the router.
    fn frame(&self, n: usize) -> EncoderEvent {
        EncoderEvent::Frame {
            pts_us: n as u64 * 16_667,
            keyframe: n.is_multiple_of(KEYFRAME_EVERY),
            data: vec![0x5a; FRAME],
            timing: Some(FrameTiming {
                encode_us: 3_000,
                repeat: false,
            }),
        }
    }

    /// Every session's writer sends what waits for it.
    fn write(&mut self) {
        for session in &mut self.sessions {
            session.write();
        }
    }

    /// What the sockets got so far: messages and bytes, for each session.
    fn sent(&self) -> Vec<(u64, u64)> {
        self.sessions
            .iter()
            .map(|s| (s.socket.messages, s.socket.bytes))
            .collect()
    }
}

/// What `count` rounds of `work` allocated, each round with the input `make` made for
/// it before counting began, and what each session's socket got in them: messages
/// and bytes.
fn counted<I>(
    rig: &mut Rig,
    count: usize,
    mut make: impl FnMut(&Rig, usize) -> I,
    work: impl Fn(&Router, ScreenId, I),
) -> (Tally, Vec<(u64, u64)>) {
    let sent_before = rig.sent();
    let mut total = Tally {
        allocations: 0,
        bytes: 0,
    };
    for n in 0..count {
        let input = make(rig, n);
        let before = Tally::now();
        work(&rig.router, rig.id, input);
        rig.write();
        let taken = Tally::now().since(before);
        total.allocations += taken.allocations;
        total.bytes += taken.bytes;
    }
    let sent = rig
        .sent()
        .into_iter()
        .zip(sent_before)
        .map(|((m, b), (m0, b0))| (m - m0, b - b0))
        .collect();
    (total, sent)
}

/// The most that may be allocated in a run of [`COUNTED`] frames or slices.
struct Limit {
    allocations: u64,
    bytes: u64,
}

/// Fails if `taken` is over `limit`. The numbers are always printed (`cargo test --
/// --nocapture`), so a run shows what each frame costs even when it passes.
fn within(what: &str, taken: Tally, limit: &Limit) {
    println!(
        "{what}: {} allocations and {} bytes in {COUNTED} ({:.2} allocations and {} bytes each)",
        taken.allocations,
        taken.bytes,
        taken.allocations as f64 / COUNTED as f64,
        taken.bytes / COUNTED as u64,
    );
    assert!(
        taken.allocations <= limit.allocations,
        "{what}: {} allocations in {COUNTED}, the limit is {} (a new allocation for every one \
         adds {COUNTED})",
        taken.allocations,
        limit.allocations,
    );
    assert!(
        taken.bytes <= limit.bytes,
        "{what}: {} bytes allocated in {COUNTED}, the limit is {} (a copy of every frame \
         adds {})",
        taken.bytes,
        limit.bytes,
        COUNTED * FRAME,
    );
}

// The limits, from what the code allocates today. Each part is one thing the code does,
// counted over COUNTED (600) frames or slices of the run, for a session it goes to.

/// The fields before a frame's data: `HostMsg::encode` (prostir-proto) writes them
/// into an array, and `Encoded` keeps them in one, so they take no memory (#656).
const FRAME_HEADERS: u64 = 0;
/// The frames sent to a session (`Delivery::sent` in its outbox): a room of fixed
/// size taken when the headset gets the stream, each frame in the place of one 256
/// frames older, so a frame takes no memory (#656).
const SENT_MAP_NODES: u64 = 0;
/// Bytes of the two above, for a session.
const SMALL_BYTES: u64 = 0;
/// A copy of a frame's bytes for every session but the last, which takes the frame
/// itself: `Outbox::deliver_frame`'s `data.clone()`. #386 shares one reference
/// instead.
const FRAME_COPIES: u64 = COUNTED as u64;

/// What `sessions` sessions may take for a run of frames.
fn video_limit(sessions: u64) -> Limit {
    let copied = sessions - 1;
    Limit {
        allocations: sessions * (FRAME_HEADERS + SENT_MAP_NODES) + copied * FRAME_COPIES,
        bytes: sessions * SMALL_BYTES + copied * FRAME_COPIES * FRAME as u64,
    }
}

/// A copy of a slice of sound for every session but the last: `send_audio`'s
/// `pcm.clone()`. #387 shares the slice. The slice itself comes from the capture
/// (a `Vec` for each, also #387), before the router and so not counted here.
const SLICE_COPIES: u64 = COUNTED as u64;

/// What `sessions` sessions may take for a run of slices of sound. The outbox keeps
/// the slices in a queue that is full-grown after the warm-up, and a slice's header
/// is an array, so the first session costs no allocation at all.
fn sound_limit(sessions: u64) -> Limit {
    let copied = sessions - 1;
    Limit {
        allocations: copied * SLICE_COPIES,
        bytes: copied * SLICE_COPIES * SLICE as u64,
    }
}

/// Every session's socket got `count` messages and at least `bytes` bytes for each.
fn assert_delivered(what: &str, sent: &[(u64, u64)], count: usize, bytes: usize) {
    for (session, &(got_messages, got_bytes)) in sent.iter().enumerate() {
        assert_eq!(
            got_messages, count as u64,
            "{what}: session {session} got every message, whole"
        );
        assert!(
            got_bytes >= bytes as u64,
            "{what}: session {session} got {got_bytes} bytes, fewer than the {bytes} sent"
        );
    }
}

/// Frames pushed to the sessions of `rig`: the warm-up first (its first frame is a
/// keyframe, which starts the stream in each headset), then the frames that count.
/// Every [`SHOWN_EVERY`] frames each headset reports the frame just pushed shown, so
/// what a report takes counts too. With `retable`, the control loop hands the router
/// new route tables in the warm-up: the last headset is told of a display more (one
/// that does not stream) and then no more, so its frames go on numbered as before.
fn push_video(rig: &mut Rig, retable: bool) {
    let sessions = rig.sessions.len() as u64;
    // The first frame starts the stream: each session's generation is in its
    // `StreamStart`. Those messages are read here, not sent to the socket.
    rig.router.stream_event(&rig.stream, rig.frame(0));
    let generations: Vec<Gen> = rig
        .sessions
        .iter()
        .map(|s| {
            s.outbox
                .sent()
                .iter()
                .find_map(|m| match m {
                    HostMsg::StreamStart { generation, .. } => Some(*generation),
                    _ => None,
                })
                .expect("the first frame starts the stream in every session")
        })
        .collect();
    // Frame `n` of the run is frame `n` of each session's stream: none is dropped. Each
    // session's reader hands its headset's report to its own outbox.
    let outboxes: Vec<Arc<Outbox>> = rig.sessions.iter().map(|s| Arc::clone(&s.outbox)).collect();
    let stream = Arc::clone(&rig.stream);
    let push = |router: &Router, id: ScreenId, (event, n): (EncoderEvent, usize)| {
        router.stream_event(&stream, event);
        if n.is_multiple_of(SHOWN_EVERY) {
            for (outbox, &generation) in outboxes.iter().zip(&generations) {
                outbox.frame_shown(id.wire(), generation, n as u32);
            }
        }
    };
    let last = sessions;
    let warm_up = |rig: &Rig, n: usize| {
        if retable && n == WARM_UP / 2 {
            rig.route(|session| session == last);
        }
        if retable && n == WARM_UP / 2 + 5 {
            rig.route(|_| false);
        }
        (rig.frame(1 + n), 1 + n)
    };
    let _ = counted(rig, WARM_UP - 1, warm_up, push);
    // The numbering goes on, so a keyframe still comes every 60th frame.
    let (taken, sent) = counted(
        rig,
        COUNTED,
        |rig, n| (rig.frame(WARM_UP + n), WARM_UP + n),
        push,
    );
    assert_delivered("video", &sent, COUNTED, COUNTED * FRAME);
    within(
        &format!("video to {sessions} session(s)"),
        taken,
        &video_limit(sessions),
    );
}

fn video(sessions: u64) {
    push_video(&mut Rig::new(sessions), false);
}

/// A slice of sound that is not silence (silence is held back after 200 ms of it).
fn loud(_: &Rig, _: usize) -> Vec<u8> {
    vec![0x11; SLICE]
}

fn play(router: &Router, _: ScreenId, pcm: Vec<u8>) {
    router.send_audio(pcm);
}

/// Slices of sound pushed to `sessions` sessions.
fn sound(sessions: u64) {
    let mut rig = Rig::new(sessions);
    let _ = counted(&mut rig, WARM_UP, loud, play);
    let (taken, sent) = counted(&mut rig, COUNTED, loud, play);
    assert_delivered("sound", &sent, COUNTED, COUNTED * SLICE);
    within(
        &format!("sound to {sessions} session(s)"),
        taken,
        &sound_limit(sessions),
    );
}

#[test]
fn video_to_one_session() {
    video(1);
}

#[test]
fn video_to_two_sessions() {
    video(2);
}

/// New route tables in the warm-up change nothing of what a frame costs after.
#[test]
fn video_to_two_sessions_after_new_route_tables() {
    push_video(&mut Rig::new(2), true);
}

#[test]
fn sound_to_one_session() {
    sound(1);
}

#[test]
fn sound_to_two_sessions() {
    sound(2);
}

/// The writer's own socket, in place of the fake: the frames of one session go through
/// the program's encryption and a real connection over the loopback address, read by
/// a thread that is the headset's end. It takes no memory of its own: the numbers are
/// those of the fake socket, so encrypting a frame (a copy into the connection's
/// buffer, then sealing into another) allocates nothing, and no allocation per frame
/// can come in there unseen either.
#[test]
fn video_through_the_encrypting_socket() {
    use prostir_proto::link::tcp::{Accepted, NoiseTcp, Plain};
    use prostir_proto::secure::Identity;
    use std::net::{TcpListener, TcpStream};

    let listener = TcpListener::bind("127.0.0.1:0").expect("the loopback address is there");
    let addr = listener
        .local_addr()
        .expect("a bound listener has its address");
    let headset = std::thread::spawn(move || {
        let identity = Identity::generate().expect("a new key pair");
        let stream = TcpStream::connect(addr).expect("the listener waits");
        let mut link = NoiseTcp::connect(stream, &identity, Arc::new(Plain), |_| true)
            .expect("the handshake with the PC's end");
        let mut records = 0u64;
        while link.receiver.recv().is_ok() {
            records += 1;
        }
        records
    });
    let (stream, _) = listener.accept().expect("the headset's end connects");
    let identity = Identity::generate().expect("a new key pair");
    let Accepted::Link(link) = NoiseTcp::accept(stream, &identity, Arc::new(Plain))
        .expect("the handshake with the headset's end")
    else {
        panic!("the headset's end is of the current suite");
    };

    let mut rig = Rig::new(1);
    rig.sessions[0].socket.to = Some(link.sender);
    push_video(&mut rig, false);

    // The writer sends no more: the headset's end reads the end after the last record.
    let socket = &mut rig.sessions[0].socket;
    socket.finish().expect("the connection takes the end");
    let records = headset.join().expect("the headset's end reads to the end");
    assert_eq!(
        records, socket.packets,
        "the headset's end read every packet the writer sent"
    );
}

/// The first slice of sound after a gap of silence (200 ms of it and more is held
/// back) comes with two slices of silence before it, which fill the headset's player.
/// Each is a new `Vec` of zeros for every session, and the slice itself is copied for
/// every session but the last. This runs once for each gap, not for each slice, so it
/// is pinned as it is, with #387, which removes both.
#[test]
fn sound_after_a_gap() {
    let mut rig = Rig::new(2);
    let _ = counted(&mut rig, WARM_UP, loud, play);
    // Silence, enough of it that the router holds the slices back.
    let _ = counted(&mut rig, 40, |_, _| vec![0; SLICE], play);
    let (taken, sent) = counted(&mut rig, 1, loud, play);
    // The two slices of silence and the sound, to each session.
    assert_delivered("sound after a gap", &sent, 3, 3 * SLICE);
    println!(
        "sound after a gap, 2 sessions: {} allocations and {} bytes",
        taken.allocations, taken.bytes
    );
    // Two slices of zeros for each session (two sessions), and one copy of the slice.
    let (primed, sessions) = (2, 2);
    assert!(
        taken.allocations <= primed * sessions + 1,
        "{} allocations for the first slice after a gap, the limit is {}",
        taken.allocations,
        primed * sessions + 1,
    );
    assert!(
        taken.bytes <= (primed * sessions + 1) * SLICE as u64,
        "{} bytes for the first slice after a gap, the limit is {}",
        taken.bytes,
        (primed * sessions + 1) * SLICE as u64,
    );
}
