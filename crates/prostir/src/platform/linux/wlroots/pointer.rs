//! The pointer apart from the frames on wlroots desktops (Sway 1.11 and newer, and so
//! Wayfire and labwc on wlroots 0.19; Hyprland once it gives the pointer's pictures,
//! see `hyprland/mod.rs`): a pointer cursor session of `ext-image-copy-capture-v1` per
//! output, told to the core as [`crate::platform::CursorEvent`]s (`CursorSource`), while the frames are
//! captured without the pointer (`screencopy.rs`, `overlay_cursor` 0).
//!
//! A session says when the pointer's picture touches the output (`enter`, `leave`),
//! where its hotspot is (`position`, also off the output's picture) and the hotspot in
//! its picture (`hotspot`, in effect with the next picture); the picture itself comes
//! as a small frame, captured into shared memory, whose capture waits until the
//! picture changes. A clear picture is a hidden pointer. None of it touches the
//! output's frames or their gate: the pointer moving gives no frame to encode.
//!
//! All outputs' sessions are on one thread and one Wayland connection
//! ([`PointerHub`]), so what the core hears of them comes in the order the compositor
//! said it (the pointer leaving one output before it is on the next). Each output's
//! frames and its session agree through its [`Overlay`]: the session asks the pointer
//! out once its first picture came, the capture switches with its next frame (at once,
//! the frame waiting for a change given up), and the core hears the pointer on the
//! output only once frames without it went out, and off it only once frames with it
//! did. A session the compositor stops (Sway stops one opened while the pointer is
//! hidden) is opened again later and later, the pointer in the frames meanwhile.
//!
//! Hyprland differs from the protocol, which [`Units`] and [`picture::CursorTap`] take in: it
//! says the place and the hotspot in logical pixels; it draws the pointer's picture at
//! the highest scale of its outputs; and a picture captured while the pointer is off
//! the output is black (not taken as the pointer's look: the session starts over once
//! the pointer is on it, its first picture coming at once). Hyprland up to 0.57 could
//! crash when a client dropped a cursor frame waiting for a change while its session
//! lived on: a frame here is dropped only once done, or after its session.

mod picture;
mod wayland;

use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;

use anyhow::Result;
use log::warn;
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_registry;
use wayland_client::{Connection, Dispatch, QueueHandle};

use crate::platform::CursorSink;

pub use picture::Overlay;
use wayland::{State, run};

/// Where the core's sink is while it asks for the pointer apart; none otherwise. One
/// for the desktop, shared with the pointer sessions.
pub type SinkSlot = Arc<Mutex<Option<CursorSink>>>;

/// The interfaces a pointer session needs, as the registry names them.
const NEEDED: [&str; 3] = [
    "ext_image_copy_capture_manager_v1",
    "ext_output_image_capture_source_manager_v1",
    "wl_seat",
];

/// Whether a compositor whose registry lists `interfaces` offers pointer sessions.
pub fn offers_sessions<'a>(interfaces: impl IntoIterator<Item = &'a str>) -> bool {
    let listed: Vec<&str> = interfaces.into_iter().collect();
    NEEDED.iter().all(|n| listed.contains(n))
}

/// Whether the compositor of this session offers pointer sessions (one look at its
/// registry, on a connection of its own).
pub fn offered() -> bool {
    let Ok(conn) = Connection::connect_to_env() else {
        return false;
    };
    let Ok((globals, _queue)) = registry_queue_init::<Probe>(&conn) else {
        return false;
    };
    let list = globals.contents().clone_list();
    offers_sessions(list.iter().map(|g| g.interface.as_str()))
}

struct Probe;

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Probe {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

/// How the compositor counts what it says of the pointer, in the pixels of the
/// output's picture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Units {
    /// Pixels per unit of `position`: 1 as the protocol has it, the output's scale on
    /// Hyprland (logical pixels).
    pub place: f64,
    /// Pixels per unit of `hotspot`: 1 as the protocol has it (the pointer's picture
    /// is in the output's pixels), the output's scale on Hyprland.
    pub hotspot: f64,
    /// Pixels per pixel of the pointer's picture: 1 as the protocol has it; on
    /// Hyprland the output's scale over the one the picture is drawn at.
    pub image: f64,
}

