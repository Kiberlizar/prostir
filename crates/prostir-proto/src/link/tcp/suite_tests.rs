//! The hybrid suite's handshake: its bytes, its keys, what changes on the way does to
//! it, and how it meets the classic suite of older builds.

use super::*;
use std::net::{SocketAddr, TcpListener};
use std::thread::JoinHandle;

use sha2::{Digest as _, Sha256};

use crate::secure::tests::LOW_ORDER;
use crate::secure::{from_hex, to_hex};

/// Changes a frame on its way (its 2-byte length included): from the headset or not,
/// the frame's number in its direction, its bytes.
type Change = fn(bool, usize, &mut Vec<u8>);

/// What passed a relay, frame by frame, each with its length: from the headset, and
/// from the PC.
type Passed = (Vec<Vec<u8>>, Vec<Vec<u8>>);

fn unchanged(_: bool, _: usize, _: &mut Vec<u8>) {}

/// Passes frames from `from` to `to` until either ends: what passed.
fn pass(
    mut from: TcpStream,
    mut to: TcpStream,
    from_headset: bool,
    change: Change,
) -> Vec<Vec<u8>> {
    let mut passed = Vec::new();
    loop {
        let mut len = [0u8; 2];
        if from.read_exact(&mut len).is_err() {
            break;
        }
        let mut frame = len.to_vec();
        frame.resize(2 + usize::from(u16::from_be_bytes(len)), 0);
        if from.read_exact(&mut frame[2..]).is_err() {
            break;
        }
        change(from_headset, passed.len(), &mut frame);
        if to.write_all(&frame).is_err() {
            break;
        }
        passed.push(frame);
    }
    let _ = to.shutdown(Shutdown::Write);
    passed
}

/// Between a headset and the PC at `pc`: passes every frame on, handshake messages and
/// records alike, after `change` had its way with it. Its address, and what passed
/// once both ends closed.
fn relay(pc: SocketAddr, change: Change) -> (SocketAddr, JoinHandle<Passed>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    let relay = std::thread::spawn(move || {
        let (h, _) = l.accept().unwrap();
        let p = TcpStream::connect(pc).unwrap();
        let (h2, p2) = (h.try_clone().unwrap(), p.try_clone().unwrap());
        let back = std::thread::spawn(move || pass(p2, h2, false, change));
        let up = pass(h, p, true, change);
        (up, back.join().unwrap())
    });
    (addr, relay)
}

/// A long-term key pair of fixed bytes.
fn fixed_identity(byte: u8) -> Identity {
    let private = [byte; 32];
    let public = curve25519_dalek::MontgomeryPoint::mul_base_clamped(private).to_bytes();
    Identity { private, public }
}

/// What each side of the pinned handshake draws: the headset's, the PC's.
fn pinned() -> [Chance; 2] {
    [
        Chance {
            ephemeral: Some([0x11; 32]),
            kem_seed: Some([0x22; 64]),
            encaps: None,
        },
        Chance {
            ephemeral: Some([0x33; 32]),
            kem_seed: None,
            encaps: Some([0x44; 32]),
        },
    ]
}

/// A handshake through a relay that changes frames with `change`: how it ended at
/// the headset and at the PC, and the relay (done once both links are closed).
struct Run {
    headset: io::Result<Link>,
    pc: io::Result<Accepted>,
    relay: JoinHandle<Passed>,
}

fn run(ids: (Identity, Identity), chances: [Chance; 2], change: Change) -> Run {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let (relay_addr, relay) = relay(l.local_addr().unwrap(), change);
    let [headset_chance, pc_chance] = chances;
    let (headset_id, pc_id) = ids;
    let h = std::thread::spawn(move || {
        let s = TcpStream::connect(relay_addr).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        connect_with(
            s,
            &headset_id,
            Arc::new(Plain),
            REKEY_EVERY,
            &headset_chance,
            |_| true,
        )
    });
    let (s, _) = l.accept().unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let pc = accept_with(s, &pc_id, Arc::new(Plain), REKEY_EVERY, &pc_chance);
    Run {
        headset: h.join().unwrap(),
        pc,
        relay,
    }
}

