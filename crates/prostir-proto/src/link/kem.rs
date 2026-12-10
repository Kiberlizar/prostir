//! ML-KEM-768 (FIPS 203), the post-quantum half of the handshake (see [`super::tcp`]):
//! the headset makes a key pair for each connection and sends its encapsulation key;
//! the PC checks the key, encapsulates a secret to it and sends the ciphertext; the
//! headset decapsulates it. The secret goes into Noise as its pre-shared key.
//!
//! The code is `libcrux-ml-kem`'s portable one, called by name: the crate's build turns
//! its NEON (aarch64) and AVX2 (x86_64) code on by itself, and this module never calls
//! it. The randomness is the system's (`getrandom`).
//!
//! What this module holds of the secrets it wipes once they are used: the decapsulation
//! key, the shared secret and the randomness they came from. That is only part of it:
//! copies the library makes on the stack while it computes are out of reach (it wipes
//! nothing), and `snow` keeps its own copy of the shared secret as the pre-shared key
//! (in its handshake state) and never zeroes it.

use std::io;

use libcrux_ml_kem::mlkem768::{
    MlKem768Ciphertext, MlKem768PrivateKey, MlKem768PublicKey, portable,
};

/// Bytes of an encapsulation key.
pub const ENCAPSULATION_KEY: usize = 1184;
/// Bytes of a ciphertext.
pub const CIPHERTEXT: usize = 1088;
/// Bytes of the shared secret: as many as a Noise pre-shared key.
pub const SECRET: usize = 32;
/// Bytes of randomness for a key pair (`d` and `z` of FIPS 203).
const SEED: usize = 64;
/// Bytes of randomness for an encapsulation (`m`).
const COIN: usize = 32;

fn err(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what)
}

fn random<const N: usize>() -> io::Result<[u8; N]> {
    let mut bytes = [0u8; N];
    getrandom::fill(&mut bytes).map_err(|e| io::Error::other(format!("system randomness: {e}")))?;
    Ok(bytes)
}

/// Overwrites `bytes` with zeros, in a way the compiler does not leave out.
fn wipe(bytes: &mut [u8]) {
    bytes.fill(0);
    std::hint::black_box(bytes);
}

/// The secret both sides end up with, wiped when it goes.
pub struct Secret([u8; SECRET]);

impl Secret {
    pub fn bytes(&self) -> &[u8; SECRET] {
        &self.0
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        wipe(&mut self.0);
    }
}

/// The headset's key pair for one connection. Its decapsulation key is wiped when it
/// goes, used or not.
pub struct KeyPair {
    dk: Box<MlKem768PrivateKey>,
    ek: Box<MlKem768PublicKey>,
}

impl KeyPair {
    /// A new key pair from the system's randomness.
    pub fn generate() -> io::Result<Self> {
        let mut seed = random::<SEED>()?;
        let pair = Self::from_seed(&seed);
        wipe(&mut seed);
        Ok(pair)
    }

    /// The key pair FIPS 203 makes of `d || z` (tests pin it).
    pub(crate) fn from_seed(seed: &[u8; SEED]) -> Self {
        let (dk, ek) = portable::generate_key_pair(*seed).into_parts();
        Self {
            dk: Box::new(dk),
            ek: Box::new(ek),
        }
    }

    /// What the headset sends.
    pub fn encapsulation_key(&self) -> &[u8; ENCAPSULATION_KEY] {
        self.ek.as_slice()
    }

    /// The secret in `ciphertext`. A ciphertext that was changed on the way gives
    /// another secret, not an error (FIPS 203's implicit rejection): the handshake
    /// fails at the next message instead. Only a ciphertext of another length is an
    /// error here.
    pub fn decapsulate(self, ciphertext: &[u8]) -> io::Result<Secret> {
        let ciphertext = MlKem768Ciphertext::try_from(ciphertext)
            .map_err(|_| err("an ML-KEM ciphertext of another length"))?;
        Ok(Secret(portable::decapsulate(&self.dk, &ciphertext)))
    }
}

impl KeyPair {
    /// Overwrites the decapsulation key with an empty one, in place (its bytes are the
    /// library's own).
    fn wipe(&mut self) {
        *self.dk = MlKem768PrivateKey::default();
        std::hint::black_box(&mut *self.dk);
    }
}

impl Drop for KeyPair {
    fn drop(&mut self) {
        self.wipe();
    }
}

