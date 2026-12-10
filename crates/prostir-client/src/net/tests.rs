//! The headset's network code on the desktop against the testkit's fake PC (step 7
//! note, 10.2): a session from the dial to its parts and streams, a dropped
//! connection and the next one, leaving and forgetting with the right goodbye, an
//! unknown PC offered to the user, a PC that no longer trusts the headset, nothing at
//! an address; finding the PC by asking once its session gave the find secret, by its
//! last address before, and neither once it is forgotten; the last address of earlier
//! builds kept as its PC's; a code typed in the headset that pairs it, and hanging up
//! a pairing; the sound played only from the PC it is with; the news of a PC forgotten
//! while it was queued kept nowhere; stopping or letting go of the network thread, and
//! closing the app while a PC ignores the goodbye.

#![expect(
    clippy::disallowed_methods,
    reason = "a test of the shell: its own clock, threads and files"
)]

use std::io::Write;
use std::net::{Ipv4Addr, SocketAddr, TcpListener};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use prostir_proto::link::tcp::{Accepted, NoiseTcp, Plain};
use prostir_proto::state::HeadsetState;
use prostir_proto::{HeadsetGoodbye, HostMsg};
use prostir_testkit::pc::{Clip, FakePc, Happened, PcConfig, trust_each_other};

use super::*;
use crate::session::{AskTo, Dest, Takes};

/// What the fake media did, for the checks.
#[derive(Default)]
struct Played {
    slices: AtomicUsize,
    recording: Mutex<Vec<bool>>,
}

struct FakeMedia(Arc<Played>);

impl Media for FakeMedia {
    fn play(&mut self, _pcm: Vec<u8>) {
        self.0.slices.fetch_add(1, Ordering::Relaxed);
    }

    fn played(&mut self) -> Option<Vec<u8>> {
        None
    }

    fn silence(&mut self) {}

    fn record(&mut self, on: bool, _up: &Feedback) {
        self.0.recording.lock().unwrap().push(on);
    }

    fn mic_allowed(&self) -> bool {
        true
    }
}

struct FakeSource(Arc<Played>);

impl MediaSource for FakeSource {
    fn open(&self) -> Box<dyn Media> {
        Box::new(FakeMedia(Arc::clone(&self.0)))
    }
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("prostir-net-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The shipped clips, as the selftest plays them.
fn clips() -> Vec<Clip> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/selftest");
    let mut clips = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap().to_owned();
        if name.starts_with("h264-1280") {
            clips.push(Clip::named(&name, std::fs::read(&path).unwrap()).unwrap());
        }
    }
    assert!(!clips.is_empty());
    clips
}

/// A fake PC (trusting the headset unless `stranger`) and the headset's network
/// thread with its files in `dir` (trusting the PC unless `unknown`).
fn start(
    dir: &Path,
    stranger: bool,
    unknown: bool,
) -> (FakePc, Net, Receiver<NetEvent>, Arc<Played>) {
    start_with_tail(dir, stranger, unknown, Vec::new())
}

/// The same, the fake PC's `Displays` part in its snapshot with `tail` after its
/// fields (see [`PcConfig::tail`]).
fn start_with_tail(
    dir: &Path,
    stranger: bool,
    unknown: bool,
    tail: Vec<u8>,
) -> (FakePc, Net, Receiver<NetEvent>, Arc<Played>) {
    start_with(dir, stranger, unknown, tail, 1, None)
}

/// The same, with `monitors` monitors, the lanes in an order of their own with
/// `shuffle` as the seed (see [`PcConfig::shuffle`]).
fn start_with(
    dir: &Path,
    stranger: bool,
    unknown: bool,
    tail: Vec<u8>,
    monitors: usize,
    shuffle: Option<u64>,
) -> (FakePc, Net, Receiver<NetEvent>, Arc<Played>) {
    let headset_dir = dir.join("headset");
    let pc_key = dir.join("pc-identity");
    let (headset, _) = trust_each_other(&headset_dir, &pc_key, "Fake").unwrap();
    if unknown {
        std::fs::remove_file(headset_dir.join("paired_hosts")).unwrap();
    }
    let pc = FakePc::start(PcConfig {
        identity: pc_key,
        trusted: if stranger { Vec::new() } else { vec![headset] },
        clips: clips(),
        monitors,
        name: "Fake".into(),
        find_secret: SECRET,
        tail,
        shuffle,
    })
    .unwrap();
    let (tx, rx) = mpsc::channel();
    let played = Arc::new(Played::default());
    let net = Net::start(
        Config {
            // The fake PC answers queries on the UDP port of its TCP port's number;
            // nothing goes as a broadcast, nor to any other PC on this machine.
            discovery_port: Some(pc.addr().port()),
            broadcast: false,
            ..Config::in_dir(&headset_dir, None, "Test headset")
        },
        tx,
        Arc::new(FakeSource(Arc::clone(&played))),
        capable_headset(),
    )
    .unwrap();
    (pc, net, rx, played)
}

/// What the headset's `Open` says in these tests: a headset that decodes what the fake
/// PC streams (without its capabilities, `Open` cannot be made).
fn capable_headset() -> HeadsetState {
    HeadsetState {
        caps: Some(
            crate::caps::Caps::without_extensions(
                "Test headset".into(),
                crate::caps::DECODERS_UNSAID.to_vec(),
                crate::caps::STREAMS_UNSAID,
                None,
            )
            .headset_caps(),
        ),
        ..HeadsetState::default()
    }
}

/// The fake PC's find secret.
const SECRET: [u8; 32] = [7; 32];

/// The next event that `what` picks, within 10 s (the others are passed over).
fn wait<T>(rx: &Receiver<NetEvent>, what: impl Fn(NetEvent) -> Option<T>) -> T {
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        let left = until.saturating_duration_since(Instant::now());
        let event = rx
            .recv_timeout(left)
            .expect("the network thread did not get there");
        if let Some(t) = what(event) {
            return t;
        }
    }
}

fn dial(net: &Net, step: u32, addr: SocketAddr) {
    net.send(NetCmd::Dial {
        step: StepId(step),
        to: Dest::Addr(addr),
        pair: None,
        pc_shows_code: false,
        takes: Takes::Any,
    });
}

fn wait_pc(pc: &FakePc, what: impl Fn(&Happened) -> bool) {
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        let left = until.saturating_duration_since(Instant::now());
        let e = pc
            .events()
            .recv_timeout(left)
            .expect("the fake PC did not get there");
        if what(&e.what) {
            return;
        }
    }
}

