//! Who the PC and the headset are to each other.
//!
//! * Every device has a long-term Curve25519 key ([`Identity`]); each connection
//!   proves it with a Noise `XX` handshake (see [`crate::link::tcp`]).
//! * Devices trust each other's keys after pairing once ([`TrustStore`]): one side shows a
//!   6-digit code, the user types it on the other side, and SPAKE2 turns it into a shared
//!   key without exposing it to offline guessing. A confirmation tag bound to this
//!   connection's handshake hash proves both sides used the same code over the same
//!   channel, which defeats a man in the middle.
//!
//! Only the texts the keys and the trusted devices are kept as live here, never a file:
//! each side reads and writes its files where it keeps the rest of what it keeps.

use std::fmt::Write as _;
use std::io;

use hmac::{Hmac, Mac};
use sha2::Sha256;
use snow::params::DHChoice;
use snow::resolvers::{CryptoResolver, DefaultResolver};
use spake2::{Ed25519Group, Identity as SpakeId, Password, Spake2};
use subtle::ConstantTimeEq;
use zeroize::{Zeroize, Zeroizing};

use crate::link::PeerInfo;
use crate::link::tcp::NOISE;
use crate::random;

fn err(e: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, e.to_string())
}

/// A device's long-term key pair. The private key is overwritten with zeros when the
/// pair is dropped. Copies that `snow` makes of it for each handshake are not: that
/// library wipes nothing it holds.
pub struct Identity {
    pub(crate) private: [u8; 32],
    pub public: [u8; 32],
}

impl Identity {
    /// A new key pair.
    pub fn generate() -> io::Result<Self> {
        let mut keypair = snow::Builder::new(NOISE.parse().map_err(err)?)
            .generate_keypair()
            .map_err(err)?;
        let private: Result<[u8; 32], _> = keypair.private.as_slice().try_into();
        keypair.private.zeroize();
        let private = private.map_err(err)?;
        let public: [u8; 32] = keypair.public.as_slice().try_into().map_err(err)?;
        Ok(Self { private, public })
    }

    /// The key pair a file's `text` holds (`private public`, hex), if it holds one and
    /// its public key is the one of its private key. A file whose halves do not match
    /// (edited by hand, or damaged) would pass the handshake with the private key and
    /// name the other in pairing, so that every pairing failed.
    pub fn from_text(text: &str) -> Option<Self> {
        let (private, public) = text.trim().split_once(' ')?;
        let pair = Self {
            private: from_hex(private)?,
            public: from_hex(public)?,
        };
        (public_key(&pair.private)? == pair.public).then_some(pair)
    }

    /// The text of its file, the private key in it: to be readable by its owner only.
    /// It is overwritten with zeros when dropped.
    pub fn to_text(&self) -> Zeroizing<String> {
        let mut text = Zeroizing::new(String::with_capacity(64 + 1 + 64 + 1));
        for half in [&self.private, &self.public] {
            for b in half {
                let _ = write!(text, "{b:02x}");
            }
            text.push(' ');
        }
        text.pop();
        text.push('\n');
        text
    }
}

impl Drop for Identity {
    fn drop(&mut self) {
        self.private.zeroize();
    }
}

/// X25519 as the handshake computes it (`snow`'s code): `point` multiplied by
/// `scalar`, which is clamped first, as X25519 always does. Nothing when `snow` has
/// no Curve25519 (it always has).
fn x25519(scalar: &[u8; 32], point: &[u8; 32]) -> Option<[u8; 32]> {
    let mut dh = DefaultResolver.resolve_dh(&DHChoice::Curve25519)?;
    dh.set(scalar);
    let mut shared = [0; 32];
    dh.dh(point, &mut shared).ok()?;
    Some(shared)
}

/// The public key of the X25519 private key `private`.
fn public_key(private: &[u8; 32]) -> Option<[u8; 32]> {
    let mut dh = DefaultResolver.resolve_dh(&DHChoice::Curve25519)?;
    dh.set(private);
    dh.pubkey().try_into().ok()
}

