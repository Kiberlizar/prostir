//! Check 1, the system: macOS, the model, the processor, memory and the displays.
//! Nothing that names the computer or its user (no host name, user name or serial
//! number).

use std::thread;
use std::time::{Duration, Instant};

use objc2_core_graphics::{
    CGDirectDisplayID, CGDisplayBounds, CGDisplayCopyDisplayMode, CGDisplayIsBuiltin,
    CGDisplayMode, CGError, CGGetActiveDisplayList, CGMainDisplayID,
};

use super::Ctx;
use super::report::Outcome;
use super::util::{sysctl_string, sysctl_u64};

/// macOS's version from `kern.osproductversion` ("15.1.1"); zeros when unknown.
pub fn os_version() -> (u32, u32, u32) {
    let text = sysctl_string("kern.osproductversion").unwrap_or_default();
    let mut parts = text
        .split('.')
        .map(|p| p.trim().parse::<u32>().unwrap_or(0));
    (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    )
}

pub fn check(ctx: &Ctx, out: &Outcome) {
    let version = sysctl_string("kern.osproductversion").unwrap_or_else(|| "unknown".into());
    let build = sysctl_string("kern.osversion").unwrap_or_default();
    out.info("macOS", format!("{version} ({build})"));
    out.info(
        "Model",
        sysctl_string("hw.model").unwrap_or_else(|| "unknown".into()),
    );
    out.info(
        "Processor",
        sysctl_string("machdep.cpu.brand_string").unwrap_or_else(|| "unknown".into()),
    );
    let cores = sysctl_u64("hw.ncpu").unwrap_or(0);
    // Apple silicon has performance and efficiency cores (perflevel0 and 1).
    let core_text = match (
        sysctl_u64("hw.perflevel0.physicalcpu"),
        sysctl_u64("hw.perflevel1.physicalcpu"),
    ) {
        (Some(p), Some(e)) => format!("{cores} ({p} performance, {e} efficiency)"),
        _ => format!("{cores}"),
    };
    out.info("Cores", core_text);
    if let Some(bytes) = sysctl_u64("hw.memsize") {
        out.info("Memory", format!("{} GB", bytes / (1024 * 1024 * 1024)));
    }
    let translated = sysctl_u64("sysctl.proc_translated") == Some(1);
    out.info(
        "This program runs as",
        format!(
            "{}{}",
            std::env::consts::ARCH,
            if translated { " under Rosetta" } else { "" }
        ),
    );

    let ids = active_displays();
    out.info("Displays", format!("{}", ids.len()));
    let main = CGMainDisplayID();
    for (i, id) in ids.iter().enumerate() {
        let kind = if CGDisplayIsBuiltin(*id) {
            "built-in"
        } else {
            "external"
        };
        let main_text = if *id == main { ", main" } else { "" };
        out.info(
            format!("Display {}", i + 1),
            format!("{kind}{main_text}, {}", mode_text(*id)),
        );
    }

    if !ctx.os_at_least(12, 3) {
        out.mean(
            "macOS before 12.3 has no ScreenCaptureKit, which the capture of a macOS \
             part of Prostir would need.",
        );
    }
    if !ctx.os_at_least(13, 0) {
        out.mean("macOS before 13 cannot capture the system's sound with ScreenCaptureKit.");
    }
}

/// The displays macOS shows now (real and virtual).
pub fn active_displays() -> Vec<CGDirectDisplayID> {
    let mut ids: [CGDirectDisplayID; 32] = [0; 32];
    let mut count = 0u32;
    // SAFETY: the buffer holds 32 IDs, and the call writes at most that many.
    let err = unsafe { CGGetActiveDisplayList(32, ids.as_mut_ptr(), &raw mut count) };
    if err != CGError::Success {
        return Vec::new();
    }
    ids[..(count as usize).min(32)].to_vec()
}

/// How long a display's mode may read as unknown before it is reported so: a display
/// just made may take a moment to have one.
pub const MODE_WAIT: Duration = Duration::from_secs(2);

/// Waits up to [`MODE_WAIT`] until macOS gives the display's mode; whether it did.
pub fn wait_mode(id: CGDirectDisplayID) -> bool {
    let start = Instant::now();
    loop {
        if CGDisplayCopyDisplayMode(id).is_some() {
            return true;
        }
        if start.elapsed() >= MODE_WAIT {
            return false;
        }
        thread::sleep(Duration::from_millis(50));
    }
}

/// A display's current mode: "1920x1080 pt, 3840x2160 px (2x), 60 Hz", after
/// [`wait_mode`].
pub fn mode_text(id: CGDirectDisplayID) -> String {
    wait_mode(id);
    let bounds = CGDisplayBounds(id);
    let Some(mode) = CGDisplayCopyDisplayMode(id) else {
        return format!(
            "{}x{} pt, mode unknown",
            bounds.size.width, bounds.size.height
        );
    };
    let (w, h) = (
        CGDisplayMode::width(Some(&mode)),
        CGDisplayMode::height(Some(&mode)),
    );
    let (pw, ph) = (
        CGDisplayMode::pixel_width(Some(&mode)),
        CGDisplayMode::pixel_height(Some(&mode)),
    );
    let hz = CGDisplayMode::refresh_rate(Some(&mode));
    let scale = if w > 0 { pw as f64 / w as f64 } else { 0.0 };
    format!("{w}x{h} pt, {pw}x{ph} px ({scale:.0}x), {hz:.0} Hz")
}

/// A display's size in pixels now, if macOS knows its mode.
pub fn pixel_size(id: CGDirectDisplayID) -> Option<(usize, usize)> {
    let mode = CGDisplayCopyDisplayMode(id)?;
    Some((
        CGDisplayMode::pixel_width(Some(&mode)),
        CGDisplayMode::pixel_height(Some(&mode)),
    ))
}
