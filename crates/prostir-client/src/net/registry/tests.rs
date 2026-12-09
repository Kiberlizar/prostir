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
    r.set_trusted(keys.iter().copied());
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
    let found = r.forget(PcId::of(&key(1)), []).unwrap();
    assert!(Arc::ptr_eq(&found, &c));
}

#[test]
fn a_claim_after_a_forget_finds_a_stranger() {
    let mut r = registry_trusting(&[key(1), key(2)]);
    assert!(r.forget(PcId::of(&key(1)), [key(2)]).is_none());
    assert_eq!(r.claim(&key(1), &conn()), Some(false), "forgotten");
    assert_eq!(r.claim(&key(2), &conn()), Some(true), "another stays");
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
        lock(&registry).set_trusted([key(1)]);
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
                lock(&registry).forget(PcId::of(&key(1)), [])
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
            !lock(&registry).trusted.contains(&key(1)),
            "round {round}: the PC is trusted after its Forget"
        );
    }
}
