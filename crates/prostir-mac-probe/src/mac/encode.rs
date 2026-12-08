//! Check 5, video encoding with VideoToolbox: which encoders this Mac has, and how fast
//! its hardware encodes the virtual display's frames in HEVC and H.264 with low-latency
//! rate control, as Prostir would stream them.
//!
//! Frames are fed at 60 a second, as a stream would need them: the latest frame the
//! capture gave (an unchanged desktop sends few new ones, so the same frame is often
//! encoded again), then made-up moving frames (stripes that shift every frame) for the
//! cost of a screen where everything changes, at 1920x1080 and at 3840x2160. Without
//! capture (no Screen Recording permission) only the made-up frames are encoded. The
//! made-up frames are a few IOSurface-backed buffers drawn once before any timing.
//!
//! Each run reports the time from handing a frame in to getting it out (which
//! includes any queue inside the encoder), then the time of a few frames encoded one
//! at a time, each finished before the next goes in (the encoder's own time).
//!
//! Last, after all the timing, a 3 s test video: the probe's own pattern (see
//! `crate::pattern`, nothing from the screen) in hardware HEVC with the same session
//! settings, saved as an MP4, to check that the headset plays what this Mac encodes.

use std::ffi::c_void;
use std::panic::{self, AssertUnwindSafe};
use std::ptr::{self, NonNull};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use objc2_core_foundation::{
    CFArray, CFBoolean, CFData, CFDictionary, CFNumber, CFRetained, CFString, CFType,
};
use objc2_core_media::{
    CMSampleBuffer, CMTime, CMVideoCodecType,
    kCMFormatDescriptionExtension_SampleDescriptionExtensionAtoms, kCMSampleAttachmentKey_NotSync,
    kCMTimeInvalid, kCMVideoCodecType_AV1, kCMVideoCodecType_H264, kCMVideoCodecType_HEVC,
};
use objc2_core_video::{
    CVPixelBuffer, CVPixelBufferCreate, CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow,
    CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags, CVPixelBufferUnlockBaseAddress,
    kCVPixelBufferIOSurfacePropertiesKey, kCVPixelFormatType_32BGRA,
};
use objc2_screen_capture_kit::{SCFrameStatus, SCStreamOutputType};

use crate::pattern;
use objc2_video_toolbox::{
    VTCompressionSession, VTCopyVideoEncoderList, VTEncodeInfoFlags, VTSessionCopyProperty,
    VTSessionSetProperty, kVTCompressionPropertyKey_AllowFrameReordering,
    kVTCompressionPropertyKey_AverageBitRate, kVTCompressionPropertyKey_ExpectedFrameRate,
    kVTCompressionPropertyKey_MaxFrameDelayCount, kVTCompressionPropertyKey_MaxKeyFrameInterval,
    kVTCompressionPropertyKey_PrioritizeEncodingSpeedOverQuality,
    kVTCompressionPropertyKey_ProfileLevel, kVTCompressionPropertyKey_RealTime,
    kVTProfileLevel_HEVC_Main_AutoLevel, kVTVideoEncoderList_CodecType,
    kVTVideoEncoderList_DisplayName, kVTVideoEncoderList_IsHardwareAccelerated,
    kVTVideoEncoderSpecification_EnableLowLatencyRateControl,
    kVTVideoEncoderSpecification_RequireHardwareAcceleratedVideoEncoder,
};

use super::capture::{Stream, find_display, frame_image, frame_status, video_config};
use super::report::Outcome;
use super::system::pixel_size;
use super::util::{SendBox, fourcc, mean_worst};
use super::vdisplay::{Spec, VirtualDisplay};
use super::{Ctx, mp4};

/// Frames a second fed to the encoder.
const FPS: i32 = 60;
/// The bit rate asked for, bits a second: plenty for a desktop at 4K.
const BIT_RATE: i32 = 30_000_000;
/// The saved video's file name, next to the report.
pub const VIDEO_FILE: &str = "prostir-mac-probe-video.mp4";
/// The test video's size: Prostir's stream of one display on a base M1 fits 1080p at
/// 60 frames a second, so this is what the headset would get from such a Mac.
const VIDEO_SIZE: (usize, usize) = (1920, 1080);
/// The test video's length.
const VIDEO_SECONDS: f64 = 3.0;
/// Frames encoded one at a time, each finished before the next goes in.
const ALONE_FRAMES: usize = 5;
/// The made-up frames' sizes, in pixels.
const MADE_SIZES: [(usize, usize); 2] = [(1920, 1080), (3840, 2160)];

struct EncoderInfo {
    codec: u32,
    name: String,
    hardware: bool,
}

