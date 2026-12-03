//! Check 9, three virtual displays at once (1920x1080 HiDPI at 60 Hz, as Prostir
//! would make them), each captured and encoded in HEVC at the same time for a few
//! seconds: does the hardware keep up with all three, and how long each frame takes.

use std::thread;
use std::time::Instant;

use objc2_core_media::kCMVideoCodecType_HEVC;

use super::Ctx;
use super::encode::{self, Encoder, Source, capture_display, feed};
use super::report::Outcome;
use super::util::{SendBox, mean_worst};
use super::vdisplay::{Spec, VirtualDisplay};

/// How long the three are encoded together.
const SECONDS: f64 = 3.0;
/// One frame's time at 60 frames a second, in ms.
const FRAME_MS: f64 = 1000.0 / 60.0;

pub fn check(ctx: &Ctx, out: &Outcome) {
    if !ctx.os_at_least(12, 3) {
        out.no("ScreenCaptureKit", "needs macOS 12.3 or later");
        out.mean("not checked: no screen capture on this macOS.");
        return;
    }
    let mut sources: Vec<(String, Source, (usize, usize))> = Vec::new();
    for k in 0..3u32 {
        let label = format!("Display {}", k + 1);
        match VirtualDisplay::ready(Spec::hidpi_1080(91 + k))
            .and_then(|d| capture_display(d, false))
        {
            Ok((source, size)) => {
                out.yes(
                    format!("{label}: made and captured"),
                    format!("{}x{} px", size.0, size.1),
                );
                sources.push((label, source, size));
            }
            Err(e) => out.error(format!("{label}: made and captured"), e),
        }
    }
    if sources.is_empty() {
        out.mean("not checked: no virtual display could be captured (see the lines above).");
        return;
    }

    let mut encoders: Vec<Option<Encoder>> = sources
        .iter()
        .map(|(label, _, size)| {
            encode::open(
                out,
                &format!("{label}, HEVC"),
                kCMVideoCodecType_HEVC,
                *size,
                false,
            )
        })
        .collect();
    let before: Vec<u32> = sources.iter().map(|(_, s, _)| s.new_frames()).collect();
    let start = Instant::now();
    // All three fed at once, each from a thread of its own, as three streams would be.
    let errors: Vec<Option<String>> = thread::scope(|scope| {
        let handles: Vec<_> = sources
            .iter()
            .zip(encoders.iter_mut())
            .map(|((_, source, _), encoder)| {
                let job = SendBox((encoder, source));
                scope.spawn(move || {
                    let (encoder, source) = job.into_inner();
                    encoder
                        .as_mut()
                        .and_then(|encoder| feed(encoder, source, SECONDS))
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| {
                h.join()
                    .unwrap_or_else(|_| Some("the feeding thread crashed".into()))
            })
            .collect()
    });
    let elapsed = start.elapsed().as_secs_f64();

    let mut worst_mean: Option<f64> = None;
    let mut working = 0;
    for (i, ((label, source, size), encoder)) in sources.iter().zip(&encoders).enumerate() {
        let captured = source.new_frames().saturating_sub(before[i]);
        out.info(
            format!("{label}: new frames from capture"),
            format!(
                "{captured} in {elapsed:.1} s ({:.1} a second, unchanged desktop)",
                f64::from(captured) / elapsed
            ),
        );
        let Some(encoder) = encoder else { continue };
        if let Some(Some(e)) = errors.get(i) {
            out.error(format!("{label}, HEVC: encoding"), e);
        }
        let state = encoder.finish();
        if encode::report(out, &format!("{label}, HEVC"), &state, *size, SECONDS) {
            working += 1;
        }
        if let Some((mean, _)) = mean_worst(&state.ms) {
            worst_mean = Some(worst_mean.map_or(mean, |w: f64| w.max(mean)));
        }
    }
    drop(encoders);
    for (_, source, _) in sources {
        let _ = source.stop();
    }

    match worst_mean {
        Some(mean) if working == 3 && mean < FRAME_MS => out.mean(format!(
            "three HiDPI 1080p displays were captured and encoded at once, at most {mean:.1} ms \
             a frame on average: 60 frames a second on each fit."
        )),
        Some(mean) if working == 3 => out.mean(format!(
            "three displays encoded at once took up to {mean:.1} ms a frame on average, more \
             than a frame lasts at 60 a second: three streams would need lower sizes or rates."
        )),
        _ => out.mean(format!(
            "only {working} of 3 displays were encoded at once; see the lines above."
        )),
    }
}
