#![expect(
    clippy::disallowed_methods,
    reason = "a test's own starting time; the code under test takes the time as a parameter"
)]

use std::net::{Ipv4Addr, SocketAddr};

use prostir_proto::request::Outcome;
use prostir_proto::state::ErrorCode;

use super::*;
use crate::connecting::{Ended, RETRY_PAUSE};
use crate::lang;

mod news;
mod search;

fn addr(last: u8) -> SocketAddr {
    SocketAddr::new(
        Ipv4Addr::new(192, 168, 1, last).into(),
        prostir_proto::TCP_PORT,
    )
}

fn usb() -> SocketAddr {
    SocketAddr::new(Ipv4Addr::LOCALHOST.into(), prostir_proto::TCP_PORT)
}

fn key(n: u8) -> [u8; 32] {
    [n; 32]
}

fn pc(n: u8) -> PcId {
    PcId::of(&key(n))
}

const MS: Duration = Duration::from_millis(1);

/// A session with the clock in its hands, and what it told the network thread.
struct Sim {
    s: Session,
    now: Instant,
    texts: Texts,
}

impl Sim {
    fn new(max_pcs: usize) -> Self {
        let now = Instant::now();
        Self {
            s: Session::new(max_pcs, None, now),
            now,
            texts: lang::builtin("en"),
        }
    }

    fn after(&mut self, d: Duration) {
        self.now += d;
        self.s.tick(self.now);
    }

    /// The commands since the last look.
    fn cmds(&mut self) -> Vec<NetCmd> {
        self.s.take_cmds().collect()
    }

    /// The one step the network thread was asked for, and its number.
    fn step(&mut self) -> (StepId, NetCmd) {
        let cmds: Vec<NetCmd> = self
            .cmds()
            .into_iter()
            .filter(|c| !matches!(c, NetCmd::MediaTo(_)))
            .collect();
        assert_eq!(cmds.len(), 1, "one step: {cmds:?}");
        let cmd = cmds.into_iter().next().unwrap();
        let step = match &cmd {
            NetCmd::Dial { step, .. } | NetCmd::Ask { step, .. } => *step,
            other => panic!("not a step: {other:?}"),
        };
        (step, cmd)
    }

    /// The headset trusts the PCs `ns`, as the network thread says.
    fn paired(&mut self, ns: &[u8]) {
        let list = ns
            .iter()
            .map(|n| PairedPc {
                pc: pc(*n),
                name: format!("PC {n}"),
            })
            .collect();
        self.s.paired_list(list);
    }

    /// An answer to the query under way: of trusted PC `n`, or (`None`) of one that
    /// answers everyone.
    fn answer(&mut self, n: Option<u8>, at: SocketAddr) {
        let host = found(
            n.map_or_else(|| "Desk".into(), |n| format!("PC {n}")),
            at,
            n.map(pc),
            self.now,
        );
        self.s.heard(host, self.now, &self.texts);
    }

    /// The step is a query, sent around (and to `also`); whether it carries the name.
    fn asked(&mut self, also: Option<SocketAddr>) -> (StepId, bool) {
        match self.step() {
            (s, NetCmd::Ask { to, pairing, .. }) => {
                assert_eq!(to, AskTo::Around { also });
                (s, pairing)
            }
            other => panic!("not a query: {other:?}"),
        }
    }

    fn missed(&mut self, step: StepId) {
        self.s.missed(step, self.now);
    }

    /// The PC `n` answers step `step` at `at` and its session opens.
    fn reach(&mut self, step: StepId, n: u8, at: SocketAddr) {
        self.s.dialed(step, at);
        self.s.reached(step, pc(n), at, self.now);
        self.s.connected_to(pc(n), at, &self.texts);
    }

    fn end(&mut self, step: StepId, n: Option<u8>, ended: &Ended, lasted: Duration) -> LinkEnded {
        self.s.ended(step, n.map(pc), ended, lasted, self.now)
    }
}

