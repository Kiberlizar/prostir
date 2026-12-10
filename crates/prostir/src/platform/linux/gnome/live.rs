//! The GNOME desktop against a real Mutter, run by hand in a session of its own
//! (`scripts/check-gnome.sh live`, or a headless Mutter on a private bus):
//! `cargo test -p prostir -- --ignored a_real_mutter --nocapture`. Needs Mutter on the
//! session bus, PipeWire, WirePlumber and x264.

use std::sync::atomic::{AtomicU32, Ordering};

use super::*;
use crate::encoder::{Backend, Encoder, EncoderConfig, EncoderEvent};
use crate::platform::{OutputHealth, Sides, Spot};
use crate::screen::ScreenId;
use prostir_proto::state::DeskRect;

/// An encoder of `output`'s frames, counting them, with the size it was given.
/// The size an encoder was given, once it was.
type Sized = Arc<Mutex<Option<(u32, u32)>>>;

fn encode(output: &mut dyn Output) -> (Encoder, Arc<AtomicU32>, Sized) {
    let frames = Arc::new(AtomicU32::new(0));
    let size = Arc::new(Mutex::new(None));
    let cfg = EncoderConfig {
        codec: prostir_proto::Codec::H264,
        bitrate_kbps: 4000,
        large_kbps: None,
        backend: Backend::X264,
        sharp: Some(false),
        rows_up: false,
    };
    let (counted, sized) = (frames.clone(), size.clone());
    let encoder = Encoder::start(
        &output.source().input,
        &cfg,
        None,
        &GpuDevices::default(),
        move |event| {
            match event {
                EncoderEvent::Frame { .. } => {
                    counted.fetch_add(1, Ordering::Relaxed);
                }
                EncoderEvent::Size { width, height, .. } => {
                    *sized.lock().unwrap() = Some((width, height));
                }
                EncoderEvent::Failed(why) | EncoderEvent::SourceLost(why) => {
                    eprintln!("encoder: {why}");
                }
                _ => {}
            }
            false
        },
    )
    .expect("an x264 encoder");
    output.attach(&encoder).expect("fed");
    (encoder, frames, size)
}

fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let until = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < until, "{what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Waits for a frame of `encoder`; without one for 2 s, asks a fresh picture as the
/// core does for a headset waiting for one (Mutter 46 sometimes sends only the
/// pointer first, on a still screen).
fn wait_frames(what: &str, encoder: &Encoder, frames: &AtomicU32) {
    let mut asked = Instant::now();
    wait_for(what, || {
        if asked.elapsed() >= Duration::from_secs(2) {
            eprintln!("{what}: none yet, a fresh picture asked");
            encoder.set_paused(false);
            asked = Instant::now();
        }
        frames.load(Ordering::Relaxed) >= 1
    });
}

