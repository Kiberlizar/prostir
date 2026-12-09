//! One message from the PC: the fuzzer's first byte its tag, the rest its payload, read
//! as the headset reads it in the session (`Snapshot` into the PC's state). Never a
//! panic; a message that reads is written to bytes that read as the same message, and
//! a state read from `Snapshot` is written to a `Snapshot` that reads as the same state.
#![no_main]

use libfuzzer_sys::fuzz_target;
use prostir_fuzz::{Records, message};
use prostir_proto::HostMsg;
use prostir_proto::link::Class;
use prostir_proto::packet::{self, lane};
use prostir_proto::request::{Asked, Command};
use prostir_proto::state::PcState;

/// The message as it comes out of packets made of its own encoding.
fn again(msg: &HostMsg) -> HostMsg {
    let mut out = Records::default();
    let encoded = msg.clone().encode().unwrap();
    packet::send_whole(
        &mut out,
        lane::CONTROL,
        Class::Reliable,
        encoded,
        packet::FRAGMENT,
    )
    .unwrap();
    let mut packets = HostMsg::assembler();
    packets.set_limits(HostMsg::limits(true));
    let mut back = None;
    for r in &out.0 {
        back = packets.push(r).unwrap();
    }
    HostMsg::from_message(back.unwrap()).unwrap().unwrap()
}

fuzz_target!(|data: &[u8]| {
    let Some((&tag, payload)) = data.split_first() else {
        return;
    };
    let mut packets = HostMsg::assembler();
    packets.set_limits(HostMsg::limits(true));
    let Some(m) = message(&mut packets, tag, payload) else {
        return;
    };
    let Ok(Some(msg)) = HostMsg::from_message(m) else {
        return;
    };
    assert_eq!(again(&msg), msg);
    match &msg {
        HostMsg::Snapshot { parts } => {
            if let Ok(state) = PcState::from_snapshot(parts) {
                let HostMsg::Snapshot { parts } = state.snapshot().unwrap() else {
                    panic!("not a snapshot");
                };
                assert_eq!(PcState::from_snapshot(&parts).unwrap(), state);
            }
        }
        HostMsg::Command {
            asked: Asked::Known(Command::Place { at: Some(at), .. }),
            ..
        } => {
            let _ = at.in_range();
        }
        _ => {}
    }
});
