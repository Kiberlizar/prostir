//! One connection's session and pairing, run on a link wired by hand: the test is the
//! PC (an in-memory link), and the network thread's mailbox and the core's events are
//! read in the test. What a real connection does in the same few microseconds (a Forget
//! between two of its lines, a snapshot that came before the connection was left) is
//! here put in an order that is certain.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use prostir_proto::HeadsetGoodbye;
use prostir_proto::link::memory;
use prostir_proto::link::{Class, Link, PeerInfo, Via};
use prostir_proto::packet::{self, lane};
use prostir_proto::secure::{Pairing, confirmation};
use prostir_proto::state::{HeadsetState, PcInfo, PcState};

use super::*;
use crate::net::{Media, MediaSource};

/// No sound and no microphone: these sessions play nothing.
struct Silent;

impl Media for Silent {
    fn play(&mut self, _pcm: Vec<u8>) {}

    fn played(&mut self) -> Option<Vec<u8>> {
        None
    }

    fn silence(&mut self) {}

    fn record(&mut self, _on: bool, _up: &Feedback) {}

    fn mic_allowed(&self) -> bool {
        false
    }
}

struct SilentSource;

impl MediaSource for SilentSource {
    fn open(&self) -> Box<dyn Media> {
        Box::new(Silent)
    }
}

/// The code the headset shows, which the test's PC knows.
const CODE: &str = "123456";

/// A connection to a PC whose key is `PC_KEY`, the PC's end being the test's.
struct Rig {
    conn: Conn,
    wire: Wire,
    /// The PC's end of the link.
    pc: Link,
    shared: Arc<Shared>,
    /// What the connection told the network thread.
    inbox: Receiver<Inbox>,
    /// What it told the core.
    events: Receiver<NetEvent>,
    /// Whether the connection's socket was shut (as `Current::leave` does without a
    /// session open).
    shut: Arc<AtomicBool>,
}

const PC_KEY: [u8; 32] = [9; 32];

impl Rig {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("prostir-link-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (inbox_tx, inbox) = mpsc::channel();
        let (events_tx, events) = mpsc::channel();
        let shared = Arc::new(Shared {
            identity: prostir_files::identity(&dir.join("identity")).unwrap(),
            name: "Test headset".into(),
            pairing_code: || CODE.into(),
            headset: Mutex::new(HeadsetState::default()),
            media_to: Mutex::new(None),
            media: Arc::new(SilentSource),
            inbox: inbox_tx,
            events: events_tx,
            registry: Mutex::default(),
            quitting: AtomicBool::new(false),
        });
        let _ = std::fs::remove_dir_all(&dir);
        let (ours, pc) = memory::pair(64);
        // Shutting the socket ends nothing here: as with TCP, what the PC sent before
        // is still read.
        let shut = Arc::new(AtomicBool::new(false));
        let closer = {
            let shut = Arc::clone(&shut);
            Closer::new(move || shut.store(true, Ordering::SeqCst))
        };
        let wire = Wire {
            receiver: ours.receiver,
            packets: HostMsg::assembler(),
            pending: VecDeque::new(),
            skipped: 0,
            feedback: Feedback::start(ours.sender, ours.closer, &shared).unwrap(),
            peer: PeerInfo {
                key: PC_KEY,
                binding: Vec::new(),
                via: Via::Network,
            },
        };
        let addr: SocketAddr = (Ipv4Addr::LOCALHOST, 4000).into();
        let mut conn = Conn {
            d: Dial {
                step: StepId(1),
                to: Dest::Addr(addr),
                last: None,
                pair: None,
                takes: Takes::Any,
                pc_shows_code: false,
                host_file: None,
                busy: Vec::new(),
                setup_within: SETUP_WITHIN,
                shared: Arc::clone(&shared),
            },
            addr,
            current: Arc::new(Current::new(closer)),
            began: Instant::now(),
            ended: Ended::default(),
            pc: None,
            claimed: None,
            told: false,
        };
        // The connection has taken its PC, as `until_welcome` does before anything else
        // is asked of it.
        assert_eq!(shared.claim(&PC_KEY, &conn.current), Some(false));
        conn.claimed = Some(PcId::of(&PC_KEY));
        Self {
            conn,
            wire,
            pc,
            shared,
            inbox,
            events,
            shut,
        }
    }

    /// The PC says `msg`.
    fn pc_says(&mut self, msg: HostMsg) {
        let msg = msg.encode().unwrap();
        packet::send_whole(
            &mut *self.pc.sender,
            lane::CONTROL,
            Class::Reliable,
            msg,
            1200,
        )
        .unwrap();
    }

