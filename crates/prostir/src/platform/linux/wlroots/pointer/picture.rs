//! The pointer's picture and what the core is told of it: how an output's frames and its
//! pointer session agree on whether the pointer is drawn in (`Overlay`), the picture as
//! the compositor captured it turned into the look the core gets, the events that tell
//! only what changed (`CursorTap`), and the shared-memory buffer the picture is
//! captured into. Nothing here talks to the compositor.

use std::fs::File;
use std::os::fd::{AsFd, AsRawFd, FromRawFd};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};

use anyhow::Result;
use log::warn;
use wayland_client::QueueHandle;
use wayland_client::protocol::wl_shm_pool;
use wayland_client::protocol::{wl_buffer, wl_shm};

use super::wayland::State;
use super::{Units, Waker};
use crate::encoder::Pause;
use crate::platform::linux::straighten;
use crate::platform::{CursorEvent, CursorImage, OutputKey};

/// What the frames pushed last had: none pushed (the capture paused or not running).
const NOT_PUSHED: u8 = 0;
const PUSHED_IN: u8 = 1;
const PUSHED_APART: u8 = 2;

/// How one output's frames have the pointer, which its pointer session and its
/// capture agree through: the session asks the pointer out or in, the capture
/// switches with its next frame and says what it pushed.
#[derive(Default)]
pub struct Overlay {
    /// The pointer left out of the frames, as asked.
    apart: AtomicBool,
    /// What the frames pushed last had (`PUSHED_*`).
    pushed: AtomicU8,
    /// The capture's pause, opened to switch at once.
    capture: Mutex<Option<Arc<Pause>>>,
    /// The pointer sessions' thread, woken when the frames switched.
    hub: Mutex<Option<Arc<Waker>>>,
}

impl Overlay {
    /// The pointer left out of the frames (`apart`) or drawn in: the capture switches
    /// at once (a frame waiting for a change is given up).
    pub fn ask(&self, apart: bool) {
        if self.apart.swap(apart, Ordering::Relaxed) != apart
            && let Some(pause) = &*self.capture.lock().unwrap()
        {
            pause.open_gate();
        }
    }

    /// Whether the next frame leaves the pointer out (the capture asks for each).
    pub fn asked(&self) -> bool {
        self.apart.load(Ordering::Relaxed)
    }

    /// A frame went out with the pointer left out (`apart`) or drawn in.
    pub fn pushed(&self, apart: bool) {
        self.set_pushed(if apart { PUSHED_APART } else { PUSHED_IN });
    }

    /// The capture stopped or paused: no frame goes out, the next one as asked.
    pub fn not_pushing(&self) {
        self.set_pushed(NOT_PUSHED);
    }

    fn set_pushed(&self, pushed: u8) {
        if self.pushed.swap(pushed, Ordering::Relaxed) != pushed
            && let Some(hub) = &*self.hub.lock().unwrap()
        {
            hub.wake();
        }
    }

    /// Whether the frames leave the pointer out now: those that went out last, or,
    /// with none going out, the next one.
    pub fn frames_apart(&self) -> bool {
        match self.pushed.load(Ordering::Relaxed) {
            PUSHED_APART => true,
            PUSHED_IN => false,
            _ => self.asked(),
        }
    }

    /// The capture that runs now (its pause), none when it ended.
    pub fn capture(&self, pause: Option<Arc<Pause>>) {
        *self.capture.lock().unwrap() = pause;
    }

    pub(super) fn hub(&self, waker: Option<Arc<Waker>>) {
        *self.hub.lock().unwrap() = waker;
    }
}

/// A picture of the pointer as the compositor captured it: `w`x`h` pixels, rows
/// `stride` bytes apart, in `format` (premultiplied, as Wayland's shared memory is).
#[derive(Clone, Copy)]
pub struct Captured<'a> {
    pub w: u32,
    pub h: u32,
    pub stride: u32,
    pub format: wl_shm::Format,
    pub pixels: &'a [u8],
}

