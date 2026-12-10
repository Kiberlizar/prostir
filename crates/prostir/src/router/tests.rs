use std::collections::BTreeSet;

use prostir_proto::MAX_SOUND_PIECE;
use prostir_proto::state::Gen;

use super::*;
use crate::cursor::At;
use crate::encoder::FrameTiming;
use crate::keyframes::{HEADSET_KEYFRAMES, KEYFRAME_EVERY, Keyframes};
use crate::platform::{CursorEvent, OutputKey};
use crate::stats::StreamStats;

/// A headset that decodes H.264 and H.265 up to 8K.
fn headset() -> state::HeadsetCaps {
    let decoder = |codec| state::Decoder {
        codec,
        max_w: 7680,
        max_h: 4320,
    };
    state::HeadsetCaps {
        decoders: vec![decoder(0), decoder(1)],
        ..state::HeadsetCaps::default()
    }
}

/// One that decodes H.264 only up to 32 pixels wide.
fn small() -> state::HeadsetCaps {
    let mut small = headset();
    small.decoders[0].max_w = 32;
    small
}

fn sent(outbox: &Outbox) -> Vec<HostMsg> {
    outbox.sent()
}

fn id(n: u32) -> ScreenId {
    ScreenId::from_wire(state::DisplayId(n))
}

fn size(router: &Router, id: ScreenId) {
    router.on_event(
        id,
        EncoderEvent::Size {
            width: 64,
            height: 32,
            kbps: 30_000,
            sharpens: true,
        },
    );
}

fn frame(router: &Router, id: ScreenId, keyframe: bool) -> bool {
    router.on_event(
        id,
        EncoderEvent::Frame {
            pts_us: 0,
            keyframe,
            data: vec![0],
            timing: None,
        },
    )
}

/// A frame of a new picture (`repeat`: the picture before, sent again).
fn timed(router: &Router, id: ScreenId, keyframe: bool, repeat: bool) {
    router.on_event(
        id,
        EncoderEvent::Frame {
            pts_us: 0,
            keyframe,
            data: vec![0],
            timing: Some(FrameTiming {
                encode_us: 1000,
                repeat,
            }),
        },
    );
}

fn keyframe(router: &Router, id: ScreenId) {
    size(router, id);
    frame(router, id, true);
}

/// What the control loop changes of its sessions, each as a new route table made
/// from the router's last one and handed over whole, only when it changed (as
/// `Displays::set_routes` does): the streams a headset needs a fresh picture of.
trait Sessions {
    /// Session `session` opens on `tx`, its headset decoding `caps`, worn, with no
    /// display listed yet.
    fn open(&self, session: SessionId, tx: Arc<Outbox>, caps: state::HeadsetCaps);
    /// The session of `session` ends.
    fn close(&self, session: SessionId);
    /// The headset of `session` is put on (`worn`) or taken off.
    fn wear(&self, session: SessionId, worn: bool) -> Vec<ScreenId>;
    /// The headset of `session` was told of the displays `ids`.
    fn list(&self, session: SessionId, ids: &BTreeSet<ScreenId>) -> Vec<ScreenId>;
}

impl Router {
    /// The table `change` makes of the router's last one, handed over if it changed.
    fn change(&self, change: impl FnOnce(&Routes) -> Routes) -> Vec<ScreenId> {
        let before = self.routes();
        let after = change(&before);
        if after.same(&before) {
            return Vec::new();
        }
        self.set_routes(Arc::new(after))
    }
}

impl Sessions for Router {
    fn open(&self, session: SessionId, tx: Arc<Outbox>, caps: state::HeadsetCaps) {
        let route = Route {
            tx,
            headset: caps,
            worn: true,
            published: BTreeSet::new(),
        };
        self.change(|routes| routes.with(session, route));
    }

    fn close(&self, session: SessionId) {
        self.change(|routes| routes.without(session));
    }

    fn wear(&self, session: SessionId, worn: bool) -> Vec<ScreenId> {
        self.change(|routes| {
            let route = routes.get(session).expect("a session of the test");
            routes.with(
                session,
                Route {
                    worn,
                    ..route.clone()
                },
            )
        })
    }

    fn list(&self, session: SessionId, ids: &BTreeSet<ScreenId>) -> Vec<ScreenId> {
        self.change(|routes| {
            let route = routes.get(session).expect("a session of the test");
            let published = ids.clone();
            routes.with(
                session,
                Route {
                    published,
                    ..route.clone()
                },
            )
        })
    }
}

/// A session's outbox, opened on `router` as session `session` and worn.
fn attach(router: &Router, session: SessionId, caps: state::HeadsetCaps) -> Arc<Outbox> {
    let outbox = Arc::new(Outbox::default());
    router.open(session, outbox.clone(), caps);
    outbox
}

/// A router that tells its events: where they come.
fn telling() -> (Router, std::sync::mpsc::Receiver<crate::events::Event>) {
    let (sink, events) = crate::events::channel();
    (Router::with_events(sink), events)
}

/// The streams whose encoder `events` said said its size, since the last look.
fn told_sized(events: &std::sync::mpsc::Receiver<crate::events::Event>) -> Vec<ScreenId> {
    events
        .try_iter()
        .filter_map(|e| match e {
            crate::events::Event::StreamSized(id) => Some(id),
            _ => None,
        })
        .collect()
}

/// A router and the control loop's keyframe decisions next to it, as `Displays`
/// makes them (`displays/keyframes.rs`): the headsets the router finds waiting go to
/// the decisions, and each frame or tick is followed by the decision about it, at
/// the time now.
struct Asking {
    router: Router,
    events: std::sync::mpsc::Receiver<crate::events::Event>,
    keyframes: Keyframes,
}

impl Asking {
    fn new() -> Self {
        let (router, events) = telling();
        Self {
            router,
            events,
            keyframes: Keyframes::default(),
        }
    }

    /// What the router says of stream `id`, with what each outbox has queued, as
    /// `Displays::keyframe_facts` reads it.
    fn facts(&self, id: ScreenId) -> Option<Facts> {
        let (mut facts, outboxes) = self.router.keyframe_facts(id)?;
        if facts.takers.len() > 1 {
            for (taker, outbox) in facts.takers.iter_mut().zip(&outboxes) {
                taker.queued = taker.waits && outbox.keyframe_waiting(id.wire());
            }
        }
        Some(facts)
    }

    /// The headsets the router said began to wait, handed to the decisions.
    fn told(&mut self) {
        for event in self.events.try_iter() {
            if let crate::events::Event::KeyframeWait(session, id, since) = event {
                self.keyframes.waits(session, id, since);
            }
        }
    }

    /// Whether the decision about stream `id` now asks its encoder for a keyframe.
    fn decide(&mut self, id: ScreenId) -> bool {
        self.told();
        let facts = self.facts(id);
        self.keyframes.decide(id, Instant::now(), facts.as_ref())
    }

    /// A frame of stream `id`: whether a keyframe is asked of its encoder, at once by
    /// the router (a stream without its size yet) or by the decision right after.
    fn frame(&mut self, id: ScreenId, keyframe: bool) -> bool {
        let key_now = frame(&self.router, id, keyframe);
        let asked = self.decide(id);
        key_now || asked
    }

    /// A headset asks for a keyframe of stream `id`, as its session hands it on.
    fn keyframe_asked(&mut self, id: ScreenId) {
        if let Some(facts) = self.facts(id) {
            self.keyframes.headset_asked(id, Instant::now(), &facts);
        }
    }

    /// A pass of the control loop: how many streams' encoders it asks for a keyframe
    /// whose time came.
    fn pending_keyframes(&mut self) -> usize {
        self.told();
        let due = self.keyframes.due_streams(Instant::now());
        due.into_iter().filter(|id| self.decide(*id)).count()
    }
}

/// The frames in `msgs`: their generation and number.
fn frames(msgs: &[HostMsg]) -> Vec<(Gen, u32)> {
    msgs.iter()
        .filter_map(|m| match m {
            HostMsg::Frame {
                generation, seq, ..
            } => Some((*generation, *seq)),
            _ => None,
        })
        .collect()
}

/// A stream that starts over with another encoder is announced with its codec in a
/// new generation, and the headset hears when it ends, even before the new
/// encoder sent anything.
#[test]
fn a_restarted_stream_is_announced_and_ended() {
    let router = Router::new();
    let outbox = attach(&router, 1, headset());
    let (s0, s1) = (id(0), id(1));
    router.list(1, &BTreeSet::from([s0, s1]));
    router.add_stream(s0, Codec::H265, "test".into());
    keyframe(&router, s0);
    let [
        HostMsg::StreamStart {
            codec: Codec::H265,
            generation: first,
            ..
        },
        HostMsg::Frame {
            generation: g,
            seq: 0,
            ..
        },
    ] = sent(&outbox)[..]
    else {
        panic!("a start and its first frame")
    };
    assert_eq!(first, g);
    assert!(outbox.is_current(s0.wire(), first));
    router.add_stream(s0, Codec::H264, "test".into());
    keyframe(&router, s0);
    let [
        HostMsg::StreamStart {
            codec: Codec::H264,
            generation: second,
            ..
        },
        HostMsg::Frame { .. },
    ] = sent(&outbox)[..]
    else {
        panic!("a start and its first frame")
    };
    assert!(second > first, "a new generation");
    assert!(!outbox.is_current(s0.wire(), first), "the old one is over");
    router.add_stream(s0, Codec::H265, "test".into());
    router.remove_stream(s0);
    assert_eq!(
        sent(&outbox),
        [HostMsg::StreamEnd {
            id: s0.wire(),
            generation: second
        }]
    );
    // Never shown: nothing to end.
    router.add_stream(s1, Codec::H265, "test".into());
    router.remove_stream(s1);
    assert!(sent(&outbox).is_empty());
}

