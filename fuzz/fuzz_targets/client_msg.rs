//! One message from the headset: the fuzzer's first byte its tag, the rest its payload,
//! read as the PC reads it in the session (`Open` into the headset's state). Never a
//! panic; a message that reads is written to bytes that read as the same message
//! (whatever tail it came with is not written), and a state read from `Open` is
//! written to an `Open` that reads as the same state.
#![no_main]

use libfuzzer_sys::fuzz_target;
use prostir_fuzz::{Records, message};
use prostir_proto::ClientMsg;
use prostir_proto::link::Class;
use prostir_proto::packet::{self, lane};
use prostir_proto::state::HeadsetState;

/// The message as it comes out of packets made of its own encoding.
fn again(msg: &ClientMsg) -> ClientMsg {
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
    let mut packets = ClientMsg::assembler();
    packets.set_limits(ClientMsg::limits(true));
    let mut back = None;
    for r in &out.0 {
        back = packets.push(r).unwrap();
    }
    ClientMsg::from_message(back.unwrap()).unwrap().unwrap()
}

fuzz_target!(|data: &[u8]| {
    let Some((&tag, payload)) = data.split_first() else {
        return;
    };
    let mut packets = ClientMsg::assembler();
    packets.set_limits(ClientMsg::limits(true));
    let Some(m) = message(&mut packets, tag, payload) else {
        return;
    };
    let Ok(Some(msg)) = ClientMsg::from_message(m) else {
        return;
    };
    assert_eq!(again(&msg), msg);
    if let ClientMsg::Open { parts } = &msg
        && let Ok(state) = HeadsetState::from_open(parts)
    {
        let ClientMsg::Open { parts } = state.open().unwrap() else {
            panic!("not Open");
        };
        assert_eq!(HeadsetState::from_open(&parts).unwrap(), state);
    }
});