    /// The PC's snapshot of itself, which names it `name`.
    fn pc_sends_snapshot(&mut self, name: &str) {
        let state = PcState {
            info: Some(PcInfo {
                name: name.into(),
                app: "0.2.0".into(),
                language: "en".into(),
                os: state::os::LINUX,
                desktop: "Test".into(),
            }),
            ..PcState::default()
        };
        self.pc_says(state.snapshot().unwrap());
    }

    /// What the connection told the network thread, but its threads.
    fn told_the_network(&self) -> Vec<Inbox> {
        self.inbox
            .try_iter()
            .filter(|news| !matches!(news, Inbox::Thread(_)))
            .collect()
    }

    /// Whether the core was told the session with the PC is open.
    fn told_connected(&self) -> bool {
        self.events
            .try_iter()
            .any(|e| matches!(e, NetEvent::Connected { .. }))
    }
}

/// The PC's snapshot is read after the connection was left (a Forget of the PC, the
/// app closing): as TCP does, the socket still gives what came before it was shut.
/// The session must not open on it, or the core hears of a session with a PC that was
/// just forgotten, until the first read fails. Nor does it count as a session that
/// opened (the search would connect again at once), or keep the PC's address and name.
#[test]
fn a_snapshot_read_after_the_connection_was_left_opens_no_session() {
    for left in [false, true] {
        let mut rig = Rig::new(&format!("left-{left}"));
        rig.conn.ended.paired = true;
        rig.pc_sends_snapshot("Desk");
        // Whatever the session reads next ends it.
        rig.pc.sender.finish().unwrap();
        if left {
            rig.conn.current.leave(HeadsetGoodbye::Forgotten);
            assert!(rig.shut.load(Ordering::SeqCst), "the connection was shut");
        }
        let outcome = session(&mut rig.conn, &mut rig.wire, None);
        assert_eq!(
            rig.told_connected(),
            !left,
            "told a session open (left: {left})"
        );
        assert_eq!(
            rig.conn.current.is_open(),
            !left,
            "a session open (left: {left})"
        );
        // Left: ends with nothing wrong; else the end of the link is the error.
        assert_eq!(outcome.is_ok(), left, "{outcome:?}");
        assert_eq!(
            rig.conn.ended.opened, !left,
            "counted as opened (left: {left})"
        );
        let news = rig.told_the_network();
        let seen = news.iter().any(|n| matches!(n, Inbox::Seen { .. }));
        let named = news.iter().any(|n| matches!(n, Inbox::Named { .. }));
        assert_eq!(
            (seen, named),
            (!left, !left),
            "address and name (left: {left})"
        );
    }
}

/// The session of a PC just paired with gives the PC's own name as a rename (`Named`),
/// which keeps a PC only if it is still kept; as `Trusted` it would add the PC, and one
/// forgotten meanwhile would be back (the network thread's own handling is in
/// `a_name_after_a_forget_does_not_bring_the_pc_back`).
#[test]
fn a_just_paired_pcs_session_names_it_by_a_rename() {
    let mut rig = Rig::new("named");
    rig.conn.ended.paired = true;
    rig.pc_sends_snapshot("Desk");
    rig.pc.sender.finish().unwrap();
    let _ = session(&mut rig.conn, &mut rig.wire, None);
    let news = rig.told_the_network();
    assert!(
        news.iter()
            .any(|n| matches!(n, Inbox::Named { key, name } if *key == PC_KEY && name == "Desk")),
        "no rename"
    );
    assert!(
        !news.iter().any(|n| matches!(n, Inbox::Trusted { .. })),
        "the session adds the PC"
    );
}

