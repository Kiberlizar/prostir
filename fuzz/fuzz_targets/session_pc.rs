//! What the PC reads from a headset in the session: the fuzzer's bytes as records (see
//! `prostir_fuzz::records`), put together into messages with the session's limits (many
//! lanes, large messages), each read, `Open` into the headset's state and every part
//! after it applied to that state. Never a panic.
#![no_main]

use libfuzzer_sys::fuzz_target;
use prostir_fuzz::records;
use prostir_proto::ClientMsg;
use prostir_proto::state::HeadsetState;

fuzz_target!(|data: &[u8]| {
    let mut packets = ClientMsg::assembler();
    packets.set_limits(ClientMsg::limits(true));
    let mut state = HeadsetState::default();
    for record in records(data) {
        match packets.push(record) {
            Ok(Some(m)) => match ClientMsg::from_message(m) {
                Ok(Some(ClientMsg::Open { parts })) => {
                    if let Ok(s) = HeadsetState::from_open(&parts) {
                        state = s;
                    }
                }
                Ok(Some(msg)) => {
                    let _ = state.apply(msg);
                }
                Ok(None) => {}
                Err(_) => return,
            },
            Ok(None) => {}
            Err(_) => return,
        }
    }
});
