//! The transport over one TCP connection (Wi-Fi, or USB through `adb reverse`),
//! encrypted with Noise and ML-KEM together:
//!
//! ```text
//! Noise_XXpsk3_25519_AESGCM_BLAKE2s
//! ```
//!
//! * `XX`: mutual authentication; both long-term keys travel encrypted. The headset
//!   (the side that connects) is the initiator. The prologue is `prostir suite` and the
//!   suite's byte ([`SUITE`]).
//! * `psk3` with ML-KEM-768 ([`super::kem`]): the payload of the headset's first message
//!   is a new encapsulation key (1184 bytes), that of the PC's answer the ciphertext
//!   (1088 bytes), and the secret they share goes in as the pre-shared key before the
//!   third message, whose payload is empty. A payload of another length ends the
//!   handshake. The keys of the connection depend on the three Diffie-Hellman results
//!   and on the KEM's secret, so reading a recorded connection takes breaking both
//!   X25519 and ML-KEM, with a quantum computer as well. The long-term keys are
//!   encrypted before the secret is mixed in: someone who can break X25519 one day
//!   could learn from a recording which devices talked, never what they said.
//! * Every handshake message and every record goes as a 2-byte big-endian length, then
//!   that many bytes: a Noise message, or a record's ciphertext with its 16-byte tag.
//!   In the headset's first message the suite's byte comes first, then the Noise
//!   message (both inside the length). Nonces are counters, one per direction, from 0.
//! * Each direction changes its key (Noise `Rekey()`) after every [`REKEY_EVERY`] records
//!   of that direction: both ends count, nothing is sent for it (see `Count`).
//! * The headset sends the third message, and with it its long-term key, only to a PC
//!   its caller goes on with once the second message showed the PC's key; to any other
//!   it closes the connection there ([`KeyWithheld`]).
//! * Each side refuses a key of the other's, ephemeral or long-term, that is of low
//!   order ([`secure::low_order`]): no honest device sends one, and a Diffie-Hellman
//!   result with it is all zeros. The ephemeral key travels in the clear at the start
//!   of its message, so the PC checks it before any other work.
//!
//! Older builds (0.1, and development builds before this suite) speak the classic suite
//! (`Noise_XX_25519_AESGCM_BLAKE2s`, no prologue, empty payloads), whose first message is
//! always 32 bytes with no suite's byte. The PC finishes that handshake only to tell
//! the headset to update ([`LegacyLink`]). To a suite it does not know it answers an
//! empty frame (length 0) and closes. The headset never speaks the classic suite: a PC
//! that answers as one does (a second message of 96 bytes), or with an empty frame, is
//! older ([`OlderPc`]), and the headset tries nothing else.
//!
//! The socket belongs to the transport: the sender, the receiver and the [`Closer`]
//! each hold a handle to it. Each half keeps its buffers for the whole connection, so
//! sending or receiving a record allocates nothing.

use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use snow::{HandshakeState, StatelessTransportState};

use super::kem::{self, KeyPair};
use super::{
    Class, Closer, Link, LinkInfo, MAX_RECORD, PeerInfo, RecordReceiver, RecordSender, Via,
};
use crate::handshake::{self, First};
use crate::secure::{self, Identity};
use crate::{HostMsg, PROTOCOL_VERSION};

/// AES-GCM rather than ChaChaPoly: both CPUs have hardware AES (AES-NI, ARMv8 crypto),
/// while ChaCha20 and Poly1305 run in plain software on the headset.
pub(crate) const NOISE: &str = "Noise_XXpsk3_25519_AESGCM_BLAKE2s";
/// The suite's byte in front of the headset's first message.
pub const SUITE: u8 = 1;
/// The classic suite of older builds, which the PC speaks only to turn them away.
const LEGACY_NOISE: &str = "Noise_XX_25519_AESGCM_BLAKE2s";
/// The classic suite's first message: the headset's ephemeral key alone.
const LEGACY_FIRST: usize = 32;
/// The classic suite's second message: the PC's ephemeral key, its long-term key
/// encrypted (32 + 16) and the empty payload's tag.
const LEGACY_SECOND: usize = 96;
/// The hybrid suite's messages, without their 2-byte length: the suite's byte, the
/// ephemeral key and the encapsulation key encrypted (as Noise does in a `psk`
/// pattern, under a key anyone can derive from the ephemeral key, which travels in the
/// clear: the encapsulation key is readable by anyone, and only bound to the handshake
/// hash); the ephemeral key, the long-term key and the ciphertext encrypted (the
/// ciphertext is the confidential part); the long-term key and the empty payload
/// encrypted.
const FIRST: usize = 1 + 32 + kem::ENCAPSULATION_KEY + 16;
const SECOND: usize = 32 + 48 + kem::CIPHERTEXT + 16;
const THIRD: usize = 48 + 16;
/// The largest Noise message.
const MAX_NOISE: usize = 65535;
/// A write the network does not take within this ends the connection.
pub const WRITE_LIMIT: Duration = Duration::from_secs(5);
/// How many records of one direction go under one key: 2^20. Counted in AES blocks,
/// which is what the limit is about: a record holds at most 64 KiB, 2^12 blocks, so
/// one key encrypts at most 2^32 blocks, under the about 2^34.5 blocks TLS 1.3 allows
/// one AES-GCM key (2^24.5 records of 16 KiB). The end-to-end tests' build (feature
/// `rekey-often`) changes keys every 64 records, so that a short session crosses the
/// limit many times; it then cannot talk to any other build past its 64th record.
pub const REKEY_EVERY: u64 = if cfg!(feature = "rekey-often") {
    64
} else {
    1 << 20
};
// The protocol's number (PROTOCOL.md), and the one the app version's `r64` names.
#[cfg(not(feature = "rekey-often"))]
const _: () = assert!(REKEY_EVERY == 1 << 20);
#[cfg(feature = "rekey-often")]
const _: () = assert!(REKEY_EVERY == 64);

/// What goes into the handshake hash before the first message: `prostir suite` and
/// the suite's byte, so that a suite's byte changed on the way breaks the handshake.
fn prologue(suite: u8) -> [u8; 14] {
    let mut p = *b"prostir suite\0";
    p[13] = suite;
    p
}

/// Socket settings that need system calls this crate does not make (it has no unsafe
/// code): keepalive, `TCP_USER_TIMEOUT`, `TCP_NOTSENT_LOWAT`, pacing. Each app's
/// platform provides them; [`Plain`] makes none.
pub trait SocketOptions: Send + Sync {
    /// Once, on the connected socket, before the handshake.
    fn prepare(&self, stream: &TcpStream);