/// An answer as the network thread tells it.
fn found(name: String, addr: SocketAddr, pc: Option<PcId>, heard: Instant) -> FoundHost {
    FoundHost {
        name,
        addr,
        pc,
        pairing: false,
        heard,
        at_last: false,
        label: String::new(),
        ip: String::new(),
        usb: false,
    }
}

/// Every step asked for meanwhile is missed, and so is each that follows: what was
/// asked for, in order.
fn miss_all(sim: &mut Sim) -> Vec<NetCmd> {
    let mut all = Vec::new();
    loop {
        let cmds = sim.cmds();
        if cmds.is_empty() {
            return all;
        }
        for cmd in cmds {
            if let NetCmd::Ask { step, .. } | NetCmd::Dial { step, .. } = &cmd {
                sim.missed(*step);
            }
            all.push(cmd);
        }
    }
}

fn dest(cmd: &NetCmd) -> Dest {
    match cmd {
        NetCmd::Dial { to, .. } => *to,
        other => panic!("not a dial: {other:?}"),
    }
}

/// Taken off, the search does not connect (the PC can give its desktop back to the
/// laptop); a session in progress goes on.
#[test]
fn off_the_head_nothing_connects() {
    let mut sim = Sim::new(MAX_PCS);
    sim.s.set_worn(false);
    sim.after(Duration::from_secs(5));
    assert!(sim.cmds().is_empty());
    sim.s.set_worn(true);
    sim.after(MS);
    let (s, _) = sim.step();
    sim.s.set_worn(false);
    // The step under way goes on; its end does not start another, and nothing is
    // asked.
    sim.missed(s);
    sim.after(Duration::from_secs(5));
    assert!(sim.cmds().is_empty());
    assert_eq!(sim.s.search().hint, None, "no hint off the head");
}

/// The menu's requests belong to the PC asked: without one nothing is sent; a
/// session that ends gives back what waited.
#[test]
fn requests_belong_to_their_pc() {
    let mut sim = Sim::new(MAX_PCS);
    let now = sim.now;
    assert_eq!(sim.s.ask(None, Asked::AddMonitor, now), None);
    assert_eq!(
        sim.s.ask(Some(pc(1)), Asked::AddMonitor, now),
        None,
        "not connected"
    );
    sim.after(MS);
    let (s, _) = sim.step();
    sim.reach(s, 1, usb());
    let req = sim.s.ask(Some(pc(1)), Asked::AddMonitor, sim.now).unwrap();
    assert_eq!(req, ReqId(1));
    assert!(sim.s.waits(Asked::AddMonitor));
    // Another PC's answer is not this one's.
    let answered = sim.s.answered(pc(2), req, &Outcome::Done, sim.now);
    assert_eq!(answered.what, None);
    let failed = Outcome::failed(ErrorCode::LIMIT, "");
    let answered = sim.s.answered(pc(1), req, &failed, sim.now);
    assert_eq!(answered.what, Some(Asked::AddMonitor));
    let req = sim.s.ask(Some(pc(1)), Asked::Screenshot, sim.now).unwrap();
    assert_eq!(req, ReqId(2));
    let ended = sim.end(s, Some(1), &Ended::default(), Duration::from_secs(9));
    assert_eq!(ended.waited, [(req, Asked::Screenshot)]);
    assert!(!sim.s.waits(Asked::Screenshot));
}

/// Scenario 16 (step 7 note, 10.1): a request waits while no frame is drawn (the
/// headset off the head): the passes of the main loop without frames time it out.
#[test]
fn requests_time_out_without_frames() {
    let mut sim = Sim::new(MAX_PCS);
    sim.after(MS);
    let (s, _) = sim.step();
    sim.reach(s, 1, usb());
    let req = sim.s.ask(Some(pc(1)), Asked::Encoding, sim.now).unwrap();
    sim.s.set_worn(false);
    let mut late = Vec::new();
    for _ in 0..300 {
        sim.after(Duration::from_millis(100));
        late.extend(sim.s.expire(sim.now));
    }
    assert_eq!(late, [(pc(1), req, Asked::Encoding)]);
}

