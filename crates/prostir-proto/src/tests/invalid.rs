//! What a reader must refuse, and what it must read although it looks wrong: the
//! samples of `invalid.txt` beside this file (its head says how they are written).
//! Each is read the way the apps read such bytes, as the fuzz targets do
//! (`fuzz/fuzz_targets/session_*.rs`, `first_*.rs`, `discovery_*.rs`), and must give
//! the result the file names, and for one accepted the values it names, never a
//! panic. Each names the words of PROTOCOL.md that make it so, which must still be
//! there. What the protocol fixes of them (readers, bytes, results without their texts)
//! is frozen in `frozen.txt` ([`frozen_form`]); the rest is editorial.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};

use crate::discovery::{AnswerRef, QueryRef};
use crate::handshake::{self, Answer, First};
use crate::link::{Class, RecordReceiver, memory, tcp};
use crate::packet::PacketError;
use crate::secure::to_hex;
use crate::state::{HeadsetState, PcState};
use crate::wire::WireError;
use crate::{ClientMsg, HeadsetGoodbye, HostMsg, PairRefusal, PcGoodbye};

/// The file, from the workspace's root.
const FILE: &str = "crates/prostir-proto/src/tests/invalid.txt";
const SAMPLES: &str = include_str!("invalid.txt");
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

/// The fields of a sample.
const FIELDS: [&str; 8] = [
    "sample", "reader", "key", "nonce", "bytes", "result", "read", "rule",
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
    /// For one accepted: the values read.
    pub read: Option<String>,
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
        assert!(FIELDS.contains(field), "{name}: unknown field `{field}`");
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
    let result = needed("result");
    let accepted = result.starts_with("accepted ");
    assert!(
        accepted || result.starts_with("refused "),
        "{name}: a result is `refused ...` or `accepted ...`, not {result:?}"
    );
    let read = one("read");
    assert_eq!(
        read.is_some(),
        accepted,
        "{name}: `read` goes with a result `accepted`, and only with it"
    );
    Sample {
        reader,
        key,
        nonce,
        bytes,
        result,
        read,
        rule: needed("rule"),
        name,
    }
}

/// Bytes written in hex, a space between them; `00*24` is 24 bytes of `00`.
fn unhex(text: &str) -> Vec<u8> {
    let byte = |b: &str| {
        u8::from_str_radix(b, 16).unwrap_or_else(|_| panic!("{b:?} is not a byte in hex"))
    };
    let mut out = Vec::new();
    for token in text.split_whitespace() {
        match token.split_once('*') {
            Some((b, n)) => {
                let n: usize = n.parse().unwrap_or_else(|_| panic!("{token:?}: a count"));
                out.extend(std::iter::repeat_n(byte(b), n));
            }
            None => out.push(byte(token)),
        }
    }
    out
}