/// "Encoded → shown" is the time from a frame queued to the headset saying it
/// showed it: one sample a report, for the frame of the current generation it
/// names, and the frames before it are done too.
#[test]
fn a_shown_frame_is_timed_from_when_it_was_sent() {
    let router = Router::new();
    let outbox = attach(&router, 1, headset());
    let s = id(3);
    router.list(1, &BTreeSet::from([s]));
    router.add_stream(s, Codec::H264, "test".into());
    keyframe(&router, s);
    for _ in 0..3 {
        frame(&router, s, false);
    }
    let generation = match sent(&outbox)[0] {
        HostMsg::StreamStart { generation, .. } => generation,
        ref other => panic!("{other:?}"),
    };
    let shown = |outbox: &Outbox| {
        outbox.deliveries(|ds| {
            let d = &ds.streams[&s.wire()];
            (d.shown.count(), d.shown.max(), d.sent.len())
        })
    };
    // Another generation says nothing.
    outbox.frame_shown(s.wire(), Gen(generation.0 + 1), 1);
    assert_eq!(shown(&outbox).0, 0);
    outbox.frame_shown(s.wire(), generation, 2);
    let (count, max, waiting) = shown(&outbox);
    assert_eq!(count, 1);
    assert!(max < Duration::from_secs(1), "{max:?}");
    assert_eq!(waiting, 1, "only the frame after it is still out");
    // Nor does a frame never sent, nor another session's report.
    outbox.frame_shown(s.wire(), generation, 99);
    Outbox::default().frame_shown(s.wire(), generation, 3);
    assert_eq!(shown(&outbox).0, 1);
}

/// A stream larger than the headset decodes in its codec never starts: no
/// `StreamStart`, no frames. The control loop hears at once, from the encoder's thread
/// as it says its size (not at the next housekeeping), that the size was said, and
/// reads it to decide whether the display stands failed (see `crate::too_big`).
#[test]
fn a_stream_too_big_for_the_headset_never_starts() {
    let (router, events) = telling();
    let outbox = attach(&router, 1, small());
    let s = id(5);
    router.list(1, &BTreeSet::from([s]));
    router.add_stream(s, Codec::H264, "test".into());
    assert!(router.stream_formats().is_empty(), "no size yet");
    keyframe(&router, s);
    assert_eq!(told_sized(&events), [s], "told as its size was said");
    assert_eq!(router.stream_formats(), [(s, (64, 32), Codec::H264)]);
    assert!(sent(&outbox).is_empty(), "nothing of it goes");
    // A stream started over has no size until its encoder says it.
    router.add_stream(s, Codec::H264, "test".into());
    assert!(router.stream_formats().is_empty());
    // The same stream fits another headset.
    router.close(1);
    let outbox_3 = attach(&router, 3, headset());
    router.list(3, &BTreeSet::from([s]));
    keyframe(&router, s);
    assert!(matches!(sent(&outbox_3)[0], HostMsg::StreamStart { .. }));
    assert_eq!(told_sized(&events), [s]);
    assert!(sent(&outbox).is_empty());
}

/// A stream starts only once the headset has its display in the list: before,
/// its frames go nowhere, and the start waits for a keyframe after.
#[test]
fn a_stream_waits_for_its_display_in_the_list() {
    let router = Router::new();
    let outbox = attach(&router, 1, headset());
    let s = id(7);
    router.add_stream(s, Codec::H264, "test".into());
    keyframe(&router, s);
    assert!(sent(&outbox).is_empty(), "not listed yet");
    assert_eq!(router.list(1, &BTreeSet::from([s])), [s], "a picture now");
    assert!(router.list(1, &BTreeSet::from([s])).is_empty());
    keyframe(&router, s);
    assert!(matches!(
        sent(&outbox)[..],
        [HostMsg::StreamStart { .. }, HostMsg::Frame { seq: 0, .. }]
    ));
    // A new session lists everything anew.
    router.close(1);
    let outbox = attach(&router, 2, headset());
    keyframe(&router, s);
    assert!(sent(&outbox).is_empty());
}

/// Two headsets get the same stream, each announced in its own generation and
/// numbered from 0; the one that joins later gets it from the next keyframe, and
/// one that leaves takes nothing from the other.
#[test]
fn a_stream_fans_out_to_every_headset() {
    let mut rig = Asking::new();
    let s = id(1);
    let a = attach(&rig.router, 1, headset());
    rig.router.list(1, &BTreeSet::from([s]));
    rig.router.add_stream(s, Codec::H264, "test".into());
    keyframe(&rig.router, s);
    rig.frame(s, false);
    assert_eq!(frames(&sent(&a)).len(), 2);
    let b = attach(&rig.router, 2, headset());
    rig.router.list(2, &BTreeSet::from([s]));
    // Not a keyframe: the new one waits for one, and the encoder is asked.
    assert!(rig.frame(s, false));
    assert!(matches!(sent(&b)[..], [HostMsg::StreamStart { .. }]));
    assert_eq!(frames(&sent(&a)).len(), 1, "the first one goes on");
    rig.frame(s, true);
    let (ga, gb) = (frames(&sent(&a)), frames(&sent(&b)));
    assert_eq!(gb.len(), 1);
    assert_eq!(gb[0].1, 0, "numbered from 0 for the new one");
    assert_ne!(ga[0].0, gb[0].0, "a generation each");
    assert_eq!(ga[0].1, 3, "the first one counts on");
    rig.router.close(1);
    rig.frame(s, false);
    assert_eq!(frames(&sent(&b)).len(), 1, "the other one goes on");
    assert!(sent(&a).is_empty());
}

/// A stream too big for one headset goes to the other, and fails for all only
/// once the one that decodes it leaves.
#[test]
fn a_stream_too_big_for_one_headset_goes_to_the_other() {
    let (router, events) = telling();
    let s = id(2);
    let big = attach(&router, 1, headset());
    let little = attach(&router, 2, small());
    for session in [1, 2] {
        router.list(session, &BTreeSet::from([s]));
    }
    router.add_stream(s, Codec::H264, "test".into());
    keyframe(&router, s);
    assert_eq!(frames(&sent(&big)).len(), 1);
    assert!(sent(&little).is_empty(), "nothing of it to the small one");
    // What the control loop decides of it, as `Displays` does with the router's facts.
    assert_eq!(told_sized(&events), [s]);
    let mut fits = crate::too_big::Fits::default();
    fits.attach(1, headset());
    fits.attach(2, small());
    let streams = router.stream_formats();
    assert!(fits.too_big_of(&streams).is_empty(), "not failed for all");
    router.close(1);
    fits.detach(1);
    let streams = router.stream_formats();
    assert_eq!(
        fits.too_big_of(&streams),
        [s],
        "failed for all as the other left"
    );
}

/// A headset taken off gets neither frames nor sound while the other does; put on
/// again, it gets a fresh picture of what went meanwhile.
#[test]
fn a_headset_taken_off_gets_nothing_and_a_fresh_picture_after() {
    let router = Router::new();
    let s = id(4);
    let on = attach(&router, 1, headset());
    let off = attach(&router, 2, headset());
    for session in [1, 2] {
        router.list(session, &BTreeSet::from([s]));
    }
    router.add_stream(s, Codec::H264, "test".into());
    keyframe(&router, s);
    assert!(router.wear(2, false).is_empty());
    let _ = (sent(&on), sent(&off));
    frame(&router, s, true);
    router.send_audio(vec![1, 2, 3, 4]);
    assert_eq!(sent(&on).len(), 2, "a frame and sound");
    assert!(sent(&off).is_empty());
    assert_eq!(router.wear(2, true), [s], "a fresh picture");
    assert!(router.wear(2, true).is_empty(), "once");
    // Waits for that keyframe.
    frame(&router, s, false);
    assert!(sent(&off).is_empty());
    frame(&router, s, true);
    assert_eq!(frames(&sent(&off)).len(), 1);
}

/// A message for every headset goes to each.
#[test]
fn a_problem_goes_to_every_headset() {
    let router = Router::new();
    let (a, b) = (attach(&router, 1, headset()), attach(&router, 2, headset()));
    let problem = HostMsg::Problem {
        error: state::ErrorCode::DESKTOP,
        detail: "test".into(),
        display: None,
    };
    router.send_all(&problem);
    assert_eq!(sent(&a), std::slice::from_ref(&problem));
    assert_eq!(sent(&b), [problem]);
    assert_eq!(router.routes().iter().count(), 2);
}

