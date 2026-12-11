//! Encrypted connections and pairing on the PC side: the setup of one connection, on a
//! thread of its own (see `listen`). Pairing's state (who pairs now and who waits, the
//! wrong codes, the code the PC shows, where a code typed in the settings window goes)
//! is the control loop's, in a [`PairingDesk`]: a connection asks it for its turn and
//! hears the answer, and holds nothing of it but its `Ticket`.

// What a peer that is not trusted yet sends is read here: no index or slice that can
// panic (`get` and the like instead), as in prostir-proto. The tests index freely.
#![cfg_attr(not(test), warn(clippy::indexing_slicing))]

use crate::i18n::t;
use std::io;
use std::net::TcpStream;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, SyncSender};
use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use log::{debug, info, warn};
use prostir_proto::handshake::{self, First};
use prostir_proto::link::tcp::{Accepted, HungUpBeforeKey, LegacyLink, NoiseTcp};
use prostir_proto::link::{Class, Closer, Link, PeerInfo};
use prostir_proto::packet::{self, Assembler, FRAGMENT, lane};
use prostir_proto::secure::{self, Identity, Pairing, confirmation, tags_match};
use prostir_proto::state::Part;
use prostir_proto::{ClientMsg, HostMsg, PROTOCOL_VERSION, PairRefusal};

use crate::events::{Event, EventSink};
use crate::platform::NoCode;
use crate::platform::dialogs::{ask_code, notify};
use crate::platform::sockets::{self, Woken};

mod deadlines;
mod desk;
mod limiter;
pub use deadlines::Deadlines;
pub use desk::{Ask, Code, Outcome, PairingDesk, Turn, TypedTo};

/// Wrong codes allowed per connection before giving up.
const MAX_ATTEMPTS: u32 = 3;
/// Encryption, hello and opening the session must be done within this time, however
/// slowly bytes trickle.
const SETUP_TIME: Duration = Duration::from_secs(10);
/// Time to read and type a code.
const PAIRING_TIME: Duration = Duration::from_secs(300);
/// Before the session, each message from the headset comes within this.
const READ_TIME: Duration = Duration::from_secs(5);
/// The control loop answers a connection's question within this, or the connection
/// gives up: it answers at once, or (for a turn to pair) once the attempt before ends
/// or after `desk::PAIRING_HANDOVER`.
const ANSWER_WITHIN: Duration = Duration::from_secs(10);

/// Asks the control loop: the event `ask` makes with where its answer goes, sent
/// through `events`. The answer; none when the loop is gone (the program quits) or did
/// not answer within [`ANSWER_WITHIN`]. An answer that comes later is dropped with
/// the channel (a ticket in it ends its attempt so).
fn ask_the_loop<T>(events: &EventSink, ask: impl FnOnce(SyncSender<T>) -> Event) -> Option<T> {
    let (reply, answer) = std::sync::mpsc::sync_channel(1);
    if !events.send(ask(reply)) {
        return None;
    }
    answer.recv_timeout(ANSWER_WITHIN).ok()
}

/// The PC's key and who it trusts, shared by the connections being set up (each on a
/// thread of its own) and the find thread. Who is trusted is the store's (the control
/// loop's): these threads read the latest view of it, and a headset paired here goes
/// to the control loop as [`Outcome::Paired`].
/// Both are the store's: see `Store::identity` and `Store::trust`.
pub struct Security {
    pub identity: Arc<Identity>,
    pub trust: Arc<crate::store::Trust>,
}

/// A connection in packets: the link, and the headset's packets put together so far.
pub struct Connection {
    pub link: Link,
    pub packets: Assembler,
    /// The headset app's version, as its hello said (`0.2.0`, `0.2.0-dev+p6`).
    pub app: String,
}

impl Connection {
    fn recv(&mut self) -> io::Result<ClientMsg> {
        ClientMsg::recv(&mut *self.link.receiver, &mut self.packets)
    }

    /// Sends `msg` whole in the control lane (before the session's writer runs).
    pub fn send(&mut self, msg: HostMsg) -> io::Result<()> {
        packet::send_whole(
            &mut *self.link.sender,
            lane::CONTROL,
            Class::Reliable,
            msg.encode()?,
            FRAGMENT,
        )
    }

    fn set_idle_limit(&mut self, idle: Duration) {
        self.link.receiver.set_idle_limit(Some(idle));
    }
}