impl Run {
    /// A handshake both ends finished: the headset's first record `said` read at the
    /// PC, then both closed; what passed.
    fn said(self, said: &[u8]) -> (Passed, Vec<u8>) {
        let mut h = self.headset.unwrap();
        let mut p = tests::hybrid_link(self.pc.unwrap());
        assert_eq!(h.peer.binding, p.peer.binding);
        h.sender.send(0, Class::Reliable, &[said]).unwrap();
        assert_eq!(p.receiver.recv().unwrap(), said);
        let binding = h.peer.binding.clone();
        h.closer.close();
        p.closer.close();
        (self.relay.join().unwrap(), binding)
    }

    /// A handshake that failed at both ends: the headset's error, and what passed.
    fn failed(self) -> (io::Error, Passed) {
        assert!(self.pc.is_err(), "the PC must not take it");
        let e = self.headset.err().expect("the headset must not take it");
        (e, self.relay.join().unwrap())
    }
}

/// The three handshake messages are as long as PROTOCOL.md says (1235, 1186 and 66
/// bytes with their lengths), the first starts with the suite's byte, and a record
/// follows.
#[test]
fn the_handshake_has_the_sizes_the_protocol_says() {
    let ((up, down), _) = run(
        (fixed_identity(1), fixed_identity(2)),
        Default::default(),
        unchanged,
    )
    .said(b"after the handshake");
    let sizes = |frames: &[Vec<u8>]| frames.iter().map(Vec::len).collect::<Vec<_>>();
    assert_eq!(sizes(&up), [1235, 66, 2 + 19 + 16]);
    assert_eq!(sizes(&down), [1186]);
    assert_eq!((FIRST, SECOND, THIRD), (1233, 1184, 64));
    assert_eq!(up[0][2], SUITE);
    assert_eq!(SUITE, 1);
}

// What `a_pinned_handshake_is_the_same_in_every_build` sees: the SHA-256 of the three
// handshake messages, the handshake hash and the first record.
pub(crate) const PINNED_MESSAGES_SHA256: &str =
    "6797f12f9a6b7400710e679a3a1bf2deaa1aeaf3dfa55baad102f95021845dea";
pub(crate) const PINNED_HANDSHAKE_HASH: &str =
    "f955f687edcacc0146c5d243cfbdc42c5e2b17970cb09fa09f5001d25bcc7e4a";
pub(crate) const PINNED_FIRST_RECORD: &str = "0017950a866c6b9b6329924485872a2ed51d2ea5b157b24dca";

/// With every draw pinned, the handshake and the first record are the same bytes in
/// every build: once the protocol is frozen, any change of the suite (its name, the
/// prologue, the order of the KEM's parts, the frames) breaks this.
#[test]
fn a_pinned_handshake_is_the_same_in_every_build() {
    let ((up, down), binding) =
        run((fixed_identity(1), fixed_identity(2)), pinned(), unchanged).said(b"prostir");
    let mut handshake = Sha256::new();
    for frame in [&up[0], &down[0], &up[1]] {
        handshake.update(frame);
    }
    assert_eq!(
        to_hex(&handshake.finalize()),
        PINNED_MESSAGES_SHA256,
        "the three handshake messages"
    );
    assert_eq!(
        to_hex(&binding),
        PINNED_HANDSHAKE_HASH,
        "the handshake hash"
    );
    assert_eq!(to_hex(&up[2]), PINNED_FIRST_RECORD, "the first record");
}

/// The keys of the connection depend on the KEM's secret: the same X25519 keys on both
/// sides with another secret (another encapsulation) seal the same first record
/// differently, while the same draws seal it the same.
#[test]
fn the_records_keys_depend_on_the_kem_secret() {
    let first_record = |chances: [Chance; 2]| {
        let ((up, _), _) =
            run((fixed_identity(1), fixed_identity(2)), chances, unchanged).said(b"the same words");
        up[2].clone()
    };
    let same = first_record(pinned());
    assert_eq!(first_record(pinned()), same, "the same draws");
    let [headset, mut pc] = pinned();
    pc.encaps = Some([0x45; 32]);
    assert_ne!(first_record([headset, pc]), same, "another KEM secret");
}

