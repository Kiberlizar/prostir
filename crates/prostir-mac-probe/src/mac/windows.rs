//! Check 14, the list of windows, from CoreGraphics (`CGWindowListCopyWindowInfo`) and
//! from ScreenCaptureKit (`SCShareableContent.windows`), as Prostir would list windows
//! to show one apart. Only counts and sizes go into the report: never a window's title
//! or its program's name, which are not even read.

use std::time::Instant;

use objc2_core_foundation::{CFDictionary, CFNumber, CFString, CFType, CGRect};
use objc2_core_graphics::{
    CGRectMakeWithDictionaryRepresentation, CGWindowListCopyWindowInfo, CGWindowListOption,
    kCGNullWindowID, kCGWindowBounds, kCGWindowLayer,
};

use super::Ctx;
use super::capture::shareable_content;
use super::report::Outcome;

/// Sizes of windows: how many, the smallest and the largest (by area).
#[derive(Default)]
struct Sizes {
    count: usize,
    smallest: Option<(f64, f64)>,
    largest: Option<(f64, f64)>,
}

impl Sizes {
    fn add(&mut self, w: f64, h: f64) {
        self.count += 1;
        let area = |s: Option<(f64, f64)>| s.map(|(w, h)| w * h);
        if area(self.smallest).is_none_or(|a| w * h < a) {
            self.smallest = Some((w, h));
        }
        if area(self.largest).is_none_or(|a| w * h > a) {
            self.largest = Some((w, h));
        }
    }

    fn text(&self) -> String {
        match (self.smallest, self.largest) {
            (Some((sw, sh)), Some((lw, lh))) => {
                format!("{}, from {sw:.0}x{sh:.0} to {lw:.0}x{lh:.0} pt", self.count)
            }
            _ => format!("{}", self.count),
        }
    }
}

/// From CoreGraphics: all on-screen windows (by layer), and those of layer 0 (the
/// ordinary windows of programs) by size.
fn from_core_graphics() -> Option<(usize, Sizes)> {
    let list = CGWindowListCopyWindowInfo(
        CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements,
        kCGNullWindowID,
    )?;
    // SAFETY: the list holds one dictionary of properties for each window; statics of
    // CoreGraphics.
    let (list, bounds_key, layer_key) = unsafe {
        (
            list.cast_unchecked::<CFDictionary<CFString, CFType>>(),
            kCGWindowBounds,
            kCGWindowLayer,
        )
    };
    let mut all = 0;
    let mut ordinary = Sizes::default();
    for window in list {
        all += 1;
        let layer = window
            .get(layer_key)
            .and_then(|v| v.downcast_ref::<CFNumber>().and_then(CFNumber::as_i64))
            .unwrap_or(-1);
        if layer != 0 {
            continue;
        }
        let Some(bounds) = window.get(bounds_key) else {
            continue;
        };
        let Some(dict) = bounds.downcast_ref::<CFDictionary>() else {
            continue;
        };
        let mut rect = CGRect::default();
        // SAFETY: a dictionary representation of a rectangle, as documented.
        if unsafe { CGRectMakeWithDictionaryRepresentation(Some(dict), &raw mut rect) } {
            ordinary.add(rect.size.width, rect.size.height);
        }
    }
    Some((all, ordinary))
}

pub fn check(ctx: &Ctx, out: &Outcome) {
    let cg = from_core_graphics();
    match &cg {
        Some((all, ordinary)) => {
            out.yes(
                "CoreGraphics window list",
                format!("{all} windows on screen"),
            );
            out.info("Ordinary windows (layer 0), CoreGraphics", ordinary.text());
        }
        None => out.no(
            "CoreGraphics window list",
            "CGWindowListCopyWindowInfo gave nothing",
        ),
    }

    if !ctx.os_at_least(12, 3) {
        out.no("ScreenCaptureKit window list", "needs macOS 12.3 or later");
    } else if !ctx.screen {
        out.no(
            "ScreenCaptureKit window list",
            "skipped: Screen Recording not granted",
        );
    } else {
        let start = Instant::now();
        match shareable_content() {
            Ok(content) => {
                let ms = start.elapsed().as_millis();
                // SAFETY: plain getters.
                let (windows, apps) = unsafe { (content.windows(), content.applications()) };
                let mut on_screen = 0;
                let mut ordinary = Sizes::default();
                for window in &windows {
                    // SAFETY: plain getters.
                    let (visible, layer, frame) =
                        unsafe { (window.isOnScreen(), window.windowLayer(), window.frame()) };
                    if visible {
                        on_screen += 1;
                        if layer == 0 {
                            ordinary.add(frame.size.width, frame.size.height);
                        }
                    }
                }
                out.yes(
                    "ScreenCaptureKit window list",
                    format!(
                        "{} windows ({on_screen} on screen) of {} programs, in {ms} ms",
                        windows.count(),
                        apps.count()
                    ),
                );
                out.info(
                    "Ordinary windows on screen, ScreenCaptureKit",
                    ordinary.text(),
                );
            }
            Err(e) => out.error("ScreenCaptureKit window list", e),
        }
    }

    out.mean(if cg.is_some() {
        "the windows on screen can be listed with their sizes, so Prostir could offer single \
         windows to show apart (only counts and sizes are in this report)."
    } else {
        "the windows could not be listed; see the lines above."
    });
}