/// Encrypts the connection, checks the versions, pairs the headset if either side asks,
/// and returns the connection once the headset is trusted and asked to open the
/// session, with the parts of the headset's state its `Open` carried. The caller
/// answers `Snapshot` once it can serve the session (its monitors made, its writer
/// running), or an `Error` saying why it cannot.
/// A headset that asks to pair asks the control loop for its turn through `events`,
/// and a headset paired here goes to it the same way, which trusts it from then on.
/// `deadlines` closes the connection if its setup is not done in time.
pub fn accept(
    stream: TcpStream,
    security: &Security,
    deadlines: &Deadlines,
    events: &EventSink,
) -> Result<(Connection, Vec<Part>)> {
    accept_within(stream, security, deadlines, events, SETUP_TIME)
}

/// As [`accept`], with `setup` for everything up to `Open` (but pairing).
fn accept_within(
    stream: TcpStream,
    security: &Security,
    deadlines: &Deadlines,
    events: &EventSink,
    setup: Duration,
) -> Result<(Connection, Vec<Part>)> {
    // A vanished headset does not hold the PC (the transport also gives up a write
    // after a few seconds, and the deadline closes a setup that drags on).
    stream.set_read_timeout(Some(READ_TIME))?;
    // Looked at while the person at the PC is asked for a code: a headset that hung
    // up meanwhile ends the attempt (and lets go of the pairing at once).
    let watched = stream.try_clone()?;
    let gone = || sockets::hung_up(&watched);
    // The deadline covers the Noise handshake too: a peer that sends a byte now and
    // then, each within the read timeout, must not hold the PC for hours. Until the
    // link exists, the deadline closes the socket itself.
    let socket = stream.try_clone()?;
    let closer = Closer::new(move || {
        let _ = socket.shutdown(std::net::Shutdown::Both);
    });
    // The person at the PC stops an attempt to pair so.
    let stop = closer.clone();
    let from = stream.peer_addr()?.ip().to_canonical();
    let deadline = deadlines.watch(closer, setup);
    let mut link = match NoiseTcp::accept(
        stream,
        &security.identity,
        Arc::new(crate::platform::TcpOptions),
    )? {
        Accepted::Link(link) => link,
        Accepted::Legacy(old) => return Err(refuse_classic(old, events)),
    };
    let peer = link.peer.clone();
    // Versions first, before pairing: this exchange is the same in every version, so
    // a headset of any version learns which side to update.
    let first = handshake::read_first(&mut *link.receiver).map_err(before_hello)?;
    let headset_app = said_app(&first);
    match first {
        First::Hello {
            version, min, app, ..
        } if !prostir_proto::compatible(version, min) => {
            let app = peer_version(&app);
            let update = if min > PROTOCOL_VERSION {
                Update::Pc
            } else {
                Update::Headset
            };
            let first = incompatible(&mut link, update, &app, events)?;
            link.close_gently();
            return Err(turned_away(
                first,
                format!("headset speaks protocol v{version} (app {app}), PC v{PROTOCOL_VERSION}"),
            ));
        }
        // Two development builds of different revisions: the same protocol version,
        // other messages.
        First::Hello { app, .. } if !prostir_proto::same_revision(&app) => {
            let app = peer_version(&app);
            let first = incompatible(&mut link, Update::Both, &app, events)?;
            link.close_gently();
            return Err(turned_away(
                first,
                format!(
                    "headset build {app} reads other messages than this one ({})",
                    prostir_proto::app_version(env!("CARGO_PKG_VERSION"))
                ),
            ));
        }
        First::Hello { alone: true, .. } => {}
        // Packets follow the hello: one that shares its record leaves bytes they
        // cannot account for.
        First::Hello { alone: false, .. } => bail!("the headset's hello shares its record"),
        // Only headsets from before protocol 2 (0.1) start with anything else: they
        // could ask to pair before saying hello.
        First::Other => {
            let first = incompatible(&mut link, Update::Headset, "0.1.x", events)?;
            link.close_gently();
            return Err(turned_away(
                first,
                format!("headset from before protocol {PROTOCOL_VERSION}: no hello first"),
            ));
        }
    }
    handshake::send_from_pc(
        &mut *link.sender,
        &HostMsg::Welcome {
            version: PROTOCOL_VERSION,
            language: crate::i18n::code().into(),
        },
    )?;
    // From here on, packets.
    let mut conn = Connection {
        link,
        packets: ClientMsg::assembler(),
        app: headset_app,
    };
    let mut attempts = 0;
    // A headset that shows the code may send its half of the exchange right after its
    // request, before it hears the answer: after a request with no attempt made, the
    // next message is skipped if it is that half, and handled as ever if not.
    let mut stale_half = false;
    loop {
        let msg = conn.recv()?;
        if std::mem::take(&mut stale_half) && matches!(msg, ClientMsg::PairMsg { .. }) {
            debug!("the headset's half of an attempt not made: skipped");
            continue;
        }
        match msg {
            ClientMsg::Open { parts } if security.trust.now().trusts(&peer.key) => {
                conn.link.receiver.set_idle_limit(None);
                // Done in time, the session's connection is never closed for it; a
                // moment late, it was closed already.
                if !deadline.done() {
                    bail!("the connection's setup took too long");
                }
                return Ok((conn, parts));
            }
            ClientMsg::Open { .. } => {
                info!(
                    "unknown headset {}: pairing needed",
                    secure::fingerprint(&peer.key)
                );
                conn.send(HostMsg::PairingRequired)?;
            }
            ClientMsg::PairBegin {
                headset_shows,
                name,
            } => {
                attempts += 1;
                // From the network: shown in the window, the tray and the list of headsets.
                let name = crate::door::clean_name(&name);
                if attempts > MAX_ATTEMPTS {
                    bail!("too many wrong pairing codes");
                }
                // Where a code typed in the settings window would come.
                let (typed_to, typed) = window_channel(headset_shows);
                let ask = Ask {
                    key: peer.key,
                    from,
                    headset_shows,
                    name: name.clone(),
                    typed_to,
                    stop: stop.clone(),
                };
                let ticket = match ask_the_loop(events, |reply| Event::PairTurn { ask, reply }) {
                    Some(Turn::Go(mut ticket)) => {
                        ticket.hold();
                        ticket
                    }
                    Some(Turn::Paused(wait)) => {
                        let minutes = wait.as_secs().div_ceil(60);
                        refuse(
                            &mut conn,
                            &crate::i18n::f(
                                "pc-pairing-too-many-wrong-codes-try-again",
                                &[("n", minutes.into())],
                            ),
                            PairRefusal::Other,
                        )?;
                        bail!(
                            "pairing paused after wrong codes ({} s left)",
                            wait.as_secs()
                        );
                    }
                    Some(Turn::Busy) => {
                        info!("another headset is pairing: this one is told to wait");
                        refuse(
                            &mut conn,
                            t("pc-pairing-another-headset-is-pairing-with-this"),
                            PairRefusal::Busy,
                        )?;
                        stale_half = headset_shows;
                        continue;
                    }
                    // At once, with no dialog and nothing counted: outside the pairing
                    // window a stranger cannot hold the attempt nor pause pairing.
                    Some(Turn::Closed) => {
                        // Not logged above debug: a stranger can ask without end.
                        debug!("pairing is closed: the headset is told so");
                        refuse(
                            &mut conn,
                            t("pc-pairing-pairing-is-not-open-on"),
                            PairRefusal::Closed,
                        )?;
                        stale_half = headset_shows;
                        continue;
                    }
                    None => bail!("no answer from the control loop to a turn to pair"),
                };
                // The user needs time to read and type the code.
                conn.set_idle_limit(PAIRING_TIME);
                if !deadline.extend(PAIRING_TIME) {
                    info!(
                        "the setup's time ran out as its pairing began: the connection is closed"
                    );
                }
                let code = match (ticket.code(), &typed) {
                    (Code::Shown { code, new }, _) => {
                        show_code(code, *new);
                        Ok(code.clone())
                    }
                    (Code::Dialog, _) => ask_code(&gone),
                    (Code::Window, Some((typed, woken))) => typed_in_window(typed, woken, &watched),
                    // Never so: the desk waits for the window only with a channel.
                    (Code::Window, None) => Err(NoCode::Cancelled),
                };
                // `None`: no attempt (the dialog was cancelled or there is none), which
                // is not a wrong code.
                let mut shown = true;
                let paired = match code {
                    Ok(code) => pair(&mut conn, &security.identity, &peer, &code).map(Some),
                    // The ticket, dropped as this returns, ends the attempt as failed and
                    // lets go of the turn, for the headset dialling again (the other way
                    // round, say).
                    Err(NoCode::Gone) => {
                        bail!("the headset hung up while its code was asked for");
                    }
                    Err(NoCode::Cancelled) => refuse(
                        &mut conn,
                        t("pc-pairing-no-code-was-typed-on-the"),
                        PairRefusal::Other,
                    )
                    .map(|_| None),
                    Err(NoCode::NoDialog) => {
                        shown = false;
                        refuse(
                            &mut conn,
                            t("pc-pairing-the-pc-has-no-dialog-for"),
                            PairRefusal::Other,
                        )
                        .map(|_| None)
                    }
                };
                conn.set_idle_limit(READ_TIME);
                let _ = deadline.extend(setup);
                // With no attempt made, a half of the exchange the headset sent with its
                // request is skipped.
                stale_half = headset_shows && matches!(paired, Ok(None));
                // Every attempt that did not succeed counted towards the slowdown (from
                // its start), once: a cancelled dialog or a broken exchange too (the
                // ticket dropped as this returns), so a peer cannot keep the PC showing
                // dialogs and codes for free. One that showed nothing (no dialog on the
                // PC) does not count.
                let outcome = match paired? {
                    None if !shown => {
                        info!("pairing not attempted: no dialog for the code on the PC");
                        Outcome::NotAttempted
                    }
                    None => {
                        info!("pairing not attempted: no code on the PC");
                        Outcome::Failed
                    }
                    Some(true) => {
                        let label = if name.is_empty() { "headset" } else { &name };
                        info!("paired with {label} ({})", secure::fingerprint(&peer.key));
                        notify(
                            t("pc-pairing-headset-paired"),
                            &crate::i18n::f(
                                "pc-pairing-can-connect-now",
                                &[("name", label.into())],
                            ),
                        );
                        // Trusted from now on, by this connection and any other of this
                        // headset at once; the control loop keeps it.
                        security.trust.paired(peer.key);
                        Outcome::Paired {
                            key: peer.key,
                            name,
                        }
                    }
                    Some(false) => {
                        warn!("pairing failed: the codes did not match");
                        Outcome::WrongCode
                    }
                };
                if !ticket.end(outcome) {
                    bail!("the program is quitting");
                }
            }
            other => bail!("unexpected message before the session: {}", brief(&other)),
        }
    }
}