/// With the same keys and another pre-shared key at one end, the PC cannot read the
/// headset's third message. This checks `snow` with the suite's name and prologue
/// only, not this module's handshake (which has no way to give one end another
/// secret); `the_records_keys_depend_on_the_kem_secret` and
/// `the_first_key_takes_the_kem_secret_in_as_noise_says` go through it.
#[test]
fn snow_with_the_suite_breaks_the_third_message_on_another_psk() {
    for (theirs, reads) in [([1u8; 32], true), ([2u8; 32], false)] {
        let (h_id, p_id) = (fixed_identity(1), fixed_identity(2));
        let prologue = prologue(SUITE);
        let build = |id: &Identity, psk: &[u8; 32], initiator: bool| {
            let b = snow::Builder::new(NOISE.parse().unwrap())
                .local_private_key(&id.private)
                .unwrap()
                .prologue(&prologue)
                .unwrap()
                .psk(3, psk)
                .unwrap();
            match initiator {
                true => b.build_initiator().unwrap(),
                false => b.build_responder().unwrap(),
            }
        };
        let mut h = build(&h_id, &[1; 32], true);
        let mut p = build(&p_id, &theirs, false);
        let (mut buf, mut payload) = (vec![0u8; MAX_NOISE], vec![0u8; MAX_NOISE]);
        let n = h
            .write_message(&[0; kem::ENCAPSULATION_KEY], &mut buf)
            .unwrap();
        p.read_message(&buf[..n], &mut payload).unwrap();
        let n = p.write_message(&[0; kem::CIPHERTEXT], &mut buf).unwrap();
        h.read_message(&buf[..n], &mut payload).unwrap();
        let n = h.write_message(&[], &mut buf).unwrap();
        assert_eq!(p.read_message(&buf[..n], &mut payload).is_ok(), reads);
    }
}

/// Noise's HMAC with BLAKE2s (block of 64 bytes).
fn hmac(key: &[u8; 32], data: &[u8]) -> [u8; 32] {
    use blake2::{Blake2s256, Digest};
    let mut block = [0u8; 64];
    block[..32].copy_from_slice(key);
    let pad = |b: u8| block.iter().map(|k| k ^ b).collect::<Vec<u8>>();
    let inner = Blake2s256::new()
        .chain_update(pad(0x36))
        .chain_update(data)
        .finalize();
    Blake2s256::new()
        .chain_update(pad(0x5c))
        .chain_update(inner)
        .finalize()
        .into()
}

/// Noise's HKDF: `n` outputs from chaining key `ck` and input `ikm`.
fn hkdf(ck: &[u8; 32], ikm: &[u8], n: u8) -> Vec<[u8; 32]> {
    let temp = hmac(ck, ikm);
    let mut out: Vec<[u8; 32]> = Vec::new();
    for i in 1..=n {
        let mut data = out.last().map(|o| o.to_vec()).unwrap_or_default();
        data.push(i);
        out.push(hmac(&temp, &data));
    }
    out
}

/// The headset's first transport key, computed from the Noise specification apart
/// from `snow` and `libcrux`: the chaining key starts as the hash of the suite's name
/// and takes in both ephemeral keys (a `psk` pattern), the three Diffie-Hellman
/// results and, with `with_kem`, the KEM's secret (as RustCrypto's `ml-kem` makes it).
fn first_key(with_kem: bool) -> [u8; 32] {
    use blake2::{Blake2s256, Digest};
    use curve25519_dalek::MontgomeryPoint;
    let [headset, pc] = pinned();
    let (h_e, p_e) = (headset.ephemeral.unwrap(), pc.ephemeral.unwrap());
    let (h_s, p_s) = (fixed_identity(1), fixed_identity(2));
    let public = |private: [u8; 32]| MontgomeryPoint::mul_base_clamped(private).to_bytes();
    let dh = |private: [u8; 32], public: [u8; 32]| {
        MontgomeryPoint(public).mul_clamped(private).to_bytes()
    };
    let mut ck: [u8; 32] = Blake2s256::digest(NOISE.as_bytes()).into();
    for ikm in [
        public(h_e),
        public(p_e),
        dh(h_e, public(p_e)),
        dh(h_e, p_s.public),
        dh(h_s.private, public(p_e)),
    ] {
        ck = hkdf(&ck, &ikm, 2)[0];
    }
    if with_kem {
        let dk = ml_kem::DecapsulationKey::<ml_kem::MlKem768>::from_seed(
            headset.kem_seed.unwrap().into(),
        );
        let (_, secret) = dk
            .encapsulation_key()
            .encapsulate_deterministic(&pc.encaps.unwrap().into());
        ck = hkdf(&ck, &secret, 3)[0];
    }
    hkdf(&ck, &[], 2)[0]
}