/// Pairing that ends in the same moment as a Forget of its PC (the Forget handled
/// after the PC's confirmation came): the connection had the PC when it was forgotten,
/// so the registry keeps nothing of the pairing, no news of it goes to the network
/// thread, and the connection ends there (`false`) instead of going on to a session.
/// Without a Forget the PC is trusted, the news goes and the pairing is done (`true`).
#[test]
fn a_pairing_that_ends_after_a_forget_of_its_pc_is_not_kept() {
    for forget in [false, true] {
        let Rig {
            mut conn,
            mut wire,
            pc: mut link,
            shared,
            inbox,
            ..
        } = Rig::new(&format!("pairing-{forget}"));
        let pc = PcId::of(&PC_KEY);
        let own = shared.identity.public;
        let (confirmed_tx, confirmed) = mpsc::channel();
        let (go, go_rx) = mpsc::channel::<()>();
        // The PC, as the PC app pairs: its end of the code, then its confirmation once
        // the test lets it.
        let script = std::thread::spawn(move || {
            let mut packets = ClientMsg::assembler();
            let mut recv = |link: &mut Link| ClientMsg::recv(&mut *link.receiver, &mut packets);
            assert!(matches!(
                recv(&mut link).unwrap(),
                ClientMsg::PairBegin { .. }
            ));
            let (pairing, mine) = Pairing::start(CODE);
            let ClientMsg::PairMsg { msg: theirs } = recv(&mut link).unwrap() else {
                panic!("no pairing message");
            };
            let say = |link: &mut Link, msg: HostMsg| {
                let msg = msg.encode().unwrap();
                packet::send_whole(&mut *link.sender, lane::CONTROL, Class::Reliable, msg, 1200)
                    .unwrap();
            };
            say(&mut link, HostMsg::PairMsg { msg: mine });
            let secret = pairing.finish(&theirs).unwrap();
            assert!(matches!(
                recv(&mut link).unwrap(),
                ClientMsg::PairConfirm { .. }
            ));
            confirmed_tx.send(()).unwrap();
            go_rx.recv_timeout(Duration::from_secs(10)).unwrap();
            let headset = PeerInfo {
                key: own,
                binding: Vec::new(),
                via: Via::Network,
            };
            let tag = confirmation(&secret, "pc", &headset, &PC_KEY);
            say(
                &mut link,
                HostMsg::PairResult {
                    tag: Some(tag),
                    reason: 0,
                },
            );
            link
        });
        let pairing = std::thread::spawn(move || {
            let paired = pair(&mut conn, &mut wire);
            (paired, conn, wire)
        });
        confirmed.recv_timeout(Duration::from_secs(10)).unwrap();
        if forget {
            // As the network thread does it for the Forget command.
            let _ = shared.forget(pc);
        }
        go.send(()).unwrap();
        let (paired, conn, _wire) = pairing.join().unwrap();
        assert_eq!(paired.unwrap(), !forget, "paired (forgot: {forget})");
        assert_eq!(
            conn.ended.paired, !forget,
            "counted as paired (forgot: {forget})"
        );
        let _link = script.join().unwrap();
        let news: Vec<Inbox> = inbox
            .try_iter()
            .filter(|n| matches!(n, Inbox::Trusted { .. }))
            .collect();
        if forget {
            assert!(news.is_empty(), "news of a pairing that was forgotten");
        } else {
            let [Inbox::Trusted { key, .. }] = &news[..] else {
                panic!("the news of the pairing: {} of them", news.len());
            };
            assert_eq!(*key, PC_KEY);
        }
        assert_eq!(shared.trusts(&PC_KEY), !forget, "forgot: {forget}");
    }
}

