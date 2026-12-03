//! Check 12, the changed areas ScreenCaptureKit marks in each frame
//! (`SCStreamFrameInfoDirtyRects`): are they there, how many, how much of the frame
//! they cover. First with nothing moving, then with the pointer moving on the virtual
//! display; the pointer goes back where it was.

use std::ptr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use objc2_core_foundation::{CFArray, CFDictionary, CFString, CFType, CGPoint, CGRect};
use objc2_core_graphics::{
    CGDisplayBounds, CGRectMakeWithDictionaryRepresentation, CGWarpMouseCursorPosition,
};
use objc2_core_media::CMSampleBuffer;
use objc2_core_video::{CVPixelBufferGetHeight, CVPixelBufferGetWidth};
use objc2_foundation::NSString;
use objc2_screen_capture_kit::{SCFrameStatus, SCStreamFrameInfoDirtyRects, SCStreamOutputType};

use super::Ctx;
use super::capture::{Stream, find_display, frame_image, frame_status, video_config};
use super::mouse::pointer;
use super::report::Outcome;
use super::vdisplay::{Spec, VirtualDisplay};

/// How long each phase captures.
const PHASE: Duration = Duration::from_millis(1500);
/// The pointer's step, every frame or so, while it moves.
const STEP: Duration = Duration::from_millis(16);

#[derive(Default, Clone, Copy)]
struct Phase {
    complete: u32,
    idle: u32,
    /// Frames that carried the attachment at all.
    with_rects: u32,
    rects: u64,
    /// The sum over frames of the share of the frame the rectangles cover.
    covered: f64,
}

/// The changed areas of a frame, when it says.
fn dirty_rects(sample: &CMSampleBuffer) -> Option<Vec<CGRect>> {
    // SAFETY: a valid sample buffer; the attachments are dictionaries of the frame's
    // info, whose dirty rects are an array of CGRect dictionaries.
    unsafe {
        let attachments = sample.sample_attachments_array(false)?;
        let attachments: &CFArray<CFDictionary<CFString, CFType>> = attachments.cast_unchecked();
        let info = attachments.get(0)?;
        // NSString and CFString are the same object ("toll-free bridged").
        let key: &CFString =
            &*ptr::from_ref::<NSString>(SCStreamFrameInfoDirtyRects).cast::<CFString>();
        let value = info.get(key)?;
        let array = value.downcast_ref::<CFArray>()?;
        let array: &CFArray<CFDictionary> = array.cast_unchecked();
        let mut rects = Vec::new();
        for dict in array {
            let mut rect = CGRect::default();
            if CGRectMakeWithDictionaryRepresentation(Some(&dict), &raw mut rect) {
                rects.push(rect);
            }
        }
        Some(rects)
    }
}

fn record(p: &mut Phase, sample: &CMSampleBuffer) {
    match frame_status(sample) {
        Some(SCFrameStatus::Complete) => p.complete += 1,
        Some(SCFrameStatus::Idle) => p.idle += 1,
        _ => {}
    }
    let Some(rects) = dirty_rects(sample) else {
        return;
    };
    p.with_rects += 1;
    p.rects += rects.len() as u64;
    if let Some(image) = frame_image(sample) {
        let area = (CVPixelBufferGetWidth(&image) * CVPixelBufferGetHeight(&image)) as f64;
        if area > 0.0 {
            let sum: f64 = rects.iter().map(|r| r.size.width * r.size.height).sum();
            p.covered += (sum / area).min(1.0);
        }
    }
}

fn report(out: &Outcome, label: &str, p: &Phase) {
    out.info(
        format!("{label}: frames"),
        format!("{} new, {} idle", p.complete, p.idle),
    );
    let detail = if p.with_rects == 0 {
        "none of them".to_owned()
    } else {
        format!(
            "{} frames, {:.1} rectangles each, covering {:.1}% of the frame on average",
            p.with_rects,
            p.rects as f64 / f64::from(p.with_rects),
            p.covered / f64::from(p.with_rects) * 100.0
        )
    };
    out.check(
        format!("{label}: changed areas given"),
        p.with_rects > 0,
        detail,
    );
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
    let display = match VirtualDisplay::ready(Spec::hidpi_1080(121)) {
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
    let phases = Arc::new(Mutex::new([Phase::default(); 2]));
    let which = Arc::new(AtomicUsize::new(0));
    let (sink, now) = (Arc::clone(&phases), Arc::clone(&which));
    let config = video_config(display.id);
    let stream = match Stream::start(
        &sc_display,
        &config,
        SCStreamOutputType::Screen,
        Box::new(move |sample, _kind| {
            if let Ok(mut p) = sink.lock() {
                let i = now.load(Ordering::Relaxed).min(1);
                record(&mut p[i], sample);
            }
        }),
    ) {
        Ok(s) => s,
        Err(e) => {
            out.error("Capture started", &e);
            out.mean(format!("not checked: capture did not start ({e})."));
            return;
        }
    };
    thread::sleep(PHASE);
    which.store(1, Ordering::Relaxed);
    // The pointer circles the middle of the virtual display.
    let b = CGDisplayBounds(display.id);
    let (cx, cy) = (
        b.origin.x + b.size.width / 2.0,
        b.origin.y + b.size.height / 2.0,
    );
    let start = Instant::now();
    while start.elapsed() < PHASE {
        let t = start.elapsed().as_secs_f64() * 4.0;
        let _ = CGWarpMouseCursorPosition(CGPoint {
            x: cx + 200.0 * t.cos(),
            y: cy + 200.0 * t.sin(),
        });
        thread::sleep(STEP);
    }
    let _ = CGWarpMouseCursorPosition(original);
    if let Err(e) = stream.stop() {
        out.error("Capture stopped", e);
    }
    drop(display);

    let p = match phases.lock() {
        Ok(p) => *p,
        Err(e) => *e.into_inner(),
    };
    report(out, "Nothing moving", &p[0]);
    report(out, "Pointer moving", &p[1]);
    out.check(
        "Pointer put back where it was",
        pointer().is_some_and(|now| super::mouse::near(now, original)),
        "",
    );

    let given = p[0].with_rects + p[1].with_rects;
    out.mean(if given > 0 {
        "ScreenCaptureKit marks the changed areas of frames: Prostir could encode or send \
         only what changed."
    } else {
        "no frame said which areas changed: Prostir would compare frames itself or send \
         whole frames."
    });
}