/// The first record of the pinned handshake is what its key, computed apart from
/// `snow` and `libcrux`, seals; without the KEM's secret the key seals something else.
#[test]
fn the_first_key_takes_the_kem_secret_in_as_noise_says() {
    let ((up, _), _) =
        run((fixed_identity(1), fixed_identity(2)), pinned(), unchanged).said(b"prostir");
    let sealed = |key: [u8; 32]| {
        let mut data = b"prostir".to_vec();
        tests::aes_gcm(&key, 0, &mut data);
        data
    };
    assert_eq!(sealed(first_key(true)), up[2][2..]);
    assert_ne!(sealed(first_key(false)), up[2][2..]);
}

/// A byte changed on the way, in any handshake message or in a length, ends the
/// handshake: no link at either end, or for the third message (after which the
/// headset has nothing more to read) none at the PC, which closes the connection.
#[test]
fn a_changed_byte_breaks_the_handshake() {
    let cases: [(&str, Change); 6] = [
        ("the encapsulation key", |up, n, f| {
            if up && n == 0 {
                f[2 + 1 + 32 + 600] ^= 0x01;
            }
        }),
        ("the headset's ephemeral key", |up, n, f| {
            if up && n == 0 {
                f[2 + 1 + 5] ^= 0x80;
            }
        }),
        ("the first length", |up, n, f| {
            if up && n == 0 {
                f[1] -= 1;
            }
        }),
        ("the ciphertext", |up, n, f| {
            if !up && n == 0 {
                f[2 + 32 + 48 + 500] ^= 0x01;
            }
        }),
        ("the second length", |up, n, f| {
            if !up && n == 0 {
                f[1] -= 1;
            }
        }),
        ("the third message", |up, n, f| {
            if up && n == 1 {
                f[10] ^= 0x01;
            }
        }),
    ];
    for (what, change) in cases {
        let r = run(
            (fixed_identity(1), fixed_identity(2)),
            Default::default(),
            change,
        );
        assert!(r.pc.is_err(), "{what}: the PC took it");
        match r.headset {
            Ok(mut link) if what == "the third message" => {
                let closed = link.receiver.recv().unwrap_err();
                assert_eq!(closed.kind(), io::ErrorKind::UnexpectedEof, "{closed}");
            }
            Ok(_) => panic!("{what}: the headset took it"),
            Err(_) => {}
        }
        r.relay.join().unwrap();
    }
}

/// The suite's byte changed on the way: the PC knows no such suite and says so with an
/// empty frame, which the headset reads as a PC to update. A denial of service, as
/// anyone on the path can make, and nothing more.
#[test]
fn a_changed_suite_byte_is_a_pc_to_update() {
    let (e, (up, down)) = run(
        (fixed_identity(1), fixed_identity(2)),
        Default::default(),
        |up, n, f| {
            if up && n == 0 {
                f[2] = 2;
            }
        },
    )
    .failed();
    assert!(OlderPc::is(&e), "{e}");
    assert_eq!(down, [vec![0, 0]]);
    assert_eq!(up.len(), 1, "the headset sends nothing more");
}