/// The sessions the router delivers to now, by their numbers.
fn delivered_to(router: &Router) -> Vec<SessionId> {
    let counts = router.take_counts(Instant::now());
    counts.sessions.iter().map(|d| d.session).collect()
}

/// A headset whose session is over (its outbox refuses the stream's start) is cut
/// off, and stays so through the control loop's later tables, which route its
/// session to the same outbox until the session ends; the other goes on.
#[test]
fn a_headset_cut_off_stays_cut_off_across_new_tables() {
    let router = Router::new();
    let s = id(3);
    let over = attach(&router, 1, headset());
    let other = attach(&router, 2, headset());
    for session in [1, 2] {
        router.list(session, &BTreeSet::from([s]));
    }
    router.add_stream(s, Codec::H264, "test".into());
    over.close();
    keyframe(&router, s);
    assert_eq!(delivered_to(&router), [2], "cut off");
    assert_eq!(frames(&sent(&other)).len(), 1);
    // Taken off, put on, told of another display: the same outbox each time.
    router.wear(1, false);
    router.wear(1, true);
    router.list(1, &BTreeSet::from([s, id(4)]));
    assert!(router.routes().get(1).is_some(), "its route stays");
    assert_eq!(delivered_to(&router), [2], "not brought back");
    keyframe(&router, s);
    assert_eq!(delivered_to(&router), [2], "still cut off");
    assert_eq!(frames(&sent(&other)).len(), 1, "the other goes on");
}

/// A session routed to another outbox (its headset on a new connection) is a headset
/// anew: the streams start for it again, though the one before was cut off.
#[test]
fn a_session_on_a_new_outbox_gets_the_streams_again() {
    let router = Router::new();
    let s = id(3);
    let old = attach(&router, 1, headset());
    router.list(1, &BTreeSet::from([s]));
    router.add_stream(s, Codec::H264, "test".into());
    old.close();
    keyframe(&router, s);
    assert!(delivered_to(&router).is_empty(), "cut off");
    let new = Arc::new(Outbox::default());
    router.change(|routes| {
        let route = routes.get(1).expect("its route stays");
        let tx = Arc::clone(&new);
        routes.with(
            1,
            Route {
                tx,
                ..route.clone()
            },
        )
    });
    assert_eq!(delivered_to(&router), [1]);
    keyframe(&router, s);
    assert!(matches!(
        sent(&new)[..],
        [HostMsg::StreamStart { .. }, HostMsg::Frame { seq: 0, .. }]
    ));
}

/// A headset that waits for a keyframe while its last one still sits in its queue
/// does not ask the encoder for another, which the other headset would get too;
/// once its queue drained, it asks.
#[test]
fn a_headset_behind_asks_no_keyframe_for_the_others() {
    let mut rig = Asking::new();
    let s = id(6);
    let a = attach(&rig.router, 1, headset());
    let b = attach(&rig.router, 2, headset());
    for session in [1, 2] {
        rig.router.list(session, &BTreeSet::from([s]));
    }
    rig.router.add_stream(s, Codec::H264, "test".into());
    keyframe(&rig.router, s);
    let _ = sent(&a);
    // The second one lost a frame; its keyframe is still queued, never sent.
    b.deliveries(|ds| ds.streams.get_mut(&s.wire()).unwrap().need_keyframe = true);
    assert!(!rig.frame(s, false), "no keyframe for it yet");
    assert_eq!(frames(&sent(&a)).len(), 1, "the first one goes on");
    // Sent now: it asks.
    let _ = sent(&b);
    assert!(rig.frame(s, false));
    assert!(!rig.frame(s, false), "not again at once");
}

/// A stream sending frames to a headset is live; a headset that waits for a fresh
/// picture of a stream that sent nothing since is told as waiting from when it began
/// (the control loop starves the stream after a while, once: `crate::starved`), and no
/// longer once a keyframe went to it.
#[test]
fn a_still_stream_starves_a_headset_that_waits_for_its_picture() {
    let router = Router::new();
    let s = id(8);
    router.add_stream(s, Codec::H264, "test".into());
    keyframe(&router, s);
    frame(&router, s, false);
    assert!(!router.live(s), "it goes to nobody");
    assert!(router.fresh_waits().is_empty(), "nobody waits");
    let before = Instant::now();
    let a = attach(&router, 1, headset());
    router.list(1, &BTreeSet::from([s]));
    let after = Instant::now();
    let waits = router.fresh_waits();
    assert!(
        matches!(waits[..], [(w, since)] if w == s && since >= before && since <= after),
        "{waits:?}"
    );
    // As the control loop decides: due 60 s after the headset began to wait.
    let mut starved = crate::starved::Starved::default();
    let wait = Duration::from_secs(60);
    let due = starved.due(&waits, wait).unwrap();
    assert!(due >= before + wait && due <= after + wait, "{due:?}");
    assert!(starved.take(&waits, after, wait).is_empty(), "not yet");
    assert_eq!(starved.take(&waits, due, wait), [s]);
    assert_eq!(starved.due(&router.fresh_waits(), wait), Some(due + wait));
    // A keyframe went to it: nothing to wait for, and it is live for it.
    keyframe(&router, s);
    assert_eq!(frames(&sent(&a)).len(), 1);
    assert!(router.fresh_waits().is_empty(), "nothing to wake for");
    // Taken off and put on again, it waits anew.
    router.wear(1, false);
    assert!(router.fresh_waits().is_empty(), "not a headset taken off");
    router.wear(1, true);
    assert_eq!(router.fresh_waits().len(), 1);
    keyframe(&router, s);
    frame(&router, s, false);
    assert!(router.live(s));
    router.wear(1, false);
    assert!(!router.live(s), "not to a headset taken off");
}

/// A headset's request for a keyframe within 300 ms of the one before is not lost:
/// requests in the window count as one, asked for once the window is over, with the
/// next frame or the next tick, and only once.
#[test]
fn a_keyframe_asked_again_soon_comes_after_the_window() {
    let mut rig = Asking::new();
    let s = id(4);
    let _outbox = attach(&rig.router, 1, headset());
    rig.router.list(1, &BTreeSet::from([s]));
    rig.router.add_stream(s, Codec::H264, "test".into());
    keyframe(&rig.router, s);
    assert!(!rig.frame(s, false), "a stream that flows asks nothing");
    rig.keyframe_asked(s);
    rig.keyframe_asked(s);
    rig.keyframe_asked(s);
    assert!(!rig.frame(s, false), "not within the 300 ms");
    assert_eq!(rig.pending_keyframes(), 0);
    std::thread::sleep(HEADSET_KEYFRAMES + Duration::from_millis(20));
    assert!(rig.frame(s, false), "asked once the window is over");
    assert!(!rig.frame(s, false), "once for all three");
    assert_eq!(rig.pending_keyframes(), 0);

    // On a still screen no frame comes: the tick asks.
    rig.keyframe_asked(s);
    std::thread::sleep(HEADSET_KEYFRAMES + Duration::from_millis(20));
    rig.keyframe_asked(s);
    rig.keyframe_asked(s);
    assert_eq!(rig.pending_keyframes(), 0, "the window began again");
    std::thread::sleep(HEADSET_KEYFRAMES + Duration::from_millis(20));
    assert_eq!(rig.pending_keyframes(), 1);
    assert_eq!(rig.pending_keyframes(), 0, "only once");
    assert!(!rig.frame(s, false), "asked already");
}

/// A screen that went still after new pictures gets one keyframe, once for each still
/// moment; repeats of the picture and a keyframe that came anyway change nothing.
#[test]
fn a_still_screen_gets_one_keyframe() {
    let router = Router::new();
    let s = id(5);
    let _outbox = attach(&router, 1, headset());
    router.list(1, &BTreeSet::from([s]));
    router.add_stream(s, Codec::H264, "test".into());
    keyframe(&router, s);
    let still = Duration::from_millis(50);
    assert_eq!(
        router.still_keyframes(still, still / 5),
        0,
        "nothing new since the keyframe"
    );
    timed(&router, s, false, false);
    assert_eq!(router.still_keyframes(still, still / 5), 0, "not still yet");
    std::thread::sleep(still + Duration::from_millis(10));
    // The source's keepalive: the same picture, it is still still.
    timed(&router, s, false, true);
    assert_eq!(router.still_keyframes(still, still / 5), 1);
    assert_eq!(router.still_keyframes(still, still / 5), 0, "once");
    timed(&router, s, true, true);
    std::thread::sleep(still + Duration::from_millis(10));
    assert_eq!(
        router.still_keyframes(still, still / 5),
        0,
        "still since that keyframe"
    );
    // It moved again, and a keyframe came anyway before it went still: none asked.
    timed(&router, s, false, false);
    timed(&router, s, true, false);
    std::thread::sleep(still + Duration::from_millis(10));
    assert_eq!(router.still_keyframes(still, still / 5), 0);
    // It moved again: one more once still.
    timed(&router, s, false, false);
    std::thread::sleep(still + Duration::from_millis(10));
    assert_eq!(router.still_keyframes(still, still / 5), 1);
}

