//! The PC's side of the encrypted handshake (`NoiseTcp::accept`) over loopback, the
//! fuzzer's bytes being all a headset sends (its frames: a length, then a Noise
//! message), then the end of the connection: an error, never a panic. Before any
//! trust: anyone on the network can connect.
#![no_main]

use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::Arc;

use libfuzzer_sys::fuzz_target;
use prostir_fuzz::{identity, listener};
use prostir_proto::link::tcp::{NoiseTcp, Plain};

fuzz_target!(|data: &[u8]| {
    // More than the socket's buffers hold would wait for ever: the frames are at most
    // 64 KiB each, and a handshake has three.
    if data.len() > 200 * 1024 {
        return;
    }
    let (l, addr) = listener();
    let Ok(mut headset) = TcpStream::connect(addr) else {
        return;
    };
    headset.write_all(data).unwrap();
    headset.shutdown(Shutdown::Write).unwrap();
    let (pc, _) = l.accept().unwrap();
    // The headset's frames end before the third message is whole: never a link (a
    // valid third message needs keys the fuzzer cannot make).
    let accepted = NoiseTcp::accept(pc, identity(), Arc::new(Plain));
    assert!(accepted.is_err());
    let _ = headset.read_to_end(&mut Vec::new());
});