    /// Sends at most `bytes_per_sec` (0: no limit), spreading packets out evenly.
    fn set_pace(&self, stream: &TcpStream, bytes_per_sec: u64);

    /// The socket's latest delivery rate and round trip (`TCP_INFO`), if the system
    /// says.
    fn link_info(&self, _stream: &TcpStream) -> Option<LinkInfo> {
        None
    }
}

/// No settings beyond what the transport makes itself (`TCP_NODELAY`, timeouts).
pub struct Plain;

impl SocketOptions for Plain {
    fn prepare(&self, _stream: &TcpStream) {}

    fn set_pace(&self, _stream: &TcpStream, _bytes_per_sec: u64) {}
}

/// Opens Noise-encrypted links over TCP.
pub struct NoiseTcp;

impl NoiseTcp {
    /// The headset's side: `stream` is connected to the PC. The handshake waits as
    /// long as the stream's read timeout allows. A PC of an older suite gives an error
    /// [`OlderPc::is`] knows.
    ///
    /// The PC's message shows its key before the headset's last message shows the
    /// headset's own: `go_on` is asked with the PC's key then, and on `false` the
    /// connection closes with nothing more sent, giving an error [`KeyWithheld::pc_of`]
    /// knows. So a PC the headset neither trusts nor pairs with never learns the key
    /// that would tell this headset apart on any network.
    pub fn connect(
        stream: TcpStream,
        identity: &Identity,
        options: Arc<dyn SocketOptions>,
        go_on: impl FnOnce(&[u8; 32]) -> bool,
    ) -> io::Result<Link> {
        connect_with(
            stream,
            identity,
            options,
            REKEY_EVERY,
            &Chance::default(),
            go_on,
        )
    }

    /// The PC's side: `stream` is a connection it accepted.
    pub fn accept(
        stream: TcpStream,
        identity: &Identity,
        options: Arc<dyn SocketOptions>,
    ) -> io::Result<Accepted> {
        accept_with(stream, identity, options, REKEY_EVERY, &Chance::default())
    }
}

/// A connection the PC accepted.
pub enum Accepted {
    /// The suite of this build: the link, for the versions, pairing and the session.
    Link(Link),
    /// A headset of the classic suite.
    Legacy(LegacyLink),
}

/// A headset of the classic suite (0.1, or a development build from before the hybrid
/// one): the PC finished its handshake only to say which side to update. It is never
/// welcomed, never paired and opens no session, whatever its key: all it can do is
/// [`refuse`](Self::refuse).
pub struct LegacyLink(Link);

impl LegacyLink {
    /// Reads what the headset says first, answers with `Error` (the text `say` makes of
    /// what it said) and `Incompatible` (this PC's protocol and its app version `app`),
    /// in the bytes every version reads, and closes the connection once the headset
    /// had a moment to read them. What the headset said.
    pub fn refuse(mut self, app: &str, say: impl FnOnce(&First) -> String) -> io::Result<First> {
        let link = &mut self.0;
        let first = handshake::read_first(&mut *link.receiver)?;
        let error = HostMsg::Error { text: say(&first) };
        handshake::send_from_pc(&mut *link.sender, &error)?;
        let answer = HostMsg::Incompatible {
            protocol: PROTOCOL_VERSION,
            app: app.into(),
        };
        handshake::send_from_pc(&mut *link.sender, &answer)?;
        link.close_gently();
        Ok(first)
    }
}

/// The PC answered the headset's first message as a PC of an older suite does (the
/// classic suite's second message, or an empty frame for a suite it does not know):
/// the error [`NoiseTcp::connect`] gives then. Only an update of Prostir on the PC
/// helps.
#[derive(Debug)]
pub struct OlderPc;

impl OlderPc {
    /// Whether `e` is this.
    pub fn is(e: &io::Error) -> bool {
        e.get_ref()
            .is_some_and(<dyn std::error::Error + Send + Sync>::is::<Self>)
    }
}

impl std::fmt::Display for OlderPc {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the PC answered with an older handshake: Prostir on the PC needs an update")
    }
}

impl std::error::Error for OlderPc {}

/// The headset closed the connection after the PC's message, before its own last one,
/// which carries its key: `go_on` of [`NoiseTcp::connect`] said no to the PC's key.
#[derive(Debug)]
pub struct KeyWithheld {
    /// The PC's key, from its message.
    pub pc: [u8; 32],
}

impl KeyWithheld {
    /// The PC's key, when `e` is this.
    pub fn pc_of(e: &io::Error) -> Option<[u8; 32]> {
        e.get_ref()
            .and_then(|e| e.downcast_ref::<Self>())
            .map(|w| w.pc)
    }
}

impl std::fmt::Display for KeyWithheld {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("closed before this headset's key went to a PC it does not go on with")
    }
}

impl std::error::Error for KeyWithheld {}

/// The PC's side of [`KeyWithheld`]: the headset closed or reset the connection after
/// the PC's message, before its last one. A headset that neither trusts this PC nor
/// pairs with it does so (a USB dial meant for another PC, a last address this PC
/// holds now, a pick in the menu): an ordinary end, not a fault.
#[derive(Debug)]
pub struct HungUpBeforeKey;

impl HungUpBeforeKey {
    /// Whether `e` is this.
    pub fn is(e: &io::Error) -> bool {
        e.get_ref()
            .is_some_and(<dyn std::error::Error + Send + Sync>::is::<Self>)
    }
}

impl std::fmt::Display for HungUpBeforeKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the headset closed the connection before the handshake's last message")
    }
}

impl std::error::Error for HungUpBeforeKey {}

/// What a handshake draws at random, unless tests pin it. Only the unit tests of this
/// crate can: outside them it has nothing in it, so no build that ships can pin a
/// handshake's randomness, not even by mistake.
#[derive(Default)]
struct Chance {
    /// The Noise ephemeral key's private half.
    #[cfg(test)]
    ephemeral: Option<[u8; 32]>,
    /// The headset's ML-KEM key pair's seed.
    #[cfg(test)]
    kem_seed: Option<[u8; 64]>,
    /// The PC's encapsulation's randomness.
    #[cfg(test)]
    encaps: Option<[u8; 32]>,
}

impl Chance {
    /// `builder`, its ephemeral key pinned if a test pins it.
    fn ephemeral<'b>(&'b self, builder: snow::Builder<'b>) -> snow::Builder<'b> {
        #[cfg(test)]
        if let Some(e) = &self.ephemeral {
            return builder.fixed_ephemeral_key_for_testing_only(e);
        }
        builder
    }