/// A frame of `bytes` (`repeat`: the picture before, sent again).
fn sized(router: &Router, id: ScreenId, keyframe: bool, repeat: bool, bytes: usize) {
    router.on_event(
        id,
        EncoderEvent::Frame {
            pts_us: 0,
            keyframe,
            data: vec![0; bytes],
            timing: Some(FrameTiming {
                encode_us: 1000,
                repeat,
            }),
        },
    );
}

/// What stream `id` counted since the last report.
fn counted(router: &Router, id: ScreenId) -> StreamStats {
    let stream = router.sender(id).unwrap();
    stream.slot.lock().tally.take(Instant::now())
}

/// At 30 Mbit/s a frame's budget is 62.5 KB: 300 KB is a big change, 8 KB typing.
const BIG: usize = 300_000;
const TYPED: usize = 8_000;

/// The times of the tick, a tenth of the real ones (3 s, 0.7 s).
const STILL: Duration = Duration::from_millis(300);
const EARLY: Duration = Duration::from_millis(70);

/// After a big change the still picture is sharpened early: one keyframe once it is
/// still for the shorter time, counted, and nothing more in that pause; the next
/// small change waits the usual time again.
#[test]
fn a_big_change_is_sharpened_early_once() {
    assert!(big_frame(BIG, 30_000) && !big_frame(TYPED, 30_000));
    assert!(!big_frame(BIG, 0), "not before the bitrate is known");
    let router = Router::new();
    let s = id(5);
    let _outbox = attach(&router, 1, headset());
    router.list(1, &BTreeSet::from([s]));
    router.add_stream(s, Codec::H264, "test".into());
    keyframe(&router, s);
    sized(&router, s, false, false, BIG);
    assert_eq!(router.still_keyframes(STILL, EARLY), 0, "not still yet");
    std::thread::sleep(EARLY + Duration::from_millis(10));
    // A keepalive of the source: the same picture.
    sized(&router, s, false, true, 100);
    assert_eq!(router.still_keyframes(STILL, EARLY), 1, "sharpened early");
    std::thread::sleep(STILL);
    assert_eq!(router.still_keyframes(STILL, EARLY), 0, "once a pause");
    let stats = counted(&router, s);
    assert_eq!(stats.sharpened, 1);
    assert!(
        stats
            .summary()
            .contains("keyframes 1 (1 to sharpen a still picture)"),
        "{}",
        stats.summary()
    );
    // The keyframe asked for came; then a small change: the usual time.
    sized(&router, s, true, true, BIG);
    sized(&router, s, false, false, TYPED);
    std::thread::sleep(EARLY + Duration::from_millis(10));
    assert_eq!(router.still_keyframes(STILL, EARLY), 0, "small: not early");
    std::thread::sleep(STILL);
    assert_eq!(router.still_keyframes(STILL, EARLY), 1);
    assert_eq!(counted(&router, s).sharpened, 0, "the usual one");
    // A big keyframe (a headset asked for one) is sharp: nothing to sharpen.
    sized(&router, s, true, false, BIG);
    sized(&router, s, false, false, TYPED);
    std::thread::sleep(EARLY + Duration::from_millis(10));
    assert_eq!(router.still_keyframes(STILL, EARLY), 0);
}

/// An encoder whose keyframe is no sharper than a big frame (VA-API's faster preset)
/// gets the usual keyframe of a still screen after a big change, not an early one;
/// switched to one that sharpens, the next big change is sharpened early.
#[test]
fn only_an_encoder_that_sharpens_is_asked_early() {
    let router = Router::new();
    let s = id(5);
    let _outbox = attach(&router, 1, headset());
    router.list(1, &BTreeSet::from([s]));
    router.add_stream(s, Codec::H265, "test".into());
    keyframe(&router, s);
    router.set_tuning(s, 30_000, false, false);
    sized(&router, s, false, false, BIG);
    std::thread::sleep(EARLY + Duration::from_millis(10));
    assert_eq!(router.still_keyframes(STILL, EARLY), 0, "not early");
    std::thread::sleep(STILL);
    assert_eq!(router.still_keyframes(STILL, EARLY), 1, "the usual one");
    assert_eq!(counted(&router, s).sharpened, 0);
    sized(&router, s, true, true, BIG);
    router.set_tuning(s, 30_000, true, false);
    sized(&router, s, false, false, BIG);
    std::thread::sleep(EARLY + Duration::from_millis(10));
    assert_eq!(router.still_keyframes(STILL, EARLY), 1, "early");
    // A big change, then the encoder no longer sharpens: nothing early.
    sized(&router, s, true, true, BIG);
    sized(&router, s, false, false, BIG);
    router.set_tuning(s, 30_000, false, false);
    std::thread::sleep(EARLY + Duration::from_millis(10));
    assert_eq!(router.still_keyframes(STILL, EARLY), 0);
}

/// The control loop wakes when a keyframe of a still screen is due (`still_due`), so
/// the one that sharpens a coarse picture is asked for at its time, not at the next
/// housekeeping, which comes every 500 ms.
#[test]
fn a_coarse_picture_is_sharpened_on_time() {
    let router = Router::new();
    let s = id(5);
    let _outbox = attach(&router, 1, headset());
    router.list(1, &BTreeSet::from([s]));
    router.add_stream(s, Codec::H265, "test".into());
    keyframe(&router, s);
    assert_eq!(router.still_due(STILL, EARLY), None, "settled");
    let before = Instant::now();
    sized(&router, s, false, false, BIG);
    let after = Instant::now();
    let due = router.still_due(STILL, EARLY).expect("due");
    assert!(
        due >= before + EARLY && due <= after + EARLY,
        "{:?}",
        due - before
    );
    // A keepalive changes nothing; the loop sleeps until then.
    sized(&router, s, false, true, 100);
    assert_eq!(router.still_due(STILL, EARLY), Some(due));
    std::thread::sleep(due.saturating_duration_since(Instant::now()));
    assert_eq!(router.still_keyframes(STILL, EARLY), 1);
    let took = before.elapsed();
    assert!(
        took < EARLY + Duration::from_millis(40),
        "asked {took:?} after"
    );
    assert_eq!(router.still_due(STILL, EARLY), None, "once");
    // A small change: due after the usual time.
    sized(&router, s, true, true, BIG);
    let before = Instant::now();
    sized(&router, s, false, false, TYPED);
    let due = router.still_due(STILL, EARLY).expect("due");
    assert!(due >= before + STILL && due <= Instant::now() + STILL);
}

/// Typing with pauses makes no keyframe in the pauses, only the usual one once it
/// stops; after a big change, one in the first pause and none in the others.
#[test]
fn typing_with_pauses_makes_no_extra_keyframes() {
    let router = Router::new();
    let s = id(6);
    let _outbox = attach(&router, 1, headset());
    router.list(1, &BTreeSet::from([s]));
    router.add_stream(s, Codec::H264, "test".into());
    keyframe(&router, s);
    counted(&router, s);
    let pause = EARLY + Duration::from_millis(30);
    let mut asked = 0;
    for _ in 0..4 {
        for _ in 0..3 {
            sized(&router, s, false, false, TYPED);
        }
        std::thread::sleep(pause);
        asked += router.still_keyframes(STILL, EARLY);
    }
    assert_eq!(asked, 0, "none in the pauses");
    std::thread::sleep(STILL);
    assert_eq!(router.still_keyframes(STILL, EARLY), 1, "the usual one");
    sized(&router, s, true, true, BIG);
    // A new file, then typing in it.
    sized(&router, s, false, false, BIG);
    let mut asked = Vec::new();
    for _ in 0..4 {
        std::thread::sleep(pause);
        let n = router.still_keyframes(STILL, EARLY);
        if n > 0 {
            // The keyframe asked for comes with the next frame.
            sized(&router, s, true, false, BIG);
        }
        asked.push(n);
        sized(&router, s, false, false, TYPED);
    }
    assert_eq!(asked, [1, 0, 0, 0], "sharpened in the first pause only");
    let stats = counted(&router, s);
    assert_eq!(stats.sharpened, 1);
}

