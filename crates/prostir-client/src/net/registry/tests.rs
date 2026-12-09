//! The registry's rule on its own, and under threads that race for it.

#![expect(
    clippy::disallowed_methods,
    reason = "a test of the shell: its own clock and threads"
)]

use std::sync::{Arc, Barrier, Mutex};

use prostir_proto::link::Closer;

use super::*;
use crate::net::lock;

fn conn() -> Arc<Current> {
    Arc::new(Current::new(Closer::new(|| {})))
}

fn key(n: u8) -> [u8; 32] {
    [n; 32]
}

fn registry_trusting(keys: &[[u8; 32]]) -> Registry {
    let mut r = Registry::default();
    r.load(keys.iter().copied());
    r
}

#[test]
fn a_claim_says_whether_the_pc_is_trusted() {
    let mut r = registry_trusting(&[key(1)]);
    assert_eq!(r.claim(&key(1), &conn()), Some(true));
    assert_eq!(r.claim(&key(2), &conn()), Some(false));
}

#[test]
fn a_pc_has_one_connection_at_a_time() {
    let mut r = registry_trusting(&[key(1)]);
    let first = conn();
    assert_eq!(r.claim(&key(1), &first), Some(true));
    assert_eq!(r.claim(&key(1), &conn()), None, "a second one");
    let held = r.holder(PcId::of(&key(1))).unwrap();
    assert!(Arc::ptr_eq(&held, &first), "the first is still the PC's");
    r.release(PcId::of(&key(1)));
    assert!(r.holder(PcId::of(&key(1))).is_none());
    assert_eq!(r.claim(&key(1), &conn()), Some(true), "free again");
}

#[test]
fn a_forget_after_a_claim_finds_the_connection_that_found_the_pc_trusted() {
    let mut r = registry_trusting(&[key(1)]);
    let c = conn();
    assert_eq!(r.claim(&key(1), &c), Some(true));
    let found = r.forget(PcId::of(&key(1))).unwrap();
    assert!(Arc::ptr_eq(&found, &c));
}

#[test]
fn a_claim_after_a_forget_finds_a_stranger() {
    let mut r = registry_trusting(&[key(1), key(2)]);
    assert!(r.forget(PcId::of(&key(1))).is_none());
    assert_eq!(r.claim(&key(1), &conn()), Some(false), "forgotten");
    assert_eq!(r.claim(&key(2), &conn()), Some(true), "another stays");
}

#[test]
fn a_pairing_makes_the_pc_trusted() {
    let mut r = Registry::default();
    let c = conn();
    assert_eq!(r.claim(&key(1), &c), Some(false));
    assert!(!r.trusts(&key(1)));
    assert!(r.paired(&key(1), &c));
    assert!(r.trusts(&key(1)));
    // A PC trusted already, pairing again: still trusted.
    assert!(r.paired(&key(1), &c));
}

#[test]
fn a_pairing_that_ends_after_a_forget_of_its_connection_keeps_nothing() {
    let mut r = Registry::default();
    let c = conn();
    assert_eq!(r.claim(&key(1), &c), Some(false));
    assert!(r.forget(PcId::of(&key(1))).is_some());
    assert!(!r.paired(&key(1), &c), "kept after the Forget");
    assert!(!r.trusts(&key(1)));
    // The connection ends; a connection that takes the PC after the Forget pairs as any.
    r.release(PcId::of(&key(1)));
    let later = conn();
    assert_eq!(r.claim(&key(1), &later), Some(false));
    assert!(r.paired(&key(1), &later));
    assert!(r.trusts(&key(1)));
}

#[test]
fn a_pairing_that_ended_before_a_forget_is_untrusted_by_it() {
    let mut r = Registry::default();
    let c = conn();
    assert_eq!(r.claim(&key(1), &c), Some(false));
    assert!(r.paired(&key(1), &c));
    assert!(r.forget(PcId::of(&key(1))).is_some());
    assert!(
        !r.trusts(&key(1)),
        "the news of the pairing would bring it back"
    );
}

#[test]
fn only_the_connection_that_has_the_pc_pairs_with_it() {
    let mut r = Registry::default();
    assert_eq!(r.claim(&key(1), &conn()), Some(false));
    assert!(!r.paired(&key(1), &conn()), "another connection");
    assert!(!r.paired(&key(2), &conn()), "a PC nobody has");
    assert!(!r.trusts(&key(1)) && !r.trusts(&key(2)));
}

#[test]
fn a_forget_leaves_the_other_pcs_as_they_are() {
    let mut r = registry_trusting(&[key(1), key(2)]);
    let (a, b) = (conn(), conn());
    assert_eq!(r.claim(&key(1), &a), Some(true));
    assert_eq!(r.claim(&key(2), &b), Some(true));
    assert!(r.forget(PcId::of(&key(1))).is_some());
    assert!(r.trusts(&key(2)));
    assert!(
        r.paired(&key(2), &b),
        "the other PC's connection was not marked"
    );
}

