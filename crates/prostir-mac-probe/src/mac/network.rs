//! Check 7, the network: Prostir's TCP port and UDP discovery port, and one discovery
//! query sent as a broadcast, as the headset would.
//!
//! macOS 15 and later asks the user before an app may reach the local network, and
//! without that permission a send fails with "No route to host" (EHOSTUNREACH). Tools
//! started from Terminal are exempt (Apple's TN3179), so the probe cannot test that
//! permission: it only shows that the ports open and a broadcast leaves.

use std::net::{Ipv4Addr, SocketAddrV4, TcpListener, UdpSocket};

use prostir_proto::discovery::{FindSecret, Query};
use prostir_proto::{DISCOVERY_PORT, TCP_PORT};

use super::Ctx;
use super::report::Outcome;

/// What the probe cannot tell about the Local Network permission.
const LOCAL_NETWORK: &str = "Prostir's ports open and a discovery broadcast left this Mac. \
     The Local Network permission cannot be tested from Terminal (tools started there are \
     exempt), so this says nothing about discovery in the Prostir app: an app bundle will \
     need NSLocalNetworkUsageDescription and the user's consent on macOS 15 and later.";

pub fn check(_ctx: &Ctx, out: &Outcome) {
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
            return;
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
            out.mean(LOCAL_NETWORK);
        }
        Err(e) if e.raw_os_error() == Some(libc::EHOSTUNREACH) => {
            out.no(
                "Discovery query sent as a broadcast",
                "No route to host (in an app: Local Network permission missing, macOS 15+)",
            );
            out.mean(
                "the broadcast found no route. From Terminal this is not the Local Network \
                 permission (Terminal is exempt), so this Mac may have no network connected.",
            );
            out.mean(LOCAL_NETWORK);
        }
        Err(e) => {
            out.error("Discovery query sent as a broadcast", e.to_string());
            out.mean(format!("the discovery broadcast failed ({e})."));
            out.mean(LOCAL_NETWORK);
        }
    }
}
