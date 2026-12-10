//! Every reader a peer's bytes reach, given bytes of every kind: random ones, the
//! samples damaged, and the samples with the values at the edges of each integer
//! written over each place in them (where a length, a count or an angle overflows).
//! None may panic: a stranger on the network reaches the discovery datagrams, the
//! handshake frames, the hello and every message before pairing; a paired peer the
//! rest. The fuzz targets in `fuzz/` look further; these runs keep CI on guard, with
//! the same numbers every time.

use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::Arc;

use super::*;
use crate::discovery::{Answer, AnswerRef, MAX_QUERY, MIN_QUERY, Query, QueryRef};
use crate::link::tcp::{Accepted, NoiseTcp, Plain, SUITE};
use crate::link::{Class, LinkInfo, RecordSender, kem, memory};
use crate::packet::{Outgoing, lane};
use crate::secure::{Identity, PAIR_MSG_LEN, Pairing};

/// The values at the edges of the integers, as little-endian bytes: zero, one, the
/// largest and smallest of each width signed and unsigned, and a step past them.
const EDGES: [u64; 12] = [
    0,
    1,
    0x7f,
    0x80,
    0xff,
    0x7fff,
    0x8000,
    0xffff,
    0x7fff_ffff,
    0x8000_0000,
    0xffff_ffff,
    u64::MAX,
];

/// `bytes` with `value` written over `width` bytes at `at` (as many as fit).
fn edge(bytes: &[u8], at: usize, width: usize, value: u64) -> Vec<u8> {
    let mut b = bytes.to_vec();
    for (slot, v) in b.iter_mut().skip(at).take(width).zip(value.to_le_bytes()) {
        *slot = v;
    }
    b
}

/// `bytes` damaged as [`mutate`] does, or with an edge value written somewhere.
fn damage(rng: &mut Seeded, bytes: &[u8]) -> Vec<u8> {
    if rng.below(3) == 0 && !bytes.is_empty() {
        let width = [1, 2, 4, 8][rng.below(4)];
        edge(
            bytes,
            rng.below(bytes.len()),
            width,
            EDGES[rng.below(EDGES.len())],
        )
    } else {
        mutate(rng, bytes)
    }
}

fn random_bytes(rng: &mut Seeded, len: usize) -> Vec<u8> {
    (0..len).map(|_| rng.next() as u8).collect()
}

/// Every message's payload, with each edge value of each width written over each of
/// its first 2048 places: read as a message on its own and, for `Snapshot` and `Open`,
/// its parts as the state they make. Errors, never a panic.
#[test]
fn edge_values_in_every_place_of_every_message() {
    let mut payloads = Vec::new();
    for m in host_samples() {
        let mut p = Vec::new();
        m.put_fields(&mut p).unwrap();
        payloads.push((true, m.wire_tag(), p));
    }
    for m in client_samples() {
        let mut p = Vec::new();
        m.put_fields(&mut p).unwrap();
        payloads.push((false, m.wire_tag(), p));
    }
    let mut reads = 0usize;
    for (host, tag, payload) in &payloads {
        for at in 0..payload.len().min(2048) {
            for width in [1, 2, 4, 8] {
                for value in EDGES {
                    let bytes = edge(payload, at, width, value);
                    reads += usize::from(read_payload(*host, *tag, bytes));
                }
            }
        }
    }
    assert!(reads > 10_000, "{reads} read");
}

/// A payload read as the message `tag` from the PC (`host`) or the headset, through
/// the packets' reader, and a snapshot's or `Open`'s parts as the state they make:
/// whether it read.
fn read_payload(host: bool, tag: u8, payload: Vec<u8>) -> bool {
    if host {
        let m = Message::from_payload(tag, payload, host_head(tag));
        match HostMsg::from_message(m) {
            Ok(Some(HostMsg::Snapshot { parts })) => {
                let _ = PcState::from_snapshot(&parts);
                true
            }
            Ok(Some(HostMsg::Command {
                asked: Asked::Known(Command::Place { at, .. }),
                ..
            })) => {
                let _ = at.map(|a| a.in_range());
                true
            }
            Ok(msg) => msg.is_some(),
            Err(_) => false,
        }
    } else {
        let m = Message::from_payload(tag, payload, client_head(tag));
        match ClientMsg::from_message(m) {
            Ok(Some(ClientMsg::Open { parts })) => {
                let _ = HeadsetState::from_open(&parts);
                true
            }
            Ok(msg) => msg.is_some(),
            Err(_) => false,
        }
    }
}

