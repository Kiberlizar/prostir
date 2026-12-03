//! Check 3, permissions: Screen Recording (asked for when missing) and Accessibility
//! (only looked at, never asked for).

use objc2_core_graphics::{CGPreflightScreenCaptureAccess, CGRequestScreenCaptureAccess};

use super::Ctx;
use super::report::Outcome;

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    /// Whether this process may use the Accessibility API (to send keys and clicks to
    /// other programs). Returns a C `Boolean`. Asks nothing of the user.
    fn AXIsProcessTrusted() -> u8;
}

pub fn check(_ctx: &Ctx) -> Outcome {
    let mut out = Outcome::default();
    if CGPreflightScreenCaptureAccess() {
        out.yes("Screen Recording", "granted");
        out.mean("Screen Recording is granted, so the capture checks could run.");
    } else {
        // Shows macOS's own prompt (or opens its settings) the first time; the grant
        // only counts for a process started after it.
        let now = CGRequestScreenCaptureAccess();
        out.no(
            "Screen Recording",
            if now {
                "granted just now; run the probe again"
            } else {
                "not granted; macOS was asked to show its prompt"
            },
        );
        out.mean(
            "Screen Recording is missing: in System Settings, Privacy & Security, Screen & \
             System Audio Recording, turn it on for Terminal, then run the probe again.",
        );
    }
    // SAFETY: no arguments, no state.
    let trusted = unsafe { AXIsProcessTrusted() } != 0;
    out.check(
        "Accessibility",
        trusted,
        if trusted {
            "granted"
        } else {
            "not granted (only looked at, nothing was asked)"
        },
    );
    if !trusted {
        out.mean(
            "Accessibility is not granted: fine for this probe; Prostir would ask for it only \
             to type and click for the headset.",
        );
    }
    out
}