/// The key and the handshake hash that encrypt the first message's payload, as anyone
/// on the path computes them from the cleartext ephemeral key `e` (Noise, `psk` rule:
/// the hash of the suite's name, the prologue and `e`; the chaining key mixed with `e`).
fn first_payload_key(e: &[u8]) -> ([u8; 32], [u8; 32]) {
    use blake2::{Blake2s256, Digest};
    let h0: [u8; 32] = Blake2s256::digest(NOISE.as_bytes()).into();
    let h1: [u8; 32] = Blake2s256::new()
        .chain_update(h0)
        .chain_update(prologue(SUITE))
        .finalize()
        .into();
    let h2: [u8; 32] = Blake2s256::new()
        .chain_update(h1)
        .chain_update(e)
        .finalize()
        .into();
    (hkdf(&h0, e, 2)[1], h2)
}

/// Opens the first message's payload on the way, puts another valid encapsulation key
/// in its place and seals it again with a valid tag (the frame keeps its length).
fn swap_the_encapsulation_key(frame: &mut [u8]) {
    use aes_gcm::aead::{AeadInOut, KeyInit};
    let (head, sealed) = frame.split_at_mut(2 + 1 + 32);
    let (key, ad) = first_payload_key(&head[3..]);
    let cipher = aes_gcm::Aes256Gcm::new(&key.into());
    let nonce = [0u8; 12].into();
    let (ek, tag) = sealed.split_at_mut(kem::ENCAPSULATION_KEY);
    cipher
        .decrypt_inout_detached(&nonce, &ad, ek.into(), (&*tag).try_into().unwrap())
        .expect("anyone can open the first payload");
    let other = KeyPair::from_seed(&[0x55; 64]);
    assert_ne!(ek, other.encapsulation_key().as_slice());
    ek.copy_from_slice(other.encapsulation_key());
    let new_tag = cipher
        .encrypt_inout_detached(&nonce, &ad, ek.into())
        .unwrap();
    tag.copy_from_slice(&new_tag);
}

/// The encapsulation key is readable on the way, but swapped for another valid one
/// (sealed again with a valid tag) it breaks the handshake at the headset's reading of
/// the PC's answer: the key is in the handshake hash. Were it not, the PC would answer
/// normally and only the third message would fail.
#[test]
fn a_swapped_encapsulation_key_breaks_the_second_message() {
    let (e, (up, down)) = run(
        (fixed_identity(1), fixed_identity(2)),
        Default::default(),
        |up, n, f| {
            if up && n == 0 {
                swap_the_encapsulation_key(f);
            }
        },
    )
    .failed();
    assert!(!OlderPc::is(&e), "{e}");
    assert_eq!(
        down.iter().map(Vec::len).collect::<Vec<_>>(),
        [2 + SECOND],
        "the PC answered"
    );
    assert_eq!(up.len(), 1, "no third message from the headset");
}

/// An ephemeral key of low order put into the first message on the way: the PC
/// refuses it before any other work and answers nothing.
#[test]
fn an_ephemeral_key_of_low_order_gets_no_answer() {
    let run = run(
        (fixed_identity(1), fixed_identity(2)),
        Default::default(),
        |up, n, f| {
            if up && n == 0 {
                // After the length and the suite's byte.
                f[3..35].copy_from_slice(&from_hex::<32>(LOW_ORDER[2]).unwrap());
            }
        },
    );
    let Err(pc) = &run.pc else {
        panic!("the PC took it")
    };
    assert!(pc.to_string().contains("low order"), "{pc}");
    let (_, (up, down)) = run.failed();
    assert!(down.is_empty(), "the PC answered");
    assert_eq!(up.len(), 1);
}

/// An ephemeral key of low order put into the PC's message on the way: the headset
/// refuses it and sends nothing more.
#[test]
fn a_pc_ephemeral_key_of_low_order_ends_the_handshake() {
    let (e, (up, down)) = run(
        (fixed_identity(1), fixed_identity(2)),
        Default::default(),
        |up, n, f| {
            if !up && n == 0 {
                f[2..34].copy_from_slice(&from_hex::<32>(LOW_ORDER[0]).unwrap());
            }
        },
    )
    .failed();
    assert!(e.to_string().contains("low order"), "{e}");
    assert_eq!(down.len(), 1);
    assert_eq!(up.len(), 1, "no third message from the headset");
}

