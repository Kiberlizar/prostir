//! What a reader must refuse, and what it must read although it looks wrong: the
//! samples of `tests/samples/0.2.0/invalid.txt` (its head says how they are written),
//! frozen with the other samples (`frozen.rs`). Each is read the way the apps read such
//! bytes, as the fuzz targets do (`fuzz/fuzz_targets/session_*.rs`, `first_*.rs`,
//! `discovery_*.rs`), and must give the result the file names, never a panic. Each
//! names the words of PROTOCOL.md that make it so, which must still be there: the
//! refusal is part of the protocol, not of this build.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};

use crate::discovery::{AnswerRef, QueryRef};
use crate::handshake::{self, Answer, First};
use crate::link::{Class, RecordReceiver, memory, tcp};
use crate::packet::PacketError;
use crate::state::{HeadsetState, PcState};
use crate::wire::WireError;
use crate::{ClientMsg, HostMsg};

/// The file, from this crate's root.
const FILE: &str = "tests/samples/0.2.0/invalid.txt";
const SAMPLES: &str = include_str!("../../tests/samples/0.2.0/invalid.txt");
const PROTOCOL: &str = include_str!("../../../../PROTOCOL.md");

/// The readers the file names (see its head).
const READERS: [&str; 9] = [
    "query",
    "answer",
    "records",
    "pc-first",
    "headset-answer",
    "pc-setup",
    "pc-session",
    "headset-setup",
    "headset-session",
];

/// One sample of the file.
pub(super) struct Sample {
    pub name: String,
    pub reader: String,
    /// For `records`: the key of the first record, and its number.
    pub key: Option<[u8; 32]>,
    pub nonce: Option<u64>,
    /// Records, a datagram, or the stream's records.
    pub bytes: Vec<Vec<u8>>,
    pub result: String,
    pub rule: String,
}

/// Every sample of the file, in its order.
pub(super) fn samples() -> Vec<Sample> {
    let mut out = Vec::new();
    let mut fields: Vec<(&str, String)> = Vec::new();
    for line in SAMPLES.lines().chain([""]) {
        if line.starts_with('#') {
            continue;
        }
        if line.trim().is_empty() {
            if !fields.is_empty() {
                out.push(sample(&fields));
                fields.clear();
            }
        } else if let Some(more) = line.strip_prefix("  ") {
            let (_, value) = fields
                .last_mut()
                .unwrap_or_else(|| panic!("{FILE}: {line:?} continues no field"));
            value.push(' ');
            value.push_str(more.trim());
        } else {
            let (field, value) = line
                .split_once(':')
                .unwrap_or_else(|| panic!("{FILE}: {line:?} is not `field: value`"));
            fields.push((field, value.trim().to_owned()));
        }
    }
    out
}

/// The sample of one block's fields.
fn sample(fields: &[(&str, String)]) -> Sample {
    let Some((_, name)) = fields.iter().find(|(f, _)| *f == "sample") else {
        panic!("{FILE}: a block without `sample`: {fields:?}");
    };
    let name = name.clone();
    let one = |field: &str| {
        let mut values = fields.iter().filter(|(f, _)| *f == field);
        let value = values.next().map(|(_, v)| v.clone());
        assert!(values.next().is_none(), "{name}: `{field}` twice");
        value
    };
    let needed = |field: &str| one(field).unwrap_or_else(|| panic!("{name}: no `{field}`"));
    for (field, _) in fields {
        assert!(
            [
                "sample", "reader", "key", "nonce", "bytes", "result", "rule"
            ]
            .contains(field),
            "{name}: unknown field `{field}`"
        );
    }
    let reader = needed("reader");
    assert!(
        READERS.contains(&reader.as_str()),
        "{name}: unknown reader {reader:?}"
    );
    let key = one("key").map(|k| {
        unhex(&k)
            .try_into()
            .unwrap_or_else(|_| panic!("{name}: a key is 32 bytes"))
    });
    let nonce = one("nonce").map(|n| n.parse().unwrap_or_else(|_| panic!("{name}: nonce {n:?}")));
    assert_eq!(
        reader == "records",
        key.is_some() && nonce.is_some(),
        "{name}: `key` and `nonce` go with the reader `records`, and only with it"
    );
    let bytes: Vec<Vec<u8>> = fields
        .iter()
        .filter(|(f, _)| *f == "bytes")
        .map(|(_, v)| unhex(v))
        .collect();
    assert!(!bytes.is_empty(), "{name}: no `bytes`");
    Sample {
        reader,
        key,
        nonce,
        bytes,
        result: needed("result"),
        rule: needed("rule"),
        name: name.clone(),
    }
}