/// What one output's pointer session told the core of the pointer, to tell it only
/// what changed: the compositor's events in, [`CursorEvent`]s out.
#[derive(Debug)]
pub struct CursorTap {
    output: OutputKey,
    /// The output's picture, in pixels, and how the compositor counts.
    size: (u32, u32),
    units: Units,
    /// The output's frames leave the pointer out: only then is it told on it.
    frames_apart: bool,
    /// The pointer's picture touches the output (`enter`, until `leave`).
    entered: bool,
    /// Its hotspot's place, as said.
    place: Option<(i32, i32)>,
    /// The hotspot in its picture, in effect; the one said for the next picture.
    hot: (i32, i32),
    hot_next: Option<(i32, i32)>,
    /// Its look in the output's pixels (straight RGBA), none before a picture came.
    look: Option<Look>,
    /// A picture came while the pointer was off this output (black on Hyprland): the
    /// look may be old, and a fresh session is asked for once it is on it.
    pictured_off: bool,
    fresh_asked: bool,
    /// As told: on this output, at, the hotspot told with the look (none: the look
    /// not told yet), hidden.
    on: bool,
    at: Option<(i32, i32)>,
    told: Option<(i32, i32)>,
    hidden: bool,
    /// Kept for each picture: nothing is allocated while the look stays.
    scratch: Vec<u8>,
    scaled: Vec<u8>,
}

#[derive(Debug)]
struct Look {
    w: u32,
    h: u32,
    rgba: Vec<u8>,
    /// Not a pixel shows: hidden.
    clear: bool,
}

impl CursorTap {
    pub fn new(output: OutputKey) -> Self {
        Self {
            output,
            size: (0, 0),
            units: Units::PROTOCOL,
            frames_apart: false,
            entered: false,
            place: None,
            hot: (0, 0),
            hot_next: None,
            look: None,
            pictured_off: false,
            fresh_asked: false,
            on: false,
            at: None,
            told: None,
            hidden: false,
            scratch: Vec::new(),
            scaled: Vec::new(),
        }
    }

    /// The output's picture is `size` pixels, counted in `units`.
    pub fn geometry(&mut self, size: (u32, u32), units: Units, tell: impl FnMut(CursorEvent)) {
        if (size, units) == (self.size, self.units) {
            return;
        }
        let rescaled = units.image != self.units.image;
        (self.size, self.units) = (size, units);
        if rescaled && self.look.is_some() {
            // The look is of the old scale: anew with the next picture.
            self.look = None;
            self.pictured_off = true;
            self.told = None;
        }
        self.update(tell);
    }

    /// The output's frames leave the pointer out (`apart`) or have it drawn in: the
    /// pointer is told on the output only while they leave it out.
    pub fn frames(&mut self, apart: bool, tell: impl FnMut(CursorEvent)) {
        if std::mem::replace(&mut self.frames_apart, apart) != apart {
            self.update(tell);
        }
    }

    pub fn enter(&mut self, tell: impl FnMut(CursorEvent)) {
        self.entered = true;
        self.update(tell);
    }

    pub fn leave(&mut self, tell: impl FnMut(CursorEvent)) {
        self.entered = false;
        self.place = None;
        self.update(tell);
    }

    pub fn position(&mut self, x: i32, y: i32, tell: impl FnMut(CursorEvent)) {
        self.place = Some((x, y));
        self.update(tell);
    }

    /// The hotspot, in effect with the next picture.
    pub fn hotspot(&mut self, x: i32, y: i32) {
        self.hot_next = Some((x, y));
    }

    /// The compositor has no picture of the pointer at all (of no size): hidden.
    pub fn no_picture(&mut self, tell: impl FnMut(CursorEvent)) {
        self.look = Some(Look {
            w: 0,
            h: 0,
            rgba: Vec::new(),
            clear: true,
        });
        self.update(tell);
    }

