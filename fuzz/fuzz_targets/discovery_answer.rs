//! A discovery answer as the headset reads it from any datagram (any PC on the network
//! answers, before any trust): never a panic, and an answer that reads is written back
//! to one that reads the same.
#![no_main]

use libfuzzer_sys::fuzz_target;
use prostir_proto::discovery::{Answer, AnswerRef};

fuzz_target!(|data: &[u8]| {
    if let Some(a) = AnswerRef::read(data) {
        let _ = a.from_pc(&[7; 32]);
        let owned = Answer::decode(data).unwrap();
        assert_eq!(Answer::decode(&owned.encode()), Some(owned));
    }
});
