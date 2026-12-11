//! The seeds of the fuzz targets in `fuzz/` (`fuzz/seeds/<target>/`), made of the
//! samples these tests read: every message, the states, discovery datagrams and a real
//! handshake. Written only when asked:
//!
//! ```text
//! PROSTIR_FUZZ_SEEDS=$PWD/fuzz/seeds cargo test -p prostir-proto --lib seeds -- --ignored
//! ```

use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc;

use super::*;
use crate::discovery::{Answer, Query};
use crate::link::tcp::{NoiseTcp, Plain};
use crate::link::{Class, LinkInfo, RecordSender, kem};
use crate::packet::{Outgoing, lane};
use crate::secure::{Identity, Pairing};

/// The records a sender sends, kept.
#[derive(Default)]
struct Records(Vec<Vec<u8>>);

impl RecordSender for Records {
    fn send(&mut self, _lane: u8, _class: Class, parts: &[&[u8]]) -> io::Result<()> {
        self.0.push(parts.concat());
        Ok(())
    }

    fn finish(&mut self) -> io::Result<()> {
        Ok(())
    }

    fn set_pace(&mut self, _bytes_per_sec: u64) {}

    fn link_info(&mut self) -> Option<LinkInfo> {
        None
    }
}

/// Records as the fuzz targets read them: each a `u16` little-endian length, then its
/// bytes (`prostir_fuzz::records`).
fn framed_records(records: &[Vec<u8>]) -> Vec<u8> {
    let mut out = Vec::new();
    for r in records {
        out.extend_from_slice(&(r.len() as u16).to_le_bytes());
        out.extend_from_slice(r);
    }
    out
}

/// The packets of `messages`, each in a lane of its own from the first video lane, in
/// packets of `fragment` bytes, interleaved.
fn packets(messages: Vec<Encoded>, fragment: usize) -> Vec<Vec<u8>> {
    let mut out = Records::default();
    let mut going: Vec<Outgoing> = messages
        .into_iter()
        .enumerate()
        .map(|(i, m)| Outgoing::new(lane::VIDEO + (i % 16) as u8, Class::Droppable, m))
        .collect();
    while !going.is_empty() {
        going.retain_mut(|o| !o.send_next(&mut out, fragment).unwrap());
    }
    out.0
}

fn write(dir: &Path, target: &str, name: &str, bytes: &[u8]) {
    let dir = dir.join(target);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(name), bytes).unwrap();
}

/// The bytes that passed each way through a relay between a headset's
/// `NoiseTcp::connect` and a PC's `NoiseTcp::accept`: the headset's, the PC's.
fn handshake() -> (Vec<u8>, Vec<u8>) {
    let pc_side = TcpListener::bind("127.0.0.1:0").unwrap();
    let relay = TcpListener::bind("127.0.0.1:0").unwrap();
    let (pc_addr, relay_addr) = (pc_side.local_addr().unwrap(), relay.local_addr().unwrap());
    let headset = std::thread::spawn(move || {
        let id = Identity {
            private: [1; 32],
            public: [2; 32],
        };
        NoiseTcp::connect(
            TcpStream::connect(relay_addr).unwrap(),
            &id,
            Arc::new(Plain),
            |_| true,
        )
    });
    let (from_headset, _) = relay.accept().unwrap();
    let to_pc = TcpStream::connect(pc_addr).unwrap();
    let pump = |mut from: TcpStream, mut to: TcpStream, said: mpsc::Sender<Vec<u8>>| {
        std::thread::spawn(move || {
            let mut all = Vec::new();
            let mut buf = [0u8; 4096];
            while let Ok(n @ 1..) = from.read(&mut buf) {
                all.extend_from_slice(&buf[..n]);
                if to.write_all(&buf[..n]).is_err() {
                    break;
                }
            }
            let _ = to.shutdown(Shutdown::Write);
            said.send(all).unwrap();
        })
    };
    let (up_tx, up) = mpsc::channel();
    let (down_tx, down) = mpsc::channel();
    pump(
        from_headset.try_clone().unwrap(),
        to_pc.try_clone().unwrap(),
        up_tx,
    );
    pump(to_pc, from_headset, down_tx);
    let (pc_stream, _) = pc_side.accept().unwrap();
    let id = Identity {
        private: [3; 32],
        public: [4; 32],
    };
    let pc = NoiseTcp::accept(pc_stream, &id, Arc::new(Plain)).unwrap();
    let headset = headset.join().unwrap().unwrap();
    drop((pc, headset));
    (up.recv().unwrap(), down.recv().unwrap())
}