    /// A picture of the pointer came.
    pub fn picture(&mut self, shot: Captured<'_>, tell: impl FnMut(CursorEvent)) {
        if let Some(hot) = self.hot_next.take() {
            self.hot = hot;
            self.told = None;
        }
        if self.inside().is_none() {
            // Not its look (black on Hyprland): kept as it was.
            self.pictured_off = true;
            return;
        }
        self.pictured_off = false;
        self.fresh_asked = false;
        if !premultiplied_rgba(shot, &mut self.scratch) {
            warn!(
                "{}: the pointer's picture is {:?}",
                self.output, shot.format
            );
            return;
        }
        let (mut w, mut h) = (shot.w, shot.h);
        let factor = self.units.image;
        if (factor - 1.0).abs() > 1e-3 && w > 0 && h > 0 {
            let side = |n: u32| ((f64::from(n) * factor).round() as u32).max(1);
            let (nw, nh) = (side(w), side(h));
            resample(&self.scratch, (w, h), &mut self.scaled, (nw, nh));
            std::mem::swap(&mut self.scratch, &mut self.scaled);
            (w, h) = (nw, nh);
        }
        straighten(&mut self.scratch);
        let same = self
            .look
            .as_ref()
            .is_some_and(|l| (l.w, l.h) == (w, h) && l.rgba == self.scratch);
        if !same {
            let clear =
                w == 0 || h == 0 || self.scratch.as_chunks::<4>().0.iter().all(|p| p[3] == 0);
            let look = self.look.get_or_insert_with(|| Look {
                w,
                h,
                rgba: Vec::new(),
                clear,
            });
            (look.w, look.h, look.clear) = (w, h, clear);
            look.rgba.clear();
            look.rgba.extend_from_slice(&self.scratch);
            self.told = None;
        }
        self.update(tell);
    }

    /// Whether the session should start over for a picture taken now: the pointer is
    /// on this output, and the picture that came last was taken while it was off it.
    /// Asked once each time.
    pub fn wants_fresh(&mut self) -> bool {
        if self.pictured_off && !self.fresh_asked && self.inside().is_some() {
            self.fresh_asked = true;
            return true;
        }
        false
    }

    /// The session is over (the output gone, the pointer drawn in again): off this
    /// output, if it was on it.
    pub fn end(&mut self, tell: impl FnMut(CursorEvent)) {
        self.entered = false;
        self.place = None;
        self.update(tell);
    }

    /// The hotspot's place in the output's pixels, when on its picture.
    fn inside(&self) -> Option<(i32, i32)> {
        let (x, y) = self.place.filter(|_| self.entered)?;
        let px = |v: i32| (f64::from(v) * self.units.place).round() as i32;
        let (x, y) = (px(x), px(y));
        let (w, h) = self.size;
        ((0..w as i32).contains(&x) && (0..h as i32).contains(&y)).then_some((x, y))
    }

    fn update(&mut self, mut tell: impl FnMut(CursorEvent)) {
        let Some((x, y)) = self.inside().filter(|_| self.frames_apart) else {
            if std::mem::take(&mut self.on) {
                self.at = None;
                tell(CursorEvent::Left {
                    output: self.output.clone(),
                });
            }
            return;
        };
        let px = |v: i32| (f64::from(v) * self.units.hotspot).round() as i32;
        let hot = (px(self.hot.0), px(self.hot.1));
        if let Some(look) = &self.look {
            if look.clear {
                if !std::mem::replace(&mut self.hidden, true) {
                    tell(CursorEvent::Hidden);
                }
            } else if self.told != Some(hot) || self.hidden {
                let side = |n: u32| u16::try_from(n).unwrap_or(u16::MAX);
                let within = |v: i32, n: u32| u16::try_from(v.clamp(0, n as i32 - 1)).unwrap_or(0);
                self.told = Some(hot);
                self.hidden = false;
                tell(CursorEvent::Shape(CursorImage {
                    w: side(look.w),
                    h: side(look.h),
                    hot_x: within(hot.0, look.w),
                    hot_y: within(hot.1, look.h),
                    rgba: look.rgba.clone(),
                }));
            }
        }
        if !self.on || self.at != Some((x, y)) {
            self.on = true;
            self.at = Some((x, y));
            tell(CursorEvent::Moved {
                output: self.output.clone(),
                x,
                y,
                size: self.size,
            });
        }
    }
}