/// The PC shows its code `code` for this attempt: the tray and the local API show it
/// (from the control loop's state), and a notification, once per code (`new`): a peer
/// asking again and again must not flood the desktop.
fn show_code(code: &str, new: bool) {
    // Never into the log: whoever can read the journal could pair with it.
    info!("pairing code shown in the tray");
    if new {
        notify(
            t("pc-pairing-pairing-a-headset"),
            &crate::i18n::f(
                "pc-pairing-type-this-code-in-the-headset",
                &[("code", desk::spaced(code).into())],
            ),
        );
    }
}

/// The channel for a code typed in the settings window, should the headset show its
/// code (`headset_shows`): the end the control loop sends it to, and this connection's
/// end with what wakes it. None where nothing can wake a connection's thread (then the
/// code is asked for in a dialog).
fn window_channel(headset_shows: bool) -> (Option<TypedTo>, Option<(Receiver<String>, Woken)>) {
    if !headset_shows {
        return (None, None);
    }
    match sockets::waker() {
        Ok((waker, woken)) => {
            let (to, typed) = std::sync::mpsc::channel();
            (Some(TypedTo { to, waker }), Some((typed, woken)))
        }
        Err(e) => {
            debug!("no code typed in the settings window: {e}");
            (None, None)
        }
    }
}