/// Text with every run of spaces and line ends as one space.
fn words(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A result as it is frozen: without the texts in it, every quoted one and an io
/// error's after its kind, which are editorial.
fn kind(result: &str) -> String {
    let mut out = String::new();
    let mut quoted = false;
    for c in result.chars() {
        if c == '"' {
            quoted = !quoted;
            out.push(c);
        } else if !quoted {
            out.push(c);
        }
    }
    match out.split_once(": ") {
        Some((head, _)) if head.contains("io::") => head.to_owned(),
        _ => out,
    }
}

/// What the protocol fixes of the samples, as `frozen.rs` keeps it: each one's reader,
/// key and nonce, bytes and result without its texts, in order. Names, rules, the texts
/// of errors and the values read are left out.
pub(super) fn frozen_form() -> Vec<u8> {
    let mut out = String::new();
    for s in samples() {
        writeln!(out, "{}", s.reader).unwrap();
        if let (Some(key), Some(nonce)) = (s.key, s.nonce) {
            writeln!(out, "{} {nonce}", to_hex(&key)).unwrap();
        }
        for bytes in &s.bytes {
            writeln!(out, "{}", to_hex(bytes)).unwrap();
        }
        writeln!(out, "{}", kind(&s.result)).unwrap();
    }
    out.into_bytes()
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

/// A name: the first word of a value's `Debug`, its variant's.
fn name_of(value: &impl std::fmt::Debug) -> String {
    let text = format!("{value:?}");
    text.split(|c: char| !c.is_alphanumeric())
        .next()
        .unwrap_or_default()
        .to_owned()
}

/// What a reader read: the names, and the values.
#[derive(Default)]
struct Read {
    names: Vec<String>,
    values: Vec<String>,
}

impl Read {
    fn push(&mut self, name: String, value: String) {
        self.names.push(name);
        self.values.push(value);
    }

    fn one(value: &impl std::fmt::Debug) -> Self {
        Self::named(&name_of(value), value)
    }

    fn named(name: &str, value: &impl std::fmt::Debug) -> Self {
        let mut read = Self::default();
        read.push(name.to_owned(), format!("{value:?}"));
        read
    }
}

/// A message from the PC as `read` shows it: data as its length, and what a soft
/// value means after `as`.
fn host_value(msg: &HostMsg) -> String {
    match msg {
        HostMsg::Audio { seq, at, pcm } => {
            format!("Audio {{ seq: {seq}, at: {at}, pcm: {} bytes }}", pcm.len())
        }
        HostMsg::Frame {
            id,
            generation,
            seq,
            keyframe,
            pts_us,
            data,
        } => format!(
            "Frame {{ id: {id:?}, generation: {generation:?}, seq: {seq}, keyframe: \
             {keyframe}, pts_us: {pts_us}, data: {} bytes }}",
            data.len()
        ),
        HostMsg::Access { part } => {
            let role = if part.is_main() { "main" } else { "guest" };
            format!("{msg:?} as {role}")
        }
        HostMsg::Goodbye { reason } => format!("{msg:?} as {:?}", PcGoodbye::from_code(*reason)),
        HostMsg::Problem { error, .. } => format!("{msg:?} as {:?}", error.known()),
        HostMsg::PairResult { reason, .. } => {
            format!("{msg:?} as {:?}", PairRefusal::from_code(*reason))
        }
        _ => format!("{msg:?}"),
    }
}

/// A message from the headset as `read` shows it (see [`host_value`]).
fn client_value(msg: &ClientMsg) -> String {
    match msg {
        ClientMsg::Up { up, seq, at, data } => format!(
            "Up {{ up: {up}, seq: {seq}, at: {at}, data: {} bytes }}",
            data.len()
        ),
        ClientMsg::Goodbye { reason } => {
            format!("{msg:?} as {:?}", HeadsetGoodbye::from_code(*reason))
        }
        _ => format!("{msg:?}"),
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
/// into the PC's state (its value: the state) and every part after it checked against
/// that state.
fn headset_reads(records: &[Vec<u8>], session: bool) -> Result<Read, String> {
    let mut packets = HostMsg::assembler();
    if session {
        packets.set_limits(HostMsg::limits(true));
    }
    let mut state = PcState::default();
    let mut read = Read::default();
    for record in records {
        let Some(m) = packets.push(record).map_err(|e| packet_error(&e))? else {
            continue;
        };
        let Some(msg) = HostMsg::from_message(m).map_err(|e| io_error(&e))? else {
            continue;
        };
        match msg {
            HostMsg::Snapshot { parts } => {
                state = PcState::from_snapshot(&parts).map_err(|e| wire_error(&e))?;
                read.push("Snapshot".to_owned(), format!("{state:?}"));
            }
            other => {
                state.apply(&other).map_err(|e| wire_error(&e))?;
                read.push(name_of(&other), host_value(&other));
            }
        }
    }
    Ok(read)
}

/// The PC reads a headset's packets: each message put together and read, `Open` into
/// the headset's state (its value: the state) and every part after it into that state.
fn pc_reads(records: &[Vec<u8>], session: bool) -> Result<Read, String> {
    let mut packets = ClientMsg::assembler();
    if session {
        packets.set_limits(ClientMsg::limits(true));
    }
    let mut state = HeadsetState::default();
    let mut read = Read::default();
    for record in records {
        let Some(m) = packets.push(record).map_err(|e| packet_error(&e))? else {
            continue;
        };
        let Some(msg) = ClientMsg::from_message(m).map_err(|e| io_error(&e))? else {
            continue;
        };
        match msg {
            ClientMsg::Open { parts } => {
                state = HeadsetState::from_open(&parts).map_err(|e| wire_error(&e))?;
                read.push("Open".to_owned(), format!("{state:?}"));
            }
            other => {
                read.push(name_of(&other), client_value(&other));
                state.apply(other);
            }
        }
    }
    Ok(read)
}

/// What the sample's reader makes of its bytes: what it read, or the error it ended
/// on.
fn read(s: &Sample) -> Result<Read, String> {
    let datagram = || {
        assert_eq!(s.bytes.len(), 1, "{}: a datagram is one `bytes`", s.name);
        s.bytes[0].as_slice()
    };
    match s.reader.as_str() {
        "query" => QueryRef::read(datagram())
            .map(|q| Read::named("query", &q))
            .ok_or_else(|| "dropped".to_owned()),
        "answer" => AnswerRef::read(datagram())
            .map(|a| Read::named("answer", &a))
            .ok_or_else(|| "dropped".to_owned()),
        "records" => {
            let (key, first) = (s.key.unwrap(), s.nonce.unwrap());
            let plain =
                tcp::tests::open_records(&key, first, &s.bytes).map_err(|e| io_error(&e))?;
            let mut read = Read::default();
            for p in plain {
                read.push(
                    "record".to_owned(),
                    format!("{:?}", String::from_utf8_lossy(&p)),
                );
            }
            Ok(read)
        }
        "pc-first" => match handshake::read_first(&mut *receiver(&s.bytes)) {
            // The PC ends the connection on a hello that shares its record (PROTOCOL.md,
            // "In records"; `crates/prostir/src/pairing.rs`): this crate tells it so.
            Ok(First::Hello { alone: false, .. }) => Err("shares its record".to_owned()),
            Ok(first) => Ok(Read::one(&first)),
            Err(e) => Err(io_error(&e)),
        },
        "headset-answer" => handshake::read_answer(&mut *receiver(&s.bytes))
            .map(|a: Answer| Read::one(&a))
            .map_err(|e| io_error(&e)),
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
        let (result, values) = match catch_unwind(AssertUnwindSafe(|| read(s))) {
            Ok(Ok(read)) if read.names.is_empty() => {
                ("accepted nothing".to_owned(), Some("nothing".to_owned()))
            }
            Ok(Ok(read)) => (
                format!("accepted {}", read.names.join(", ")),
                Some(read.values.join("; ")),
            ),
            Ok(Err(error)) => (format!("refused {error}"), None),
            Err(_) => ("a panic".to_owned(), None),
        };
        if result != s.result {
            writeln!(
                wrong,
                "{}:\n  expected {}\n  actual   {result}",
                s.name, s.result
            )
            .unwrap();
        } else if values.as_deref().map(words) != s.read.as_deref().map(words) {
            writeln!(
                wrong,
                "{}: read\n  expected {}\n  actual   {}",
                s.name,
                s.read.as_deref().unwrap_or_default(),
                values.as_deref().unwrap_or_default()
            )
            .unwrap();
        }
    }
    assert!(
        wrong.is_empty(),
        "{wrong}\nWhat a reader refuses, and what it reads although it looks wrong, is part \
         of the protocol ({FILE}): change the reader back, or agree the change as a new \
         protocol version and change PROTOCOL.md, the sample and frozen.txt together."
    );
}