/// `shot` as premultiplied RGBA rows packed into `out`; whether its format is one read.
fn premultiplied_rgba(shot: Captured<'_>, out: &mut Vec<u8>) -> bool {
    use wl_shm::Format;
    // Where red, green, blue and alpha are in each pixel (little-endian formats);
    // none for alpha: opaque.
    let (r, g, b, a) = match shot.format {
        Format::Argb8888 => (2, 1, 0, Some(3)),
        Format::Xrgb8888 => (2, 1, 0, None),
        Format::Abgr8888 => (0, 1, 2, Some(3)),
        Format::Xbgr8888 => (0, 1, 2, None),
        _ => return false,
    };
    let (w, h, stride) = (shot.w as usize, shot.h as usize, shot.stride as usize);
    out.clear();
    if w * 4 > stride || shot.pixels.len() < stride * h.saturating_sub(1) + w * 4 {
        return h == 0 || w == 0;
    }
    out.reserve(w * h * 4);
    for row in shot.pixels.chunks(stride).take(h) {
        for p in row[..w * 4].as_chunks::<4>().0 {
            out.extend_from_slice(&[p[r], p[g], p[b], a.map_or(255, |a| p[a])]);
        }
    }
    true
}

/// RGBA `from` of `size` pixels made `to_size` into `to`, each pixel the mean of those
/// it covers (premultiplied: the colours of clear pixels do not bleed in).
fn resample(from: &[u8], size: (u32, u32), to: &mut Vec<u8>, to_size: (u32, u32)) {
    let (w, h) = (size.0 as usize, size.1 as usize);
    let (nw, nh) = (to_size.0 as usize, to_size.1 as usize);
    to.clear();
    to.resize(nw * nh * 4, 0);
    let span = |i: usize, n: usize, of: usize| {
        let start = i * of / n;
        let end = ((i + 1) * of).div_ceil(n).clamp(start + 1, of);
        start..end
    };
    for y in 0..nh {
        let rows = span(y, nh, h);
        for x in 0..nw {
            let cols = span(x, nw, w);
            let mut sum = [0u32; 4];
            let mut n = 0u32;
            for sy in rows.clone() {
                for sx in cols.clone() {
                    let p = &from[(sy * w + sx) * 4..][..4];
                    for (s, c) in sum.iter_mut().zip(p) {
                        *s += u32::from(*c);
                    }
                    n += 1;
                }
            }
            let out = &mut to[(y * nw + x) * 4..][..4];
            for (o, s) in out.iter_mut().zip(sum) {
                *o = ((s + n / 2) / n.max(1)) as u8;
            }
        }
    }
}

/// One shared-memory buffer the pointer's picture is captured into, made anew only
/// when its size or format changes.
pub(super) struct Shm {
    pub(super) buffer: wl_buffer::WlBuffer,
    pool: wl_shm_pool::WlShmPool,
    map: *mut u8,
    len: usize,
    pub(super) w: u32,
    pub(super) h: u32,
    pub(super) format: wl_shm::Format,
    _file: File,
}

