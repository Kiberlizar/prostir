//! The desk's rules, with made-up times.

use std::sync::mpsc::{self, Receiver, TryRecvError};

use super::*;
use crate::pairing::limiter::FREE_FAILURES;

const fn secs(s: u64) -> Duration {
    Duration::from_secs(s)
}

/// A desk with its pairing window open, and where its tickets send the ends of their
/// attempts.
fn desk() -> (PairingDesk, Receiver<Event>) {
    let (events, ends) = crate::events::channel();
    let mut desk = PairingDesk::new(events);
    desk.pairing_opened();
    (desk, ends)
}

/// What a connection asks: the headset shows its code (`shows`), or asks for the PC's.
fn asking(shows: bool) -> Ask {
    Ask {
        headset_shows: shows,
        name: "test headset".into(),
        typed_to: None,
        key: [0; 32],
        from: std::net::Ipv4Addr::LOCALHOST.into(),
        stop: Closer::new(|| {}),
    }
}

/// A connection asks at `now`: where its answer comes.
fn ask(desk: &mut PairingDesk, what: Ask, now: Instant) -> Receiver<Turn> {
    let (reply, answer) = mpsc::sync_channel(1);
    desk.ask(what, reply, now);
    answer
}

/// The answer that came, in words: `go`, `busy`, `paused N s`, `closed`, or `none yet`.
fn said(answer: &Receiver<Turn>) -> String {
    match answer.try_recv() {
        Ok(Turn::Go(_)) => "go".into(),
        Ok(Turn::Busy) => "busy".into(),
        Ok(Turn::Closed) => "closed".into(),
        Ok(Turn::Paused(wait)) => format!("paused {} s", wait.as_secs_f64()),
        Err(TryRecvError::Empty) => "none yet".into(),
        Err(TryRecvError::Disconnected) => "dropped".into(),
    }
}

/// The ticket that came.
fn ticket(answer: &Receiver<Turn>) -> Ticket {
    match answer.try_recv() {
        Ok(Turn::Go(ticket)) => ticket,
        _ => panic!("no turn"),
    }
}

/// The end the ticket sent, taken by the desk at `now` as the control loop takes it:
/// whether the person is told attempts wait now.
fn take_end(desk: &mut PairingDesk, ends: &Receiver<Event>, now: Instant) -> bool {
    match ends.try_recv() {
        Ok(Event::PairEnded { ticket, outcome }) => desk.ended(ticket, &outcome, now),
        _ => panic!("no end of an attempt"),
    }
}

/// `ticket`'s attempt ends with `outcome` at `now`, as the loop takes it.
fn end(
    desk: &mut PairingDesk,
    ends: &Receiver<Event>,
    ticket: Ticket,
    outcome: Outcome,
    now: Instant,
) -> bool {
    assert!(ticket.end(outcome));
    take_end(desk, ends, now)
}

/// Outside the pairing window a headset is told at once that pairing is closed, even
/// while another pairs: no turn, nothing counted against later attempts.
#[test]
fn outside_the_window_a_headset_is_told_at_once() {
    let (events, _ends) = crate::events::channel();
    let mut desk = PairingDesk::new(events);
    let now = Instant::now();
    for shows in [false, true, false, true] {
        assert_eq!(said(&ask(&mut desk, asking(shows), now)), "closed");
    }
    assert_eq!(desk.limiter.failures, 0);
    assert_eq!(desk.remember_until(), None);
    assert!(!desk.busy() && desk.code_shown().is_none());
    // Opened: a turn; closed while that attempt runs, which goes on: the next headset
    // is told at once, not after the handover.
    desk.pairing_opened();
    let _pairing = ticket(&ask(&mut desk, asking(false), now));
    desk.pairing_closed();
    assert_eq!(said(&ask(&mut desk, asking(true), now)), "closed");
    assert_eq!(desk.due(), None, "nobody waits");
    assert!(desk.code_shown().is_some(), "the attempt goes on");
}

/// One window pairs one headset: a headset that waited for the turn while another
/// paired is told that pairing is closed, and the next pairs once it is opened again.
#[test]
fn one_window_pairs_one_headset() {
    let (mut desk, ends) = desk();
    let now = Instant::now();
    let first = ticket(&ask(&mut desk, asking(false), now));
    let waiting = ask(&mut desk, asking(true), now);
    let paired = Outcome::Paired {
        key: [1; 32],
        name: "first".into(),
    };
    end(&mut desk, &ends, first, paired, now);
    assert_eq!(said(&waiting), "closed");
    assert_eq!(said(&ask(&mut desk, asking(false), now)), "closed");
    desk.pairing_opened();
    assert_eq!(said(&ask(&mut desk, asking(false), now)), "go");
}

