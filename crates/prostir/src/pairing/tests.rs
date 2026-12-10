use super::*;
use std::io::Write;
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::mpsc::RecvTimeoutError;

use prostir_proto::handshake::Answer;
use prostir_proto::link::tcp::Plain;
use prostir_proto::link::{StreamReader, StreamWriter};
use prostir_testkit::classic::ClassicHeadset;

/// The headset's end of a connection in a test.
struct Headset {
    link: Link,
    packets: Assembler,
    id: Identity,
}

impl Headset {
    fn connect(stream: TcpStream, id: Identity) -> Self {
        let link = NoiseTcp::connect(stream, &id, Arc::new(Plain), |_| true).unwrap();
        Self {
            link,
            packets: HostMsg::assembler(),
            id,
        }
    }

    fn send(&mut self, msg: ClientMsg) {
        let msg = msg.encode().unwrap();
        packet::send_whole(
            &mut *self.link.sender,
            lane::CONTROL,
            Class::Reliable,
            msg,
            FRAGMENT,
        )
        .unwrap();
    }

    fn recv(&mut self) -> io::Result<HostMsg> {
        HostMsg::recv(&mut *self.link.receiver, &mut self.packets)
    }

    /// Says hello as this version does; packets follow a welcome.
    fn hello(&mut self, version: u32) -> Answer {
        let hello = ClientMsg::Hello {
            version,
            min: version,
            app: prostir_proto::app_version("0.2.0"),
        };
        // Alone in its record, as protocol 2 says hello.
        let mut bytes = Vec::new();
        hello.write(&mut bytes).unwrap();
        self.write_as_v1(&bytes);
        handshake::read_answer(&mut *self.link.receiver).unwrap()
    }

    /// Bytes as a headset of protocol 1 (0.1.x) writes them: one stream.
    fn write_as_v1(&mut self, bytes: &[u8]) {
        StreamWriter(&mut *self.link.sender)
            .write_all(bytes)
            .unwrap();
    }

    /// The messages a headset of protocol 1 reads, the way it reads them: tag,
    /// length, payload, from one stream.
    fn read_as_v1(&mut self) -> Vec<(u8, Vec<u8>)> {
        use std::io::Read;
        let mut r = StreamReader::new(&mut *self.link.receiver);
        let mut msgs = Vec::new();
        let mut header = [0u8; 5];
        while r.read_exact(&mut header).is_ok() {
            let len = u32::from_le_bytes(header[1..].try_into().unwrap());
            let mut payload = vec![0u8; len as usize];
            r.read_exact(&mut payload).unwrap();
            msgs.push((header[0], payload));
        }
        msgs
    }
}

/// The headset's side of a pairing attempt, as the Quest app does it.
fn headset(mut h: Headset, code: &str) -> bool {
    let peer = h.link.peer.clone();
    let (p, msg) = Pairing::start(code);
    h.send(ClientMsg::PairMsg { msg });
    let HostMsg::PairMsg { msg: theirs } = h.recv().unwrap() else {
        panic!("expected PairMsg")
    };
    let key = p.finish(&theirs).unwrap();
    h.send(ClientMsg::PairConfirm {
        tag: confirmation(&key, "headset", &peer, &h.id.public),
    });
    let HostMsg::PairResult { tag, .. } = h.recv().unwrap() else {
        panic!("expected PairResult")
    };
    tag.is_some_and(|tag| tags_match(&tag, &confirmation(&key, "pc", &peer, &h.id.public)))
}

fn identity(name: &str) -> Identity {
    let dir = std::env::temp_dir().join(format!("prostir-{name}-{}", std::process::id()));
    let id = prostir_files::identity(&dir.join("key")).unwrap();
    std::fs::remove_dir_all(dir).unwrap();
    id
}

fn run(pc_code: &'static str, headset_code: &'static str) -> (bool, bool) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    let id = identity(&format!("pair-h-{pc_code}{headset_code}"));
    let h = std::thread::spawn(move || {
        headset(
            Headset::connect(TcpStream::connect(addr).unwrap(), id),
            headset_code,
        )
    });
    let (s, _) = l.accept().unwrap();
    let id = identity(&format!("pair-p-{pc_code}{headset_code}"));
    let Accepted::Link(link) = NoiseTcp::accept(s, &id, Arc::new(Plain)).unwrap() else {
        panic!("the classic suite");
    };
    let peer = link.peer.clone();
    let mut conn = Connection {
        link,
        packets: ClientMsg::assembler(),
        app: String::new(),
    };
    let pc = pair(&mut conn, &id, &peer, pc_code).unwrap();
    (pc, h.join().unwrap())
}

#[test]
fn same_code_pairs_both_sides() {
    assert_eq!(run("123456", "123456"), (true, true));
}

#[test]
fn different_code_pairs_neither() {
    assert_eq!(run("123456", "654321"), (false, false));
}

/// A PC in a test: its keys in a directory of its own, the headsets it trusts as its
/// store would say, and a control loop of its own that serves its pairing desk (the
/// test looks at the desk too).
struct TestPc {
    dir: PathBuf,
    security: Security,
    deadlines: Deadlines,
    events: EventSink,
    desk: Arc<Mutex<PairingDesk>>,
    /// The keys of the headsets that paired, as the control loop was told.
    paired: Arc<Mutex<Vec<[u8; 32]>>>,
    serving: Option<std::thread::JoinHandle<()>>,
}