/// The PC shows the code, and the code is typed the moment the menu asks for it (a
/// script types that fast): the pairing takes it. A code typed before is forgotten
/// before the menu is asked, never after, or the code typed at once would be lost and
/// the pairing would wait for one that never comes.
///
/// The test holds the typed code (its lock) while the pairing starts, so a forget that
/// comes after the asking waits behind the code typed meanwhile, as it can in a real
/// connection.
#[test]
fn a_code_typed_as_soon_as_asked_is_the_one_taken() {
    let Rig {
        mut conn,
        mut wire,
        pc: mut link,
        shared,
        events,
        ..
    } = Rig::new("typed-at-once");
    conn.d.pc_shows_code = true;
    let current = Arc::clone(&conn.current);
    let own = shared.identity.public;
    // The PC, as the PC app pairs when it shows the code.
    let script = std::thread::spawn(move || {
        let mut packets = ClientMsg::assembler();
        let mut recv = |link: &mut Link| ClientMsg::recv(&mut *link.receiver, &mut packets);
        assert!(matches!(
            recv(&mut link).unwrap(),
            ClientMsg::PairBegin {
                headset_shows: false,
                ..
            }
        ));
        let (pairing, mine) = Pairing::start(CODE);
        let ClientMsg::PairMsg { msg: theirs } = recv(&mut link).unwrap() else {
            panic!("no pairing message");
        };
        let say = |link: &mut Link, msg: HostMsg| {
            let msg = msg.encode().unwrap();
            packet::send_whole(&mut *link.sender, lane::CONTROL, Class::Reliable, msg, 1200)
                .unwrap();
        };
        say(&mut link, HostMsg::PairMsg { msg: mine });
        let secret = pairing.finish(&theirs).unwrap();
        assert!(matches!(
            recv(&mut link).unwrap(),
            ClientMsg::PairConfirm { .. }
        ));
        let headset = PeerInfo {
            key: own,
            binding: Vec::new(),
            via: Via::Network,
        };
        let tag = confirmation(&secret, "pc", &headset, &PC_KEY);
        say(
            &mut link,
            HostMsg::PairResult {
                tag: Some(tag),
                reason: 0,
            },
        );
        link
    });
    let mut typed = current.state.lock().unwrap();
    let (done_tx, done) = mpsc::channel();
    let _pairing = std::thread::spawn(move || {
        let paired = pair(&mut conn, &mut wire);
        let _ = done_tx.send(paired.map_err(|e| e.to_string()));
    });
    // Asked while the code is held: typed at once, before the connection goes on.
    let asked = |e: NetEvent| matches!(e, NetEvent::Pairing { code: None, .. });
    if events
        .recv_timeout(Duration::from_millis(200))
        .is_ok_and(asked)
    {
        typed.code = Some(CODE.into());
        drop(typed);
    } else {
        drop(typed);
        assert!(asked(events.recv_timeout(Duration::from_secs(10)).unwrap()));
        current.submit(CODE.into());
    }
    let paired = done
        .recv_timeout(Duration::from_secs(5))
        .expect("the code typed at once was lost: the pairing still waits");
    assert_eq!(paired, Ok(true));
    let _link = script.join().unwrap();
}

/// While the user types the PC's code, only what a PC sends while it pairs is kept
/// (its SPAKE2 message, a refusal): anything else from a PC not trusted yet ends the
/// wait at once, so it cannot fill the memory in the minutes the code may take.
#[test]
fn waiting_for_the_code_keeps_only_pairing_messages() {
    let mut rig = Rig::new("wait-code");
    for seq in 0..50 {
        rig.pc_says(HostMsg::Ping { seq });
    }
    rig.pc.closer.close();
    assert!(matches!(wait_code(&rig.conn, &mut rig.wire), Typed::Gone));
    assert!(
        rig.wire.pending.is_empty(),
        "{} kept",
        rig.wire.pending.len()
    );

    // The PC's message, then its result: kept, and the wait ends at the result.
    let mut rig = Rig::new("wait-code-pairing");
    rig.pc_says(HostMsg::PairMsg { msg: [5; 33] });
    rig.pc_says(HostMsg::PairMsg { msg: [6; 33] });
    assert!(matches!(wait_code(&rig.conn, &mut rig.wire), Typed::Gone));
    assert_eq!(rig.wire.pending.len(), 1, "one SPAKE2 message only");
    let mut rig = Rig::new("wait-code-refused");
    rig.pc_says(HostMsg::PairMsg { msg: [5; 33] });
    rig.pc_says(HostMsg::PairResult {
        tag: None,
        reason: 0,
    });
    assert!(matches!(
        wait_code(&rig.conn, &mut rig.wire),
        Typed::PcGaveUp
    ));
}

/// A refusal to pair is a few texts and its result: a PC that sends more texts before
/// the result is cut off, so it cannot keep the menu showing them.
#[test]
fn a_refusal_takes_a_few_texts_at_most() {
    for (texts, refused) in [
        (1, true),
        (REFUSAL_MESSAGES, true),
        (REFUSAL_MESSAGES + 2, false),
    ] {
        let mut rig = Rig::new(&format!("refusal-{texts}"));
        for _ in 0..texts {
            rig.pc_says(HostMsg::Error { text: "No".into() });
        }
        rig.pc_says(HostMsg::PairResult {
            tag: None,
            reason: 0,
        });
        let said = pc_refused(&mut rig.conn, &mut rig.wire, true);
        assert_eq!(said.is_ok(), refused, "{texts} texts: {said:?}");
    }
}

