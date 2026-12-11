//! The Wayland side of the pointer sessions: the connection, the registry, the outputs
//! and the seat, each watched output's pointer cursor session of
//! `ext-image-copy-capture-v1` and its capture into shared memory, and the loop that
//! opens, ends and opens them again (see the top of `pointer.rs` for what the sessions
//! are for).

use std::collections::HashMap;
use std::fs::File;
use std::os::fd::{AsFd, AsRawFd, FromRawFd};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use log::{debug, info, warn};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_shm_pool;
use wayland_client::protocol::{wl_buffer, wl_output, wl_pointer, wl_registry, wl_seat, wl_shm};
use wayland_client::{Connection, Dispatch, EventQueue, QueueHandle, WEnum, delegate_noop};
use wayland_protocols::ext::image_capture_source::v1::client::{
    ext_image_capture_source_v1::ExtImageCaptureSourceV1,
    ext_output_image_capture_source_manager_v1::ExtOutputImageCaptureSourceManagerV1,
};
use wayland_protocols::ext::image_copy_capture::v1::client::{
    ext_image_copy_capture_cursor_session_v1::{self, ExtImageCopyCaptureCursorSessionV1},
    ext_image_copy_capture_frame_v1::{self, ExtImageCopyCaptureFrameV1},
    ext_image_copy_capture_manager_v1::ExtImageCopyCaptureManagerV1,
    ext_image_copy_capture_session_v1::{self, ExtImageCopyCaptureSessionV1},
};

use super::picture::{Captured, CursorTap, Overlay};
use super::{Ask, SinkSlot, Units, Waker};
use crate::platform::{CursorEvent, OutputKey};

/// One shared-memory buffer the pointer's picture is captured into, made anew only
/// when its size or format changes.
struct Shm {
    buffer: wl_buffer::WlBuffer,
    pool: wl_shm_pool::WlShmPool,
    map: *mut u8,
    len: usize,
    w: u32,
    h: u32,
    format: wl_shm::Format,
    _file: File,
}

