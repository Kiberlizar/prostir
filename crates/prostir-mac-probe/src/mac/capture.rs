//! ScreenCaptureKit: finding a display, a stream of its frames (or of the system's
//! sound), and check 4, the capture. Only the probe's own virtual display is ever
//! captured, never a real one.

use std::panic::{self, AssertUnwindSafe};
use std::ptr;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use block2::RcBlock;
use dispatch2::{DispatchQueue, DispatchRetained};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{AnyThread, DefinedClass, define_class, msg_send};
use objc2_core_foundation::{CFArray, CFDictionary, CFNumber, CFRetained, CFString};
use objc2_core_graphics::CGDirectDisplayID;
use objc2_core_media::{CMSampleBuffer, CMTime};
use objc2_core_video::{
    CVPixelBuffer, CVPixelBufferGetHeight, CVPixelBufferGetIOSurface,
    CVPixelBufferGetPixelFormatType, CVPixelBufferGetWidth,
    kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange,
};
use objc2_foundation::{NSArray, NSError, NSObject, NSObjectProtocol, NSString};
use objc2_screen_capture_kit::{
    SCContentFilter, SCDisplay, SCFrameStatus, SCShareableContent, SCStream, SCStreamConfiguration,
    SCStreamFrameInfoStatus, SCStreamOutput, SCStreamOutputType,
};

use super::Ctx;
use super::report::Outcome;
use super::system::pixel_size;
use super::util::{SendBox, fourcc, mean_worst, ns_error_text, wait_completion};
use super::vdisplay::{Spec, VirtualDisplay};

/// What a stream calls with each sample buffer (a frame, or a piece of sound).
pub type OnSample = Box<dyn FnMut(&CMSampleBuffer, SCStreamOutputType) + Send>;

pub struct OutputIvars {
    on_sample: Mutex<OnSample>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and this class has no Drop.
    #[unsafe(super(NSObject))]
    #[name = "ProstirProbeStreamOutput"]
    #[ivars = OutputIvars]
    pub struct StreamOutput;

    unsafe impl NSObjectProtocol for StreamOutput {}

    unsafe impl SCStreamOutput for StreamOutput {
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        fn did_output(
            &self,
            _stream: &SCStream,
            sample: &CMSampleBuffer,
            kind: SCStreamOutputType,
        ) {
            // A panic must not unwind into ScreenCaptureKit's queue.
            let _ = panic::catch_unwind(AssertUnwindSafe(|| {
                if let Ok(mut on_sample) = self.ivars().on_sample.lock() {
                    on_sample(sample, kind);
                }
            }));
        }
    }
);

impl StreamOutput {
    fn new(on_sample: OnSample) -> Retained<Self> {
        let this = Self::alloc().set_ivars(OutputIvars {
            on_sample: Mutex::new(on_sample),
        });
        // SAFETY: NSObject's init.
        unsafe { msg_send![super(this), init] }
    }
}

/// The display `id` as ScreenCaptureKit sees it. A display that was just made takes a
/// moment to appear there, so this asks again for up to `timeout`.
pub fn find_display(
    id: CGDirectDisplayID,
    timeout: Duration,
) -> Result<Retained<SCDisplay>, String> {
    let start = Instant::now();
    loop {
        let content = shareable_content()?;
        // SAFETY: plain getters.
        let found = unsafe { content.displays() }
            .iter()
            .find(|d| unsafe { d.displayID() } == id);
        if let Some(display) = found {
            return Ok(display);
        }
        if start.elapsed() >= timeout {
            return Err(format!(
                "ScreenCaptureKit does not list the virtual display after {} s",
                timeout.as_secs()
            ));
        }
        thread::sleep(Duration::from_millis(200));
    }
}

/// What can be captured now. Fails without the Screen Recording permission.
pub fn shareable_content() -> Result<Retained<SCShareableContent>, String> {
    let (tx, rx) = mpsc::channel();
    let block = RcBlock::new(move |content: *mut SCShareableContent, err: *mut NSError| {
        let result = match ns_error_text(err) {
            Some(e) => Err(e),
            // SAFETY: macOS passes a valid object or null.
            None => unsafe { Retained::retain(content) }
                .map(SendBox)
                .ok_or_else(|| "no shareable content and no error".to_owned()),
        };
        let _ = tx.send(result);
    });
    // SAFETY: the block has the signature the method documents.
    unsafe { SCShareableContent::getShareableContentWithCompletionHandler(&block) };
    match rx.recv_timeout(Duration::from_secs(5)) {
        Ok(result) => result.map(|b| b.0),
        Err(_) => Err("no answer from ScreenCaptureKit within 5 s".into()),
    }
}

/// A stream configuration for `display`'s frames: its full pixel size, at most 60
/// frames a second, in the 4:2:0 format the hardware encoders take as it is.
pub fn video_config(display_id: CGDirectDisplayID) -> Retained<SCStreamConfiguration> {
    let (w, h) = pixel_size(display_id).unwrap_or((3840, 2160));
    // SAFETY: plain setters with documented value types.
    unsafe {
        let config = SCStreamConfiguration::new();
        config.setWidth(w);
        config.setHeight(h);
        config.setMinimumFrameInterval(CMTime::new(1, 60));
        config.setPixelFormat(kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange);
        config.setQueueDepth(6);
        config.setShowsCursor(true);
        config
    }
}