    /// The headset's ML-KEM key pair: new, unless a test pins its seed.
    fn key_pair(&self) -> io::Result<KeyPair> {
        #[cfg(test)]
        if let Some(seed) = &self.kem_seed {
            return Ok(KeyPair::from_seed(seed));
        }
        KeyPair::generate()
    }

    /// The PC's encapsulation to `key`, its randomness new unless a test pins it.
    fn encapsulate(&self, key: &[u8]) -> io::Result<([u8; kem::CIPHERTEXT], kem::Secret)> {
        #[cfg(test)]
        if let Some(coin) = &self.encaps {
            return kem::encapsulate_with(key, coin);
        }
        kem::encapsulate(key)
    }
}

/// An error when the other side's X25519 key `key` (its ephemeral one, from the start
/// of its message, or its long-term one), `what`, is of low order: see the module.
fn refuse_low_order(key: &[u8], what: &str) -> io::Result<()> {
    let key: &[u8; 32] = key
        .get(..32)
        .and_then(|k| k.try_into().ok())
        .ok_or_else(|| err(format!("{what} is missing")))?;
    if secure::low_order(key) {
        return Err(err(format!(
            "{what} is of low order: a key exchange with it gives no secret"
        )));
    }
    Ok(())
}

fn err(e: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, e.to_string())
}

/// A socket timeout reads as `WouldBlock` on Unix: say what it is.
fn timeouts(e: io::Error) -> io::Error {
    match e.kind() {
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut => io::Error::new(
            io::ErrorKind::TimedOut,
            "nothing came from the other side in time",
        ),
        _ => e,
    }
}

/// The socket set up for the handshake, and how the peer is reached.
fn prepare(stream: &TcpStream, options: &dyn SocketOptions) -> io::Result<Via> {
    stream.set_nodelay(true)?;
    stream.set_write_timeout(Some(WRITE_LIMIT))?;
    options.prepare(stream);
    Ok(match stream.peer_addr()?.ip().is_loopback() {
        true => Via::Usb,
        false => Via::Network,
    })
}

/// One handshake message, its length in front, in one write.
fn send_frame(mut s: &TcpStream, message: &[u8]) -> io::Result<()> {
    let len = u16::try_from(message.len()).map_err(err)?;
    let mut frame = Vec::with_capacity(2 + message.len());
    frame.extend_from_slice(&len.to_be_bytes());
    frame.extend_from_slice(message);
    s.write_all(&frame).map_err(timeouts)
}

/// One handshake message into `buf`: its length.
fn read_frame(mut s: &TcpStream, buf: &mut [u8]) -> io::Result<usize> {
    let mut len = [0u8; 2];
    s.read_exact(&mut len).map_err(timeouts)?;
    let len = usize::from(u16::from_be_bytes(len));
    s.read_exact(first_mut(buf, len)?).map_err(timeouts)?;
    Ok(len)
}

/// The first `len` bytes of a handshake buffer: an error where it is shorter (it never
/// is: each holds the largest Noise message).
fn first(buf: &[u8], len: usize) -> io::Result<&[u8]> {
    buf.get(..len)
        .ok_or_else(|| err(format!("a handshake message of {len} bytes")))
}

/// The same as [`first`], to write into.
fn first_mut(buf: &mut [u8], len: usize) -> io::Result<&mut [u8]> {
    buf.get_mut(..len)
        .ok_or_else(|| err(format!("a handshake message of {len} bytes")))
}

/// The suite's handshake state, before its first message.
fn hybrid(identity: &Identity, initiator: bool, chance: &Chance) -> io::Result<HandshakeState> {
    let prologue = prologue(SUITE);
    let builder = snow::Builder::new(NOISE.parse().map_err(err)?)
        .local_private_key(&identity.private)
        .map_err(err)?
        .prologue(&prologue)
        .map_err(err)?;
    let builder = chance.ephemeral(builder);
    match initiator {
        true => builder.build_initiator(),
        false => builder.build_responder(),
    }
    .map_err(err)
}

/// The headset's side, with keys that change every `every` records (tests set a small
/// number) and what it draws pinned by `chance` (in tests); `go_on` as in
/// [`NoiseTcp::connect`].
fn connect_with(
    stream: TcpStream,
    identity: &Identity,
    options: Arc<dyn SocketOptions>,
    every: u64,
    chance: &Chance,
    go_on: impl FnOnce(&[u8; 32]) -> bool,
) -> io::Result<Link> {
    let began = Instant::now();
    let via = prepare(&stream, &*options)?;
    let mut hs = hybrid(identity, true, chance)?;
    let kem = chance.key_pair()?;
    let mut buf = vec![0u8; MAX_NOISE];
    let mut payload = vec![0u8; MAX_NOISE];
    // -> suite, e, payload(ek)
    let (suite, noise) = buf
        .split_first_mut()
        .ok_or_else(|| err("no handshake buffer"))?;
    *suite = SUITE;
    let n = hs
        .write_message(kem.encapsulation_key(), noise)
        .map_err(err)?;
    send_frame(&stream, first(&buf, 1 + n)?)?;
    // <- e, ee, s, es, payload(ct)
    let len = read_frame(&stream, &mut buf)?;
    if len == LEGACY_SECOND || len == 0 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, OlderPc));
    }
    if len != SECOND {
        return Err(err(format!(
            "the PC's handshake message is {len} bytes, not {SECOND}"
        )));
    }
    refuse_low_order(first(&buf, len)?, "the PC's ephemeral key")?;
    let n = hs
        .read_message(first(&buf, len)?, &mut payload)
        .map_err(err)?;
    if n != kem::CIPHERTEXT {
        return Err(err(format!(
            "the PC's handshake carried {n} bytes, not a ciphertext"
        )));
    }
    // The PC's key is known now, and proved by its message: the headset's own goes in
    // the next one, only to a PC the caller goes on with.
    let pc: [u8; 32] = hs
        .get_remote_static()
        .and_then(|k| k.try_into().ok())
        .ok_or_else(|| err("the PC sent no static key"))?;
    refuse_low_order(&pc, "the PC's long-term key")?;
    if !go_on(&pc) {
        let _ = stream.shutdown(Shutdown::Both);
        return Err(io::Error::other(KeyWithheld { pc }));
    }
    let secret = kem.decapsulate(first(&payload, n)?)?;
    hs.set_psk(3, secret.bytes()).map_err(err)?;
    drop(secret);
    // -> s, se, psk, payload()
    let n = hs.write_message(&[], &mut buf).map_err(err)?;
    send_frame(&stream, first(&buf, n)?)?;
    let link = transport(stream, hs, options, via, every)?;
    log::info!(
        "handshake with the PC (X25519 and ML-KEM-768): {:.1} ms",
        began.elapsed().as_secs_f64() * 1000.0
    );
    Ok(link)
}

