//! One connection to a PC: the encrypted link, the versions and, before trust,
//! pairing as the user agreed (in the `net-dial` thread that made it); then a trusted
//! PC's session in a thread of its own, `link-<pc>`: its state checked part by part,
//! its streams handed to the decoders, its sound and the microphone through
//! [`super::Media`]. Plain `std` and the protocol: it builds and is tested on any
//! system.

#![expect(
    clippy::disallowed_methods,
    reason = "the network thread is part of the shell: its sockets, files and clock are its own"
)]

use std::collections::{BTreeMap, VecDeque};
use std::io;
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpStream};
use std::ops::ControlFlow;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use log::{info, warn};
use prostir_proto::handshake::{self, Answer};
use prostir_proto::link::tcp::{KeyWithheld, NoiseTcp, OlderPc, Plain};
use prostir_proto::link::{Closer, Link, PeerInfo, RecordReceiver};
use prostir_proto::packet::Assembler;
use prostir_proto::secure::{self, Pairing, confirmation, tags_match};
use prostir_proto::state::{self, DisplayId, Gen, HeadsetCaps, PcState};
use prostir_proto::stats::{Gaps, Period, SoundGaps};
use prostir_proto::{ClientMsg, HostMsg, PairRefusal, PcGoodbye};

use super::discovery::{self, read_addr, try_connect};
use super::{Current, Disconnect, Feedback, Inbox, Media, NetEvent, Shared};
use crate::connecting::Ended;
use crate::frames::{Frame, FrameQueue, KeyframeWait, Pushed};
use crate::ids::PcId;
use crate::lang::Lang;
use crate::session::{Dest, StepId, Takes};
use crate::ui::OfferWhy;

/// While the user types a code, the connection is looked at this often.
const LOOK_EVERY: Duration = Duration::from_millis(500);
/// How long the user has to read and type a pairing code.
const CODE_WITHIN: Duration = Duration::from_secs(300);
/// One pairing in all, from the headset's first `PairBegin` to the PC's `PairResult`,
/// whatever the PC sends meanwhile: then the connection is closed. Each read alone
/// waits up to [`CODE_WITHIN`] and starts again with every byte, so without it a PC
/// that sends something now and then could hold the headset in pairing for ever. As
/// long as the user's "Pair" holds for dialing and typing the code
/// ([`crate::session::APPROVAL`]): twice the time the PC gives a person to read and
/// type one code (its `PAIRING_TIME`, 300 s), so a code typed late, or a wrong code
/// and a second try, still fit.
const PAIR_WITHIN: Duration = Duration::from_secs(600);
/// How often the session logs what it received.
const REPORT_EVERY: Duration = Duration::from_secs(10);
/// Nothing at all from the PC for this long (it pings every second): the session is
/// over, and the search starts at once. Not shorter: after a radio stall of a second or
/// two, TCP's resends back off, and what was held up can take a few seconds more to
/// arrive on a link that is fine. A dead Wi-Fi could be found sooner by dialing the PC
/// anew alongside the silent session after a shorter quiet, keeping whichever answers
/// (later, measured with `silence_detect_ms`).
pub const SILENCE: Duration = Duration::from_secs(5);
/// Wrong codes in a row before the headset stops and asks again.
const PAIR_ATTEMPTS: u32 = 3;
/// After the PC's words of refusal, how long its answer that ends the attempt is
/// waited for.
const REFUSAL_ENDS_WITHIN: Duration = Duration::from_secs(2);
/// The most texts (and messages of a newer PC) a refusal to pair takes before its
/// `PairResult`: the PC sends one.
const REFUSAL_MESSAGES: usize = 4;
/// The most messages of a newer PC (of a tag this build does not know, skipped) that
/// one pairing takes, as many for each code as a refusal does: past it the connection
/// ends, so a PC cannot keep the headset reading them.
const PAIR_SKIPS: usize = REFUSAL_MESSAGES * PAIR_ATTEMPTS as usize;
/// The most starts and ends of streams kept from before the PC's snapshot (see
/// [`Early`]): two for each lane a stream can have.
const EARLY_STARTS: usize = 64;
/// The most bytes of frames kept from before the PC's snapshot, each frame counted
/// with [`EARLY_FRAME_COST`] more; a frame beyond is dropped, and its stream waits for
/// a keyframe.
const EARLY_FRAME_BYTES: usize = 16 << 20;
/// What a frame kept costs besides its data (the message around it), so that many
/// tiny frames cannot hold more memory than a few large ones.
const EARLY_FRAME_COST: usize = 256;
/// The most frames kept from before the PC's snapshot, however small.
const EARLY_FRAMES: usize = 1024;
/// The version said of a PC that answered with an older handshake, which says none.
const OLDER_PC: &str = "0.1.x";
/// From the connection to the PC's welcome, whatever the PC sends meanwhile (a byte
/// of the handshake now and then, records with nothing in them): as long as the PC
/// gives a headset (its `SETUP_TIME`). Each read alone waits at most 10 s, so without
/// it a PC could hold the dial for ever.
pub const SETUP_WITHIN: Duration = Duration::from_secs(10);

/// A dial the core asked for, with what the network thread knew then.
pub(super) struct Dial {
    pub step: StepId,
    pub to: Dest,
    /// For [`Dest::LastOf`]: the PC's last address, as the network thread keeps it.
    pub last: Option<SocketAddr>,
    /// The key of the PC the user agreed to pair with. Besides the PCs it trusts, the
    /// only one that gets this headset's key in the handshake.
    pub pair: Option<[u8; 32]>,
    /// Which PCs it takes once the handshake shows whose it is.
    pub takes: Takes,
    pub pc_shows_code: bool,
    pub host_file: Option<PathBuf>,
    /// The addresses of the connections already open: never dialed twice (a second
    /// connection from this headset would replace the first on the PC).
    pub busy: Vec<SocketAddr>,
    /// From the connection to the PC's welcome (see [`SETUP_WITHIN`]), and from a message
    /// of its streams that came before its snapshot to the snapshot (see `Early`).
    pub setup_within: Duration,
    pub shared: Arc<Shared>,
}

/// Reaches the PC at the dial's destination: a session for a trusted one, pairing for
/// the one the user agreed to, an offer to the user otherwise.
pub(super) fn dial(d: Dial) {
    let addr = match &d.to {
        Dest::Usb => Some(SocketAddr::new(
            Ipv4Addr::LOCALHOST.into(),
            prostir_proto::TCP_PORT,
        )),
        Dest::Addr(a) => Some(*a),
        Dest::HostFile => d.host_file.as_deref().and_then(read_addr),
        Dest::LastOf(_) => d.last,
    };
    match addr.filter(|a| !d.busy.contains(a)).and_then(try_connect) {
        Some(stream) => connection(d, stream),
        None => d.shared.tell(NetEvent::Missed { step: d.step }),
    }
}

/// A connection as it goes: what the core hears when it ends.
struct Conn {
    d: Dial,
    addr: SocketAddr,
    current: Arc<Current>,
    began: Instant,
    ended: Ended,
    pc: Option<PcId>,
    /// The PC this connection took (see `Shared::claim`), let go when it ends.
    claimed: Option<PcId>,
    /// Its end was told.
    told: bool,
}

impl Drop for Conn {
    /// However its thread ends (a panic too), the core hears the connection ended, so
    /// the search never waits for it.
    fn drop(&mut self) {
        if !self.told {
            self.finish(&Err(io::Error::other("the connection's thread ended")));
        }
    }
}