/// Opening the pairing window lifts the pause after wrong codes, at once and for
/// every connection, however long it was; the free wrong codes stay used up, so the
/// next one pauses again, for the first pause.
#[test]
fn opening_the_window_lifts_the_pause() {
    let (mut desk, ends) = desk();
    let now = Instant::now();
    desk.limiter.failures = FREE_FAILURES + 4;
    let guess = ticket(&ask(&mut desk, asking(false), now));
    end(&mut desk, &ends, guess, Outcome::WrongCode, now);
    assert_eq!(said(&ask(&mut desk, asking(false), now)), "paused 480 s");
    desk.pairing_opened();
    let right = ticket(&ask(&mut desk, asking(true), now));
    end(&mut desk, &ends, right, Outcome::WrongCode, now);
    assert_eq!(said(&ask(&mut desk, asking(false), now)), "paused 30 s");
}

/// What a headset with key `key` asks from `from`.
fn asking_from(key: u8, from: [u8; 4]) -> Ask {
    Ask {
        key: [key; 32],
        from: from.into(),
        ..asking(false)
    }
}

/// The person at the PC sees which headset pairs and stops its attempt: its
/// connection is closed, the window waits for no code from it any more, and once its
/// thread ends the attempt the pairing window takes the next headset. The stopped
/// one, by its key or its address, is told that pairing is closed until the window
/// opens again, and the stop is no wrong code: after the free ones, the right headset
/// is not paused by it.
#[test]
fn the_person_at_the_pc_stops_an_attempt() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    let (mut desk, ends) = desk();
    assert!(!desk.window(true));
    let now = Instant::now();
    assert!(!desk.stop_attempt(), "nothing to stop");
    desk.limiter.failures = FREE_FAILURES;
    let closed = Arc::new(AtomicBool::new(false));
    let mark = Arc::clone(&closed);
    // Its code typed in the settings window, where a connection can wait for it.
    #[cfg(unix)]
    let (typed_to, typed) = window_channel();
    #[cfg(unix)]
    let typed_to = Some(typed_to);
    #[cfg(not(unix))]
    let typed_to = None;
    let stranger = Ask {
        headset_shows: true,
        name: "Stranger".into(),
        typed_to,
        stop: Closer::new(move || mark.store(true, Ordering::SeqCst)),
        ..asking_from(9, [192, 168, 1, 50])
    };
    let mut held = ticket(&ask(&mut desk, stranger, now));
    held.hold();
    let waiting = ask(&mut desk, asking_from(1, [192, 168, 1, 20]), now);
    assert_eq!(desk.pairing_now().as_deref(), Some("Stranger"));
    #[cfg(unix)]
    assert_eq!(desk.code_for().as_deref(), Some("Stranger"));
    assert!(desk.stop_attempt());
    assert!(closed.load(Ordering::SeqCst), "its connection is closed");
    assert_eq!(desk.code_for(), None);
    assert!(!desk.type_code("123456".into()), "no code goes to it");
    #[cfg(unix)]
    assert_eq!(typed.try_recv(), Err(TryRecvError::Disconnected));
    // Its thread finds the connection closed and lets go of the ticket: the headset
    // that waited gets its turn, with no pause.
    drop(held);
    assert!(!take_end(&mut desk, &ends, now));
    assert_eq!(said(&waiting), "go", "no pause for the right headset");
    assert_eq!(
        desk.limiter.failures,
        FREE_FAILURES + 1,
        "only its own turn"
    );
    let (mut desk, ends) = self::desk();
    let mut stranger = ticket(&ask(&mut desk, asking_from(9, [192, 168, 1, 50]), now));
    stranger.hold();
    assert!(desk.stop_attempt());
    drop(stranger);
    assert!(!take_end(&mut desk, &ends, now));
    assert_eq!(desk.pairing_now(), None);
    for (who, answer) in [
        (asking_from(9, [10, 0, 0, 7]), "closed"),
        (asking_from(9, [127, 0, 0, 1]), "closed"),
        (asking_from(2, [192, 168, 1, 50]), "closed"),
        (asking_from(2, [192, 168, 1, 51]), "go"),
    ] {
        let from = who.from;
        let answer_now = ask(&mut desk, who, now);
        assert_eq!(said(&answer_now), answer, "from {from}");
        desk.current = None;
    }
    // Opened again: the person may mean it after all.
    desk.pairing_opened();
    assert_eq!(
        said(&ask(&mut desk, asking_from(9, [192, 168, 1, 50]), now)),
        "go"
    );
    // A headset over USB or on the PC itself is stopped by its key alone.
    desk.current = None;
    let mut usb = ticket(&ask(&mut desk, asking_from(3, [127, 0, 0, 1]), now));
    usb.hold();
    assert!(desk.stop_attempt());
    desk.current = None;
    assert_eq!(
        said(&ask(&mut desk, asking_from(4, [127, 0, 0, 1]), now)),
        "go"
    );
    assert_eq!(
        said(&ask(&mut desk, asking_from(3, [10, 0, 0, 2]), now)),
        "closed"
    );
}

