//! The sockets a headset reaches the PC through, on Windows. Opened here as on Linux;
//! passed from the sockets' watcher (`PROSTIR_SOCKETS`, `WSADuplicateSocket`), kept
//! clear of what is not a query, and waited on without a thread per socket
//! (`WSAPoll`, `WSAEventSelect`) later.

use std::io;
use std::net::{Ipv4Addr, TcpListener, TcpStream, UdpSocket};

use anyhow::{Context, Result};

/// The sockets of the PC.
pub struct Sockets {
    /// Where connections come.
    pub tcp: TcpListener,
    /// Where discovery queries come; none with `--no-discovery`.
    pub udp: Option<UdpSocket>,
    /// A connection accepted already (by the light phase): set up before the rest.
    pub first: Option<TcpStream>,
}

impl Sockets {
    /// The TCP port connections come to.
    pub fn port(&self) -> u16 {
        self.tcp.local_addr().map_or(0, |a| a.port())
    }
}

/// The sockets passed from the watcher: none yet.
pub fn take() -> Result<Option<Sockets>> {
    Ok(None)
}

/// Opens the sockets here: TCP on `port`, and UDP on `discovery` (none: no discovery).
pub fn open(port: u16, discovery: Option<u16>) -> Result<Sockets> {
    let tcp = TcpListener::bind((Ipv4Addr::UNSPECIFIED, port))
        .with_context(|| format!("cannot listen on port {port}"))?;
    let udp = match discovery {
        None => None,
        Some(port) => Some(
            UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port))
                .with_context(|| format!("cannot listen for discovery on UDP port {port}"))?,
        ),
    };
    Ok(Sockets {
        tcp,
        udp,
        first: None,
    })
}

/// Whether the peer of `socket` closed its end: not looked at yet.
pub fn hung_up(_socket: &TcpStream) -> bool {
    false
}

/// Wakes a thread asleep in [`connection_or_wake`]; none can be made yet.
pub struct Waker;

/// What [`connection_or_wake`] watches besides the socket.
pub struct Woken;

/// A [`Waker`] and what it wakes: not there yet, so nothing listens.
pub fn waker() -> io::Result<(Waker, Woken)> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "listening for headsets is not there on Windows yet",
    ))
}

impl Waker {
    #[expect(
        clippy::needless_pass_by_ref_mut,
        reason = "the same signature as Linux's, which writes to its pipe"
    )]
    pub fn wake(&mut self) {}
}

/// Never reached: no [`Woken`] is ever made.
pub fn connection_or_wake(_listener: &TcpListener, _woken: &Woken) -> io::Result<bool> {
    Ok(false)
}

/// Never reached: no [`Woken`] is ever made. Should one be, the wait it is for ends
/// at once (no code typed) instead of looking again and again.
pub fn hang_up_or_wake(
    _socket: &TcpStream,
    _woken: &Woken,
    _timeout: std::time::Duration,
) -> io::Result<bool> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "waiting for a hang-up is not there on Windows yet",
    ))
}