/// A keyframe the router itself needs for a headset (one put on again, one that just
/// came) within 300 ms of the one asked before is not lost when the screen then
/// stands still: it waits, and the tick asks for it once the 300 ms are over.
#[test]
fn a_keyframe_the_router_needs_soon_after_another_is_not_lost() {
    let mut rig = Asking::new();
    let s = id(7);
    let _first = attach(&rig.router, 1, headset());
    rig.router.list(1, &BTreeSet::from([s]));
    rig.router.add_stream(s, Codec::H264, "test".into());
    keyframe(&rig.router, s);
    // Taken off and put on again: the next frame asks for a keyframe for it.
    rig.router.wear(1, false);
    rig.frame(s, false);
    rig.router.wear(1, true);
    assert!(rig.frame(s, false), "asked at once");
    // Another headset comes within the 300 ms, and the screen goes still after one
    // more frame: that frame may not ask, the keyframe waits for the window.
    let _second = attach(&rig.router, 2, headset());
    rig.router.list(2, &BTreeSet::from([s]));
    assert!(!rig.frame(s, false), "not within the 300 ms");
    assert_eq!(rig.pending_keyframes(), 0, "not yet");
    std::thread::sleep(KEYFRAME_EVERY + Duration::from_millis(20));
    assert_eq!(rig.pending_keyframes(), 1, "asked once the window is over");
    assert_eq!(rig.pending_keyframes(), 0, "only once");
    // The keyframe answers it: nothing waits any more.
    rig.frame(s, true);
    std::thread::sleep(KEYFRAME_EVERY + Duration::from_millis(20));
    assert_eq!(rig.pending_keyframes(), 0);
}

/// A headset that waits for a keyframe is taken off, the control loop forgets that
/// it waits, and it is put on again before a frame comes: the next frame it skips
/// says again that it waits, and the keyframe is asked for.
#[test]
fn a_headset_put_on_again_while_it_waited_is_told_again() {
    let mut rig = Asking::new();
    let s = id(9);
    let _outbox = attach(&rig.router, 1, headset());
    rig.router.list(1, &BTreeSet::from([s]));
    rig.router.add_stream(s, Codec::H264, "test".into());
    keyframe(&rig.router, s);
    rig.router.lose_frames(1, s);
    assert!(rig.frame(s, false), "asked at once");
    // Off the head: the loop's next look finds it waiting no more.
    rig.router.wear(1, false);
    std::thread::sleep(KEYFRAME_EVERY + Duration::from_millis(20));
    assert_eq!(rig.pending_keyframes(), 0, "nobody waits");
    // On again, and frames come: it waits, and says so.
    rig.router.wear(1, true);
    assert!(rig.frame(s, false), "asked again");
}

/// A keyframe that goes out answers a request that waited for the window.
#[test]
fn a_keyframe_going_out_answers_a_waiting_request() {
    let mut rig = Asking::new();
    let s = id(6);
    let _outbox = attach(&rig.router, 1, headset());
    rig.router.list(1, &BTreeSet::from([s]));
    rig.router.add_stream(s, Codec::H264, "test".into());
    keyframe(&rig.router, s);
    rig.keyframe_asked(s);
    rig.keyframe_asked(s);
    rig.frame(s, true);
    std::thread::sleep(HEADSET_KEYFRAMES + Duration::from_millis(20));
    assert_eq!(rig.pending_keyframes(), 0, "answered by the keyframe");
    assert!(!rig.frame(s, false));
}

/// Sound stops going out after 200 ms of silence, and comes again with the first
/// slice that is not silent.
#[test]
fn silence_stops_after_200_ms_and_sound_comes_at_once() {
    let router = Router::new();
    let outbox = attach(&router, 1, headset());
    let audio = |outbox: &Outbox| {
        sent(outbox)
            .iter()
            .filter(|m| matches!(m, HostMsg::Audio { .. }))
            .count()
    };
    let silence = vec![0u8; 1920];
    let mut sound = vec![0u8; 1920];
    sound[1919] = 1;
    for _ in 0..5 {
        router.send_audio(sound.clone());
    }
    assert_eq!(audio(&outbox), 5);
    // The outbox keeps 8 slices at most: read as they come.
    let mut got = 0;
    for _ in 0..50 {
        router.send_audio(silence.clone());
        got += audio(&outbox);
    }
    assert_eq!(got, 20, "200 ms of silence, then nothing");
    router.send_audio(sound.clone());
    assert_eq!(
        audio(&outbox),
        3,
        "sound again at once, after 20 ms of silence"
    );
    router.send_audio(silence);
    assert_eq!(audio(&outbox), 1, "silence after sound goes on for a while");
}

/// Each slice says its number and its first sample's, counted for each headset from
/// its session's start: on through silence held back (a jump in `at` with `seq` in a
/// row), the silence that primes the player at the place of the slices held back
/// last, a slice longer than 100 ms in pieces, half a sample left out.
#[test]
fn sound_slices_say_their_number_and_time() {
    let router = Router::new();
    let first = attach(&router, 1, headset());
    let audio = |outbox: &Outbox| -> Vec<(u32, u64, usize)> {
        sent(outbox)
            .into_iter()
            .filter_map(|m| match m {
                HostMsg::Audio { seq, at, pcm } => Some((seq, at, pcm.len())),
                _ => None,
            })
            .collect()
    };
    let mut sound = vec![0u8; 1920];
    sound[0] = 1;
    router.send_audio(sound.clone());
    assert_eq!(audio(&first), [(0, 0, 1920)]);
    // A second headset comes: its clock starts there.
    let second = attach(&router, 2, headset());
    router.send_audio(sound.clone());
    assert_eq!(audio(&first), [(1, 480, 1920)]);
    assert_eq!(audio(&second), [(0, 0, 1920)]);
    // 30 slices of silence: 20 go, 10 are held back.
    for _ in 0..30 {
        router.send_audio(vec![0; 1920]);
        let _ = (sent(&first), sent(&second));
    }
    router.send_audio(sound.clone());
    // Two of the held slices prime the player, at their own places, then the sound.
    assert_eq!(
        audio(&first),
        [
            (22, 30 * 480, 1920),
            (23, 31 * 480, 1920),
            (24, 32 * 480, 1920)
        ]
    );
    assert_eq!(
        audio(&second),
        [
            (21, 29 * 480, 1920),
            (22, 30 * 480, 1920),
            (23, 31 * 480, 1920)
        ]
    );
    // 150 ms at once, and a half sample: two pieces of whole samples.
    router.send_audio(vec![1u8; 14_400 * 2 + 3]);
    assert_eq!(
        audio(&first),
        [(25, 33 * 480, MAX_SOUND_PIECE), (26, 33 * 480 + 4800, 9600)]
    );
    // Half a sample alone is nothing.
    router.send_audio(vec![1, 2, 3]);
    assert!(audio(&first).is_empty());
    // One slice held back: one slice primes, at its place, never a time twice.
    let at = 33 * 480 + 4800 + 2400;
    for _ in 0..21 {
        router.send_audio(vec![0; 1920]);
        let _ = (sent(&first), sent(&second));
    }
    router.send_audio(sound);
    assert_eq!(
        audio(&first),
        [(47, at + 20 * 480, 1920), (48, at + 21 * 480, 1920)]
    );
}

/// A headset that draws the pointer itself.
fn drawing() -> state::HeadsetCaps {
    state::HeadsetCaps {
        features: vec![state::caps::headset::CURSOR],
        ..headset()
    }
}

fn look(grey: u8) -> CursorEvent {
    CursorEvent::Shape(crate::platform::CursorImage {
        w: 2,
        h: 2,
        hot_x: 0,
        hot_y: 0,
        rgba: vec![grey; 16],
    })
}

/// The pointer moved to `x`, `y` of `output`, whose picture is 64x32 on the desktop.
fn moved(output: &str, x: i32, y: i32) -> CursorEvent {
    CursorEvent::Moved {
        output: OutputKey::new(output),
        x,
        y,
        size: (64, 32),
    }
}

/// The pointer's messages among what `outbox` sent: the looks' numbers, and the places.
fn pointer(outbox: &Outbox) -> (Vec<u32>, Vec<At>) {
    pointer_in(&sent(outbox))
}

/// The pointer's messages among `msgs`: the looks' numbers, and the places.
fn pointer_in(msgs: &[HostMsg]) -> (Vec<u32>, Vec<At>) {
    let (mut looks, mut places) = (Vec::new(), Vec::new());
    for m in msgs {
        match *m {
            HostMsg::CursorShape { shape, .. } => looks.push(shape),
            HostMsg::CursorAt {
                display,
                u,
                v,
                shape,
            } => places.push(At {
                display,
                u,
                v,
                shape,
            }),
            _ => {}
        }
    }
    (looks, places)
}

