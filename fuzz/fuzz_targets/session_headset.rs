//! What the headset reads from a PC in the session: the fuzzer's bytes as records (see
//! `prostir_fuzz::records`), put together into messages with the session's limits, each
//! read, `Snapshot` into the PC's state and every part after it applied to that state.
//! Never a panic.
#![no_main]

use libfuzzer_sys::fuzz_target;
use prostir_fuzz::records;
use prostir_proto::HostMsg;
use prostir_proto::state::PcState;

fuzz_target!(|data: &[u8]| {
    let mut packets = HostMsg::assembler();
    packets.set_limits(HostMsg::limits(true));
    let mut state = PcState::default();
    for record in records(data) {
        match packets.push(record) {
            Ok(Some(m)) => match HostMsg::from_message(m) {
                Ok(Some(HostMsg::Snapshot { parts })) => {
                    if let Ok(s) = PcState::from_snapshot(&parts) {
                        state = s;
                    }
                }
                Ok(Some(msg)) => {
                    let _ = state.apply(&msg);
                }
                Ok(None) => {}
                Err(_) => return,
            },
            Ok(None) => {}
            Err(_) => return,
        }
    }
});