/// The encoders VideoToolbox offers.
fn encoder_list() -> Result<Vec<EncoderInfo>, String> {
    let mut list: *const CFArray = ptr::null();
    // SAFETY: a valid out-pointer; no options.
    let status = unsafe { VTCopyVideoEncoderList(None, NonNull::from(&mut list)) };
    if status != 0 {
        return Err(status_text(status));
    }
    let list = NonNull::new(list.cast_mut()).ok_or("VideoToolbox gave no list")?;
    // SAFETY: a "Copy" function: the array is ours to release. It holds dictionaries
    // of each encoder's properties.
    let list = unsafe { CFRetained::from_raw(list) };
    // SAFETY: the encoders' list is an array of dictionaries from strings to values; the
    // cast only names the types.
    let list: &CFArray<CFDictionary<CFString, CFType>> = unsafe { list.cast_unchecked() };
    // SAFETY: statics of VideoToolbox.
    let (codec_key, name_key, hardware_key) = unsafe {
        (
            kVTVideoEncoderList_CodecType,
            kVTVideoEncoderList_DisplayName,
            kVTVideoEncoderList_IsHardwareAccelerated,
        )
    };
    let mut out = Vec::new();
    for dict in list {
        let codec = dict
            .get(codec_key)
            .and_then(|v| v.downcast_ref::<CFNumber>().and_then(CFNumber::as_i64))
            .unwrap_or(0);
        let name = dict
            .get(name_key)
            .and_then(|v| v.downcast_ref::<CFString>().map(ToString::to_string))
            .unwrap_or_default();
        let hardware = dict
            .get(hardware_key)
            .and_then(|v| v.downcast_ref::<CFBoolean>().map(CFBoolean::as_bool))
            .unwrap_or(false);
        out.push(EncoderInfo {
            codec: codec as u32,
            name,
            hardware,
        });
    }
    Ok(out)
}

/// An OSStatus of VideoToolbox, with the name of the common ones.
fn status_text(status: i32) -> String {
    let name = match status {
        -12900 => "property not supported",
        -12901 => "property read only",
        -12902 => "bad parameter",
        -12903 => "invalid session",
        -12908 => "no such encoder",
        -12915 => "encoder not available now",
        -12911 => "encoder failed",
        _ => "",
    };
    if name.is_empty() {
        format!("OSStatus {status}")
    } else {
        format!("{name} (OSStatus {status})")
    }
}

#[derive(Default)]
pub struct EncState {
    /// When each frame went in, by its number.
    sent: Vec<Instant>,
    /// How long the first frame took: it pays for whatever the encoder still sets up.
    first_ms: Option<f64>,
    /// How long each later frame took, in the order they came out.
    pub ms: Vec<f64>,
    bytes: u64,
    pub out_frames: u32,
    dropped: u32,
    first_error: Option<i32>,
    /// The encoded frames, when they are being kept for the video.
    video: Option<mp4::Video>,
}

/// Called by VideoToolbox, on a thread of its own, for each encoded (or dropped)
/// frame.
unsafe extern "C-unwind" fn on_encoded(
    refcon: *mut c_void,
    frame: *mut c_void,
    status: i32,
    flags: VTEncodeInfoFlags,
    sample: *mut CMSampleBuffer,
) {
    // A panic must not unwind into VideoToolbox.
    let _ = panic::catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `refcon` is the encoder's state, which it keeps alive until the
        // session is invalidated (after which no callback comes).
        let state = unsafe { &*refcon.cast::<Mutex<EncState>>() };
        let Ok(mut s) = state.lock() else { return };
        let n = frame.addr();
        if let Some(t) = s.sent.get(n).copied() {
            let ms = t.elapsed().as_secs_f64() * 1000.0;
            if n == 0 {
                s.first_ms = Some(ms);
            } else {
                s.ms.push(ms);
            }
        }
        if status != 0 {
            s.first_error.get_or_insert(status);
            return;
        }
        if flags.contains(VTEncodeInfoFlags::FrameDropped) {
            s.dropped += 1;
            return;
        }
        // SAFETY: a valid sample buffer, or null for a dropped frame.
        let Some(sample) = (unsafe { sample.as_ref() }) else {
            return;
        };
        s.out_frames += 1;
        // SAFETY: a valid sample buffer.
        s.bytes += unsafe { sample.total_sample_size() } as u64;
        if let Some(video) = s.video.as_mut() {
            keep_frame(video, sample);
        }
    }));
}