impl Conn {
    /// The connection is over: the core and the network thread hear how.
    fn finish(&mut self, outcome: &io::Result<()>) {
        self.told = true;
        if let Some(pc) = self.claimed.take() {
            self.d.shared.release(pc);
        }
        let addr = self.addr;
        let why = match (outcome, self.ended.goodbye) {
            (_, Some(reason)) => Disconnect::Goodbye(reason),
            (Err(e), None) if self.ended.opened && e.kind() == io::ErrorKind::TimedOut => {
                Disconnect::Silence
            }
            _ => Disconnect::Closed,
        };
        match outcome {
            Ok(()) if self.ended.goodbye.is_some() => {
                info!("host {addr} ended the session: {why:?}");
            }
            Ok(()) => info!("host {addr} closed the connection"),
            Err(e) => warn!("connection to {addr} lost: {e}"),
        }
        let shared = &self.d.shared;
        shared.note(Inbox::Gone { step: self.d.step });
        shared.tell(NetEvent::Ended {
            step: self.d.step,
            pc: self.pc,
            why,
            ended: std::mem::take(&mut self.ended),
            lasted: self.began.elapsed(),
        });
    }
}

/// The pieces of the encrypted link past the versions.
struct Wire {
    receiver: Box<dyn RecordReceiver>,
    packets: Assembler,
    /// Messages read while waiting for the user, not handled yet.
    pending: VecDeque<HostMsg>,
    /// Messages of a newer PC skipped while pairing (see [`PAIR_SKIPS`]).
    skipped: usize,
    feedback: Feedback,
    peer: PeerInfo,
}

impl Drop for Wire {
    /// However the connection ends, its writer ends too.
    fn drop(&mut self) {
        self.feedback.close();
    }
}

/// The connection's first part, in the dialing thread: up to a trusted PC, whose
/// session then goes on in a thread of its own.
fn connection(d: Dial, stream: TcpStream) {
    let Ok(addr) = stream.peer_addr() else {
        return d.shared.tell(NetEvent::Missed { step: d.step });
    };
    let closer = match stream.try_clone() {
        Ok(socket) => Closer::new(move || {
            let _ = socket.shutdown(Shutdown::Both);
        }),
        Err(_) => return d.shared.tell(NetEvent::Missed { step: d.step }),
    };
    let deadline = Deadline::start(
        closer.clone(),
        d.setup_within,
        "net-setup",
        "the PC did not welcome this headset in time: closing the connection",
    );
    let current = Arc::new(Current::new(closer));
    d.shared.note(Inbox::Opened {
        step: d.step,
        addr,
        current: Arc::clone(&current),
    });
    d.shared.tell(NetEvent::Dialed { step: d.step, addr });
    let mut conn = Conn {
        d,
        addr,
        current,
        began: Instant::now(),
        ended: Ended::default(),
        pc: None,
        claimed: None,
        told: false,
    };
    match before_trust(&mut conn, stream, deadline) {
        Ok(Some((wire, language))) => {
            let pc = PcId::of(&wire.peer.key);
            conn.pc = Some(pc);
            let shared = Arc::clone(&conn.d.shared);
            shared.tell(NetEvent::Reached {
                step: conn.d.step,
                pc,
                addr,
            });
            // The rest in a thread of the PC's own (its name: the first bytes of its
            // number, as long as the system shows).
            let id = pc.to_string();
            let name = format!("link-{}", id.get(..10).unwrap_or(&id));
            let started = std::thread::Builder::new().name(name).spawn(move || {
                let mut wire = wire;
                let outcome = session(&mut conn, &mut wire, language);
                drop(wire);
                conn.finish(&outcome);
            });
            // Not started: the connection was moved into the closure and dropped
            // with it, which told its end.
            match started {
                Ok(t) => shared.note(Inbox::Thread(t)),
                Err(e) => warn!("cannot start the session's thread: {e}"),
            }
        }
        Ok(None) => conn.finish(&Ok(())),
        Err(e) => conn.finish(&Err(e)),
    }
}

/// The encrypted link and the versions, then pairing if the PC is not trusted and the
/// user agreed: the link, once the PC is trusted (`None`: it is not, or the versions
/// differ).
fn before_trust(
    conn: &mut Conn,
    stream: TcpStream,
    deadline: Deadline,
) -> io::Result<Option<(Wire, Option<Lang>)>> {
    let welcomed = until_welcome(conn, stream);
    match welcomed {
        // The welcome came: pairing has times of its own.
        Ok(Some(_)) => drop(deadline),
        Err(_) if deadline.passed() => {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                format!(
                    "the PC did not welcome this headset within {} s",
                    conn.d.setup_within.as_secs()
                ),
            ));
        }
        _ => {}
    }
    let Some((mut wire, language, trusted)) = welcomed? else {
        return Ok(None);
    };
    // A PC we have never paired with: pair only once the user said so in the menu,
    // and never on our own (a hostile PC on the network could keep guessing codes).
    if !trusted && !pair_if_approved(conn, &mut wire, OfferWhy::New)? {
        return Ok(None);
    }
    Ok(Some((wire, language)))
}

/// Closes the connection unless dropped or stopped within `within` of its start (see
/// [`SETUP_WITHIN`] and [`PAIR_WITHIN`]).
struct Deadline {
    /// Dropped: the deadline is off.
    _off: mpsc::Sender<()>,
    /// [`Deadline::RUNNING`], then [`Deadline::OFF`] or [`Deadline::PASSED`], whichever
    /// comes first: stopping it and its passing cannot both win.
    state: Arc<AtomicU8>,
}

impl Deadline {
    const RUNNING: u8 = 0;
    const OFF: u8 = 1;
    const PASSED: u8 = 2;

    /// The deadline from now, watched by a thread named `thread`, `late` logged should
    /// it pass.
    fn start(closer: Closer, within: Duration, thread: &str, late: &'static str) -> Self {
        let (off, wait) = mpsc::channel::<()>();
        let state = Arc::new(AtomicU8::new(Self::RUNNING));
        let mark = Arc::clone(&state);
        let watch = move || {
            let passed = wait.recv_timeout(within) == Err(mpsc::RecvTimeoutError::Timeout)
                && mark
                    .compare_exchange(
                        Self::RUNNING,
                        Self::PASSED,
                        Ordering::SeqCst,
                        Ordering::SeqCst,
                    )
                    .is_ok();
            if passed {
                warn!("{late}");
                closer.close();
            }
        };
        // Without a thread of its own, each read's timeout is all there is.
        if let Err(e) = std::thread::Builder::new().name(thread.into()).spawn(watch) {
            warn!("no deadline for {thread}: {e}");
        }
        Self { _off: off, state }
    }

    /// Whether it passed and closed the connection.
    fn passed(&self) -> bool {
        self.state.load(Ordering::SeqCst) == Self::PASSED
    }

