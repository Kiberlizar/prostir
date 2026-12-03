//! A one-off check of a Mac, run once by someone who has one (no headset needed): do
//! the APIs a macOS part of Prostir would stand on work there, and how well. It makes
//! virtual displays, captures and encodes one of them, listens to the system's sound
//! for a second, opens Prostir's ports and moves the pointer, then writes what it found
//! to `prostir-mac-probe-report.txt` next to itself (and prints the same).
//!
//! Each check runs on its own thread with its own time limit, and whatever goes wrong
//! (an error, a panic, a hang) becomes a line of the report: nobody can run this before
//! the real Mac does, so the first run has to bring back as much as it can. Nothing
//! about the Mac is sent anywhere (the only packet that leaves is one Prostir discovery
//! query on the local network), and the report names neither the computer nor its user.
//!
//! This is not the start of a macOS part of Prostir: none of this code is meant to stay.

#[cfg(target_os = "macos")]
mod mac;

fn main() {
    #[cfg(target_os = "macos")]
    mac::run();
    #[cfg(not(target_os = "macos"))]
    println!("prostir-mac-probe checks a Mac for Prostir, so it runs on macOS only.");
}