/// Discovery datagrams of any length and bytes, and queries and answers damaged: a
/// PC and a headset read them without a panic, and what reads is written back to
/// what reads the same.
#[test]
fn discovery_datagrams_of_any_bytes() {
    let mut rng = Seeded(0x0d15_c0de_0000_0001);
    let query = Query::new([&[7; 32], &[9; 32]], "Quest 3S").encode();
    let answer = Answer::to(&Query::new([&[7; 32]], ""), &[7; 32], 47830, 3, "desk").encode();
    let mut read = 0;
    for i in 0..20_000 {
        let bytes = match i % 4 {
            0 => {
                let len = rng.below(MAX_QUERY + 64);
                random_bytes(&mut rng, len)
            }
            1 => damage(&mut rng, &query),
            2 => damage(&mut rng, &answer),
            // A query's or an answer's start, then random bytes.
            _ => {
                let mut b = if rng.below(2) == 0 {
                    b"PRSQ".to_vec()
                } else {
                    b"PRSA".to_vec()
                };
                let len = rng.below(MAX_QUERY);
                b.extend(random_bytes(&mut rng, len));
                b
            }
        };
        if let Some(q) = QueryRef::read(&bytes) {
            read += 1;
            assert!((MIN_QUERY..=MAX_QUERY).contains(&bytes.len()));
            let _ = q.looks_for(&[7; 32]);
            let owned = Query::decode(&bytes).unwrap();
            assert_eq!(Query::decode(&owned.encode()), Some(owned));
        }
        if let Some(a) = AnswerRef::read(&bytes) {
            read += 1;
            let _ = a.from_pc(&[7; 32]);
            let owned = Answer::decode(&bytes).unwrap();
            assert_eq!(Answer::decode(&owned.encode()), Some(owned));
        }
    }
    assert!(read > 1000, "{read} read");
}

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

/// Messages cut into packets of `fragment` bytes, in lanes taken in turn, the packets
/// of all of them interleaved.
fn packets_of(messages: Vec<Encoded>, fragment: usize) -> Vec<Vec<u8>> {
    let mut out = Records::default();
    let mut going: Vec<Outgoing> = messages
        .into_iter()
        .enumerate()
        .map(|(i, m)| Outgoing::new(lane::VIDEO + (i % 8) as u8, Class::Droppable, m))
        .collect();
    while !going.is_empty() {
        going.retain_mut(|o| !o.send_next(&mut out, fragment).unwrap());
    }
    out.0
}

/// Records damaged one by one, dropped, repeated and swapped.
fn damage_records(rng: &mut Seeded, records: &[Vec<u8>]) -> Vec<Vec<u8>> {
    let mut out = records.to_vec();
    for _ in 0..1 + rng.below(3) {
        if out.is_empty() {
            break;
        }
        let i = rng.below(out.len());
        match rng.below(5) {
            0 => {
                out.remove(i);
            }
            1 => {
                let again = out[i].clone();
                out.insert(rng.below(out.len() + 1), again);
            }
            2 => {
                let j = rng.below(out.len());
                out.swap(i, j);
            }
            _ => out[i] = damage(rng, &out[i]),
        }
    }
    out
}

/// Packets of the samples, damaged, put together by both sides' assemblers with the
/// limits before and in the session, and what comes out read as messages: errors that
/// end the connection, never a panic; undamaged, the messages come back.
#[test]
fn packets_of_any_bytes() {
    let mut rng = Seeded(0x9ac4_e750_0000_0002);
    let hosts: Vec<HostMsg> = host_samples();
    let clients: Vec<ClientMsg> = client_samples();
    for round in 0..3_000 {
        let host = round % 2 == 0;
        let opened = rng.below(2) == 0;
        let n = 1 + rng.below(4);
        let fragment = [32, 40, 100, packet::FRAGMENT][rng.below(4)];
        let picked: Vec<usize> = (0..n)
            .map(|_| rng.below(if host { hosts.len() } else { clients.len() }))
            .collect();
        let encoded: Vec<Encoded> = picked
            .iter()
            .map(|&i| match host {
                true => hosts[i].clone().encode().unwrap(),
                false => clients[i].clone().encode().unwrap(),
            })
            .collect();
        let records = packets_of(encoded, fragment);
        let damaged = round % 5 != 0;
        let records = if damaged {
            damage_records(&mut rng, &records)
        } else {
            records
        };
        let mut packets = if host {
            HostMsg::assembler()
        } else {
            ClientMsg::assembler()
        };
        packets.set_limits(match host {
            true => HostMsg::limits(opened),
            false => ClientMsg::limits(opened),
        });
        let mut came = 0;
        for record in &records {
            match packets.push(record) {
                Ok(Some(m)) => {
                    came += 1;
                    let read = match host {
                        true => HostMsg::from_message(m).map(|m| m.is_some()),
                        false => ClientMsg::from_message(m).map(|m| m.is_some()),
                    };
                    assert!(damaged || read.unwrap(), "round {round}");
                }
                Ok(None) => {}
                // Before the session one lane at a time and small messages only: what
                // the samples may not keep to.
                Err(e) => {
                    assert!(damaged || !opened, "round {round}: {e}");
                    break;
                }
            }
        }
        // Undamaged, in the session, every message comes.
        if !damaged && opened {
            assert_eq!(came, n, "round {round}");
        }
    }
    // Random records.
    for _ in 0..20_000 {
        let mut packets = ClientMsg::assembler();
        for _ in 0..1 + rng.below(4) {
            let len = rng.below(64);
            let mut record = random_bytes(&mut rng, len);
            if let Some(flags) = record.first_mut() {
                *flags &= 3;
            }
            match packets.push(&record) {
                Ok(Some(m)) => {
                    let _ = ClientMsg::from_message(m);
                }
                Ok(None) => {}
                Err(_) => break,
            }
        }
    }
}