impl Shm {
    pub(super) fn new(
        shm: &wl_shm::WlShm,
        qh: &QueueHandle<State>,
        (w, h): (u32, u32),
        format: wl_shm::Format,
    ) -> Result<Self> {
        let len = w as usize * h as usize * 4;
        // SAFETY: a fresh anonymous file; the name is a valid C string.
        let fd = unsafe { libc::memfd_create(c"prostir-pointer".as_ptr(), libc::MFD_CLOEXEC) };
        if fd < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        // SAFETY: `fd` was just created and is owned by nobody else.
        let file = unsafe { File::from_raw_fd(fd) };
        file.set_len(len as u64)?;
        // SAFETY: maps the whole file, which stays open as long as the mapping.
        let map = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                len,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                file.as_raw_fd(),
                0,
            )
        };
        if map == libc::MAP_FAILED {
            return Err(std::io::Error::last_os_error().into());
        }
        let pool = shm.create_pool(file.as_fd(), len as i32, qh, ());
        let buffer = pool.create_buffer(0, w as i32, h as i32, w as i32 * 4, format, qh, ());
        Ok(Self {
            buffer,
            pool,
            map: map.cast(),
            len,
            w,
            h,
            format,
            _file: file,
        })
    }

    pub(super) fn pixels(&self) -> &[u8] {
        // SAFETY: the mapping is `len` bytes, and the compositor is done writing it
        // (the frame is ready).
        unsafe { std::slice::from_raw_parts(self.map, self.len) }
    }
}