/// The code a headset shows, typed in the settings window: it comes on `typed`, and
/// `woken` wakes the wait when it came or none will come (the window left, see
/// [`TypedTo`]). Asleep in
/// the kernel meanwhile, until then, the headset hanging up on `socket` (the attempt
/// ends at once) or [`PAIRING_TIME`] passing.
fn typed_in_window(
    typed: &Receiver<String>,
    woken: &Woken,
    socket: &TcpStream,
) -> Result<String, NoCode> {
    use std::sync::mpsc::TryRecvError;
    let until = Instant::now() + PAIRING_TIME;
    loop {
        match typed.try_recv() {
            Ok(code) => return Ok(code),
            Err(TryRecvError::Disconnected) => return Err(NoCode::Cancelled),
            Err(TryRecvError::Empty) => {}
        }
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(NoCode::Cancelled);
        }
        match sockets::hang_up_or_wake(socket, woken, left) {
            Ok(true) => return Err(NoCode::Gone),
            Ok(false) => {}
            Err(e) => {
                warn!("waiting for the code typed in the settings window failed: {e}");
                return Err(NoCode::Cancelled);
            }
        }
    }
}

/// A headset turned away for its version again: a 0.1 headset that is not paired yet
/// tries every few hundred milliseconds for minutes, and it was logged and shown once.
#[derive(Debug)]
pub struct TurnedAwayAgain(String);