/// Pairing has a time in all, not only for each read: a PC that holds it (answering
/// nothing here, each read being allowed minutes) is let go once that time passed,
/// whichever side shows the code; the connection is closed.
#[test]
fn pairing_ends_when_its_time_passed() {
    for pc_shows_code in [false, true] {
        let mut rig = Rig::new(&format!("pair-within-{pc_shows_code}"));
        rig.conn.d.pc_shows_code = pc_shows_code;
        // Closing it ends the link, as a socket's closer does.
        rig.conn.current = Arc::new(Current::new(rig.pc.closer.clone()));
        let Rig {
            mut conn,
            mut wire,
            pc: _link,
            ..
        } = rig;
        let (done_tx, done) = mpsc::channel();
        std::thread::spawn(move || {
            let paired = pair_within(&mut conn, &mut wire, Duration::from_millis(300));
            let _ = done_tx.send(paired.map_err(|e| e.kind()));
        });
        let paired = done
            .recv_timeout(Duration::from_secs(5))
            .expect("the pairing still waits");
        assert_eq!(paired, Err(io::ErrorKind::TimedOut), "{pc_shows_code}");
    }
}

/// Pairing that succeeds once its time ran out (the connection being closed meanwhile)
/// does not go on to a session: it ends as a pairing that took too long. The PC is
/// trusted all the same, so the next dial opens its session.
///
/// The connection's closer only marks it closed here, and the PC answers once it was:
/// the time runs out before the pairing ends, whatever the machine is doing.
#[test]
fn pairing_that_succeeds_after_its_time_ran_out_opens_no_session() {
    let Rig {
        mut conn,
        mut wire,
        pc: mut link,
        shared,
        shut,
        ..
    } = Rig::new("paired-late");
    let own = shared.identity.public;
    let script = std::thread::spawn(move || {
        let mut packets = ClientMsg::assembler();
        let mut recv = |link: &mut Link| ClientMsg::recv(&mut *link.receiver, &mut packets);
        assert!(matches!(
            recv(&mut link).unwrap(),
            ClientMsg::PairBegin { .. }
        ));
        let ClientMsg::PairMsg { msg: theirs } = recv(&mut link).unwrap() else {
            panic!("no pairing message");
        };
        let until = Instant::now() + Duration::from_secs(10);
        while !shut.load(Ordering::SeqCst) {
            assert!(Instant::now() < until, "the pairing's time did not run out");
            std::thread::sleep(Duration::from_millis(5));
        }
        let say = |link: &mut Link, msg: HostMsg| {
            let msg = msg.encode().unwrap();
            packet::send_whole(&mut *link.sender, lane::CONTROL, Class::Reliable, msg, 1200)
                .unwrap();
        };
        let (pairing, mine) = Pairing::start(CODE);
        say(&mut link, HostMsg::PairMsg { msg: mine });
        let secret = pairing.finish(&theirs).unwrap();
        assert!(matches!(
            recv(&mut link).unwrap(),
            ClientMsg::PairConfirm { .. }
        ));
        let headset = PeerInfo {
            key: own,
            binding: Vec::new(),
            via: Via::Network,
        };
        let tag = confirmation(&secret, "pc", &headset, &PC_KEY);
        say(
            &mut link,
            HostMsg::PairResult {
                tag: Some(tag),
                reason: 0,
            },
        );
        link
    });
    let paired = pair_within(&mut conn, &mut wire, Duration::from_millis(100));
    assert_eq!(paired.map_err(|e| e.kind()), Err(io::ErrorKind::TimedOut));
    assert!(conn.ended.paired, "counted as paired");
    assert!(shared.trusts(&PC_KEY), "the PC is trusted");
    let _link = script.join().unwrap();
}

/// A PC that refuses because another headset pairs with it: its words are not shown
/// and no offer asks the user again; the core hears that pairing waits, and the
/// search rests as after any refusal. Any other reason, a new one too, is shown and
/// asks again.
#[test]
fn another_headset_pairing_is_waited_out() {
    for (reason, waits) in [(1, true), (0, false), (2, false), (9, false)] {
        let mut rig = Rig::new(&format!("refusal-reason-{reason}"));
        rig.pc_says(HostMsg::Error {
            text: "Another headset".into(),
        });
        rig.pc_says(HostMsg::PairResult { tag: None, reason });
        assert_eq!(
            pc_refused(&mut rig.conn, &mut rig.wire, true).ok(),
            Some(false)
        );
        assert!(rig.conn.ended.refused.is_some(), "reason {reason}");
        let told: Vec<_> = rig.events.try_iter().collect();
        let busy = told
            .iter()
            .any(|e| matches!(e, NetEvent::PairingBusy { step: StepId(1) }));
        let shown = told.iter().any(|e| matches!(e, NetEvent::HostError(_)));
        let offered = told.iter().any(|e| matches!(e, NetEvent::PairOffer { .. }));
        assert_eq!(
            (busy, shown, offered),
            (waits, !waits, !waits),
            "reason {reason}"
        );
    }
}

