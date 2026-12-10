//! Check 13, the pointer apart from the picture: frames captured without it
//! (`showsCursor` off) while it moves on the virtual display, and its position and
//! shape read on their own, as Prostir would draw the pointer in the headset itself.
//! The pointer goes back where it was.

use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use objc2_app_kit::NSCursor;
use objc2_core_foundation::CGPoint;
use objc2_core_graphics::{CGDisplayBounds, CGWarpMouseCursorPosition};
use objc2_screen_capture_kit::{SCFrameStatus, SCStreamOutputType};

use super::Ctx;
use super::capture::{Stream, find_display, frame_status, video_config};
use super::mouse::{near, pointer};
use super::report::Outcome;
use super::util::on_main;
use super::vdisplay::{Spec, VirtualDisplay};

/// How long the pointer moves while frames are captured.
const MOVING: Duration = Duration::from_millis(1500);
const STEP: Duration = Duration::from_millis(16);

/// A pointer shape: its size in points and its hot spot.
type Shape = ((f64, f64), (f64, f64));

/// The system's pointer shape now; AppKit's, so asked on the main thread. `None` when
/// the main thread does not answer.
fn shape() -> Option<Option<Shape>> {
    on_main(Duration::from_secs(3), |_mtm| {
        #[expect(
            deprecated,
            reason = "`currentCursor` is only this program's pointer; the probe asks for the one the system shows"
        )]
        let cursor = NSCursor::currentSystemCursor()?;
        let size = cursor.image().size();
        let hot = cursor.hotSpot();
        Some(((size.width, size.height), (hot.x, hot.y)))
    })
}

pub fn check(ctx: &Ctx, out: &Outcome) {
    if !ctx.os_at_least(12, 3) {
        out.no("ScreenCaptureKit", "needs macOS 12.3 or later");
        out.mean("not checked: no screen capture on this macOS.");
        return;
    }
    let Some(original) = pointer() else {
        out.error("Pointer position read", "CGEventCreate gave nothing");
        out.mean("not checked: the pointer's position could not be read.");
        return;
    };
    let display = match VirtualDisplay::ready(Spec::hidpi_1080(131)) {
        Ok(d) => d,
        Err(e) => {
            out.error("Virtual display to capture", e);
            out.mean("not checked: no virtual display (see Virtual displays).");
            return;
        }
    };
    let sc_display = match find_display(display.id, Duration::from_secs(5)) {
        Ok(d) => d,
        Err(e) => {
            out.error("Virtual display found by ScreenCaptureKit", &e);
            out.mean(format!("not checked: {e}."));
            return;
        }
    };
    let counts = Arc::new(Mutex::new((0u32, 0u32)));
    let sink = Arc::clone(&counts);
    let config = video_config(display.id);
    // SAFETY: a plain setter.
    unsafe { config.setShowsCursor(false) };
    let stream = match Stream::start(
        &sc_display,
        &config,
        SCStreamOutputType::Screen,
        Box::new(move |sample, _kind| {
            if let Ok(mut c) = sink.lock() {
                match frame_status(sample) {
                    Some(SCFrameStatus::Complete) => c.0 += 1,
                    Some(SCFrameStatus::Idle) => c.1 += 1,
                    _ => {}
                }
            }
        }),
    ) {
        Ok(s) => s,
        Err(e) => {
            out.error("Capture without the pointer started", &e);
            out.mean(format!("not checked: capture did not start ({e})."));
            return;
        }
    };
    out.yes("Capture without the pointer started", "");
    // Let the first frame come, then count only what the pointer's moves bring.
    thread::sleep(Duration::from_millis(500));
    let before = counts.lock().map(|c| *c).unwrap_or_default();

    let b = CGDisplayBounds(display.id);
    let (cx, cy) = (
        b.origin.x + b.size.width / 2.0,
        b.origin.y + b.size.height / 2.0,
    );
    let start = Instant::now();
    let mut read_ok = 0u32;
    let mut reads = 0u32;
    while start.elapsed() < MOVING {
        let t = start.elapsed().as_secs_f64() * 4.0;
        let target = CGPoint {
            x: cx + 200.0 * t.cos(),
            y: cy + 200.0 * t.sin(),
        };
        let _ = CGWarpMouseCursorPosition(target);
        thread::sleep(STEP);
        reads += 1;
        if pointer().is_some_and(|p| near(p, target)) {
            read_ok += 1;
        }
    }
    let after = counts.lock().map(|c| *c).unwrap_or_default();
    let shape = shape();
    let _ = CGWarpMouseCursorPosition(original);
    if let Err(e) = stream.stop() {
        out.error("Capture stopped", e);
    }
    drop(display);

    let new_frames = after.0.saturating_sub(before.0);
    let idle = after.1.saturating_sub(before.1);
    out.info(
        "Frames while the pointer moved, pointer not drawn",
        format!("{new_frames} new, {idle} idle"),
    );
    out.check(
        "Pointer position read while it moved",
        read_ok > 0,
        format!("{read_ok} of {reads} reads where it was put"),
    );
    match shape {
        Some(Some(((w, h), (hx, hy)))) => out.yes(
            "Pointer shape read (NSCursor.currentSystemCursor)",
            format!("{w:.0}x{h:.0} pt, hot spot ({hx:.0}, {hy:.0})"),
        ),
        Some(None) => out.no("Pointer shape read (NSCursor.currentSystemCursor)", "nil"),
        None => out.error(
            "Pointer shape read (NSCursor.currentSystemCursor)",
            "the main thread did not answer within 3 s",
        ),
    }
    out.check(
        "Pointer put back where it was",
        pointer().is_some_and(|p| near(p, original)),
        "",
    );

    let shape_ok = matches!(shape, Some(Some(_)));
    out.mean(if new_frames <= 2 {
        "with the pointer left out, its moves bring no new frames: Prostir can send the \
         picture and the pointer apart, the pointer cheaply."
    } else {
        "even with the pointer left out, its moves brought new frames; see the lines above."
    });
    out.mean(if read_ok > 0 && shape_ok {
        "the pointer's position and shape can be read on their own, for the headset to draw."
    } else if read_ok > 0 {
        "the pointer's position can be read, but not its shape: the headset would draw a \
         standard arrow."
    } else {
        "the pointer's position could not be read back; see the lines above."
    });
}