#[test]
#[ignore = "by hand: needs a real Mutter on the session bus"]
fn a_real_mutter() {
    let _ = env_logger::builder().is_test(true).try_init();
    gstreamer::init().unwrap();
    let mut g = Gnome::connect(GpuDevices::default()).expect("Mutter on the session bus");
    eprintln!("caps: {:?}", g.caps());
    eprintln!("scales of 2560x1440: {:?}", g.scales_for(2560, 1440));
    let before = g.outputs();
    eprintln!("outputs before: {before:?}");

    let spec = |number: u32, w, h, scale| VirtualSpec {
        id: ScreenId::saved(number),
        number,
        w,
        h,
        scale,
        refresh: 60,
    };
    // The physical layout mode (Mutter before 50 without fractional scaling) has
    // whole scales only, the sizes of the modes on the desktop: 100 % then.
    let logical = g.caps().scales_in_place;
    eprintln!("layout: {}", if logical { "logical" } else { "physical" });
    let (scale, small) = if logical { (125, 1536) } else { (100, 1920) };
    let started = Instant::now();
    let mut one = g.make(&spec(1, 2560, 1440, 100)).expect("a monitor");
    eprintln!("made in {:?}", started.elapsed());
    let started = Instant::now();
    let two = g
        .make(&spec(2, 1920, 1080, scale))
        .expect("a monitor at its scale");
    eprintln!("made at {scale} % in {:?}", started.elapsed());
    let outputs = g.outputs();
    eprintln!("outputs: {outputs:?}");
    let (k1, k2) = (one.key().clone(), two.key().clone());
    assert_eq!((outputs[&k1].w, outputs[&k1].h), (2560, 1440));
    assert_eq!(outputs[&k2].w, small);
    assert_eq!(two.desk_scale(), Some(scale));

    // Ours on the left and primary, the others to the right.
    let others: Vec<OutputKey> = before.keys().cloned().collect();
    let mut positions = vec![(k1.clone(), 0, 0), (k2.clone(), 2560, 0)];
    let mut x = 2560 + small;
    for o in &others {
        positions.push((o.clone(), x, 0));
        x += before[o].w;
    }
    let plan = DeskPlan {
        positions,
        primary: Some(k1.clone()),
        scales: vec![],
    };
    g.place(&plan, &outputs).expect("placed");
    let outputs = g.outputs();
    eprintln!("placed: {outputs:?}");
    assert_eq!((outputs[&k1].x, outputs[&k1].priority), (0, Some(1)));
    assert_eq!(outputs[&k2].x, 2560);
    if logical {
        // A scale in place.
        let plan = DeskPlan {
            scales: vec![(k2.clone(), 200)],
            positions: plan
                .positions
                .iter()
                .map(|(k, x, y)| (k.clone(), if *x > 2560 { x - small + 960 } else { *x }, *y))
                .collect(),
            primary: Some(k1.clone()),
        };
        g.place(&plan, &outputs).expect("scaled");
        assert_eq!(two.desk_scale(), Some(200));
        assert_eq!(g.outputs()[&k2].w, 960);
    }

    // The mouse, through Mutter's RemoteDesktop, onto the monitor.
    let mut input = g.input().map(|open| open.open().expect("Mutter's input"));
    let o = g.outputs()[&k1];
    let rect = DeskRect {
        x: o.x,
        y: o.y,
        w: o.w as u32,
        h: o.h as u32,
    };
    let mut move_to = |x: f64| {
        if let Some(input) = input.as_mut() {
            let at = Spot {
                output: k1.clone(),
                rect,
                desk: rect,
                open: Sides::default(),
                x,
                y: 100.0,
            };
            input.pointer_to(&at).expect("the mouse moved");
            input.pump().expect("libei answers");
        }
    };
    move_to(100.0);

    // Frames with the pointer apart (the monitor's own stream), at the monitor's
    // size, which stays; the pointer told apart.
    let shapes = Arc::new(AtomicU32::new(0));
    let heard = shapes.clone();
    g.cursor()
        .unwrap()
        .set_apart(Some(CursorSink::new(move |e| {
            eprintln!("pointer: {e:?}");
            heard.fetch_add(1, Ordering::Relaxed);
        })));
    one.set_cursor_apart(true);
    let (encoder, frames, size) = encode(&mut *one);
    wait_frames("frames of the monitor", &encoder, &frames);
    assert_eq!(*size.lock().unwrap(), Some((2560, 1440)));
    assert_eq!(one.health(), OutputHealth::Live);
    assert_eq!((g.outputs()[&k1].w, g.outputs()[&k1].h), (2560, 1440));
    for i in 0..20 {
        move_to(200.0 + f64::from(i) * 10.0);
        std::thread::sleep(Duration::from_millis(20));
    }
    wait_for("the pointer told apart", || {
        shapes.load(Ordering::Relaxed) >= 2
    });
    one.detach();
    drop(encoder);

    // The pointer drawn in: a second stream of the monitor. A still screen may send
    // nothing until something changes (Mutter 49): the pointer moving does.
    g.cursor().unwrap().set_apart(None);
    one.set_cursor_apart(false);
    let (encoder, frames, _) = encode(&mut *one);
    for i in 0..20 {
        move_to(400.0 + f64::from(i) * 10.0);
        std::thread::sleep(Duration::from_millis(20));
    }
    wait_frames("frames with the pointer drawn in", &encoder, &frames);
    one.detach();
    drop(encoder);

    // A display shown as it is (a headless Mutter's own monitor, where it has no
    // display).
    let shown = g.physical().first().map(|d| d.key.clone());
    if let Some(key) = shown.or_else(|| others.first().cloned()) {
        let mut shown = g.show(&key).expect("shown");
        let (encoder, frames, _) = encode(&mut *shown);
        wait_frames("frames of a display", &encoder, &frames);
        shown.detach();
        drop(encoder);
    }

    drop(one);
    drop(two);
    std::thread::sleep(Duration::from_millis(300));
    let after = g.outputs();
    assert!(
        !after.contains_key(&k1) && !after.contains_key(&k2),
        "{after:?}"
    );
    eprintln!("pointer events: {}", shapes.load(Ordering::Relaxed));
}