impl std::fmt::Display for TurnedAwayAgain {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for TurnedAwayAgain {}

/// The headset closed the link before its hello: a USB dial meant for another PC lets
/// go of this one so, before a word (and a headset taken off may too). Nothing to warn
/// about.
#[derive(Debug)]
pub struct HungUpBeforeHello;

impl std::fmt::Display for HungUpBeforeHello {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the headset closed the connection before its hello")
    }
}

impl std::error::Error for HungUpBeforeHello {}

/// Whether `e` is a headset's close after the PC's handshake message, before its key
/// ([`HungUpBeforeKey`]): one that neither trusts this PC nor pairs with it. Nothing
/// to warn about either.
pub fn hung_up_before_key(e: &anyhow::Error) -> bool {
    e.downcast_ref::<io::Error>()
        .is_some_and(HungUpBeforeKey::is)
}

/// An error reading the hello: [`HungUpBeforeHello`] when the link just closed.
fn before_hello(e: io::Error) -> anyhow::Error {
    use io::ErrorKind as K;
    match e.kind() {
        K::UnexpectedEof | K::ConnectionReset | K::ConnectionAborted | K::BrokenPipe => {
            HungUpBeforeHello.into()
        }
        _ => e.into(),
    }
}

fn turned_away(first: bool, why: String) -> anyhow::Error {
    if first {
        anyhow::anyhow!(why)
    } else {
        TurnedAwayAgain(why).into()
    }
}

/// Which side has to be updated for a headset and a PC to talk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Update {
    Pc,
    Headset,
    /// Development builds of different revisions (see `prostir_proto::PROTO_REVISION`).
    Both,
}

/// The app version the headset said in its hello, as [`peer_version`] keeps it (none
/// when it said something else first).
fn said_app(first: &First) -> String {
    match first {
        First::Hello { app, .. } => peer_version(app),
        First::Other => String::new(),
    }
}

/// A headset of the classic handshake (0.1, or a development build from before the
/// hybrid one), whatever its key and whatever it says: it is told to update, and the
/// person at the PC too; it is never welcomed, paired or given a session. The error
/// that ends the connection.
fn refuse_classic(old: LegacyLink, events: &EventSink) -> anyhow::Error {
    let ours = prostir_proto::app_version(env!("CARGO_PKG_VERSION"));
    // Only a 0.1 headset says anything but hello first.
    let app = |first: &First| match first {
        First::Hello { .. } => said_app(first),
        First::Other => "0.1.x".to_owned(),
    };
    let refused = old.refuse(&ours, |first| {
        let (title, body) = update_texts(Update::Headset, &app(first));
        format!("{title}. {body}")
    });
    let app = match refused {
        Ok(first) => app(&first),
        Err(e) => return before_hello(e),
    };
    let (title, body) = update_texts(Update::Headset, &app);
    let first_time = tell_once(title, &body, &app, events);
    turned_away(
        first_time,
        format!("headset {app} speaks the classic handshake, without ML-KEM"),
    )
}

/// What the headset and the person at the PC are told when `update` says which side
/// to update: a title, and what it is about.
fn update_texts(update: Update, headset_app: &str) -> (&'static str, String) {
    let ours = prostir_proto::app_version(env!("CARGO_PKG_VERSION"));
    // A headset that did not say its version (an old one) is older than this PC.
    let versions = [
        (
            "headset",
            if headset_app.is_empty() {
                "?"
            } else {
                headset_app
            }
            .into(),
        ),
        ("pc", ours.as_str().into()),
    ];
    match update {
        Update::Pc => (
            t("pc-pairing-update-prostir-on-the-pc"),
            crate::i18n::f("pc-pairing-the-headset-app-is-newer", &versions),
        ),
        Update::Headset if headset_app.is_empty() => (
            t("pc-pairing-update-prostir-in-the-headset"),
            crate::i18n::f(
                "pc-pairing-the-headset-app-is-older-unknown",
                &versions[1..],
            ),
        ),
        Update::Headset => (
            t("pc-pairing-update-prostir-in-the-headset"),
            crate::i18n::f("pc-pairing-the-headset-app-is-older", &versions),
        ),
        Update::Both => (
            t("pc-pairing-the-headset-and-pc-builds-are"),
            crate::i18n::f("pc-pairing-the-headset-has", &versions),
        ),
    }
}

