//! Check 8, the mouse pointer: can it be put on a virtual display (as Prostir would,
//! when the headset points at one) and read back. It goes back where it was afterwards.

use std::thread;
use std::time::Duration;

use objc2_core_foundation::CGPoint;
use objc2_core_graphics::{CGDisplayBounds, CGError, CGEvent, CGWarpMouseCursorPosition};

use super::Ctx;
use super::report::Outcome;
use super::vdisplay::{Spec, VirtualDisplay};

fn pointer() -> Option<CGPoint> {
    let event = CGEvent::new(None)?;
    Some(CGEvent::location(Some(&event)))
}

fn near(a: CGPoint, b: CGPoint) -> bool {
    (a.x - b.x).abs() <= 1.0 && (a.y - b.y).abs() <= 1.0
}

pub fn check(_ctx: &Ctx) -> Outcome {
    let mut out = Outcome::default();
    let Some(original) = pointer() else {
        out.error("Pointer position read", "CGEventCreate gave nothing");
        out.mean("not checked: the pointer's position could not be read.");
        return out;
    };
    let display = match VirtualDisplay::ready(Spec::hidpi_1080(81)) {
        Ok(d) => d,
        Err(e) => {
            out.error("Virtual display for the pointer", e);
            out.mean("not checked: no virtual display (see Virtual displays).");
            return out;
        }
    };
    let bounds = CGDisplayBounds(display.id);
    let target = CGPoint {
        x: bounds.origin.x + bounds.size.width / 2.0,
        y: bounds.origin.y + bounds.size.height / 2.0,
    };
    let err = CGWarpMouseCursorPosition(target);
    // The position takes a moment to show in a new event.
    thread::sleep(Duration::from_millis(100));
    let landed = pointer();
    let on_display = err == CGError::Success && landed.is_some_and(|p| near(p, target));
    out.check(
        "Pointer moved onto the virtual display",
        on_display,
        match landed {
            Some(p) if err == CGError::Success => format!(
                "asked for ({:.0}, {:.0}), read back ({:.0}, {:.0})",
                target.x, target.y, p.x, p.y
            ),
            _ => format!("CGWarpMouseCursorPosition error {}", err.0),
        },
    );

    let err = CGWarpMouseCursorPosition(original);
    thread::sleep(Duration::from_millis(100));
    let back = err == CGError::Success && pointer().is_some_and(|p| near(p, original));
    out.check("Pointer put back where it was", back, "");
    drop(display);

    out.mean(if on_display {
        "the pointer can be placed on a virtual display, as Prostir's pointer would."
    } else {
        "the pointer could not be placed on a virtual display: Prostir would need \
         another way to move it there."
    });
    out
}