/// Whether an encoded frame starts a new group (a keyframe): it has no "not sync"
/// attachment.
fn is_sync(sample: &CMSampleBuffer) -> bool {
    // SAFETY: a valid sample buffer; its attachments are dictionaries.
    unsafe {
        let Some(array) = sample.sample_attachments_array(false) else {
            return true;
        };
        let array: &CFArray<CFDictionary<CFString, CFType>> = array.cast_unchecked();
        let Some(first) = array.get(0) else {
            return true;
        };
        !first
            .get(kCMSampleAttachmentKey_NotSync)
            .and_then(|v| v.downcast_ref::<CFBoolean>().map(CFBoolean::as_bool))
            .unwrap_or(false)
    }
}

/// The `hvcC` box's content of an encoded HEVC frame's format: its parameter sets, as
/// an MP4 file keeps them.
fn hvcc(sample: &CMSampleBuffer) -> Option<Vec<u8>> {
    // SAFETY: a valid sample buffer, and a static of CoreMedia; the extension is a
    // dictionary of atom names to their data.
    unsafe {
        let format = sample.format_description()?;
        let atoms =
            format.extension(kCMFormatDescriptionExtension_SampleDescriptionExtensionAtoms)?;
        let atoms: &CFDictionary<CFString, CFType> =
            atoms.downcast_ref::<CFDictionary>()?.cast_unchecked();
        let data = atoms.get(&CFString::from_static_str("hvcC"))?;
        Some(data.downcast_ref::<CFData>()?.to_vec())
    }
}

/// Keeps an encoded frame for the saved video.
fn keep_frame(video: &mut mp4::Video, sample: &CMSampleBuffer) {
    if video.hvcc.is_none() {
        video.hvcc = hvcc(sample);
    }
    // SAFETY: a valid sample buffer.
    let Some(block) = (unsafe { sample.data_buffer() }) else {
        return;
    };
    // SAFETY: a valid block buffer.
    let len = unsafe { block.data_length() };
    let start = video.data.len();
    video.data.resize(start + len, 0);
    let Some(dest) = NonNull::new(video.data[start..].as_mut_ptr()) else {
        video.data.truncate(start);
        return;
    };
    // SAFETY: `video.data` holds `len` bytes from `start`.
    if unsafe { block.copy_data_bytes(0, len, dest.cast()) } != 0 {
        video.data.truncate(start);
        return;
    }
    video.sizes.push(u32::try_from(len).unwrap_or(u32::MAX));
    if is_sync(sample) {
        video
            .sync
            .push(u32::try_from(video.sizes.len()).unwrap_or(u32::MAX));
    }
}

/// A hardware compression session and what its frames did.
pub struct Encoder {
    session: CFRetained<VTCompressionSession>,
    state: Arc<Mutex<EncState>>,
    next: usize,
    /// What became of the latency properties: whether each was taken, and what the
    /// session reads back.
    pub properties: String,
}

impl Drop for Encoder {
    fn drop(&mut self) {
        // No callback comes after this, so the state can go with the encoder.
        // SAFETY: a valid session; invalidating twice is allowed.
        unsafe { self.session.invalidate() };
    }
}