    /// Turns it off: `false` when it passed first (the connection is closed, or being
    /// closed).
    fn stop(self) -> bool {
        self.state
            .compare_exchange(Self::RUNNING, Self::OFF, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
    }
}

/// The encrypted link and the versions: the link, the PC's language and whether the
/// PC is trusted, once it welcomed this headset (`None`: the versions differ, or it
/// is not a PC to talk to).
fn until_welcome(
    conn: &mut Conn,
    stream: TcpStream,
) -> io::Result<Option<(Wire, Option<Lang>, bool)>> {
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    let shared = Arc::clone(&conn.d.shared);
    // This headset's key goes only to a PC it trusts or the one the user agreed to pair
    // with: the key would tell this headset apart on any network.
    let pair = conn.d.pair;
    let go_on = |pc: &[u8; 32]| shared.trusts(pc) || pair == Some(*pc);
    let Link {
        mut sender,
        mut receiver,
        closer: noise_closer,
        peer,
    } = match NoiseTcp::connect(stream, &shared.identity, Arc::new(Plain), go_on) {
        Ok(link) => link,
        // The PC answered with an older handshake (0.1, or a development build from
        // before ML-KEM): only an update of the PC helps, and nothing older is tried.
        // Which PC it is stays unknown: its key did not come.
        Err(e) if OlderPc::is(&e) => {
            info!("the PC at {} answered with an older handshake", conn.addr);
            shared.tell(NetEvent::Incompatible {
                pc_newer: false,
                pc_app: OLDER_PC.into(),
            });
            conn.ended.incompatible = true;
            return Ok(None);
        }
        Err(e) => match KeyWithheld::pc_of(&e) {
            Some(key) => {
                stranger(conn, key);
                return Ok(None);
            }
            None => return Err(e),
        },
    };
    // One connection to a PC at a time, and none once the app closes: closed now,
    // before anything is asked of the PC.
    let pc = PcId::of(&peer.key);
    if shared.quitting() {
        noise_closer.close();
        return Ok(None);
    }
    // Not a PC this dial is for (the cable leads to another one than the one wanted):
    // let go before a word, so the PC sets nothing up for it.
    if !conn.d.takes.takes(pc) {
        info!("PC {pc} at {}: not the one this dial is for", conn.addr);
        conn.ended.let_go = Some(pc);
        noise_closer.close();
        return Ok(None);
    }
    let Some(trusted) = shared.claim(&peer.key, &conn.current) else {
        info!(
            "PC {pc} at {} has a connection already: this one closes",
            conn.addr
        );
        noise_closer.close();
        return Ok(None);
    };
    conn.claimed = Some(pc);
    // Whether the PC is trusted is known as of the claim, not as it was when the dial
    // began: a PC forgotten meanwhile is a stranger, and a Forget that comes after the
    // claim finds this connection and leaves it, even before the network thread has
    // heard of it.
    // Versions first, before pairing: this exchange is the same in every version, so
    // a PC of any version says which side to update.
    let app = prostir_proto::app_version(env!("CARGO_PKG_VERSION"));
    handshake::send_hello(&mut *sender, &app)?;
    let language = match handshake::read_answer(&mut *receiver)? {
        Answer::Welcome { language, .. } => Lang::from_tag(&language),
        Answer::Incompatible { protocol, app } => {
            shared.tell(NetEvent::Incompatible {
                pc_newer: prostir_proto::peer_is_newer(protocol, &app),
                pc_app: peer_version(&app),
            });
            conn.ended.incompatible = true;
            noise_closer.close();
            return Ok(None);
        }
    };
    // From here on, packets.
    let feedback = Feedback::start(sender, noise_closer, &shared)?;
    let wire = Wire {
        receiver,
        packets: HostMsg::assembler(),
        pending: VecDeque::new(),
        skipped: 0,
        feedback,
        peer,
    };
    Ok(Some((wire, language, trusted)))
}

/// A PC of `key` that this headset neither trusts nor was asked to pair with: the
/// handshake closed the connection before this headset's key went. Checked as a PC
/// that got the key is (the app closing, the dial's PCs, another connection that has
/// it), then offered to the user.
fn stranger(conn: &mut Conn, key: [u8; 32]) {
    let pc = PcId::of(&key);
    if conn.d.shared.quitting() {
        return;
    }
    if !conn.d.takes.takes(pc) {
        info!("PC {pc} at {}: not the one this dial is for", conn.addr);
        conn.ended.let_go = Some(pc);
        return;
    }
    if conn.d.shared.holder(pc).is_some() {
        info!(
            "PC {pc} at {} has a connection already: this one closes",
            conn.addr
        );
        return;
    }
    offer(conn, key, OfferWhy::New);
}

/// Pairs if the user agreed to (`true` once paired); otherwise asks them (saying
/// `why`) and ends the connection (the PC must not be held waiting for an answer).
fn pair_if_approved(conn: &mut Conn, wire: &mut Wire, why: OfferWhy) -> io::Result<bool> {
    if conn.d.pair == Some(wire.peer.key) {
        return pair(conn, wire);
    }
    offer(conn, wire.peer.key, why);
    Ok(false)
}

/// Asks the user whether to pair with the PC of `key` (saying `why`).
fn offer(conn: &Conn, key: [u8; 32], why: OfferWhy) {
    conn.d.shared.tell(NetEvent::PairOffer {
        key,
        addr: conn.addr,
        why,
    });
    info!(
        "an unknown PC at {}: waiting for the user to approve pairing",
        conn.addr
    );
}

/// Counts a message of a newer PC skipped while pairing: an error past
/// [`PAIR_SKIPS`].
fn skip(wire: &mut Wire) -> io::Result<()> {
    wire.skipped += 1;
    if wire.skipped > PAIR_SKIPS {
        warn!("more than {PAIR_SKIPS} messages of a newer PC while pairing: the connection ends");
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("more than {PAIR_SKIPS} unknown messages from the PC while pairing"),
        ));
    }
    Ok(())
}

/// The next message from the PC while pairing: as [`read`], each message of a newer
/// PC counted (see [`skip`]).
fn read_pairing(wire: &mut Wire) -> io::Result<HostMsg> {
    if let Some(msg) = wire.pending.pop_front() {
        return Ok(msg);
    }
    loop {
        let record = wire.receiver.recv()?;
        if let Some(m) = wire.packets.push(record).map_err(io::Error::from)? {
            match HostMsg::from_message(m)? {
                Some(msg) => return Ok(msg),
                None => skip(wire)?,
            }
        }
    }
}

/// The next message from the PC before the session.
fn read(wire: &mut Wire) -> io::Result<HostMsg> {
    match wire.pending.pop_front() {
        Some(msg) => Ok(msg),
        None => HostMsg::recv(&mut *wire.receiver, &mut wire.packets),
    }
}

/// Whether the PC is still there, looking at the connection for a moment while the
/// user types its code: what arrives meanwhile is kept for [`read`]. Only what a PC
/// sends while it pairs is kept: its SPAKE2 message (once), or a refusal (`Error`,
/// `PairResult`), which ends the wait. Anything else from a PC not trusted yet is the
/// end of the connection, so it cannot fill the memory in the minutes the code takes.
fn alive(wire: &mut Wire) -> bool {
    wire.receiver.set_idle_limit(Some(LOOK_EVERY));
    let alive = match wire.receiver.recv() {
        Ok(record) => match wire.packets.push(record).map_err(io::Error::from) {
            Ok(Some(m)) => match HostMsg::from_message(m) {
                Ok(Some(msg)) => {
                    let pairs = match &msg {
                        HostMsg::PairMsg { .. } => !wire
                            .pending
                            .iter()
                            .any(|m| matches!(m, HostMsg::PairMsg { .. })),
                        HostMsg::PairResult { .. } | HostMsg::Error { .. } => true,
                        _ => false,
                    };
                    if pairs {
                        wire.pending.push_back(msg);
                    } else {
                        warn!(
                            "the PC sent {} while pairing: the connection ends",
                            brief(&msg)
                        );
                    }
                    pairs
                }
                // A message of a newer PC, skipped: a few only.
                Ok(None) => skip(wire).is_ok(),
                Err(_) => false,
            },
            Ok(None) => true,
            Err(_) => false,
        },
        Err(e) => e.kind() == io::ErrorKind::TimedOut,
    };
    wire.receiver.set_idle_limit(Some(CODE_WITHIN));
    alive
}

/// How the wait for the code the user types ended.
enum Typed {
    Code(String),
    /// The PC gave up this attempt meanwhile (it said why): no code to type.
    PcGaveUp,
    /// Dropped, the PC left, or nobody typed in time.
    Gone,
}

