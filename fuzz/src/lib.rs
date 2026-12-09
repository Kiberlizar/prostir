//! What the fuzz targets share: the fuzzer's bytes cut into records, records sent
//! through a link of memory, a message as the one packet it comes in, and a key pair
//! for the handshake over loopback.

use std::io;
use std::net::{SocketAddr, TcpListener};
use std::sync::OnceLock;

use prostir_proto::link::{Class, LinkInfo, MAX_RECORD, RecordReceiver, RecordSender, memory};
use prostir_proto::packet::{self, Assembler, Message};
use prostir_proto::secure::Identity;

/// The fuzzer's bytes as records: each a `u16` little-endian length, then that many
/// bytes (or what is left). See [`frame_records`] for the other way.
pub fn records(mut data: &[u8]) -> Vec<&[u8]> {
    let mut out = Vec::new();
    while let Some((len, rest)) = data.split_first_chunk::<2>() {
        let len = usize::from(u16::from_le_bytes(*len)).min(MAX_RECORD);
        let (record, after) = rest.split_at(len.min(rest.len()));
        out.push(record);
        data = after;
    }
    out
}

/// Records as [`records`] reads them back: for the seeds.
pub fn frame_records(records: &[Vec<u8>]) -> Vec<u8> {
    let mut out = Vec::new();
    for r in records {
        let len = u16::try_from(r.len()).unwrap_or(u16::MAX);
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(r.get(..usize::from(len)).unwrap_or(r));
    }
    out
}

/// `records` sent through a link of memory, which then closes: its receiving end.
pub fn receiver(records: &[&[u8]]) -> Box<dyn RecordReceiver> {
    let (mut from, to) = memory::pair(records.len() + 1);
    for r in records {
        from.sender.send(0, Class::Reliable, &[r]).unwrap();
    }
    from.sender.finish().unwrap();
    to.receiver
}

/// The records a sender sends, kept.
#[derive(Default)]
pub struct Records(pub Vec<Vec<u8>>);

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

/// The one packet of a whole message with `tag` and `payload` (flags, lane 0, the
/// message's header, the payload): a record.
pub fn whole_packet(tag: u8, payload: &[u8]) -> Vec<u8> {
    let len = u32::try_from(payload.len()).unwrap_or(u32::MAX);
    let mut out = vec![3, 0, tag];
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(payload);
    out
}

/// The message `tag` with `payload` as `packets` puts it together from one packet;
/// `None` where the packet is refused (too large for its limits).
pub fn message(packets: &mut Assembler, tag: u8, payload: &[u8]) -> Option<Message> {
    if payload.len() > packet::MAX_BODY - packet::MESSAGE_HEADER {
        return None;
    }
    packets.push(&whole_packet(tag, payload)).ok().flatten()
}

/// A key pair for the handshake over loopback, made once.
pub fn identity() -> &'static Identity {
    static ID: OnceLock<Identity> = OnceLock::new();
    ID.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!("prostir-fuzz-{}", std::process::id()));
        let id = Identity::load_or_create(&dir.join("key")).unwrap();
        let _ = std::fs::remove_dir_all(dir);
        id
    })
}

/// A listener on loopback for the handshake targets, made once.
pub fn listener() -> &'static (TcpListener, SocketAddr) {
    static L: OnceLock<(TcpListener, SocketAddr)> = OnceLock::new();
    L.get_or_init(|| {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        (l, addr)
    })
}
