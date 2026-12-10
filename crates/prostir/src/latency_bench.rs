//! How long an encoder's thread takes to hand the router a frame while three other
//! encoders do the same, two headsets' writers take what is queued, the pointer moves
//! at 1 kHz and the control loop hands over a new route table every 100 ms. A
//! measurement, not a check: it is ignored, and run by hand in a release build on a
//! quiet machine (see the test's `ignore` text). It prints the time of each hand-over
//! of a frame, p50, p99 and the longest.

use std::collections::BTreeSet;
use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use prostir_proto::Codec;
use prostir_proto::link::{Class, LinkInfo, RecordSender};
use prostir_proto::state::{self, DisplayId};

use crate::encoder::EncoderEvent;
use crate::outbox::{Lanes, Outbox};
use crate::platform::{CursorEvent, OutputKey};
use crate::router::{Route, Router, Routes};
use crate::screen::ScreenId;

/// Encoders, each with its own stream.
const ENCODERS: u32 = 4;
/// Sessions, each headset taking every stream.
const SESSIONS: [u64; 2] = [61, 62];
/// Frames a second of each encoder.
const FPS: u32 = 60;
/// A frame's size, and a keyframe's, which comes once in `KEYFRAME_EVERY` frames.
const FRAME_BYTES: usize = 40 * 1024;
const KEYFRAME_BYTES: usize = 400 * 1024;
const KEYFRAME_EVERY: u64 = 60;

/// The encoder's way to hand the router what it makes, for stream `id`: the same path
/// an encoder's thread takes in the program.
fn encoder(router: &Arc<Router>, id: ScreenId) -> impl Fn(EncoderEvent) -> bool + Send + 'static {
    let stream = router.add_stream(id, Codec::H264, format!("bench-{}", id.wire().0));
    let router = Arc::clone(router);
    move |event| router.stream_event(&stream, event)
}

/// A network that takes every record at once.
struct Nowhere;

impl RecordSender for Nowhere {
    fn send(&mut self, _lane: u8, _class: Class, _parts: &[&[u8]]) -> io::Result<()> {
        Ok(())
    }

    fn finish(&mut self) -> io::Result<()> {
        Ok(())
    }

    fn set_pace(&mut self, _bytes_per_sec: u64) {}

    fn link_info(&mut self) -> Option<LinkInfo> {
        None
    }
}

/// A headset that decodes H.264 up to 4K.
fn headset() -> state::HeadsetCaps {
    state::HeadsetCaps {
        decoders: vec![state::Decoder {
            codec: 0,
            max_w: 3840,
            max_h: 2160,
        }],
        ..state::HeadsetCaps::default()
    }
}

/// The route table: every session worn, told of the displays `ids`.
fn table(outboxes: &[Arc<Outbox>], ids: &BTreeSet<ScreenId>) -> Routes {
    SESSIONS
        .iter()
        .zip(outboxes)
        .fold(Routes::default(), |routes, (session, tx)| {
            routes.with(
                *session,
                Route {
                    tx: Arc::clone(tx),
                    headset: headset(),
                    worn: true,
                    published: ids.clone(),
                },
            )
        })
}

/// The time at fraction `q` of the sorted `times`.
fn at(times: &[Duration], q: f64) -> Duration {
    let i = ((times.len() - 1) as f64 * q).round() as usize;
    times[i]
}

