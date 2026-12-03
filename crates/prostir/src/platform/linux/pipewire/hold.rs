//! A size holder: a short PipeWire stream that reads a node in one size, so the
//! compositor makes its virtual monitor that size. Mutter makes the monitor of
//! `RecordVirtual` only once a reader is linked, at the size the reader takes (1280x720
//! when it takes any): the monitor is made before the encoder is, so this reads it
//! until the monitor is there. The monitor stays when the holder goes.
//!
//! One format only: BGRx in shared memory, which Mutter always gives; its buffers go
//! back at once. Everything runs on the holder's own thread, in PipeWire's loop,
//! until the holder is dropped.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::Duration;

use anyhow::{Result, anyhow};
use gstreamer as gst;
use log::debug;
use pipewire as pw;
use pw::spa::pod::Pod;
use pw::stream::{StreamFlags, StreamRc, StreamState};

use super::format;

/// How often the holder's thread looks whether it is to stop.
const LOOK_EVERY: Duration = Duration::from_millis(50);

/// The caps a holder offers for `w`x`h`.
pub fn caps(w: u32, h: u32) -> gst::Caps {
    gst::Caps::builder("video/x-raw")
        .field("format", "BGRx")
        .field("width", i32::try_from(w).unwrap_or(i32::MAX))
        .field("height", i32::try_from(h).unwrap_or(i32::MAX))
        .build()
}

/// Reads a node in one size while it lives.
pub struct Holder {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Holder {
    /// Starts reading node `node` at `w`x`h`; fails when PipeWire cannot be reached
    /// or the stream cannot be made (whether a format was agreed on is not waited
    /// for: the monitor showing up says it).
    pub fn start(node: u32, w: u32, h: u32) -> Result<Self> {
        gst::init()?;
        let offers = format::offers(&caps(w, h));
        let stop = Arc::new(AtomicBool::new(false));
        let (started, first) = mpsc::channel();
        let thread = {
            let stop = stop.clone();
            std::thread::Builder::new()
                .name(format!("pw-hold-{node}"))
                .spawn(move || {
                    if let Err(e) = run(node, &offers, &stop, &started) {
                        let _ = started.send(Err(e));
                    }
                })?
        };
        let holder = Self {
            stop,
            thread: Some(thread),
        };
        match first.recv_timeout(Duration::from_secs(3)) {
            Ok(Ok(())) => Ok(holder),
            Ok(Err(why)) => Err(anyhow!("cannot read PipeWire node {node}: {why}")),
            Err(_) => Err(anyhow!("cannot read PipeWire node {node}: no answer")),
        }
    }
}

impl Drop for Holder {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The holder's thread: connects, then runs PipeWire's loop until told to stop.
fn run(
    node: u32,
    offers: &[Vec<u8>],
    stop: &AtomicBool,
    started: &mpsc::Sender<std::result::Result<(), String>>,
) -> std::result::Result<(), String> {
    let main = pw::main_loop::MainLoopRc::new(None).map_err(|e| e.to_string())?;
    let _entered = super::Entered::new(main.loop_());
    let context = pw::context::ContextRc::new(&main, None).map_err(|e| e.to_string())?;
    let core = context.connect_rc(None).map_err(|e| e.to_string())?;
    let props = pw::properties::properties! {
        "node.name" => "prostir-hold",
        "node.description" => "Prostir (making a monitor)",
        // Only that node; gone, it fails instead of linking to a webcam.
        "node.dont-fallback" => "true",
    };
    let stream = StreamRc::new(core, "prostir-hold", props).map_err(|e| e.to_string())?;
    let _listener = stream
        .add_local_listener_with_user_data(())
        .state_changed(move |_, (), old, new| {
            debug!("node {node} held: {old:?} -> {new:?}");
            if let StreamState::Error(why) = new {
                debug!("holding node {node}: {why}");
            }
        })
        .process(|stream, ()| {
            // Each buffer goes back at once: only the size counts.
            while let Some(b) = stream.dequeue_buffer() {
                drop(b);
            }
        })
        .register()
        .map_err(|e| e.to_string())?;
    let mut params: Vec<&Pod> = offers.iter().filter_map(|b| Pod::from_bytes(b)).collect();
    stream
        .connect(
            pw::spa::utils::Direction::Input,
            Some(node),
            StreamFlags::AUTOCONNECT | StreamFlags::DONT_RECONNECT | StreamFlags::MAP_BUFFERS,
            &mut params,
        )
        .map_err(|e| e.to_string())?;
    let _ = started.send(Ok(()));
    while !stop.load(Ordering::Relaxed) {
        main.loop_().iterate(pw::loop_::Timeout::Finite(LOOK_EVERY));
    }
    let _ = stream.disconnect();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One format, one size: what Mutter makes the monitor.
    #[test]
    fn one_format_and_one_size_are_offered() {
        gst::init().unwrap();
        let caps = caps(2560, 1440);
        assert!(caps.is_fixed(), "{caps}");
        let offers = format::offers(&caps);
        assert_eq!(offers.len(), 1);
        let back = format::caps_of(&offers[0]).expect("a format read back");
        let s = back.structure(0).unwrap();
        assert_eq!(s.get::<&str>("format").unwrap(), "BGRx");
        assert_eq!(s.get::<i32>("width").unwrap(), 2560);
        assert_eq!(s.get::<i32>("height").unwrap(), 1440);
    }
}
