//! ML-KEM-768 with bytes from a peer not trusted yet: the PC's encapsulation to the
//! headset's key (first byte even; anyone can encrypt the first handshake message's
//! payload), the headset's decapsulation of the PC's ciphertext (odd). An error or a
//! secret, never a panic.
#![no_main]

use libfuzzer_sys::fuzz_target;
use prostir_proto::link::kem;

fuzz_target!(|data: &[u8]| {
    let Some((&which, bytes)) = data.split_first() else {
        return;
    };
    if which % 2 == 0 {
        let _ = kem::encapsulate(bytes);
    } else if let Ok(pair) = kem::KeyPair::generate() {
        let _ = pair.decapsulate(bytes);
    }
});