/// The pairing window closing tells the connections waiting for their turn at once
/// that pairing is closed, not after the handover that another headset pairs.
#[test]
fn closing_the_window_answers_the_waiting_at_once() {
    let (mut desk, _ends) = desk();
    let now = Instant::now();
    let _pairing = ticket(&ask(&mut desk, asking(false), now));
    let waiting = ask(&mut desk, asking(true), now);
    desk.pairing_closed();
    assert_eq!(said(&waiting), "closed");
    assert_eq!(desk.due(), None);
}

/// One attempt at a time: a connection that asks while another pairs waits, and gets
/// its turn when that attempt ends.
#[test]
fn one_attempt_at_a_time() {
    let (mut desk, ends) = desk();
    let now = Instant::now();
    let first = ticket(&ask(&mut desk, asking(false), now));
    let second = ask(&mut desk, asking(false), now);
    assert_eq!(said(&second), "none yet", "it waits");
    assert_eq!(desk.due(), Some(now + PAIRING_HANDOVER));
    end(&mut desk, &ends, first, Outcome::WrongCode, now + secs(0));
    assert_eq!(said(&second), "go", "its turn once the first ended");
    assert_eq!(desk.due(), None);
}

/// A connection waits for its turn for [`PAIRING_HANDOVER`] at most, then hears that
/// another headset pairs; at the boundary exactly, it stops waiting.
#[test]
fn a_connection_waits_for_its_turn_a_moment_only() {
    let ns = Duration::from_nanos(1);
    for (waited, answer) in [
        (Duration::ZERO, "none yet"),
        (PAIRING_HANDOVER - ns, "none yet"),
        (PAIRING_HANDOVER, "busy"),
        (PAIRING_HANDOVER + secs(5), "busy"),
    ] {
        let (mut desk, _ends) = desk();
        let now = Instant::now();
        let _pairing = ticket(&ask(&mut desk, asking(false), now));
        let waiting = ask(&mut desk, asking(true), now);
        desk.expire(now + waited);
        assert_eq!(said(&waiting), answer, "after {waited:?}");
    }
}

/// After the free wrong codes, the pause holds for every connection: a new one, and
/// the same headset dialling again, are told to wait until it is over, however they
/// ask, and the first after it gets its turn.
#[test]
fn a_pause_holds_for_every_connection() {
    let (mut desk, ends) = desk();
    let start = Instant::now();
    desk.limiter.failures = FREE_FAILURES - 1;
    let last_free = ticket(&ask(&mut desk, asking(false), start));
    assert!(!end(&mut desk, &ends, last_free, Outcome::WrongCode, start));
    let paused = ticket(&ask(&mut desk, asking(true), start));
    assert!(
        end(&mut desk, &ends, paused, Outcome::Failed, start + secs(10)),
        "the first pause is told"
    );
    // From the end of the attempt that set it: 30 s.
    for (after, shows, answer) in [
        (secs(10), false, "paused 30 s"),
        (secs(11), true, "paused 29 s"),
        (secs(39), false, "paused 1 s"),
        (secs(40), true, "go"),
    ] {
        let answer_now = ask(&mut desk, asking(shows), start + after);
        assert_eq!(said(&answer_now), answer, "{after:?} after the start");
    }
}

/// Connections that wait for the turn while an attempt runs do not slip past the
/// pause it sets: the first of them gets the turn (and counts), and the next is told
/// to wait once that one failed in its turn.
#[test]
fn connections_waiting_for_the_turn_wait_out_the_pause() {
    let (mut desk, ends) = desk();
    let now = Instant::now();
    desk.limiter.failures = FREE_FAILURES - 1;
    let first = ticket(&ask(&mut desk, asking(false), now));
    let second = ask(&mut desk, asking(false), now);
    let third = ask(&mut desk, asking(false), now);
    let millis = Duration::from_millis;
    end(&mut desk, &ends, first, Outcome::Failed, now + millis(200));
    let second = ticket(&second);
    assert_eq!(said(&third), "none yet");
    end(&mut desk, &ends, second, Outcome::Failed, now + millis(300));
    assert_eq!(said(&third), "paused 30 s");
}

