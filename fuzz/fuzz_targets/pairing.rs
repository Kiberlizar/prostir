//! A SPAKE2 message as either side reads it from a peer it does not trust yet
//! (`Pairing::finish`): an error or a key, never a panic.
#![no_main]

use libfuzzer_sys::fuzz_target;
use prostir_proto::secure::Pairing;

fuzz_target!(|data: &[u8]| {
    let (pairing, _) = Pairing::start("123456");
    let _ = pairing.finish(data);
});
