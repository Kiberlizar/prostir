//! The keys of a connection change every [`REKEY_EVERY`] records in each direction,
//! counted by both sides. The end-to-end build changes them every 64 records, so a
//! session crosses that limit many times within seconds.

use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use prostir_proto::link::tcp::REKEY_EVERY;
use prostir_proto::request::Request;
use prostir_testkit::{FakeHeadset, View};

use crate::pc::{Options, Pc, TestDir};
use crate::{SOON, START, TWO_MONITORS, session, worn};

/// The limit this build was made with: small, or nothing here crosses it.
fn small_limit() -> u64 {
    assert_eq!(
        REKEY_EVERY, 64,
        "run with `cargo e2e`: it builds with keys that change often"
    );
    REKEY_EVERY
}

/// Sound from the microphone takes the headset's records past three key changes, the
/// streams take the PC's past many more, and the session goes on: each side opened
/// every record of the other.
#[test]
fn a_session_goes_on_across_key_changes() {
    let every = small_limit();
    let (_dir, pc, _keys, mut headset) = session("rekey", &Options::default());
    headset.send_mic(3 * every as usize + 1).unwrap();
    // The PC answers after it read every slice: they all opened.
    headset.ask(Request::FindMouse).unwrap();
    let seen = headset.view().messages;
    headset
        .wait(SOON, "the streams past three more key changes", |v| {
            v.messages > seen + 3 * every
        })
        .unwrap();
    // And the PC still reads the headset.
    headset.ask(Request::FindMouse).unwrap();
    let view = headset.view();
    assert!(!view.closed && view.goodbye.is_none());
    assert!(view.broken.is_empty(), "{:?}", view.broken);
    assert!(view.all_monitors_show());
    assert_eq!(pc.count_log("session ended"), 0);
    assert_eq!(pc.count_log("decryption failed"), 0);
    pc.quit();
}

/// Passes a headset's connection on to the PC, and flips one bit of the first record
/// from the headset once armed: its number (from 0) is in `tampered`.
struct Relay {
    addr: SocketAddr,
    armed: Arc<AtomicBool>,
    tampered: Arc<AtomicU64>,
}

impl Relay {
    fn start(pc: SocketAddr) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let armed = Arc::new(AtomicBool::new(false));
        let tampered = Arc::new(AtomicU64::new(u64::MAX));
        let (arm, done) = (armed.clone(), tampered.clone());
        std::thread::spawn(move || {
            let (mut from, _) = listener.accept().unwrap();
            let mut to = TcpStream::connect(pc).unwrap();
            let (mut back_from, mut back_to) = (to.try_clone().unwrap(), from.try_clone().unwrap());
            std::thread::spawn(move || {
                let _ = io::copy(&mut back_from, &mut back_to);
            });
            let mut buf = vec![0u8; 65535];
            // The headset's two Noise handshake messages come before its records.
            for frame in 0u64.. {
                let mut len = [0u8; 2];
                if from.read_exact(&mut len).is_err() {
                    return;
                }
                let n = usize::from(u16::from_be_bytes(len));
                if from.read_exact(&mut buf[..n]).is_err() {
                    return;
                }
                if frame >= 2 && arm.swap(false, Ordering::SeqCst) {
                    buf[n / 2] ^= 0x01;
                    done.store(frame - 2, Ordering::SeqCst);
                }
                if to
                    .write_all(&len)
                    .and_then(|()| to.write_all(&buf[..n]))
                    .is_err()
                {
                    return;
                }
            }
        });
        Self {
            addr,
            armed,
            tampered,
        }
    }
}

/// A record changed on the way after the keys changed twice does not open: the PC ends
/// the session and says why, and the headset can connect again.
#[test]
fn a_tampered_record_after_key_changes_ends_the_session() {
    let every = small_limit();
    let dir = TestDir::new("rekey-tampered");
    dir.save_monitors(TWO_MONITORS);
    let mut keys = dir.pair();
    let mut pc = Pc::start(&dir, &Options::default());
    let relay = Relay::start(pc.addr);
    let mut headset = FakeHeadset::connect(relay.addr, &mut keys, None)
        .unwrap_or_else(|e| panic!("connecting: {e}"));
    headset
        .wait(START, "every monitor showing", View::all_monitors_show)
        .unwrap();
    headset.send_mic(2 * every as usize + 1).unwrap();
    headset.ask(Request::FindMouse).unwrap();
    relay.armed.store(true, Ordering::SeqCst);
    headset.send(&worn(true)).unwrap();
    headset.wait_closed(SOON).unwrap();
    let line = pc.wait_log(SOON, "session ended");
    assert!(line.contains("decryption failed"), "{line}");
    let at = relay.tampered.load(Ordering::SeqCst);
    assert!(at >= 2 * every && at != u64::MAX, "record {at} changed");
    assert_eq!(pc.count_log("panicked"), 0);
    let mut back = crate::connect(&pc, &mut keys);
    back.wait(START, "every monitor showing", View::all_monitors_show)
        .unwrap();
    pc.quit();
}