/// The suite's byte and the encapsulation key taken away on the way: the PC sees the
/// classic suite and answers as such, and the headset ends there (it never goes on in
/// the classic suite, and never tries it again).
#[test]
fn a_first_message_cut_to_the_classic_one_goes_nowhere() {
    let (e, (up, down)) = run(
        (fixed_identity(1), fixed_identity(2)),
        Default::default(),
        |up, n, f| {
            if up && n == 0 {
                *f = [&[0, 32][..], &f[3..35]].concat();
            }
        },
    )
    .failed();
    assert!(OlderPc::is(&e), "{e}");
    assert_eq!(
        down.iter().map(Vec::len).collect::<Vec<_>>(),
        [2 + LEGACY_SECOND]
    );
    assert_eq!(up.len(), 1, "the headset sends nothing more");
}

/// To a suite it does not know, and to an empty first message, the PC answers an
/// empty frame and closes.
#[test]
fn an_unknown_suite_gets_an_empty_frame() {
    for first in [
        [&[2u8][..], &[0; FIRST - 1]].concat(),
        vec![9; 5],
        Vec::new(),
    ] {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let headset = std::thread::spawn(move || {
            let mut s = TcpStream::connect(addr).unwrap();
            s.write_all(&(first.len() as u16).to_be_bytes()).unwrap();
            s.write_all(&first).unwrap();
            let mut answer = Vec::new();
            s.read_to_end(&mut answer).unwrap();
            answer
        });
        let (s, _) = l.accept().unwrap();
        let pc = accept_with(
            s,
            &fixed_identity(2),
            Arc::new(Plain),
            REKEY_EVERY,
            &Chance::default(),
        );
        assert!(pc.is_err());
        assert_eq!(headset.join().unwrap(), [0, 0]);
    }
}

/// First messages of every length near the ones that mean something, of random
/// bytes behind a right or a wrong suite's byte: the PC ends each, no link, no panic.
#[test]
fn first_messages_of_any_length_end_cleanly() {
    let mut noise = [0u8; FIRST + 2];
    getrandom::fill(&mut noise).unwrap();
    for len in [
        1,
        2,
        31,
        32,
        33,
        34,
        100,
        1200,
        FIRST - 17,
        FIRST - 1,
        FIRST,
        FIRST + 1,
        FIRST + 2,
    ] {
        for suite in [SUITE, 0, 0xff] {
            let mut first = noise[..len].to_vec();
            first[0] = suite;
            let l = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = l.local_addr().unwrap();
            let headset = std::thread::spawn(move || {
                let mut s = TcpStream::connect(addr).unwrap();
                s.write_all(&(first.len() as u16).to_be_bytes()).unwrap();
                s.write_all(&first).unwrap();
                let _ = s.shutdown(Shutdown::Write);
                let mut answer = Vec::new();
                let _ = s.read_to_end(&mut answer);
            });
            let (s, _) = l.accept().unwrap();
            s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let pc = accept_with(
                s,
                &fixed_identity(2),
                Arc::new(Plain),
                REKEY_EVERY,
                &Chance::default(),
            );
            assert!(pc.is_err(), "{len} bytes, suite {suite}");
            headset.join().unwrap();
        }
    }
}

/// The classic suite's handshake as a headset of 0.1 makes it, on `s`: its link.
fn classic_headset(s: TcpStream, id: &Identity) -> io::Result<Link> {
    let mut hs = snow::Builder::new(LEGACY_NOISE.parse().unwrap())
        .local_private_key(&id.private)
        .unwrap()
        .build_initiator()
        .unwrap();
    let mut buf = vec![0u8; MAX_NOISE];
    let mut payload = vec![0u8; MAX_NOISE];
    let n = hs.write_message(&[], &mut buf).map_err(err)?;
    send_frame(&s, &buf[..n])?;
    let len = read_frame(&s, &mut buf)?;
    hs.read_message(&buf[..len], &mut payload).map_err(err)?;
    let n = hs.write_message(&[], &mut buf).map_err(err)?;
    send_frame(&s, &buf[..n])?;
    transport(s, hs, Arc::new(Plain), Via::Usb, REKEY_EVERY)
}