/// A running stream; [`Stream::stop`] ends it.
pub struct Stream {
    stream: Retained<SCStream>,
    output: Retained<StreamOutput>,
    kind: SCStreamOutputType,
    _queue: DispatchRetained<DispatchQueue>,
}

impl Stream {
    /// Starts capturing `display` with `config`, calling `on_sample` for each sample
    /// of `kind` on a queue of the stream's own.
    pub fn start(
        display: &SCDisplay,
        config: &SCStreamConfiguration,
        kind: SCStreamOutputType,
        on_sample: OnSample,
    ) -> Result<Self, String> {
        // SAFETY: a documented initialiser, with objects of the types it takes.
        let filter = unsafe {
            SCContentFilter::initWithDisplay_excludingWindows(
                SCContentFilter::alloc(),
                display,
                &NSArray::new(),
            )
        };
        Self::start_filtered(&filter, config, kind, on_sample)
    }

    /// Starts capturing `display` with every program left out (their windows, and
    /// whatever of the menu bar is theirs), so only the bare desktop is in the
    /// frames: for the video that is shared. Also gives how many programs were left
    /// out.
    pub fn start_without_apps(
        display: &SCDisplay,
        config: &SCStreamConfiguration,
        kind: SCStreamOutputType,
        on_sample: OnSample,
    ) -> Result<(Self, usize), String> {
        let content = shareable_content()?;
        // SAFETY: a plain getter, then a documented initialiser with objects of the
        // types it takes.
        let (filter, count) = unsafe {
            let apps = content.applications();
            let filter = SCContentFilter::initWithDisplay_excludingApplications_exceptingWindows(
                SCContentFilter::alloc(),
                display,
                &apps,
                &NSArray::new(),
            );
            (filter, apps.count())
        };
        Ok((
            Self::start_filtered(&filter, config, kind, on_sample)?,
            count,
        ))
    }

    /// Starts a stream of what `filter` lets through (a display, or one program's
    /// sound), as [`Stream::start`] does.
    pub fn start_filtered(
        filter: &SCContentFilter,
        config: &SCStreamConfiguration,
        kind: SCStreamOutputType,
        on_sample: OnSample,
    ) -> Result<Self, String> {
        let queue = DispatchQueue::new("prostir.probe.capture", None);
        let output = StreamOutput::new(on_sample);
        // SAFETY: documented initialisers and methods, with objects of the types they
        // take; the output and the queue are kept alive as long as the stream.
        let stream = unsafe {
            let stream = SCStream::initWithFilter_configuration_delegate(
                SCStream::alloc(),
                filter,
                config,
                None,
            );
            stream
                .addStreamOutput_type_sampleHandlerQueue_error(
                    ProtocolObject::from_ref(&*output),
                    kind,
                    Some(&queue),
                )
                .map_err(|e| super::util::describe_error(&e))?;
            stream
        };
        wait_completion(Duration::from_secs(5), |block| {
            // SAFETY: the block has the documented signature.
            unsafe { stream.startCaptureWithCompletionHandler(Some(block)) };
        })?;
        Ok(Self {
            stream,
            output,
            kind,
            _queue: queue,
        })
    }

    pub fn stop(self) -> Result<(), String> {
        let result = wait_completion(Duration::from_secs(5), |block| {
            // SAFETY: as in `start`.
            unsafe { self.stream.stopCaptureWithCompletionHandler(Some(block)) };
        });
        // SAFETY: the output added in `start`.
        let _ = unsafe {
            self.stream
                .removeStreamOutput_type_error(ProtocolObject::from_ref(&*self.output), self.kind)
        };
        result
    }
}

/// The status ScreenCaptureKit gives a video frame: whether it has new content, or
/// only says that nothing changed (idle).
pub fn frame_status(sample: &CMSampleBuffer) -> Option<SCFrameStatus> {
    // SAFETY: a valid sample buffer; the attachments are dictionaries of the frame's
    // info, whose status is a number (SCFrameStatus).
    unsafe {
        let attachments = sample.sample_attachments_array(false)?;
        let attachments: &CFArray<CFDictionary<CFString, CFNumber>> = attachments.cast_unchecked();
        let info = attachments.get(0)?;
        // NSString and CFString are the same object ("toll-free bridged").
        let key: &CFString =
            &*ptr::from_ref::<NSString>(SCStreamFrameInfoStatus).cast::<CFString>();
        let status = info.get(key)?.as_isize()?;
        Some(SCFrameStatus(status))
    }
}

/// The frame of a video sample, when it carries one (idle ones do not).
pub fn frame_image(sample: &CMSampleBuffer) -> Option<CFRetained<CVPixelBuffer>> {
    // SAFETY: a valid sample buffer.
    unsafe { sample.image_buffer() }
}