/// Waits for the code the user types, looking at the connection meanwhile. A code
/// typed before the user was asked is forgotten by then (see `pair`).
fn wait_code(conn: &Conn, wire: &mut Wire) -> Typed {
    let deadline = Instant::now() + CODE_WITHIN;
    loop {
        match conn.current.code_within(Duration::from_millis(10)) {
            Ok(Some(code)) => return Typed::Code(code),
            Ok(None) => {}
            Err(()) => return Typed::Gone,
        }
        if !alive(wire) || Instant::now() >= deadline {
            return Typed::Gone;
        }
        // The PC refused (another headset is pairing, too many wrong codes): its
        // answer came while the user waits for a code it never showed.
        let gave_up = wire
            .pending
            .iter()
            .any(|m| matches!(m, HostMsg::PairResult { .. } | HostMsg::Error { .. }));
        if gave_up {
            return Typed::PcGaveUp;
        }
    }
}

/// The app version a PC that is not trusted yet says it has, as the menu shows it:
/// version-like characters only, and short (as the PC keeps a headset's).
fn peer_version(app: &str) -> String {
    app.chars()
        .filter(|c| c.is_ascii_alphanumeric() || ".+-".contains(*c))
        .take(24)
        .collect()
}

/// A pairing code as it is shown: its first three digits apart (`123 456`).
fn spaced(code: &str) -> String {
    match code.split_at_checked(3) {
        Some((a, b)) if !b.is_empty() => format!("{a} {b}"),
        _ => code.to_owned(),
    }
}

/// A message from a PC not trusted yet, short, for the log.
fn brief(msg: &HostMsg) -> String {
    format!("{msg:?}").chars().take(80).collect()
}

/// A line of the PC's before trust, as the menu shows it: short plain text.
fn short_text(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).take(160).collect()
}

/// The PC gave up the attempt (no dialog for the code, the code not typed there,
/// pairing closed there): what it said is shown, the search pauses as after a
/// refusal, and the user is asked again (not a wrong code, and no new request on
/// its own, which the PC would only refuse again). Another headset pairing is the
/// one refusal that ends by itself: the PC's words are not shown, and the pairing
/// screen waits (see `Session::pairing_busy`) while the search rests and dials the
/// PC again.
fn pc_refused(conn: &mut Conn, wire: &mut Wire, pc_shows: bool) -> io::Result<bool> {
    // What it said, up to its answer (a moment for it: the PC sends both together):
    // a few texts at most, and messages of a newer PC among them, then the
    // connection ends, so a PC cannot keep the menu showing its texts.
    wire.receiver.set_idle_limit(Some(REFUSAL_ENDS_WITHIN));
    let mut skipped = 0;
    let mut said = Vec::new();
    let mut reason = PairRefusal::Other;
    loop {
        let msg = match wire.pending.pop_front() {
            Some(msg) => Some(Some(msg)),
            None => match wire.receiver.recv() {
                Ok(record) => match wire.packets.push(record).map_err(io::Error::from)? {
                    Some(m) => Some(HostMsg::from_message(m)?),
                    // A packet of a message still coming.
                    None => None,
                },
                Err(e) if e.kind() == io::ErrorKind::TimedOut => break,
                Err(e) => return Err(e),
            },
        };
        match msg {
            None => {}
            Some(Some(HostMsg::PairResult { reason: code, .. })) => {
                reason = PairRefusal::from_code(code);
                break;
            }
            Some(msg @ (Some(HostMsg::Error { .. }) | None)) => {
                skipped += 1;
                if skipped > REFUSAL_MESSAGES {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        format!(
                            "more than {REFUSAL_MESSAGES} messages from the PC before its answer"
                        ),
                    ));
                }
                if let Some(HostMsg::Error { text }) = msg {
                    said.push(short_text(&text));
                }
            }
            Some(Some(other)) => {
                return Err(io::Error::other(format!("unexpected {}", brief(&other))));
            }
        }
    }
    conn.ended.refused = Some(Instant::now());
    if reason == PairRefusal::Busy {
        info!(
            "pairing with {}: another headset pairs with the PC, trying again later",
            conn.addr
        );
        conn.d
            .shared
            .tell(NetEvent::PairingBusy { step: conn.d.step });
        return Ok(false);
    }
    info!("pairing with {}: the PC did not take part", conn.addr);
    for text in said {
        conn.d.shared.tell(NetEvent::HostError(text));
    }
    conn.d.shared.tell(NetEvent::PairOffer {
        key: wire.peer.key,
        addr: conn.addr,
        why: OfferWhy::PcRefused { pc_shows },
    });
    Ok(false)
}

/// What the PC is kept as when paired with, until its session says its own name: its
/// address.
fn pairing_name(addr: SocketAddr) -> String {
    addr.ip().to_string()
}

/// Pairs with the PC: up to [`PAIR_ATTEMPTS`] codes, then asks the user again; all
/// within [`PAIR_WITHIN`], or the connection is closed.
fn pair(conn: &mut Conn, wire: &mut Wire) -> io::Result<bool> {
    pair_within(conn, wire, PAIR_WITHIN)
}

/// [`pair`], all within `within`.
fn pair_within(conn: &mut Conn, wire: &mut Wire, within: Duration) -> io::Result<bool> {
    // One pairing's count: a pairing again on this connection (a PC that forgot this
    // headset, see `session`) starts with none.
    wire.skipped = 0;
    let deadline = Deadline::start(
        conn.current.closer.clone(),
        within,
        "net-pairing",
        "the pairing did not end in time: closing the connection",
    );
    let paired = codes(conn, wire);
    let in_time = deadline.stop();
    // Paired just as the time ran out: the connection is closed (or being closed), so
    // no session goes on with it; the PC is trusted, and the next dial opens one.
    match paired {
        Ok(true) | Err(_) if !in_time => Err(io::Error::new(
            io::ErrorKind::TimedOut,
            format!("pairing took longer than {within:?}"),
        )),
        paired => paired,
    }
}

/// The codes of [`pair`], one after another.
fn codes(conn: &mut Conn, wire: &mut Wire) -> io::Result<bool> {
    let shared = Arc::clone(&conn.d.shared);
    let (step, addr, key) = (conn.d.step, conn.addr, wire.peer.key);
    // The handshake refuses such a key already; a key of low order paired would let
    // anyone pass for this PC later, so pairing checks again.
    if secure::low_order(&key) {
        return Err(io::Error::other(
            "the PC's key is of low order: never paired",
        ));
    }
    // The user needs time to read and type the code.
    wire.receiver.set_idle_limit(Some(CODE_WITHIN));
    for _ in 0..PAIR_ATTEMPTS {
        let pc_shows = conn.d.pc_shows_code;
        // The PC makes its code only when asked, so ask first and then wait for the
        // user to type what it shows.
        wire.feedback.send(ClientMsg::PairBegin {
            headset_shows: !pc_shows,
            name: shared.name.clone(),
        })?;
        let code = if pc_shows {
            // A code typed for an earlier attempt goes before the user is asked, not
            // after: a code typed the moment the menu asks would be lost, and the
            // pairing would wait for one that never comes.
            conn.current.forget_code();
            shared.tell(NetEvent::Pairing {
                step,
                key,
                addr,
                code: None,
            });
            match wait_code(conn, wire) {
                Typed::Code(code) => code,
                Typed::PcGaveUp => return pc_refused(conn, wire, pc_shows),
                Typed::Gone => return Err(io::Error::other("pairing interrupted")),
            }
        } else {
            let code = (shared.pairing_code)();
            shared.tell(NetEvent::Pairing {
                step,
                key,
                addr,
                code: Some(spaced(&code)),
            });
            code
        };
        let (pairing, msg) = Pairing::start(&code);
        wire.feedback.send(ClientMsg::PairMsg { msg })?;
        let theirs = match read_pairing(wire)? {
            HostMsg::PairMsg { msg } => msg,
            // The PC gave up this attempt (its dialog was cancelled, it has none), and
            // said why first.
            msg @ (HostMsg::PairResult { .. } | HostMsg::Error { .. }) => {
                wire.pending.push_front(msg);
                return pc_refused(conn, wire, pc_shows);
            }
            other => return Err(io::Error::other(format!("unexpected {other:?}"))),
        };
        let secret = pairing.finish(&theirs)?;
        let own = &shared.identity.public;
        wire.feedback.send(ClientMsg::PairConfirm {
            tag: confirmation(&secret, "headset", &wire.peer, own),
        })?;
        match read_pairing(wire)? {
            HostMsg::PairResult { tag: Some(tag), .. }
                if tags_match(&tag, &confirmation(&secret, "pc", &wire.peer, own)) =>
            {
                info!("paired with {addr} ({})", secure::fingerprint(&key));
                // Trusted in the registry from this moment, unless the PC was forgotten
                // while this connection had it: that Forget stands, whenever the
                // pairing ended, and the connection ends here instead of opening a
                // session with a PC the headset no longer knows.
                if !shared.paired(&key, &conn.current) {
                    info!(
                        "PC {} was forgotten while pairing: not kept",
                        PcId::of(&key)
                    );
                    return Ok(false);
                }
                // Named by its address for now; by its own name once its session says
                // it (see `session`).
                shared.note(Inbox::Trusted {
                    key,
                    name: pairing_name(addr),
                });
                conn.ended.paired = true;
                wire.receiver.set_idle_limit(Some(Duration::from_secs(10)));
                return Ok(true);
            }
            HostMsg::PairResult { .. } => {
                warn!("pairing with {addr}: the codes did not match");
                shared.tell(NetEvent::PairingFailed);
            }
            other => return Err(io::Error::other(format!("unexpected {other:?}"))),
        }
    }
    // Several wrong codes: stop and let the user decide whether to go on.
    shared.tell(NetEvent::PairOffer {
        key,
        addr,
        why: OfferWhy::WrongCodes,
    });
    Err(io::Error::other("pairing stopped after wrong codes"))
}