#[test]
fn a_session_opens_streams_and_comes_back() {
    let dir = temp_dir("session");
    let (pc, mut net, rx, _) = start(&dir, false, false);
    let paired = wait(&rx, |e| match e {
        NetEvent::Paired(list) => Some(list),
        _ => None,
    });
    let id = PcId::of(&pc.key());
    assert_eq!(
        paired,
        [PairedPc {
            pc: id,
            name: "Fake".into()
        }]
    );
    net.send(NetCmd::MediaTo(Some(id)));
    dial(&net, 1, pc.addr());
    wait(&rx, |e| {
        matches!(
            e,
            NetEvent::Dialed {
                step: StepId(1),
                ..
            }
        )
        .then_some(())
    });
    let reached = wait(&rx, |e| match e {
        NetEvent::Reached { step, pc, .. } => Some((step, pc)),
        _ => None,
    });
    assert_eq!(reached, (StepId(1), id));
    wait(&rx, |e| match e {
        NetEvent::Connected { pc, .. } => Some(pc),
        _ => None,
    });
    wait(&rx, |e| {
        matches!(e, NetEvent::Part(p, HostMsg::Displays { .. }) if p == id).then_some(())
    });
    let (w, h) = wait(&rx, |e| match e {
        NetEvent::StreamStart {
            pc, width, height, ..
        } if pc == id => Some((width, height)),
        _ => None,
    });
    assert_eq!((w, h), (1280, 720));
    // The PC hangs up without a word: the stream ends, then the connection.
    assert!(pc.drop_connection());
    wait(&rx, |e| {
        matches!(e, NetEvent::StreamEnd { .. }).then_some(())
    });
    let (pc_of, why, ended) = wait(&rx, |e| match e {
        NetEvent::Ended { pc, why, ended, .. } => Some((pc, why, ended)),
        _ => None,
    });
    assert_eq!(pc_of, Some(id));
    assert_eq!(why, Disconnect::Closed);
    assert!(ended.opened);
    // The next dial finds it again.
    dial(&net, 2, pc.addr());
    wait(&rx, |e| {
        matches!(e, NetEvent::Connected { .. }).then_some(())
    });
    // Leaving says why.
    net.send(NetCmd::Leave(id, HeadsetGoodbye::OtherPc));
    wait_pc(&pc, |h| {
        *h == Happened::Goodbye {
            reason: HeadsetGoodbye::OtherPc.code(),
        }
    });
    wait(&rx, |e| {
        matches!(
            e,
            NetEvent::Ended {
                step: StepId(2),
                ..
            }
        )
        .then_some(())
    });
    assert!(net.stop(Duration::from_secs(2)));
    pc.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A keyframe of the stream comes into `frames` within 10 s.
fn keyframe_comes(frames: &Frames) {
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        match frames.take() {
            crate::frames::Taken::Frame(f) if f.keyframe => return,
            crate::frames::Taken::Ended => panic!("the stream ended before a keyframe"),
            _ => {}
        }
        assert!(Instant::now() < until, "no keyframe came");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Waits until every one of `wanted` happened, in any order (other events are
/// passed over): what `what` makes of each event it picks, by the place in `wanted`
/// it matched.
fn wait_all<T>(
    rx: &Receiver<NetEvent>,
    wanted: usize,
    what: impl Fn(NetEvent) -> Option<(usize, T)>,
) -> Vec<T> {
    let mut got: Vec<Option<T>> = (0..wanted).map(|_| None).collect();
    while got.iter().any(Option::is_none) {
        let (i, t) = wait(rx, &what);
        got[i] = Some(t);
    }
    got.into_iter().flatten().collect()
}

/// The main scenarios with the PC's lanes and the headset's arriving in an order of
/// their own, each lane's order kept (as over a transport with a stream for each
/// lane): the session opens although its streams' starts and frames may overtake the
/// snapshot, both streams show, a monitor goes and comes back (its `Displays` and its
/// stream's end or start in either order), and the next connection after a drop is
/// the same. The seed is printed on failure (`PROSTIR_SHUFFLE_SEED` repeats it).
#[test]
fn a_session_needs_no_order_between_lanes() {
    use prostir_proto::link::shuffle;
    use prostir_proto::state::DisplayId;
    let seed = shuffle::seed();
    let _say = shuffle::SeedOnFailure(seed);
    let dir = temp_dir("shuffled");
    let (pc, mut net, rx, _) = start_with(&dir, false, false, Vec::new(), 2, Some(seed));
    let id = PcId::of(&pc.key());
    let (one, two) = (DisplayId(1), DisplayId(2));
    let streams_start = |rx: &Receiver<NetEvent>, ids: &[DisplayId]| {
        let frames = wait_all(rx, ids.len(), |e| match e {
            NetEvent::StreamStart {
                pc, id: d, frames, ..
            } if pc == id => ids.iter().position(|i| *i == d).map(|i| (i, frames)),
            _ => None,
        });
        frames.iter().for_each(keyframe_comes);
    };
    for step in [1, 2] {
        dial(&net, step, pc.addr());
        wait(&rx, |e| {
            matches!(e, NetEvent::Connected { pc, .. } if pc == id).then_some(())
        });
        streams_start(&rx, &[one, two]);
        if step == 2 {
            break;
        }
        // A monitor goes: its stream ends and the list loses it, in either order.
        assert!(pc.remove_monitor(two));
        wait_all(&rx, 2, |e| match e {
            NetEvent::StreamEnd { pc, id: d } if pc == id && d == two => Some((0, ())),
            NetEvent::Part(p, HostMsg::Displays { part }) if p == id && part.get(two).is_none() => {
                Some((1, ()))
            }
            _ => None,
        });
        // And comes back: listed again, and its stream starts anew, in either order.
        assert!(pc.add_monitor(two));
        let came = wait_all(&rx, 2, |e| match e {
            NetEvent::StreamStart {
                pc, id: d, frames, ..
            } if pc == id && d == two => Some((0, Some(frames))),
            NetEvent::Part(p, HostMsg::Displays { part }) if p == id && part.get(two).is_some() => {
                Some((1, None))
            }
            _ => None,
        });
        came.iter().flatten().for_each(keyframe_comes);
        // The PC hangs up; the next dial brings the session back.
        assert!(pc.drop_connection());
        wait(&rx, |e| match e {
            NetEvent::Ended {
                step: StepId(1),
                ended,
                ..
            } => {
                assert!(ended.opened, "the session had opened");
                Some(())
            }
            _ => None,
        });
    }
    assert!(net.stop(Duration::from_secs(2)));
    pc.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A newer PC's messages with fields this build does not know (a tail after the
/// fields it knows): the snapshot whose `Displays` has one is taken as it is, and so is
/// a command with one, which the headset answers.
#[test]
fn a_newer_pcs_tails_are_skipped() {
    use prostir_proto::request::{Asked, Command, Outcome};
    use prostir_proto::state::ReqId;
    let dir = temp_dir("tails");
    let (pc, mut net, rx, _) = start_with_tail(&dir, false, false, vec![9; 40]);
    let id = PcId::of(&pc.key());
    dial(&net, 1, pc.addr());
    let feedback = wait(&rx, |e| match e {
        NetEvent::Connected { feedback, .. } => Some(feedback),
        _ => None,
    });
    let displays = wait(&rx, |e| match e {
        NetEvent::Part(p, HostMsg::Displays { part }) if p == id => Some(part),
        _ => None,
    });
    assert_eq!(displays.displays.len(), 1, "{displays:?}");
    // The fake PC takes commands once its session is in place, just after the
    // snapshot went out.
    let until = Instant::now() + Duration::from_secs(10);
    while !pc.send_with_tail(HostMsg::command(ReqId(5), Command::Recenter), vec![1, 2, 3]) {
        assert!(Instant::now() < until, "the fake PC never had a session");
        std::thread::sleep(Duration::from_millis(10));
    }
    let (req, asked) = wait(&rx, |e| match e {
        NetEvent::Command { req, asked, .. } => Some((req, asked)),
        _ => None,
    });
    assert_eq!((req, asked), (ReqId(5), Asked::Known(Command::Recenter)));
    feedback
        .send(ClientMsg::Reply {
            req,
            outcome: Outcome::Done,
        })
        .unwrap();
    wait_pc(&pc, |h| {
        *h == Happened::Replied {
            req: ReqId(5),
            outcome: Outcome::Done,
        }
    });
    assert!(net.stop(Duration::from_secs(2)));
    pc.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Forgetting a PC the file does not have (gone already) is still answered with the
/// list, which the menu waits for.
#[test]
fn forgetting_a_pc_not_kept_still_answers() {
    let dir = temp_dir("forget-unknown");
    let (pc, mut net, rx, _) = start(&dir, false, false);
    wait(&rx, |e| matches!(e, NetEvent::Paired(_)).then_some(()));
    net.send(NetCmd::Forget(PcId::of(&[42; 32])));
    let list = wait(&rx, |e| match e {
        NetEvent::Paired(list) => Some(list),
        _ => None,
    });
    assert_eq!(list.len(), 1, "the PC trusted stays");
    assert!(net.stop(Duration::from_secs(2)));
    pc.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

/// The events until `done` says so about one (within 10 s, else a panic with
/// `timeout`), that one last, in order.
fn until(
    rx: &Receiver<NetEvent>,
    timeout: &str,
    done: impl Fn(&NetEvent) -> bool,
) -> Vec<NetEvent> {
    let end = Instant::now() + Duration::from_secs(10);
    let mut seen = Vec::new();
    loop {
        let left = end.saturating_duration_since(Instant::now());
        let e = rx.recv_timeout(left).expect(timeout);
        let last = done(&e);
        seen.push(e);
        if last {
            return seen;
        }
    }
}

/// The events until the connection of step `step` ended (within 10 s), in order.
fn until_ended(rx: &Receiver<NetEvent>, step: u32) -> Vec<NetEvent> {
    until(
        rx,
        "the connection did not end in time",
        |e| matches!(e, NetEvent::Ended { step: s, .. } if *s == StepId(step)),
    )
}

/// A dial that takes another PC (the cable leads elsewhere than the PC wanted): the
/// PC it reaches is let go after the handshake, before a word, and said so; the next
/// dial that takes it opens its session.
#[test]
fn a_dial_lets_go_a_pc_it_does_not_take() {
    let dir = temp_dir("let-go");
    let (pc, mut net, rx, _) = start(&dir, false, false);
    let id = PcId::of(&pc.key());
    wait(&rx, |e| matches!(e, NetEvent::Paired(_)).then_some(()));
    net.send(NetCmd::Dial {
        step: StepId(1),
        to: Dest::Addr(pc.addr()),
        pair: None,
        pc_shows_code: false,
        takes: Takes::Only(vec![PcId::of(&[42; 32])]),
    });
    let seen = until_ended(&rx, 1);
    assert!(
        !seen
            .iter()
            .any(|e| matches!(e, NetEvent::Reached { .. } | NetEvent::PairOffer { .. })),
        "not taken"
    );
    let let_go = seen.iter().find_map(|e| match e {
        NetEvent::Ended {
            ended, pc: None, ..
        } => ended.let_go,
        _ => None,
    });
    assert_eq!(let_go, Some(id));
    net.send(NetCmd::Dial {
        step: StepId(2),
        to: Dest::Addr(pc.addr()),
        pair: None,
        pc_shows_code: false,
        takes: Takes::AllBut(vec![PcId::of(&[42; 32])]),
    });
    wait(&rx, |e| {
        matches!(e, NetEvent::Connected { .. }).then_some(())
    });
    assert!(net.stop(Duration::from_secs(2)));
    pc.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Forgotten while its dial is still on the way (before the PC said who it is): no
/// session opens with it; it is a PC like any other now, offered to the user.
///
/// The fake PC accepts the connection but holds its handshake until the test has seen
/// the Forget handled (the new list of PCs): the dial cannot look its PC up before
/// that, whatever the machine is doing. Without the hold, the dial could finish
/// before the Forget was handled, and a session opened by then is not wrong.
#[test]
fn forgetting_during_a_dial_opens_no_session() {
    let dir = temp_dir("forget-dialing");
    let (pc, mut net, rx, _) = start(&dir, false, false);
    let id = PcId::of(&pc.key());
    wait(&rx, |e| matches!(e, NetEvent::Paired(_)).then_some(()));
    pc.hold_handshakes(true);
    dial(&net, 1, pc.addr());
    net.send(NetCmd::Forget(id));
    let mut seen = until(
        &rx,
        "the Forget was not handled in time",
        |e| matches!(e, NetEvent::Paired(list) if list.iter().all(|p| p.pc != id)),
    );
    // The new list is told before the Forget leaves the connections it knows as the
    // PC's, and a dial let through now could be left (closed) after it took its PC,
    // before it was offered. The network thread does one command after the other: once
    // it answers the Forget of a PC it does not keep, the first Forget is done. (The
    // first list is read above, so the next one is the answer to this Forget.)
    net.send(NetCmd::Forget(PcId::of(&[42; 32])));
    seen.extend(until(
        &rx,
        "the second Forget was not answered in time",
        |e| matches!(e, NetEvent::Paired(_)),
    ));
    wait_pc(&pc, |h| *h == Happened::Held);
    assert!(
        pc.events().try_recv().is_err(),
        "the PC went on while the handshake was held"
    );
    pc.hold_handshakes(false);
    // Up to its end, or to a session opening (which the check below names).
    seen.extend(until(&rx, "the connection did not end in time", |e| {
        matches!(e, NetEvent::Connected { .. })
            || matches!(
                e,
                NetEvent::Ended {
                    step: StepId(1),
                    ..
                }
            )
    }));
    assert!(
        !seen.iter().any(|e| matches!(e, NetEvent::Connected { .. })),
        "a session with the PC forgotten"
    );
    assert!(
        seen.iter().any(|e| matches!(
            e,
            NetEvent::PairOffer {
                why: OfferWhy::New,
                ..
            }
        )),
        "offered as a new PC"
    );
    assert!(net.stop(Duration::from_secs(2)));
    pc.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Forgotten after its dial found it trusted, but before the network thread heard of
/// that dial (its news still queued behind the Forget): the connection is left all the
/// same, and the PC is a new one for the next dial.
///
/// The network thread is held (`Net::hold`) with the Forget queued, and the dial is
/// started by the test after that, so its news of the connection comes after the
/// Forget; the hold ends only once the dial has reached its trusted PC. That order is
/// certain, whatever the machine is doing.
#[test]
fn forgetting_a_dial_the_network_thread_has_not_heard_of_leaves_it() {
    let dir = temp_dir("forget-unheard");
    let (pc, mut net, rx, _) = start(&dir, false, false);
    let id = PcId::of(&pc.key());
    wait(&rx, |e| matches!(e, NetEvent::Paired(_)).then_some(()));
    let go = net.hold();
    net.send(NetCmd::Forget(id));
    // The dial the network thread would start for `dial(&net, 1, ..)`.
    let dialing = {
        let d = link::Dial {
            step: StepId(1),
            to: Dest::Addr(pc.addr()),
            last: None,
            pair: None,
            takes: Takes::Any,
            pc_shows_code: false,
            host_file: None,
            busy: Vec::new(),
            setup_within: link::SETUP_WITHIN,
            shared: Arc::clone(&net.shared),
        };
        std::thread::spawn(move || link::dial(d))
    };
    // Trusted: the Forget has not been handled.
    let mut seen = until(&rx, "the dial did not reach its PC", |e| {
        matches!(
            e,
            NetEvent::Reached {
                step: StepId(1),
                ..
            }
        )
    });
    drop(go);
    seen.extend(until_ended(&rx, 1));
    assert!(
        seen.iter()
            .any(|e| matches!(e, NetEvent::Paired(list) if list.iter().all(|p| p.pc != id))),
        "the Forget was handled"
    );
    dialing.join().unwrap();
    // Not trusted any more: dialed again, it is offered to the user.
    dial(&net, 2, pc.addr());
    let why = wait(&rx, |e| match e {
        NetEvent::PairOffer { why, .. } => Some(why),
        NetEvent::Connected { .. } => panic!("a session with the PC forgotten"),
        _ => None,
    });
    assert_eq!(why, OfferWhy::New);
    assert!(net.stop(Duration::from_secs(2)));
    pc.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A just paired PC's own name, from its first session, queued behind a Forget of that
/// PC: the PC stays forgotten (the name renames a PC kept, it never brings one back).
/// That the session gives its name as `Named` is checked in `link`'s tests
/// (`a_just_paired_pcs_session_names_it_by_a_rename`): here the news is given by the test.
#[test]
fn a_name_after_a_forget_does_not_bring_the_pc_back() {
    let dir = temp_dir("forget-named");
    let (pc, mut net, rx, _) = start(&dir, false, false);
    let id = PcId::of(&pc.key());
    wait(&rx, |e| matches!(e, NetEvent::Paired(_)).then_some(()));
    let go = net.hold();
    net.send(NetCmd::Forget(id));
    // As `link::session` says it once the snapshot of a PC just paired with came.
    net.shared.note(Inbox::Named {
        key: pc.key(),
        name: "Fake".into(),
    });
    // Answered with the list once everything before it was done.
    net.send(NetCmd::Forget(PcId::of(&[42; 32])));
    drop(go);
    let mut last = Vec::new();
    for _ in 0..2 {
        last = wait(&rx, |e| match e {
            NetEvent::Paired(list) => Some(list),
            _ => None,
        });
    }
    assert!(last.iter().all(|p| p.pc != id), "the PC is back: {last:?}");
    let kept = std::fs::read_to_string(dir.join("headset/paired_hosts")).unwrap();
    assert!(kept.trim().is_empty(), "{kept:?}");
    assert!(net.stop(Duration::from_secs(2)));
    pc.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

/// The news of a pairing that ended before a Forget of its PC, queued behind the Forget,
/// does not bring the PC back: the Forget stands. The news of a pairing by a connection
/// that took the PC after the Forget, and a Forget of another PC, change nothing for it.
///
/// As in the test above, the network thread is held so that the order of the news is
/// certain, and the news is given by the test; that a pairing which ends after a
/// Forget of its connection is not kept at all is checked in `registry`'s and `link`'s
/// tests.
#[test]
fn the_news_of_a_pairing_queued_behind_a_forget_does_not_bring_the_pc_back() {
    let dir = temp_dir("forget-pairing");
    let (pc, mut net, rx, _) = start(&dir, false, true);
    let id = PcId::of(&pc.key());
    let list = wait(&rx, |e| match e {
        NetEvent::Paired(list) => Some(list),
        _ => None,
    });
    assert!(list.is_empty(), "a PC not paired with yet");
    let pairing_news = || Inbox::Trusted {
        key: pc.key(),
        name: "Fake".into(),
    };
    // A connection took the PC, a stranger, and paired with it.
    let first = Arc::new(Current::new(Closer::new(|| {})));
    assert_eq!(net.shared.claim(&pc.key(), &first), Some(false));
    assert!(net.shared.paired(&pc.key(), &first));
    // Then the Forget, and the pairing's news behind the Forget.
    let go = net.hold();
    net.send(NetCmd::Forget(id));
    net.shared.note(pairing_news());
    // Answered with the list once everything before it was done.
    net.send(NetCmd::Forget(PcId::of(&[42; 32])));
    drop(go);
    let mut last = Vec::new();
    for _ in 0..2 {
        last = wait(&rx, |e| match e {
            NetEvent::Paired(list) => Some(list),
            _ => None,
        });
    }
    assert!(last.iter().all(|p| p.pc != id), "the PC is back: {last:?}");
    let kept = std::fs::read_to_string(dir.join("headset/paired_hosts")).unwrap_or_default();
    assert!(kept.trim().is_empty(), "{kept:?}");
    // A pairing of a connection that took the PC after it: kept.
    net.shared.release(id);
    let second = Arc::new(Current::new(Closer::new(|| {})));
    assert_eq!(net.shared.claim(&pc.key(), &second), Some(false));
    assert!(net.shared.paired(&pc.key(), &second));
    net.shared.note(pairing_news());
    let list = wait(&rx, |e| match e {
        NetEvent::Paired(list) => Some(list),
        _ => None,
    });
    assert!(list.iter().any(|p| p.pc == id), "not kept: {list:?}");
    assert!(net.stop(Duration::from_secs(2)));
    pc.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A connection that can be left, and whether it was: its socket's closer sets the flag.
fn watched_connection() -> (Arc<Current>, Arc<AtomicBool>) {
    let closed = Arc::new(AtomicBool::new(false));
    let seen = Arc::clone(&closed);
    let closer = Closer::new(move || seen.store(true, Ordering::SeqCst));
    (Arc::new(Current::new(closer)), closed)
}

/// A pairing whose PC cannot be written to the trust file: the PC is not trusted after
/// all, and a connection that has the PC by then is left, also one that came after the
/// pairing's own connection ended and found the PC trusted in the registry while the
/// pairing's news was still queued: no session goes on with a PC that is neither
/// trusted nor kept.
///
/// The network thread is held so that the reconnection takes the PC before the news is
/// handled.
#[test]
fn a_pairing_that_cannot_be_kept_leaves_the_connection_that_found_the_pc_trusted() {
    let dir = temp_dir("pairing-unkept");
    let (pc, mut net, rx, _) = start(&dir, false, true);
    let list = wait(&rx, |e| match e {
        NetEvent::Paired(list) => Some(list),
        _ => None,
    });
    assert!(list.is_empty(), "a PC not paired with yet");
    // The file's place taken by a folder: it cannot be written.
    let file = dir.join("headset/paired_hosts");
    std::fs::create_dir(&file).unwrap();
    std::fs::write(file.join("in-the-way"), "").unwrap();
    let go = net.hold();
    // A connection paired with the PC and ended, its news queued; the next one found the
    // PC trusted.
    let (first, _) = watched_connection();
    assert_eq!(net.shared.claim(&pc.key(), &first), Some(false));
    assert!(net.shared.paired(&pc.key(), &first));
    net.shared.note(Inbox::Trusted {
        key: pc.key(),
        name: "Fake".into(),
    });
    net.shared.release(PcId::of(&pc.key()));
    let (second, left) = watched_connection();
    assert_eq!(net.shared.claim(&pc.key(), &second), Some(true));
    drop(go);
    let list = wait(&rx, |e| match e {
        NetEvent::Paired(list) => Some(list),
        _ => None,
    });
    assert!(list.is_empty(), "kept in spite of the file: {list:?}");
    let until = Instant::now() + Duration::from_secs(10);
    while !left.load(Ordering::SeqCst) {
        assert!(
            Instant::now() < until,
            "the connection with the PC that was not kept goes on"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!net.shared.trusts(&pc.key()), "trusted without being kept");
    assert!(net.stop(Duration::from_secs(2)));
    pc.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A dozen PCs, each dialed and forgotten within 30 ms of each other (for most the dial
/// first, for some the Forget), so that the Forget of a PC meets a connection in each
/// of its stages: taking the PC, in its handshake, with its session open. A fake PC
/// streams until it is left, so a session that the Forget missed never ends, and a
/// connection that stays claimed makes the next dial of its PC close at once.
///
/// Nothing is stuck afterwards: every dial ended, no PC is trusted (the list, the file)
/// or has a connection, and dialed again each is a stranger offered to the user.
#[test]
fn many_forgets_and_dials_leave_nothing_stuck() {
    const PCS: usize = 12;
    let dir = temp_dir("forget-storm");
    let headset_dir = dir.join("headset");
    let mut pcs = Vec::new();
    for i in 0..PCS {
        let identity = dir.join(format!("pc-{i}"));
        let (headset, _) = trust_each_other(&headset_dir, &identity, &format!("Fake {i}")).unwrap();
        let pc = FakePc::start(PcConfig {
            identity,
            trusted: vec![headset],
            clips: clips(),
            monitors: 1,
            name: format!("Fake {i}"),
            find_secret: SECRET,
            tail: Vec::new(),
            shuffle: None,
        })
        .unwrap();
        pcs.push(pc);
    }
    let (tx, rx) = mpsc::channel();
    let mut net = Net::start(
        Config {
            discovery_port: None,
            broadcast: false,
            ..Config::in_dir(&headset_dir, None, "Test headset")
        },
        tx,
        Arc::new(FakeSource(Arc::default())),
        capable_headset(),
    )
    .unwrap();
    let kept = wait(&rx, |e| match e {
        NetEvent::Paired(list) => Some(list.len()),
        _ => None,
    });
    assert_eq!(kept, PCS, "every PC is trusted at the start");
    // Until every dial from step `first_step` ended (and, with `forgets`, the list of
    // trusted PCs came empty): how many PCs were offered to the user meanwhile. It waits
    // for the events, not for a time: only a long silence (30 s with nothing happening,
    // while a dial or a Forget is still to come) is a stuck state.
    let settle = |first_step: u32, forgets: bool| {
        let (mut ended, mut offered, mut emptied) = (0, 0, !forgets);
        while ended < PCS || !emptied {
            match rx.recv_timeout(Duration::from_secs(30)).expect(
                "nothing happened for 30 s: a dial did not end (a session the Forget missed, or a PC left claimed), or a PC stays trusted",
            ) {
                NetEvent::Ended { step, .. } if step.0 >= first_step => ended += 1,
                NetEvent::PairOffer { .. } => offered += 1,
                NetEvent::Paired(list) if list.is_empty() => emptied = true,
                _ => {}
            }
        }
        offered
    };
    let targets: Vec<(PcId, SocketAddr)> = pcs
        .iter()
        .map(|pc| (PcId::of(&pc.key()), pc.addr()))
        .collect();
    std::thread::scope(|scope| {
        for (i, &(id, addr)) in targets.iter().enumerate() {
            let net = &net;
            scope.spawn(move || {
                let step = u32::try_from(i + 1).unwrap();
                let apart = Duration::from_micros(((i as u64 + 1) * 1237) % 30_000);
                if i % 4 != 3 {
                    dial(net, step, addr);
                    std::thread::sleep(apart);
                    net.send(NetCmd::Forget(id));
                } else {
                    net.send(NetCmd::Forget(id));
                    std::thread::sleep(apart);
                    dial(net, step, addr);
                }
            });
        }
    });
    settle(1, true);
    let file = std::fs::read_to_string(headset_dir.join("paired_hosts")).unwrap();
    assert!(file.trim().is_empty(), "{file:?}");
    for &(id, _) in &targets {
        assert!(
            net.shared.holder(id).is_none(),
            "a connection is left claimed"
        );
    }
    for (i, &(_, addr)) in targets.iter().enumerate() {
        dial(&net, u32::try_from(1000 + i).unwrap(), addr);
    }
    assert_eq!(
        settle(1000, false),
        PCS,
        "each PC is a stranger offered to the user"
    );
    assert!(net.stop(Duration::from_secs(10)));
    for pc in pcs {
        pc.stop();
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Forgetting a PC whose file cannot be written changes nothing: it is still trusted
/// (the list says so), and its session goes on.
#[test]
fn a_forget_that_cannot_be_kept_changes_nothing() {
    let dir = temp_dir("forget-failed");
    let (pc, mut net, rx, _) = start(&dir, false, false);
    let id = PcId::of(&pc.key());
    dial(&net, 1, pc.addr());
    wait(&rx, |e| {
        matches!(e, NetEvent::Connected { .. }).then_some(())
    });
    // The file's place taken by a folder: it cannot be written.
    let file = dir.join("headset/paired_hosts");
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    std::fs::write(file.join("in-the-way"), "").unwrap();
    net.send(NetCmd::Forget(id));
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        let left = until.saturating_duration_since(Instant::now());
        match rx.recv_timeout(left).expect("no word of the forget") {
            NetEvent::Paired(list) => {
                assert!(list.iter().any(|p| p.pc == id), "still trusted: {list:?}");
            }
            NetEvent::ForgetFailed { pc: p, .. } => {
                assert_eq!(p, id);
                break;
            }
            NetEvent::Ended { .. } => panic!("the session ended"),
            _ => {}
        }
    }
    // Still in its session a while later.
    let until = Instant::now() + Duration::from_millis(500);
    while let Some(left) = until.checked_duration_since(Instant::now()) {
        if let Ok(e) = rx.recv_timeout(left) {
            assert!(!matches!(e, NetEvent::Ended { .. }), "the session ended");
        }
    }
    assert!(net.stop(Duration::from_secs(2)));
    pc.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn forgetting_leaves_and_drops_the_pc() {
    let dir = temp_dir("forget");
    let (pc, mut net, rx, _) = start(&dir, false, false);
    let id = PcId::of(&pc.key());
    dial(&net, 1, pc.addr());
    wait(&rx, |e| {
        matches!(e, NetEvent::Connected { .. }).then_some(())
    });
    net.send(NetCmd::Forget(id));
    wait_pc(&pc, |h| {
        *h == Happened::Goodbye {
            reason: HeadsetGoodbye::Forgotten.code(),
        }
    });
    let list = wait(&rx, |e| match e {
        NetEvent::Paired(list) => Some(list),
        _ => None,
    });
    assert!(list.is_empty());
    let kept = std::fs::read_to_string(dir.join("headset/paired_hosts")).unwrap();
    assert!(kept.trim().is_empty(), "{kept:?}");
    wait(&rx, |e| {
        matches!(
            e,
            NetEvent::Ended {
                step: StepId(1),
                ..
            }
        )
        .then_some(())
    });
    // Not trusted any more: dialed again, it is offered to the user.
    dial(&net, 2, pc.addr());
    let why = wait(&rx, |e| match e {
        NetEvent::PairOffer { why, .. } => Some(why),
        _ => None,
    });
    assert_eq!(why, OfferWhy::New);
    wait(&rx, |e| {
        matches!(
            e,
            NetEvent::Ended {
                step: StepId(2),
                pc: None,
                ..
            }
        )
        .then_some(())
    });
    assert!(net.stop(Duration::from_secs(2)));
    pc.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Leaving a PC (another picked, say) ends every stream before the connection, also
/// when the PC's ping crossed the goodbye: nothing is sent any more, and the monitors
/// must not keep their decoders.
#[test]
fn leaving_ends_every_stream() {
    let dir = temp_dir("leave-streams");
    let (pc, mut net, rx, _) = start(&dir, false, false);
    let pc_id = PcId::of(&pc.key());
    dial(&net, 1, pc.addr());
    let stream = wait(&rx, |e| match e {
        NetEvent::StreamStart { pc: p, id, .. } if p == pc_id => Some(id),
        _ => None,
    });
    pc.ping_when_left(true);
    net.send(NetCmd::Leave(pc_id, HeadsetGoodbye::OtherPc));
    let seen = until_ended(&rx, 1);
    assert!(
        seen.iter().any(
            |e| matches!(e, NetEvent::StreamEnd { pc: p, id: s } if *p == pc_id && *s == stream)
        ),
        "the stream did not end"
    );
    assert!(net.stop(Duration::from_secs(2)));
    pc.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A PC that takes the connection and the versions, then refuses each request to pair
/// with `text` (as the PC app does when it has no dialog for the code, or another
/// headset is pairing), and its answer that ends the attempt unless `no_result`: its
/// address and key, and what the headset asked of it, by the messages' names, once the
/// headset is gone.
fn refusing_pc(
    dir: &Path,
    text: &'static str,
    no_result: bool,
) -> (SocketAddr, [u8; 32], JoinHandle<Vec<String>>) {
    use prostir_proto::handshake;
    use prostir_proto::link::Class;
    use prostir_proto::link::tcp::{Accepted, NoiseTcp, Plain};
    use prostir_proto::packet::{self, lane};
    let identity = prostir_files::identity(&dir.join("pc-identity")).unwrap();
    let key = identity.public;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let addr = listener.local_addr().unwrap();
    let pc = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let Accepted::Link(mut link) =
            NoiseTcp::accept(stream, &identity, Arc::new(Plain)).unwrap()
        else {
            panic!("the classic suite");
        };
        handshake::read_first(&mut *link.receiver).unwrap();
        handshake::send_from_pc(
            &mut *link.sender,
            &HostMsg::Welcome {
                version: prostir_proto::PROTOCOL_VERSION,
                language: "en".into(),
            },
        )
        .unwrap();
        let mut packets = ClientMsg::assembler();
        let mut asked = Vec::new();
        while let Ok(msg) = ClientMsg::recv(&mut *link.receiver, &mut packets) {
            let name = format!("{msg:?}");
            asked.push(name.split([' ', '{', '(']).next().unwrap_or("").to_owned());
            if matches!(msg, ClientMsg::PairBegin { .. }) {
                let replies = [
                    HostMsg::Error { text: text.into() },
                    HostMsg::PairResult {
                        tag: None,
                        reason: 0,
                    },
                ];
                let n = if no_result { 1 } else { 2 };
                for reply in replies.into_iter().take(n) {
                    let sent = reply.encode().and_then(|m| {
                        packet::send_whole(
                            &mut *link.sender,
                            lane::CONTROL,
                            Class::Reliable,
                            m,
                            1200,
                        )
                    });
                    if sent.is_err() {
                        return asked;
                    }
                }
            }
        }
        asked
    });
    (addr, key, pc)
}

/// The PC refuses to pair (no dialog for the code, or another headset pairing): the
/// headset says the PC's words and asks the user again at once, with no new request
/// and no count of wrong codes; the search pauses as after a refusal. Whichever side
/// was to show the code: also while the user waits for the PC's code to type. Its
/// answer that ends the attempt is waited for a moment only (not the minutes a code
/// takes).
#[test]
fn a_pc_that_refuses_to_pair_is_not_asked_again() {
    for (pc_shows_code, no_result) in [(false, false), (true, false), (false, true), (true, true)] {
        let dir = temp_dir(&format!("refused-{pc_shows_code}-{no_result}"));
        let headset_dir = dir.join("headset");
        std::fs::create_dir_all(&headset_dir).unwrap();
        let (addr, key, pc) = refusing_pc(&dir, "No dialog", no_result);
        let (tx, rx) = mpsc::channel();
        let mut net = Net::start(
            Config {
                discovery_port: None,
                broadcast: false,
                ..Config::in_dir(&headset_dir, None, "Test headset")
            },
            tx,
            Arc::new(FakeSource(Arc::default())),
            HeadsetState::default(),
        )
        .unwrap();
        net.send(NetCmd::Dial {
            step: StepId(1),
            to: Dest::Addr(addr),
            pair: Some(key),
            pc_shows_code,
            takes: Takes::Any,
        });
        let seen = until_ended(&rx, 1);
        let said = seen
            .iter()
            .any(|e| matches!(e, NetEvent::HostError(t) if t == "No dialog"));
        assert!(said, "the PC's words: {pc_shows_code}");
        let offers: Vec<OfferWhy> = seen
            .iter()
            .filter_map(|e| match e {
                NetEvent::PairOffer { why, .. } => Some(*why),
                _ => None,
            })
            .collect();
        assert_eq!(offers.len(), 1, "asked again: {pc_shows_code}");
        assert_eq!(
            offers[0],
            OfferWhy::PcRefused {
                pc_shows: pc_shows_code
            },
            "not wrong codes"
        );
        let refused = seen
            .iter()
            .any(|e| matches!(e, NetEvent::Ended { ended, .. } if ended.refused.is_some()));
        assert!(refused, "the search pauses: {pc_shows_code}");
        assert!(net.stop(Duration::from_secs(2)));
        let asked = pc.join().unwrap();
        let begins = asked.iter().filter(|m| *m == "PairBegin").count();
        assert_eq!(begins, 1, "{asked:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// A PC that takes the connection and the versions, then answers a request to pair
/// only with messages of a tag this build does not know, one every few milliseconds
/// for as long as the connection lasts: its address and key, and how many it sent.
fn chattering_pc(dir: &Path) -> (SocketAddr, [u8; 32], JoinHandle<usize>) {
    use prostir_proto::handshake;
    use prostir_proto::link::Class;
    use prostir_proto::packet::{self, Encoded, lane};
    let identity = prostir_files::identity(&dir.join("pc-identity")).unwrap();
    let key = identity.public;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let addr = listener.local_addr().unwrap();
    let pc = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let Accepted::Link(mut link) =
            NoiseTcp::accept(stream, &identity, Arc::new(Plain)).unwrap()
        else {
            panic!("the classic suite");
        };
        handshake::read_first(&mut *link.receiver).unwrap();
        handshake::send_from_pc(
            &mut *link.sender,
            &HostMsg::Welcome {
                version: prostir_proto::PROTOCOL_VERSION,
                language: "en".into(),
            },
        )
        .unwrap();
        let mut packets = ClientMsg::assembler();
        let begun = ClientMsg::recv(&mut *link.receiver, &mut packets).unwrap();
        assert!(matches!(begun, ClientMsg::PairBegin { .. }), "{begun:?}");
        // A tag no message has (yet): a newer PC's, which the headset skips.
        let mut sent = 0;
        while sent < 5000 {
            let unknown = Encoded::new(250, &[], vec![1, 2, 3]).unwrap();
            let msg = packet::send_whole(
                &mut *link.sender,
                lane::CONTROL,
                Class::Reliable,
                unknown,
                1200,
            );
            if msg.is_err() {
                break;
            }
            sent += 1;
            std::thread::sleep(Duration::from_millis(2));
        }
        sent
    });
    (addr, key, pc)
}

/// While pairing, a PC that keeps sending messages the headset does not know (each
/// skipped, as a newer PC's) does not hold the headset: after a few the connection
/// ends, whichever side shows the code.
#[test]
fn a_pc_that_keeps_sending_unknown_messages_does_not_hold_pairing() {
    for pc_shows_code in [false, true] {
        let dir = temp_dir(&format!("chattering-{pc_shows_code}"));
        let headset_dir = dir.join("headset");
        std::fs::create_dir_all(&headset_dir).unwrap();
        let (addr, key, pc) = chattering_pc(&dir);
        let (tx, rx) = mpsc::channel();
        let mut net = Net::start(
            Config {
                discovery_port: None,
                broadcast: false,
                ..Config::in_dir(&headset_dir, None, "Test headset")
            },
            tx,
            Arc::new(FakeSource(Arc::default())),
            HeadsetState::default(),
        )
        .unwrap();
        net.send(NetCmd::Dial {
            step: StepId(1),
            to: Dest::Addr(addr),
            pair: Some(key),
            pc_shows_code,
            takes: Takes::Any,
        });
        let seen = until_ended(&rx, 1);
        let ended = seen.iter().find_map(|e| match e {
            NetEvent::Ended { ended, .. } => Some(ended),
            _ => None,
        });
        assert!(
            ended.is_some_and(|e| !e.paired && !e.opened),
            "shows: {pc_shows_code}"
        );
        assert!(net.stop(Duration::from_secs(2)));
        let sent = pc.join().unwrap();
        assert!(sent < 5000, "the headset read them all: {pc_shows_code}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// A PC the headset does not trust is offered (before anything is sent); one that no
/// longer trusts the headset too, when it says so, as a PC that forgot it.
#[test]
fn strangers_are_offered_to_the_user() {
    let dir = temp_dir("unknown");
    let (pc, mut net, rx, _) = start(&dir, false, true);
    dial(&net, 1, pc.addr());
    let (key, why) = wait(&rx, |e| match e {
        NetEvent::PairOffer { key, why, .. } => Some((key, why)),
        _ => None,
    });
    assert_eq!((key, why), (pc.key(), OfferWhy::New));
    assert!(net.stop(Duration::from_secs(2)));
    pc.stop();
    let dir = temp_dir("stranger");
    let (pc, mut net, rx, _) = start(&dir, true, false);
    dial(&net, 1, pc.addr());
    wait_pc(&pc, |h| *h == Happened::NotTrusted);
    let why = wait(&rx, |e| match e {
        NetEvent::PairOffer { why, .. } => Some(why),
        _ => None,
    });
    assert_eq!(why, OfferWhy::Forgotten, "a PC of its own that forgot it");
    let ended = wait(&rx, |e| match e {
        NetEvent::Ended { pc, ended, .. } => Some((pc, ended.opened)),
        _ => None,
    });
    assert_eq!(ended, (Some(PcId::of(&pc.key())), false));
    assert!(net.stop(Duration::from_secs(2)));
    pc.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Whether the fake PC's next connection finished its handshake before it closed:
/// whether the headset's last handshake message, which carries its key, came.
fn pc_got_the_key(pc: &FakePc) -> bool {
    let mut connected = false;
    loop {
        let e = pc
            .events()
            .recv_timeout(Duration::from_secs(10))
            .expect("the fake PC's connection did not end");
        match e.what {
            Happened::Connected => connected = true,
            Happened::Closed => return connected,
            _ => {}
        }
    }
}

/// A PC the headset neither trusts nor was asked to pair with (at a trusted PC's last
/// address, in `host.txt`, a copied answer) never gets the headset's key: the
/// connection closes after the PC's handshake message, before the headset's last one.
/// It is offered to the user all the same, by the key its message showed; a dial that
/// does not take it lets it go so too. With the user's yes, the dial to pair with it
/// sends the key.
#[test]
fn a_pc_neither_trusted_nor_agreed_to_gets_no_key() {
    let dir = temp_dir("no-key");
    let (pc, mut net, rx, _) = start(&dir, false, true);
    let id = PcId::of(&pc.key());
    dial(&net, 1, pc.addr());
    let seen = until_ended(&rx, 1);
    let offered = seen.iter().find_map(|e| match e {
        NetEvent::PairOffer { key, why, .. } => Some((*key, *why)),
        _ => None,
    });
    assert_eq!(offered, Some((pc.key(), OfferWhy::New)));
    assert!(!pc_got_the_key(&pc), "offered without the key");
    net.send(NetCmd::Dial {
        step: StepId(2),
        to: Dest::Addr(pc.addr()),
        pair: None,
        pc_shows_code: false,
        takes: Takes::Only(vec![PcId::of(&[42; 32])]),
    });
    let let_go = until_ended(&rx, 2).iter().find_map(|e| match e {
        NetEvent::Ended { ended, .. } => ended.let_go,
        _ => None,
    });
    assert_eq!(let_go, Some(id));
    assert!(!pc_got_the_key(&pc), "let go without the key");
    // Agreed to pair with another PC: still none for this one.
    net.send(NetCmd::Dial {
        step: StepId(3),
        to: Dest::Addr(pc.addr()),
        pair: Some([42; 32]),
        pc_shows_code: false,
        takes: Takes::Any,
    });
    until_ended(&rx, 3);
    assert!(!pc_got_the_key(&pc), "another PC agreed to");
    net.send(NetCmd::Dial {
        step: StepId(4),
        to: Dest::Addr(pc.addr()),
        pair: Some(pc.key()),
        pc_shows_code: false,
        takes: Takes::Any,
    });
    assert!(pc_got_the_key(&pc), "the PC agreed to pair with");
    until_ended(&rx, 4);
    assert!(net.stop(Duration::from_secs(2)));
    pc.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Nothing at an address, or a file without one: missed at once.
#[test]
fn nothing_there_is_missed() {
    let dir = temp_dir("missed");
    let (pc, mut net, rx, _) = start(&dir, false, false);
    // A port nobody listens on any more.
    let free = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let addr = free.local_addr().unwrap();
    drop(free);
    dial(&net, 7, addr);
    wait(&rx, |e| {
        matches!(e, NetEvent::Missed { step: StepId(7) }).then_some(())
    });
    net.send(NetCmd::Dial {
        step: StepId(8),
        to: Dest::HostFile,
        pair: None,
        pc_shows_code: false,
        takes: Takes::Any,
    });
    wait(&rx, |e| {
        matches!(e, NetEvent::Missed { step: StepId(8) }).then_some(())
    });
    // An address already in a session is not dialed twice.
    dial(&net, 9, pc.addr());
    wait(&rx, |e| {
        matches!(e, NetEvent::Connected { .. }).then_some(())
    });
    dial(&net, 10, pc.addr());
    wait(&rx, |e| {
        matches!(e, NetEvent::Missed { step: StepId(10) }).then_some(())
    });
    // Closing ends the session with a goodbye.
    assert!(net.stop(Duration::from_secs(2)));
    wait_pc(&pc, |h| {
        *h == Happened::Goodbye {
            reason: HeadsetGoodbye::Quit.code(),
        }
    });
    pc.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

fn ask(net: &Net, step: u32, to: AskTo, pairing: bool) {
    net.send(NetCmd::Ask {
        step: StepId(step),
        to,
        pairing,
    });
}

/// What the answers to the query of step `step` were, once its wait is over.
fn answers(rx: &Receiver<NetEvent>, step: u32) -> Vec<FoundHost> {
    let mut heard = Vec::new();
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        let left = until.saturating_duration_since(Instant::now());
        match rx.recv_timeout(left).expect("the query did not end") {
            NetEvent::Heard(h) => heard.push(h),
            NetEvent::Missed { step: s } if s == StepId(step) => return heard,
            _ => {}
        }
    }
}

/// `file` in `dir`, once it holds `what` (it is written by the network thread).
fn wait_file(dir: &Path, file: &str, what: &str) -> String {
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        let text = std::fs::read_to_string(dir.join(file)).unwrap_or_default();
        if text.contains(what) {
            return text;
        }
        assert!(Instant::now() < until, "{file}: {text:?}, not {what:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A trusted PC that gave no find secret yet is not found by asking (it answers its
/// own headsets only), but by its last address once its session opened there; its
/// session gives the secret, and from then on a query finds it, with its tag. Forgotten,
/// neither: its secret and address are gone from the files.
#[test]
fn the_pc_is_found_by_asking_once_it_gave_its_secret() {
    let dir = temp_dir("asking");
    let (pc, mut net, rx, _) = start(&dir, false, false);
    let id = PcId::of(&pc.key());
    let headset = dir.join("headset");
    // Nothing known: a query around goes nowhere (no broadcast in tests); straight to
    // the PC it carries no tag of it, and gets no answer.
    ask(&net, 1, AskTo::Around { also: None }, false);
    assert!(answers(&rx, 1).is_empty());
    ask(&net, 2, AskTo::Exactly(pc.addr()), false);
    assert!(answers(&rx, 2).is_empty());
    wait_pc(&pc, |h| {
        *h == Happened::Asked {
            ours: false,
            answered: false,
        }
    });
    // The first session: its secret and its address are kept.
    dial(&net, 3, pc.addr());
    wait(&rx, |e| {
        matches!(e, NetEvent::Connected { .. }).then_some(())
    });
    let secrets = wait_file(&headset, "find_secrets", &secure::to_hex(&SECRET));
    assert!(secrets.starts_with("format 2\n"), "{secrets:?}");
    let pc_hex = secure::to_hex(&pc.key());
    wait_file(&headset, "last_hosts", &format!("{pc_hex} {}", pc.addr()));
    assert!(pc.drop_connection());
    wait(&rx, |e| matches!(e, NetEvent::Ended { .. }).then_some(()));
    // Now a query to the addresses known finds it, by its tag, and says where.
    ask(&net, 4, AskTo::Around { also: None }, false);
    let heard = answers(&rx, 4);
    assert_eq!(heard.len(), 1, "{heard:?}");
    assert_eq!(
        (
            heard[0].pc,
            heard[0].addr,
            heard[0].name.as_str(),
            heard[0].pairing
        ),
        (Some(id), pc.addr(), "Fake", false)
    );
    assert!(heard[0].at_last, "from the address it was kept at");
    wait_pc(&pc, |h| {
        *h == Happened::Asked {
            ours: true,
            answered: true,
        }
    });
    // Its last address by TCP (what the search does while it does not answer).
    net.send(NetCmd::Dial {
        step: StepId(5),
        to: Dest::LastOf(id),
        pair: None,
        pc_shows_code: false,
        takes: Takes::Any,
    });
    wait(&rx, |e| {
        matches!(e, NetEvent::Connected { pc: p, .. } if p == id).then_some(())
    });
    // Forgotten: its secret and address go; asked again, nothing answers for it.
    net.send(NetCmd::Forget(id));
    wait(&rx, |e| {
        matches!(
            e,
            NetEvent::Ended {
                step: StepId(5),
                ..
            }
        )
        .then_some(())
    });
    assert!(!wait_file(&headset, "find_secrets", "format 2").contains(&pc_hex));
    assert!(!wait_file(&headset, "last_hosts", "format 2").contains(&pc_hex));
    ask(&net, 6, AskTo::Around { also: None }, false);
    assert!(answers(&rx, 6).is_empty(), "nowhere to ask, nothing to tag");
    ask(&net, 7, AskTo::Exactly(pc.addr()), true);
    assert!(answers(&rx, 7).is_empty());
    net.send(NetCmd::Dial {
        step: StepId(8),
        to: Dest::LastOf(id),
        pair: None,
        pc_shows_code: false,
        takes: Takes::Any,
    });
    wait(&rx, |e| {
        matches!(e, NetEvent::Missed { step: StepId(8) }).then_some(())
    });
    assert!(net.stop(Duration::from_secs(2)));
    pc.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

/// The one last address earlier builds kept (`last_host`: the PC's number and address)
/// becomes that PC's in `last_hosts`, and the old file goes; the PC is then found by
/// it.
#[test]
fn the_last_address_of_earlier_builds_is_kept() {
    let dir = temp_dir("old-last");
    let headset = dir.join("headset");
    let pc_key = dir.join("pc-identity");
    let (_, key) = trust_each_other(&headset, &pc_key, "Fake").unwrap();
    let id = PcId::of(&key);
    std::fs::write(headset.join("last_host"), format!("{id} 127.0.0.1:1\n")).unwrap();
    let (pc, mut net, rx, _) = start(&dir, false, false);
    let pc_hex = secure::to_hex(&pc.key());
    wait_file(&headset, "last_hosts", &format!("{pc_hex} 127.0.0.1:1"));
    // The old file goes right after the new one is written: wait for that too.
    let until = Instant::now() + Duration::from_secs(10);
    while headset.join("last_host").exists() {
        assert!(Instant::now() < until, "last_host is still there");
        std::thread::sleep(Duration::from_millis(20));
    }
    // Its session at its real address replaces it.
    dial(&net, 1, pc.addr());
    wait(&rx, |e| {
        matches!(e, NetEvent::Connected { .. }).then_some(())
    });
    wait_file(&headset, "last_hosts", &format!("{pc_hex} {}", pc.addr()));
    assert!(net.stop(Duration::from_secs(2)));
    pc.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A PC of the classic handshake (0.1, or a development build from before ML-KEM)
/// answers the first message as its own: the headset says the PC needs an update (it
/// cannot know its version), ends the connection there and tries nothing older.
#[test]
fn a_pc_of_the_classic_handshake_is_to_be_updated() {
    let dir = temp_dir("classic-pc");
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let addr = listener.local_addr().unwrap();
    let classic = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        prostir_testkit::classic::answer_as_classic_pc(&stream).unwrap()
    });
    let (tx, rx) = mpsc::channel();
    let mut net = Net::start(
        Config {
            discovery_port: None,
            broadcast: false,
            ..Config::in_dir(&dir, None, "Test headset")
        },
        tx,
        Arc::new(FakeSource(Arc::default())),
        HeadsetState::default(),
    )
    .unwrap();
    net.send(NetCmd::Dial {
        step: StepId(1),
        to: Dest::Addr(addr),
        pair: None,
        pc_shows_code: false,
        takes: Takes::Any,
    });
    let seen = until_ended(&rx, 1);
    let told: Vec<_> = seen
        .iter()
        .filter_map(|e| match e {
            NetEvent::Incompatible { pc_newer, pc_app } => Some((*pc_newer, pc_app.as_str())),
            _ => None,
        })
        .collect();
    assert_eq!(told, [(false, "0.1.x")], "update the PC");
    let Some(NetEvent::Ended { pc, ended, .. }) = seen.last() else {
        panic!("no end");
    };
    assert_eq!(*pc, None, "its key never came");
    assert!(ended.incompatible);
    assert!(net.stop(Duration::from_secs(2)));
    assert_eq!(
        classic.join().unwrap(),
        b"",
        "nothing after the PC's answer"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A PC that pairs with code `code` shown on its side: it answers the headset's
/// pairing message with its own made from `code`, and confirms when the headset's tag
/// proves the same code. Its address and key, and what it asked of the headset's tag
/// (`true`: the codes matched), once the headset is gone.
fn pairing_pc(dir: &Path, code: &'static str) -> (SocketAddr, [u8; 32], JoinHandle<Vec<bool>>) {
    use prostir_proto::handshake;
    use prostir_proto::link::tcp::{Accepted, NoiseTcp, Plain};
    use prostir_proto::packet::{self, lane};
    use prostir_proto::secure::{Pairing, confirmation, tags_match};
    let identity = prostir_files::identity(&dir.join("pc-identity")).unwrap();
    let key = identity.public;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let addr = listener.local_addr().unwrap();
    let pc = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let Accepted::Link(mut link) =
            NoiseTcp::accept(stream, &identity, Arc::new(Plain)).unwrap()
        else {
            panic!("the classic suite");
        };
        handshake::read_first(&mut *link.receiver).unwrap();
        handshake::send_from_pc(
            &mut *link.sender,
            &HostMsg::Welcome {
                version: prostir_proto::PROTOCOL_VERSION,
                language: "en".into(),
            },
        )
        .unwrap();
        let mut send = |msg: HostMsg| {
            msg.encode()
                .and_then(|m| {
                    packet::send_whole(
                        &mut *link.sender,
                        lane::CONTROL,
                        prostir_proto::link::Class::Reliable,
                        m,
                        1200,
                    )
                })
                .is_ok()
        };
        let mut packets = ClientMsg::assembler();
        let mut secret = None;
        let mut matched = Vec::new();
        while let Ok(msg) = ClientMsg::recv(&mut *link.receiver, &mut packets) {
            match msg {
                // The PC shows the code: the headset asks it to.
                ClientMsg::PairBegin { headset_shows, .. } => {
                    assert!(!headset_shows, "the headset asked to show the code");
                }
                ClientMsg::PairMsg { msg } => {
                    let (pairing, ours) = Pairing::start(code);
                    secret = pairing.finish(&msg).ok();
                    if !send(HostMsg::PairMsg { msg: ours }) {
                        break;
                    }
                }
                ClientMsg::PairConfirm { tag } => {
                    let Some(secret) = &secret else { break };
                    let ok = tags_match(
                        &tag,
                        &confirmation(secret, "headset", &link.peer, &identity.public),
                    );
                    matched.push(ok);
                    let tag = ok.then(|| confirmation(secret, "pc", &link.peer, &identity.public));
                    if !send(HostMsg::PairResult { tag, reason: 0 }) {
                        break;
                    }
                }
                _ => {}
            }
        }
        matched
    });
    (addr, key, pc)
}

/// The PC shows the code and the user types it in the headset, while the session of
/// another PC is open: the code goes to the connection that waits for it, and is the
/// one the pairing uses, so the PC is paired with and kept.
#[test]
fn the_code_typed_in_the_headset_pairs_it_with_the_pc() {
    let dir = temp_dir("typed-code");
    let (open, mut net, rx, _) = start(&dir, false, false);
    dial(&net, 1, open.addr());
    wait(&rx, |e| match e {
        NetEvent::Connected { pc, .. } => Some(pc),
        _ => None,
    });
    let other = dir.join("other");
    std::fs::create_dir_all(&other).unwrap();
    let (addr, key, pc) = pairing_pc(&other, "482913");
    net.send(NetCmd::Dial {
        step: StepId(2),
        to: Dest::Addr(addr),
        pair: Some(key),
        pc_shows_code: true,
        takes: Takes::Any,
    });
    let shown = wait(&rx, |e| match e {
        NetEvent::Pairing { code, .. } => Some(code),
        _ => None,
    });
    assert_eq!(shown, None, "the PC shows it, the headset does not");
    net.send(NetCmd::SubmitCode("482913".into()));
    let id = PcId::of(&key);
    let list = wait(&rx, |e| match e {
        NetEvent::Paired(list) if list.iter().any(|p| p.pc == id) => Some(list),
        NetEvent::PairingFailed => panic!("the codes did not match"),
        _ => None,
    });
    assert_eq!(list.len(), 2);
    assert!(net.stop(Duration::from_secs(2)));
    assert_eq!(pc.join().unwrap(), [true]);
    open.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Hanging up (the user went back from pairing) ends the connections whose session
/// has not opened, and leaves the open session of another PC as it is.
#[test]
fn hanging_up_ends_only_the_pairing() {
    let dir = temp_dir("hang-up");
    let (open, mut net, rx, _) = start(&dir, false, false);
    dial(&net, 1, open.addr());
    wait(&rx, |e| match e {
        NetEvent::Connected { pc, .. } => Some(pc),
        _ => None,
    });
    let other = dir.join("other");
    std::fs::create_dir_all(&other).unwrap();
    let (addr, key, pc) = pairing_pc(&other, "482913");
    net.send(NetCmd::Dial {
        step: StepId(2),
        to: Dest::Addr(addr),
        pair: Some(key),
        pc_shows_code: true,
        takes: Takes::Any,
    });
    wait(&rx, |e| match e {
        NetEvent::Pairing { .. } => Some(()),
        _ => None,
    });
    net.send(NetCmd::Hangup);
    let ended = wait(&rx, |e| match e {
        NetEvent::Ended { step, .. } => Some(step),
        _ => None,
    });
    assert_eq!(ended, StepId(2), "the pairing ends, not the open session");
    assert!(pc.join().unwrap().is_empty(), "no code was tried");
    // The open session is still there: a goodbye now is its first.
    net.send(NetCmd::Leave(
        PcId::of(&open.key()),
        HeadsetGoodbye::OtherPc,
    ));
    wait_pc(&open, |h| {
        *h == Happened::Goodbye {
            reason: HeadsetGoodbye::OtherPc.code(),
        }
    });
    assert!(net.stop(Duration::from_secs(2)));
    open.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Sound plays only in the session of the PC the sound is with: none from a PC it is
/// not with, and none once it is with no PC.
#[test]
fn only_the_pc_the_sound_is_with_is_played() {
    let dir = temp_dir("sound-with");
    let (pc, mut net, rx, played) = start(&dir, false, false);
    let id = PcId::of(&pc.key());
    dial(&net, 1, pc.addr());
    wait(&rx, |e| match e {
        NetEvent::Connected { pc, .. } => Some(pc),
        _ => None,
    });
    // The fake PC takes commands once its side of the session is open too.
    wait_pc(&pc, |h| matches!(h, Happened::Opened { .. }));
    let slice = |seq: u32| HostMsg::Audio {
        seq,
        at: u64::from(seq) * 480,
        pcm: vec![0; 480 * 4],
    };
    // A notice after each slice: the session reads both in order, so once the notice
    // is told the slice was taken.
    let sent_and_read = |seq: u32| {
        assert!(pc.send_with_tail(slice(seq), Vec::new()));
        let text = format!("after {seq}");
        assert!(pc.send_with_tail(HostMsg::Notice { text: text.clone() }, Vec::new()));
        wait(&rx, |e| {
            matches!(e, NetEvent::Notice(_, t) if t == text).then_some(())
        });
    };
    net.send(NetCmd::MediaTo(Some(PcId::of(&[42; 32]))));
    sent_and_read(0);
    assert_eq!(played.slices.load(Ordering::Relaxed), 0, "another PC's");
    net.send(NetCmd::MediaTo(None));
    sent_and_read(1);
    assert_eq!(played.slices.load(Ordering::Relaxed), 0, "with no PC");
    net.send(NetCmd::MediaTo(Some(id)));
    let until = Instant::now() + Duration::from_secs(10);
    let mut seq = 2;
    while played.slices.load(Ordering::Relaxed) == 0 {
        assert!(Instant::now() < until, "the sound of its PC is not played");
        sent_and_read(seq);
        seq += 1;
    }
    assert!(net.stop(Duration::from_secs(2)));
    pc.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

/// The network thread runs until it is stopped, and stopping it ends its sessions with
/// a goodbye and returns as soon as it ended (not after all the time it is given); so
/// does letting go of it.
#[test]
fn stopping_or_dropping_the_network_ends_its_sessions_at_once() {
    for drop_it in [false, true] {
        let dir = temp_dir(&format!("stop-{drop_it}"));
        let (pc, mut net, rx, _) = start(&dir, false, false);
        dial(&net, 1, pc.addr());
        wait(&rx, |e| match e {
            NetEvent::Connected { pc, .. } => Some(pc),
            _ => None,
        });
        assert!(!net.is_finished(), "it runs");
        let began = Instant::now();
        if drop_it {
            drop(net);
        } else {
            assert!(net.stop(Duration::from_secs(20)));
        }
        assert!(
            began.elapsed() < Duration::from_secs(10),
            "{:?}",
            began.elapsed()
        );
        wait_pc(&pc, |h| {
            *h == Happened::Goodbye {
                reason: HeadsetGoodbye::Quit.code(),
            }
        });
        pc.stop();
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// What a session says of its PC (its own name, its find secret, where it is) is kept
/// for a PC the headset trusts, and not for one forgotten while that news was still on
/// its way: a forgotten PC is not named again, and its secret and address stay out of
/// the files.
///
/// As in `a_name_after_a_forget_does_not_bring_the_pc_back`, the network thread is held
/// so that the order is certain: the Forget, then the forgotten PC's news, then the news
/// of another PC still trusted. Once the other PC's news is in the files, the forgotten
/// PC's was handled too.
#[test]
fn only_a_trusted_pcs_news_is_kept() {
    let dir = temp_dir("news-kept");
    let headset = dir.join("headset");
    let (_, other) = trust_each_other(&headset, &dir.join("other-identity"), "Other").unwrap();
    let (pc, mut net, rx, _) = start(&dir, false, false);
    let id = PcId::of(&pc.key());
    let list = wait(&rx, |e| match e {
        NetEvent::Paired(list) => Some(list),
        _ => None,
    });
    assert_eq!(list.len(), 2, "{list:?}");
    let forgotten_hex = secure::to_hex(&pc.key());
    let (here, there): (SocketAddr, SocketAddr) = (
        "127.0.0.1:41001".parse().unwrap(),
        "127.0.0.1:41002".parse().unwrap(),
    );
    let go = net.hold();
    net.send(NetCmd::Forget(id));
    for (key, name, secret, addr) in [
        (pc.key(), "Renamed", [8; 32], there),
        (other, "Other renamed", [9; 32], here),
    ] {
        net.shared.note(Inbox::Named {
            key,
            name: name.into(),
        });
        net.shared.note(Inbox::Secret { key, secret });
        net.shared.note(Inbox::Seen { key, addr });
    }
    drop(go);
    let list = wait(&rx, |e| match e {
        NetEvent::Paired(list) if list.iter().any(|p| p.name == "Other renamed") => Some(list),
        _ => None,
    });
    assert_eq!(
        list,
        [PairedPc {
            pc: PcId::of(&other),
            name: "Other renamed".into()
        }]
    );
    let secrets = wait_file(&headset, "find_secrets", &secure::to_hex(&[9; 32]));
    assert!(!secrets.contains(&forgotten_hex), "{secrets:?}");
    let last = wait_file(&headset, "last_hosts", &here.to_string());
    assert!(!last.contains(&forgotten_hex), "{last:?}");
    let kept = std::fs::read_to_string(headset.join("paired_hosts")).unwrap();
    assert!(!kept.contains(&forgotten_hex), "{kept:?}");
    assert!(net.stop(Duration::from_secs(2)));
    pc.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A trusted PC that opens its session and then ignores the headset's goodbye: it
/// never closes the connection itself, and reads on and keeps sending until the
/// headset closes it. Its address and key, and what it saw: whether the goodbye came,
/// and when it found the connection closed.
fn deaf_pc(identity: &Path) -> (SocketAddr, [u8; 32], JoinHandle<(bool, Instant)>) {
    use prostir_proto::handshake;
    use prostir_proto::link::tcp::{Accepted, NoiseTcp, Plain};
    use prostir_proto::packet::{self, lane};
    use prostir_proto::state::{PcInfo, PcState, os};
    let identity = prostir_files::identity(identity).unwrap();
    let key = identity.public;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let addr = listener.local_addr().unwrap();
    let pc = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let Accepted::Link(mut link) =
            NoiseTcp::accept(stream, &identity, Arc::new(Plain)).unwrap()
        else {
            panic!("the classic suite");
        };
        handshake::read_first(&mut *link.receiver).unwrap();
        handshake::send_from_pc(
            &mut *link.sender,
            &HostMsg::Welcome {
                version: prostir_proto::PROTOCOL_VERSION,
                language: "en".into(),
            },
        )
        .unwrap();
        let mut send = |msg: HostMsg| {
            msg.encode()
                .and_then(|m| {
                    packet::send_whole(
                        &mut *link.sender,
                        lane::CONTROL,
                        prostir_proto::link::Class::Reliable,
                        m,
                        1200,
                    )
                })
                .is_ok()
        };
        let mut packets = ClientMsg::assembler();
        assert!(matches!(
            ClientMsg::recv(&mut *link.receiver, &mut packets).unwrap(),
            ClientMsg::Open { .. }
        ));
        let state = PcState {
            info: Some(PcInfo {
                name: "Deaf".into(),
                app: "0.2.0".into(),
                language: "en".into(),
                os: os::LINUX,
                desktop: "Test".into(),
            }),
            ..PcState::default()
        };
        assert!(send(state.snapshot().unwrap()));
        // Everything the headset says is read and ignored, the goodbye too; the
        // connection is closed only by the headset, which shows as a send that fails.
        link.receiver
            .set_idle_limit(Some(Duration::from_millis(10)));
        let mut goodbye = false;
        let mut reading = true;
        loop {
            while reading {
                match ClientMsg::recv(&mut *link.receiver, &mut packets) {
                    Ok(ClientMsg::Goodbye { .. }) => goodbye = true,
                    Ok(_) => {}
                    Err(e) if e.kind() == io::ErrorKind::TimedOut => break,
                    Err(_) => reading = false,
                }
            }
            let notice = HostMsg::Notice {
                text: "still here".into(),
            };
            if !send(notice) {
                return (goodbye, Instant::now());
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    });
    (addr, key, pc)
}

/// The app closes while a PC ignores the goodbye and keeps the connection, and another
/// PC's session ends at the goodbye as it should: the headset gives the PC
/// `QUIT_WITHIN` to close, then closes the connection itself, so it is closed before
/// the network thread's time is up (`QUIT_WITHIN` and `CLOSE_WITHIN`), whatever the
/// other session did meanwhile.
#[test]
fn a_pc_that_ignores_the_goodbye_is_closed_when_the_app_closes() {
    let dir = temp_dir("deaf-pc");
    let deaf_identity = dir.join("deaf-identity");
    trust_each_other(&dir.join("headset"), &deaf_identity, "Deaf").unwrap();
    let (deaf_addr, deaf_key, deaf) = deaf_pc(&deaf_identity);
    let (pc, mut net, rx, _) = start(&dir, false, false);
    dial(&net, 1, pc.addr());
    dial(&net, 2, deaf_addr);
    let mut open = Vec::new();
    while open.len() < 2 {
        open.push(wait(&rx, |e| match e {
            NetEvent::Connected { pc, .. } => Some(pc),
            _ => None,
        }));
    }
    assert!(open.contains(&PcId::of(&deaf_key)), "{open:?}");
    let began = Instant::now();
    assert!(net.stop(Duration::from_secs(5)));
    wait_pc(&pc, |h| {
        *h == Happened::Goodbye {
            reason: HeadsetGoodbye::Quit.code(),
        }
    });
    let (goodbye, closed_at) = deaf.join().unwrap();
    assert!(goodbye, "the deaf PC was told goodbye");
    let closed = closed_at.duration_since(began);
    assert!(
        closed >= QUIT_WITHIN && closed < QUIT_WITHIN + CLOSE_WITHIN,
        "closed after {closed:?}"
    );
    pc.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

/// The headset's network thread for a dial to a PC made by hand, its files in `dir`,
/// a PC's welcome due within `setup_within`.
fn net_alone(dir: &Path, setup_within: Duration) -> (Net, Receiver<NetEvent>) {
    let (tx, rx) = mpsc::channel();
    let net = Net::start(
        Config {
            discovery_port: None,
            broadcast: false,
            setup_within,
            ..Config::in_dir(dir, None, "Test headset")
        },
        tx,
        Arc::new(FakeSource(Arc::default())),
        HeadsetState::default(),
    )
    .unwrap();
    (net, rx)
}

/// A PC that sends a byte of its handshake now and then, each well within a read's
/// timeout, never gets to hold the dial: it ends once the time to the welcome is over.
#[test]
fn a_pc_that_drips_its_handshake_is_let_go() {
    let dir = temp_dir("dripping-pc");
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let addr = listener.local_addr().unwrap();
    let pc = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        // A frame of 65535 bytes, a byte at a time, until the headset hangs up.
        let frame = [0xff, 0xff].into_iter().chain(std::iter::repeat(7));
        for (sent, b) in frame.enumerate() {
            if stream.write_all(&[b]).is_err() || sent > 200 {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    });
    let (mut net, rx) = net_alone(&dir, Duration::from_secs(1));
    let began = Instant::now();
    dial(&net, 1, addr);
    let seen = until_ended(&rx, 1);
    assert!(
        began.elapsed() < Duration::from_secs(5),
        "ended after {:?}",
        began.elapsed()
    );
    assert!(matches!(
        seen.last(),
        Some(NetEvent::Ended { pc: None, .. })
    ));
    assert!(net.stop(Duration::from_secs(2)));
    pc.join().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A PC's version in its refusal (`Incompatible`) reaches the menu as version-like
/// characters only, and short: the PC is not trusted yet (the user agreed to pair
/// with it, so the handshake went on).
#[test]
fn a_refusing_pcs_version_is_cleaned() {
    use prostir_proto::handshake;
    let dir = temp_dir("refusing-version");
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let addr = listener.local_addr().unwrap();
    let id = prostir_files::identity(&dir.join("pc").join("key")).unwrap();
    let key = id.public;
    let pc = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let Accepted::Link(mut link) = NoiseTcp::accept(stream, &id, Arc::new(Plain)).unwrap()
        else {
            panic!("the classic suite");
        };
        handshake::read_first(&mut *link.receiver).unwrap();
        let app = format!("0.9.0\u{202e}<b>\n{}", "9".repeat(100));
        handshake::send_from_pc(
            &mut *link.sender,
            &HostMsg::Incompatible { protocol: 9, app },
        )
        .unwrap();
        link.close_gently();
    });
    let (mut net, rx) = net_alone(&dir.join("headset"), link::SETUP_WITHIN);
    net.send(NetCmd::Dial {
        step: StepId(1),
        to: Dest::Addr(addr),
        pair: Some(key),
        pc_shows_code: false,
        takes: Takes::Any,
    });
    let told: Vec<String> = until_ended(&rx, 1)
        .into_iter()
        .filter_map(|e| match e {
            NetEvent::Incompatible { pc_app, .. } => Some(pc_app),
            _ => None,
        })
        .collect();
    assert_eq!(told, [format!("0.9.0b{}", "9".repeat(18))]);
    assert!(net.stop(Duration::from_secs(2)));
    pc.join().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}