/// Scenario 14 (step 7 note, 10.1), with two PCs allowed: each link has its own state
/// and requests; one ending leaves the other as it is; the sound and the microphone go
/// with one of them. With one allowed, a second PC is not reached while the first is
/// connected.
#[test]
fn two_links_keep_apart() {
    let mut sim = Sim::new(2);
    sim.paired(&[1, 2]);
    sim.after(MS);
    let (s1, _) = sim.step();
    sim.reach(s1, 1, usb());
    assert_eq!(sim.cmds(), [NetCmd::MediaTo(Some(pc(1)))]);
    // The search goes on for a second PC: it answers.
    sim.after(RETRY_PAUSE);
    let (s, _) = sim.step();
    sim.missed(s);
    let (_, _) = sim.asked(None);
    sim.answer(Some(2), addr(7));
    let (s2, cmd) = sim.step();
    assert_eq!(dest(&cmd), Dest::Addr(addr(7)));
    assert_ne!(s1, s2);
    sim.reach(s2, 2, addr(7));
    assert!(sim.cmds().is_empty(), "the media stay with the first");
    assert_eq!(sim.s.media_to(), Some(pc(1)));
    sim.after(Duration::from_secs(10));
    assert!(sim.cmds().is_empty(), "two links: no more search");
    let displays = prostir_proto::state::Displays {
        primary: Some(prostir_proto::state::DisplayId(3)),
        ..Default::default()
    };
    sim.s
        .part(pc(2), prostir_proto::HostMsg::Displays { part: displays })
        .unwrap();
    assert!(sim.s.pc(pc(1)).unwrap().state.displays.is_none());
    assert!(sim.s.pc(pc(2)).unwrap().state.displays.is_some());
    // Numbers are each PC's own.
    let a = sim.s.ask(Some(pc(1)), Asked::Sound, sim.now).unwrap();
    let b = sim.s.ask(Some(pc(2)), Asked::Sound, sim.now).unwrap();
    assert_eq!((a, b), (ReqId(1), ReqId(1)));
    // The first one ends: the second goes on, and gets the media.
    let ended = sim.end(s1, Some(1), &Ended::default(), Duration::from_secs(20));
    assert!(!ended.offline);
    assert_eq!(ended.waited, [(a, Asked::Sound)]);
    assert!(sim.s.waits(Asked::Sound), "the second still waits");
    assert_eq!(sim.s.main(), Some(pc(2)));
    assert_eq!(sim.cmds(), [NetCmd::MediaTo(Some(pc(2)))]);
    // One allowed: the second PC is never dialed while the first is connected.
    let mut sim = Sim::new(1);
    sim.after(MS);
    let (s, _) = sim.step();
    sim.reach(s, 1, usb());
    sim.answer(Some(2), addr(8));
    let _ = sim.cmds();
    sim.after(Duration::from_secs(1));
    assert!(sim.cmds().is_empty(), "the other PC only listed");
    assert_eq!(sim.s.search().found.len(), 1);
    sim.after(Duration::from_secs(30));
    assert!(sim.cmds().is_empty(), "and nothing asked");
}

/// Forgetting the PC in use fails (its file cannot be written): the search goes on as
/// before, and once the session ends the PC is connected to again on its own.
#[test]
fn a_failed_forget_changes_nothing() {
    let mut sim = Sim::new(MAX_PCS);
    sim.paired(&[1]);
    sim.after(MS);
    let (s, _) = sim.step();
    sim.reach(s, 1, usb());
    let _ = sim.cmds();
    sim.s.forget(pc(1));
    assert_eq!(sim.cmds(), [NetCmd::Forget(pc(1))]);
    sim.s.forget_failed(pc(1));
    let broke = Ended {
        opened: true,
        ..Ended::default()
    };
    sim.end(s, Some(1), &broke, Duration::from_secs(60));
    sim.after(Duration::ZERO);
    let (_, cmd) = sim.step();
    assert_eq!(dest(&cmd), Dest::Usb, "not picking: it goes its own way");
}