impl Units {
    /// As `ext-image-copy-capture-v1` says (wlroots).
    pub const PROTOCOL: Self = Self {
        place: 1.0,
        hotspot: 1.0,
        image: 1.0,
    };
}

/// Wakes a thread that polls it (an eventfd).
pub struct Waker(OwnedFd);

impl Waker {
    pub fn new() -> Result<Self> {
        // SAFETY: a new eventfd; owned below.
        let fd = unsafe { libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK) };
        if fd < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        // SAFETY: `fd` was just made and belongs to nobody else.
        Ok(Self(unsafe { OwnedFd::from_raw_fd(fd) }))
    }

    pub fn wake(&self) {
        let one = 1u64.to_ne_bytes();
        // SAFETY: writes 8 bytes to the eventfd owned here.
        unsafe { libc::write(self.0.as_raw_fd(), one.as_ptr().cast(), one.len()) };
    }

    /// Takes the wakes so far.
    fn drain(&self) {
        let mut n = [0u8; 8];
        // SAFETY: reads at most 8 bytes into `n` from the eventfd owned here (it does
        // not block).
        unsafe { libc::read(self.0.as_raw_fd(), n.as_mut_ptr().cast(), n.len()) };
    }

    fn fd(&self) -> RawFd {
        self.0.as_raw_fd()
    }
}

/// The pointer sessions of every output asked apart, on one thread and one Wayland
/// connection (see the top of this file). Dropping it ends them all.
pub struct PointerHub {
    asks: mpsc::Sender<Ask>,
    waker: Arc<Waker>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

/// What an output asks of the hub.
enum Ask {
    /// The pointer apart on output `name`, its frames following `overlay`.
    Watch(String, Arc<Overlay>),
    /// The pointer in its frames again (or the output going).
    Unwatch(String),
}

impl PointerHub {
    /// Starts the hub: it tells `sink` (while that holds one) of the pointer on the
    /// outputs asked, counted in the `units` it gives for each (at the start and on
    /// each change of the outputs).
    pub fn start(sink: SinkSlot, units: Box<dyn Fn(&str) -> Units + Send>) -> Result<Self> {
        let waker = Arc::new(Waker::new()?);
        let stop = Arc::new(AtomicBool::new(false));
        let (asks, asked) = mpsc::channel();
        let thread = {
            let (waker, stop) = (waker.clone(), stop.clone());
            std::thread::Builder::new()
                .name("pointer".into())
                .spawn(move || {
                    let mut state = State::new(sink, waker.clone());
                    if let Err(e) = run(&mut state, &asked, &*units, &stop) {
                        warn!("the pointer goes into the frames again: {e:#}");
                    }
                    state.close_all();
                })?
        };
        Ok(Self {
            asks,
            waker,
            stop,
            thread: Some(thread),
        })
    }

    /// The pointer apart from the frames of output `name` (its capture following
    /// `overlay`), once its session gave the pointer's first picture.
    pub fn watch(&self, name: &str, overlay: Arc<Overlay>) {
        let _ = self.asks.send(Ask::Watch(name.to_owned(), overlay));
        self.waker.wake();
    }

    /// The pointer in the frames of output `name` again: the core hears it is off it.
    pub fn unwatch(&self, name: &str) {
        let _ = self.asks.send(Ask::Unwatch(name.to_owned()));
        self.waker.wake();
    }
}

impl Drop for PointerHub {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.waker.wake();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use wayland_client::delegate_noop;
    use wayland_client::protocol::wl_seat;

    use super::*;
    use crate::platform::CursorEvent;

    #[test]
    fn needs_both_capture_interfaces_and_a_seat() {
        let all = [
            "wl_seat",
            "zwlr_screencopy_manager_v1",
            "ext_image_copy_capture_manager_v1",
            "ext_output_image_capture_source_manager_v1",
        ];
        assert!(offers_sessions(all));
        // Sway 1.10 and Hyprland before 0.54: wlr-screencopy only.
        assert!(!offers_sessions(["wl_seat", "zwlr_screencopy_manager_v1"]));
        assert!(!offers_sessions(all[1..].iter().copied()));
    }