/// Frame `seq` of display 1, generation 1, `bytes` long.
fn frame(seq: u32, keyframe: bool, bytes: usize) -> HostMsg {
    HostMsg::Frame {
        id: DisplayId(1),
        generation: Gen(1),
        seq,
        pts_us: 0,
        keyframe,
        data: vec![0; bytes],
    }
}

fn start(generation: u32) -> HostMsg {
    HostMsg::StreamStart {
        id: DisplayId(1),
        generation: Gen(generation),
        w: 640,
        h: 360,
        codec: prostir_proto::Codec::H264,
    }
}

/// The numbers of the frames kept before the snapshot.
fn kept(early: &Early) -> Vec<u32> {
    early
        .msgs
        .iter()
        .filter_map(|m| match m {
            HostMsg::Frame { seq, .. } => Some(*seq),
            _ => None,
        })
        .collect()
}

/// Before the snapshot, a frame beyond what is kept is lost: the frames after it are
/// of no use until a keyframe, so they are dropped too, and the stream is marked to
/// ask for a keyframe; a keyframe is kept again.
#[test]
fn frames_after_one_lost_before_the_snapshot_wait_for_a_keyframe() {
    let now = Instant::now();
    let mut early = Early::default();
    early.keep(start(1), now).unwrap();
    early.keep(frame(0, true, 10), now).unwrap();
    early.keep(frame(1, false, EARLY_FRAME_BYTES), now).unwrap();
    early.keep(frame(2, false, 10), now).unwrap();
    assert_eq!(kept(&early), [0], "nothing after the frame lost");
    assert_eq!(early.lost, [(DisplayId(1), Gen(1))]);
    early.keep(frame(3, true, 10), now).unwrap();
    early.keep(frame(4, false, 10), now).unwrap();
    assert_eq!(kept(&early), [0, 3, 4], "from the next keyframe on");
    assert!(early.lost.is_empty());
}

/// However small the frames, no more are kept than a set number: each costs memory
/// besides its data.
#[test]
fn tiny_frames_before_the_snapshot_are_counted() {
    let now = Instant::now();
    let mut early = Early::default();
    early.keep(start(1), now).unwrap();
    early.keep(frame(0, true, 1), now).unwrap();
    for seq in 1..(EARLY_FRAMES as u32 * 4) {
        early.keep(frame(seq, false, 1), now).unwrap();
    }
    assert_eq!(kept(&early).len(), EARLY_FRAMES);
}

/// Runs the session of `rig` on a thread of its own while `pc` (the PC's side) runs on
/// this one; the session's outcome.
fn with_session(rig: &mut Rig, pc: impl FnOnce(&mut Link)) -> io::Result<()> {
    let Rig {
        conn,
        wire,
        pc: link,
        ..
    } = rig;
    std::thread::scope(|s| {
        let session = s.spawn(|| session(conn, wire, None));
        pc(link);
        session.join().unwrap()
    })
}

/// Whether the headset sent the PC a message `want` picks within 5 s (it pings every
/// second meanwhile).
fn headset_sent(link: &mut Link, want: impl Fn(&ClientMsg) -> bool) -> bool {
    let mut packets = ClientMsg::assembler();
    packets.set_limits(ClientMsg::limits(true));
    let until = Instant::now() + Duration::from_secs(5);
    while let Some(left) = until.checked_duration_since(Instant::now()) {
        link.receiver.set_idle_limit(Some(left));
        match ClientMsg::recv(&mut *link.receiver, &mut packets) {
            Ok(msg) if want(&msg) => return true,
            Ok(_) => {}
            Err(_) => return false,
        }
    }
    false
}