/// While the pointer is apart from the pictures (the control loop decides it before a
/// headset gets its route and after one lost it, see `Displays::cursor_follow`), each
/// headset hears its look once and its place across the picture of a display it was
/// told of; back into the pictures (a headset that does not draw it came), every one
/// told where it was hears it is nowhere.
#[test]
fn the_pointer_goes_to_headsets_that_all_draw_it() {
    let router = Router::new();
    let s = id(1);
    router.add_stream(s, Codec::H264, "Prostir-1".into());
    router
        .cursor()
        .set_output(s, OutputKey::new("Fake-1"), false);
    size(&router, s);
    router.cursor().set_apart(true);
    let first = attach(&router, 1, drawing());
    router.list(1, &BTreeSet::from([s]));
    sent(&first);
    router.cursor().event(look(1));
    router.cursor().event(moved("Fake-1", 63, 0));
    let (looks, places) = pointer(&first);
    let shape = looks[0];
    assert_eq!(looks.len(), 1);
    // The newest place only: the look first came with a place of none.
    assert_eq!(
        places,
        [At {
            display: Some(s.wire()),
            u: 65535,
            v: 0,
            shape
        }]
    );
    // The same again: nothing; on an output not streamed: nowhere, the same look.
    router.cursor().event(moved("Fake-1", 63, 0));
    router.cursor().event(look(1));
    assert_eq!(pointer(&first), (vec![], vec![]));
    router.cursor().event(moved("eDP-1", 5, 5));
    assert_eq!(
        pointer(&first).1,
        [At {
            shape,
            ..At::NOWHERE
        }]
    );
    router.cursor().event(CursorEvent::Hidden);
    assert_eq!(pointer(&first).1, [At::NOWHERE]);

    // A second headset that draws it gets the look and the place it has now.
    router.cursor().event(look(2));
    router.cursor().event(moved("Fake-1", 0, 31));
    sent(&first);
    let second = attach(&router, 2, drawing());
    router.list(2, &BTreeSet::from([s]));
    let (looks, places) = pointer(&second);
    assert_eq!(looks.len(), 1);
    assert_eq!(
        places.last(),
        Some(&At {
            display: Some(s.wire()),
            u: 0,
            v: 65535,
            shape: looks[0]
        })
    );
    // One that does not: into the pictures, both told it is nowhere, then nothing.
    router.cursor().set_apart(false);
    let old = attach(&router, 3, headset());
    assert_eq!(pointer(&first), (vec![], vec![At::NOWHERE]));
    assert_eq!(pointer(&second), (vec![], vec![At::NOWHERE]));
    router.cursor().event(moved("Fake-1", 9, 9));
    assert_eq!(pointer(&first), (vec![], vec![]));
    assert_eq!(pointer(&old), (vec![], vec![]));
    // It leaves: apart again; what the desktop says next goes out, no look again.
    router.close(3);
    router.cursor().set_apart(true);
    router.cursor().event(moved("Fake-1", 0, 0));
    let (looks, places) = pointer(&first);
    assert!(looks.is_empty());
    assert_eq!(places.last().map(|a| (a.u, a.v)), Some((0, 0)));
    // The stream stops: the pointer on it is nowhere.
    router.remove_stream(s);
    assert_eq!(pointer(&first).1.last().map(|a| a.display), Some(None));
}

/// Nothing of the pointer goes until the control loop says it goes apart from the
/// pictures; a headset off the head is sent nothing, and hears where the pointer is
/// once put on again.
#[test]
fn the_pointer_goes_only_when_apart_and_the_headset_is_worn() {
    let router = Router::new();
    let s = id(1);
    router.add_stream(s, Codec::H264, "Prostir-1".into());
    router
        .cursor()
        .set_output(s, OutputKey::new("Fake-1"), false);
    size(&router, s);
    let first = attach(&router, 1, drawing());
    router.list(1, &BTreeSet::from([s]));
    assert!(!router.cursor().apart(), "not said yet");
    router.cursor().event(look(1));
    router.cursor().event(moved("Fake-1", 1, 1));
    assert_eq!(pointer(&first), (vec![], vec![]));
    router.cursor().set_apart(true);
    router.close(1);
    assert!(
        router.cursor().apart(),
        "kept: the router decides none of it"
    );
    let first = attach(&router, 1, drawing());
    router.list(1, &BTreeSet::from([s]));
    sent(&first);
    // Off the head: nothing; on again: where it is now.
    router.wear(1, false);
    router.cursor().event(moved("Fake-1", 2, 2));
    assert_eq!(pointer(&first), (vec![], vec![]));
    router.wear(1, true);
    let (_, places) = pointer(&first);
    assert_eq!(places.last().map(|a| a.display), Some(Some(s.wire())));
}

/// On a window panel (its frames keep the pointer) the pointer is on none of the
/// displays; over a picture scaled down to stream, its look goes scaled with it.
#[test]
fn a_panel_keeps_the_pointer_and_a_scaled_picture_scales_it() {
    let router = Router::new();
    router.cursor().set_apart(true);
    let (panel, big) = (id(1), id(2));
    router.add_stream(panel, Codec::H264, "Prostir-1".into());
    router
        .cursor()
        .set_output(panel, OutputKey::new("Panel-1"), true);
    size(&router, panel);
    router.add_stream(big, Codec::H264, "Prostir-2".into());
    router
        .cursor()
        .set_output(big, OutputKey::new("Big-2"), false);
    size(&router, big);
    let first = attach(&router, 1, drawing());
    router.list(1, &BTreeSet::from([panel, big]));
    sent(&first);
    router.cursor().event(look(1));
    router.cursor().event(moved("Panel-1", 3, 3));
    assert_eq!(pointer(&first).1.last().map(|a| a.display), Some(None));
    // The 64x32 stream of a picture of 128x64: the 2x2 look goes as 1x1.
    router.cursor().event(CursorEvent::Moved {
        output: OutputKey::new("Big-2"),
        x: 127,
        y: 0,
        size: (128, 64),
    });
    let sizes: Vec<(u16, u16)> = sent(&first)
        .into_iter()
        .filter_map(|m| match m {
            HostMsg::CursorShape { w, h, .. } => Some((w, h)),
            _ => None,
        })
        .collect();
    assert_eq!(sizes, [(1, 1)]);
}

/// The desktop reconnected while the pointer is apart: the worker forgets the pointer
/// and removes every stream, and the new desktop's outputs come as new streams, their
/// names given anew. The headset hears the streams end and the pointer nowhere; nothing
/// of the old desktop is kept (a display it does not bring back, a late size of an old
/// encoder), so the pointer goes onto a new stream only once the new desktop said where
/// it is and the new encoder its size, and its look, which the headset has, does not go
/// again.
#[test]
fn a_desktop_that_reconnected_tells_the_pointer_anew() {
    let router = Router::new();
    router.cursor().set_apart(true);
    let (s, r, t) = (id(1), id(2), id(3));
    router.add_stream(s, Codec::H264, "Prostir-1".into());
    router
        .cursor()
        .set_output(s, OutputKey::new("Fake-1"), false);
    size(&router, s);
    let old = router.add_stream(r, Codec::H264, "Prostir-2".into());
    router
        .cursor()
        .set_output(r, OutputKey::new("Fake-2"), false);
    let first = attach(&router, 1, drawing());
    router.list(1, &BTreeSet::from([s, r]));
    frame(&router, s, true);
    router.cursor().event(look(1));
    router.cursor().event(moved("Fake-1", 63, 0));
    let (looks, places) = pointer(&first);
    let shape = looks[0];
    assert_eq!(places.last().map(|a| a.display), Some(Some(s.wire())));

    // The old desktop goes.
    router.cursor().forget();
    router.remove_stream(s);
    router.remove_stream(r);
    let msgs = sent(&first);
    assert!(
        msgs.iter()
            .any(|m| matches!(m, HostMsg::StreamEnd { id, .. } if *id == s.wire())),
        "{msgs:?}"
    );
    assert_eq!(
        pointer_in(&msgs),
        (vec![], vec![At::NOWHERE]),
        "forgotten, and its streams gone"
    );

    // The new desktop: display `r` again on another output by a new encoder, a new
    // display `t` on the output `s` had; `s` is not back. The old encoder of `r` says
    // its size late: nothing of it counts.
    let new = router.add_stream(r, Codec::H264, "Prostir-2".into());
    router
        .cursor()
        .set_output(r, OutputKey::new("Fake-3"), false);
    router.add_stream(t, Codec::H264, "Prostir-3".into());
    router
        .cursor()
        .set_output(t, OutputKey::new("Fake-1"), false);
    router.list(1, &BTreeSet::from([r, t]));
    let size_event = || EncoderEvent::Size {
        width: 64,
        height: 32,
        kbps: 30_000,
        sharpens: true,
    };
    assert!(!router.stream_event(&old, size_event()));
    router.cursor().event(look(1));
    let (looks, places) = pointer(&first);
    assert!(looks.is_empty(), "the headset has the look");
    assert_eq!(
        places,
        [At {
            shape,
            ..At::NOWHERE
        }]
    );
    router.cursor().event(moved("Fake-3", 0, 0));
    assert_eq!(
        pointer(&first),
        (vec![], vec![]),
        "on no display before the new encoder's size"
    );
    router.stream_event(&new, size_event());
    let (_, places) = pointer(&first);
    assert_eq!(places.last().map(|a| a.display), Some(Some(r.wire())));
    // Onto the new display on the old one's output.
    router.cursor().event(moved("Fake-1", 0, 0));
    size(&router, t);
    frame(&router, t, true);
    let msgs = sent(&first);
    assert!(
        msgs.iter()
            .any(|m| matches!(m, HostMsg::StreamStart { id, .. } if *id == t.wire())),
        "{msgs:?}"
    );
    assert_eq!(
        pointer_in(&msgs),
        (
            vec![],
            vec![At {
                display: Some(t.wire()),
                u: 0,
                v: 0,
                shape
            }]
        )
    );
}