/// A stream of the session, as the core keeps it.
struct StreamSlot {
    /// The generation its frames belong to.
    generation: Gen,
    /// Shared with the stream's decoder.
    queue: Arc<FrameQueue>,
    /// Frames are skipped until a keyframe: from the start, and after the decoder
    /// fell behind.
    keyframe: KeyframeWait,
}

impl Drop for StreamSlot {
    /// The stream is over here: its decoder ends once it took what waits.
    fn drop(&mut self) {
        self.queue.close();
    }
}

/// What the session's thread does for the core ([`LinkCore`]), in the order given.
pub(super) enum LinkOut {
    /// An event for the app.
    Tell(NetEvent),
    /// News for the network thread.
    Note(Inbox),
    /// A message to the PC. One that cannot be queued ends the session.
    Send(ClientMsg),
    /// A frame for the decoder of display `id`'s stream ([`LinkCore::queue`]), moved
    /// as it came. A decoder that is behind does not take it, and the core hears so
    /// ([`LinkCore::behind`]).
    Push { id: DisplayId, frame: Frame },
    /// A slice of the PC's sound to play.
    Play(Vec<u8>),
    /// A slice of the PC's sound that another session plays: its buffer is received
    /// into again.
    Recycle(Vec<u8>),
    /// The PC's sound no longer comes to the headset: playing stops.
    Silence,
    /// Recording the microphone to the PC starts (`true`) or stops.
    Record(bool),
    /// The PC answered the ping numbered so.
    Pong(u32),
}

impl LinkOut {
    /// Whether this is still done once the session is over (a send failed, or a panic):
    /// what the app and the network thread must hear, but a stream's start, and the
    /// microphone stopping. The core then ends each stream it still has, so a stream
    /// whose start is dropped here is told ended all the same.
    fn after_the_end(&self) -> bool {
        match self {
            LinkOut::Tell(NetEvent::StreamStart { .. }) => false,
            LinkOut::Tell(_) | LinkOut::Note(_) | LinkOut::Record(false) => true,
            LinkOut::Send(_)
            | LinkOut::Push { .. }
            | LinkOut::Play(_)
            | LinkOut::Recycle(_)
            | LinkOut::Silence
            | LinkOut::Record(true)
            | LinkOut::Pong(_) => false,
        }
    }
}

/// A trusted PC's session once its snapshot is in: what to do with each message,
/// without the socket, the clock or the threads, which the session's thread keeps
/// (see `session`). It keeps the PC's state, checked part by part, and the table of
/// the streams, so ending the session ([`LinkCore::end`]) ends every stream in one
/// place, whatever the way out. What it decides comes out as [`LinkOut`]s into a
/// `Vec` the thread keeps and reuses: a frame from the PC to its decoder is moved
/// through it, never copied, and takes no memory.
pub(super) struct LinkCore {
    pc: PcId,
    key: [u8; 32],
    addr: SocketAddr,
    state: PcState,
    /// What this headset decodes, as its `Open` said.
    caps: HeadsetCaps,
    /// Given to the decoder of each stream, which acknowledges frames through it.
    feedback: Feedback,
    /// The newest generation of each display's stream that started in this session.
    newest: BTreeMap<DisplayId, Gen>,
    streams: BTreeMap<DisplayId, StreamSlot>,
    /// This session has the sound and the microphone (see [`LinkCore::media`]).
    has_media: bool,
    /// The user's microphone switch is on.
    mic_allowed: bool,
    /// Recording only while a PC program records from the headset microphone, the
    /// user's switch on the headset is on, and this session has the microphone.
    recording: bool,
    /// The PC said goodbye, and why.
    goodbye: Option<PcGoodbye>,
    /// When the PC last said why it cannot serve this headset.
    refused: Option<Instant>,
}

impl LinkCore {
    /// The session with the PC of `key` at `addr`, whose snapshot made `state`.
    pub(super) fn new(
        key: [u8; 32],
        addr: SocketAddr,
        state: PcState,
        caps: HeadsetCaps,
        feedback: Feedback,
    ) -> Self {
        Self {
            pc: PcId::of(&key),
            key,
            addr,
            state,
            caps,
            feedback,
            newest: BTreeMap::new(),
            streams: BTreeMap::new(),
            has_media: false,
            mic_allowed: false,
            recording: false,
            goodbye: None,
            refused: None,
        }
    }

    /// Whether this session has the sound and the microphone, and whether the user's
    /// microphone switch is on, as they are when the next message is taken.
    pub(super) fn media(&mut self, has_media: bool, mic_allowed: bool) {
        self.has_media = has_media;
        self.mic_allowed = mic_allowed;
    }

    /// Takes `msg`, which came at `now`. An error, or a goodbye
    /// ([`ControlFlow::Break`]), ends the session: every stream and the microphone
    /// end with it, in `out` too.
    pub(super) fn on_msg(
        &mut self,
        now: Instant,
        msg: HostMsg,
        out: &mut Vec<LinkOut>,
    ) -> io::Result<ControlFlow<()>> {
        let flow = self.take(now, msg, out);
        if !matches!(flow, Ok(ControlFlow::Continue(()))) {
            self.end(out);
        }
        flow
    }