/// The PC shows its code during the attempt that asked for it, and keeps it for
/// [`CODE_LIFETIME`] for the next attempts; it is good (in the way of a screenshot)
/// while shown, and for its lifetime after it was made, until it is used.
#[test]
fn the_code_the_pc_shows() {
    let (mut desk, ends) = desk();
    let made = Instant::now();
    assert!(!desk.code_alive(made), "no code");
    let first = ticket(&ask(&mut desk, asking(false), made));
    let Code::Shown { code, new: true } = first.code() else {
        panic!("a new code, shown")
    };
    let code = code.clone();
    assert_eq!(desk.code_shown(), Some(spaced(&code)));
    end(&mut desk, &ends, first, Outcome::WrongCode, made);
    assert_eq!(desk.code_shown(), None, "the attempt ended");
    assert!(desk.code_alive(made + secs(1)), "made just now");
    // Another attempt within the code's lifetime shows the same code, told once.
    let again = ticket(&ask(&mut desk, asking(false), made + secs(60)));
    assert!(matches!(again.code(), Code::Shown { code: c, new: false } if *c == code));
    assert!(desk.code_alive(made + CODE_LIFETIME + secs(1)), "shown");
    end(&mut desk, &ends, again, Outcome::Failed, made + secs(60));
    let ns = Duration::from_nanos(1);
    assert!(desk.code_alive(made + CODE_LIFETIME - ns));
    assert!(!desk.code_alive(made + CODE_LIFETIME), "its time is over");
    // After its lifetime, a new code.
    let later = ticket(&ask(&mut desk, asking(false), made + CODE_LIFETIME));
    assert!(matches!(later.code(), Code::Shown { new: true, .. }));
    let key = [9; 32];
    let name = String::new();
    end(
        &mut desk,
        &ends,
        later,
        Outcome::Paired { key, name },
        made + CODE_LIFETIME,
    );
    assert!(!desk.code_alive(made + CODE_LIFETIME), "used");
}

/// The end of an attempt that is not the current one (a ticket of an attempt that
/// ended already) neither hides the code nor frees the turn.
#[test]
fn only_the_current_attempt_ends() {
    let (mut desk, ends) = desk();
    let now = Instant::now();
    let first = ticket(&ask(&mut desk, asking(false), now));
    let stale = first.number;
    end(&mut desk, &ends, first, Outcome::Failed, now);
    let _second = ticket(&ask(&mut desk, asking(false), now));
    assert!(!desk.ended(stale, &Outcome::Failed, now));
    assert!(desk.code_shown().is_some(), "still shown");
    let third = ask(&mut desk, asking(false), now);
    assert_eq!(said(&third), "none yet", "the turn is still taken");
}

/// A ticket its connection holds, dropped without its end (an error, a panic on the
/// connection's thread), ends its attempt as failed: counted, and the turn is free.
#[test]
fn a_dropped_ticket_ends_its_attempt_as_failed() {
    let (mut desk, ends) = desk();
    let now = Instant::now();
    let mut held = ticket(&ask(&mut desk, asking(false), now));
    held.hold();
    drop(held);
    let Ok(Event::PairEnded {
        ticket,
        outcome: Outcome::Failed,
    }) = ends.try_recv()
    else {
        panic!("no failed end")
    };
    let _ = desk.ended(ticket, &Outcome::Failed, now);
    assert_eq!(desk.limiter.failures, 1, "counted");
    assert_eq!(desk.code_shown(), None);
    assert_eq!(said(&ask(&mut desk, asking(false), now)), "go");
}