#[test]
fn a_pc_whose_file_could_not_be_written_is_not_trusted() {
    let mut r = Registry::default();
    let c = conn();
    assert_eq!(r.claim(&key(1), &c), Some(false));
    assert!(r.paired(&key(1), &c));
    r.distrust(&key(1));
    assert!(!r.trusts(&key(1)));
}

/// A dial claims a PC that is trusted, and a Forget of it comes in the same moment,
/// from another thread. Whichever is first, the PC ends untrusted and one of two things
/// holds: the dial found the PC trusted and the Forget returned its connection to
/// leave, or the Forget came first and the dial found a stranger. The third thing (the
/// dial found the PC trusted and the Forget found no connection) is a session open
/// with a PC forgotten.
///
/// Run over many rounds with the two starting together and a different head start each
/// time, so the threads take the orders a machine gives them.
#[test]
fn a_dial_and_a_forget_never_miss_each_other() {
    const ROUNDS: u32 = 2000;
    let registry = Arc::new(Mutex::new(Registry::default()));
    for round in 0..ROUNDS {
        lock(&registry).load([key(1)]);
        let start = Arc::new(Barrier::new(2));
        let dial = {
            let (registry, start) = (Arc::clone(&registry), Arc::clone(&start));
            let current = conn();
            std::thread::spawn(move || {
                start.wait();
                for _ in 0..(round % 7) {
                    std::thread::yield_now();
                }
                let claimed = lock(&registry).claim(&key(1), &current);
                (claimed, current)
            })
        };
        let forget = {
            let (registry, start) = (Arc::clone(&registry), Arc::clone(&start));
            std::thread::spawn(move || {
                start.wait();
                for _ in 0..(round % 5) {
                    std::thread::yield_now();
                }
                lock(&registry).forget(PcId::of(&key(1)))
            })
        };
        let (claimed, current) = dial.join().unwrap();
        let found = forget.join().unwrap();
        match (claimed, found) {
            // The dial first: found trusted, and found by the Forget.
            (Some(true), Some(c)) => assert!(Arc::ptr_eq(&c, &current), "round {round}"),
            // The Forget first: a stranger, nothing to leave.
            (Some(false), None) => {}
            (claimed, found) => panic!(
                "round {round}: the dial found trusted {claimed:?}, the Forget found a connection: {}",
                found.is_some()
            ),
        }
        lock(&registry).release(PcId::of(&key(1)));
        assert!(
            !lock(&registry).trusts(&key(1)),
            "round {round}: the PC is trusted after its Forget"
        );
    }
}

/// A dial claims a PC that is not trusted and pairs with it, and a Forget of the PC
/// comes in the same moment, from another thread (the user forgets a PC while its
/// pairing is ending). Whichever is first:
///
/// - the dial's connection had the PC when it was forgotten, so the Forget returned it,
///   and the PC ends untrusted, whether the pairing ended before the Forget (which
///   untrusted it) or after (which was refused); or
/// - the Forget came first and found nothing: the pairing is a new one, and the PC ends
///   trusted.
///
/// The third thing, the Forget found the connection and the PC ends trusted, is a pairing
/// that brings back a PC forgotten.
#[test]
fn a_pairing_and_a_forget_never_leave_a_forgotten_pc_trusted() {
    const ROUNDS: u32 = 2000;
    let registry = Arc::new(Mutex::new(Registry::default()));
    for round in 0..ROUNDS {
        lock(&registry).load([]);
        let start = Arc::new(Barrier::new(2));
        let dial = {
            let (registry, start) = (Arc::clone(&registry), Arc::clone(&start));
            let current = conn();
            std::thread::spawn(move || {
                start.wait();
                let claimed = lock(&registry).claim(&key(1), &current);
                for _ in 0..(round % 7) {
                    std::thread::yield_now();
                }
                let paired = lock(&registry).paired(&key(1), &current);
                (claimed, paired)
            })
        };
        let forget = {
            let (registry, start) = (Arc::clone(&registry), Arc::clone(&start));
            std::thread::spawn(move || {
                start.wait();
                for _ in 0..(round % 5) {
                    std::thread::yield_now();
                }
                lock(&registry).forget(PcId::of(&key(1)))
            })
        };
        let (claimed, paired) = dial.join().unwrap();
        let found = forget.join().unwrap();
        assert_eq!(claimed, Some(false), "round {round}");
        let trusted = lock(&registry).trusts(&key(1));
        assert_eq!(
            trusted,
            found.is_none(),
            "round {round}: the Forget found the connection: {}, the PC is trusted: {trusted}, \
             the pairing was kept: {paired}",
            found.is_some()
        );
        lock(&registry).release(PcId::of(&key(1)));
    }
}