impl Encoder {
    pub fn new(
        codec: CMVideoCodecType,
        (w, h): (usize, usize),
        low_latency: bool,
        keep_stream: bool,
    ) -> Result<Self, String> {
        // SAFETY: statics of VideoToolbox.
        let (hardware_key, low_latency_key) = unsafe {
            (
                kVTVideoEncoderSpecification_RequireHardwareAcceleratedVideoEncoder,
                kVTVideoEncoderSpecification_EnableLowLatencyRateControl,
            )
        };
        let mut keys = vec![hardware_key];
        if low_latency {
            keys.push(low_latency_key);
        }
        let values = vec![CFBoolean::new(true); keys.len()];
        let spec = CFDictionary::<CFString, CFBoolean>::from_slices(&keys, &values);
        let state = Arc::new(Mutex::new(EncState {
            video: keep_stream.then(mp4::Video::default),
            ..EncState::default()
        }));
        let mut session: *mut VTCompressionSession = ptr::null_mut();
        // SAFETY: the specification is a CFString to CFBoolean dictionary as
        // documented; `on_encoded` matches the callback type, and its refcon is the
        // state, kept alive by the encoder past the session's end.
        let status = unsafe {
            VTCompressionSession::create(
                None,
                i32::try_from(w).unwrap_or(3840),
                i32::try_from(h).unwrap_or(2160),
                codec,
                Some(spec.as_opaque()),
                None,
                None,
                Some(on_encoded),
                Arc::as_ptr(&state).cast_mut().cast::<c_void>(),
                NonNull::from(&mut session),
            )
        };
        if status != 0 {
            return Err(status_text(status));
        }
        let session = NonNull::new(session).ok_or("VideoToolbox gave no session")?;
        // SAFETY: a "Create" function: the session is ours to release.
        let session = unsafe { CFRetained::from_raw(session) };
        let mut encoder = Self {
            session,
            state,
            next: 0,
            properties: String::new(),
        };
        // SAFETY: statics of VideoToolbox.
        let (realtime, reorder, delay, speed, bitrate, keyframes, rate, profile) = unsafe {
            (
                kVTCompressionPropertyKey_RealTime,
                kVTCompressionPropertyKey_AllowFrameReordering,
                kVTCompressionPropertyKey_MaxFrameDelayCount,
                kVTCompressionPropertyKey_PrioritizeEncodingSpeedOverQuality,
                kVTCompressionPropertyKey_AverageBitRate,
                kVTCompressionPropertyKey_MaxKeyFrameInterval,
                kVTCompressionPropertyKey_ExpectedFrameRate,
                kVTCompressionPropertyKey_ProfileLevel,
            )
        };
        // Real time, no B-frames, no frame held back (each frame out before the next
        // goes in), speed before quality, a keyframe every second so a player can
        // start anywhere.
        let latency = [
            (
                "RealTime",
                realtime,
                encoder.set(realtime, CFBoolean::new(true)),
            ),
            (
                "AllowFrameReordering",
                reorder,
                encoder.set(reorder, CFBoolean::new(false)),
            ),
            (
                "MaxFrameDelayCount",
                delay,
                encoder.set(delay, &CFNumber::new_i32(0)),
            ),
            (
                "PrioritizeEncodingSpeedOverQuality",
                speed,
                encoder.set(speed, CFBoolean::new(true)),
            ),
        ];
        encoder.set(bitrate, &CFNumber::new_i32(BIT_RATE));
        encoder.set(keyframes, &CFNumber::new_i32(FPS));
        encoder.set(rate, &CFNumber::new_i32(FPS));
        if codec == kCMVideoCodecType_HEVC {
            // SAFETY: a static of VideoToolbox.
            encoder.set(profile, unsafe { kVTProfileLevel_HEVC_Main_AutoLevel });
        }
        // The encoder sets itself up now rather than on the first frame, as a stream
        // would before its first frame is due.
        // SAFETY: a valid session.
        let status = unsafe { encoder.session.prepare_to_encode_frames() };
        if status != 0 {
            return Err(format!("preparing to encode: {}", status_text(status)));
        }
        encoder.properties = latency
            .iter()
            .map(|(name, key, status)| {
                let set = if *status == 0 {
                    "taken".to_owned()
                } else {
                    format!("refused, {}", status_text(*status))
                };
                format!("{name} {set}, reads {}", encoder.get(key))
            })
            .collect::<Vec<_>>()
            .join("; ");
        Ok(encoder)
    }

    /// Sets a property; one the encoder does not take is left as it is. The status of
    /// VTSessionSetProperty.
    fn set(&self, key: &CFString, value: &CFType) -> i32 {
        // SAFETY: each key is set with the value type VideoToolbox documents for it.
        unsafe { VTSessionSetProperty(&self.session, key, Some(value)) }
    }

    /// A property's value as the session reads it back.
    fn get(&self, key: &CFString) -> String {
        let mut value: *const CFType = ptr::null();
        // SAFETY: a valid out-pointer for one CF object.
        let status = unsafe {
            VTSessionCopyProperty(&self.session, key, None, (&raw mut value).cast::<c_void>())
        };
        if status != 0 {
            return format!("nothing ({})", status_text(status));
        }
        let Some(value) = NonNull::new(value.cast_mut()) else {
            return "nothing".to_owned();
        };
        // SAFETY: a "Copy" function: the value is ours to release.
        let value = unsafe { CFRetained::from_raw(value) };
        if let Some(b) = value.downcast_ref::<CFBoolean>() {
            return b.as_bool().to_string();
        }
        value
            .downcast_ref::<CFNumber>()
            .and_then(CFNumber::as_i64)
            .map_or_else(|| "a value".to_owned(), |n| n.to_string())
    }

    /// Encodes `image` and waits until it is out, as if no other frame were in the
    /// encoder; the time that took, in milliseconds.
    fn encode_alone(&mut self, image: &CVPixelBuffer) -> Result<f64, String> {
        let start = Instant::now();
        self.encode(image)?;
        // SAFETY: a valid session; an invalid time means all frames.
        let status = unsafe { self.session.complete_frames(kCMTimeInvalid) };
        if status != 0 {
            return Err(status_text(status));
        }
        Ok(start.elapsed().as_secs_f64() * 1000.0)
    }