/// Sends `records` through a link of memory and closes it: the receiving end.
fn received(records: &[Vec<u8>]) -> Box<dyn RecordReceiver> {
    let (mut from, to) = memory::pair(records.len() + 1);
    for r in records {
        from.sender.send(0, Class::Reliable, &[r]).unwrap();
    }
    from.sender.finish().unwrap();
    to.receiver
}

/// `bytes` cut into records at random places.
fn cut(rng: &mut Seeded, bytes: &[u8]) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    let mut rest = bytes;
    while !rest.is_empty() {
        let n = 1 + rng.below(rest.len());
        let (record, after) = rest.split_at(n);
        out.push(record.to_vec());
        rest = after;
    }
    out
}

/// What comes first on a connection, as each side reads it before trust: the hello at
/// the PC and the welcome or refusal at the headset (one byte stream across records),
/// then packets; all damaged, or random. Never a panic, and a read that ends.
#[test]
fn the_first_messages_of_any_bytes() {
    let mut rng = Seeded(0x4e11_0000_0000_0003);
    let hello = client_bytes(&ClientMsg::Hello {
        version: PROTOCOL_VERSION,
        min: MIN_PROTOCOL,
        app: app_version("0.2.0"),
    });
    let mut refusal = host_bytes(&HostMsg::Error {
        text: "Update Prostir".into(),
    });
    refusal.extend(host_bytes(&HostMsg::Incompatible {
        protocol: 3,
        app: "0.3.0".into(),
    }));
    let welcome = host_bytes(&HostMsg::Welcome {
        version: PROTOCOL_VERSION,
        language: "uk".into(),
    });
    let open = packets_of(
        vec![ClientMsg::Open { parts: Vec::new() }.encode().unwrap()],
        packet::FRAGMENT,
    );
    let pairing = packets_of(
        vec![
            ClientMsg::PairBegin {
                headset_shows: true,
                name: "Quest".into(),
            }
            .encode()
            .unwrap(),
            ClientMsg::PairMsg {
                msg: [5; PAIR_MSG_LEN],
            }
            .encode()
            .unwrap(),
        ],
        40,
    );
    let pair_msg = packets_of(
        vec![
            HostMsg::PairMsg {
                msg: [5; PAIR_MSG_LEN],
            }
            .encode()
            .unwrap(),
        ],
        packet::FRAGMENT,
    );
    for round in 0..4_000 {
        // The PC: a hello, then what an unpaired headset sends.
        let mut records = match rng.below(3) {
            0 => vec![damage(&mut rng, &hello)],
            1 => {
                let damaged = damage(&mut rng, &hello);
                cut(&mut rng, &damaged)
            }
            _ => {
                let len = rng.below(80);
                vec![random_bytes(&mut rng, len)]
            }
        };
        records.extend(damage_records(&mut rng, &open));
        records.extend(damage_records(&mut rng, &pairing));
        let mut rx = received(&records);
        if let Ok(handshake::First::Hello { alone: true, .. }) = handshake::read_first(&mut *rx) {
            let mut packets = ClientMsg::assembler();
            while ClientMsg::recv(&mut *rx, &mut packets).is_ok() {}
        }

        // The headset: a welcome or a refusal, then packets.
        let first = if round % 2 == 0 { &welcome } else { &refusal };
        let damaged = damage(&mut rng, first);
        let mut records = cut(&mut rng, &damaged);
        records.extend(damage_records(&mut rng, &pair_msg));
        let mut rx = received(&records);
        if let Ok(handshake::Answer::Welcome { .. }) = handshake::read_answer(&mut *rx) {
            let mut packets = HostMsg::assembler();
            while HostMsg::recv(&mut *rx, &mut packets).is_ok() {}
        }
    }
}

