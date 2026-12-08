//! Check 15, one program's sound (macOS 13 and later): a stream whose filter takes
//! a single running program, for a second, as Prostir would send only one program's
//! sound to the headset. A media player or a browser is picked when one runs; the
//! report never names the program. The sound itself is not kept.

use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use objc2::AnyThread;
use objc2::rc::Retained;
use objc2_core_media::CMTime;
use objc2_foundation::NSArray;
use objc2_screen_capture_kit::{
    SCContentFilter, SCRunningApplication, SCStreamConfiguration, SCStreamOutputType,
};

use super::Ctx;
use super::audio::{AudioStats, record};
use super::capture::{Stream, find_display, shareable_content};
use super::report::Outcome;
use super::vdisplay::{Spec, VirtualDisplay};

/// Programs that are likely to play sound, tried first (by bundle identifier).
const LIKELY: &[&str] = &[
    "com.apple.Music",
    "com.spotify.client",
    "com.apple.TV",
    "com.apple.podcasts",
    "com.apple.QuickTimePlayerX",
    "org.videolan.vlc",
    "com.apple.Safari",
    "com.google.Chrome",
    "org.mozilla.firefox",
    "com.microsoft.edgemac",
    "com.brave.Browser",
    "company.thebrowser.Browser",
];

/// A program to listen to, and whether it is one of the likely ones.
fn pick(apps: &NSArray<SCRunningApplication>) -> Option<(Retained<SCRunningApplication>, bool)> {
    let own = std::process::id();
    let others: Vec<_> = apps
        .iter()
        // SAFETY: a plain getter.
        .filter(|a| u32::try_from(unsafe { a.processID() }).ok() != Some(own))
        .collect();
    for id in LIKELY {
        // SAFETY: a plain getter.
        if let Some(app) = others
            .iter()
            // SAFETY: a plain getter.
            .find(|a| unsafe { a.bundleIdentifier() }.to_string() == *id)
        {
            return Some((app.clone(), true));
        }
    }
    others
        .into_iter()
        // SAFETY: a plain getter.
        .find(|a| !unsafe { a.bundleIdentifier() }.to_string().is_empty())
        .map(|a| (a, false))
}

pub fn check(ctx: &Ctx, out: &Outcome) {
    if !ctx.os_at_least(13, 0) {
        out.no("One program's sound", "needs macOS 13 or later");
        out.mean("no capture of a program's sound on this macOS.");
        return;
    }
    let display = match VirtualDisplay::ready(Spec::hidpi_1080(151)) {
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
    let apps = match shareable_content() {
        // SAFETY: a plain getter.
        Ok(content) => unsafe { content.applications() },
        Err(e) => {
            out.error("Programs listed", &e);
            out.mean(format!("not checked: {e}."));
            return;
        }
    };
    let Some((app, likely)) = pick(&apps) else {
        out.no("A program to listen to", "none running besides the probe");
        out.mean("not checked: no other program was running.");
        return;
    };
    out.info(
        "Program picked (not named here)",
        if likely {
            "a media player or a browser"
        } else {
            "another running program (no usual player or browser ran)"
        },
    );
    // SAFETY: a documented initialiser with objects of the types it takes; plain
    // setters with documented value types, all of macOS 13.
    let (filter, config) = unsafe {
        let filter = SCContentFilter::initWithDisplay_includingApplications_exceptingWindows(
            SCContentFilter::alloc(),
            &sc_display,
            &NSArray::from_retained_slice(&[app]),
            &NSArray::new(),
        );
        let config = SCStreamConfiguration::new();
        config.setCapturesAudio(true);
        config.setExcludesCurrentProcessAudio(true);
        config.setSampleRate(48_000);
        config.setChannelCount(2);
        config.setWidth(64);
        config.setHeight(64);
        config.setMinimumFrameInterval(CMTime::new(1, 1));
        (filter, config)
    };
    let stats = Arc::new(Mutex::new(AudioStats::default()));
    let sink = Arc::clone(&stats);
    let stream = match Stream::start_filtered(
        &filter,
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
            out.error("One program's sound capture started", &e);
            out.mean(format!(
                "capture of one program's sound did not start ({e})."
            ));
            return;
        }
    };
    out.yes("One program's sound capture started", "");
    thread::sleep(Duration::from_secs(1));
    if let Err(e) = stream.stop() {
        out.error("One program's sound capture stopped", e);
    }
    drop(display);

    let s = match stats.lock() {
        Ok(s) => s,
        Err(p) => p.into_inner(),
    };
    out.check(
        "Sound buffers in 1 s",
        s.buffers > 0,
        format!("{} ({} sample frames)", s.buffers, s.frames),
    );
    if s.buffers > 0 {
        out.info(
            "Sound present (not silence)",
            if s.heard {
                "something was playing"
            } else {
                "silence"
            },
        );
        out.mean(
            "one program's sound can be captured on its own, so Prostir could send just that \
             program's sound to the headset.",
        );
    } else {
        out.mean(
            "the capture of one program's sound started but gave nothing in a second; the \
             program may have played nothing (ScreenCaptureKit may send a program's sound only \
             while it plays).",
        );
    }
}