    fn encode(&mut self, image: &CVPixelBuffer) -> Result<(), String> {
        let n = self.next;
        self.next += 1;
        // Not held during the call: the callback may come before it returns.
        if let Ok(mut s) = self.state.lock() {
            s.sent.push(Instant::now());
        }
        // SAFETY: a valid session and image; the frame's number rides as its refcon
        // (a number, never dereferenced).
        let status = unsafe {
            let pts = CMTime::new(n as i64, FPS);
            let duration = CMTime::new(1, FPS);
            self.session.encode_frame(
                image,
                pts,
                duration,
                None,
                ptr::without_provenance_mut(n),
                ptr::null_mut(),
            )
        };
        if status == 0 {
            Ok(())
        } else {
            Err(status_text(status))
        }
    }

    /// Waits for every frame and gives what came out.
    pub fn finish(&self) -> EncState {
        // SAFETY: a valid session; an invalid time means all frames.
        let _ = unsafe { self.session.complete_frames(kCMTimeInvalid) };
        match self.state.lock() {
            Ok(mut s) => std::mem::take(&mut *s),
            Err(p) => std::mem::take(&mut *p.into_inner()),
        }
    }
}

/// The latest frame the capture gave, shared with the capture's queue.
type Latest = Arc<Mutex<Option<SendBox<CFRetained<CVPixelBuffer>>>>>;

/// Where frames come from.
pub enum Source {
    Captured {
        latest: Latest,
        stream: Stream,
        /// How many frames with new content the capture gave.
        new_frames: Arc<AtomicU32>,
        _display: VirtualDisplay,
    },
    Made(Vec<CFRetained<CVPixelBuffer>>),
}

impl Source {
    fn frame(&self, n: usize) -> Option<CFRetained<CVPixelBuffer>> {
        match self {
            Self::Captured { latest, .. } => latest.lock().ok()?.as_ref().map(|f| f.0.clone()),
            Self::Made(frames) => frames.get(n % frames.len().max(1)).cloned(),
        }
    }
}

/// A virtual display being captured, its latest frame kept for the encoder.
fn captured_source() -> Result<(Source, (usize, usize)), String> {
    capture_display(VirtualDisplay::ready(Spec::hidpi_1080(51))?)
}

/// `display` being captured, its latest frame kept for the encoder. The size is in
/// pixels.
pub fn capture_display(display: VirtualDisplay) -> Result<(Source, (usize, usize)), String> {
    let sc_display = find_display(display.id, Duration::from_secs(5))?;
    let size = pixel_size(display.id).unwrap_or((3840, 2160));
    let latest: Latest = Arc::new(Mutex::new(None));
    let sink = Arc::clone(&latest);
    let new_frames = Arc::new(AtomicU32::new(0));
    let counter = Arc::clone(&new_frames);
    let config = video_config(display.id);
    let on_sample: super::capture::OnSample = Box::new(move |sample, _kind| {
        if frame_status(sample) != Some(SCFrameStatus::Complete) {
            return;
        }
        counter.fetch_add(1, Ordering::Relaxed);
        if let (Some(image), Ok(mut slot)) = (frame_image(sample), sink.lock()) {
            *slot = Some(SendBox(image));
        }
    });
    let stream = Stream::start(&sc_display, &config, SCStreamOutputType::Screen, on_sample)?;
    // The first frame, so encoding does not start with nothing.
    let start = Instant::now();
    while latest.lock().is_ok_and(|l| l.is_none()) && start.elapsed() < Duration::from_secs(2) {
        thread::sleep(Duration::from_millis(10));
    }
    Ok((
        Source::Captured {
            latest,
            stream,
            new_frames,
            _display: display,
        },
        size,
    ))
}

/// Four BGRA frames of diagonal stripes, each shifted from the one before, on
/// IOSurfaces like captured frames. Drawn here, once: the timing that follows only
/// hands them to the encoder.
fn made_frames(size: (usize, usize)) -> Result<Vec<CFRetained<CVPixelBuffer>>, String> {
    (0..4)
        .map(|k| {
            let buffer = new_buffer(size)?;
            fill(&buffer, size, |frame, stride| {
                fill_stripes(frame, stride, size, k * 48);
            });
            Ok(buffer)
        })
        .collect()
}