impl Drop for Shm {
    fn drop(&mut self) {
        self.buffer.destroy();
        self.pool.destroy();
        // SAFETY: `map` came from mmap with this length and is not used after.
        unsafe { libc::munmap(self.map.cast(), self.len) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heard(
        tap: &mut CursorTap,
        f: impl FnOnce(&mut CursorTap, &mut dyn FnMut(CursorEvent)),
    ) -> Vec<CursorEvent> {
        let mut out = Vec::new();
        f(tap, &mut |e| out.push(e));
        out
    }

    /// A 2x2 picture in Wayland's ARGB8888 (bytes B, G, R, A), premultiplied.
    fn argb(pixel: [u8; 4]) -> Vec<u8> {
        pixel.repeat(4)
    }

    fn shot(pixels: &[u8], w: u32, h: u32) -> Captured<'_> {
        Captured {
            w,
            h,
            stride: w * 4,
            format: wl_shm::Format::Argb8888,
            pixels,
        }
    }

    /// A tap of a 640x360 output whose frames leave the pointer out.
    fn tap() -> CursorTap {
        let mut tap = CursorTap::new(OutputKey::new("HEADLESS-1"));
        tap.geometry((640, 360), Units::PROTOCOL, |_| {});
        tap.frames(true, |_| {});
        tap
    }

    /// On the output with a look: the core heard it.
    fn on(tap: &mut CursorTap, x: i32, y: i32, look: &[u8]) {
        heard(tap, |t, tell| t.enter(tell));
        heard(tap, |t, tell| t.position(x, y, tell));
        heard(tap, |t, tell| t.picture(shot(look, 2, 2), tell));
    }

    /// As the protocol has it (wlroots): enter, the hotspot, the place, the picture;
    /// the place, the look once (straight RGBA, its hotspot), each move, off the
    /// picture once, hidden by a clear picture, shown by the next.
    #[test]
    fn a_pointer_session_as_the_core_hears_it() {
        let mut tap = tap();
        assert!(heard(&mut tap, |t, tell| t.enter(tell)).is_empty());
        tap.hotspot(1, 1);
        let events = heard(&mut tap, |t, tell| t.position(10, 20, tell));
        assert!(
            matches!(
                events[..],
                [CursorEvent::Moved {
                    x: 10,
                    y: 20,
                    size: (640, 360),
                    ..
                }]
            ),
            "{events:?}"
        );
        // B, G, R, A = 0, 50, 100, 128: straight R 199, G 100.
        let look = argb([0, 50, 100, 128]);
        let events = heard(&mut tap, |t, tell| t.picture(shot(&look, 2, 2), tell));
        let [CursorEvent::Shape(image)] = &events[..] else {
            panic!("{events:?}");
        };
        assert_eq!((image.w, image.h, image.hot_x, image.hot_y), (2, 2, 1, 1));
        assert_eq!(image.rgba[..4], [199, 100, 0, 128]);
        // The same picture again: nothing new.
        assert!(heard(&mut tap, |t, tell| t.picture(shot(&look, 2, 2), tell)).is_empty());
        assert!(matches!(
            heard(&mut tap, |t, tell| t.position(11, 20, tell))[..],
            [CursorEvent::Moved { x: 11, .. }]
        ));
        // The hotspot off the picture (the pointer's picture still touching it).
        assert!(matches!(
            heard(&mut tap, |t, tell| t.position(-1, 20, tell))[..],
            [CursorEvent::Left { .. }]
        ));
        assert!(heard(&mut tap, |t, tell| t.leave(tell)).is_empty(), "once");
        heard(&mut tap, |t, tell| t.enter(tell));
        assert!(matches!(
            heard(&mut tap, |t, tell| t.position(5, 5, tell))[..],
            [CursorEvent::Moved { x: 5, .. }]
        ));
        let clear = argb([0, 0, 0, 0]);
        assert!(matches!(
            heard(&mut tap, |t, tell| t.picture(shot(&clear, 2, 2), tell))[..],
            [CursorEvent::Hidden]
        ));
        assert!(matches!(
            heard(&mut tap, |t, tell| t.picture(shot(&look, 2, 2), tell))[..],
            [CursorEvent::Shape(_)]
        ));
        assert!(matches!(
            heard(&mut tap, |t, tell| t.no_picture(tell))[..],
            [CursorEvent::Hidden]
        ));
        // The session ends: off this output.
        assert!(matches!(
            heard(&mut tap, |t, tell| t.end(tell))[..],
            [CursorEvent::Left { .. }]
        ));
    }

    /// The core hears the pointer on the output only while its frames leave it out:
    /// once they do, all of it at once; once they have it again, that it left.
    #[test]
    fn the_core_hears_the_pointer_only_while_the_frames_leave_it_out() {
        let mut tap = CursorTap::new(OutputKey::new("HEADLESS-1"));
        tap.geometry((640, 360), Units::PROTOCOL, |_| {});
        let look = argb([0, 0, 255, 255]);
        heard(&mut tap, |t, tell| t.enter(tell));
        assert!(heard(&mut tap, |t, tell| t.position(5, 5, tell)).is_empty());
        assert!(heard(&mut tap, |t, tell| t.picture(shot(&look, 2, 2), tell)).is_empty());
        let events = heard(&mut tap, |t, tell| t.frames(true, tell));
        assert!(
            matches!(
                events[..],
                [CursorEvent::Shape(_), CursorEvent::Moved { x: 5, .. }]
            ),
            "{events:?}"
        );
        assert!(heard(&mut tap, |t, tell| t.frames(true, tell)).is_empty());
        assert!(matches!(
            heard(&mut tap, |t, tell| t.frames(false, tell))[..],
            [CursorEvent::Left { .. }]
        ));
        assert!(heard(&mut tap, |t, tell| t.position(6, 6, tell)).is_empty());
    }

    /// The hotspot is in effect with the next picture, as the protocol says.
    #[test]
    fn the_hotspot_goes_with_the_next_picture() {
        let mut tap = tap();
        on(&mut tap, 10, 10, &argb([0, 0, 0, 255]));
        tap.hotspot(1, 0);
        let beam = argb([255, 255, 255, 255]);
        let events = heard(&mut tap, |t, tell| t.picture(shot(&beam, 2, 2), tell));
        assert!(
            matches!(&events[..], [CursorEvent::Shape(i)] if (i.hot_x, i.hot_y) == (1, 0)),
            "{events:?}"
        );
        // A new hotspot for the same picture: told with it.
        tap.hotspot(0, 1);
        let events = heard(&mut tap, |t, tell| t.picture(shot(&beam, 2, 2), tell));
        assert!(
            matches!(&events[..], [CursorEvent::Shape(i)] if (i.hot_x, i.hot_y) == (0, 1)),
            "{events:?}"
        );
    }

    /// Hyprland: the place and the hotspot in logical pixels (times the output's
    /// scale), the picture drawn at the highest scale of the outputs (made the size it
    /// is on this one).
    #[test]
    fn hyprlands_logical_pixels() {
        let mut tap = CursorTap::new(OutputKey::new("Prostir-1"));
        tap.geometry((1920, 1080), Units::hyprland(1.0, 2.0), |_| {});
        tap.frames(true, |_| {});
        heard(&mut tap, |t, tell| t.enter(tell));
        tap.hotspot(2, 3);
        let events = heard(&mut tap, |t, tell| t.position(100, 50, tell));
        assert!(matches!(
            events[..],
            [CursorEvent::Moved { x: 100, y: 50, .. }]
        ));
        // A 4x4 picture at scale 2: 2x2 here; its top left pixel opaque only.
        let mut big = argb([0, 0, 0, 0]).repeat(4);
        big[..4].copy_from_slice(&[0, 0, 200, 255]);
        let events = heard(&mut tap, |t, tell| t.picture(shot(&big, 4, 4), tell));
        let [CursorEvent::Shape(image)] = &events[..] else {
            panic!("{events:?}");
        };
        assert_eq!(
            (image.w, image.h, image.hot_x, image.hot_y),
            (2, 2, 1, 1),
            "the hotspot within the picture"
        );
        // A quarter of the 2x2 block was opaque red: premultiplied mean, then straight.
        assert_eq!(image.rgba[..4], [199, 0, 0, 64]);
        // At 125 %: logical 100 is pixel 125.
        let mut tap = CursorTap::new(OutputKey::new("Prostir-1"));
        tap.geometry((2400, 1350), Units::hyprland(1.25, 1.25), |_| {});
        tap.frames(true, |_| {});
        on(&mut tap, 0, 0, &argb([0, 0, 0, 255]));
        let events = heard(&mut tap, |t, tell| t.position(100, 40, tell));
        assert!(
            matches!(events[..], [CursorEvent::Moved { x: 125, y: 50, .. }]),
            "{events:?}"
        );
        // Another scale: the look is taken anew from a fresh session.
        tap.geometry((2400, 1350), Units::hyprland(1.25, 2.0), |_| {});
        assert!(tap.wants_fresh());
    }

    /// A picture taken while the pointer was off the output (black on Hyprland) is not
    /// its look: once the pointer is on it, a fresh session is asked for, once.
    #[test]
    fn a_picture_taken_off_the_output_is_not_its_look() {
        let mut tap = tap();
        let black = argb([0, 0, 0, 255]);
        assert!(heard(&mut tap, |t, tell| t.picture(shot(&black, 2, 2), tell)).is_empty());
        assert!(!tap.wants_fresh(), "not on it");
        heard(&mut tap, |t, tell| t.enter(tell));
        heard(&mut tap, |t, tell| t.position(3, 3, tell));
        assert!(tap.wants_fresh());
        assert!(!tap.wants_fresh(), "once");
        let arrow = argb([0, 0, 255, 255]);
        let events = heard(&mut tap, |t, tell| t.picture(shot(&arrow, 2, 2), tell));
        assert!(
            matches!(&events[..], [CursorEvent::Shape(i)] if i.rgba[..4] == [255, 0, 0, 255]),
            "{events:?}"
        );
        assert!(!tap.wants_fresh());
    }

    /// Only the output whose picture has the hotspot has the pointer, as on KDE: at
    /// the edge of two side by side, the pointer's picture touches both.
    #[test]
    fn only_the_output_with_the_hotspot_has_the_pointer() {
        let (mut left, mut right) = (tap(), tap());
        let arrow = argb([0, 0, 0, 255]);
        on(&mut left, 638, 10, &arrow);
        heard(&mut right, |t, tell| t.enter(tell));
        assert!(heard(&mut right, |t, tell| t.position(-2, 10, tell)).is_empty());
        assert!(heard(&mut right, |t, tell| t.picture(shot(&arrow, 2, 2), tell)).is_empty());
        assert!(matches!(
            heard(&mut left, |t, tell| t.position(641, 10, tell))[..],
            [CursorEvent::Left { .. }]
        ));
        let events = heard(&mut right, |t, tell| t.position(1, 10, tell));
        assert!(
            matches!(events[..], [CursorEvent::Moved { x: 1, .. }]),
            "{events:?}"
        );
        assert!(right.wants_fresh(), "its picture came while off it");
        let events = heard(&mut right, |t, tell| t.picture(shot(&arrow, 2, 2), tell));
        assert!(matches!(events[..], [CursorEvent::Shape(_)]), "{events:?}");
    }

    /// The frames as their capture pushed them, and the hub woken when that changes;
    /// with none going out, the next one as asked. Asking switches the capture at
    /// once (its gate opens).
    #[test]
    fn an_overlay_follows_the_frames_pushed() {
        let overlay = Overlay::default();
        let waker = Arc::new(Waker::new().unwrap());
        overlay.hub(Some(waker.clone()));
        let woken = || {
            let mut n = [0u8; 8];
            // SAFETY: reads at most 8 bytes from the test's eventfd (not blocking).
            unsafe { libc::read(waker.fd(), n.as_mut_ptr().cast(), 8) == 8 }
        };
        assert!(!overlay.frames_apart() && !overlay.asked());
        let pause = Arc::new(Pause::default());
        overlay.capture(Some(pause.clone()));
        overlay.ask(true);
        assert!(overlay.asked());
        assert!(pause.gate().take_open(), "the capture switches at once");
        assert!(
            overlay.frames_apart(),
            "no frame went out: the next one as asked"
        );
        overlay.pushed(false);
        assert!(woken());
        assert!(
            !overlay.frames_apart(),
            "a frame with the pointer went out last"
        );
        overlay.pushed(true);
        assert!(woken() && overlay.frames_apart());
        overlay.pushed(true);
        assert!(!woken(), "no change");
        overlay.ask(false);
        assert!(
            overlay.frames_apart(),
            "until a frame with the pointer goes out"
        );
        overlay.not_pushing();
        assert!(woken() && !overlay.frames_apart());
    }

    #[test]
    fn reads_the_formats_of_shared_memory() {
        let mut out = Vec::new();
        let pixel = [1, 2, 3, 4];
        let mut s = shot(&pixel, 1, 1);
        assert!(premultiplied_rgba(s, &mut out));
        assert_eq!(out, [3, 2, 1, 4]);
        s.format = wl_shm::Format::Xbgr8888;
        assert!(premultiplied_rgba(s, &mut out));
        assert_eq!(out, [1, 2, 3, 255]);
        s.format = wl_shm::Format::Rgb565;
        assert!(!premultiplied_rgba(s, &mut out));
        // Rows apart: only the pixels of each.
        let rows = [1, 2, 3, 4, 9, 9, 5, 6, 7, 8, 9, 9];
        let s = Captured {
            w: 1,
            h: 2,
            stride: 6,
            format: wl_shm::Format::Abgr8888,
            pixels: &rows,
        };
        assert!(premultiplied_rgba(s, &mut out));
        assert_eq!(out, [1, 2, 3, 4, 5, 6, 7, 8]);
    }

    /// Pictures of a pointer that keeps its look, and its moves, take no memory: the
    /// buffers stay, and only the place is told.
    #[test]
    fn the_same_look_again_takes_no_memory() {
        let mut tap = tap();
        let arrow = argb([0, 0, 255, 255]);
        on(&mut tap, 3, 3, &arrow);
        let kept = |t: &CursorTap| (t.scratch.as_ptr(), t.look.as_ref().map(|l| l.rgba.as_ptr()));
        let before = kept(&tap);
        for x in 4..8 {
            assert!(heard(&mut tap, |t, tell| t.picture(shot(&arrow, 2, 2), tell)).is_empty());
            assert_eq!(heard(&mut tap, |t, tell| t.position(x, 3, tell)).len(), 1);
        }
        assert_eq!(before, kept(&tap));
    }
}