/// A connection that stopped waiting for its answer (the control loop answered too
/// late) holds nothing and is not counted against its headset: the answer is not
/// waited for (the desk never blocks the loop), the turn is free at once, and the code
/// made for it, never announced, is announced by the next attempt.
#[test]
fn a_turn_nobody_waits_for_is_no_attempt() {
    let (mut desk, ends) = desk();
    let now = Instant::now();
    // It stopped before the answer came.
    let (reply, answer) = mpsc::sync_channel(1);
    drop(answer);
    desk.ask(asking(false), reply, now);
    assert!(ends.try_recv().is_err(), "ended at once, nothing to send");
    assert!(!desk.busy());
    assert_eq!(desk.limiter.failures, 0, "not counted");
    assert_eq!(desk.code_shown(), None);
    let next = ticket(&ask(&mut desk, asking(false), now));
    assert!(
        matches!(next.code(), Code::Shown { new: true, .. }),
        "announced"
    );
    end(&mut desk, &ends, next, Outcome::WrongCode, now);
    // It stopped as the answer came: the ticket, never held, is dropped with it.
    drop(ask(&mut desk, asking(false), now));
    let Ok(Event::PairEnded {
        ticket,
        outcome: Outcome::NotAttempted,
    }) = ends.try_recv()
    else {
        panic!("no end, or one counted")
    };
    let _ = desk.ended(ticket, &Outcome::NotAttempted, now);
    assert_eq!(desk.limiter.failures, 1, "only the wrong code counts");
    assert!(!desk.busy());
}

/// The settings window on the bus: a code a headset shows is typed there. It goes to
/// the connection waiting for it, once; the window shows the headset waiting until the
/// attempt ends.
#[cfg(unix)]
#[test]
fn a_code_typed_in_the_window_goes_to_the_connection_waiting() {
    let (mut desk, ends) = desk();
    let now = Instant::now();
    let (typed_to, typed) = window_channel();
    let dialog = ticket(&ask(
        &mut desk,
        Ask {
            typed_to: Some(typed_to),
            key: [0; 32],
            from: std::net::Ipv4Addr::LOCALHOST.into(),
            stop: Closer::new(|| {}),
            ..asking(true)
        },
        now,
    ));
    assert!(matches!(dialog.code(), Code::Dialog), "no window: a dialog");
    assert_eq!(desk.code_for(), None);
    assert!(typed.recv().is_err(), "nothing comes there");
    end(&mut desk, &ends, dialog, Outcome::Failed, now);

    assert!(!desk.window(true));
    assert!(!desk.type_code("111111".into()), "nobody waits");
    let (typed_to, typed) = window_channel();
    let window = ticket(&ask(
        &mut desk,
        Ask {
            typed_to: Some(typed_to),
            key: [0; 32],
            from: std::net::Ipv4Addr::LOCALHOST.into(),
            stop: Closer::new(|| {}),
            ..asking(true)
        },
        now,
    ));
    assert!(matches!(window.code(), Code::Window));
    assert_eq!(desk.code_for().as_deref(), Some("test headset"));
    assert!(desk.type_code("123456".into()));
    assert_eq!(typed.recv().as_deref(), Ok("123456"));
    assert!(!desk.type_code("654321".into()), "once");
    assert_eq!(desk.code_for().as_deref(), Some("test headset"));
    end(&mut desk, &ends, window, Outcome::WrongCode, now);
    assert_eq!(desk.code_for(), None, "the attempt ended");

    // The window leaves while a headset waits: it waits no more.
    let (typed_to, typed) = window_channel();
    let _window = ticket(&ask(
        &mut desk,
        Ask {
            typed_to: Some(typed_to),
            key: [0; 32],
            from: std::net::Ipv4Addr::LOCALHOST.into(),
            stop: Closer::new(|| {}),
            ..asking(true)
        },
        now + secs(600),
    ));
    assert!(desk.window(false));
    assert_eq!(desk.code_for(), None);
    assert!(typed.recv().is_err(), "no code comes");
}

/// A channel for a code typed in the window, as a connection makes it.
#[cfg(unix)]
fn window_channel() -> (TypedTo, Receiver<String>) {
    let (to, typed) = mpsc::channel();
    let (waker, _woken) = crate::platform::sockets::waker().unwrap();
    (TypedTo { to, waker }, typed)
}

/// A headset turned away for its version is told about once per version, and at most
/// once in ten minutes whatever versions a peer claims.
#[test]
fn turned_away_headsets_are_told_about_rarely() {
    let (mut desk, _ends) = desk();
    let start = Instant::now();
    for (at, app, told) in [
        (0, "0.1.1", true),
        (1, "0.1.1", false),
        (2, "0.1.2", false),
        (599, "0.1.2", false),
        (600, "0.1.2", true),
        (1300, "0.1.1", false),
        (1300, "0.1.2", false),
        (1300, "0.1.3", true),
    ] {
        assert_eq!(
            desk.turned_away(app, start + secs(at)),
            told,
            "{app} at {at} s"
        );
    }
}