/// An empty BGRA buffer of `w` x `h` pixels on an IOSurface, like a captured frame.
fn new_buffer((w, h): (usize, usize)) -> Result<CFRetained<CVPixelBuffer>, String> {
    // SAFETY: a static of CoreVideo.
    let key = unsafe { kCVPixelBufferIOSurfacePropertiesKey };
    // An empty dictionary for this key asks for an IOSurface with default properties.
    let empty = CFDictionary::<CFString, CFType>::empty();
    let attributes =
        CFDictionary::<CFString, CFDictionary<CFString, CFType>>::from_slices(&[key], &[&empty]);
    let mut buffer: *mut CVPixelBuffer = ptr::null_mut();
    // SAFETY: valid attributes and out-pointer.
    let status = unsafe {
        CVPixelBufferCreate(
            None,
            w,
            h,
            kCVPixelFormatType_32BGRA,
            Some(attributes.as_opaque()),
            NonNull::from(&mut buffer),
        )
    };
    let buffer = NonNull::new(buffer)
        .filter(|_| status == 0)
        .ok_or_else(|| format!("CVPixelBufferCreate error {status}"))?;
    // SAFETY: a "Create" function: the buffer is ours to release.
    Ok(unsafe { CFRetained::from_raw(buffer) })
}

/// Hands `draw` the bytes of `buffer` (`h` rows of at least `w` BGRA pixels) and
/// the bytes from one row to the next, locked for writing.
fn fill(buffer: &CVPixelBuffer, (w, h): (usize, usize), draw: impl FnOnce(&mut [u8], usize)) {
    // SAFETY: locked for writing; the buffer holds `h` rows `stride` bytes apart.
    unsafe {
        if CVPixelBufferLockBaseAddress(buffer, CVPixelBufferLockFlags::empty()) != 0 {
            return;
        }
        let base = CVPixelBufferGetBaseAddress(buffer).cast::<u8>();
        let stride = CVPixelBufferGetBytesPerRow(buffer);
        if !base.is_null() && stride >= w * 4 && h > 0 {
            // The last row may end right after its pixels.
            let len = stride * (h - 1) + w * 4;
            draw(std::slice::from_raw_parts_mut(base, len), stride);
        }
        CVPixelBufferUnlockBaseAddress(buffer, CVPixelBufferLockFlags::empty());
    }
}

fn fill_stripes(frame: &mut [u8], stride: usize, (w, h): (usize, usize), shift: usize) {
    for (y, row) in frame.chunks_mut(stride).take(h).enumerate() {
        for (x, px) in row[..w * 4].as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let stripe = ((x + y + shift) / 32).is_multiple_of(2);
            px[0] = (x * 255 / w.max(1)) as u8;
            px[1] = (y * 255 / h.max(1)) as u8;
            px[2] = if stripe { 220 } else { 40 };
            px[3] = 255;
        }
    }
}

/// The test video: [`VIDEO_SECONDS`] of the probe's own pattern at 60 frames a second,
/// in a hardware HEVC session set up as for the timing above, saved as [`VIDEO_FILE`].
/// Each frame is drawn into one IOSurface buffer and is out of the encoder before the
/// next is drawn into it. Whether frames came out.
fn test_video(ctx: &Ctx, out: &Outcome) -> bool {
    let label = "HEVC, test video";
    let saved = "Video saved";
    let buffer = match new_buffer(VIDEO_SIZE) {
        Ok(b) => b,
        Err(e) => {
            out.error(saved, e);
            return false;
        }
    };
    let Some(mut encoder) = open(out, label, kCMVideoCodecType_HEVC, VIDEO_SIZE, true) else {
        out.no(saved, "no hardware HEVC session");
        return false;
    };
    out.info(format!("{label}: properties"), &encoder.properties);
    let frames = (VIDEO_SECONDS * f64::from(FPS)) as u32;
    // A slow Mac still gets a shorter video rather than none.
    let limit = Duration::from_secs_f64(VIDEO_SECONDS * 4.0);
    let start = Instant::now();
    for n in 0..frames {
        if start.elapsed() > limit {
            break;
        }
        fill(&buffer, VIDEO_SIZE, |frame, stride| {
            pattern::draw(frame, stride, VIDEO_SIZE, n);
        });
        if let Err(e) = encoder.encode_alone(&buffer) {
            out.error(format!("{label}: encoding"), e);
            break;
        }
        let next = start + Duration::from_secs_f64(f64::from(n + 1) / f64::from(FPS));
        if let Some(wait) = next.checked_duration_since(Instant::now()) {
            thread::sleep(wait);
        }
    }
    let s = encoder.finish();
    let ok = report(out, label, &s, VIDEO_SIZE, VIDEO_SECONDS);
    let bytes = s
        .video
        .as_ref()
        .filter(|v| !v.sizes.is_empty())
        .ok_or("no frames came out")
        .and_then(|v| {
            mp4::file(v, VIDEO_SIZE, FPS.unsigned_abs())
                .ok_or("no hvcC parameter sets from VideoToolbox")
        });
    match bytes {
        Ok(bytes) => match super::write_output(&ctx.out_dir, VIDEO_FILE, &bytes) {
            Ok(_) => out.yes(
                saved,
                format!(
                    "{VIDEO_FILE}, {} KB: the probe's own test pattern (nothing from the \
                     screen), {}x{} px, {FPS} frames a second",
                    bytes.len() / 1024,
                    VIDEO_SIZE.0,
                    VIDEO_SIZE.1
                ),
            ),
            Err(e) => out.error(saved, e.to_string()),
        },
        Err(e) => out.no(saved, e),
    }
    ok
}

