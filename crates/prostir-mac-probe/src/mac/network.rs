//! Check 7, the network: Prostir's TCP port and UDP discovery port, and one discovery
//! query sent as a broadcast, as the headset would. macOS 15 and later asks the user
//! before a program may reach the local network; without that permission the send fails
//! with "No route to host" (EHOSTUNREACH).

use std::net::{Ipv4Addr, SocketAddrV4, TcpListener, UdpSocket};

use prostir_proto::discovery::{FindSecret, Query};
use prostir_proto::{DISCOVERY_PORT, TCP_PORT};

use super::Ctx;
use super::report::Outcome;

pub fn check(ctx: &Ctx) -> Outcome {
    let mut out = Outcome::default();
    match TcpListener::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, TCP_PORT)) {
        Ok(_) => out.yes(format!("TCP port {TCP_PORT} opened"), ""),
        Err(e) => out.error(format!("TCP port {TCP_PORT} opened"), e.to_string()),
    }
    let udp = match UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, DISCOVERY_PORT)) {
        Ok(s) => {
            out.yes(format!("UDP port {DISCOVERY_PORT} opened"), "");
            s
        }
        Err(e) => {
            out.error(format!("UDP port {DISCOVERY_PORT} opened"), e.to_string());
            out.mean(format!(
                "the discovery port {DISCOVERY_PORT} could not be opened ({e}); another program \
                 may hold it."
            ));
            return out;
        }
    };
    if let Err(e) = udp.set_broadcast(true) {
        out.error("Broadcast allowed", e.to_string());
    }
    // A query for no PC in particular, with no headset name: what a headset sends while
    // it looks around. Nothing listens for it here; it only has to leave.
    let query = Query::new(std::iter::empty::<&FindSecret>(), "").encode();
    let to = SocketAddrV4::new(Ipv4Addr::BROADCAST, DISCOVERY_PORT);
    match udp.send_to(&query, to) {
        Ok(n) => {
            out.yes("Discovery query sent as a broadcast", format!("{n} bytes"));
            out.mean("Prostir's ports open and discovery can broadcast on the local network.");
        }
        Err(e) if e.raw_os_error() == Some(libc::EHOSTUNREACH) => {
            out.no(
                "Discovery query sent as a broadcast",
                "Local Network permission missing (macOS 15+)",
            );
            out.mean(if ctx.os_at_least(15, 0) {
                "the Local Network permission is missing: allow it for Terminal in System \
                 Settings, Privacy & Security, Local Network (or answer macOS's prompt), then \
                 run again. Prostir will need it too."
            } else {
                "the broadcast found no route; this Mac may have no network connected."
            });
        }
        Err(e) => {
            out.error("Discovery query sent as a broadcast", e.to_string());
            out.mean(format!("the discovery broadcast failed ({e})."));
        }
    }
    out
}
