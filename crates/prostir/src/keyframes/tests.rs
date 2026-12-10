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