#[derive(Default)]
struct CaptureStats {
    complete: u32,
    idle: u32,
    other: u32,
    on_iosurface: u32,
    size: Option<(usize, usize)>,
    format: Option<u32>,
    first: Option<Instant>,
    last: Option<Instant>,
    gaps_ms: Vec<f64>,
}

/// How long the capture check captures.
const CAPTURE_SECONDS: u64 = 3;

pub fn check(ctx: &Ctx, out: &Outcome) {
    if !ctx.os_at_least(12, 3) {
        out.no("ScreenCaptureKit", "needs macOS 12.3 or later");
        out.mean("no screen capture on this macOS: Prostir could not show this Mac's screens.");
        return;
    }
    let display = match VirtualDisplay::ready(Spec::hidpi_1080(11)) {
        Ok(d) => d,
        Err(e) => {
            out.error("Virtual display to capture", e);
            out.mean("not checked: no virtual display to capture (see Virtual displays).");
            return;
        }
    };
    let start = Instant::now();
    let sc_display = match find_display(display.id, Duration::from_secs(5)) {
        Ok(d) => d,
        Err(e) => {
            out.error("Virtual display found by ScreenCaptureKit", &e);
            out.mean(format!(
                "ScreenCaptureKit could not see the virtual display ({e}). Without the Screen \
                 Recording permission this is expected: grant it and run again."
            ));
            return;
        }
    };
    out.yes(
        "Virtual display found by ScreenCaptureKit",
        format!("after {} ms", start.elapsed().as_millis()),
    );

    let stats = Arc::new(Mutex::new(CaptureStats::default()));
    let sink = Arc::clone(&stats);
    let on_sample: OnSample = Box::new(move |sample, _kind| {
        let now = Instant::now();
        let Ok(mut s) = sink.lock() else { return };
        match frame_status(sample) {
            Some(SCFrameStatus::Complete) => s.complete += 1,
            Some(SCFrameStatus::Idle) => {
                s.idle += 1;
                return;
            }
            _ => {
                s.other += 1;
                return;
            }
        }
        if let Some(last) = s.last {
            s.gaps_ms
                .push(now.duration_since(last).as_secs_f64() * 1000.0);
        }
        s.first.get_or_insert(now);
        s.last = Some(now);
        if let Some(image) = frame_image(sample) {
            s.size = Some((
                CVPixelBufferGetWidth(&image),
                CVPixelBufferGetHeight(&image),
            ));
            s.format = Some(CVPixelBufferGetPixelFormatType(&image));
            if CVPixelBufferGetIOSurface(Some(&image)).is_some() {
                s.on_iosurface += 1;
            }
        }
    });
    let config = video_config(display.id);
    let stream = match Stream::start(&sc_display, &config, SCStreamOutputType::Screen, on_sample) {
        Ok(s) => s,
        Err(e) => {
            out.error("Capture started", &e);
            out.mean(format!(
                "capture did not start ({e}). If it names a permission or the user declining, \
                 grant Screen Recording to {} and run again.",
                ctx.who()
            ));
            return;
        }
    };
    out.yes("Capture started", "");
    thread::sleep(Duration::from_secs(CAPTURE_SECONDS));
    if let Err(e) = stream.stop() {
        out.error("Capture stopped", e);
    }
    drop(display);

    let s = match stats.lock() {
        Ok(s) => s,
        Err(p) => p.into_inner(),
    };
    let fps = f64::from(s.complete) / CAPTURE_SECONDS as f64;
    out.info(
        "Frames with new content",
        format!("{} in {CAPTURE_SECONDS} s ({fps:.1} a second)", s.complete),
    );
    out.info(
        "Frames saying nothing changed (idle)",
        format!("{}", s.idle),
    );
    if s.other > 0 {
        out.info(
            "Frames of other kinds (blank, suspended)",
            format!("{}", s.other),
        );
    }
    if let Some((w, h)) = s.size {
        out.info("Frame size", format!("{w}x{h} px"));
    }
    if let Some(f) = s.format {
        out.info("Pixel format", fourcc(f));
    }
    if s.complete > 0 {
        out.check(
            "Frames on IOSurface (no copy needed)",
            s.on_iosurface == s.complete,
            format!("{} of {}", s.on_iosurface, s.complete),
        );
    }
    if let Some((mean, worst)) = mean_worst(&s.gaps_ms) {
        out.info(
            "Time between new frames",
            format!("mean {mean:.1} ms, longest {worst:.1} ms"),
        );
    }

    if s.complete == 0 && s.idle == 0 {
        out.mean(
            "capture started but no frames came: Prostir could not stream this Mac's screens.",
        );
    } else {
        out.mean(format!(
            "capture of a virtual display works ({} new frames, {} idle in {CAPTURE_SECONDS} s \
             of an unchanged desktop).",
            s.complete, s.idle
        ));
        if s.complete < 30 {
            out.mean(
                "an unchanged screen sends few new frames: Prostir has to repeat the last \
                 frame itself, or the headset keeps showing it.",
            );
        }
        if s.complete > 0 && s.on_iosurface < s.complete {
            out.mean("some frames are not on an IOSurface: the encoder would need a copy.");
        }
    }
}