/// The pointer waits for no encoder and not for the router: while the router's lock
/// and a stream's are held (the control loop handing a new table, an encoder in the
/// middle of a frame), a move still reaches the headset.
#[test]
fn the_pointer_waits_neither_for_a_stream_nor_for_the_router() {
    let router = Router::new();
    router.cursor().set_apart(true);
    let s = id(1);
    router.add_stream(s, Codec::H264, "Prostir-1".into());
    router
        .cursor()
        .set_output(s, OutputKey::new("Fake-1"), false);
    size(&router, s);
    let first = attach(&router, 1, drawing());
    router.list(1, &BTreeSet::from([s]));
    router.cursor().event(look(1));
    sent(&first);
    let tx = router.sender(s).expect("stream s");
    let (done, told) = std::sync::mpsc::channel();
    // In the order of the locks: the router's, then a stream's.
    let registry = router.inner.lock();
    let held = tx.slot.lock();
    let came = std::thread::scope(|scope| {
        scope.spawn(|| {
            router.cursor().event(moved("Fake-1", 63, 0));
            let _ = done.send(());
        });
        let came = told.recv_timeout(Duration::from_secs(10));
        drop(held);
        drop(registry);
        came
    });
    assert!(
        came.is_ok(),
        "the pointer waited for the router's lock or a stream's"
    );
    assert_eq!(
        pointer(&first).1.last().map(|a| (a.display, a.u)),
        Some((Some(s.wire()), 65535))
    );
}

/// What stream `id`'s encoder made, as the counts of `router` say it now.
fn made(router: &Router, id: ScreenId) -> Made {
    router
        .take_counts(Instant::now())
        .streams
        .into_iter()
        .find(|m| m.id == id)
        .unwrap()
}

/// The counts say what each encoder made and each headset got since they were last
/// taken, and start anew once taken.
#[test]
fn the_counts_are_taken_and_start_anew() {
    let router = Router::new();
    let s = id(3);
    let outbox = attach(&router, 1, headset());
    router.list(1, &BTreeSet::from([s]));
    router.add_stream(s, Codec::H264, "test".into());
    keyframe(&router, s);
    frame(&router, s, false);
    router.lose_frames(1, s);
    frame(&router, s, false);
    assert_eq!(frames(&sent(&outbox)).len(), 2);
    let counts = router.take_counts(Instant::now());
    let [made] = &counts.streams[..] else {
        panic!("{counts:?}")
    };
    assert_eq!((made.id, made.name.as_str()), (s, "test"));
    assert_eq!(Some(made.started), router.stream_started(s));
    assert_eq!((made.stats.frames, made.stats.keyframes), (3, 1));
    let [delivered] = &counts.sessions[..] else {
        panic!("{counts:?}")
    };
    assert_eq!(delivered.session, 1);
    assert_eq!(delivered.streams.len(), 1);
    assert_eq!(
        delivered.streams[0].skipped, 1,
        "one skipped waiting for a keyframe"
    );
    let again = router.take_counts(Instant::now());
    assert_eq!(
        (
            again.streams[0].stats.frames,
            again.streams[0].stats.keyframes
        ),
        (0, 0)
    );
    assert_eq!(again.sessions[0].streams[0].skipped, 0);
    // A stream gone is not counted.
    router.remove_stream(s);
    assert!(router.take_counts(Instant::now()).streams.is_empty());
    assert_eq!(router.stream_started(s), None);
}

/// Each new gate and each new tuning of a stream's encoder is counted, so the report
/// counts whether it falls behind from then; another encoder starts the count anew.
#[test]
fn every_tuning_of_an_encoder_is_counted() {
    let router = Router::new();
    let s = id(4);
    router.add_stream(s, Codec::H264, "test".into());
    let first = made(&router, s);
    router.set_gate(s, Arc::new(Gate::default()));
    assert_eq!(made(&router, s).tunings, first.tunings + 1, "a new gate");
    router.set_tuning(s, 30_000, true, false);
    let tuned = made(&router, s);
    assert_eq!(tuned.tunings, first.tunings + 2, "a new tuning");
    assert!(tuned.sharpens && !tuned.slowed);
    assert_eq!(tuned.started, first.started, "the same encoder");
    router.add_stream(s, Codec::H264, "test".into());
    assert_ne!(made(&router, s).started, first.started, "another encoder");
}

/// An encoder is moved to the faster preset only while it is still the stream's: one
/// that started the stream over since is left as it is.
#[test]
fn an_encoder_started_over_is_not_slowed_for_the_one_before() {
    let router = Router::new();
    let s = id(5);
    router.add_stream(s, Codec::H265, "test".into());
    let old = router.stream_started(s).unwrap();
    std::thread::sleep(Duration::from_millis(2));
    router.add_stream(s, Codec::H265, "test".into());
    router.set_tuning(s, 30_000, true, false);
    let now = router.stream_started(s).unwrap();
    assert_ne!(old, now);
    assert!(!router.slow_down(s, old), "not the stream's encoder");
    assert!(!router.mark_slowed(s, old));
    assert!(!router.slowed(s), "left as it is");
    assert!(made(&router, s).sharpens);
    // Its own encoder is marked once it went to the faster preset (asking it needs a
    // running encoder: without one, nothing happens).
    assert!(!router.slow_down(s, now), "no encoder runs");
    assert!(!router.slowed(s));
    assert!(router.mark_slowed(s, now));
    assert!(router.slowed(s));
    assert!(!made(&router, s).sharpens);
}

/// A frame as an encoder hands it to its stream's sender.
fn frame_of(keyframe: bool) -> EncoderEvent {
    EncoderEvent::Frame {
        pts_us: 0,
        keyframe,
        data: vec![0],
        timing: None,
    }
}

/// Two encoders never wait for each other: while one stream's lock is held (here by
/// the test, as its encoder would hold it in the middle of a frame), the other stream's
/// frames still reach a headset both go to. Were the two to share a lock, the frame
/// would wait for it and never come while it is held.
#[test]
fn two_encoders_never_wait_for_each_other() {
    let router = Router::new();
    let (a, b) = (id(5), id(6));
    let outbox = attach(&router, 41, headset());
    router.list(41, &BTreeSet::from([a, b]));
    router.add_stream(a, Codec::H264, "a".into());
    let b_tx = router.add_stream(b, Codec::H264, "b".into());
    size(&router, a);
    size(&router, b);
    let a_tx = router.sender(a).expect("stream a");
    let held = a_tx.slot.lock();
    let (done, delivered) = std::sync::mpsc::channel();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            // As b's encoder does: its sender, no lock of the router's.
            router.stream_event(&b_tx, frame_of(true));
            let _ = done.send(());
        });
        let came = delivered.recv_timeout(Duration::from_secs(10));
        // Let go before the thread is waited for, whatever came.
        drop(held);
        assert!(came.is_ok(), "b's frame waited for a's lock");
    });
    let msgs = sent(&outbox);
    assert!(
        msgs.iter()
            .any(|m| matches!(m, HostMsg::StreamStart { id, .. } if *id == b.wire())),
        "{msgs:?}"
    );
    assert_eq!(frames(&msgs).len(), 1);
    // And a still delivers once its lock is let go.
    frame(&router, a, true);
    assert_eq!(frames(&sent(&outbox)).len(), 1);
}

/// An encoder replaced by another, or whose stream ended, sends nothing more: a frame
/// it still had on its way (its thread was in the middle of one) is dropped, and
/// starts nothing again for a headset.
#[test]
fn a_retired_encoder_sends_nothing() {
    let router = Router::new();
    let s = id(7);
    let outbox = attach(&router, 41, headset());
    router.list(41, &BTreeSet::from([s]));
    let old = router.add_stream(s, Codec::H264, "test".into());
    keyframe(&router, s);
    assert_eq!(frames(&sent(&outbox)).len(), 1);
    // Another encoder of the stream: the old one's late frame goes nowhere.
    let new = router.add_stream(s, Codec::H264, "test".into());
    assert!(!router.stream_event(&old, frame_of(true)));
    assert!(sent(&outbox).is_empty(), "the old encoder's frame went out");
    router.stream_event(
        &new,
        EncoderEvent::Size {
            width: 64,
            height: 32,
            kbps: 30_000,
            sharpens: true,
        },
    );
    router.stream_event(&new, frame_of(true));
    assert_eq!(frames(&sent(&outbox)).len(), 1);
    // The stream ends: a late frame of its encoder does not start it again.
    router.remove_stream(s);
    assert!(matches!(sent(&outbox)[..], [HostMsg::StreamEnd { .. }]));
    assert!(!router.stream_event(&new, frame_of(true)));
    assert!(
        sent(&outbox).is_empty(),
        "a stream that ended started again"
    );
}

