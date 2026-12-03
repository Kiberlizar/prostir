//! Check 6, the system's sound through ScreenCaptureKit (macOS 13 and later): one
//! second of it, for its rate, its channels and whether anything was in it. The sound
//! itself is not kept. The stream needs a display to belong to; it is the probe's own
//! virtual one, and no frames of it are taken.

use std::ptr::NonNull;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use objc2_core_media::{CMAudioFormatDescriptionGetStreamBasicDescription, CMSampleBuffer, CMTime};
use objc2_screen_capture_kit::{SCStreamConfiguration, SCStreamOutputType};

use super::Ctx;
use super::capture::{Stream, find_display};
use super::report::Outcome;
use super::util::fourcc;
use super::vdisplay::{Spec, VirtualDisplay};

#[derive(Default)]
pub struct AudioStats {
    pub buffers: u32,
    pub frames: i64,
    rate: f64,
    channels: u32,
    format: u32,
    bits: u32,
    /// Whether any byte of the sound was not zero (silence is all zeros).
    pub heard: bool,
}

/// Counts a buffer of sound, and looks at it until something is heard.
pub fn record(s: &mut AudioStats, sample: &CMSampleBuffer) {
    s.buffers += 1;
    // SAFETY: a valid sample buffer; its format description, when there is one, is an
    // audio one, whose stream description lives as long as it does.
    unsafe {
        s.frames += sample.num_samples() as i64;
        if let Some(format) = sample.format_description() {
            let asbd = CMAudioFormatDescriptionGetStreamBasicDescription(&format);
            if let Some(asbd) = asbd.as_ref() {
                s.rate = asbd.mSampleRate;
                s.channels = asbd.mChannelsPerFrame;
                s.format = asbd.mFormatID;
                s.bits = asbd.mBitsPerChannel;
            }
        }
        if !s.heard
            && let Some(block) = sample.data_buffer()
        {
            let len = block.data_length();
            let mut bytes = vec![0u8; len];
            if let Some(dest) = NonNull::new(bytes.as_mut_ptr())
                && block.copy_data_bytes(0, len, dest.cast()) == 0
            {
                s.heard = bytes.iter().any(|b| *b != 0);
            }
        }
    }
}

pub fn check(ctx: &Ctx, out: &Outcome) {
    if !ctx.os_at_least(13, 0) {
        out.no("System sound capture", "needs macOS 13 or later");
        out.mean(
            "no capture of the system's sound on this macOS: Prostir would need a sound \
             driver of its own (such as BlackHole) for sound on the headset.",
        );
        return;
    }
    let display = match VirtualDisplay::ready(Spec::hidpi_1080(61)) {
        Ok(d) => d,
        Err(e) => {
            out.error("Virtual display for the stream", e);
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
    // SAFETY: plain setters with documented value types, all of macOS 13.
    let config = unsafe {
        let config = SCStreamConfiguration::new();
        config.setCapturesAudio(true);
        config.setExcludesCurrentProcessAudio(true);
        config.setSampleRate(48_000);
        config.setChannelCount(2);
        // The video part of the stream as small and as rare as it gets.
        config.setWidth(64);
        config.setHeight(64);
        config.setMinimumFrameInterval(CMTime::new(1, 1));
        config
    };
    let stats = Arc::new(Mutex::new(AudioStats::default()));
    let sink = Arc::clone(&stats);
    let stream = match Stream::start(
        &sc_display,
        &config,
        SCStreamOutputType::Audio,
        Box::new(move |sample, _kind| {
            if let Ok(mut s) = sink.lock() {
                record(&mut s, sample);
            }
        }),
    ) {
        Ok(s) => s,
        Err(e) => {
            out.error("System sound capture started", &e);
            out.mean(format!(
                "capture of the system's sound did not start ({e})."
            ));
            return;
        }
    };
    out.yes("System sound capture started", "");
    thread::sleep(Duration::from_secs(1));
    if let Err(e) = stream.stop() {
        out.error("System sound capture stopped", e);
    }
    drop(display);

    let s = match stats.lock() {
        Ok(s) => s,
        Err(p) => p.into_inner(),
    };
    out.info(
        "Sound buffers in 1 s",
        format!("{} ({} sample frames)", s.buffers, s.frames),
    );
    if s.buffers > 0 {
        out.info(
            "Format",
            format!(
                "{:.0} Hz, {} channels, {} {} bit",
                s.rate,
                s.channels,
                fourcc(s.format),
                s.bits
            ),
        );
        out.check(
            "Sound present (not silence)",
            s.heard,
            if s.heard {
                "something was playing"
            } else {
                "silence: nothing was playing, which is fine"
            },
        );
        out.mean(
            "the system's sound can be captured without any driver, so Prostir can send it to \
             the headset.",
        );
    } else {
        out.mean(
            "the sound capture started but gave nothing in a second; with nothing playing this \
             may be normal, so try once more with music playing.",
        );
    }
}
