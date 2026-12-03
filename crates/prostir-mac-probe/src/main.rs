//! A one-off check of a Mac, run once by someone who has one (no headset needed): do
//! the APIs a macOS part of Prostir would stand on work there, and how well. It makes
//! virtual displays (several, in several modes and places), captures and encodes them,
//! listens to the system's sound and to one program's, lists windows by count and
//! size, opens Prostir's ports, moves the pointer and, when asked, posts input into a
//! window of its own; then it writes what it found to `prostir-mac-probe-report.txt`
//! in `~/Prostir Probe`. Double-clicked as `Prostir Probe.app` it shows plain windows;
//! from Terminal it prints the same as it goes.
//!
//! Each check runs on its own thread with its own time limit, and whatever goes wrong
//! (an error, a panic, a hang) becomes a line of the report: nobody can run this before
//! the real Mac does, so the first run has to bring back as much as it can. The report
//! names neither the computer nor its user. Only the report and a test video (a pattern
//! the probe draws itself, nothing from the screen), or the report alone, are ever
//! sent, to the author of Prostir, and only after the person presses
//! «Надіслати» (builds without a bot send nothing); besides, one Prostir discovery query
//! goes on the local network.
//!
//! This is not the start of a macOS part of Prostir: none of this code is meant to stay.

#[cfg(target_os = "macos")]
mod mac;
#[cfg(any(target_os = "macos", test))]
mod pattern;

fn main() {
    #[cfg(target_os = "macos")]
    mac::run();
    #[cfg(not(target_os = "macos"))]
    println!("prostir-mac-probe checks a Mac for Prostir, so it runs on macOS only.");
}