/// The PC's side, as [`connect_with`].
fn accept_with(
    stream: TcpStream,
    identity: &Identity,
    options: Arc<dyn SocketOptions>,
    every: u64,
    chance: &Chance,
) -> io::Result<Accepted> {
    let began = Instant::now();
    let via = prepare(&stream, &*options)?;
    let mut buf = vec![0u8; MAX_NOISE];
    let mut payload = vec![0u8; MAX_NOISE];
    let len = read_frame(&stream, &mut buf)?;
    if len == LEGACY_FIRST {
        let hs = legacy(&stream, identity, first(&buf, len)?)?;
        let link = transport(stream, hs, options, via, every)?;
        return Ok(Accepted::Legacy(LegacyLink(link)));
    }
    let message = match first(&buf, len)?.split_first() {
        Some((&SUITE, message)) => message,
        other => {
            // An empty frame: a newer headset reads it as "update the PC".
            let _ = send_frame(&stream, &[]);
            let _ = stream.shutdown(Shutdown::Both);
            return Err(err(match other {
                Some((suite, _)) => {
                    format!("the headset speaks handshake suite {suite}, unknown here")
                }
                None => "the headset's first handshake message is empty".into(),
            }));
        }
    };
    if len != FIRST {
        return Err(err(format!(
            "the headset's handshake message is {len} bytes, not {FIRST}"
        )));
    }
    // Before the work a first message costs (ML-KEM, X25519): this one is cheap.
    refuse_low_order(message, "the headset's ephemeral key")?;
    let mut hs = hybrid(identity, false, chance)?;
    // -> suite, e, payload(ek)
    let n = hs.read_message(message, &mut payload).map_err(err)?;
    if n != kem::ENCAPSULATION_KEY {
        return Err(err(format!(
            "the headset's handshake carried {n} bytes, not an ML-KEM key"
        )));
    }
    let key = first(&payload, n)?;
    let (ciphertext, secret) = chance.encapsulate(key)?;
    hs.set_psk(3, secret.bytes()).map_err(err)?;
    drop(secret);
    // <- e, ee, s, es, payload(ct)
    let n = hs.write_message(&ciphertext, &mut buf).map_err(err)?;
    send_frame(&stream, first(&buf, n)?)?;
    // -> s, se, psk, payload()
    let len = read_frame(&stream, &mut buf).map_err(|e| match e.kind() {
        // What a headset does after the PC's message when it neither trusts this PC
        // nor pairs with it: told apart, so the PC logs it as the ordinary end it is.
        kind @ (io::ErrorKind::UnexpectedEof
        | io::ErrorKind::ConnectionReset
        | io::ErrorKind::ConnectionAborted) => io::Error::new(kind, HungUpBeforeKey),
        _ => e,
    })?;
    let read = match len {
        THIRD => hs.read_message(first(&buf, len)?, &mut payload).ok(),
        _ => None,
    };
    if read != Some(0) {
        return Err(err(format!(
            "the headset's last handshake message does not read: {len} bytes (the suite's \
             are {THIRD}), a tag that does not authenticate, or a payload"
        )));
    }
    let link = transport(stream, hs, options, via, every)?;
    log::debug!(
        "handshake with a headset (X25519 and ML-KEM-768): {:.1} ms",
        began.elapsed().as_secs_f64() * 1000.0
    );
    Ok(Accepted::Link(link))
}

/// The classic suite's handshake as the PC, `first` being the headset's first message.
fn legacy(stream: &TcpStream, identity: &Identity, first: &[u8]) -> io::Result<HandshakeState> {
    let mut hs = snow::Builder::new(LEGACY_NOISE.parse().map_err(err)?)
        .local_private_key(&identity.private)
        .map_err(err)?
        .build_responder()
        .map_err(err)?;
    let mut buf = vec![0u8; MAX_NOISE];
    let mut payload = vec![0u8; MAX_NOISE];
    // XX: -> e ; <- e, ee, s, es ; -> s, se
    hs.read_message(first, &mut payload).map_err(err)?;
    let n = hs.write_message(&[], &mut buf).map_err(err)?;
    send_frame(stream, self::first(&buf, n)?)?;
    let len = read_frame(stream, &mut buf)?;
    hs.read_message(self::first(&buf, len)?, &mut payload)
        .map_err(err)?;
    Ok(hs)
}

/// The link once the handshake `hs` is done.
fn transport(
    stream: TcpStream,
    hs: HandshakeState,
    options: Arc<dyn SocketOptions>,
    via: Via,
    every: u64,
) -> io::Result<Link> {
    let key: [u8; 32] = hs
        .get_remote_static()
        .and_then(|k| k.try_into().ok())
        .ok_or_else(|| err("peer sent no static key"))?;
    refuse_low_order(&key, "the other side's long-term key")?;
    let binding = hs.get_handshake_hash().to_vec();
    let keys: Keys = Arc::new(RwLock::new(
        hs.into_stateless_transport_mode().map_err(err)?,
    ));
    let closer = {
        let stream = stream.try_clone()?;
        Closer::new(move || {
            let _ = stream.shutdown(Shutdown::Both);
        })
    };
    Ok(Link {
        sender: Box::new(TcpSender {
            stream: stream.try_clone()?,
            seal: Seal {
                keys: Arc::clone(&keys),
                count: Count::new(every),
            },
            plain: vec![0; MAX_RECORD].into_boxed_slice(),
            record: vec![0; 2 + MAX_NOISE].into_boxed_slice(),
            options,
            pace: 0,
        }),
        receiver: Box::new(TcpReceiver {
            stream,
            open: Open {
                keys,
                count: Count::new(every),
            },
            record: vec![0; 2 + MAX_NOISE].into_boxed_slice(),
            got: 0,
            plain: vec![0; MAX_NOISE].into_boxed_slice(),
        }),
        closer,
        peer: PeerInfo { key, binding, via },
    })
}

/// Both directions' keys of one connection (Noise's transport state), shared by the
/// two halves; each uses only its own direction's key. `snow` changes a key only
/// through the whole state, so a key change takes the lock for writing: once in
/// [`REKEY_EVERY`] records, never across a read or a write of the socket.
type Keys = Arc<RwLock<StatelessTransportState>>;

