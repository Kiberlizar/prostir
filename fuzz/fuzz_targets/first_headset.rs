//! What the headset reads from a PC it does not trust yet, after the encrypted
//! handshake: the fuzzer's bytes as records (see `prostir_fuzz::records`), read as the
//! PC's answer to the hello (a welcome, or an error and `Incompatible`, as one byte
//! stream across records), then as packets of messages with the limits from before the
//! session (pairing). Never a panic.
#![no_main]

use libfuzzer_sys::fuzz_target;
use prostir_fuzz::{receiver, records};
use prostir_proto::HostMsg;
use prostir_proto::handshake::{self, Answer};

fuzz_target!(|data: &[u8]| {
    let mut rx = receiver(&records(data));
    match handshake::read_answer(&mut *rx) {
        Ok(Answer::Welcome { .. }) => {}
        Ok(Answer::Incompatible { protocol, app }) => {
            let _ = prostir_proto::peer_is_newer(protocol, &app);
            return;
        }
        Err(_) => return,
    }
    let mut packets = HostMsg::assembler();
    while HostMsg::recv(&mut *rx, &mut packets).is_ok() {}
});