/// Runs `f` on another thread while `outbox`'s lock is held by a third (as its writer
/// or its reader would hold it), and says whether `f` ended while it was: were `f` to
/// wait for that lock, it would not end until the lock is let go.
fn ends_while_held(outbox: &Outbox, f: impl FnOnce() + Send) -> bool {
    let (locked, is_locked) = std::sync::mpsc::channel();
    let (release, released) = std::sync::mpsc::channel::<()>();
    let (done, ended) = std::sync::mpsc::channel();
    std::thread::scope(|scope| {
        scope.spawn(move || {
            outbox.deliveries(|_| {
                let _ = locked.send(());
                let _ = released.recv();
            });
        });
        is_locked.recv().expect("the outbox's lock is held");
        scope.spawn(move || {
            f();
            let _ = done.send(());
        });
        let came = ended.recv_timeout(Duration::from_secs(10)).is_ok();
        // Let go whatever came, so both threads end.
        let _ = release.send(());
        came
    })
}

/// A headset taken off has the stream marked once as waiting for a fresh picture;
/// after that the stream's frames do not touch its outbox, so while that outbox's lock
/// is held (its writer busy, say) another headset still gets them at once.
#[test]
fn a_headset_taken_off_does_not_hold_up_the_stream() {
    let router = Router::new();
    let s = id(5);
    let on = attach(&router, 41, headset());
    let off = attach(&router, 42, headset());
    for session in [41, 42] {
        router.list(session, &BTreeSet::from([s]));
    }
    let tx = router.add_stream(s, Codec::H264, "test".into());
    keyframe(&router, s);
    assert_eq!(frames(&sent(&on)).len(), 1);
    assert_eq!(frames(&sent(&off)).len(), 1);
    router.wear(42, false);
    // The first frame after: marked there.
    router.stream_event(&tx, frame_of(false));
    assert_eq!(frames(&sent(&on)).len(), 1);
    assert!(ends_while_held(&off, || {
        router.stream_event(&tx, frame_of(false));
    }));
    assert_eq!(frames(&sent(&on)).len(), 1);
    assert!(sent(&off).is_empty());
    // Put on again, it waits for a keyframe, and the stream takes its outbox again.
    router.wear(42, true);
    router.stream_event(&tx, frame_of(false));
    assert!(
        frames(&sent(&off)).is_empty(),
        "a frame before the keyframe"
    );
    assert_eq!(frames(&sent(&on)).len(), 1);
    router.stream_event(&tx, frame_of(true));
    assert_eq!(frames(&sent(&off)).len(), 1);
    assert_eq!(frames(&sent(&on)).len(), 1);
}

/// A headset too small for a stream gets nothing of it, and the stream's frames do not
/// touch its outbox: while its lock is held, another headset gets them at once.
#[test]
fn a_headset_too_small_does_not_hold_up_the_stream() {
    let router = Router::new();
    let s = id(5);
    let fits = attach(&router, 41, headset());
    let small = attach(&router, 42, small());
    for session in [41, 42] {
        router.list(session, &BTreeSet::from([s]));
    }
    let tx = router.add_stream(s, Codec::H264, "test".into());
    size(&router, s);
    let _ = sent(&small);
    assert!(ends_while_held(&small, || {
        router.stream_event(&tx, frame_of(true));
    }));
    assert_eq!(frames(&sent(&fits)).len(), 1);
    assert!(frames(&sent(&small)).is_empty());
}

/// As [`two_encoders_never_wait_for_each_other`], with the router's own lock held as
/// well (the control loop or the pointer's thread in the middle of something): a frame
/// takes neither.
#[test]
fn a_frame_waits_neither_for_another_stream_nor_for_the_router() {
    let router = Router::new();
    let (a, b) = (id(5), id(6));
    let outbox = attach(&router, 41, headset());
    router.list(41, &BTreeSet::from([a, b]));
    router.add_stream(a, Codec::H264, "a".into());
    let b_tx = router.add_stream(b, Codec::H264, "b".into());
    size(&router, a);
    size(&router, b);
    let a_tx = router.sender(a).expect("stream a");
    let (done, delivered) = std::sync::mpsc::channel();
    // In the order of the locks: the router's, then a stream's.
    let registry = router.inner.lock();
    let held = a_tx.slot.lock();
    let came = std::thread::scope(|scope| {
        scope.spawn(|| {
            router.stream_event(&b_tx, frame_of(true));
            let _ = done.send(());
        });
        let came = delivered.recv_timeout(Duration::from_secs(10));
        drop(held);
        drop(registry);
        came
    });
    assert!(
        came.is_ok(),
        "b's frame waited for the router's lock or a's"
    );
    assert_eq!(frames(&sent(&outbox)).len(), 1);
}

/// New route tables handed over while an encoder sends (as the control loop does at
/// any time) lose no frame and send none twice: each goes whole by the table before
/// or the one after, which take it alike. A headset told of one display more and then
/// not, again and again, gets every frame, numbered in order, in one generation.
#[test]
fn new_tables_while_frames_go_lose_and_repeat_nothing() {
    const FRAMES: u32 = 20_000;
    let router = Router::new();
    let s = id(5);
    let outbox = attach(&router, 41, headset());
    router.list(41, &BTreeSet::from([s]));
    let tx = router.add_stream(s, Codec::H264, "test".into());
    size(&router, s);
    let done = std::sync::atomic::AtomicBool::new(false);
    let (got, tables) = std::thread::scope(|scope| {
        let sending = scope.spawn(|| {
            let mut got = Vec::new();
            for n in 0..FRAMES {
                router.stream_event(&tx, frame_of(n % 100 == 0));
                // Taken as the writer would, so the queue never fills.
                got.extend(sent(&outbox));
            }
            done.store(true, std::sync::atomic::Ordering::Relaxed);
            got
        });
        let (one, two) = (BTreeSet::from([s]), BTreeSet::from([s, id(99)]));
        let mut tables = 0u32;
        while !done.load(std::sync::atomic::Ordering::Relaxed) {
            let listed = if tables.is_multiple_of(2) { &two } else { &one };
            router.list(41, listed);
            tables += 1;
        }
        (sending.join().expect("the encoder's thread"), tables)
    });
    let starts = got
        .iter()
        .filter(|m| matches!(m, HostMsg::StreamStart { .. }))
        .count();
    assert_eq!(starts, 1, "started once");
    let frames = frames(&got);
    assert_eq!(
        frames.len(),
        FRAMES as usize,
        "every frame, once ({tables} tables)"
    );
    assert!(
        frames.iter().all(|(g, _)| *g == frames[0].0),
        "one generation"
    );
    assert!(
        frames.iter().zip(0..).all(|((_, seq), n)| *seq == n),
        "in order"
    );
}

/// A frame goes whole to the last headset that takes it, not to the last that may:
/// with the later headset waiting for a keyframe, the one before gets the frame as it
/// is, and no copy of it is made.
#[test]
fn the_last_headset_that_takes_a_frame_gets_it_whole() {
    const BYTES: usize = 64 * 1024;
    let router = Router::new();
    let s = id(5);
    let takes = attach(&router, 41, headset());
    let waits = attach(&router, 42, headset());
    for session in [41, 42] {
        router.list(session, &BTreeSet::from([s]));
    }
    let tx = router.add_stream(s, Codec::H264, "test".into());
    keyframe(&router, s);
    let _ = (sent(&takes), sent(&waits));
    // Session 42, last in the table, waits for a keyframe; 41 takes the next frame.
    router.lose_frames(42, s);
    let frame = EncoderEvent::Frame {
        pts_us: 0,
        keyframe: false,
        data: vec![0; BYTES],
        timing: None,
    };
    let before = crate::alloc_count::Tally::now();
    router.stream_event(&tx, frame);
    let made = crate::alloc_count::Tally::now().since(before);
    assert!(
        made.bytes < BYTES as u64,
        "a copy of the frame was made: {made:?}"
    );
    assert_eq!(frames(&sent(&takes)).len(), 1);
    assert!(frames(&sent(&waits)).is_empty());
}

/// A headset off is marked anew after each new table: told of the stream's display
/// again while off, the frames it misses after that still count, so put on again it
/// needs a fresh picture, gets a keyframe and frames again.
#[test]
fn a_headset_off_is_marked_anew_after_a_new_table() {
    let router = Router::new();
    let s = id(5);
    let outbox = attach(&router, 41, headset());
    router.list(41, &BTreeSet::from([s]));
    let tx = router.add_stream(s, Codec::H264, "test".into());
    keyframe(&router, s);
    assert_eq!(frames(&sent(&outbox)).len(), 1);
    // Taken off: one frame marks it.
    router.wear(41, false);
    router.stream_event(&tx, frame_of(false));
    // Told of the display again while off: a fresh picture is due, and the next frame,
    // which it misses, marks it again.
    router.list(41, &BTreeSet::new());
    assert_eq!(router.list(41, &BTreeSet::from([s])), [s]);
    router.stream_event(&tx, frame_of(false));
    // Put on again, it needs a fresh picture of what it missed.
    assert_eq!(
        router.wear(41, true),
        [s],
        "the frame it missed went unmarked"
    );
    router.stream_event(&tx, frame_of(false));
    assert!(
        frames(&sent(&outbox)).is_empty(),
        "a frame before the keyframe"
    );
    router.stream_event(&tx, frame_of(true));
    router.stream_event(&tx, frame_of(false));
    assert_eq!(frames(&sent(&outbox)).len(), 2);
}