/// A headset of the classic suite finishes its handshake, and all the PC does with it
/// is say which side to update: `Error`, then `Incompatible`, in the bytes it reads.
#[test]
fn a_classic_headset_is_only_turned_away() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    let headset = std::thread::spawn(move || {
        let mut link =
            classic_headset(TcpStream::connect(addr).unwrap(), &fixed_identity(1)).unwrap();
        handshake::send_hello(&mut *link.sender, "0.1.3").unwrap();
        handshake::read_answer(&mut *link.receiver).unwrap()
    });
    let (s, _) = l.accept().unwrap();
    let Accepted::Legacy(old) = NoiseTcp::accept(s, &fixed_identity(2), Arc::new(Plain)).unwrap()
    else {
        panic!("the classic suite must be told apart");
    };
    let mut heard = None;
    let first = old
        .refuse("9.9.9", |first| {
            heard = Some(first.clone());
            "Update Prostir in the headset".into()
        })
        .unwrap();
    assert_eq!(heard, Some(first.clone()));
    assert!(matches!(first, First::Hello { app, .. } if app == "0.1.3"));
    assert_eq!(
        headset.join().unwrap(),
        handshake::Answer::Incompatible {
            protocol: PROTOCOL_VERSION,
            app: "9.9.9".into()
        }
    );
}

/// A PC of the classic suite (0.1) reads the headset's first message as its own (an
/// ephemeral key and a payload it never looks at) and answers with 96 bytes: the
/// headset says the PC needs an update and sends nothing more.
#[test]
fn a_classic_pc_is_a_pc_to_update() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    let pc = std::thread::spawn(move || {
        let (s, _) = l.accept().unwrap();
        let mut hs = snow::Builder::new(LEGACY_NOISE.parse().unwrap())
            .local_private_key(&fixed_identity(2).private)
            .unwrap()
            .build_responder()
            .unwrap();
        let (mut buf, mut payload) = (vec![0u8; MAX_NOISE], vec![0u8; MAX_NOISE]);
        let len = read_frame(&s, &mut buf).unwrap();
        assert_eq!(len, FIRST);
        hs.read_message(&buf[..len], &mut payload).unwrap();
        let n = hs.write_message(&[], &mut buf).unwrap();
        assert_eq!(n, LEGACY_SECOND);
        send_frame(&s, &buf[..n]).unwrap();
        let mut more = Vec::new();
        let _ = (&s).read_to_end(&mut more);
        more
    });
    let s = TcpStream::connect(addr).unwrap();
    let e = NoiseTcp::connect(s, &fixed_identity(1), Arc::new(Plain), |_| true)
        .err()
        .unwrap();
    assert!(OlderPc::is(&e), "{e}");
    assert_eq!(pc.join().unwrap(), b"", "nothing after the PC's answer");
}

/// What a headset by hand sends of its real encapsulation key.
type MakeKey = fn(&[u8]) -> Vec<u8>;

/// The headset's side by hand, in `snow`, sending `ek` (what it makes of the real
/// key) and `last` as its payloads.
fn headset_by_hand(s: &TcpStream, ek: MakeKey, last: &[u8]) -> io::Result<()> {
    let id = fixed_identity(1);
    let prologue = prologue(SUITE);
    let mut hs = snow::Builder::new(NOISE.parse().unwrap())
        .local_private_key(&id.private)
        .unwrap()
        .prologue(&prologue)
        .unwrap()
        .build_initiator()
        .unwrap();
    let pair = KeyPair::generate()?;
    let (mut buf, mut payload) = (vec![0u8; MAX_NOISE], vec![0u8; MAX_NOISE]);
    buf[0] = SUITE;
    let n = hs
        .write_message(&ek(pair.encapsulation_key()), &mut buf[1..])
        .map_err(err)?;
    send_frame(s, &buf[..1 + n])?;
    let len = read_frame(s, &mut buf)?;
    let n = hs.read_message(&buf[..len], &mut payload).map_err(err)?;
    let secret = pair.decapsulate(&payload[..n])?;
    hs.set_psk(3, secret.bytes()).map_err(err)?;
    let n = hs.write_message(last, &mut buf).map_err(err)?;
    send_frame(s, &buf[..n])
}

