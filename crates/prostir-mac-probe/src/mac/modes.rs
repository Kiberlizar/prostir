//! Check 10, display modes: virtual displays at 90 and 120 Hz and an upright one
//! (1440x2560), and a live display given a new size (`applySettings:` again), as
//! Prostir would when the person changes a display's size in the headset.

use std::thread;
use std::time::{Duration, Instant};

use objc2_core_graphics::{
    CGDirectDisplayID, CGDisplayCopyAllDisplayModes, CGDisplayCopyDisplayMode, CGDisplayMode,
    CGDisplaySetDisplayMode, CGError,
};

use super::Ctx;
use super::report::Outcome;
use super::system::{active_displays, mode_text, wait_mode};
use super::vdisplay::{Spec, VirtualDisplay};

/// How long a changed display may take to show its new mode.
const CHANGE_WAIT: Duration = Duration::from_secs(3);

/// The current mode: pixels wide and high, and the refresh rate.
fn current(id: CGDirectDisplayID) -> Option<(usize, usize, f64)> {
    let mode = CGDisplayCopyDisplayMode(id)?;
    Some((
        CGDisplayMode::pixel_width(Some(&mode)),
        CGDisplayMode::pixel_height(Some(&mode)),
        CGDisplayMode::refresh_rate(Some(&mode)),
    ))
}

/// Makes a display with `spec` and reports whether its mode is the one asked for.
/// Whether it is.
fn try_spec(out: &Outcome, label: &str, spec: Spec, want: (usize, usize, f64)) -> bool {
    let display = match VirtualDisplay::ready(spec) {
        Ok(d) => d,
        Err(e) => {
            out.error(label, e);
            return false;
        }
    };
    wait_mode(display.id);
    let ok = current(display.id)
        .is_some_and(|(w, h, hz)| w == want.0 && h == want.1 && (hz - want.2).abs() < 1.0);
    out.check(label, ok, format!("in use: {}", mode_text(display.id)));
    ok
}

/// Waits until the display's pixel size is `size`; whether it got there.
fn wait_size(id: CGDirectDisplayID, size: (usize, usize)) -> bool {
    let start = Instant::now();
    loop {
        if current(id).is_some_and(|(w, h, _)| (w, h) == size) {
            return true;
        }
        if start.elapsed() >= CHANGE_WAIT {
            return false;
        }
        thread::sleep(Duration::from_millis(100));
    }
}

/// Switches the display to a mode of `size` pixels, if it lists one.
fn select_size(id: CGDirectDisplayID, size: (usize, usize)) -> Result<bool, String> {
    // SAFETY: no options.
    let modes = unsafe { CGDisplayCopyAllDisplayModes(id, None) }
        .ok_or("macOS lists no modes for the display")?;
    // SAFETY: the array holds CGDisplayModes.
    let modes = unsafe { modes.cast_unchecked::<CGDisplayMode>() };
    let Some(mode) = modes.iter().find(|m| {
        (
            CGDisplayMode::pixel_width(Some(m)),
            CGDisplayMode::pixel_height(Some(m)),
        ) == size
    }) else {
        return Ok(false);
    };
    // SAFETY: a mode of this display; no options.
    let err = unsafe { CGDisplaySetDisplayMode(id, Some(&mode), None) };
    if err != CGError::Success {
        return Err(format!("CGDisplaySetDisplayMode error {}", err.0));
    }
    Ok(wait_size(id, size))
}

/// Gives the live display one mode of `size` and reports what it shows afterwards.
fn change(out: &Outcome, display: &VirtualDisplay, size: (u32, u32)) -> bool {
    let label = format!("Live display changed to {}x{}", size.0, size.1);
    let want = (size.0 as usize, size.1 as usize);
    if let Err(e) = display.apply_modes(false, &[(size.0, size.1, 60.0)]) {
        out.error(&label, e);
        return false;
    }
    if wait_size(display.id, want) {
        out.yes(
            &label,
            format!("by applySettings: alone, {}", mode_text(display.id)),
        );
        return true;
    }
    // The new mode may only be listed, not chosen: choose it.
    match select_size(display.id, want) {
        Ok(true) => {
            out.yes(
                &label,
                format!(
                    "after applySettings: and choosing the mode, {}",
                    mode_text(display.id)
                ),
            );
            true
        }
        Ok(false) => {
            out.no(&label, format!("still {}", mode_text(display.id)));
            false
        }
        Err(e) => {
            out.error(&label, e);
            false
        }
    }
}

pub fn check(_ctx: &Ctx, out: &Outcome) {
    let hz90 = try_spec(
        out,
        "1920x1080 HiDPI at 90 Hz",
        Spec {
            refresh: 90.0,
            ..Spec::hidpi_1080(101)
        },
        (3840, 2160, 90.0),
    );
    let hz120 = try_spec(
        out,
        "1920x1080 HiDPI at 120 Hz",
        Spec {
            refresh: 120.0,
            ..Spec::hidpi_1080(102)
        },
        (3840, 2160, 120.0),
    );
    let upright = try_spec(
        out,
        "Upright 1440x2560 at 60 Hz",
        Spec {
            width: 1440,
            height: 2560,
            hidpi: false,
            refresh: 60.0,
            serial: 103,
        },
        (1440, 2560, 60.0),
    );

    let mut changed = false;
    match VirtualDisplay::ready(Spec {
        width: 2560,
        height: 1440,
        hidpi: false,
        refresh: 60.0,
        serial: 104,
    }) {
        Ok(display) => {
            out.info("Live display made", mode_text(display.id));
            changed = change(out, &display, (1920, 1080));
            if changed {
                changed = change(out, &display, (2560, 1440));
            }
            let listed = active_displays().contains(&display.id);
            out.check(
                "Same display afterwards",
                listed,
                format!("display ID {} still listed: {listed}", display.id),
            );
        }
        Err(e) => out.error("Live display made", e),
    }

    out.mean(match (hz90, hz120) {
        (true, true) => "virtual displays run at 90 and 120 Hz, the headset's own rates.",
        (true, false) => "virtual displays run at 90 Hz but not at 120 Hz.",
        (false, true) => "virtual displays run at 120 Hz but not at 90 Hz.",
        (false, false) => {
            "virtual displays did not take 90 or 120 Hz: Prostir would stream at 60 a second."
        }
    });
    out.mean(if upright {
        "an upright (portrait) display works."
    } else {
        "an upright (portrait) display did not come up as asked; see the lines above."
    });
    out.mean(if changed {
        "a live display can change its size and back, so Prostir can resize a display \
         without making a new one."
    } else {
        "a live display did not change its size: Prostir would make a new display instead."
    });
}