/// The headset speaks another protocol: tell both the headset and the person at the PC
/// which side needs the update. `false` when this was logged and shown a moment ago.
fn incompatible(
    link: &mut Link,
    update: Update,
    headset_app: &str,
    events: &EventSink,
) -> Result<bool> {
    let ours = prostir_proto::app_version(env!("CARGO_PKG_VERSION"));
    let (title, body) = update_texts(update, headset_app);
    // Headsets from before `Incompatible` existed still show this text.
    let error = HostMsg::Error {
        text: format!("{title}. {body}"),
    };
    handshake::send_from_pc(&mut *link.sender, &error)?;
    let answer = HostMsg::Incompatible {
        protocol: PROTOCOL_VERSION,
        app: ours,
    };
    handshake::send_from_pc(&mut *link.sender, &answer)?;
    Ok(tell_once(title, &body, headset_app, events))
}

/// Logs and shows the person at the PC that a headset (of version `headset_app`) needs
/// an update: `false` when this was done a moment ago. Once per headset version, and
/// at most once in ten minutes whatever versions a peer claims, not on every
/// reconnection attempt: the control loop keeps which were told (see
/// `PairingDesk::turned_away`).
fn tell_once(title: &str, body: &str, headset_app: &str, events: &EventSink) -> bool {
    let app = headset_app.to_owned();
    let first = ask_the_loop(events, |reply| Event::TurnedAway { app, reply }).unwrap_or(false);
    if first {
        warn!("{title}: {body}");
        notify(title, body);
    } else {
        debug!("{title}: {body}");
    }
    first
}

/// The app version a peer that has not proved anything yet says it has, as it may go
/// into the log or a notification: version-like characters only, and short.
fn peer_version(app: &str) -> String {
    app.chars()
        .filter(|c| c.is_ascii_alphanumeric() || ".+-".contains(*c))
        .take(24)
        .collect()
}

/// No attempt for the headset's request: it is told `why`, in words and as a
/// `reason`.
fn refuse(conn: &mut Connection, why: &str, reason: PairRefusal) -> Result<bool> {
    conn.send(HostMsg::Error { text: why.into() })?;
    conn.send(HostMsg::PairResult {
        tag: None,
        reason: reason.code(),
    })?;
    Ok(false)
}

/// A short description of `msg` for the log (a message from a peer that is not
/// trusted must not become a huge log line).
fn brief(msg: &ClientMsg) -> String {
    let full = format!("{msg:?}");
    let mut short: String = full.chars().take(80).collect();
    if full.chars().count() > 80 {
        short.push('…');
    }
    short
}

/// One pairing attempt with `code`; `Ok(false)` when the codes did not match.
fn pair(conn: &mut Connection, identity: &Identity, peer: &PeerInfo, code: &str) -> Result<bool> {
    // The handshake refuses such a key already; a key of low order paired would let
    // anyone pass for this headset later, so pairing checks again.
    if secure::low_order(&peer.key) {
        bail!("the headset's key is of low order: never paired");
    }
    let (pairing, msg) = Pairing::start(code);
    conn.send(HostMsg::PairMsg { msg })?;
    let theirs = match conn.recv()? {
        ClientMsg::PairMsg { msg } => msg,
        other => bail!(
            "expected the headset's pairing message, got {}",
            brief(&other)
        ),
    };
    let key = pairing.finish(&theirs)?;
    let tag = match conn.recv()? {
        ClientMsg::PairConfirm { tag } => tag,
        other => bail!("expected a pairing confirmation, got {}", brief(&other)),
    };
    let own = &identity.public;
    let ok = tags_match(&tag, &confirmation(&key, "headset", peer, own));
    conn.send(HostMsg::PairResult {
        tag: ok.then(|| confirmation(&key, "pc", peer, own)),
        reason: PairRefusal::Other.code(),
    })?;
    Ok(ok)
}

#[cfg(test)]
mod tests;
