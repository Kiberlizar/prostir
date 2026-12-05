//! The transport over one TCP connection (Wi-Fi, or USB through `adb reverse`),
//! encrypted with Noise:
//!
//! ```text
//! Noise_XX_25519_AESGCM_BLAKE2s
//! ```
//!
//! * `XX`: mutual authentication; both long-term keys travel encrypted. The headset
//!   (the side that connects) is the initiator. No prologue, no pre-shared key, empty
//!   handshake payloads.
//! * Every handshake message and every record goes as a 2-byte big-endian length, then
//!   that many bytes: a Noise message, or a record's ciphertext with its 16-byte tag.
//!   Nonces are counters, one per direction, from 0.
//! * Each direction changes its key (Noise `Rekey()`) after every [`REKEY_EVERY`] records
//!   of that direction: both ends count, nothing is sent for it (see `Count`).
//!
//! The socket belongs to the transport: the sender, the receiver and the [`Closer`]
//! each hold a handle to it. Each half keeps its buffers for the whole connection, so
//! sending or receiving a record allocates nothing.

use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use snow::StatelessTransportState;

use super::{Closer, Link, LinkInfo, MAX_RECORD, PeerInfo, RecordReceiver, RecordSender, Via};
use crate::secure::Identity;

/// AES-GCM rather than ChaChaPoly: both CPUs have hardware AES (AES-NI, ARMv8 crypto),
/// while ChaCha20 and Poly1305 run in plain software on the headset.
pub(crate) const NOISE: &str = "Noise_XX_25519_AESGCM_BLAKE2s";
/// The largest Noise message.
const MAX_NOISE: usize = 65535;
/// A write the network does not take within this ends the connection.
pub const WRITE_LIMIT: Duration = Duration::from_secs(5);
/// How many records of one direction go under one key: 2^20, well under the 2^24.5
/// records TLS 1.3 allows one AES-GCM key. The end-to-end tests' build (feature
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
    /// long as the stream's read timeout allows.
    pub fn connect(
        stream: TcpStream,
        identity: &Identity,
        options: Arc<dyn SocketOptions>,
    ) -> io::Result<Link> {
        open(stream, identity, options, true)
    }

    /// The PC's side: `stream` is a connection it accepted.
    pub fn accept(
        stream: TcpStream,
        identity: &Identity,
        options: Arc<dyn SocketOptions>,
    ) -> io::Result<Link> {
        open(stream, identity, options, false)
    }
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

fn open(
    stream: TcpStream,
    identity: &Identity,
    options: Arc<dyn SocketOptions>,
    initiator: bool,
) -> io::Result<Link> {
    open_rekeying(stream, identity, options, initiator, REKEY_EVERY)
}