/// One direction's records, counted the same way at both ends: the count is the nonce
/// of the next record, from 0 and never reset (Noise's `Rekey()` leaves the nonce as it
/// is).
///
/// The rule at the limit: record `n` goes under key `k(n / every)` (rounded down),
/// where `k(0)` is the handshake's key and `k(i + 1) = REKEY(k(i))`. So records
/// `0 ..= every - 1` use `k(0)` and record `every` is the first under `k(1)`. The key
/// changes right after record `i * every - 1` (for each `i` from 1) is counted, before
/// the next one is sealed or opened: the count then reached `i * every`. Only a record
/// that was sealed, or that opened (authenticated), is counted: one that fails to open
/// changes neither the count nor the key, and every later record then fails as well,
/// so the connection ends.
struct Count {
    next: u64,
    every: u64,
}

impl Count {
    fn new(every: u64) -> Self {
        Self { next: 0, every }
    }

    /// Counts the record numbered `self.next`; whether the key changes now.
    fn advance(&mut self) -> bool {
        self.next += 1;
        self.next.is_multiple_of(self.every)
    }
}

fn poisoned<T>(_: T) -> io::Error {
    err("the connection's keys are unusable")
}

/// Encrypts this side's records.
struct Seal {
    keys: Keys,
    count: Count,
}

impl Seal {
    /// `plain` encrypted into `out`; its length.
    fn seal(&mut self, plain: &[u8], out: &mut [u8]) -> io::Result<usize> {
        let n = self
            .keys
            .read()
            .map_err(poisoned)?
            .write_message(self.count.next, plain, out)
            .map_err(err)?;
        if self.count.advance() {
            self.keys.write().map_err(poisoned)?.rekey_outgoing();
        }
        Ok(n)
    }
}

/// Decrypts the peer's records.
struct Open {
    keys: Keys,
    count: Count,
}

impl Open {
    /// `record` decrypted into `out`; its length. An error when it does not
    /// authenticate (tampered, out of order, or under another key).
    fn open(&mut self, record: &[u8], out: &mut [u8]) -> io::Result<usize> {
        let n = self
            .keys
            .read()
            .map_err(poisoned)?
            .read_message(self.count.next, record, out)
            .map_err(|_| err("decryption failed (tampered or out-of-order data)"))?;
        if self.count.advance() {
            self.keys.write().map_err(poisoned)?.rekey_incoming();
        }
        Ok(n)
    }
}

struct TcpSender {
    stream: TcpStream,
    seal: Seal,
    /// The record before encryption.
    plain: Box<[u8]>,
    /// Its length and ciphertext, as they go on the wire.
    record: Box<[u8]>,
    options: Arc<dyn SocketOptions>,
    pace: u64,
}

impl RecordSender for TcpSender {
    /// One stream for every lane, in the order sent: lane and class change nothing.
    fn send(&mut self, _lane: u8, _class: Class, parts: &[&[u8]]) -> io::Result<()> {
        let len: usize = parts.iter().map(|p| p.len()).sum();
        if len > MAX_RECORD {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "record too large",
            ));
        }
        let too_large = || io::Error::new(io::ErrorKind::InvalidInput, "record too large");
        let mut at = 0;
        for p in parts {
            self.plain
                .get_mut(at..at + p.len())
                .ok_or_else(too_large)?
                .copy_from_slice(p);
            at += p.len();
        }
        let plain = self.plain.get(..len).ok_or_else(too_large)?;
        let [l0, l1, sealed @ ..] = &mut *self.record else {
            return Err(too_large());
        };
        let n = self.seal.seal(plain, sealed)?;
        [*l0, *l1] = u16::try_from(n).map_err(|_| too_large())?.to_be_bytes();
        // One write: length and ciphertext leave together.
        (&self.stream)
            .write_all(self.record.get(..2 + n).ok_or_else(too_large)?)
            .map_err(timeouts)
    }

    fn finish(&mut self) -> io::Result<()> {
        self.stream.shutdown(Shutdown::Write)
    }

    fn set_pace(&mut self, bytes_per_sec: u64) {
        if bytes_per_sec != self.pace {
            self.pace = bytes_per_sec;
            self.options.set_pace(&self.stream, bytes_per_sec);
        }
    }

    fn link_info(&mut self) -> Option<LinkInfo> {
        self.options.link_info(&self.stream)
    }
}

struct TcpReceiver {
    stream: TcpStream,
    open: Open,
    /// The record coming in: its length, then its ciphertext.
    record: Box<[u8]>,
    /// How much of it came so far: a read that times out goes on where it stopped.
    got: usize,
    plain: Box<[u8]>,
}

impl TcpReceiver {
    /// Reads until `self.record[..want]` is there.
    fn fill(&mut self, want: usize) -> io::Result<()> {
        while self.got < want {
            let into = self
                .record
                .get_mut(self.got..want)
                .ok_or_else(|| err("a record longer than its buffer"))?;
            match (&self.stream).read(into) {
                Ok(0) if self.got == 0 => {
                    // A clean end between records is a normal close.
                    return Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "the other side closed the connection",
                    ));
                }
                Ok(0) => return Err(err("the connection closed in the middle of a record")),
                Ok(n) => self.got += n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(timeouts(e)),
            }
        }
        Ok(())
    }
}

impl RecordReceiver for TcpReceiver {
    fn recv(&mut self) -> io::Result<&[u8]> {
        self.fill(2)?;
        let [l0, l1, ..] = *self.record else {
            return Err(err("no buffer for a record"));
        };
        let len = 2 + usize::from(u16::from_be_bytes([l0, l1]));
        self.fill(len)?;
        self.got = 0;
        let sealed = self
            .record
            .get(2..len)
            .ok_or_else(|| err("a record longer than its buffer"))?;
        let n = self.open.open(sealed, &mut self.plain)?;
        self.plain
            .get(..n)
            .ok_or_else(|| err("a record longer than its buffer"))
    }

    fn set_idle_limit(&mut self, idle: Option<Duration>) {
        // Zero means "for ever" to the socket, and is no limit anyone means.
        let idle = idle.map(|d| d.max(Duration::from_millis(1)));
        let _ = self.stream.set_read_timeout(idle);
    }
}