impl Source {
    /// Frames with new content the capture gave so far (none for made-up frames).
    pub fn new_frames(&self) -> u32 {
        match self {
            Self::Captured { new_frames, .. } => new_frames.load(Ordering::Relaxed),
            Self::Made(_) => 0,
        }
    }

    /// Ends the capture, if this is one.
    pub fn stop(self) -> Result<(), String> {
        match self {
            Self::Captured { stream, .. } => stream.stop(),
            Self::Made(_) => Ok(()),
        }
    }
}

/// Feeds `source` to `encoder` at [`FPS`] for `seconds`; the first error, if any. An
/// encoder that holds each call until its frame is out may be slower than that: the
/// feeding then stops after twice `seconds`, and the report shows fewer frames in.
pub fn feed(encoder: &mut Encoder, source: &Source, seconds: f64) -> Option<String> {
    let start = Instant::now();
    let frames = (seconds * f64::from(FPS)) as usize;
    let limit = Duration::from_secs_f64(seconds * 2.0);
    for n in 0..frames {
        if start.elapsed() > limit {
            break;
        }
        if let Some(frame) = source.frame(n)
            && let Err(e) = encoder.encode(&frame)
        {
            return Some(e);
        }
        let next = start + Duration::from_secs_f64((n + 1) as f64 / f64::from(FPS));
        if let Some(wait) = next.checked_duration_since(Instant::now()) {
            thread::sleep(wait);
        }
    }
    None
}

/// One run: a session for `codec`, fed for `seconds`, and its lines in the report.
/// Whether the hardware encoder worked; the encoded frames when `keep` asked for them.
fn run(
    out: &Outcome,
    label: &str,
    codec: CMVideoCodecType,
    source: &Source,
    size: (usize, usize),
    seconds: f64,
    keep: bool,
) -> (bool, Option<mp4::Video>) {
    let Some(mut encoder) = open(out, label, codec, size, keep) else {
        return (false, None);
    };
    out.info(format!("{label}: properties"), &encoder.properties);
    let feed_error = feed(&mut encoder, source, seconds);
    let s = encoder.finish();
    if let Some(e) = feed_error {
        out.error(format!("{label}: encoding"), e);
    }
    let ok = report(out, label, &s, size, seconds);
    alone(out, label, &mut encoder, source);
    (ok, s.video)
}

/// A few frames encoded one at a time, each out before the next goes in: the
/// encoder's own time per frame, without any queue.
fn alone(out: &Outcome, label: &str, encoder: &mut Encoder, source: &Source) {
    let line = format!("{label}: one frame alone");
    let mut ms = Vec::new();
    for n in 0..ALONE_FRAMES {
        let Some(frame) = source.frame(n) else { break };
        match encoder.encode_alone(&frame) {
            Ok(t) => ms.push(t),
            Err(e) => {
                out.error(&line, e);
                return;
            }
        }
    }
    if let Some((mean, worst)) = mean_worst(&ms) {
        out.info(
            &line,
            format!(
                "mean {mean:.2} ms, worst {worst:.2} ms over {} frames, each out before \
                 the next went in",
                ms.len()
            ),
        );
    }
}

/// A hardware session for `codec`, with low-latency rate control when the encoder
/// takes it; its lines in the report.
pub fn open(
    out: &Outcome,
    label: &str,
    codec: CMVideoCodecType,
    size: (usize, usize),
    keep: bool,
) -> Option<Encoder> {
    let session_line = format!("{label}: hardware session, low latency");
    match Encoder::new(codec, size, true, keep) {
        Ok(e) => {
            out.yes(&session_line, "");
            Some(e)
        }
        Err(low_latency_error) => {
            out.no(&session_line, &low_latency_error);
            match Encoder::new(codec, size, false, keep) {
                Ok(e) => {
                    out.yes(format!("{label}: hardware session without low latency"), "");
                    Some(e)
                }
                Err(e) => {
                    out.no(format!("{label}: hardware session without low latency"), e);
                    None
                }
            }
        }
    }
}