/// [`open`], with keys that change every `every` records (tests set a small number).
fn open_rekeying(
    stream: TcpStream,
    identity: &Identity,
    options: Arc<dyn SocketOptions>,
    initiator: bool,
    every: u64,
) -> io::Result<Link> {
    stream.set_nodelay(true)?;
    stream.set_write_timeout(Some(WRITE_LIMIT))?;
    options.prepare(&stream);
    let via = match stream.peer_addr()?.ip().is_loopback() {
        true => Via::Usb,
        false => Via::Network,
    };
    let builder = snow::Builder::new(NOISE.parse().map_err(err)?)
        .local_private_key(&identity.private)
        .map_err(err)?;
    let mut hs = if initiator {
        builder.build_initiator()
    } else {
        builder.build_responder()
    }
    .map_err(err)?;
    let mut buf = vec![0u8; MAX_NOISE];
    let mut payload = vec![0u8; MAX_NOISE];
    let mut s = &stream;
    // XX: -> e ; <- e, ee, s, es ; -> s, se
    for step in 0..3 {
        let writing = (step % 2 == 0) == initiator;
        if writing {
            let n = hs.write_message(&[], &mut buf).map_err(err)?;
            let len = u16::try_from(n).map_err(err)?;
            let mut frame = len.to_be_bytes().to_vec();
            frame.extend_from_slice(&buf[..n]);
            s.write_all(&frame).map_err(timeouts)?;
        } else {
            let mut len = [0u8; 2];
            s.read_exact(&mut len).map_err(timeouts)?;
            let len = usize::from(u16::from_be_bytes(len));
            s.read_exact(&mut buf[..len]).map_err(timeouts)?;
            hs.read_message(&buf[..len], &mut payload).map_err(err)?;
        }
    }
    let key: [u8; 32] = hs
        .get_remote_static()
        .and_then(|k| k.try_into().ok())
        .ok_or_else(|| err("peer sent no static key"))?;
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
                keys: keys.clone(),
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
    fn send(&mut self, parts: &[&[u8]]) -> io::Result<()> {
        let len: usize = parts.iter().map(|p| p.len()).sum();
        if len > MAX_RECORD {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "record too large",
            ));
        }
        let mut at = 0;
        for p in parts {
            self.plain[at..at + p.len()].copy_from_slice(p);
            at += p.len();
        }
        let n = self.seal.seal(&self.plain[..len], &mut self.record[2..])?;
        self.record[..2].copy_from_slice(&(n as u16).to_be_bytes());
        // One write: length and ciphertext leave together.
        (&self.stream)
            .write_all(&self.record[..2 + n])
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
            match (&self.stream).read(&mut self.record[self.got..want]) {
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
        let len = 2 + usize::from(u16::from_be_bytes([self.record[0], self.record[1]]));
        self.fill(len)?;
        self.got = 0;
        let n = self.open.open(&self.record[2..len], &mut self.plain)?;
        Ok(&self.plain[..n])
    }

    fn set_idle_limit(&mut self, idle: Option<Duration>) {
        // Zero means "for ever" to the socket, and is no limit anyone means.
        let idle = idle.map(|d| d.max(Duration::from_millis(1)));
        let _ = self.stream.set_read_timeout(idle);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn identity(tag: &str) -> Identity {
        let dir = std::env::temp_dir().join(format!("prostir-tcp-{}-{tag}", std::process::id()));
        let id = Identity::load_or_create(&dir.join("key")).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
        id
    }

    /// A headset's link and a PC's, connected over loopback.
    fn linked(tag: &str) -> (Link, Link, [u8; 32], [u8; 32]) {
        let (headset, pc) = (identity(&format!("{tag}-h")), identity(&format!("{tag}-p")));
        let keys = (headset.public, pc.public);
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let h = std::thread::spawn(move || {
            NoiseTcp::connect(TcpStream::connect(addr).unwrap(), &headset, Arc::new(Plain)).unwrap()
        });
        let (s, _) = l.accept().unwrap();
        let pc_link = NoiseTcp::accept(s, &pc, Arc::new(Plain)).unwrap();
        (h.join().unwrap(), pc_link, keys.0, keys.1)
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
        let mut h = builder()
            .local_private_key(&hk.private)
            .unwrap()
            .build_initiator()
            .unwrap();
        let mut p = builder()
            .local_private_key(&pk.private)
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
        let keys = |hs: snow::HandshakeState| -> Keys {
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
    fn aes_gcm(key: &[u8; 32], nonce: u64, data: &mut Vec<u8>) {
        use aes_gcm::aead::{AeadInOut, KeyInit};
        let mut n = [0u8; 12];
        n[4..].copy_from_slice(&nonce.to_be_bytes());
        let cipher = aes_gcm::Aes256Gcm::new(key.into());
        let tag = cipher
            .encrypt_inout_detached(&n.into(), &[], data.as_mut_slice().into())
            .unwrap();
        data.extend_from_slice(&tag);
    }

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
            crate::secure::to_hex(&k1),
            "f590782fc76a17d3847d154b6418cbf8a061f73ed7fd25db47b2e9b0cfb4b7c3",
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

    /// A link whose keys change every 3 records carries records both ways across many
    /// changes, records of any size and empty ones alike.
    #[test]
    fn a_link_goes_on_across_key_changes() {
        let (headset, pc) = (identity("often-h"), identity("often-p"));
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let h = std::thread::spawn(move || {
            let s = TcpStream::connect(addr).unwrap();
            open_rekeying(s, &headset, Arc::new(Plain), true, 3).unwrap()
        });
        let (s, _) = l.accept().unwrap();
        let mut p = open_rekeying(s, &pc, Arc::new(Plain), false, 3).unwrap();
        let mut h = h.join().unwrap();
        let big: Vec<u8> = (0..MAX_RECORD).map(|i| (i % 251) as u8).collect();
        for n in 0..20usize {
            let record = &big[..(n * 997) % 3000];
            h.sender.send(&[record]).unwrap();
            assert_eq!(p.receiver.recv().unwrap(), record);
            // The PC sends twice as many: the two directions cross their limits at
            // different times.
            for _ in 0..2 {
                p.sender.send(&[&big[n..]]).unwrap();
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
            let mut link = open_rekeying(s, &headset, Arc::new(Plain), true, EVERY).unwrap();
            for n in 0..TAMPERED + 3 {
                link.sender
                    .send(&[format!("record {n}").as_bytes()])
                    .unwrap();
            }
            link
        });
        let (s, _) = l.accept().unwrap();
        let mut p = open_rekeying(s, &pc, Arc::new(Plain), false, EVERY).unwrap();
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
        h.sender.send(&[&big[..10], &big[10..]]).unwrap();
        h.sender.send(&[]).unwrap();
        assert_eq!(p.receiver.recv().unwrap(), big);
        assert_eq!(p.receiver.recv().unwrap(), b"");
        p.sender.send(&[b"pong"]).unwrap();
        assert_eq!(h.receiver.recv().unwrap(), b"pong");
        // Done sending: the other side reads the end, and can still answer.
        p.sender.finish().unwrap();
        assert_eq!(
            h.receiver.recv().unwrap_err().kind(),
            io::ErrorKind::UnexpectedEof
        );
        h.sender.send(&[b"bye"]).unwrap();
        assert_eq!(p.receiver.recv().unwrap(), b"bye");
        // One byte more than a record holds is refused, not cut.
        let err = h.sender.send(&[&big, b"x"]).unwrap_err();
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
            )
            .unwrap();
            link.sender.send(&[b"held half way"]).unwrap();
            link
        });
        let (s, _) = l.accept().unwrap();
        let mut p = NoiseTcp::accept(s, &pc, Arc::new(Plain)).unwrap();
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