#[cfg(test)]
pub(crate) mod suite_tests;

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::net::TcpListener;

    fn identity(_tag: &str) -> Identity {
        Identity::generate().unwrap()
    }

    /// A headset's link and a PC's, connected over loopback.
    fn linked(tag: &str) -> (Link, Link, [u8; 32], [u8; 32]) {
        let (headset, pc) = (identity(&format!("{tag}-h")), identity(&format!("{tag}-p")));
        let keys = (headset.public, pc.public);
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let h = std::thread::spawn(move || {
            NoiseTcp::connect(
                TcpStream::connect(addr).unwrap(),
                &headset,
                Arc::new(Plain),
                |_| true,
            )
            .unwrap()
        });
        let (s, _) = l.accept().unwrap();
        let pc_link = hybrid_link(NoiseTcp::accept(s, &pc, Arc::new(Plain)).unwrap());
        (h.join().unwrap(), pc_link, keys.0, keys.1)
    }

    /// The link of a connection in this build's suite.
    pub(super) fn hybrid_link(accepted: Accepted) -> Link {
        match accepted {
            Accepted::Link(link) => link,
            Accepted::Legacy(_) => panic!("the classic suite"),
        }
    }

    /// The headset's side, its keys changing every `every` records.
    fn connect_every(s: TcpStream, id: &Identity, every: u64) -> io::Result<Link> {
        connect_with(s, id, Arc::new(Plain), every, &Chance::default(), |_| true)
    }

    /// The PC's side, as [`connect_every`].
    fn accept_every(s: TcpStream, id: &Identity, every: u64) -> io::Result<Link> {
        accept_with(s, id, Arc::new(Plain), every, &Chance::default()).map(hybrid_link)
    }

    /// Both directions' keys of one connection, from a Noise handshake in memory: the
    /// headset's (the initiator's) and the PC's.
    fn handshake() -> (Keys, Keys) {
        let params: snow::params::NoiseParams = NOISE.parse().unwrap();
        let builder = || snow::Builder::new(params.clone());
        let (hk, pk) = (
            builder().generate_keypair().unwrap(),
            builder().generate_keypair().unwrap(),
        );
        let psk = [3u8; 32];
        let mut h = builder()
            .local_private_key(&hk.private)
            .unwrap()
            .psk(3, &psk)
            .unwrap()
            .build_initiator()
            .unwrap();
        let mut p = builder()
            .local_private_key(&pk.private)
            .unwrap()
            .psk(3, &psk)
            .unwrap()
            .build_responder()
            .unwrap();
        let (mut buf, mut payload) = (vec![0u8; MAX_NOISE], vec![0u8; MAX_NOISE]);
        for step in 0..3 {
            let (from, to) = if step % 2 == 0 {
                (&mut h, &mut p)
            } else {
                (&mut p, &mut h)
            };
            let n = from.write_message(&[], &mut buf).unwrap();
            to.read_message(&buf[..n], &mut payload).unwrap();
        }
        let keys = |hs: HandshakeState| -> Keys {
            Arc::new(RwLock::new(hs.into_stateless_transport_mode().unwrap()))
        };
        (keys(h), keys(p))
    }

    /// The two ends of one direction, both at record `next`, changing keys every
    /// `seal_every` and `open_every` records: from the headset to the PC, or back.
    fn direction(from_headset: bool, next: u64, seal_every: u64, open_every: u64) -> (Seal, Open) {
        let (headset, pc) = handshake();
        let (from, to) = if from_headset {
            (headset, pc)
        } else {
            (pc, headset)
        };
        let seal = Seal {
            keys: from,
            count: Count {
                next,
                every: seal_every,
            },
        };
        let open = Open {
            keys: to,
            count: Count {
                next,
                every: open_every,
            },
        };
        (seal, open)
    }

    /// Opens `records` at the receiving end, the first of them numbered `first` and
    /// under `key`, with the key changing as in a connection: what each holds, or the
    /// error of the first that does not open. For the frozen samples a reader must
    /// refuse (`tests::invalid`), which pin a record's bytes.
    pub(crate) fn open_records(
        key: &[u8; 32],
        first: u64,
        records: &[Vec<u8>],
    ) -> io::Result<Vec<Vec<u8>>> {
        let (_, mut open) = direction(true, first, REKEY_EVERY, REKEY_EVERY);
        open.keys
            .write()
            .unwrap()
            .rekey_manually(Some(key), Some(key));
        let mut plain = vec![0u8; usize::from(u16::MAX)];
        records
            .iter()
            .map(|record| {
                let len = open.open(record, &mut plain)?;
                Ok(plain[..len].to_vec())
            })
            .collect()
    }

    /// Seals record `n` (its number as its content) and opens it at the other end.
    fn pass(seal: &mut Seal, open: &mut Open, n: u64) -> io::Result<()> {
        assert_eq!((seal.count.next, open.count.next), (n, n));
        let mut record = [0u8; 8 + 16];
        let len = seal.seal(&n.to_le_bytes(), &mut record).unwrap();
        let mut plain = [0u8; 8 + 16];
        let got = open.open(&record[..len], &mut plain)?;
        assert_eq!(plain[..got], n.to_le_bytes(), "record {n}");
        Ok(())
    }

    /// Records just before the limit, at it and after it go through, in both
    /// directions; with a small limit, across it several times. Starting two records
    /// before the limit is the same as having sent the records before: the key is
    /// still the handshake's, and the count is the nonce.
    #[test]
    fn records_around_the_limit_in_both_directions() {
        for every in [3, REKEY_EVERY] {
            for from_headset in [true, false] {
                let start = every - 2;
                let (mut seal, mut open) = direction(from_headset, start, every, every);
                for n in start..=3 * every + 1 {
                    pass(&mut seal, &mut open, n).unwrap();
                    if every == REKEY_EVERY && n == every + 2 {
                        break;
                    }
                }
            }
        }
    }

    /// Each end changes its key right after record `REKEY_EVERY - 1`, not a record
    /// sooner or later: against an end that never changes its key, records up to
    /// `REKEY_EVERY - 1` open, and record `REKEY_EVERY` does not. A record that does
    /// not open is not counted, so nothing after it opens either.
    #[test]
    fn each_end_changes_its_key_exactly_at_the_limit() {
        let (e, never) = (REKEY_EVERY, u64::MAX);
        for from_headset in [true, false] {
            for (seal_every, open_every) in [(e, never), (never, e)] {
                let (mut seal, mut open) = direction(from_headset, e - 2, seal_every, open_every);
                pass(&mut seal, &mut open, e - 2).unwrap();
                pass(&mut seal, &mut open, e - 1).unwrap();
                let wrong = pass(&mut seal, &mut open, e).unwrap_err();
                assert_eq!(wrong.kind(), io::ErrorKind::InvalidData);
                assert_eq!(open.count.next, e, "not counted");
                seal.count.next = e + 1;
                let mut record = [0u8; 8 + 16];
                let len = seal.seal(b"next one", &mut record).unwrap();
                let mut plain = [0u8; 8 + 16];
                assert!(open.open(&record[..len], &mut plain).is_err());
            }
        }
    }

    /// AES-256-GCM as Noise uses it, without `snow`: the nonce is 32 zero bits, then
    /// the 64-bit counter big-endian; no associated data. `data` is sealed in place,
    /// its tag after it.
    pub(super) fn aes_gcm(key: &[u8; 32], nonce: u64, data: &mut Vec<u8>) {
        use aes_gcm::aead::{AeadInOut, KeyInit};
        let mut n = [0u8; 12];
        n[4..].copy_from_slice(&nonce.to_be_bytes());
        let cipher = aes_gcm::Aes256Gcm::new(key.into());
        let tag = cipher
            .encrypt_inout_detached(&n.into(), &[], data.as_mut_slice().into())
            .unwrap();
        data.extend_from_slice(&tag);
    }

    /// `REKEY` of 32 bytes of 7 (`the_key_change_is_noises_rekey`).
    pub(crate) const REKEY_OF_7: &str =
        "f590782fc76a17d3847d154b6418cbf8a061f73ed7fd25db47b2e9b0cfb4b7c3";

    /// Noise's `REKEY(k)` (specification, section 4.2): the first 32 bytes of 32 zero
    /// bytes encrypted under `k` with nonce 2^64-1.
    fn next_key(key: &[u8; 32]) -> [u8; 32] {
        let mut data = vec![0u8; 32];
        aes_gcm(key, u64::MAX, &mut data);
        data[..32].try_into().unwrap()
    }

    /// Records `REKEY_EVERY - 1` and `REKEY_EVERY` as the specification makes them,
    /// with the key changed apart from `snow`, open at our end and are what our end
    /// seals, in both directions. Both directions start from one known key (set over
    /// the handshake's), so the changed key is a known answer too.
    #[test]
    fn the_key_change_is_noises_rekey() {
        let k0 = [7u8; 32];
        let k1 = next_key(&k0);
        assert_eq!(
            secure::to_hex(&k1),
            REKEY_OF_7,
            "REKEY of 32 bytes of 7 (as OpenSSL computes it too)"
        );
        let e = REKEY_EVERY;
        for from_headset in [true, false] {
            let (mut seal, mut open) = direction(from_headset, e - 1, e, e);
            for keys in [&seal.keys, &open.keys] {
                keys.write().unwrap().rekey_manually(Some(&k0), Some(&k0));
            }
            for (n, key) in [(e - 1, &k0), (e, &k1)] {
                let mut theirs = format!("record {n}").into_bytes();
                aes_gcm(key, n, &mut theirs);
                let mut ours = [0u8; 64];
                let len = seal
                    .seal(format!("record {n}").as_bytes(), &mut ours)
                    .unwrap();
                assert_eq!(ours[..len], theirs, "record {n} sealed");
                let mut plain = [0u8; 64];
                let len = open.open(&theirs, &mut plain).unwrap();
                assert_eq!(plain[..len], *format!("record {n}").as_bytes());
            }
        }
    }

    /// A headset that does not go on with the PC's key closes the connection after the
    /// PC's message: the PC never gets the third message, which carries the headset's
    /// key, and says so; the headset was asked about the PC's key and learns it.
    #[test]
    fn a_headset_that_does_not_go_on_sends_no_key() {
        let (headset, pc) = (identity("withheld-h"), identity("withheld-p"));
        let pc_key = pc.public;
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let h = std::thread::spawn(move || {
            let s = TcpStream::connect(addr).unwrap();
            let mut asked = None;
            let e = NoiseTcp::connect(s, &headset, Arc::new(Plain), |k| {
                asked = Some(*k);
                false
            })
            .err()
            .expect("no link with a PC it does not go on with");
            (asked, KeyWithheld::pc_of(&e))
        });
        let (s, _) = l.accept().unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let Err(e) = NoiseTcp::accept(s, &pc, Arc::new(Plain)) else {
            panic!("the headset's last message came");
        };
        assert_eq!(e.kind(), io::ErrorKind::UnexpectedEof, "{e}");
        assert!(HungUpBeforeKey::is(&e), "{e}");
        assert_eq!(h.join().unwrap(), (Some(pc_key), Some(pc_key)));
    }

    /// A link whose keys change every 3 records carries records both ways across many
    /// changes, records of any size and empty ones alike.
    #[test]
    fn a_link_goes_on_across_key_changes() {
        let (headset, pc) = (identity("often-h"), identity("often-p"));
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let h = std::thread::spawn(move || {
            let s = TcpStream::connect(addr).unwrap();
            connect_every(s, &headset, 3).unwrap()
        });
        let (s, _) = l.accept().unwrap();
        let mut p = accept_every(s, &pc, 3).unwrap();
        let mut h = h.join().unwrap();
        let big: Vec<u8> = (0..MAX_RECORD).map(|i| (i % 251) as u8).collect();
        for n in 0..20usize {
            let record = &big[..(n * 997) % 3000];
            h.sender.send(0, Class::Reliable, &[record]).unwrap();
            assert_eq!(p.receiver.recv().unwrap(), record);
            // The PC sends twice as many: the two directions cross their limits at
            // different times.
            for _ in 0..2 {
                p.sender.send(0, Class::Reliable, &[&big[n..]]).unwrap();
                assert_eq!(h.receiver.recv().unwrap(), &big[n..]);
            }
        }
    }

    /// A record changed on the way after the keys changed twice does not open, and the
    /// connection is over: nothing after it opens either.
    #[test]
    fn a_tampered_record_after_a_key_change_ends_the_connection() {
        const EVERY: u64 = 4;
        // The record changed: the second under the third key.
        const TAMPERED: usize = 2 * EVERY as usize + 1;
        let (headset, pc) = (identity("tamper-h"), identity("tamper-p"));
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let relay = TcpListener::bind("127.0.0.1:0").unwrap();
        let (pc_addr, relay_addr) = (l.local_addr().unwrap(), relay.local_addr().unwrap());
        // Between the two: passes everything on, but flips a bit of one record from
        // the headset (counted after its two handshake messages).
        std::thread::spawn(move || {
            let (mut from, _) = relay.accept().unwrap();
            let mut to = TcpStream::connect(pc_addr).unwrap();
            let back = (from.try_clone().unwrap(), to.try_clone().unwrap());
            std::thread::spawn(move || {
                let (mut from, mut to) = (back.1, back.0);
                let _ = io::copy(&mut from, &mut to);
            });
            let mut buf = vec![0u8; MAX_NOISE];
            for frame in 0.. {
                let mut len = [0u8; 2];
                if from.read_exact(&mut len).is_err() {
                    return;
                }
                let n = usize::from(u16::from_be_bytes(len));
                from.read_exact(&mut buf[..n]).unwrap();
                if frame == 2 + TAMPERED {
                    buf[n / 2] ^= 0x10;
                }
                to.write_all(&len).unwrap();
                to.write_all(&buf[..n]).unwrap();
            }
        });
        let h = std::thread::spawn(move || {
            let s = TcpStream::connect(relay_addr).unwrap();
            let mut link = connect_every(s, &headset, EVERY).unwrap();
            for n in 0..TAMPERED + 3 {
                link.sender
                    .send(0, Class::Reliable, &[format!("record {n}").as_bytes()])
                    .unwrap();
            }
            link
        });
        let (s, _) = l.accept().unwrap();
        let mut p = accept_every(s, &pc, EVERY).unwrap();
        let _h = h.join().unwrap();
        for n in 0..TAMPERED {
            assert_eq!(p.receiver.recv().unwrap(), format!("record {n}").as_bytes());
        }
        for _ in 0..3 {
            let e = p.receiver.recv().unwrap_err();
            assert_eq!(e.kind(), io::ErrorKind::InvalidData, "{e}");
        }
    }

    #[test]
    fn records_go_both_ways_encrypted() {
        let (mut h, mut p, hkey, pkey) = linked("both");
        assert_eq!(h.peer.key, pkey);
        assert_eq!(p.peer.key, hkey);
        assert_eq!(h.peer.binding, p.peer.binding, "the same connection");
        assert_eq!((h.peer.via, p.peer.via), (Via::Usb, Via::Usb));
        let big: Vec<u8> = (0..MAX_RECORD).map(|i| (i % 251) as u8).collect();
        h.sender
            .send(0, Class::Reliable, &[&big[..10], &big[10..]])
            .unwrap();
        h.sender.send(0, Class::Reliable, &[]).unwrap();
        assert_eq!(p.receiver.recv().unwrap(), big);
        assert_eq!(p.receiver.recv().unwrap(), b"");
        p.sender.send(0, Class::Reliable, &[b"pong"]).unwrap();
        assert_eq!(h.receiver.recv().unwrap(), b"pong");
        // Done sending: the other side reads the end, and can still answer.
        p.sender.finish().unwrap();
        assert_eq!(
            h.receiver.recv().unwrap_err().kind(),
            io::ErrorKind::UnexpectedEof
        );
        h.sender.send(0, Class::Reliable, &[b"bye"]).unwrap();
        assert_eq!(p.receiver.recv().unwrap(), b"bye");
        // One byte more than a record holds is refused, not cut.
        let err = h
            .sender
            .send(0, Class::Reliable, &[&big, b"x"])
            .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        // Silence, then a clean close.
        p.receiver.set_idle_limit(Some(Duration::from_millis(20)));
        assert_eq!(
            p.receiver.recv().unwrap_err().kind(),
            io::ErrorKind::TimedOut
        );
        h.closer.close();
        assert_eq!(
            p.receiver.recv().unwrap_err().kind(),
            io::ErrorKind::UnexpectedEof
        );
    }

    /// A record that stops coming half way is read on after the timeout.
    #[test]
    fn a_receive_that_timed_out_goes_on() {
        let (headset, pc) = (identity("resume-h"), identity("resume-p"));
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let relay = TcpListener::bind("127.0.0.1:0").unwrap();
        let (pc_addr, relay_addr) = (l.local_addr().unwrap(), relay.local_addr().unwrap());
        // Between the two: passes everything on, but holds the record after the
        // handshake (its first bytes past the three handshake messages) half way.
        std::thread::spawn(move || {
            let (mut from, _) = relay.accept().unwrap();
            let mut to = TcpStream::connect(pc_addr).unwrap();
            let back = (from.try_clone().unwrap(), to.try_clone().unwrap());
            std::thread::spawn(move || {
                let (mut from, mut to) = (back.1, back.0);
                let _ = io::copy(&mut from, &mut to);
            });
            let mut buf = [0u8; 4096];
            let mut handshakes = 0;
            while handshakes < 2 {
                let mut len = [0u8; 2];
                from.read_exact(&mut len).unwrap();
                let n = usize::from(u16::from_be_bytes(len));
                from.read_exact(&mut buf[..n]).unwrap();
                to.write_all(&len).unwrap();
                to.write_all(&buf[..n]).unwrap();
                handshakes += 1;
            }
            let n = from.read(&mut buf).unwrap();
            to.write_all(&buf[..3]).unwrap();
            std::thread::sleep(Duration::from_millis(100));
            to.write_all(&buf[3..n]).unwrap();
            let _ = io::copy(&mut from, &mut to);
        });
        let h = std::thread::spawn(move || {
            let mut link = NoiseTcp::connect(
                TcpStream::connect(relay_addr).unwrap(),
                &headset,
                Arc::new(Plain),
                |_| true,
            )
            .unwrap();
            link.sender
                .send(0, Class::Reliable, &[b"held half way"])
                .unwrap();
            link
        });
        let (s, _) = l.accept().unwrap();
        let mut p = hybrid_link(NoiseTcp::accept(s, &pc, Arc::new(Plain)).unwrap());
        let _h = h.join().unwrap();
        p.receiver.set_idle_limit(Some(Duration::from_millis(30)));
        assert_eq!(
            p.receiver.recv().unwrap_err().kind(),
            io::ErrorKind::TimedOut
        );
        p.receiver.set_idle_limit(Some(Duration::from_secs(5)));
        assert_eq!(p.receiver.recv().unwrap(), b"held half way");
    }

    /// The closer wakes a receive that waits for ever.
    #[test]
    fn closing_wakes_a_blocked_receive() {
        let (mut h, _p, _, _) = linked("wake");
        let closer = h.closer.clone();
        let blocked = std::thread::spawn(move || h.receiver.recv().map(<[u8]>::to_vec));
        std::thread::sleep(Duration::from_millis(50));
        closer.close();
        assert!(blocked.join().unwrap().is_err());
    }
}
