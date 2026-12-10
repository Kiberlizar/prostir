//! The headset's side of the encrypted handshake (`NoiseTcp::connect`) over loopback,
//! the fuzzer's bytes being all the PC answers, then the end of the connection: an
//! error, never a panic. Before any trust: the headset connects to whatever answered
//! its discovery query.
#![no_main]

use std::io::Write;
use std::net::{Shutdown, TcpStream};
use std::sync::Arc;

use libfuzzer_sys::fuzz_target;
use prostir_fuzz::{identity, listener};
use prostir_proto::link::tcp::{NoiseTcp, Plain};

fuzz_target!(|data: &[u8]| {
    if data.len() > 200 * 1024 {
        return;
    }
    let (l, addr) = listener();
    let Ok(headset) = TcpStream::connect(addr) else {
        return;
    };
    let (mut pc, _) = l.accept().unwrap();
    pc.write_all(data).unwrap();
    pc.shutdown(Shutdown::Write).unwrap();
    assert!(NoiseTcp::connect(headset, identity(), Arc::new(Plain), |_| true).is_err());
});