impl Shm {
    fn new(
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

    fn pixels(&self) -> &[u8] {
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

/// An output as its `wl_output` says it.
#[derive(Default)]
struct OutputInfo {
    name: Option<String>,
    mode: (i32, i32),
    turned: bool,
}

/// What the objects of one session carry: the output's number in the hub and the
/// session's own, so nothing said to a session closed is taken for its successor's.
type Key = (u32, u32);

/// One open pointer session of an output.
struct Session {
    key: Key,
    cursor: ExtImageCopyCaptureCursorSessionV1,
    capture: ExtImageCopyCaptureSessionV1,
    opened: Instant,
    /// The constraints of the batch said last (`done`), and of the one being said.
    size: (u32, u32),
    formats: Vec<wl_shm::Format>,
    batch_size: (u32, u32),
    batch_formats: Vec<wl_shm::Format>,
    described: bool,
    stopped: bool,
    frame: Option<ExtImageCopyCaptureFrameV1>,
    /// Captures that failed in a row, and when to try again after one.
    failures: u32,
    retry_at: Option<Instant>,
}

impl Session {
    /// Ends it: the cursor session and its capture session first, then a frame still
    /// waiting (see the top of `pointer.rs`).
    fn close(self) {
        self.cursor.destroy();
        self.capture.destroy();
        if let Some(f) = self.frame {
            f.destroy();
        }
    }
}

/// One output asked apart.
struct Watched {
    name: String,
    overlay: Arc<Overlay>,
    tap: CursorTap,
    /// Its `wl_output` (by registry name) and capture source, once found.
    global: Option<u32>,
    source: Option<ExtImageCaptureSourceV1>,
    session: Option<Session>,
    /// The buffer its pictures are captured into, kept across sessions.
    shm: Option<Shm>,
    /// Sessions stopped in a row (no picture between), and when to open the next.
    stops: u32,
    reopen_at: Instant,
}

/// How long after its `stops`-th stop in a row a session is opened again: from 1 s,
/// twice as long each time, at most 5 s (a pointer shown again after a video is apart
/// again within that).
fn backoff(stops: u32) -> Duration {
    (Duration::from_millis(500) * (1 << stops.min(4))).min(Duration::from_secs(5))
}

/// What a watched output's session is due for.
enum Due {
    Open,
    End,
    Capture,
    Nothing,
}

/// A session that says nothing of the pointer's picture within this is taken for
/// stopped (Hyprland gives none to a client without the permission).
const ANSWER_WITHIN: Duration = Duration::from_secs(3);

pub(super) struct State {
    sink: SinkSlot,
    waker: Arc<Waker>,
    outputs: HashMap<u32, (wl_output::WlOutput, OutputInfo)>,
    /// An output came, went or said all it had to say: sizes and units anew.
    outputs_done: bool,
    watched: HashMap<u32, Watched>,
    next: u32,
    shm_global: Option<wl_shm::WlShm>,
    seat: Option<wl_seat::WlSeat>,
    /// The seat has a pointer (else asking for it is a protocol error on Sway), and
    /// the one taken.
    seat_pointer: bool,
    pointer: Option<wl_pointer::WlPointer>,
}

/// The size of the picture of output `global`: its mode, turned as it is.
fn output_size(
    outputs: &HashMap<u32, (wl_output::WlOutput, OutputInfo)>,
    global: Option<u32>,
) -> (u32, u32) {
    let Some((_, info)) = global.and_then(|g| outputs.get(&g)) else {
        return (0, 0);
    };
    let (w, h) = (info.mode.0.max(0) as u32, info.mode.1.max(0) as u32);
    if info.turned { (h, w) } else { (w, h) }
}

/// The core's sink as it is now, to tell `f`'s events to.
fn telling(sink: &SinkSlot) -> impl FnMut(CursorEvent) + use<> {
    let sink = sink.lock().unwrap().clone();
    move |e| {
        if let Some(sink) = &sink {
            sink.send(e);
        }
    }
}

/// The hub's state, its sessions closed once its thread ends, however it ends: also
/// when it panics, or every output would leave the pointer out of its frames while
/// nothing tells the headsets where it is, the pointer gone from their view. Closed,
/// the pointer is in the frames again, as when the compositor offers no sessions. Not
/// started again: the hub is made with the desktop's connection, and a new one comes
/// with the next. A panic writes nothing more to the log: it is there already (the
/// panic hook).
pub(super) struct HubEnd(pub(super) State);

impl Drop for HubEnd {
    fn drop(&mut self) {
        self.0.close_all();
    }
}

impl State {
    pub(super) fn new(sink: SinkSlot, waker: Arc<Waker>) -> Self {
        Self {
            sink,
            waker,
            outputs: HashMap::new(),
            outputs_done: true,
            watched: HashMap::new(),
            next: 0,
            shm_global: None,
            seat: None,
            seat_pointer: false,
            pointer: None,
        }
    }

    fn watch(&mut self, name: String, overlay: Arc<Overlay>) {
        if self.watched.values().any(|w| w.name == name) {
            return;
        }
        overlay.hub(Some(self.waker.clone()));
        self.next += 1;
        let tap = CursorTap::new(OutputKey::new(name.clone()));
        self.watched.insert(
            self.next,
            Watched {
                name,
                overlay,
                tap,
                global: None,
                source: None,
                session: None,
                shm: None,
                stops: 0,
                reopen_at: Instant::now(),
            },
        );
        self.outputs_done = true;
    }

    /// Ends what was opened for output `id`: the pointer in its frames, and the core
    /// hears it is off it.
    fn unwatch(&mut self, id: u32) {
        let Some(mut w) = self.watched.remove(&id) else {
            return;
        };
        if let Some(s) = w.session.take() {
            s.close();
        }
        if let Some(s) = w.source.take() {
            s.destroy();
        }
        w.overlay.ask(false);
        w.overlay.hub(None);
        w.tap.end(telling(&self.sink));
    }

    fn close_all(&mut self) {
        let ids: Vec<u32> = self.watched.keys().copied().collect();
        for id in ids {
            self.unwatch(id);
        }
    }

    /// The watched output and its open session that `key` names, if still so.
    fn session(&mut self, key: Key) -> Option<(&mut Watched, &SinkSlot)> {
        let w = self.watched.get_mut(&key.0)?;
        w.session.as_ref().filter(|s| s.key == key)?;
        Some((w, &self.sink))
    }

    /// One look at every output watched: its output found, its session opened,
    /// ended or opened again as due, and the core told what the frames allow.
    fn step(
        &mut self,
        manager: &ExtImageCopyCaptureManagerV1,
        sources: &ExtOutputImageCaptureSourceManagerV1,
        qh: &QueueHandle<Self>,
    ) {
        let now = Instant::now();
        if self.pointer.is_none()
            && self.seat_pointer
            && let Some(seat) = &self.seat
        {
            self.pointer = Some(seat.get_pointer(qh, ()));
        }
        // Fields apart, so nothing is collected to go through them.
        let Self {
            sink,
            outputs,
            outputs_done,
            watched,
            next,
            shm_global,
            pointer,
            ..
        } = self;
        for (&id, w) in watched.iter_mut() {
            if w.global.is_none()
                && let Some((global, (output, _))) = outputs
                    .iter()
                    .find(|(_, (_, i))| i.name.as_deref() == Some(w.name.as_str()))
            {
                w.global = Some(*global);
                w.source = Some(sources.create_source(output, qh, ()));
                *outputs_done = true;
            }
            let due = match &w.session {
                None if now >= w.reopen_at && w.source.is_some() && pointer.is_some() => Due::Open,
                None => Due::Nothing,
                Some(s)
                    if s.stopped
                        || s.failures >= 5
                        || (!s.described && now.duration_since(s.opened) > ANSWER_WITHIN) =>
                {
                    Due::End
                }
                Some(s) if s.retry_at.is_some_and(|t| now >= t) => Due::Capture,
                Some(_) => Due::Nothing,
            };
            match due {
                Due::Open => {
                    let (Some(source), Some(pointer)) = (&w.source, &*pointer) else {
                        continue;
                    };
                    *next += 1;
                    let key = (id, *next);
                    let cursor = manager.create_pointer_cursor_session(source, pointer, qh, key);
                    let capture = cursor.get_capture_session(qh, key);
                    w.session = Some(Session {
                        key,
                        cursor,
                        capture,
                        opened: now,
                        size: (0, 0),
                        formats: Vec::new(),
                        batch_size: (0, 0),
                        batch_formats: Vec::new(),
                        described: false,
                        stopped: false,
                        frame: None,
                        failures: 0,
                        retry_at: None,
                    });
                }
                Due::End => {
                    // Again later and later, the pointer in the frames meanwhile.
                    w.stops += 1;
                    w.reopen_at = now + backoff(w.stops);
                    debug!(
                        "{}: the pointer session stopped ({} in a row), again in {:?}",
                        w.name,
                        w.stops,
                        backoff(w.stops)
                    );
                    if let Some(s) = w.session.take() {
                        s.close();
                    }
                    w.overlay.ask(false);
                }
                Due::Capture => {
                    if let Some(s) = &mut w.session {
                        s.retry_at = None;
                    }
                    capture(w, shm_global.as_ref(), qh);
                }
                Due::Nothing => {
                    if w.session.is_some() && w.tap.wants_fresh() {
                        // A picture taken now, the pointer on this output.
                        if let Some(s) = w.session.take() {
                            s.close();
                        }
                        w.reopen_at = now;
                    }
                }
            }
            let apart = w.overlay.frames_apart();
            w.tap.frames(apart, telling(sink));
        }
    }

    /// When the next step is due at the latest (a session to open again or to
    /// capture again).
    fn next_due(&self) -> Option<Instant> {
        self.watched
            .values()
            .filter_map(|w| match &w.session {
                None => Some(w.reopen_at),
                Some(s) => s.retry_at,
            })
            .min()
    }
}

/// Captures the pointer's next picture on `w`'s session, unless one is on the way or
/// the constraints do not allow one yet.
fn capture(w: &mut Watched, shm: Option<&wl_shm::WlShm>, qh: &QueueHandle<State>) {
    let Some(s) = &mut w.session else {
        return;
    };
    if s.frame.is_some() || !s.described {
        return;
    }
    let (width, height) = s.size;
    if width == 0 || height == 0 {
        return;
    }
    let read = [
        wl_shm::Format::Argb8888,
        wl_shm::Format::Abgr8888,
        wl_shm::Format::Xrgb8888,
        wl_shm::Format::Xbgr8888,
    ];
    let Some(format) = read.into_iter().find(|f| s.formats.contains(f)) else {
        warn!(
            "{}: no pointer picture format read in {:?}",
            w.name, s.formats
        );
        s.stopped = true;
        return;
    };
    if w.shm
        .as_ref()
        .is_none_or(|b| (b.w, b.h, b.format) != (width, height, format))
    {
        w.shm = None;
        let Some(global) = shm else {
            return;
        };
        match Shm::new(global, qh, (width, height), format) {
            Ok(b) => w.shm = Some(b),
            Err(e) => {
                warn!("{}: no memory for the pointer's picture: {e:#}", w.name);
                s.stopped = true;
                return;
            }
        }
    }
    let b = w.shm.as_ref().expect("made above");
    let frame = s.capture.create_frame(qh, s.key);
    frame.attach_buffer(&b.buffer);
    frame.damage_buffer(0, 0, width as i32, height as i32);
    frame.capture();
    s.frame = Some(frame);
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        match event {
            wl_registry::Event::Global {
                name,
                interface,
                version,
            } if interface == "wl_output" && version >= 4 => {
                let o = registry.bind::<wl_output::WlOutput, _, _>(name, 4, qh, name);
                state.outputs.insert(name, (o, OutputInfo::default()));
            }
            wl_registry::Event::GlobalRemove { name } => {
                if state.outputs.remove(&name).is_some() {
                    state.outputs_done = true;
                }
                // Its output gone: so is its session.
                for w in state
                    .watched
                    .values_mut()
                    .filter(|w| w.global == Some(name))
                {
                    w.global = None;
                    if let Some(s) = w.session.take() {
                        s.close();
                    }
                    if let Some(s) = w.source.take() {
                        s.destroy();
                    }
                    w.overlay.ask(false);
                    w.tap.end(telling(&state.sink));
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_output::WlOutput, u32> for State {
    fn event(
        state: &mut Self,
        _: &wl_output::WlOutput,
        event: wl_output::Event,
        global: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some((_, info)) = state.outputs.get_mut(global) else {
            return;
        };
        match event {
            wl_output::Event::Name { name } => info.name = Some(name),
            wl_output::Event::Mode {
                flags: WEnum::Value(flags),
                width,
                height,
                ..
            } if flags.contains(wl_output::Mode::Current) => info.mode = (width, height),
            wl_output::Event::Geometry {
                transform: WEnum::Value(t),
                ..
            } => {
                use wl_output::Transform as T;
                info.turned = matches!(t, T::_90 | T::_270 | T::Flipped90 | T::Flipped270);
            }
            wl_output::Event::Done => state.outputs_done = true,
            _ => {}
        }
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for State {
    fn event(
        state: &mut Self,
        _: &wl_seat::WlSeat,
        event: wl_seat::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(c),
        } = event
        {
            state.seat_pointer |= c.contains(wl_seat::Capability::Pointer);
        }
    }
}

impl Dispatch<ExtImageCopyCaptureCursorSessionV1, Key> for State {
    fn event(
        state: &mut Self,
        _: &ExtImageCopyCaptureCursorSessionV1,
        event: ext_image_copy_capture_cursor_session_v1::Event,
        key: &Key,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use ext_image_copy_capture_cursor_session_v1::Event;
        let Some((w, sink)) = state.session(*key) else {
            return;
        };
        let tell = telling(sink);
        match event {
            Event::Enter => w.tap.enter(tell),
            Event::Leave => w.tap.leave(tell),
            Event::Position { x, y } => w.tap.position(x, y, tell),
            Event::Hotspot { x, y } => w.tap.hotspot(x, y),
            _ => {}
        }
    }
}

impl Dispatch<ExtImageCopyCaptureSessionV1, Key> for State {
    fn event(
        state: &mut Self,
        _: &ExtImageCopyCaptureSessionV1,
        event: ext_image_copy_capture_session_v1::Event,
        key: &Key,
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        use ext_image_copy_capture_session_v1::Event;
        let shm = state.shm_global.clone();
        let Some((w, sink)) = state.session(*key) else {
            return;
        };
        let tell = telling(sink);
        let s = w.session.as_mut().expect("found above");
        match event {
            Event::BufferSize { width, height } => s.batch_size = (width, height),
            Event::ShmFormat {
                format: WEnum::Value(f),
            } => s.batch_formats.push(f),
            Event::Done => {
                s.size = s.batch_size;
                std::mem::swap(&mut s.formats, &mut s.batch_formats);
                s.batch_formats.clear();
                s.described = true;
                if s.size.0 == 0 || s.size.1 == 0 {
                    // No picture at all: hidden.
                    w.tap.no_picture(tell);
                    w.stops = 0;
                    w.overlay.ask(true);
                }
                // A frame on the way fails if it no longer fits, and goes again then.
                capture(w, shm.as_ref(), qh);
            }
            Event::Stopped => s.stopped = true,
            _ => {}
        }
    }
}

impl Dispatch<ExtImageCopyCaptureFrameV1, Key> for State {
    fn event(
        state: &mut Self,
        frame: &ExtImageCopyCaptureFrameV1,
        event: ext_image_copy_capture_frame_v1::Event,
        key: &Key,
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        use ext_image_copy_capture_frame_v1::{Event, FailureReason};
        let shm = state.shm_global.clone();
        let Some((w, sink)) = state.session(*key) else {
            return;
        };
        let tell = telling(sink);
        let s = w.session.as_mut().expect("found above");
        match event {
            Event::Ready => {
                frame.destroy();
                s.frame = None;
                s.failures = 0;
                if let Some(b) = &w.shm {
                    let shot = Captured {
                        w: b.w,
                        h: b.h,
                        stride: b.w * 4,
                        format: b.format,
                        pixels: b.pixels(),
                    };
                    w.tap.picture(shot, tell);
                    // The session works: the pointer out of the frames.
                    w.stops = 0;
                    w.overlay.ask(true);
                }
                // The next one comes when the picture changes.
                capture(w, shm.as_ref(), qh);
            }
            Event::Failed { reason } => {
                frame.destroy();
                s.frame = None;
                s.failures += 1;
                match reason {
                    WEnum::Value(FailureReason::Stopped) => s.stopped = true,
                    // The constraints changed: again at once with the new ones.
                    WEnum::Value(FailureReason::BufferConstraints) if s.failures < 5 => {
                        capture(w, shm.as_ref(), qh);
                    }
                    _ => {
                        s.retry_at = Some(Instant::now() + Duration::from_millis(200) * s.failures);
                    }
                }
            }
            _ => {}
        }
    }
}

delegate_noop!(State: ignore ExtImageCopyCaptureManagerV1);
delegate_noop!(State: ignore ExtOutputImageCaptureSourceManagerV1);
delegate_noop!(State: ignore ExtImageCaptureSourceV1);
delegate_noop!(State: ignore wl_pointer::WlPointer);
delegate_noop!(State: ignore wl_shm::WlShm);
delegate_noop!(State: ignore wl_shm_pool::WlShmPool);
delegate_noop!(State: ignore wl_buffer::WlBuffer);

/// Reads pending events, waiting at most `timeout` for new ones or for the waker.
fn wait(
    conn: &Connection,
    queue: &mut EventQueue<State>,
    state: &mut State,
    timeout: Duration,
) -> Result<()> {
    queue.dispatch_pending(state)?;
    conn.flush()?;
    if let Some(guard) = queue.prepare_read() {
        let mut fds = [
            libc::pollfd {
                fd: guard.connection_fd().as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: state.waker.fd(),
                events: libc::POLLIN,
                revents: 0,
            },
        ];
        // SAFETY: two valid pollfds for the duration of the call.
        let n = unsafe { libc::poll(fds.as_mut_ptr(), 2, timeout.as_millis() as i32) };
        if n > 0 && fds[1].revents != 0 {
            state.waker.drain();
        }
        if n > 0 && fds[0].revents != 0 {
            match guard.read() {
                Ok(_) => {}
                Err(wayland_client::backend::WaylandError::Io(e))
                    if e.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(e) => return Err(e.into()),
            }
        }
    }
    queue.dispatch_pending(state)?;
    conn.flush()?;
    Ok(())
}

pub(super) fn run(
    state: &mut State,
    asked: &mpsc::Receiver<Ask>,
    units: &dyn Fn(&str) -> Units,
    stop: &AtomicBool,
) -> Result<()> {
    let conn = Connection::connect_to_env().context("no Wayland display")?;
    let (globals, mut queue) = registry_queue_init::<State>(&conn)?;
    let qh = queue.handle();
    let manager: ExtImageCopyCaptureManagerV1 = globals
        .bind(&qh, 1..=1, ())
        .context("the compositor has no ext-image-copy-capture")?;
    let sources: ExtOutputImageCaptureSourceManagerV1 = globals
        .bind(&qh, 1..=1, ())
        .context("the compositor captures no outputs with ext-image-capture-source")?;
    state.seat = Some(globals.bind(&qh, 1..=8, ()).context("no seat")?);
    state.shm_global = Some(globals.bind(&qh, 1..=1, ())?);
    for g in globals.contents().clone_list() {
        if g.interface == "wl_output" && g.version >= 4 {
            let o = globals
                .registry()
                .bind::<wl_output::WlOutput, _, _>(g.name, 4, &qh, g.name);
            state.outputs.insert(g.name, (o, OutputInfo::default()));
        }
    }
    queue.roundtrip(state)?;
    info!("the pointer sessions run");
    loop {
        let now = Instant::now();
        let timeout = state
            .next_due()
            .map_or(Duration::from_millis(250), |t| {
                t.saturating_duration_since(now)
            })
            .min(Duration::from_millis(250));
        wait(&conn, &mut queue, state, timeout)?;
        if stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        while let Ok(ask) = asked.try_recv() {
            match ask {
                Ask::Watch(name, overlay) => state.watch(name, overlay),
                Ask::Unwatch(name) => {
                    let id = state
                        .watched
                        .iter()
                        .find(|(_, w)| w.name == name)
                        .map(|(id, _)| *id);
                    if let Some(id) = id {
                        state.unwatch(id);
                    }
                }
            }
        }
        state.step(&manager, &sources, &qh);
        if std::mem::take(&mut state.outputs_done) {
            for w in state.watched.values_mut() {
                let size = output_size(&state.outputs, w.global);
                w.tap.geometry(size, units(&w.name), telling(&state.sink));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A hub whose thread panics puts the pointer back in the frames of every output
    /// it watched, as one that ends.
    #[test]
    fn a_hub_that_panics_puts_the_pointer_back_in_the_frames() {
        let works: [fn(); 2] = [|| panic!("a bug in a session"), || {}];
        for work in works {
            let overlay = Arc::new(Overlay::default());
            let mut state = State::new(SinkSlot::default(), Arc::new(Waker::new().unwrap()));
            state.watch("Prostir-1".into(), Arc::clone(&overlay));
            overlay.ask(true);
            // On this thread: the hub's state holds what stays on its own thread.
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let _hub = HubEnd(state);
                work();
            }));
            assert!(!overlay.asked(), "the pointer is in the frames");
        }
    }

    /// A session the compositor stops is opened again later and later, at most 5 s.
    #[test]
    fn stopped_sessions_back_off() {
        let s: Vec<u64> = (1..=6).map(|n| backoff(n).as_millis() as u64).collect();
        assert_eq!(s, [1000, 2000, 4000, 5000, 5000, 5000]);
    }
}
