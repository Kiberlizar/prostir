//! Check 3, permissions: Screen Recording (asked for when missing) and Accessibility
//! (asked for at the start only when the input check is chosen; here only looked at).

use objc2_core_graphics::{CGPreflightScreenCaptureAccess, CGRequestScreenCaptureAccess};

use super::Ctx;
use super::ax;
use super::report::Outcome;

pub fn check(ctx: &Ctx, out: &Outcome) {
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
        out.mean(format!(
            "Screen Recording is missing: in System Settings, Privacy & Security, Screen & \
             System Audio Recording, turn it on for {}, then run the probe again.",
            ctx.who()
        ));
    }
    let trusted = ax::trusted();
    out.check(
        "Accessibility",
        trusted,
        match (trusted, ctx.input) {
            (true, _) => "granted",
            (false, true) => "not granted (asked for at the start)",
            (false, false) => "not granted (not asked for: the input check was not chosen)",
        },
    );
    if !trusted {
        out.mean(
            "Accessibility is not granted: the input check cannot run; Prostir would ask for \
             it only to type and click for the headset.",
        );
    }
}