#[test]
#[ignore = "a measurement: PROSTIR_BENCH_SECS=20 cargo test --release -p prostir --no-default-features --features fake-desktop --locked --bin prostir latency_bench -- --ignored --nocapture"]
fn encoders_hand_frames_to_the_router() {
    let secs = std::env::var("PROSTIR_BENCH_SECS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(10);
    let run = Duration::from_secs(secs);
    let router = Arc::new(Router::new());
    let outboxes: Vec<Arc<Outbox>> = SESSIONS
        .iter()
        .map(|_| Arc::new(Outbox::default()))
        .collect();
    let ids: BTreeSet<ScreenId> = (11..11 + ENCODERS)
        .map(|n| ScreenId::from_wire(DisplayId(n)))
        .collect();
    router.set_routes(Arc::new(table(&outboxes, &ids)));
    router.cursor().set_apart(true);
    let encoders: Vec<_> = ids.iter().map(|id| (*id, encoder(&router, *id))).collect();
    for (n, (id, hand)) in encoders.iter().enumerate() {
        hand(EncoderEvent::Size {
            width: 1920,
            height: 1080,
            kbps: 20_000,
            sharpens: false,
        });
        router
            .cursor()
            .set_output(*id, OutputKey::new(format!("out-{n}")), false);
    }
    let done = AtomicBool::new(false);
    let start = Instant::now();
    let times = std::thread::scope(|scope| {
        // Each headset's writer.
        for outbox in &outboxes {
            scope.spawn(move || {
                let mut lanes = Lanes::default();
                while let Some(pick) = outbox.next(&mut lanes) {
                    if lanes.send(pick, &mut Nowhere).is_err() {
                        break;
                    }
                }
            });
        }
        // The pointer, moving on the first output.
        let (router_c, done_c) = (&router, &done);
        scope.spawn(move || {
            let mut x = 0;
            let mut next = Instant::now();
            while !done_c.load(Ordering::Relaxed) {
                x = (x + 1) % 1920;
                router_c.cursor().event(CursorEvent::Moved {
                    output: OutputKey::new("out-0"),
                    x,
                    y: 500,
                    size: (1920, 1080),
                });
                next += Duration::from_millis(1);
                std::thread::sleep(next.saturating_duration_since(Instant::now()));
            }
        });
        // The control loop: a new table every 100 ms (a headset told of one display
        // more, then not).
        let (outboxes_c, ids_c) = (&outboxes, &ids);
        scope.spawn(move || {
            let mut more = ids_c.clone();
            more.insert(ScreenId::from_wire(DisplayId(99)));
            let mut n = 0u32;
            while !done_c.load(Ordering::Relaxed) {
                n += 1;
                let listed = if n.is_multiple_of(2) { ids_c } else { &more };
                router_c.set_routes(Arc::new(table(outboxes_c, listed)));
                std::thread::sleep(Duration::from_millis(100));
            }
        });
        // The encoders, each timing its hand-overs.
        let encoding: Vec<_> = encoders
            .into_iter()
            .map(|(_, hand)| {
                scope.spawn(move || {
                    let every = Duration::from_secs(1) / FPS;
                    let mut times = Vec::with_capacity((run.as_secs() as usize + 1) * 60);
                    let mut next = Instant::now();
                    let mut n = 0u64;
                    while start.elapsed() < run {
                        let keyframe = n.is_multiple_of(KEYFRAME_EVERY);
                        let bytes = if keyframe {
                            KEYFRAME_BYTES
                        } else {
                            FRAME_BYTES
                        };
                        // Made before the hand-over, as the appsink's callback has it.
                        let data = vec![n as u8; bytes];
                        let event = EncoderEvent::Frame {
                            pts_us: n * 1_000_000 / u64::from(FPS),
                            keyframe,
                            data,
                            timing: None,
                        };
                        let t = Instant::now();
                        hand(event);
                        times.push(t.elapsed());
                        n += 1;
                        next += every;
                        std::thread::sleep(next.saturating_duration_since(Instant::now()));
                    }
                    times
                })
            })
            .collect();
        let mut times: Vec<Duration> = encoding
            .into_iter()
            .flat_map(|t| t.join().expect("an encoder's thread"))
            .collect();
        done.store(true, Ordering::Relaxed);
        for outbox in &outboxes {
            outbox.close();
        }
        times.sort_unstable();
        times
    });
    println!(
        "{ENCODERS} encoders at {FPS} fps to {} headsets, {secs} s: {} hand-overs, p50 {:.1} us, p99 {:.1} us, max {:.1} us",
        SESSIONS.len(),
        times.len(),
        at(&times, 0.5).as_secs_f64() * 1e6,
        at(&times, 0.99).as_secs_f64() * 1e6,
        times.last().copied().unwrap_or_default().as_secs_f64() * 1e6,
    );
}
