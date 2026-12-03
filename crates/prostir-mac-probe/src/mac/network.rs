//! Check 7, the network: Prostir's TCP port and UDP discovery port, and one discovery
//! query sent as a broadcast, as the headset would.
//!
//! macOS 15 and later asks the user before an app may reach the local network, and
//! without that permission a send fails with "No route to host" (EHOSTUNREACH). Tools
//! started from Terminal are exempt (Apple's TN3179), so from there the probe cannot
//! test that permission. Started as the app it can: the first send makes macOS ask,
//! sends fail while the question is open, so the probe tries again for a while and
//! reports whether one got through.

use std::io;
use std::net::{Ipv4Addr, SocketAddrV4, TcpListener, UdpSocket};
use std::thread;
use std::time::{Duration, Instant};

use prostir_proto::discovery::{FindSecret, Query};
use prostir_proto::{DISCOVERY_PORT, TCP_PORT};

use super::Ctx;
use super::report::Outcome;

/// How long the app keeps trying while macOS asks for Local Network access.
const RETRY_FOR: Duration = Duration::from_secs(10);
const RETRY_EVERY: Duration = Duration::from_secs(1);

/// What the probe cannot tell about the Local Network permission from Terminal.
const TERMINAL_NOTE: &str = "Prostir's ports open and a discovery broadcast left this Mac. \
     The Local Network permission cannot be tested from Terminal (tools started there are \
     exempt), so this says nothing about discovery in the Prostir app: an app bundle will \
     need NSLocalNetworkUsageDescription and the user's consent on macOS 15 and later.";

fn unreachable(e: &io::Error) -> bool {
    e.raw_os_error() == Some(libc::EHOSTUNREACH)
}

pub fn check(ctx: &Ctx, out: &Outcome) {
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

    // From Terminal one try; in the app, tries until one gets through or the time is
    // up, while macOS's question may be open.
    let start = Instant::now();
    let mut tries = 0u32;
    let result = loop {
        tries += 1;
        let result = udp.send_to(&query, to);
        match &result {
            Err(e) if ctx.app && unreachable(e) && start.elapsed() < RETRY_FOR => {
                thread::sleep(RETRY_EVERY);
            }
            _ => break result,
        }
    };
    let waited = start.elapsed().as_secs();

    match &result {
        Ok(n) => out.yes(
            "Discovery query sent as a broadcast",
            if tries == 1 {
                format!("{n} bytes")
            } else {
                format!("{n} bytes, on try {tries}, after {waited} s of No route to host")
            },
        ),
        Err(e) if unreachable(e) => out.no(
            "Discovery query sent as a broadcast",
            if ctx.app {
                format!("No route to host, every try for {waited} s ({tries} tries)")
            } else {
                "No route to host".to_owned()
            },
        ),
        Err(e) => out.error("Discovery query sent as a broadcast", e.to_string()),
    }

    if !ctx.app {
        match &result {
            Ok(_) => {}
            Err(e) if unreachable(e) => out.mean(
                "the broadcast found no route. From Terminal this is not the Local Network \
                 permission (Terminal is exempt), so this Mac may have no network connected.",
            ),
            Err(e) => out.mean(format!("the discovery broadcast failed ({e}).")),
        }
        out.mean(TERMINAL_NOTE);
        return;
    }

    if !ctx.os_at_least(15, 0) {
        out.info(
            "Local Network permission",
            "macOS before 15 has none: nothing to ask for",
        );
        match &result {
            Ok(_) => out.mean(
                "Prostir's ports open and a discovery broadcast left this Mac; this macOS has \
                 no Local Network permission, so discovery needs nothing more.",
            ),
            Err(e) => out.mean(format!(
                "the discovery broadcast failed ({e}); before macOS 15 that is no permission, \
                 so this Mac may have no network connected."
            )),
        }
        return;
    }
    match &result {
        Ok(_) if tries == 1 => {
            out.yes(
                "Local Network permission",
                "seems granted: the first send went through",
            );
            out.mean(
                "the app could send a discovery broadcast at once: the Local Network \
                 permission seems granted (or macOS let the first send through while it \
                 asked). Prostir's discovery would work for an app.",
            );
        }
        Ok(_) => {
            out.yes(
                "Local Network permission",
                format!(
                    "seems granted: sends failed for {waited} s (most likely while macOS \
                     asked), then went through"
                ),
            );
            out.mean(
                "macOS asked for Local Network access and, once it was allowed, the discovery \
                 broadcast went through: Prostir's discovery works for an app after that one \
                 question.",
            );
        }
        Err(e) if unreachable(e) => {
            out.no(
                "Local Network permission",
                "seems not granted (or no network is connected)",
            );
            out.mean(format!(
                "every discovery broadcast for {waited} s found no route: either the Local \
                 Network permission was denied or not answered in time (System Settings, \
                 Privacy & Security, Local Network), or this Mac has no network connected. \
                 Prostir as an app would need that permission for discovery."
            ));
        }
        Err(e) => out.mean(format!("the discovery broadcast failed ({e}).")),
    }
}