/// The PC takes only an encapsulation key of 1184 bytes and an empty last payload;
/// the headset's side by hand gets a link with exactly those.
#[test]
fn the_pc_takes_payloads_of_their_lengths_only() {
    let cases: [(MakeKey, &[u8], bool); 4] = [
        (<[u8]>::to_vec, b"", true),
        (|k| k[..k.len() - 1].to_vec(), b"", false),
        (|k| [k, &[0]].concat(), b"", false),
        (<[u8]>::to_vec, b"x", false),
    ];
    for (ek, last, taken) in cases {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let headset = std::thread::spawn(move || {
            let s = TcpStream::connect(addr).unwrap();
            s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let _ = headset_by_hand(&s, ek, last);
            // Held open until the PC is done with it.
            let _ = (&s).read_to_end(&mut Vec::new());
        });
        let (s, _) = l.accept().unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let pc = accept_with(
            s,
            &fixed_identity(2),
            Arc::new(Plain),
            REKEY_EVERY,
            &Chance::default(),
        );
        assert_eq!(pc.is_ok(), taken, "{} last bytes", last.len());
        if let Ok(Accepted::Link(link)) = pc {
            link.closer.close();
        }
        headset.join().unwrap();
    }
}

/// The PC's side by hand, in `snow`, with the prologue of `suite` and a ciphertext of
/// `ct_len` bytes (the real one cut, or with zeros after it).
fn pc_by_hand(s: &TcpStream, suite: u8, ct_len: usize) -> io::Result<()> {
    let id = fixed_identity(2);
    let prologue = prologue(suite);
    let mut hs = snow::Builder::new(NOISE.parse().unwrap())
        .local_private_key(&id.private)
        .unwrap()
        .prologue(&prologue)
        .unwrap()
        .build_responder()
        .unwrap();
    let (mut buf, mut payload) = (vec![0u8; MAX_NOISE], vec![0u8; MAX_NOISE]);
    let len = read_frame(s, &mut buf)?;
    let n = hs.read_message(&buf[1..len], &mut payload).map_err(err)?;
    let (ct, secret) = kem::encapsulate(&payload[..n])?;
    hs.set_psk(3, secret.bytes()).map_err(err)?;
    let mut ct = ct.to_vec();
    ct.resize(ct_len, 0);
    let n = hs.write_message(&ct, &mut buf).map_err(err)?;
    send_frame(s, &buf[..n])?;
    let len = read_frame(s, &mut buf)?;
    hs.read_message(&buf[..len], &mut payload).map_err(err)?;
    Ok(())
}

/// The headset finishes the handshake with a PC by hand only when the prologue names
/// its suite and the ciphertext is 1088 bytes.
#[test]
fn the_headset_takes_its_suite_and_a_whole_ciphertext_only() {
    for (suite, ct_len, taken) in [
        (SUITE, kem::CIPHERTEXT, true),
        (SUITE + 1, kem::CIPHERTEXT, false),
        (SUITE, kem::CIPHERTEXT - 1, false),
        (SUITE, kem::CIPHERTEXT + 1, false),
    ] {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let pc = std::thread::spawn(move || {
            let (s, _) = l.accept().unwrap();
            s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            pc_by_hand(&s, suite, ct_len)
        });
        let s = TcpStream::connect(addr).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let headset = NoiseTcp::connect(s, &fixed_identity(1), Arc::new(Plain), |_| true);
        assert_eq!(headset.is_ok(), taken, "suite {suite}, {ct_len} bytes");
        if let Err(e) = &headset {
            assert!(!OlderPc::is(e), "{e}");
        }
        drop(headset);
        assert_eq!(pc.join().unwrap().is_ok(), taken);
    }
}