/// What a run of `seconds` encoded, as lines of the report; whether frames came out.
pub fn report(
    out: &Outcome,
    label: &str,
    s: &EncState,
    size: (usize, usize),
    seconds: f64,
) -> bool {
    if let Some(status) = s.first_error {
        out.error(format!("{label}: encoded frames"), status_text(status));
    }
    out.info(
        format!("{label}: frames"),
        format!(
            "{} in, {} out, {} dropped, {}x{} px",
            s.sent.len(),
            s.out_frames,
            s.dropped,
            size.0,
            size.1
        ),
    );
    let first = s.first_ms.map(|first| format!("first frame {first:.2} ms"));
    let later = mean_worst(&s.ms)
        .map(|(mean, worst)| format!("later frames mean {mean:.2} ms, worst {worst:.2} ms"));
    let times: Vec<_> = first.into_iter().chain(later).collect();
    if !times.is_empty() {
        out.info(format!("{label}: submit to output"), times.join("; "));
    }
    let mbit = s.bytes as f64 * 8.0 / seconds / 1_000_000.0;
    out.info(
        format!("{label}: output"),
        format!(
            "{} KB in {seconds:.1} s ({mbit:.1} Mbit/s), {} B a frame",
            s.bytes / 1024,
            s.bytes / u64::from(s.out_frames.max(1))
        ),
    );
    s.out_frames > 0
}

pub fn check(ctx: &Ctx, out: &Outcome) {
    match encoder_list() {
        Ok(list) => {
            out.info("Encoders listed", format!("{}", list.len()));
            for (codec, name) in [
                (kCMVideoCodecType_H264, "H.264"),
                (kCMVideoCodecType_HEVC, "HEVC"),
                (kCMVideoCodecType_AV1, "AV1"),
            ] {
                let hardware: Vec<_> = list
                    .iter()
                    .filter(|e| e.codec == codec && e.hardware)
                    .map(|e| e.name.as_str())
                    .collect();
                out.check(
                    format!("Hardware {name} encoder"),
                    !hardware.is_empty(),
                    hardware.join(", "),
                );
            }
            let others: Vec<_> = list
                .iter()
                .map(|e| format!("{}{}", fourcc(e.codec), if e.hardware { " hw" } else { "" }))
                .collect();
            out.info("All encoders (codec)", others.join(" "));
        }
        Err(e) => out.error("Encoders listed", e),
    }

    // Drawn before anything is timed.
    let made: Vec<_> = MADE_SIZES
        .iter()
        .filter_map(|&size| match made_frames(size) {
            Ok(frames) => Some((Source::Made(frames), size)),
            Err(e) => {
                out.error(format!("Made-up moving frames, {}x{}", size.0, size.1), e);
                None
            }
        })
        .collect();

    let captured = if ctx.screen {
        captured_source()
    } else {
        Err("skipped: Screen Recording not granted".to_owned())
    };
    let captured = match captured {
        Ok(found) => {
            out.yes("Frames from the captured virtual display", "");
            Some(found)
        }
        Err(e) => {
            out.no(
                "Frames from the captured virtual display",
                format!("{e}; made-up frames only"),
            );
            None
        }
    };

    let mut hevc_ok = false;
    let mut h264_ok = false;
    if let Some((source, size)) = &captured {
        hevc_ok |= run(
            out,
            "HEVC, desktop",
            kCMVideoCodecType_HEVC,
            source,
            *size,
            3.0,
            false,
        )
        .0;
        h264_ok |= run(
            out,
            "H.264, desktop",
            kCMVideoCodecType_H264,
            source,
            *size,
            1.0,
            false,
        )
        .0;
    }
    if let Some((source, _)) = captured {
        let _ = source.stop();
    }
    for (source, size) in &made {
        for (codec, name) in [
            (kCMVideoCodecType_HEVC, "HEVC"),
            (kCMVideoCodecType_H264, "H.264"),
        ] {
            let label = format!("{name}, moving {}x{}", size.0, size.1);
            let ok = run(out, &label, codec, source, *size, 1.0, false).0;
            if codec == kCMVideoCodecType_HEVC {
                hevc_ok |= ok;
            } else {
                h264_ok |= ok;
            }
        }
    }

    // After all the timing, so its drawing slows none of it.
    hevc_ok |= test_video(ctx, out);

    out.mean(match (hevc_ok, h264_ok) {
        (true, true) => {
            "the hardware encodes both HEVC and H.264 here; the times above show whether \
             60 frames a second fit: \"submit to output\" includes any queue inside the \
             encoder, \"one frame alone\" is the encoder's own time per frame."
        }
        (true, false) => "the hardware encodes HEVC but not H.264 here.",
        (false, true) => "the hardware encodes H.264 but not HEVC here.",
        (false, false) => "no hardware encoding worked: Prostir could not stream from this Mac.",
    });
}
