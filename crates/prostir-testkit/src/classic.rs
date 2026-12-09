//! The classic handshake of older builds (0.1, and development builds from before
//! ML-KEM): `Noise_XX_25519_AESGCM_BLAKE2s`, no prologue, empty payloads, the headset's
//! first message its ephemeral key alone. A headset and a PC of it, to check that this
//! build only turns such a headset away, and tells its user to update a PC of it.

use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use prostir_proto::link::{
    Class, Closer, Link, LinkInfo, PeerInfo, RecordReceiver, RecordSender, Via,
};
use snow::TransportState;

const NOISE: &str = "Noise_XX_25519_AESGCM_BLAKE2s";
/// The largest Noise message.
const MAX_NOISE: usize = 65535;

fn err(e: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, e.to_string())
}

fn send_frame(mut s: &TcpStream, message: &[u8]) -> io::Result<()> {
    let len = u16::try_from(message.len()).map_err(err)?;
    s.write_all(&[&len.to_be_bytes()[..], message].concat())
}

fn read_frame(mut s: &TcpStream, buf: &mut [u8]) -> io::Result<usize> {
    let mut len = [0u8; 2];
    s.read_exact(&mut len)?;
    let len = usize::from(u16::from_be_bytes(len));
    s.read_exact(&mut buf[..len])?;
    Ok(len)
}

/// A headset of the classic handshake, with a key of its own.
pub struct ClassicHeadset {
    private: Vec<u8>,
    /// Its long-term public key.
    pub public: [u8; 32],
}

impl Default for ClassicHeadset {
    fn default() -> Self {
        Self::new()
    }
}

impl ClassicHeadset {
    pub fn new() -> Self {
        let Ok(suite) = NOISE.parse() else {
            unreachable!("{NOISE} is a suite snow knows");
        };
        let pair = match snow::Builder::new(suite).generate_keypair() {
            Ok(pair) => pair,
            Err(why) => panic!("no key pair for the fake headset: {why}"),
        };
        let Ok(public) = pair.public.try_into() else {
            unreachable!("a public key of {NOISE} is 32 bytes");
        };
        Self {
            public,
            private: pair.private,
        }
    }

    /// Its handshake with the PC on `stream`, as 0.1 makes it: the link after it. Its
    /// records never change keys (it is only for the first few messages).
    pub fn connect(&self, stream: TcpStream) -> io::Result<Link> {
        let mut hs = snow::Builder::new(NOISE.parse().map_err(err)?)
            .local_private_key(&self.private)
            .map_err(err)?
            .build_initiator()
            .map_err(err)?;
        let (mut buf, mut payload) = (vec![0u8; MAX_NOISE], vec![0u8; MAX_NOISE]);
        // XX: -> e ; <- e, ee, s, es ; -> s, se
        let n = hs.write_message(&[], &mut buf).map_err(err)?;
        send_frame(&stream, &buf[..n])?;
        let len = read_frame(&stream, &mut buf)?;
        hs.read_message(&buf[..len], &mut payload).map_err(err)?;
        let n = hs.write_message(&[], &mut buf).map_err(err)?;
        send_frame(&stream, &buf[..n])?;
        let key: [u8; 32] = hs
            .get_remote_static()
            .and_then(|k| k.try_into().ok())
            .ok_or_else(|| err("no static key from the PC"))?;
        let binding = hs.get_handshake_hash().to_vec();
        let keys = Arc::new(Mutex::new(hs.into_transport_mode().map_err(err)?));
        let closer = {
            let stream = stream.try_clone()?;
            Closer::new(move || {
                let _ = stream.shutdown(Shutdown::Both);
            })
        };
        Ok(Link {
            sender: Box::new(Half {
                stream: stream.try_clone()?,
                keys: Arc::clone(&keys),
                plain: Vec::new(),
            }),
            receiver: Box::new(Half {
                stream,
                keys,
                plain: vec![0; MAX_NOISE],
            }),
            closer,
            peer: PeerInfo {
                key,
                binding,
                via: Via::Usb,
            },
        })
    }
}

/// A half of a classic link: records sealed or opened with the handshake's keys.
struct Half {
    stream: TcpStream,
    keys: Arc<Mutex<TransportState>>,
    plain: Vec<u8>,
}

impl RecordSender for Half {
    fn send(&mut self, _lane: u8, _class: Class, parts: &[&[u8]]) -> io::Result<()> {
        let plain = parts.concat();
        let mut sealed = vec![0u8; plain.len() + 16];
        let n = self
            .keys
            .lock()
            .map_err(|_| err("poisoned"))?
            .write_message(&plain, &mut sealed)
            .map_err(err)?;
        send_frame(&self.stream, &sealed[..n])
    }

    fn finish(&mut self) -> io::Result<()> {
        self.stream.shutdown(Shutdown::Write)
    }

    fn set_pace(&mut self, _bytes_per_sec: u64) {}

    fn link_info(&mut self) -> Option<LinkInfo> {
        None
    }
}

impl RecordReceiver for Half {
    fn recv(&mut self) -> io::Result<&[u8]> {
        let mut sealed = vec![0u8; MAX_NOISE];
        let len = read_frame(&self.stream, &mut sealed)?;
        let n = self
            .keys
            .lock()
            .map_err(|_| err("poisoned"))?
            .read_message(&sealed[..len], &mut self.plain)
            .map_err(err)?;
        Ok(&self.plain[..n])
    }

    fn set_idle_limit(&mut self, idle: Option<Duration>) {
        let _ = self
            .stream
            .set_read_timeout(idle.map(|d| d.max(Duration::from_millis(1))));
    }
}

/// A PC of the classic handshake on `stream`: reads the headset's first message,
/// whatever it is, as its own (an ephemeral key and a payload it never looks at), and
/// answers with the classic second message (96 bytes). What the headset sent after
/// that, until it closed.
pub fn answer_as_classic_pc(stream: &TcpStream) -> io::Result<Vec<u8>> {
    let pair = snow::Builder::new(NOISE.parse().map_err(err)?)
        .generate_keypair()
        .map_err(err)?;
    let mut hs = snow::Builder::new(NOISE.parse().map_err(err)?)
        .local_private_key(&pair.private)
        .map_err(err)?
        .build_responder()
        .map_err(err)?;
    let (mut buf, mut payload) = (vec![0u8; MAX_NOISE], vec![0u8; MAX_NOISE]);
    let len = read_frame(stream, &mut buf)?;
    hs.read_message(&buf[..len], &mut payload).map_err(err)?;
    let n = hs.write_message(&[], &mut buf).map_err(err)?;
    send_frame(stream, &buf[..n])?;
    let mut more = Vec::new();
    let _ = (&*stream).read_to_end(&mut more);
    Ok(more)
}