/// A frame lost before the snapshot (more than is kept), and one after it: once the
/// session runs, the stream asks the PC for a keyframe at once, and the frame after
/// the lost one never reaches the decoder.
#[test]
fn a_frame_lost_before_the_snapshot_asks_for_a_keyframe() {
    let mut rig = Rig::new("early-lost");
    let say = |link: &mut Link, msg: HostMsg| {
        let msg = msg.encode().unwrap();
        packet::send_whole(&mut *link.sender, 2, Class::Reliable, msg, 60_000).unwrap();
    };
    let _ = with_session(&mut rig, |link| {
        say(link, start(1));
        say(link, frame(0, true, 10));
        say(link, frame(1, false, EARLY_FRAME_BYTES));
        say(link, frame(2, false, 10));
        let state = PcState::default();
        let snapshot = state.snapshot().unwrap().encode().unwrap();
        packet::send_whole(&mut *link.sender, 0, Class::Reliable, snapshot, 1200).unwrap();
        assert!(
            headset_sent(link, |m| matches!(
                m,
                ClientMsg::RequestKeyframe {
                    id: DisplayId(1),
                    generation: Gen(1)
                }
            )),
            "no keyframe asked for"
        );
        link.sender.finish().unwrap();
    });
    let frames = rig
        .events
        .try_iter()
        .find_map(|e| match e {
            NetEvent::StreamStart { frames, .. } => Some(frames),
            _ => None,
        })
        .expect("the stream started");
    let mut seqs = Vec::new();
    while let crate::frames::Taken::Frame(f) = frames.take() {
        seqs.push(f.seq);
    }
    assert_eq!(seqs, [0], "only the keyframe before the loss");
}

/// The start of an older generation that comes after a newer one (its lane was
/// slower) is skipped: the newer stream goes on.
#[test]
fn a_start_older_than_the_stream_is_skipped() {
    let mut rig = Rig::new("older-start");
    rig.pc_sends_snapshot("Desk");
    rig.pc_says(start(5));
    rig.pc_says(start(4));
    rig.pc.sender.finish().unwrap();
    let _ = session(&mut rig.conn, &mut rig.wire, None);
    let streams: Vec<String> = rig
        .events
        .try_iter()
        .filter_map(|e| match e {
            NetEvent::StreamStart { generation, .. } => Some(format!("start {}", generation.0)),
            NetEvent::StreamEnd { .. } => Some("end".into()),
            _ => None,
        })
        .collect();
    // The last one is the session's end, which ends every stream.
    assert_eq!(streams, ["start 5", "end"]);
}

/// However the session ends, each of its streams is told ended, and in the order of
/// their displays: the table of the streams has an order, so what the core is told does
/// not differ from one run to the next.
#[test]
fn the_streams_of_a_session_end_in_the_order_of_their_displays() {
    let mut rig = Rig::new("ends-in-order");
    rig.pc_sends_snapshot("Desk");
    // Eight displays, started in an order of their own: a table with no order of its
    // own would end them in another order at most once in forty thousand runs.
    let displays = [8, 3, 6, 1, 7, 2, 5, 4];
    for id in displays {
        rig.pc_says(HostMsg::StreamStart {
            id: DisplayId(id),
            generation: Gen(1),
            w: 640,
            h: 360,
            codec: prostir_proto::Codec::H264,
        });
    }
    rig.pc.sender.finish().unwrap();
    let _ = session(&mut rig.conn, &mut rig.wire, None);
    let ended: Vec<u32> = rig
        .events
        .try_iter()
        .filter_map(|e| match e {
            NetEvent::StreamEnd { id, .. } => Some(id.0),
            _ => None,
        })
        .collect();
    assert_eq!(ended, [1, 2, 3, 4, 5, 6, 7, 8]);
}

/// A PC that streams (which it does only after its snapshot) but whose snapshot does
/// not come is let go once a PC's setup time passed from its first stream message.
#[test]
fn a_pc_that_streams_without_a_snapshot_is_let_go() {
    let mut rig = Rig::new("no-snapshot");
    rig.conn.d.setup_within = Duration::from_millis(300);
    rig.pc_says(start(1));
    let began = Instant::now();
    let (tx, rx) = mpsc::channel();
    let Rig { conn, wire, pc, .. } = &mut rig;
    std::thread::scope(|s| {
        s.spawn(|| {
            let _ = tx.send(session(conn, wire, None));
        });
        let outcome = rx.recv_timeout(Duration::from_secs(5));
        // Let a session that still waits end, so the scope can.
        pc.closer.close();
        let outcome = outcome.expect("the session still waits for the snapshot");
        assert_eq!(outcome.unwrap_err().kind(), io::ErrorKind::TimedOut);
    });
    assert!(began.elapsed() < Duration::from_secs(2));
}

/// What a session's media was told to record, in order.
#[derive(Clone, Default)]
struct Taped(Arc<Mutex<Vec<bool>>>);

impl Media for Taped {
    fn play(&mut self, _pcm: Vec<u8>) {}

    fn played(&mut self) -> Option<Vec<u8>> {
        None
    }

    fn silence(&mut self) {}