/// SPAKE2 messages of every kind from a peer that is not trusted: an error or a key
/// (whose confirmation then fails), never a panic.
#[test]
fn pairing_messages_of_any_bytes() {
    let mut rng = Seeded(0x5bae_0000_0000_0004);
    let (_, real) = Pairing::start("123456");
    let mut messages: Vec<Vec<u8>> = vec![
        Vec::new(),
        vec![0; PAIR_MSG_LEN],
        vec![0xff; PAIR_MSG_LEN],
        vec![0x53; PAIR_MSG_LEN],
        real[..PAIR_MSG_LEN - 1].to_vec(),
        [real.as_slice(), &[0]].concat(),
    ];
    for _ in 0..300 {
        messages.push(damage(&mut rng, &real));
        let mut random = random_bytes(&mut rng, PAIR_MSG_LEN);
        random[0] = [0x41, 0x42, 0x53][rng.below(3)];
        messages.push(random);
    }
    for msg in &messages {
        let (ours, _) = Pairing::start("123456");
        let _ = ours.finish(msg);
    }
}

/// ML-KEM keys and ciphertexts of any bytes, as the PC and the headset get them in the
/// handshake (anyone can encrypt the first message's payload, and a PC that is not
/// trusted the second's): an error or a secret, never a panic.
#[test]
fn kem_keys_and_ciphertexts_of_any_bytes() {
    let mut rng = Seeded(0x0e1a_0000_0000_0005);
    let pair = kem::KeyPair::generate().unwrap();
    let key = pair.encapsulation_key().to_vec();
    for i in 0..200 {
        let bytes = match i % 3 {
            0 => damage(&mut rng, &key),
            1 => random_bytes(&mut rng, kem::ENCAPSULATION_KEY),
            _ => {
                let len = rng.below(2 * kem::ENCAPSULATION_KEY);
                random_bytes(&mut rng, len)
            }
        };
        let _ = kem::encapsulate(&bytes);
    }
    let (ciphertext, _) = kem::encapsulate(&key).unwrap();
    for i in 0..100 {
        let bytes = match i % 3 {
            0 => damage(&mut rng, &ciphertext),
            1 => random_bytes(&mut rng, kem::CIPHERTEXT),
            _ => {
                let len = rng.below(2 * kem::CIPHERTEXT);
                random_bytes(&mut rng, len)
            }
        };
        let _ = kem::KeyPair::generate().unwrap().decapsulate(&bytes);
    }
}

/// Handshake frames of random lengths and bytes (the classic suite's 32 and this
/// suite's sizes among them, behind any suite's byte), sent all at once and the socket
/// shut: the PC and the headset each end the handshake with an error, never a panic.
#[test]
fn handshake_frames_of_any_bytes() {
    let mut rng = Seeded(0x4a5d_0000_0000_0006);
    let id = Identity {
        private: [3; 32],
        public: [4; 32],
    };
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    let frames = |rng: &mut Seeded| -> Vec<u8> {
        let mut out = Vec::new();
        for _ in 0..1 + rng.below(3) {
            let len = match rng.below(4) {
                0 => [0, 1, 32, 64, 96, 1186 - 2, 1235 - 2, 66 - 2][rng.below(8)],
                1 => rng.below(2000),
                // A length that says more than comes.
                2 => 60_000 + rng.below(5536),
                _ => rng.below(100),
            };
            out.extend_from_slice(&(len as u16).to_be_bytes());
            let mut body = random_bytes(rng, len.min(2000));
            if let Some(suite) = body.first_mut() {
                *suite = [SUITE, 0, 2, *suite][rng.below(4)];
            }
            out.extend(body);
        }
        out
    };
    for _ in 0..40 {
        // At the PC.
        let bytes = frames(&mut rng);
        let mut headset = TcpStream::connect(addr).unwrap();
        headset.write_all(&bytes).unwrap();
        headset.shutdown(Shutdown::Write).unwrap();
        let (pc, _) = l.accept().unwrap();
        match NoiseTcp::accept(pc, &id, Arc::new(Plain)) {
            Ok(Accepted::Legacy(_) | Accepted::Link(_)) => panic!("random bytes made a link"),
            Err(_) => {}
        }
        let _ = headset.read_to_end(&mut Vec::new());

        // At the headset.
        let bytes = frames(&mut rng);
        let headset = TcpStream::connect(addr).unwrap();
        let (mut pc, _) = l.accept().unwrap();
        pc.write_all(&bytes).unwrap();
        pc.shutdown(Shutdown::Write).unwrap();
        assert!(NoiseTcp::connect(headset, &id, Arc::new(Plain), |_| true).is_err());
    }
}