/// Whether `key` is an X25519 public key of low order: a point whose multiples are
/// only a handful of points (orders 1, 2, 4 and 8), in any of its encodings. X25519 of
/// such a key with any private key is all zeros, so a key exchange with it gives no
/// secret: whoever presents such a long-term key needs no private key to finish a
/// handshake as it. No honest device has one (an honest public key is a multiple of
/// the base point, of prime order), so the handshake refuses such keys, ephemeral and
/// long-term, and no such key is ever paired or trusted.
///
/// The test: every clamped scalar is a multiple of 8, the curve's cofactor, so X25519
/// with a fixed one gives all zeros exactly for a point of low order. Public data, so
/// nothing here needs to run in constant time.
pub fn low_order(key: &[u8; 32]) -> bool {
    /// Any scalar does; this one is not special.
    const PROBE: [u8; 32] = [0x5a; 32];
    x25519(&PROBE, key).is_none_or(|shared| shared == [0; 32])
}

pub fn to_hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .fold(String::with_capacity(2 * bytes.len()), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        })
}

/// `N` bytes from `2 * N` hex digits, else nothing.
pub fn from_hex<const N: usize>(s: &str) -> Option<[u8; N]> {
    if s.len() != N * 2 {
        return None;
    }
    let mut out = [0u8; N];
    for (i, o) in out.iter_mut().enumerate() {
        *o = u8::from_str_radix(s.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    Some(out)
}

/// Short human-readable form of a key, for logs and lists.
pub fn fingerprint(key: &[u8; 32]) -> String {
    to_hex(key.get(..6).unwrap_or(key))
}

/// A short number for the device whose key is `key`: the first 8 bytes of the key's
/// SHA-256. The same key always gives the same number, so files can name a device by
/// it across runs; it is never sent, and proves nothing (the key does).
pub fn key_id(key: &[u8; 32]) -> [u8; 8] {
    use sha2::Digest as _;
    let digest = Sha256::digest(key);
    let mut out = [0; 8];
    for (o, d) in out.iter_mut().zip(digest) {
        *o = d;
    }
    out
}

/// Peer keys this device has paired with, oldest first, and the text they are kept
/// as: one `hexkey label` per line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrustStore {
    entries: Vec<([u8; 32], String)>,
}

impl TrustStore {
    /// The store `text` holds. A line that does not start with a key is left out, and
    /// so is one whose key is of low order ([`low_order`]), which no device has.
    pub fn parse(text: &str) -> Self {
        let entries = text
            .lines()
            .filter_map(|l| {
                let (key, label) = l.split_once(' ').unwrap_or((l, ""));
                let key = from_hex(key.trim()).filter(|k| !low_order(k))?;
                Some((key, label.trim().to_owned()))
            })
            .collect();
        Self { entries }
    }

    /// The text that keeps it.
    pub fn to_text(&self) -> String {
        self.entries.iter().fold(String::new(), |mut s, (k, l)| {
            let _ = writeln!(s, "{} {l}", to_hex(k));
            s
        })
    }

    pub fn contains(&self, key: &[u8; 32]) -> bool {
        self.entries.iter().any(|(k, _)| k == key)
    }

    pub fn label(&self, key: &[u8; 32]) -> Option<&str> {
        self.entries
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, l)| l.as_str())
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Trusts `key`, labelled `label` (on one line), as the newest entry. A key of low
    /// order ([`low_order`]) is never trusted: `false`, and nothing changes.
    pub fn add(&mut self, key: [u8; 32], label: &str) -> bool {
        if low_order(&key) {
            return false;
        }
        self.entries.retain(|(k, _)| *k != key);
        let label = label.replace(['\n', '\r'], " ");
        self.entries.push((key, label));
        true
    }

    /// Every trusted key with its label, oldest first.
    pub fn entries(&self) -> &[([u8; 32], String)] {
        &self.entries
    }

    /// Stops trusting `key`. Whether it was trusted.
    pub fn remove(&mut self, key: &[u8; 32]) -> bool {
        let before = self.entries.len();
        self.entries.retain(|(k, _)| k != key);
        self.entries.len() != before
    }

    /// Trusts nobody.
    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

/// Bytes of a SPAKE2 message (Ed25519 group, symmetric: a marker byte and a point).
pub const PAIR_MSG_LEN: usize = 33;
/// Bytes of a pairing confirmation tag (HMAC-SHA256).
pub const CONFIRM_LEN: usize = 32;

/// A random 6-digit pairing code.
pub fn pairing_code() -> String {
    let mut b = [0u8; 4];
    random::fill(&mut b);
    format!("{:06}", u32::from_le_bytes(b) % 1_000_000)
}

/// One side of a SPAKE2 exchange keyed by the pairing code.
pub struct Pairing(Spake2<Ed25519Group>);

impl Pairing {
    /// Starts pairing with `code`; send the returned message to the other side.
    pub fn start(code: &str) -> (Self, [u8; PAIR_MSG_LEN]) {
        let (state, msg) = begin(code, Spake2::<Ed25519Group>::start_symmetric);
        let Ok(msg) = msg.try_into() else {
            unreachable!("an Ed25519 SPAKE2 message is {PAIR_MSG_LEN} bytes");
        };
        (Self(state), msg)
    }

    /// Key shared with the other side if both used the same code (otherwise the keys
    /// differ and the confirmation tags will not match). It is overwritten with zeros
    /// when dropped; the state `spake2` keeps until then (its random scalar) is not.
    pub fn finish(self, peer_msg: &[u8]) -> io::Result<Zeroizing<Vec<u8>>> {
        self.0
            .finish(peer_msg)
            .map(Zeroizing::new)
            .map_err(|_| err("bad pairing message"))
    }
}

/// The SPAKE2 exchange keyed by `code`, the way the protocol runs it (its ASCII digits
/// as the password, the symmetric mode, the identity string), with the random scalar
/// drawn by `start`: from the system's randomness, or from a fixed seed in the test
/// that pins the bytes of a pairing.
fn begin(
    code: &str,
    start: impl FnOnce(&Password, &SpakeId) -> (Spake2<Ed25519Group>, Vec<u8>),
) -> (Spake2<Ed25519Group>, Vec<u8>) {
    let digits: String = code.chars().filter(char::is_ascii_digit).collect();
    start(
        &Password::new(digits.as_bytes()),
        &SpakeId::new(b"prostir pairing v1"),
    )
}

/// Tag proving knowledge of the pairing key, bound to this connection and to `role`.
pub fn confirmation(
    key: &[u8],
    role: &str,
    peer: &PeerInfo,
    own_key: &[u8; 32],
) -> [u8; CONFIRM_LEN] {
    let Ok(mut mac) = Hmac::<Sha256>::new_from_slice(key) else {
        unreachable!("HMAC takes a key of any length");
    };
    mac.update(b"prostir confirm v1");
    mac.update(role.as_bytes());
    mac.update(&peer.binding);
    // Both long-term keys, in a fixed (sorted) order so both sides compute the same.
    let (a, b) = if own_key <= &peer.key {
        (own_key, &peer.key)
    } else {
        (&peer.key, own_key)
    };
    mac.update(a);
    mac.update(b);
    mac.finalize().into_bytes().into()
}

/// Constant-time tag comparison (`subtle`'s, which keeps the compiler from turning it
/// into one that stops at the first difference). Tags of different lengths do not
/// match; their lengths are not secret.
pub fn tags_match(a: &[u8], b: &[u8]) -> bool {
    a.ct_eq(b).into()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::link::Via;

    /// The number of a key of 32 zero bytes (`a_keys_number`).
    pub(crate) const KEY_ID: &str = "66687aadf862bd77";
    /// A confirmation tag from fixed inputs (`a_confirmation_is_the_same_in_every_build`).
    pub(crate) const CONFIRMATION: &str =
        "d693b35a1f421e0c1843dc615b8c6be03bbbf7260a6c3b6f3cc072f1de238c2e";

    // The pairing of `a_pairing_is_the_same_in_every_build`, as PROTOCOL.md shows it.
    pub(crate) const PC_MSG: &str =
        "53af2dac35655f40f511bc2ac6b4261f8dc9e60ddd4cf3d8aa5e4d4c259b1d0ace";
    pub(crate) const HEADSET_MSG: &str =
        "531e2cd860ff8408050b8a35dceb14ac1abd0b94f0fe1392126ea4f827f2b473b5";
    pub(crate) const KEY: &str = "5e5facc988da3b07f4c0a982babde224cdbef25f5a1f6051d87f5ec1c30e7592";
    pub(crate) const HEADSET_TAG: &str =
        "5cad7c5cc68bb70c78155b70512a8caf7a7213c701d72a1da48fe718393cafd5";
    pub(crate) const PC_TAG: &str =
        "f0ecbfec058ffa304fb7c76c7b36e2b3b08dcae836e47b6d8a0c25204be3bc55";

    fn identity(_tag: &str) -> Identity {
        let id = Identity::generate().unwrap();
        // Its text reads as the same key.
        let again = Identity::from_text(&id.to_text()).unwrap();
        assert_eq!((again.private, again.public), (id.private, id.public));
        id
    }

    /// What each side of one connection knows of the other.
    fn peers(a: &Identity, b: &Identity, binding: &[u8]) -> (PeerInfo, PeerInfo) {
        let info = |key| PeerInfo {
            key,
            binding: binding.to_vec(),
            via: Via::Network,
        };
        (info(b.public), info(a.public))
    }

    /// A key's number is the start of its SHA-256, the same every time.
    #[test]
    fn a_keys_number() {
        assert_eq!(to_hex(&key_id(&[0; 32])), KEY_ID);
        assert_eq!(key_id(&[7; 32]), key_id(&[7; 32]));
        assert_ne!(key_id(&[7; 32]), key_id(&[8; 32]));
    }

    #[test]
    fn the_same_code_confirms_both_ways() {
        let (headset, pc) = (identity("h"), identity("p"));
        // `of_pc`: what the headset knows of the PC, and the other way round.
        let (of_pc, of_headset) = peers(&headset, &pc, &[3; 32]);
        let (h, h_msg) = Pairing::start("123 456");
        let (p, p_msg) = Pairing::start("123456");
        let h_key = h.finish(&p_msg).unwrap();
        let p_key = p.finish(&h_msg).unwrap();
        let from_headset = confirmation(&h_key, "headset", &of_pc, &headset.public);
        assert!(tags_match(
            &from_headset,
            &confirmation(&p_key, "headset", &of_headset, &pc.public)
        ));
        let from_pc = confirmation(&p_key, "pc", &of_headset, &pc.public);
        assert!(tags_match(
            &from_pc,
            &confirmation(&h_key, "pc", &of_pc, &headset.public)
        ));
        // Not one role for the other.
        assert!(!tags_match(&from_headset, &from_pc));
    }

    #[test]
    fn wrong_code_does_not_confirm() {
        let (a, b) = (identity("a"), identity("b"));
        let (of_b, of_a) = peers(&a, &b, &[5; 32]);
        let (pa, ma) = Pairing::start("111111");
        let (pb, mb) = Pairing::start("222222");
        let ka = pa.finish(&mb).unwrap();
        let kb = pb.finish(&ma).unwrap();
        assert!(!tags_match(
            &confirmation(&ka, "headset", &of_b, &a.public),
            &confirmation(&kb, "headset", &of_a, &b.public)
        ));
    }

    /// The same code over another connection (a man in the middle runs two) does not
    /// confirm.
    #[test]
    fn a_confirmation_is_bound_to_its_connection() {
        let (a, b) = (identity("c"), identity("d"));
        let (of_b, _) = peers(&a, &b, &[1; 32]);
        let (_, of_a_elsewhere) = peers(&a, &b, &[2; 32]);
        let (pa, ma) = Pairing::start("333333");
        let (pb, mb) = Pairing::start("333333");
        let (ka, kb) = (pa.finish(&mb).unwrap(), pb.finish(&ma).unwrap());
        assert!(!tags_match(
            &confirmation(&ka, "headset", &of_b, &a.public),
            &confirmation(&kb, "headset", &of_a_elsewhere, &b.public)
        ));
    }

    #[test]
    fn a_pairing_code_has_six_digits() {
        let code = pairing_code();
        assert_eq!(code.len(), 6);
        assert!(code.bytes().all(|b| b.is_ascii_digit()));
    }

    /// A key's text is `private public` in hex; anything else is no key.
    #[test]
    fn a_keys_text() {
        let id = Identity::generate().unwrap();
        let text = id.to_text();
        assert_eq!(text.len(), 64 + 1 + 64 + 1);
        assert!(text.ends_with(&format!(" {}\n", to_hex(&id.public))));
        assert_ne!(
            Identity::generate().unwrap().public,
            id.public,
            "new each time"
        );
        // The private key of one pair with the public key of another.
        let other = Identity::generate().unwrap();
        let mismatched = format!("{} {}\n", &text[..64], to_hex(&other.public));
        for broken in [
            "",
            "broken\n",
            &text[..64],
            &text[..100],
            &text.replace(' ', ""),
            &mismatched,
        ] {
            assert!(Identity::from_text(broken).is_none(), "{broken:?}");
        }
        let again = Identity::from_text(&text).unwrap();
        assert_eq!((again.private, again.public), (id.private, id.public));
    }

    /// The X25519 public keys of low order, in each of their encodings: 0 and 1, the
    /// two points of order 8, and p - 1, p and p + 1 (where p = 2^255 - 19), then the
    /// same with the top bit set, which X25519 ignores. The list is the one libsodium
    /// and others refuse.
    pub(crate) const LOW_ORDER: [&str; 14] = [
        "0000000000000000000000000000000000000000000000000000000000000000",
        "0100000000000000000000000000000000000000000000000000000000000000",
        "e0eb7a7c3b41b8ae1656e3faf19fc46ada098deb9c32b1fd866205165f49b800",
        "5f9c95bca3508c24b1d0b1559c83ef5b04445cc4581c8e86d8224eddd09f1157",
        "ecffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f",
        "edffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f",
        "eeffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f",
        "0000000000000000000000000000000000000000000000000000000000000080",
        "0100000000000000000000000000000000000000000000000000000000000080",
        "e0eb7a7c3b41b8ae1656e3faf19fc46ada098deb9c32b1fd866205165f49b880",
        "5f9c95bca3508c24b1d0b1559c83ef5b04445cc4581c8e86d8224eddd09f11d7",
        "ecffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff",
        "edffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff",
        "eeffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff",
    ];

    /// Each key of low order is found so, and X25519 of it with any private key, an
    /// honest device's too, is all zeros: the secret a key exchange with it would give.
    /// Honest public keys, and a point of large order, are not of low order.
    #[test]
    fn keys_of_low_order_are_found() {
        let honest = Identity::generate().unwrap();
        for hex in LOW_ORDER {
            let key = from_hex::<32>(hex).unwrap();
            assert!(low_order(&key), "{hex}");
            assert_eq!(x25519(&honest.private, &key), Some([0; 32]), "{hex}");
            // The same with the second implementation the tests use.
            let dalek = curve25519_dalek::MontgomeryPoint(key).mul_clamped([0x77; 32]);
            assert_eq!(dalek.to_bytes(), [0; 32], "{hex}");
        }
        for _ in 0..32 {
            let other = Identity::generate().unwrap();
            assert!(!low_order(&other.public));
            assert_ne!(x25519(&honest.private, &other.public), Some([0; 32]));
        }
        // 9 is the base point, of prime order.
        let mut nine = [0; 32];
        nine[0] = 9;
        assert!(!low_order(&nine));
    }

    /// A key of low order is never trusted: not added, and left out of a store's text.
    #[test]
    fn a_key_of_low_order_is_never_trusted() {
        let mut t = TrustStore::default();
        assert!(t.add([1; 32], "honest"));
        for hex in LOW_ORDER {
            let key = from_hex::<32>(hex).unwrap();
            assert!(!t.add(key, "low"), "{hex}");
            assert!(!t.contains(&key));
        }
        assert_eq!(t.len(), 1);
        let text = format!("{} low\n{} honest\n", LOW_ORDER[2], to_hex(&[1; 32]));
        assert_eq!(
            TrustStore::parse(&text).entries(),
            [([1; 32], "honest".to_owned())]
        );
    }

    /// Every change of the store is in its text: the store its text holds has the same
    /// keys, in the same order, with the same labels.
    #[test]
    fn trust_store_round_trips() {
        let mut t = TrustStore::default();
        let in_text = |t: &TrustStore| {
            let back = TrustStore::parse(&t.to_text());
            assert_eq!(&back, t, "the text says what the store says");
            back
        };
        assert!(t.is_empty());
        assert_eq!(t.len(), 0);
        assert!(t.entries().is_empty());
        assert_eq!(t.to_text(), "");

        t.add([1; 32], "Quest 3");
        t.add([2; 32], "Quest 3S");
        t.add([3; 32], "spare\nline");
        let back = in_text(&t);
        assert!(!back.is_empty());
        assert_eq!(back.len(), 3);
        assert_eq!(
            back.entries(),
            [
                ([1; 32], "Quest 3".to_owned()),
                ([2; 32], "Quest 3S".to_owned()),
                ([3; 32], "spare line".to_owned()),
            ],
            "oldest first, a label on one line"
        );
        assert_eq!(back.label(&[2; 32]), Some("Quest 3S"));

        // Added again: one entry, the new label, now the newest; the others stay.
        t.add([1; 32], "Quest 3 (work)");
        assert_eq!(
            in_text(&t).entries(),
            [
                ([2; 32], "Quest 3S".to_owned()),
                ([3; 32], "spare line".to_owned()),
                ([1; 32], "Quest 3 (work)".to_owned()),
            ]
        );

        // Removed: that one goes, the others stay.
        assert!(t.remove(&[2; 32]));
        let back = in_text(&t);
        assert_eq!(back.len(), 2);
        assert!(!back.contains(&[2; 32]));
        assert!(back.contains(&[1; 32]) && back.contains(&[3; 32]));
        // Removing a key that is not there changes nothing.
        assert!(!t.remove(&[9; 32]));
        assert_eq!(in_text(&t).len(), 2);

        t.clear();
        assert!(in_text(&t).is_empty());
        // Lines that do not start with a key are left out; a key alone has no label.
        let odd = TrustStore::parse(&format!("nothex label\n\n{}\n", to_hex(&[4; 32])));
        assert_eq!(odd.entries(), [([4; 32], String::new())]);
    }

    /// Two tags that differ anywhere, by one bit or by several, do not match, even
    /// where the differences would cancel each other out if they were added up.
    #[test]
    fn tags_match_rejects_cancelling_differences() {
        let a = [0x5au8; CONFIRM_LEN];
        assert!(tags_match(&a, &a));
        let mut b = a;
        b[0] ^= 0x01;
        b[7] ^= 0x01;
        assert!(!tags_match(&a, &b), "two equal differences");
        let mut c = a;
        c[3] ^= 0xf0;
        c[4] ^= 0x0f;
        c[5] ^= 0xff;
        assert!(!tags_match(&a, &c), "three differences that cancel out");
        for byte in 0..CONFIRM_LEN {
            for bit in 0..8 {
                let mut d = a;
                d[byte] ^= 1 << bit;
                assert!(!tags_match(&a, &d), "byte {byte}, bit {bit}");
            }
        }
        assert!(!tags_match(&a, &a[..CONFIRM_LEN - 1]), "a shorter tag");
    }

    /// The confirmation tag is part of the protocol: a PC and a headset of different
    /// builds compute it the same way. The long-term keys go in sorted, so it does not
    /// matter which side is which.
    #[test]
    fn a_confirmation_is_the_same_in_every_build() {
        let low = PeerInfo {
            key: [1; 32],
            binding: vec![4; 32],
            via: Via::Network,
        };
        let high = PeerInfo {
            key: [2; 32],
            ..low.clone()
        };
        let tag = confirmation(b"shared key", "headset", &high, &[1; 32]);
        assert_eq!(to_hex(&tag), CONFIRMATION);
        assert_eq!(tag, confirmation(b"shared key", "headset", &low, &[2; 32]));
    }

    /// Randomness that hands out the bytes of a seed in order and has no more: a
    /// pairing started with it comes out the same every time, and a library that drew
    /// more than its seed (or drew in another way) would fail the test that uses it.
    struct Seeded<'a>(&'a [u8]);

    impl rand_core::RngCore for Seeded<'_> {
        fn next_u32(&mut self) -> u32 {
            rand_core::impls::next_u32_via_fill(self)
        }

        fn next_u64(&mut self) -> u64 {
            rand_core::impls::next_u64_via_fill(self)
        }

        fn fill_bytes(&mut self, dest: &mut [u8]) {
            let (now, rest) = self.0.split_at(dest.len());
            dest.copy_from_slice(now);
            self.0 = rest;
        }

        fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), rand_core::Error> {
            self.fill_bytes(dest);
            Ok(())
        }
    }

    impl rand_core::CryptoRng for Seeded<'_> {}

    /// One side of a pairing whose random scalar comes from `seed` (the library takes
    /// 64 bytes and reduces them modulo the group's order), and its message.
    fn seeded(code: &str, seed: &[u8; 64]) -> (Pairing, Vec<u8>) {
        let (state, msg) = begin(code, |password, id| {
            Spake2::<Ed25519Group>::start_symmetric_with_rng(password, id, Seeded(seed))
        });
        (Pairing(state), msg)
    }

    /// The bytes of a pairing are part of the protocol: a PC and a headset of different
    /// builds, and of different versions of the `spake2` crate, have to make the same
    /// messages and derive the same key and tags from them. Each side's random scalar
    /// comes from a fixed seed, and each side finishes with the other's message as the
    /// vectors have it, not as this build made it: a PC of this build pairs with a
    /// headset of the build that wrote the vectors, and the other way round. PROTOCOL.md
    /// has the same values. None of them may change without a new protocol revision.
    #[test]
    fn a_pairing_is_the_same_in_every_build() {
        let pc_seed: [u8; 64] = std::array::from_fn(|i| i as u8);
        let headset_seed: [u8; 64] = std::array::from_fn(|i| 0x40 + i as u8);
        // The code as the PC reads it from a dialog, and as the headset shows it.
        let (pc, pc_msg) = seeded("123456", &pc_seed);
        let (headset, headset_msg) = seeded("123 456", &headset_seed);
        assert_eq!(to_hex(&pc_msg), PC_MSG);
        assert_eq!(to_hex(&headset_msg), HEADSET_MSG);

        let pc_key = pc
            .finish(&from_hex::<PAIR_MSG_LEN>(HEADSET_MSG).unwrap())
            .unwrap();
        let headset_key = headset
            .finish(&from_hex::<PAIR_MSG_LEN>(PC_MSG).unwrap())
            .unwrap();
        assert_eq!(to_hex(&pc_key), KEY);
        assert_eq!(to_hex(&headset_key), KEY);

        // The connection: both long-term keys and the handshake hash.
        let (pc_static, headset_static) = ([1; 32], [2; 32]);
        let peer = |key| PeerInfo {
            key,
            binding: vec![4; 32],
            via: Via::Network,
        };
        let (of_pc, of_headset) = (peer(pc_static), peer(headset_static));
        let headset_tag = confirmation(&headset_key, "headset", &of_pc, &headset_static);
        let pc_tag = confirmation(&pc_key, "pc", &of_headset, &pc_static);
        assert_eq!(to_hex(&headset_tag), HEADSET_TAG);
        assert_eq!(to_hex(&pc_tag), PC_TAG);
        // What each side checks the other's tag against.
        assert_eq!(
            headset_tag,
            confirmation(&pc_key, "headset", &of_headset, &pc_static)
        );
        assert_eq!(
            pc_tag,
            confirmation(&headset_key, "pc", &of_pc, &headset_static)
        );
    }

    /// A key's fingerprint is the hex of its first six bytes: what the lists show and
    /// what a device is told apart by when one is named to forget.
    #[test]
    fn a_fingerprint_is_the_start_of_the_key() {
        let mut key = [0u8; 32];
        for (i, b) in key.iter_mut().enumerate() {
            *b = 0xa0 + i as u8;
        }
        assert_eq!(fingerprint(&key), "a0a1a2a3a4a5");
        assert_ne!(fingerprint(&key), fingerprint(&[0; 32]));
    }
}