    fn record(&mut self, on: bool, _up: &Feedback) {
        self.0.lock().unwrap().push(on);
    }

    fn mic_allowed(&self) -> bool {
        true
    }
}

/// The session of `rig` as its thread runs it once the snapshot is in, with `media`.
fn live(rig: &mut Rig, media: Box<dyn Media>) -> Live<'_> {
    let core = LinkCore::new(
        PC_KEY,
        rig.conn.addr,
        PcState::default(),
        HeadsetCaps::default(),
        rig.wire.feedback.clone(),
    );
    Live {
        core,
        out: Vec::new(),
        shared: &rig.shared,
        media,
        feedback: rig.wire.feedback.clone(),
        wire: &mut rig.wire,
        ended: &mut rig.conn.ended,
        over: false,
    }
}

/// The starts, ends and too-large streams the app was told of, in order.
fn streams_told(events: &Receiver<NetEvent>) -> Vec<String> {
    events
        .try_iter()
        .filter_map(|e| match e {
            NetEvent::StreamStart { id, .. } => Some(format!("start {}", id.0)),
            NetEvent::StreamEnd { id, .. } => Some(format!("end {}", id.0)),
            NetEvent::TooBig { .. } => Some("too big".into()),
            _ => None,
        })
        .collect()
}

/// A panic after the core ended a running stream for a new start of its display (one
/// too large to decode here) still tells the app that the stream ended: the core's
/// table no longer has it, so only what the core said before the panic tells it.
#[test]
fn a_panic_after_a_stream_was_replaced_still_tells_its_end() {
    let mut rig = Rig::new("panic-replaced");
    let now = Instant::now();
    let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut live = live(&mut rig, Box::new(Silent));
        assert!(
            live.core
                .on_msg(now, start(1), &mut live.out)
                .unwrap()
                .is_continue()
        );
        live.carry(now).unwrap();
        let huge = HostMsg::StreamStart {
            id: DisplayId(1),
            generation: Gen(2),
            w: 640,
            h: 360,
            codec: prostir_proto::Codec::H265,
        };
        assert!(
            live.core
                .on_msg(now, huge, &mut live.out)
                .unwrap()
                .is_continue()
        );
        panic!("a bug before what the core said is carried out");
    }));
    assert!(panicked.is_err());
    assert_eq!(streams_told(&rig.events), ["start 1", "end 1", "too big"]);
}

/// Once a message to the PC cannot be queued, the session is over: what the app must
/// hear and the microphone stopping are still carried out, but no stream starts and
/// the microphone does not start.
#[test]
fn after_a_failed_send_only_ends_are_carried_out() {
    let mut rig = Rig::new("send-failed");
    rig.wire.feedback.close();
    let taped = Taped::default();
    let now = Instant::now();
    let mut live = live(&mut rig, Box::new(taped.clone()));
    let queue = Arc::new(FrameQueue::default());
    let feedback = live.feedback.clone();
    live.out.extend([
        LinkOut::Send(ClientMsg::Pong { seq: 1 }),
        LinkOut::Tell(NetEvent::StreamStart {
            pc: PcId::of(&PC_KEY),
            id: DisplayId(2),
            generation: Gen(1),
            width: 640,
            height: 360,
            codec: prostir_proto::Codec::H264,
            frames: queue.frames(),
            feedback,
        }),
        LinkOut::Record(true),
        LinkOut::Tell(NetEvent::StreamEnd {
            pc: PcId::of(&PC_KEY),
            id: DisplayId(1),
        }),
        LinkOut::Record(false),
    ]);
    assert!(live.carry(now).is_err());
    assert!(live.out.is_empty());
    drop(live);
    assert_eq!(streams_told(&rig.events), ["end 1"]);
    assert_eq!(*taped.0.lock().unwrap(), [false]);
}

/// The PC's refusal is kept for the end of the connection as it comes, so a panic
/// after it does not lose it.
#[test]
fn a_refusal_is_kept_through_a_panic() {
    let mut rig = Rig::new("panic-refused");
    let now = Instant::now();
    let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut live = live(&mut rig, Box::new(Silent));
        let refusal = HostMsg::Error {
            text: "no encoder".into(),
        };
        assert!(
            live.core
                .on_msg(now, refusal, &mut live.out)
                .unwrap()
                .is_continue()
        );
        panic!("a bug before the session returns");
    }));
    assert!(panicked.is_err());
    assert_eq!(rig.conn.ended.refused, Some(now));
}