    fn take(
        &mut self,
        now: Instant,
        msg: HostMsg,
        out: &mut Vec<LinkOut>,
    ) -> io::Result<ControlFlow<()>> {
        use LinkOut::{Send, Tell};
        let go = Ok(ControlFlow::Continue(()));
        let pc = self.pc;
        self.quiet(now, out);
        // A part of the PC's state: checked, kept, and told to the app. Only the part
        // the state keeps is copied: anything else (pictures, sound, the pointer, most
        // of what comes) goes on as it came.
        if self.state.apply(&msg).map_err(io::Error::from)? {
            if let HostMsg::Sound { part } = &msg
                && !part.to_headset
            {
                out.push(LinkOut::Silence);
            }
            out.push(Tell(NetEvent::Part(pc, msg)));
            self.record(out);
            return go;
        }
        self.record(out);
        match msg {
            HostMsg::StreamStart {
                id,
                generation,
                w,
                h,
                codec,
            } => {
                // A start of an older generation that came after a newer one (its
                // lane, which the newer one no longer uses, was slower) is over.
                if self.newest.get(&id).is_some_and(|g| generation < *g) {
                    info!(
                        "stream {} {generation:?}: older than the one started, skipped",
                        id.0
                    );
                    return go;
                }
                self.newest.insert(id, generation);
                info!("stream {} {generation:?}: {w}x{h} {codec:?}", id.0);
                if self.streams.remove(&id).is_some() {
                    out.push(Tell(NetEvent::StreamEnd { pc, id }));
                }
                // The PC sends only what this headset decodes. One that does not
                // (an older PC) is that display's trouble, not the session's: it
                // shows nothing, and its frames go nowhere.
                if !self.caps.fits(codec, w, h) {
                    warn!(
                        "stream {}: {w}x{h} in {codec:?} is too large to decode",
                        id.0
                    );
                    let name = self
                        .state
                        .displays
                        .as_ref()
                        .and_then(|d| d.get(id))
                        .map_or_else(String::new, |d| crate::ui::display_label(&d.name));
                    out.push(Tell(NetEvent::TooBig {
                        pc,
                        name,
                        size: (w, h),
                        codec,
                    }));
                    return go;
                }
                let queue = Arc::new(FrameQueue::default());
                let mut keyframe = KeyframeWait::default();
                // The PC starts every stream with one.
                keyframe.expect();
                let frames = queue.frames();
                self.streams.insert(
                    id,
                    StreamSlot {
                        generation,
                        queue,
                        keyframe,
                    },
                );
                out.push(Tell(NetEvent::StreamStart {
                    pc,
                    id,
                    generation,
                    width: w,
                    height: h,
                    codec,
                    frames,
                    feedback: self.feedback.clone(),
                }));
            }
            HostMsg::Frame {
                id,
                generation,
                seq,
                pts_us,
                keyframe,
                data,
            } => {
                // A frame of another start of the stream is of no use.
                let Some(slot) = self
                    .streams
                    .get_mut(&id)
                    .filter(|s| s.generation == generation)
                else {
                    return go;
                };
                // Asked again while frames come and no keyframe: the PC may have
                // ignored the last ask (it answers one every 300 ms at most).
                let verdict = slot.keyframe.passes(keyframe, now);
                if verdict.ask {
                    out.push(Send(ClientMsg::RequestKeyframe { id, generation }));
                }
                // Its decoder is gone (the monitor was closed here): nobody takes it.
                if !verdict.pass || slot.queue.abandoned() {
                    return go;
                }
                let frame = Frame {
                    received: now,
                    seq,
                    pts_us,
                    keyframe,
                    data,
                };
                out.push(LinkOut::Push { id, frame });
            }
            HostMsg::StreamEnd { id, generation } => {
                if self
                    .streams
                    .get(&id)
                    .is_some_and(|s| s.generation == generation)
                {
                    self.streams.remove(&id);
                    out.push(Tell(NetEvent::StreamEnd { pc, id }));
                }
            }
            HostMsg::Reply { req, outcome } => {
                out.push(Tell(NetEvent::Reply { pc, req, outcome }));
            }
            HostMsg::Problem { error, detail, .. } => {
                out.push(Tell(NetEvent::Problem { pc, error, detail }));
            }
            HostMsg::Error { text } => {
                self.refused = Some(now);
                out.push(Tell(NetEvent::HostError(text)));
            }
            // Only the session with the sound plays it; a slice played is received
            // into again.
            HostMsg::Audio { pcm, .. } if self.has_media => out.push(LinkOut::Play(pcm)),
            HostMsg::Audio { pcm, .. } => out.push(LinkOut::Recycle(pcm)),
            HostMsg::Command { req, asked } => {
                out.push(Tell(NetEvent::Command { pc, req, asked }));
            }
            HostMsg::Notice { text } => out.push(Tell(NetEvent::Notice(pc, text))),
            HostMsg::CursorShape {
                shape,
                w,
                h,
                hot_x,
                hot_y,
                rgba,
            } => out.push(Tell(NetEvent::CursorShape {
                pc,
                shape,
                look: crate::cursors::Look {
                    w,
                    h,
                    hot_x,
                    hot_y,
                    rgba,
                },
            })),
            HostMsg::CursorAt {
                display,
                u,
                v,
                shape,
            } => out.push(Tell(NetEvent::CursorAt {
                pc,
                display,
                u,
                v,
                shape,
            })),
            HostMsg::VolumeAsk { asked } => out.push(Tell(NetEvent::VolumeAsk { pc, asked })),
            // What the next queries ask for this PC with: from this PC's own session
            // only, kept under its key.
            HostMsg::FindSecret { secret } => out.push(LinkOut::Note(Inbox::Secret {
                key: self.key,
                secret,
            })),
            // Answered at once, from here: the round trip is the network's.
            HostMsg::Ping { seq } => out.push(Send(ClientMsg::Pong { seq })),
            HostMsg::Pong { seq } => out.push(LinkOut::Pong(seq)),
            HostMsg::Goodbye { reason } => {
                let reason = PcGoodbye::from_code(reason);
                self.goodbye = Some(reason);
                // It no longer trusts this headset: ask the user before pairing again,
                // and connect to nothing meanwhile.
                if reason == PcGoodbye::Forgotten {
                    out.push(Tell(NetEvent::PairOffer {
                        key: self.key,
                        addr: self.addr,
                        why: OfferWhy::Forgotten,
                    }));
                }
                return Ok(ControlFlow::Break(()));
            }
            // Only before the session: ignored in it, as parts already taken are.
            _ => {}
        }
        go
    }

    /// Records the microphone while the PC's part, the user's switch and this
    /// session's hold of the media all say so.
    fn record(&mut self, out: &mut Vec<LinkOut>) {
        let record = self
            .state
            .up_wanted
            .get(&state::UpKind::Mic)
            .is_some_and(|u| u.on)
            && self.mic_allowed
            && self.has_media;
        if record != self.recording {
            self.recording = record;
            out.push(LinkOut::Record(record));
        }
    }

    /// When an ask for a keyframe held back is due (see `KeyframeWait::due_at`): the
    /// next message is waited for no longer than that.
    pub(super) fn ask_at(&self) -> Option<Instant> {
        self.streams
            .values()
            .filter_map(|s| s.keyframe.due_at())
            .min()
    }

    /// Nothing came by `now`: each stream whose ask for a keyframe held back is due
    /// asks for one.
    pub(super) fn quiet(&mut self, now: Instant, out: &mut Vec<LinkOut>) {
        for (&id, slot) in &mut self.streams {
            if slot.keyframe.due(now) {
                out.push(LinkOut::Send(ClientMsg::RequestKeyframe {
                    id,
                    generation: slot.generation,
                }));
            }
        }
    }

    /// The streams that lost a frame before the snapshot ask for a keyframe at `now`,
    /// once their starts were taken: their frames up to one are dropped.
    pub(super) fn lost_before(
        &mut self,
        lost: &mut Vec<(DisplayId, Gen)>,
        now: Instant,
        out: &mut Vec<LinkOut>,
    ) {
        for (id, generation) in lost.drain(..) {
            if let Some(slot) = self
                .streams
                .get_mut(&id)
                .filter(|s| s.generation == generation)
                && slot.keyframe.lost(now)
            {
                out.push(LinkOut::Send(ClientMsg::RequestKeyframe { id, generation }));
            }
        }
    }

    /// The queue of display `id`'s stream, for a [`LinkOut::Push`].
    pub(super) fn queue(&self, id: DisplayId) -> Option<&FrameQueue> {
        self.streams.get(&id).map(|s| &*s.queue)
    }