impl TestPc {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("prostir-{name}-p-{}", std::process::id()));
        let view = crate::store::TrustView::of(&crate::store::Peers::default(), [5; 32]);
        let security = Security {
            identity: Arc::new(prostir_files::identity(&dir.join("key")).unwrap()),
            trust: Arc::new(crate::store::Trust::new(view)),
        };
        let (events, told) = crate::events::channel();
        // The pairing window open, as "Pair a new headset" opens it.
        let mut desk = PairingDesk::new(events.clone());
        desk.pairing_opened();
        let desk = Arc::new(Mutex::new(desk));
        let paired = Arc::new(Mutex::new(Vec::new()));
        let serving = {
            let (desk, paired) = (Arc::clone(&desk), Arc::clone(&paired));
            std::thread::spawn(move || serve(&told, &desk, &paired))
        };
        Self {
            dir,
            security,
            deadlines: Deadlines::start(events.clone()).unwrap(),
            events,
            desk,
            paired,
            serving: Some(serving),
        }
    }

    /// Waits up to 5 s until `done` says so of the desk (the control loop took what
    /// was sent to it).
    fn settle(&self, what: &str, done: impl Fn(&PairingDesk) -> bool) {
        let until = Instant::now() + Duration::from_secs(5);
        while !done(&self.desk.lock().unwrap()) {
            assert!(Instant::now() < until, "{what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Trusts the headset with key `key`, as the store does once it paired.
    fn trust(&self, key: [u8; 32]) {
        let mut peers = crate::store::Peers::default();
        peers.pair(key, "test headset");
        let view = crate::store::TrustView::of(&peers, [5; 32]);
        self.security.trust.replace(view);
    }

    /// The headset's key file `connect` loads (and removes once it is done).
    fn headset_key(&self) -> PathBuf {
        let name = self
            .dir
            .file_name()
            .unwrap()
            .to_string_lossy()
            .replace("-p-", "-h-");
        std::env::temp_dir().join(name).join("key")
    }

    /// The keys of the headsets that paired, as the control loop was told.
    fn paired(&self) -> Vec<[u8; 32]> {
        self.paired.lock().unwrap().clone()
    }

    /// Waits up to 5 s until the control loop was told of `n` headsets that paired (it
    /// takes the end of an attempt a moment after the connection is through).
    fn wait_paired(&self, n: usize) {
        let until = Instant::now() + Duration::from_secs(5);
        while self.paired().len() < n {
            assert!(Instant::now() < until, "the control loop was not told");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// The test PC's control loop, as far as pairing goes: what the connections ask of the
/// desk, until `Event::Quit`.
fn serve(told: &Receiver<Event>, desk: &Mutex<PairingDesk>, paired: &Mutex<Vec<[u8; 32]>>) {
    loop {
        let due = desk.lock().unwrap().due();
        let event = match due {
            None => told.recv().ok(),
            Some(at) => match told.recv_timeout(at.saturating_duration_since(Instant::now())) {
                Ok(event) => Some(event),
                Err(RecvTimeoutError::Timeout) => {
                    desk.lock().unwrap().expire(Instant::now());
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => None,
            },
        };
        let now = Instant::now();
        let mut desk = desk.lock().unwrap();
        match event {
            Some(Event::PairTurn { ask, reply }) => desk.ask(ask, reply, now),
            Some(Event::PairEnded { ticket, outcome }) => {
                if let Outcome::Paired { key, .. } = &outcome {
                    paired.lock().unwrap().push(*key);
                }
                let _ = desk.ended(ticket, &outcome, now);
            }
            Some(Event::TurnedAway { app, reply }) => {
                let _ = reply.try_send(desk.turned_away(&app, now));
            }
            Some(Event::Quit) | None => return,
            Some(_) => {}
        }
    }
}

impl Drop for TestPc {
    fn drop(&mut self) {
        self.events.send(Event::Quit);
        if let Some(serving) = self.serving.take() {
            let _ = serving.join();
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Runs `headset` against a PC that accepts one connection; what each side got.
fn connect<T: Send + 'static>(
    pc: &TestPc,
    headset: impl FnOnce(&mut Headset) -> T + Send + 'static,
) -> (Result<()>, T) {
    connect_as(pc, None, headset)
}

/// As [`connect`], the headset's handshake the classic one of `classic` when given.
fn connect_as<T: Send + 'static>(
    pc: &TestPc,
    classic: Option<ClassicHeadset>,
    headset: impl FnOnce(&mut Headset) -> T + Send + 'static,
) -> (Result<()>, T) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    let name = pc
        .dir
        .file_name()
        .unwrap()
        .to_string_lossy()
        .replace("-p-", "-h-");
    let h = std::thread::spawn(move || {
        let stream = TcpStream::connect(addr).unwrap();
        let dir = std::env::temp_dir().join(name);
        let id = prostir_files::identity(&dir.join("key")).unwrap();
        let mut h = match classic {
            Some(old) => Headset {
                link: old.connect(stream).unwrap(),
                packets: HostMsg::assembler(),
                id,
            },
            None => Headset::connect(stream, id),
        };
        let got = headset(&mut h);
        std::fs::remove_dir_all(dir).unwrap();
        got
    });
    let (s, _) = l.accept().unwrap();
    // The headset reads until the PC hangs up.
    // A snapshot, as the session would send it, then the PC hangs up.
    let accepted = accept(s, &pc.security, &pc.deadlines, &pc.events).map(|(mut conn, _)| {
        let _ = conn.send(HostMsg::Snapshot { parts: Vec::new() });
        conn.link.closer.close();
    });
    (accepted, h.join().unwrap())
}

/// What a PC of protocol 1 or 2 tells a headset of protocol 1 that it turns away:
/// a text naming the side to update (tag 6), then the PC's protocol and app
/// version (tag 17), in the bytes protocol 1 reads.
fn assert_told_to_update(msgs: &[(u8, Vec<u8>)]) {
    let [(6, text), (17, incompatible)] = msgs else {
        panic!("expected an error and Incompatible, got {msgs:?}")
    };
    let text = String::from_utf8(text.clone()).unwrap();
    assert!(text.contains("Prostir"), "{text}");
    let mut expected = PROTOCOL_VERSION.to_le_bytes().to_vec();
    expected.extend_from_slice(prostir_proto::app_version(env!("CARGO_PKG_VERSION")).as_bytes());
    assert_eq!(incompatible, &expected);
}

/// A headset from another protocol version learns which side to update.
#[test]
fn other_protocol_is_told_to_update() {
    let pc = TestPc::new("ver");
    let (refused, answer) = connect(&pc, |h| h.hello(PROTOCOL_VERSION + 1));
    assert!(refused.is_err(), "the session must not start");
    assert_eq!(
        answer,
        Answer::Incompatible {
            protocol: PROTOCOL_VERSION,
            app: prostir_proto::app_version(env!("CARGO_PKG_VERSION")),
        }
    );
    // Older headsets show the text before it; it names the side to update.
    let (_, msgs) = connect(&pc, |h| {
        h.write_as_v1(&{
            let mut hello = Vec::new();
            ClientMsg::Hello {
                version: 9,
                min: 9,
                app: "9.9.9".into(),
            }
            .write(&mut hello)
            .unwrap();
            hello
        });
        h.read_as_v1()
    });
    let [(6, text), (17, _)] = &msgs[..] else {
        panic!("expected an error and Incompatible, got {msgs:?}")
    };
    assert!(String::from_utf8_lossy(text).contains("Prostir"));
}

/// A headset that closes the link before its hello (a USB dial for another PC lets go
/// of this one so) is not an error worth a warning: it is told apart.
#[test]
fn a_hang_up_before_the_hello_is_told_apart() {
    let pc = TestPc::new("no-hello");
    let (refused, ()) = connect(&pc, |h| h.link.closer.close());
    let e = refused.unwrap_err();
    assert!(e.is::<HungUpBeforeHello>(), "{e:#}");
}

/// A headset that closes the link after the PC's handshake message, before its key
/// (it neither trusts this PC nor pairs with it), is told apart too, and logged at
/// debug, not as a warning: a searching headset does so every few seconds.
#[test]
fn a_hang_up_before_the_headsets_key_is_told_apart() {
    let pc = TestPc::new("no-key");
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    let h = std::thread::spawn(move || {
        let id = identity("no-key-h");
        let stream = TcpStream::connect(addr).unwrap();
        NoiseTcp::connect(stream, &id, Arc::new(Plain), |_| false).is_err()
    });
    let (s, _) = l.accept().unwrap();
    let e = accept(s, &pc.security, &pc.deadlines, &pc.events)
        .err()
        .expect("no session without the headset's key");
    assert!(h.join().unwrap());
    assert!(hung_up_before_key(&e), "{e:#}");
    assert!(crate::listen::quiet(&e), "{e:#}");
}

/// A development build of another revision speaks the same protocol version but
/// other messages: it is turned away, told by the PC's revision which side is older.
#[test]
fn another_development_revision_is_turned_away() {
    let Some(ours) = prostir_proto::PROTO_REVISION else {
        return;
    };
    turned_away_at_hello("rev", format!("0.2.0-dev+p{}", ours + 1));
}

/// A development build of the same revision whose keys change at another count (the
/// end-to-end build's every 64 records, `+p7r64`, or the usual 2^20) is turned away at
/// `Hello` the same way, before the first key change could fail to decrypt.
#[test]
fn a_build_whose_keys_change_at_another_count_is_turned_away() {
    let Some(ours) = prostir_proto::PROTO_REVISION else {
        return;
    };
    let ours_app = prostir_proto::app_version("0.2.0");
    let other = if ours_app.ends_with("r64") {
        format!("0.2.0-dev+p{ours}")
    } else {
        format!("0.2.0-dev+p{ours}r64")
    };
    turned_away_at_hello("rekey", other);
}

/// The headset says hello as `app`: the PC answers `Incompatible` with its own app
/// version, and no session starts.
fn turned_away_at_hello(name: &str, app: String) {
    let ours = prostir_proto::PROTO_REVISION;
    let pc = TestPc::new(name);
    let (refused, answer) = connect(&pc, move |h| {
        let hello = ClientMsg::Hello {
            version: PROTOCOL_VERSION,
            min: PROTOCOL_VERSION,
            app,
        };
        let mut bytes = Vec::new();
        hello.write(&mut bytes).unwrap();
        h.write_as_v1(&bytes);
        handshake::read_answer(&mut *h.link.receiver).unwrap()
    });
    assert!(refused.is_err(), "the session must not start");
    let Answer::Incompatible { protocol, app } = answer else {
        panic!("expected Incompatible, got {answer:?}");
    };
    assert_eq!(protocol, PROTOCOL_VERSION);
    assert_eq!(prostir_proto::revision_of(&app), ours);
    assert!(
        !prostir_proto::peer_is_newer(protocol, &app),
        "the headset is newer or the same"
    );
}

/// A 0.1 headset says hello in protocol 1 and is told to update, in bytes it reads.
#[test]
fn a_protocol_1_hello_is_told_to_update() {
    let pc = TestPc::new("v1");
    let (refused, msgs) = connect(&pc, |h| {
        // Hello as 0.1.1 sends it: tag 101, length, version 1, min 1, its version.
        let mut hello = vec![101, 13, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0];
        hello.extend_from_slice(b"0.1.1");
        h.write_as_v1(&hello);
        h.read_as_v1()
    });
    assert!(refused.is_err(), "the session must not start");
    assert_told_to_update(&msgs);
}

/// A 0.1 headset that does not trust the PC yet asks to pair before saying hello:
/// it is told to update instead of pairing in a protocol it does not speak.
#[test]
fn a_protocol_1_pairing_request_is_told_to_update() {
    let pc = TestPc::new("v1pair");
    let (refused, msgs) = connect(&pc, |h| {
        // PairBegin as 0.1.1 sends it: the headset shows the code, then its name;
        // right after it, its 33-byte SPAKE2 message, which the PC never reads.
        let mut begin = vec![109, 11, 0, 0, 0, 1];
        begin.extend_from_slice(b"Meta Quest");
        let (_, msg) = Pairing::start("123456");
        begin.extend_from_slice(&[110, 33, 0, 0, 0]);
        begin.extend_from_slice(&msg);
        h.write_as_v1(&begin);
        h.read_as_v1()
    });
    assert!(refused.is_err(), "no pairing and no session");
    assert_told_to_update(&msgs);
    assert!(pc.paired().is_empty());
}

/// A 0.1 headset (the classic handshake) says hello in protocol 1 and is told to
/// update, in bytes it reads.
#[test]
fn a_classic_headset_saying_hello_is_told_to_update() {
    let pc = TestPc::new("classic-hello");
    let (refused, msgs) = connect_as(&pc, Some(ClassicHeadset::new()), |h| {
        let mut hello = vec![101, 13, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0];
        hello.extend_from_slice(b"0.1.3");
        h.write_as_v1(&hello);
        h.read_as_v1()
    });
    assert!(refused.is_err(), "the session must not start");
    assert_told_to_update(&msgs);
}

/// A 0.1 headset (the classic handshake) that asks to pair first is told to update,
/// and nothing is paired.
#[test]
fn a_classic_headset_asking_to_pair_is_told_to_update() {
    let pc = TestPc::new("classic-pair");
    let (refused, msgs) = connect_as(&pc, Some(ClassicHeadset::new()), |h| {
        let mut begin = vec![109, 11, 0, 0, 0, 1];
        begin.extend_from_slice(b"Meta Quest");
        let (_, msg) = Pairing::start("123456");
        begin.extend_from_slice(&[110, 33, 0, 0, 0]);
        begin.extend_from_slice(&msg);
        h.write_as_v1(&begin);
        h.read_as_v1()
    });
    assert!(refused.is_err(), "no pairing and no session");
    assert_told_to_update(&msgs);
    assert!(pc.paired().is_empty());
}

/// A headset of the classic handshake gets no further than being told to update even
/// when the PC trusts its key and it says the hello of this very build, then asks to
/// pair and to open its session: no welcome, no pairing, no session.
#[test]
fn a_trusted_classic_headset_with_this_hello_is_still_only_told_to_update() {
    let pc = TestPc::new("classic-trusted");
    let old = ClassicHeadset::new();
    pc.trust(old.public);
    let (refused, msgs) = connect_as(&pc, Some(old), |h| {
        let mut bytes = Vec::new();
        ClientMsg::Hello {
            version: PROTOCOL_VERSION,
            min: PROTOCOL_VERSION,
            app: prostir_proto::app_version(env!("CARGO_PKG_VERSION")),
        }
        .write(&mut bytes)
        .unwrap();
        h.write_as_v1(&bytes);
        h.send(ClientMsg::PairBegin {
            headset_shows: false,
            name: "Quest".into(),
        });
        h.send(ClientMsg::Open { parts: Vec::new() });
        h.read_as_v1()
    });
    let e = refused.unwrap_err();
    assert!(!e.is::<HungUpBeforeHello>(), "{e:#}");
    assert_told_to_update(&msgs);
    assert!(pc.paired().is_empty());
}

#[test]
fn a_peer_version_is_short_and_plain() {
    assert_eq!(peer_version("0.2.0-beta+1"), "0.2.0-beta+1");
    assert_eq!(
        peer_version("1.0\n\u{1b}[31mfake log line"),
        "1.031mfakelogline"
    );
    assert_eq!(peer_version(&"9".repeat(60_000)).len(), 24);
}

/// A peer that trickles its Noise handshake (a long length, then a byte now and
/// then, each within the read timeout) is cut off at the setup deadline: it cannot
/// hold the PC, which accepts one connection at a time.
#[test]
fn a_trickling_peer_is_cut_off_in_time() {
    use std::io::Write;
    let pc = TestPc::new("trickle");
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    let peer = std::thread::spawn(move || {
        let mut s = TcpStream::connect(addr).unwrap();
        s.write_all(&[0xff, 0xff]).unwrap();
        while s.write_all(&[0]).is_ok() {
            std::thread::sleep(Duration::from_millis(100));
        }
    });
    let (s, _) = l.accept().unwrap();
    let start = Instant::now();
    let refused = accept_within(
        s,
        &pc.security,
        &pc.deadlines,
        &pc.events,
        Duration::from_millis(500),
    );
    assert!(refused.is_err(), "no session");
    assert!(
        start.elapsed() < Duration::from_secs(3),
        "{:?}",
        start.elapsed()
    );
    peer.join().unwrap();
}

/// A headset the PC trusts still opens the session first: a session message before
/// `Open` ends the connection, and nothing starts.
#[test]
fn nothing_before_open() {
    let pc = TestPc::new("early");
    // The headset's key, made before it connects, so the PC can trust it.
    let name = pc
        .dir
        .file_name()
        .unwrap()
        .to_string_lossy()
        .replace("-p-", "-h-");
    let key = prostir_files::identity(&std::env::temp_dir().join(name).join("key"))
        .unwrap()
        .public;
    pc.trust(key);
    let (refused, after) = connect(&pc, |h| {
        assert!(matches!(h.hello(PROTOCOL_VERSION), Answer::Welcome { .. }));
        h.send(ClientMsg::request(
            prostir_proto::state::ReqId(1),
            prostir_proto::request::Request::FindMouse,
        ));
        h.recv().map_err(|e| e.kind())
    });
    let err = refused.unwrap_err().to_string();
    assert!(err.contains("before the session"), "{err}");
    assert_eq!(
        after,
        Err(io::ErrorKind::UnexpectedEof),
        "closed, no snapshot"
    );
}

/// The settings window waits for the code a headset shows, and the headset hangs up
/// meanwhile: the attempt ends at once, the window waits no more, and the pairing is
/// free for the next headset.
#[test]
fn a_headset_that_hangs_up_ends_the_wait_for_its_code() {
    let pc = TestPc::new("hangup");
    assert!(!pc.desk.lock().unwrap().window(true));
    let started = Instant::now();
    let desk = Arc::clone(&pc.desk);
    let (accepted, ()) = connect(&pc, move |h| {
        assert!(matches!(h.hello(PROTOCOL_VERSION), Answer::Welcome { .. }));
        h.send(ClientMsg::Open { parts: Vec::new() });
        assert_eq!(h.recv().unwrap(), HostMsg::PairingRequired);
        h.send(ClientMsg::PairBegin {
            headset_shows: true,
            name: "test headset".into(),
        });
        let (_, msg) = Pairing::start("123456");
        h.send(ClientMsg::PairMsg { msg });
        let until = Instant::now() + Duration::from_secs(5);
        while desk.lock().unwrap().code_for().is_none() {
            assert!(
                Instant::now() < until,
                "the window shows no headset waiting"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        h.link.closer.close();
    });
    let err = format!("{:#}", accepted.unwrap_err());
    assert!(err.contains("hung up"), "{err}");
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );
    pc.settle("the attempt ended", |d| !d.busy());
    assert_eq!(pc.desk.lock().unwrap().code_for(), None);
}

/// "Code on the PC": the headset asks first, the PC makes and shows its code, the
/// user types it in the headset, and the headset is trusted afterwards.
#[test]
fn code_shown_on_the_pc_pairs() {
    let pc = TestPc::new("pcc");
    let desk = Arc::clone(&pc.desk);
    let (accepted, (ok, opened, key)) = connect(&pc, move |h| {
        assert!(matches!(h.hello(PROTOCOL_VERSION), Answer::Welcome { .. }));
        h.send(ClientMsg::Open { parts: Vec::new() });
        assert_eq!(h.recv().unwrap(), HostMsg::PairingRequired);
        h.send(ClientMsg::PairBegin {
            headset_shows: false,
            name: "test headset".into(),
        });
        let HostMsg::PairMsg { msg: theirs } = h.recv().unwrap() else {
            panic!("expected PairMsg")
        };
        // What the user reads in the tray and types in the headset.
        let code = desk.lock().unwrap().code_shown().unwrap().replace(' ', "");
        let (p, msg) = Pairing::start(&code);
        h.send(ClientMsg::PairMsg { msg });
        let key = p.finish(&theirs).unwrap();
        let peer = h.link.peer.clone();
        h.send(ClientMsg::PairConfirm {
            tag: confirmation(&key, "headset", &peer, &h.id.public),
        });
        let HostMsg::PairResult { tag, .. } = h.recv().unwrap() else {
            panic!("expected PairResult")
        };
        h.send(ClientMsg::Open { parts: Vec::new() });
        (tag.is_some(), h.recv().unwrap(), h.id.to_text())
    });
    assert!(ok, "the codes must match");
    assert_eq!(opened, HostMsg::Snapshot { parts: Vec::new() });
    assert!(accepted.is_ok());
    // The same headset connects again before the control loop took the pairing in
    // (here it never does): trusted all the same, no pairing asked for.
    let file = pc.headset_key();
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, key).unwrap();
    let (again, opened) = connect(&pc, |h| {
        assert!(matches!(h.hello(PROTOCOL_VERSION), Answer::Welcome { .. }));
        h.send(ClientMsg::Open { parts: Vec::new() });
        h.recv().unwrap()
    });
    assert_eq!(opened, HostMsg::Snapshot { parts: Vec::new() });
    assert!(again.is_ok());
    pc.wait_paired(1);
    assert_eq!(pc.paired().len(), 1, "the control loop is told");
    assert_eq!(pc.desk.lock().unwrap().code_shown(), None, "used");
}

/// A headset forgotten while its connection is being set up is not trusted by it any
/// more: its `Open` gets `PairingRequired`, the view being the store's latest.
#[test]
fn a_forget_reaches_a_connection_being_set_up() {
    let pc = TestPc::new("forgot-meanwhile");
    let file = pc.headset_key();
    let key = prostir_files::identity(&file).unwrap().public;
    pc.trust(key);
    let trust = Arc::clone(&pc.security.trust);
    let (refused, answer) = connect(&pc, move |h| {
        assert!(matches!(h.hello(PROTOCOL_VERSION), Answer::Welcome { .. }));
        trust.replace(crate::store::TrustView::of(
            &crate::store::Peers::default(),
            [5; 32],
        ));
        h.send(ClientMsg::Open { parts: Vec::new() });
        h.recv()
    });
    assert_eq!(answer.unwrap(), HostMsg::PairingRequired);
    assert!(refused.is_err(), "no session");
}

/// Says hello, opens the session and hears that pairing is needed, as a headset that
/// does not know the PC does.
fn hello_unknown(h: &mut Headset) {
    assert!(matches!(h.hello(PROTOCOL_VERSION), Answer::Welcome { .. }));
    h.send(ClientMsg::Open { parts: Vec::new() });
    assert_eq!(h.recv().unwrap(), HostMsg::PairingRequired);
}

/// The headset asks for the code the PC shows and types the one `typed` gives: whether
/// the codes matched, or the PC's words when it refused to pair.
fn try_code(h: &mut Headset, typed: impl FnOnce() -> String) -> Result<bool, String> {
    h.send(ClientMsg::PairBegin {
        headset_shows: false,
        name: "test headset".into(),
    });
    let theirs = match h.recv().unwrap() {
        HostMsg::PairMsg { msg } => msg,
        HostMsg::Error { text } => {
            assert!(matches!(
                h.recv().unwrap(),
                HostMsg::PairResult { tag: None, .. }
            ));
            return Err(text);
        }
        other => panic!("unexpected {other:?}"),
    };
    let (p, msg) = Pairing::start(&typed());
    h.send(ClientMsg::PairMsg { msg });
    let key = p.finish(&theirs).unwrap();
    let peer = h.link.peer.clone();
    h.send(ClientMsg::PairConfirm {
        tag: confirmation(&key, "headset", &peer, &h.id.public),
    });
    let HostMsg::PairResult { tag, .. } = h.recv().unwrap() else {
        panic!("expected PairResult")
    };
    Ok(tag.is_some())
}

/// A code that is not the PC's (one in a million is).
fn wrong() -> String {
    "000000".into()
}

/// Two PCs in one process, each with its own pairing: while another headset pairs with
/// the first, a headset is told so there, and one pairs with the second meanwhile,
/// with the code the second shows.
#[test]
fn two_pcs_pair_apart() {
    let first = TestPc::new("two-first");
    let second = TestPc::new("two-second");
    let (reply, answer) = std::sync::mpsc::sync_channel(1);
    let other = Ask {
        headset_shows: true,
        name: "other headset".into(),
        typed_to: None,
        key: [0; 32],
        from: std::net::Ipv4Addr::LOCALHOST.into(),
        stop: Closer::new(|| {}),
    };
    first.desk.lock().unwrap().ask(other, reply, Instant::now());
    let Ok(Turn::Go(_other)) = answer.try_recv() else {
        panic!("the other headset's turn")
    };
    let (refused, said) = connect(&first, |h| {
        hello_unknown(h);
        try_code(h, wrong)
    });
    assert!(said.is_err(), "another headset pairs with the first PC");
    assert!(refused.is_err());

    let desk = Arc::clone(&second.desk);
    let (accepted, paired) = connect(&second, move |h| {
        hello_unknown(h);
        let paired = try_code(h, || {
            desk.lock().unwrap().code_shown().unwrap().replace(' ', "")
        });
        h.send(ClientMsg::Open { parts: Vec::new() });
        let _ = h.recv();
        paired
    });
    assert_eq!(paired, Ok(true));
    assert!(accepted.is_ok());
    second.wait_paired(1);
    assert_eq!(second.paired().len(), 1);
    assert!(first.paired().is_empty());
    assert!(
        first.desk.lock().unwrap().busy(),
        "the other headset pairs still"
    );
}

/// A headset that shows its code is told that another headset pairs: the PC skips
/// its half of the exchange, should it come right after its request, and only that.
/// A message the PC knows in its place is handled as ever: the headset that sends
/// `Open` there hears that it has to pair, and its half sent later is no stale one.
#[test]
fn after_a_refusal_only_a_stale_half_is_skipped() {
    let pc = TestPc::new("stale-half");
    let (reply, answer) = std::sync::mpsc::sync_channel(1);
    let other = Ask {
        headset_shows: true,
        name: "other headset".into(),
        typed_to: None,
        key: [0; 32],
        from: std::net::Ipv4Addr::LOCALHOST.into(),
        stop: Closer::new(|| {}),
    };
    pc.desk.lock().unwrap().ask(other, reply, Instant::now());
    let Ok(Turn::Go(_other)) = answer.try_recv() else {
        panic!("the other headset's turn")
    };
    let refused = |h: &mut Headset| {
        let HostMsg::Error { .. } = h.recv().unwrap() else {
            panic!("expected the PC's words")
        };
        assert!(matches!(
            h.recv().unwrap(),
            HostMsg::PairResult { tag: None, .. }
        ));
    };
    let begin = ClientMsg::PairBegin {
        headset_shows: true,
        name: "test headset".into(),
    };
    let (closed, said) = connect(&pc, move |h| {
        hello_unknown(h);
        // Its half right after the request: skipped.
        h.send(begin.clone());
        h.send(ClientMsg::PairMsg {
            msg: Pairing::start("123456").1,
        });
        refused(h);
        h.send(ClientMsg::Open { parts: Vec::new() });
        let first = h.recv().map_err(|e| e.kind());
        // No half after the request: the next message counts.
        h.send(begin);
        refused(h);
        h.send(ClientMsg::Open { parts: Vec::new() });
        let second = h.recv().map_err(|e| e.kind());
        // A half that is not the stale one ends the connection, as before.
        h.send(ClientMsg::PairMsg {
            msg: Pairing::start("123456").1,
        });
        (first, second, h.recv().map_err(|e| e.kind()))
    });
    assert_eq!(said.0, Ok(HostMsg::PairingRequired), "after a stale half");
    assert_eq!(said.1, Ok(HostMsg::PairingRequired), "without one");
    assert!(said.2.is_err(), "{:?}", said.2);
    let err = closed.unwrap_err().to_string();
    assert!(err.contains("unexpected message"), "{err}");
}

/// Outside the pairing window a headset that asks to pair is told at once that
/// pairing is closed, in words and as the reason, also while another headset pairs:
/// no dialog, no wait for the turn, no wrong code counted. Its connection stays for
/// what comes next (its half sent with the request skipped).
#[test]
fn outside_the_window_pairing_is_refused_at_once() {
    let pc = TestPc::new("closed");
    let (reply, answer) = std::sync::mpsc::sync_channel(1);
    let other = Ask {
        headset_shows: false,
        name: "other headset".into(),
        typed_to: None,
        key: [0; 32],
        from: std::net::Ipv4Addr::LOCALHOST.into(),
        stop: Closer::new(|| {}),
    };
    pc.desk.lock().unwrap().ask(other, reply, Instant::now());
    let Ok(Turn::Go(other)) = answer.try_recv() else {
        panic!("the other headset's turn")
    };
    pc.desk.lock().unwrap().pairing_closed();
    let (_, (said, took)) = connect(&pc, |h| {
        hello_unknown(h);
        let mut said = Vec::new();
        let asked = Instant::now();
        for shows in [true, false] {
            h.send(ClientMsg::PairBegin {
                headset_shows: shows,
                name: "test headset".into(),
            });
            if shows {
                h.send(ClientMsg::PairMsg {
                    msg: Pairing::start("123456").1,
                });
            }
            let HostMsg::Error { text } = h.recv().unwrap() else {
                panic!("expected the PC's words")
            };
            let HostMsg::PairResult { tag: None, reason } = h.recv().unwrap() else {
                panic!("expected PairResult without a tag")
            };
            said.push((text, PairRefusal::from_code(reason)));
        }
        let took = asked.elapsed();
        h.send(ClientMsg::Open { parts: Vec::new() });
        assert_eq!(h.recv().unwrap(), HostMsg::PairingRequired);
        (said, took)
    });
    for (text, reason) in &said {
        assert_eq!(text, t("pc-pairing-pairing-is-not-open-on"));
        assert_eq!(*reason, PairRefusal::Closed);
    }
    assert!(took < desk::PAIRING_HANDOVER, "{took:?}");
    // The other attempt never reached its connection: with it gone, nothing is
    // counted, the refusals neither.
    drop(other);
    pc.settle("no wrong code counted", |d| {
        !d.busy() && d.remember_until().is_none()
    });
}

/// The person at the PC stops the attempt of the headset that pairs: its connection
/// ends, and the pairing window, still open, takes the next headset.
#[test]
fn a_stopped_attempt_leaves_the_window_to_the_next_headset() {
    let pc = TestPc::new("stopped");
    let desk = Arc::clone(&pc.desk);
    let (stopped, after) = connect(&pc, move |h| {
        hello_unknown(h);
        h.send(ClientMsg::PairBegin {
            headset_shows: false,
            name: "Stranger".into(),
        });
        assert!(matches!(h.recv().unwrap(), HostMsg::PairMsg { .. }));
        assert_eq!(
            desk.lock().unwrap().pairing_now().as_deref(),
            Some("Stranger")
        );
        assert!(desk.lock().unwrap().stop_attempt());
        h.recv().map_err(|e| e.kind())
    });
    assert!(after.is_err(), "the connection ends: {after:?}");
    assert!(stopped.is_err());
    pc.settle("the attempt ended", |d| d.pairing_now().is_none());
    let desk = Arc::clone(&pc.desk);
    let (accepted, paired) = connect(&pc, move |h| {
        hello_unknown(h);
        let paired = try_code(h, || {
            desk.lock().unwrap().code_shown().unwrap().replace(' ', "")
        });
        h.send(ClientMsg::Open { parts: Vec::new() });
        let _ = h.recv();
        paired
    });
    assert_eq!(paired, Ok(true));
    assert!(accepted.is_ok());
}

/// Wrong codes slow pairing down for the PC, not for a connection: the headset that
/// dials again after them, and its next attempts, wait out the pause.
#[test]
fn a_pause_holds_for_a_headset_dialling_again() {
    let pc = TestPc::new("pause");
    let (_, free) = connect(&pc, |h| {
        hello_unknown(h);
        (0..MAX_ATTEMPTS)
            .map(|_| try_code(h, wrong))
            .collect::<Vec<_>>()
    });
    assert_eq!(free, [Ok(false), Ok(false), Ok(false)], "the free ones");
    let (refused, (paused_after, again)) = connect(&pc, |h| {
        hello_unknown(h);
        (try_code(h, wrong), try_code(h, wrong))
    });
    assert_eq!(paused_after, Ok(false), "its turn, and a pause from then");
    assert!(again.is_err(), "paused: {again:?}");
    assert!(refused.is_err());
    for _ in 0..2 {
        let (refused, paused) = connect(&pc, |h| {
            hello_unknown(h);
            try_code(h, wrong)
        });
        assert!(paused.is_err(), "dialling again: {paused:?}");
        assert!(refused.is_err());
    }
    assert!(pc.paired().is_empty());
}

/// A connection that ends while it pairs takes its turn with it: the code is not shown
/// any more, and the next headset may pair.
#[test]
fn a_turn_goes_with_its_connection() {
    let pc = TestPc::new("turn-gone");
    let desk = Arc::clone(&pc.desk);
    let (refused, shown) = connect(&pc, move |h| {
        hello_unknown(h);
        h.send(ClientMsg::PairBegin {
            headset_shows: false,
            name: "test headset".into(),
        });
        assert!(matches!(h.recv().unwrap(), HostMsg::PairMsg { .. }));
        let shown = desk.lock().unwrap().code_shown();
        h.link.closer.close();
        shown
    });
    assert!(shown.is_some(), "shown while it pairs");
    assert!(refused.is_err());
    pc.settle("the turn is free", |d| !d.busy());
    assert_eq!(pc.desk.lock().unwrap().code_shown(), None);
}

/// The settings window on the bus: the code a headset shows is typed there, reaches
/// the connection waiting for it, and pairs.
#[test]
fn a_code_typed_in_the_window_pairs() {
    let pc = TestPc::new("window-code");
    assert!(!pc.desk.lock().unwrap().window(true));
    let desk = Arc::clone(&pc.desk);
    let (accepted, (paired, opened)) = connect(&pc, move |h| {
        hello_unknown(h);
        h.send(ClientMsg::PairBegin {
            headset_shows: true,
            name: "test headset".into(),
        });
        let (p, msg) = Pairing::start("314159");
        h.send(ClientMsg::PairMsg { msg });
        let until = Instant::now() + Duration::from_secs(5);
        while desk.lock().unwrap().code_for().is_none() {
            assert!(
                Instant::now() < until,
                "the window shows no headset waiting"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(desk.lock().unwrap().type_code("314159".into()));
        let HostMsg::PairMsg { msg: theirs } = h.recv().unwrap() else {
            panic!("expected PairMsg")
        };
        let key = p.finish(&theirs).unwrap();
        let peer = h.link.peer.clone();
        h.send(ClientMsg::PairConfirm {
            tag: confirmation(&key, "headset", &peer, &h.id.public),
        });
        let HostMsg::PairResult { tag, .. } = h.recv().unwrap() else {
            panic!("expected PairResult")
        };
        h.send(ClientMsg::Open { parts: Vec::new() });
        (tag.is_some(), h.recv().unwrap())
    });
    assert!(paired, "the codes must match");
    assert_eq!(opened, HostMsg::Snapshot { parts: Vec::new() });
    assert!(accepted.is_ok());
    pc.wait_paired(1);
    assert_eq!(pc.paired().len(), 1);
    pc.settle("the attempt ended", |d| d.code_for().is_none());
}
