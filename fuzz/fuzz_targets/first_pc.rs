//! What the PC reads from a headset it does not trust yet, after the encrypted
//! handshake (anyone can complete it): the fuzzer's bytes as records (see
//! `prostir_fuzz::records`), read as the hello (one byte stream across records), then
//! as packets of messages with the limits from before the session (pairing, `Open`).
//! Never a panic.
#![no_main]

use libfuzzer_sys::fuzz_target;
use prostir_fuzz::{receiver, records};
use prostir_proto::ClientMsg;
use prostir_proto::handshake::{self, First};
use prostir_proto::state::HeadsetState;

fuzz_target!(|data: &[u8]| {
    let mut rx = receiver(&records(data));
    let Ok(First::Hello {
        alone: true, app, ..
    }) = handshake::read_first(&mut *rx)
    else {
        return;
    };
    let _ = (
        prostir_proto::same_revision(&app),
        prostir_proto::revision_of(&app),
    );
    let mut packets = ClientMsg::assembler();
    while let Ok(msg) = ClientMsg::recv(&mut *rx, &mut packets) {
        if let ClientMsg::Open { parts } = msg {
            let _ = HeadsetState::from_open(&parts);
        }
    }
});