    /// The decoder of display `id`'s stream did not take a frame at `now`, being
    /// behind: frames are dropped until the next keyframe, which is asked for.
    pub(super) fn behind(&mut self, id: DisplayId, now: Instant, out: &mut Vec<LinkOut>) {
        let Some(slot) = self.streams.get_mut(&id) else {
            return;
        };
        warn!("decoder {} is behind, dropping until next keyframe", id.0);
        if slot.keyframe.lost(now) {
            out.push(LinkOut::Send(ClientMsg::RequestKeyframe {
                id,
                generation: slot.generation,
            }));
        }
        #[cfg(all(feature = "selftest", not(feature = "store")))]
        crate::selftest::dropped_to_keyframe();
    }

    /// The session is over: the microphone stops, and each stream left ends (its
    /// decoder takes what waits, and the app hears it ended), in the order of their
    /// displays. Nothing is left to end after it.
    pub(super) fn end(&mut self, out: &mut Vec<LinkOut>) {
        if self.recording {
            self.recording = false;
            out.push(LinkOut::Record(false));
        }
        let pc = self.pc;
        for (id, slot) in std::mem::take(&mut self.streams) {
            drop(slot);
            out.push(LinkOut::Tell(NetEvent::StreamEnd { pc, id }));
        }
    }

    /// Why the PC ended the session, if it said goodbye.
    pub(super) fn goodbye(&self) -> Option<PcGoodbye> {
        self.goodbye
    }

    /// When the PC last said why it cannot serve this headset.
    pub(super) fn refused(&self) -> Option<Instant> {
        self.refused
    }
}

/// What the PC sent in the lanes of its streams and sound before its snapshot. It
/// sends them after the snapshot, but the lanes are not ordered with each other, so
/// they may come first: the starts, ends and frames of streams are kept and taken
/// once the snapshot is, sound is dropped (none plays before the session).
#[derive(Default)]
struct Early {
    msgs: VecDeque<HostMsg>,
    starts: usize,
    frames: usize,
    /// The frames' bytes, each with [`EARLY_FRAME_COST`] more.
    frame_bytes: usize,
    /// Streams that lost a frame here: their frames after it are of no use until a
    /// keyframe, and they ask for one once the session runs.
    lost: Vec<(DisplayId, Gen)>,
    /// When the first of these came: the snapshot, sent before it, is due soon after.
    since: Option<Instant>,
}

impl Early {
    /// Keeps `msg`, if it is one to keep; an error for more starts and ends of streams
    /// than a PC sends.
    fn keep(&mut self, msg: HostMsg, now: Instant) -> io::Result<()> {
        self.since.get_or_insert(now);
        match &msg {
            HostMsg::StreamStart { .. } | HostMsg::StreamEnd { .. } => {
                if self.starts >= EARLY_STARTS {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "too many streams started before the snapshot",
                    ));
                }
                self.starts += 1;
            }
            HostMsg::Frame {
                id,
                generation,
                keyframe,
                data,
                ..
            } => {
                let stream = (*id, *generation);
                let broken = self.lost.contains(&stream);
                // After a frame lost, only a keyframe is of use.
                if broken && !keyframe {
                    return Ok(());
                }
                let bytes = self
                    .frame_bytes
                    .saturating_add(data.len())
                    .saturating_add(EARLY_FRAME_COST);
                if bytes > EARLY_FRAME_BYTES || self.frames >= EARLY_FRAMES {
                    if !broken {
                        self.lost.push(stream);
                    }
                    return Ok(());
                }
                if broken {
                    self.lost.retain(|s| *s != stream);
                }
                self.frame_bytes = bytes;
                self.frames += 1;
            }
            _ => return Ok(()),
        }
        self.msgs.push_back(msg);
        Ok(())
    }

    /// How much longer the snapshot is waited for, once a message of the streams came
    /// before it: `within` from that one (`None`: none came).
    fn left(&self, now: Instant, within: Duration) -> Option<Duration> {
        self.since
            .map(|since| within.saturating_sub(now.saturating_duration_since(since)))
    }
}

/// A trusted PC's session: `Open`, its snapshot, then everything it sends until the
/// connection ends.
fn session(conn: &mut Conn, wire: &mut Wire, language: Option<Lang>) -> io::Result<()> {
    let shared = Arc::clone(&conn.d.shared);
    let addr = conn.addr;
    let pc = PcId::of(&wire.peer.key);
    let opened_with = shared.headset();
    let open = opened_with
        .open()
        .map_err(|e| io::Error::other(format!("Open: {e}")))?;
    wire.feedback.send(open.clone())?;
    // The PC is trusted from here: its snapshot may be as big as it needs.
    wire.packets.set_limits(HostMsg::limits(true));
    let mut early = Early::default();
    let snapshot = loop {
        // A PC that streams sent its snapshot already: it is not waited for longer
        // than it takes a PC to set up a headset.
        if let Some(left) = early.left(Instant::now(), conn.d.setup_within) {
            if left.is_zero() {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "the PC streamed but sent no snapshot",
                ));
            }
            wire.receiver.set_idle_limit(Some(left));
        }
        match read(wire)? {
            HostMsg::Snapshot { parts } => break parts,
            // Sent after the snapshot, in other lanes (see `Early`).
            msg @ (HostMsg::StreamStart { .. }
            | HostMsg::StreamEnd { .. }
            | HostMsg::Frame { .. }
            | HostMsg::Audio { .. }) => early.keep(msg, Instant::now())?,
            // A PC this headset trusts no longer knows it: one of its own that forgot
            // it, not a new one.
            HostMsg::PairingRequired => {
                wire.packets.set_limits(HostMsg::limits(false));
                if !pair_if_approved(conn, wire, OfferWhy::Forgotten)? {
                    return Ok(());
                }
                wire.feedback.send(open.clone())?;
                wire.packets.set_limits(HostMsg::limits(true));
            }
            // The PC cannot open the session (no encoder, say), and closes the
            // connection after saying why.
            HostMsg::Error { text } => {
                conn.ended.refused = Some(Instant::now());
                shared.tell(NetEvent::HostError(text));
            }
            other => return Err(io::Error::other(format!("unexpected {other:?}"))),
        }
    };
    let state = PcState::from_snapshot(&snapshot).map_err(io::Error::from)?;
    // Left meanwhile (a Forget, the app closing): the connection is being closed, and
    // what the PC sent before it closed must not make a session, nor count as one (the
    // search would connect again at once to a PC just left), nor keep its address or
    // name.
    let feedback = wire.feedback.clone();
    if !conn.current.opened(&feedback) {
        info!("host {addr}: left before its session opened");
        return Ok(());
    }
    conn.ended.opened = true;
    // Its address, kept only now that the PC proved its key in the handshake and its
    // session opened: nothing else (an answer, a connection to anything else) may
    // redirect the next search.
    if !discovery::is_usb(addr) {
        shared.note(Inbox::Seen {
            key: wire.peer.key,
            addr,
        });
    }
    // Just paired: the PC is kept by the name it gives itself.
    if conn.ended.paired
        && let Some(info) = state.info.as_ref().filter(|i| !i.name.is_empty())
    {
        shared.note(Inbox::Named {
            key: wire.peer.key,
            name: info.name.clone(),
        });
    }
    // Both sides ping every second: a few seconds of silence is a dead link.
    wire.receiver.set_idle_limit(Some(SILENCE));
    feedback.start_pings();
    shared.tell(NetEvent::Connected {
        pc,
        addr,
        feedback: feedback.clone(),
        language,
        opened_with: opened_with.clone(),
    });
    // The snapshot's parts, as they would come one by one.
    for part in state.parts() {
        shared.tell(NetEvent::Part(pc, part));
    }
    let caps = opened_with.caps.unwrap_or_default();
    let key = wire.peer.key;
    let mut live = Live {
        core: LinkCore::new(key, addr, state, caps, feedback.clone()),
        out: Vec::new(),
        shared: &shared,
        media: shared.media.open(),
        feedback,
        wire,
        ended: &mut conn.ended,
        over: false,
    };
    let result = live.run(&mut early);
    // The microphone stops and every stream left ends here (see `Live`), before the
    // connection does.
    drop(live);
    result
}