/// The PC's side: a secret encapsulated to the headset's key, as the ciphertext that
/// goes back and the secret. A key that is not one (another length, or a number in it
/// not below the modulus: FIPS 203, 7.2) is an error.
pub fn encapsulate(key: &[u8]) -> io::Result<([u8; CIPHERTEXT], Secret)> {
    let mut coin = random::<COIN>()?;
    let sealed = encapsulate_with(key, &coin);
    wipe(&mut coin);
    sealed
}

/// [`encapsulate`] with its randomness given (tests pin it).
pub(crate) fn encapsulate_with(
    key: &[u8],
    coin: &[u8; COIN],
) -> io::Result<([u8; CIPHERTEXT], Secret)> {
    let key = MlKem768PublicKey::try_from(key)
        .map_err(|_| err("an ML-KEM encapsulation key of another length"))?;
    if !portable::validate_public_key(&key) {
        return Err(err("not an ML-KEM-768 encapsulation key"));
    }
    let (ciphertext, secret) = portable::encapsulate(&key, *coin);
    Ok((ciphertext.into(), Secret(secret)))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::secure::to_hex;
    use ml_kem::{Decapsulate, KeyExport, MlKem768};
    use shake::{ExtendableOutput, Shake128, Update, XofReader};

    type Theirs = ml_kem::DecapsulationKey<MlKem768>;
    type TheirKey = ml_kem::EncapsulationKey<MlKem768>;

    /// The vectors of `ml-kem-768.txt`: each its fields, by name.
    fn vectors() -> Vec<Vec<(&'static str, &'static str)>> {
        let mut all = vec![Vec::new()];
        for line in include_str!("ml-kem-768.txt").lines() {
            if line.is_empty() {
                all.push(Vec::new());
            } else if !line.starts_with('#') {
                let (name, value) = line.split_once(" = ").unwrap();
                all.last_mut().unwrap().push((name, value));
            }
        }
        all.retain(|v| !v.is_empty());
        all
    }

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    /// Known answers of FIPS 203 (NIST's ACVP vectors, and C2SP/CCTV's for a
    /// comparison that would stop at a zero byte): key pairs and encapsulations from
    /// given randomness, decapsulations, implicit rejection (a ciphertext no
    /// encapsulation made gives the key FIPS 203 says, not an error), and the check
    /// of an encapsulation key.
    #[test]
    fn known_answers() {
        let mut kinds = [0; 4];
        for v in vectors() {
            let get = |name: &str| v.iter().find(|(n, _)| *n == name).map(|(_, x)| hex(x));
            let all = |name: &str| get(name).unwrap();
            if let (Some(d), Some(z)) = (get("d"), get("z")) {
                let pair = KeyPair::from_seed(&[d, z].concat().try_into().unwrap());
                assert_eq!(pair.encapsulation_key().as_slice(), all("ek"));
                assert_eq!(pair.dk.as_slice().as_slice(), all("dk"));
                kinds[0] += 1;
            } else if let Some(m) = get("m") {
                let (c, k) = encapsulate_with(&all("ek"), &m.try_into().unwrap()).unwrap();
                assert_eq!(c.as_slice(), all("c"));
                assert_eq!(k.bytes().as_slice(), all("k"));
                kinds[1] += 1;
            } else if let Some(c) = get("c") {
                let pair = KeyPair {
                    dk: Box::new(MlKem768PrivateKey::try_from(all("dk").as_slice()).unwrap()),
                    ek: Box::default(),
                };
                assert_eq!(pair.decapsulate(&c).unwrap().bytes().as_slice(), all("k"));
                kinds[2] += 1;
            } else {
                let valid = v.contains(&("valid", "yes"));
                assert_eq!(encapsulate(&all("ek")).is_ok(), valid);
                kinds[3] += 1;
            }
        }
        assert_eq!(kinds, [2, 2, 3, 2]);
    }

    /// SHAKE-128 of everything `accumulated_known_answers` makes.
    pub(crate) const ACCUMULATED: &str =
        "8a518cc63da366322a8e7a818c7a0d63483cb3528d34a4cf42f35d5ad73f22fc";

    /// The accumulated vectors of C2SP/CCTV's author, for FIPS 203 as it was
    /// published (CCTV's own are of its draft), as Go's `crypto/mlkem` checks them:
    /// 10 000 key pairs, encapsulations, and decapsulations of a random ciphertext,
    /// their inputs drawn from SHAKE-128 of nothing and their outputs hashed with
    /// SHAKE-128.
    #[test]
    fn accumulated_known_answers() {
        let mut draw = Shake128::default().finalize_xof();
        let mut sum = Shake128::default();
        for _ in 0..10_000 {
            let mut seed = [0u8; SEED];
            draw.read(&mut seed);
            let pair = KeyPair::from_seed(&seed);
            let ek = *pair.encapsulation_key();
            sum.update(&ek);
            let mut coin = [0u8; COIN];
            draw.read(&mut coin);
            let (ct, k) = encapsulate_with(&ek, &coin).unwrap();
            sum.update(&ct);
            sum.update(k.bytes());
            let again = KeyPair::from_seed(&seed).decapsulate(&ct).unwrap();
            assert_eq!(again.bytes(), k.bytes());
            let mut random_ct = [0u8; CIPHERTEXT];
            draw.read(&mut random_ct);
            sum.update(pair.decapsulate(&random_ct).unwrap().bytes());
        }
        let mut hash = [0u8; 32];
        sum.finalize_xof().read(&mut hash);
        assert_eq!(to_hex(&hash), ACCUMULATED);
    }

    /// Another implementation (RustCrypto's `ml-kem`) reads what this one makes, and
    /// this one what it makes, from the same randomness and from the system's.
    #[test]
    fn a_second_implementation_agrees() {
        let mut draw = Shake128::default().chain(b"prostir").finalize_xof();
        for _ in 0..100 {
            let mut seed = [0u8; SEED];
            draw.read(&mut seed);
            let mut coin = [0u8; COIN];
            draw.read(&mut coin);
            // Their encapsulation to our key, our decapsulation.
            let ours = KeyPair::from_seed(&seed);
            let theirs = Theirs::from_seed(seed.into());
            assert_eq!(
                ours.encapsulation_key().as_slice(),
                theirs.encapsulation_key().to_bytes().as_slice()
            );
            let key = TheirKey::new(&(*ours.encapsulation_key()).into()).unwrap();
            let (ct, k) = key.encapsulate_deterministic(&coin.into());
            assert_eq!(ours.decapsulate(&ct).unwrap().bytes(), k.as_slice());
            // Our encapsulation to their key, their decapsulation.
            let (ct, k) = encapsulate(&theirs.encapsulation_key().to_bytes()).unwrap();
            assert_eq!(theirs.decapsulate(&ct.into()).as_slice(), k.bytes());
            let (ct, k) = encapsulate_with(&theirs.encapsulation_key().to_bytes(), &coin).unwrap();
            assert_eq!(theirs.decapsulate(&ct.into()).as_slice(), k.bytes());
        }
        // A key pair from the system's randomness.
        for _ in 0..10 {
            let ours = KeyPair::generate().unwrap();
            let key = TheirKey::new(&(*ours.encapsulation_key()).into()).unwrap();
            let (ct, k) = key.encapsulate_deterministic(&random::<COIN>().unwrap().into());
            assert_eq!(ours.decapsulate(&ct).unwrap().bytes(), k.as_slice());
        }
    }

    /// A key with a number not below the modulus (3329) is refused before anything
    /// is encapsulated to it (FIPS 203, 7.2), as are a key and a ciphertext of
    /// another length.
    #[test]
    fn a_key_that_is_not_one_is_refused() {
        let pair = KeyPair::from_seed(&[7; SEED]);
        let good = *pair.encapsulation_key();
        assert!(encapsulate(&good).is_ok());
        for (at, high) in [(0, 0x0d), (0, 0x0f), (1150, 0x0f)] {
            // Two numbers of 12 bits in three bytes: the first one made 3329 or more.
            let mut bad = good;
            bad[at] = 0xff;
            bad[at + 1] = (bad[at + 1] & 0xf0) | high;
            let e = encapsulate(&bad).err().expect("refused");
            assert_eq!(e.kind(), io::ErrorKind::InvalidData);
        }
        assert!(encapsulate(&good[1..]).is_err());
        assert!(encapsulate(&[good.as_slice(), &[0]].concat()).is_err());
        assert!(pair.decapsulate(&[0; CIPHERTEXT - 1]).is_err());
    }

    /// What dropping a key pair does to its decapsulation key, on one still here to
    /// look at: zeros in its place.
    #[test]
    fn the_decapsulation_key_is_wiped() {
        let mut pair = KeyPair::from_seed(&[9; SEED]);
        assert!(pair.dk.as_slice().iter().any(|b| *b != 0));
        pair.wipe();
        assert!(pair.dk.as_slice().iter().all(|b| *b == 0));
    }
}