#[test]
#[ignore = "writes the fuzz targets' seeds where PROSTIR_FUZZ_SEEDS says"]
fn write_fuzz_seeds() {
    let Some(dir) = std::env::var_os("PROSTIR_FUZZ_SEEDS") else {
        return;
    };
    let dir = Path::new(&dir);

    // Discovery.
    for (i, (pcs, name)) in [
        (0, ""),
        (1, "Quest 3S"),
        (8, "Quest"),
        (32, "Довга назва шолома, аж до краю"),
    ]
    .into_iter()
    .enumerate()
    {
        let secrets: Vec<[u8; 32]> = (0..pcs).map(|n| [n as u8; 32]).collect();
        let query = Query::new(&secrets, name);
        write(
            dir,
            "discovery_query",
            &format!("query-{i}"),
            &query.encode(),
        );
        let answer = Answer::to(&query, &[7; 32], 47830, i as u8, name);
        write(
            dir,
            "discovery_answer",
            &format!("answer-{i}"),
            &answer.encode(),
        );
    }

    // The handshake, each side's bytes.
    let (headset, pc) = handshake();
    write(dir, "handshake_pc", "hybrid", &headset);
    write(dir, "handshake_pc", "hybrid-first", &headset[..2 + 1233]);
    let mut classic = vec![0, 32];
    classic.extend([9; 32]);
    write(dir, "handshake_pc", "classic-first", &classic);
    write(dir, "handshake_headset", "hybrid", &pc);
    write(dir, "handshake_headset", "empty", &[0, 0]);

    // The first messages before trust, each side's.
    let hello = client_bytes(&ClientMsg::Hello {
        version: PROTOCOL_VERSION,
        min: MIN_PROTOCOL,
        app: app_version("0.2.0"),
    });
    let mut pairing = vec![hello.clone()];
    pairing.extend(packets(
        vec![
            ClientMsg::Open { parts: Vec::new() }.encode().unwrap(),
            ClientMsg::PairBegin {
                headset_shows: false,
                name: "Quest".into(),
            }
            .encode()
            .unwrap(),
            ClientMsg::PairMsg { msg: [5; 33] }.encode().unwrap(),
            ClientMsg::PairConfirm { tag: [6; 32] }.encode().unwrap(),
        ],
        packet::FRAGMENT,
    ));
    write(dir, "first_pc", "pairing", &framed_records(&pairing));
    let mut open = vec![hello];
    open.extend(packets(
        vec![headset_state().open().unwrap().encode().unwrap()],
        100,
    ));
    write(dir, "first_pc", "open", &framed_records(&open));
    let mut old = vec![109, 11, 0, 0, 0, 1];
    old.extend_from_slice(b"Meta Quest");
    write(dir, "first_pc", "protocol-1", &framed_records(&[old]));

    let welcome = host_bytes(&HostMsg::Welcome {
        version: PROTOCOL_VERSION,
        language: "uk".into(),
    });
    let mut pairing = vec![welcome];
    pairing.extend(packets(
        vec![
            HostMsg::PairingRequired.encode().unwrap(),
            HostMsg::PairMsg { msg: [5; 33] }.encode().unwrap(),
            HostMsg::PairResult {
                tag: Some([6; 32]),
                reason: 0,
            }
            .encode()
            .unwrap(),
        ],
        packet::FRAGMENT,
    ));
    write(dir, "first_headset", "pairing", &framed_records(&pairing));
    let mut refusal = host_bytes(&HostMsg::Error {
        text: "Update Prostir in the headset".into(),
    });
    refusal.extend(host_bytes(&HostMsg::Incompatible {
        protocol: 3,
        app: "0.3.0".into(),
    }));
    let (a, b) = refusal.split_at(7);
    write(
        dir,
        "first_headset",
        "refusal",
        &framed_records(&[a.to_vec(), b.to_vec()]),
    );

    // Every message alone, and all of them in a session.
    let hosts = host_samples();
    let clients = client_samples();
    for (i, m) in hosts.iter().enumerate() {
        let mut bytes = vec![m.wire_tag()];
        m.put_fields(&mut bytes).unwrap();
        write(dir, "host_msg", &format!("{}-{i}", m.wire_tag()), &bytes);
    }
    for (i, m) in clients.iter().enumerate() {
        let mut bytes = vec![m.wire_tag()];
        m.put_fields(&mut bytes).unwrap();
        write(dir, "client_msg", &format!("{}-{i}", m.wire_tag()), &bytes);
    }
    let session = |messages: Vec<Encoded>, fragment| framed_records(&packets(messages, fragment));
    let encoded_hosts = || hosts.iter().map(|m| m.clone().encode().unwrap());
    let encoded_clients = || clients.iter().map(|m| m.clone().encode().unwrap());
    let snapshot = pc_state().snapshot().unwrap().encode().unwrap();
    let open = headset_state().open().unwrap().encode().unwrap();
    write(
        dir,
        "session_headset",
        "all",
        &session(
            std::iter::once(snapshot.clone())
                .chain(encoded_hosts())
                .collect(),
            packet::FRAGMENT,
        ),
    );
    write(
        dir,
        "session_headset",
        "small-packets",
        &session(vec![snapshot], 64),
    );
    write(
        dir,
        "session_pc",
        "all",
        &session(
            std::iter::once(open.clone())
                .chain(encoded_clients())
                .collect(),
            packet::FRAGMENT,
        ),
    );
    write(dir, "session_pc", "small-packets", &session(vec![open], 64));

    // What a reader must refuse, or read although it looks wrong (`invalid.rs`), each
    // for the target that reads such bytes. Records have no target of their own.
    for s in &invalid::samples() {
        let target = match s.reader.as_str() {
            "query" => "discovery_query",
            "answer" => "discovery_answer",
            "pc-first" => "first_pc",
            "headset-answer" => "first_headset",
            "pc-setup" | "pc-session" => "session_pc",
            "headset-setup" | "headset-session" => "session_headset",
            _ => continue,
        };
        let bytes = match target {
            "discovery_query" | "discovery_answer" => s.bytes.concat(),
            _ => framed_records(&s.bytes),
        };
        let name: String = s
            .name
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
        write(dir, target, &format!("invalid-{name}"), &bytes);
    }

    // Pairing and ML-KEM.
    let (_, msg) = Pairing::start("123456");
    write(dir, "pairing", "spake2", &msg);
    let pair = kem::KeyPair::generate().unwrap();
    let key = pair.encapsulation_key();
    let (ciphertext, _) = kem::encapsulate(key).unwrap();
    write(dir, "kem", "key", &[&[0][..], key].concat());
    write(dir, "kem", "ciphertext", &[&[1][..], &ciphertext].concat());
}
