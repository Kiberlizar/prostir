//! The limiter's rules, with made-up times: one real instant to start from, the rest
//! added to it.

use super::*;

const fn secs(s: u64) -> Duration {
    Duration::from_secs(s)
}

/// A pause lifted lets the next attempt go at once, however long it was; the free
/// wrong codes stay used up, so that attempt failing pauses again, for the first
/// pause only.
#[test]
fn a_lifted_pause_lets_the_next_attempt_go() {
    for wrong in [4, 9] {
        let mut l = Limiter::new();
        let mut now = Instant::now();
        for _ in 0..wrong {
            if let Some(wait) = l.wait(now) {
                now += wait;
            }
            l.begin(now);
            let _ = l.failed(now);
        }
        assert!(l.wait(now).is_some(), "{wrong} wrong codes");
        l.lift();
        assert_eq!(l.wait(now), None);
        assert!(
            l.remember_until().is_some(),
            "the wrong codes are remembered"
        );
        l.begin(now);
        let _ = l.failed(now);
        assert_eq!(l.wait(now), Some(secs(30)), "after {wrong} wrong codes");
    }
}

/// One wrong code after another, each attempt starting as soon as it may and
/// failing 5 s later: the pause each one sets, counted from its start while it runs
/// and from its end after it, and whether the person at the PC is told then.
#[test]
fn each_wrong_code_after_the_free_ones_pauses_longer() {
    // (attempt, the pause it sets, told at its end)
    let table = [
        (1, None, false),
        (2, None, false),
        (3, None, false),
        (4, Some(secs(30)), true),
        (5, Some(secs(60)), false),
        (6, Some(secs(120)), false),
        (7, Some(secs(240)), false),
        (8, Some(secs(480)), false),
        // 960 s, more than the longest pause.
        (9, Some(secs(900)), false),
        (10, Some(secs(900)), false),
        (40, Some(secs(900)), false),
    ];
    let mut l = Limiter::new();
    let mut now = Instant::now();
    let mut attempts = 0;
    for (attempt, pause, told) in table {
        while attempts < attempt {
            attempts += 1;
            // The next attempt starts when the pause before it ended.
            if let Some(wait) = l.wait(now) {
                now += wait;
            }
            assert_eq!(l.wait(now), None, "attempt {attempts} may start");
            l.begin(now);
            // Counted from its start: the pause holds while it runs.
            if attempts == attempt {
                assert_eq!(l.wait(now), pause, "attempt {attempt} begun");
            }
            now += secs(5);
            let tell = l.failed(now);
            if attempts == attempt {
                assert_eq!(l.wait(now), pause, "attempt {attempt} failed");
                assert_eq!(tell, told, "attempt {attempt} told");
            }
        }
    }
}

/// A pause ends exactly at its time: a nanosecond before, it still holds.
#[test]
fn a_pause_ends_at_its_time() {
    let start = Instant::now();
    let mut l = Limiter {
        failures: FREE_FAILURES,
        ..Limiter::new()
    };
    l.begin(start);
    let ns = Duration::from_nanos(1);
    let table = [
        (Duration::ZERO, Some(secs(30))),
        (secs(1), Some(secs(29))),
        (secs(30) - ns, Some(ns)),
        (secs(30), None),
        (secs(30) + ns, None),
        (secs(3600), None),
    ];
    for (after, wait) in table {
        assert_eq!(l.wait(start + after), wait, "{after:?} after the start");
    }
}

/// A success forgets every wrong code: the next attempts are free again, and the
/// next pause is told again.
#[test]
fn a_success_starts_over() {
    let mut now = Instant::now();
    let mut l = Limiter::new();
    for _ in 0..20 {
        now += secs(900);
        l.begin(now);
        let _ = l.failed(now);
    }
    assert_eq!(l.wait(now), Some(secs(900)));
    now += secs(900);
    l.begin(now);
    l.succeeded();
    assert_eq!(l.wait(now), None, "no pause after a success");
    for _ in 0..FREE_FAILURES {
        l.begin(now);
        assert!(!l.failed(now));
        assert_eq!(l.wait(now), None, "free again");
    }
    l.begin(now);
    assert!(l.failed(now), "the first pause is told again");
    assert_eq!(l.wait(now), Some(secs(30)), "and short again");
}

/// An attempt that showed nothing (no dialog on the PC) after the free ones counts
/// for nothing and warns nobody; the first attempt that fails after them does,
/// once.
#[test]
fn only_a_failed_attempt_counts_and_warns_of_the_pause() {
    let now = Instant::now();
    let mut l = Limiter {
        failures: FREE_FAILURES,
        ..Limiter::new()
    };
    l.begin(now);
    assert_eq!(l.wait(now), Some(secs(30)), "counted from its start");
    l.not_attempted();
    assert!(!l.warned, "nothing was shown");
    assert_eq!(l.wait(now), None);
    assert_eq!(l.failures, FREE_FAILURES);
    l.begin(now);
    assert!(l.failed(now), "the first pause is told");
    l.begin(now);
    assert!(!l.failed(now), "once");
}

/// The wrong codes are remembered until the longest pause after the last of them is
/// over (a program that leaves when idle stays meanwhile), and forgotten at once after
/// a success or when the only one counted was not an attempt.
#[test]
fn wrong_codes_are_remembered_for_the_longest_pause() {
    let start = Instant::now();
    let mut l = Limiter::new();
    assert_eq!(l.remember_until(), None, "nothing to remember");
    l.begin(start);
    assert_eq!(
        l.remember_until(),
        Some(start + secs(900)),
        "counted from its start"
    );
    l.not_attempted();
    assert_eq!(l.remember_until(), None, "it did not count");
    let mut now = start;
    for _ in 0..=FREE_FAILURES {
        now += secs(5);
        l.begin(now);
        now += secs(5);
        let _ = l.failed(now);
    }
    assert!(l.wait(now).is_some(), "paused");
    assert_eq!(
        l.remember_until(),
        Some(now + secs(900)),
        "from the last failure"
    );
    l.succeeded();
    assert_eq!(l.remember_until(), None, "forgotten after a success");
}