/// Bytes written in hex, a space between them.
fn unhex(text: &str) -> Vec<u8> {
    text.split_whitespace()
        .map(|b| u8::from_str_radix(b, 16).unwrap_or_else(|_| panic!("{b:?} is not a byte in hex")))
        .collect()
}

/// Text with every run of spaces and line ends as one space.
fn words(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn wire_error(e: &WireError) -> String {
    format!("WireError::{e:?}")
}

fn packet_error(e: &PacketError) -> String {
    format!("PacketError::{e:?}")
}

/// An error as the file names it: the protocol's own error inside, else its kind and
/// text (only the kind for one of the system's, whose text is not ours).
fn io_error(e: &io::Error) -> String {
    let Some(inner) = e.get_ref() else {
        return format!("io::{:?}", e.kind());
    };
    if let Some(w) = inner.downcast_ref::<WireError>() {
        wire_error(w)
    } else if let Some(p) = inner.downcast_ref::<PacketError>() {
        packet_error(p)
    } else {
        format!("io::{:?}: {inner}", e.kind())
    }
}

/// A message's name: its variant's.
fn name_of(msg: &impl std::fmt::Debug) -> String {
    let text = format!("{msg:?}");
    text.split(|c: char| !c.is_alphanumeric())
        .next()
        .unwrap_or_default()
        .to_owned()
}

/// The names of the messages read, or `nothing`.
fn listed(read: &[String]) -> String {
    if read.is_empty() {
        "nothing".to_owned()
    } else {
        read.join(", ")
    }
}

/// `records` come through a link of memory, which then closes: its receiving end.
fn receiver(records: &[Vec<u8>]) -> Box<dyn RecordReceiver> {
    let (mut from, to) = memory::pair(records.len() + 1);
    for r in records {
        from.sender.send(0, Class::Reliable, &[r]).unwrap();
    }
    from.sender.finish().unwrap();
    to.receiver
}

/// The headset reads a PC's packets: each message put together and read, `Snapshot`
/// into the PC's state and every part after it checked against that state.
fn headset_reads(records: &[Vec<u8>], session: bool) -> Result<String, String> {
    let mut packets = HostMsg::assembler();
    if session {
        packets.set_limits(HostMsg::limits(true));
    }
    let mut state = PcState::default();
    let mut read = Vec::new();
    for record in records {
        let Some(m) = packets.push(record).map_err(|e| packet_error(&e))? else {
            continue;
        };
        let Some(msg) = HostMsg::from_message(m).map_err(|e| io_error(&e))? else {
            continue;
        };
        read.push(name_of(&msg));
        match msg {
            HostMsg::Snapshot { parts } => {
                state = PcState::from_snapshot(&parts).map_err(|e| wire_error(&e))?;
            }
            other => {
                state.apply(&other).map_err(|e| wire_error(&e))?;
            }
        }
    }
    Ok(listed(&read))
}

/// The PC reads a headset's packets: each message put together and read, `Open` into
/// the headset's state and every part after it into that state.
fn pc_reads(records: &[Vec<u8>], session: bool) -> Result<String, String> {
    let mut packets = ClientMsg::assembler();
    if session {
        packets.set_limits(ClientMsg::limits(true));
    }
    let mut state = HeadsetState::default();
    let mut read = Vec::new();
    for record in records {
        let Some(m) = packets.push(record).map_err(|e| packet_error(&e))? else {
            continue;
        };
        let Some(msg) = ClientMsg::from_message(m).map_err(|e| io_error(&e))? else {
            continue;
        };
        read.push(name_of(&msg));
        match msg {
            ClientMsg::Open { parts } => {
                state = HeadsetState::from_open(&parts).map_err(|e| wire_error(&e))?;
            }
            other => {
                state.apply(other);
            }
        }
    }
    Ok(listed(&read))
}

/// What the sample's reader makes of its bytes: what it read, or the error it ended
/// on.
fn read(s: &Sample) -> Result<String, String> {
    let datagram = || {
        assert_eq!(s.bytes.len(), 1, "{}: a datagram is one `bytes`", s.name);
        s.bytes[0].as_slice()
    };
    match s.reader.as_str() {
        "query" => QueryRef::read(datagram())
            .map(|_| "query".to_owned())
            .ok_or_else(|| "dropped".to_owned()),
        "answer" => AnswerRef::read(datagram())
            .map(|_| "answer".to_owned())
            .ok_or_else(|| "dropped".to_owned()),
        "records" => {
            let (key, first) = (s.key.unwrap(), s.nonce.unwrap());
            tcp::tests::open_records(&key, first, &s.bytes)
                .map(|n| format!("{n} records"))
                .map_err(|e| io_error(&e))
        }
        "pc-first" => match handshake::read_first(&mut *receiver(&s.bytes)) {
            Ok(First::Hello { .. }) => Ok("Hello".to_owned()),
            Ok(First::Other) => Ok("Other".to_owned()),
            Err(e) => Err(io_error(&e)),
        },
        "headset-answer" => match handshake::read_answer(&mut *receiver(&s.bytes)) {
            Ok(Answer::Welcome { .. }) => Ok("Welcome".to_owned()),
            Ok(Answer::Incompatible { .. }) => Ok("Incompatible".to_owned()),
            Err(e) => Err(io_error(&e)),
        },
        "pc-setup" => pc_reads(&s.bytes, false),
        "pc-session" => pc_reads(&s.bytes, true),
        "headset-setup" => headset_reads(&s.bytes, false),
        "headset-session" => headset_reads(&s.bytes, true),
        other => panic!("{}: unknown reader {other:?}", s.name),
    }
}

/// Every sample is read as the file says, without a panic, and names words that
/// PROTOCOL.md still has.
#[test]
fn every_invalid_sample_is_read_as_the_file_says() {
    let protocol = words(PROTOCOL);
    let samples = samples();
    assert!(
        samples.iter().any(|s| s.result.starts_with("refused "))
            && samples.iter().any(|s| s.result.starts_with("accepted ")),
        "{FILE}: no samples"
    );
    let mut names = BTreeSet::new();
    let mut wrong = String::new();
    for s in &samples {
        if !names.insert(s.name.as_str()) {
            writeln!(wrong, "{}: a second sample of this name", s.name).unwrap();
        }
        if !protocol.contains(&words(&s.rule)) {
            writeln!(wrong, "{}: PROTOCOL.md no longer says {:?}", s.name, s.rule).unwrap();
        }
        let got = match catch_unwind(AssertUnwindSafe(|| read(s))) {
            Ok(Ok(what)) => format!("accepted {what}"),
            Ok(Err(error)) => format!("refused {error}"),
            Err(_) => "a panic".to_owned(),
        };
        if got != s.result {
            writeln!(
                wrong,
                "{}:\n  expected {}\n  actual   {got}",
                s.name, s.result
            )
            .unwrap();
        }
    }
    assert!(
        wrong.is_empty(),
        "{wrong}\nWhat a reader refuses, and what it reads although it looks wrong, is part \
         of the protocol ({FILE}): change the reader back, or agree the change as a new \
         protocol version and change PROTOCOL.md, the sample and its line in frozen.txt \
         together."
    );
}