    /// By hand, against the compositor of this session: what the pointer sessions of
    /// outputs `PROSTIR_POINTER_OUTPUTS` (comma-separated) tell for 10 s, in one hub,
    /// and whether their frames would leave the pointer out (`cargo test -p prostir --
    /// --ignored --nocapture pointer_session_live`). With `PROSTIR_POINTER_MOVE`, a
    /// virtual pointer moves across them (Sway with no input devices).
    #[test]
    #[ignore = "needs a wlroots compositor"]
    fn pointer_session_live() {
        let Ok(names) = std::env::var("PROSTIR_POINTER_OUTPUTS") else {
            return;
        };
        println!("pointer sessions offered: {}", offered());
        let mover = std::env::var_os("PROSTIR_POINTER_MOVE").map(|_| {
            let m = std::thread::spawn(move_a_virtual_pointer);
            std::thread::sleep(Duration::from_secs(1));
            m
        });
        let sink: SinkSlot = Arc::new(Mutex::new(Some(CursorSink::new(|e| {
            if let CursorEvent::Shape(i) = &e {
                let alpha: u64 = i
                    .rgba
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|p| u64::from(p[3]))
                    .sum();
                println!("{e:?}, alpha {alpha}");
            } else {
                println!("{e:?}");
            }
        }))));
        let hub = PointerHub::start(sink, Box::new(|_| Units::PROTOCOL)).unwrap();
        let overlays: Vec<(String, Arc<Overlay>)> = names
            .split(',')
            .map(|n| (n.to_owned(), Arc::new(Overlay::default())))
            .collect();
        for (name, overlay) in &overlays {
            hub.watch(name, overlay.clone());
        }
        let mut was = vec![None; overlays.len()];
        for _ in 0..100 {
            std::thread::sleep(Duration::from_millis(100));
            for ((name, overlay), was) in overlays.iter().zip(&mut was) {
                let now = overlay.asked();
                if *was != Some(now) {
                    println!("{name}: apart from the frames: {now}");
                    *was = Some(now);
                }
            }
        }
        drop(hub);
        if let Some(m) = mover {
            m.join().unwrap();
        }
    }

    struct Mover;

    impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Mover {
        fn event(
            _: &mut Self,
            _: &wl_registry::WlRegistry,
            _: wl_registry::Event,
            _: &GlobalListContents,
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
        }
    }

    use wayland_protocols_wlr::virtual_pointer::v1::client::{
        zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1,
        zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1,
    };
    delegate_noop!(Mover: ignore wl_seat::WlSeat);
    delegate_noop!(Mover: ignore ZwlrVirtualPointerManagerV1);
    delegate_noop!(Mover: ignore ZwlrVirtualPointerV1);

    /// A virtual pointer (wlr-virtual-pointer) at 1700,100 of two 1920x1080 outputs
    /// side by side, then 20 px right every 100 ms, 40 times (over the edge).
    fn move_a_virtual_pointer() {
        let conn = Connection::connect_to_env().unwrap();
        let (globals, mut queue) = registry_queue_init::<Mover>(&conn).unwrap();
        let qh = queue.handle();
        let seat: wl_seat::WlSeat = globals.bind(&qh, 1..=1, ()).unwrap();
        let manager: ZwlrVirtualPointerManagerV1 = globals.bind(&qh, 1..=1, ()).unwrap();
        let pointer = manager.create_virtual_pointer(Some(&seat), &qh, ());
        pointer.motion_absolute(0, 1700, 100, 3840, 1080);
        pointer.frame();
        queue.roundtrip(&mut Mover).unwrap();
        std::thread::sleep(Duration::from_secs(2));
        for i in 1..=40 {
            pointer.motion(i * 100, 20.0, 0.0);
            pointer.frame();
            queue.roundtrip(&mut Mover).unwrap();
            std::thread::sleep(Duration::from_millis(100));
        }
        pointer.destroy();
        queue.roundtrip(&mut Mover).unwrap();
    }
}