/// What the session's thread logs every [`REPORT_EVERY`] of what it receives.
struct Stats {
    /// Pauses between messages: with sound on, anything over ~10 ms is something (a
    /// frame being written, Wi-Fi) holding the rest up.
    gaps: Gaps,
    sound_gaps: SoundGaps,
    media_bytes: u64,
    report: Period,
}

impl Stats {
    fn new() -> Self {
        Self {
            gaps: Gaps::default(),
            sound_gaps: SoundGaps::default(),
            media_bytes: 0,
            report: Period::new(REPORT_EVERY),
        }
    }

    /// `msg` came at `now`.
    fn heard(&mut self, now: Instant, msg: &HostMsg, feedback: &Feedback) {
        self.gaps.event(now);
        self.media_bytes += match msg {
            HostMsg::Frame { data, .. } => data.len(),
            HostMsg::Audio { pcm, .. } => pcm.len(),
            _ => 0,
        } as u64;
        if let Some(window) = self.report.due(now) {
            let (lost, silence_ms, out_of_step) = self.sound_gaps.take();
            info!(
                "received {} messages, {:.1} Mbit/s of video and sound; pauses {}; \
                 round trip {}; microphone queue max {}; sound: {lost} slices lost, \
                 {silence_ms} ms of silence not sent, {out_of_step} out of step",
                self.gaps.events(),
                self.media_bytes as f64 * 8.0 / window.as_secs_f64() / 1e6,
                self.gaps.summary(window),
                feedback.outbox.take_round_trips().summary_ms(),
                feedback.outbox.take_lossy_max()
            );
            self.gaps.restart();
            self.media_bytes = 0;
        }
        if let HostMsg::Audio { seq, at, pcm } = msg {
            let samples = pcm.len() / (2 * prostir_proto::AUDIO_CHANNELS as usize);
            self.sound_gaps.slice(*seq, *at, samples as u64);
        }
    }
}

/// A session as its thread runs it: the core ([`LinkCore`]) and what carries out its
/// outputs. However the session ends (an error, a goodbye, a panic), the core ends the
/// microphone and every stream left when this is dropped, and the app hears it, so no
/// monitor keeps the decoder of a connection that is gone (and a frozen picture after
/// the next one opens).
struct Live<'a> {
    core: LinkCore,
    /// What the core said to do, done and cleared after each message: kept, so a
    /// message takes no memory for it.
    out: Vec<LinkOut>,
    shared: &'a Shared,
    media: Box<dyn Media>,
    feedback: Feedback,
    wire: &'a mut Wire,
    /// How the connection ended, for the core and the network thread: the PC's
    /// refusal and goodbye are put here as they come, so a panic after them keeps them.
    ended: &'a mut Ended,
    /// The session is over: only what still holds after its end is carried out (see
    /// [`LinkOut::after_the_end`]).
    over: bool,
}

impl Drop for Live<'_> {
    fn drop(&mut self) {
        // What the core said and a panic left undone is carried out as far as it holds
        // after the end (a stream it ended, say, which the table no longer has), then
        // the core ends what is left.
        self.over = true;
        self.core.end(&mut self.out);
        let _ = self.carry(Instant::now());
        self.note_ended();
    }
}

impl Live<'_> {
    /// Everything the PC sends, the messages kept before its snapshot first, until the
    /// connection ends.
    fn run(&mut self, early: &mut Early) -> io::Result<()> {
        let pc = self.core.pc;
        let mut stats = Stats::new();
        // When the last message came, and how long the next one is waited for:
        // SILENCE, or less while an ask for a keyframe is held back (it goes once its
        // time comes, also when nothing else does).
        let mut heard = Instant::now();
        let mut idle = SILENCE;
        loop {
            let wanted = match self.core.ask_at() {
                Some(at) => {
                    let quiet_left = SILENCE.saturating_sub(heard.elapsed());
                    at.saturating_duration_since(Instant::now())
                        .min(quiet_left)
                        .max(Duration::from_millis(1))
                }
                None => SILENCE,
            };
            if wanted != idle {
                idle = wanted;
                self.wire.receiver.set_idle_limit(Some(idle));
            }
            let received = match early.msgs.pop_front() {
                Some(msg) => Ok(msg),
                None => {
                    let now = Instant::now();
                    self.core.lost_before(&mut early.lost, now, &mut self.out);
                    self.carry(now)?;
                    HostMsg::recv(&mut *self.wire.receiver, &mut self.wire.packets)
                }
            };
            let msg = match received {
                Ok(m) => m,
                // Cut short for an ask held back, not silence yet.
                Err(e) if e.kind() == io::ErrorKind::TimedOut && heard.elapsed() < SILENCE => {
                    let now = Instant::now();
                    self.core.quiet(now, &mut self.out);
                    self.carry(now)?;
                    continue;
                }
                Err(e) => return Err(e),
            };
            let now = Instant::now();
            heard = now;
            stats.heard(now, &msg, &self.feedback);
            self.core
                .media(self.shared.has_media(pc), self.media.mic_allowed());
            let flow = self.core.on_msg(now, msg, &mut self.out);
            self.note_ended();
            // A send that fails (the outbox closed, or the goodbye said) ends the
            // session, after the ends the core gave are told.
            let carried = self.carry(now);
            if flow?.is_break() {
                return carried;
            }
            carried?;
        }
    }

    /// The PC's refusal and goodbye, as the core has them, go where the connection's
    /// end is told from.
    fn note_ended(&mut self) {
        if let Some(reason) = self.core.goodbye() {
            self.ended.goodbye = Some(reason);
        }
        if let Some(at) = self.core.refused() {
            self.ended.refused = Some(at);
        }
    }

    /// Does what the core said, in order, and empties the list. Once a message to the
    /// PC cannot be queued, or the session is over, only what holds after the end is
    /// done ([`LinkOut::after_the_end`]); a failed send's error is returned. A panic
    /// while carrying out drops what was left of the list.
    fn carry(&mut self, now: Instant) -> io::Result<()> {
        let mut sent = Ok(());
        loop {
            let mut behind = None;
            for out in self.out.drain(..) {
                if (self.over || sent.is_err()) && !out.after_the_end() {
                    continue;
                }
                match out {
                    LinkOut::Tell(event) => self.shared.tell(event),
                    LinkOut::Note(news) => self.shared.note(news),
                    LinkOut::Record(on) => self.media.record(on, &self.feedback),
                    LinkOut::Send(msg) => sent = self.feedback.send(msg),
                    LinkOut::Push { id, frame } => {
                        if self
                            .core
                            .queue(id)
                            .is_some_and(|q| q.push(frame, now) == Pushed::Behind)
                        {
                            behind = Some(id);
                        }
                    }
                    LinkOut::Play(pcm) => {
                        self.media.play(pcm);
                        while let Some(played) = self.media.played() {
                            self.wire.packets.recycle(HostMsg::AUDIO_TAG, played);
                        }
                    }
                    LinkOut::Recycle(pcm) => {
                        self.wire.packets.recycle(HostMsg::AUDIO_TAG, pcm);
                        while let Some(played) = self.media.played() {
                            self.wire.packets.recycle(HostMsg::AUDIO_TAG, played);
                        }
                    }
                    LinkOut::Silence => self.media.silence(),
                    LinkOut::Pong(seq) => self.feedback.outbox.pong(seq),
                }
            }
            match behind {
                Some(id) => self.core.behind(id, now, &mut self.out),
                None => return sent,
            }
        }
    }
}

#[cfg(test)]
mod core_tests;
#[cfg(test)]
mod tests;
