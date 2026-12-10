use super::*;

/// Alone, a headset asks for a keyframe whenever the stream may; next to others,
/// one that keeps asking asks less and less often (300 ms, 600 ms, 1.2 s, then
/// every 2 s), never while its last keyframe still waits, and as often as at first
/// once it went 4 s without asking.
#[test]
fn a_headset_that_keeps_losing_frames_asks_for_keyframes_less_often() {
    let t0 = Instant::now();
    let ms = |n| t0 + Duration::from_millis(n);
    let mut alone = KeyAsks::default();
    assert!((0..5).all(|i| alone.due(ms(i), false, true)));
    let mut asks = KeyAsks::default();
    assert!(asks.due(ms(0), true, false));
    assert!(!asks.due(ms(299), true, false));
    assert!(asks.due(ms(300), true, false));
    assert!(!asks.due(ms(899), true, false));
    assert!(!asks.due(ms(900), true, true), "its keyframe still waits");
    assert!(asks.due(ms(900), true, false));
    assert!(!asks.due(ms(2099), true, false));
    assert!(asks.due(ms(2100), true, false));
    assert!(!asks.due(ms(4099), true, false), "2 s at most");
    assert!(asks.due(ms(4100), true, false));
    assert!(asks.due(ms(8100), true, false), "kept up for 4 s");
    assert!(asks.due(ms(8400), true, false), "300 ms again");
}

/// A stream as the router would tell it, started at `t0`, its last frame at `frame`,
/// going to `takers`.
fn facts(t0: Instant, frame: Instant, takers: &[(SessionId, bool)]) -> Facts {
    Facts {
        name: "test".into(),
        started: t0,
        keyframe_at: Some(t0),
        last_frame: Some(frame),
        flowing: true,
        takers: takers
            .iter()
            .map(|&(session, waits)| Taker {
                session,
                waits,
                queued: false,
            })
            .collect(),
    }
}

/// What waits is asked for at its time, and the control loop is told when that is:
/// a headset's second request once 300 ms passed since its first, a headset the router
/// found waiting at once and, while it still waits, again 300 ms after the last ask
/// if it skipped a frame since. Nothing is due once nothing waits.
#[test]
fn what_waits_is_due_at_its_time() {
    let t0 = Instant::now();
    let ms = |n| t0 + Duration::from_millis(n);
    let s = ScreenId::saved(1);
    let mut keyframes = Keyframes::default();
    assert_eq!(keyframes.due(ms(0)), None);

    // A headset asks twice: the second waits for the window.
    let f = facts(t0, ms(10), &[(1, false)]);
    assert!(keyframes.headset_asked(s, ms(10), &f));
    assert!(!keyframes.headset_asked(s, ms(20), &f));
    assert_eq!(keyframes.due(ms(20)), Some(ms(310)));
    assert!(keyframes.due_streams(ms(309)).is_empty());
    assert_eq!(keyframes.due_streams(ms(310)), [s]);
    assert!(
        keyframes.decide(s, ms(310), Some(&f)),
        "asked once the window is over"
    );
    assert_eq!(keyframes.due(ms(310)), None, "nothing waits");

    // The router found the headset waiting: asked at once, alone with the stream.
    keyframes.waits(1, s, ms(400));
    assert_eq!(keyframes.due(ms(400)), Some(ms(400)));
    let f = facts(t0, ms(400), &[(1, true)]);
    assert!(keyframes.decide(s, ms(400), Some(&f)));
    // While it waits, the loop looks again every 100 ms.
    assert_eq!(keyframes.due(ms(400)), Some(ms(500)));
    assert_eq!(keyframes.due_streams(ms(500)), [s]);
    assert!(!keyframes.decide(s, ms(500), Some(&f)), "within 300 ms");
    assert_eq!(keyframes.due(ms(500)), Some(ms(600)));
    // Still waiting, with no frame since: nothing to ask.
    assert_eq!(keyframes.due_streams(ms(700)), [s]);
    assert!(!keyframes.decide(s, ms(700), Some(&f)));
    // A frame came that it skipped too: asked again.
    let f = facts(t0, ms(750), &[(1, true)]);
    assert_eq!(keyframes.due_streams(ms(800)), [s]);
    assert!(keyframes.decide(s, ms(800), Some(&f)));
    // Its keyframe came: nothing waits.
    let f = facts(t0, ms(1200), &[(1, false)]);
    assert!(!keyframes.decide(s, ms(1200), Some(&f)));
    assert_eq!(keyframes.due(ms(1200)), None);

    // The stream started over: a headset that waited for the old encoder waits no
    // more (the new one starts with a keyframe), one that waits for the new one does.
    keyframes.waits(1, s, ms(1900));
    let f = facts(ms(2000), ms(2100), &[(1, true)]);
    assert!(
        !keyframes.decide(s, ms(2100), Some(&f)),
        "it waited for the old one"
    );
    assert_eq!(keyframes.due(ms(2100)), None);
    keyframes.waits(1, s, ms(2150));
    assert!(
        keyframes.decide(s, ms(2150), Some(&f)),
        "it waits for the new one"
    );

    // A stream gone is forgotten.
    keyframes.waits(1, s, ms(2300));
    assert!(!keyframes.decide(s, ms(2300), None));
    assert_eq!(keyframes.due(ms(2300)), None);
}

/// Streams with a headset waiting are looked at again together: the loop wakes once
/// every 100 ms for all of them, not once for each.
#[test]
fn streams_that_wait_are_looked_at_together() {
    let t0 = Instant::now();
    let ms = |n| t0 + Duration::from_millis(n);
    let streams = [1, 2, 3].map(ScreenId::saved);
    let mut keyframes = Keyframes::default();
    for (n, s) in (0..).zip(streams) {
        keyframes.waits(1, s, ms(10 * n));
        let f = facts(t0, ms(0), &[(1, true)]);
        assert!(keyframes.decide(s, ms(10 * n), Some(&f)));
    }
    assert_eq!(keyframes.due(ms(30)), Some(ms(100)), "one look for all");
    assert!(keyframes.due_streams(ms(99)).is_empty());
    assert_eq!(keyframes.due_streams(ms(100)), streams);
    assert_eq!(keyframes.due(ms(100)), Some(ms(200)), "the next look");
}
