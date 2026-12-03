//! Check 11, where a virtual display sits: put left of the main display, then right
//! of it, through a display configuration for this program only (it ends with the
//! program), and read back where macOS put it.

use std::ptr;
use std::thread;
use std::time::{Duration, Instant};

use objc2_core_graphics::{
    CGBeginDisplayConfiguration, CGCancelDisplayConfiguration, CGCompleteDisplayConfiguration,
    CGConfigureDisplayOrigin, CGConfigureOption, CGDirectDisplayID, CGDisplayBounds,
    CGDisplayConfigRef, CGError, CGMainDisplayID,
};

use super::Ctx;
use super::report::Outcome;
use super::vdisplay::{Spec, VirtualDisplay};

/// How long a moved display may take to show its new place.
const MOVE_WAIT: Duration = Duration::from_secs(2);

/// Moves `id`'s top left corner to (`x`, `y`), in global points.
fn move_to(id: CGDirectDisplayID, x: i32, y: i32) -> Result<(), String> {
    let mut config: CGDisplayConfigRef = ptr::null_mut();
    // SAFETY: a valid out-pointer; the configuration is completed or cancelled below.
    let err = unsafe { CGBeginDisplayConfiguration(&raw mut config) };
    if err != CGError::Success {
        return Err(format!("CGBeginDisplayConfiguration error {}", err.0));
    }
    // SAFETY: the configuration begun above.
    let err = unsafe { CGConfigureDisplayOrigin(config, id, x, y) };
    if err != CGError::Success {
        // SAFETY: as above.
        let _ = unsafe { CGCancelDisplayConfiguration(config) };
        return Err(format!("CGConfigureDisplayOrigin error {}", err.0));
    }
    // SAFETY: as above; this ends the configuration.
    let err = unsafe { CGCompleteDisplayConfiguration(config, CGConfigureOption::ForAppOnly) };
    if err != CGError::Success {
        return Err(format!("CGCompleteDisplayConfiguration error {}", err.0));
    }
    Ok(())
}

/// Moves the display and reports where it is afterwards; whether it is where asked.
fn place(out: &Outcome, label: &str, id: CGDirectDisplayID, x: i32, y: i32) -> bool {
    if let Err(e) = move_to(id, x, y) {
        out.error(label, e);
        return false;
    }
    let start = Instant::now();
    let there = loop {
        let o = CGDisplayBounds(id).origin;
        let there = (o.x - f64::from(x)).abs() < 1.0 && (o.y - f64::from(y)).abs() < 1.0;
        if there || start.elapsed() >= MOVE_WAIT {
            break there;
        }
        thread::sleep(Duration::from_millis(100));
    };
    let b = CGDisplayBounds(id);
    out.check(
        label,
        there,
        format!(
            "asked for ({x}, {y}), read back ({:.0}, {:.0}), {:.0}x{:.0} pt",
            b.origin.x, b.origin.y, b.size.width, b.size.height
        ),
    );
    there
}

pub fn check(_ctx: &Ctx, out: &Outcome) {
    let display = match VirtualDisplay::ready(Spec::hidpi_1080(111)) {
        Ok(d) => d,
        Err(e) => {
            out.error("Virtual display to move", e);
            out.mean("not checked: no virtual display (see Virtual displays).");
            return;
        }
    };
    let main = CGDisplayBounds(CGMainDisplayID());
    let own = CGDisplayBounds(display.id);
    out.info(
        "Where macOS put it",
        format!(
            "({:.0}, {:.0}); the main display is {:.0}x{:.0} pt at ({:.0}, {:.0})",
            own.origin.x,
            own.origin.y,
            main.size.width,
            main.size.height,
            main.origin.x,
            main.origin.y
        ),
    );
    let top = main.origin.y as i32;
    let left = place(
        out,
        "Moved left of the main display",
        display.id,
        (main.origin.x - own.size.width) as i32,
        top,
    );
    let right = place(
        out,
        "Moved right of the main display",
        display.id,
        (main.origin.x + main.size.width) as i32,
        top,
    );
    drop(display);

    out.mean(if left && right {
        "Prostir can place its displays beside the real ones where the person wants them."
    } else {
        "a virtual display did not end up exactly where asked: macOS may shift it to fit \
         beside other displays; see the lines above."
    });
}
