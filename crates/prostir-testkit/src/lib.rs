//! A fake headset: connects to the PC app like the Quest app does (encryption,
//! pairing, hello), keeps track of what the PC says, and sends what a test asks.
//!
//! Used by the PC app's end-to-end tests (`crates/prostir/tests/e2e`, against a PC app built
//! with the fake desktop) and by `prostir-probe`, which checks a real PC by hand.
//!
//! And a fake PC ([`pc`]), for the headset: its selftest, and tests of its code; and a
//! headset and a PC of the classic handshake of older builds ([`classic`]).

// No `unwrap` or `expect` outside tests (a panic is `unreachable!` or `assert!` with a
// message, a poisoned lock is recovered by `lock`), and a clone of an `Arc` or `Rc` is
// written `Arc::clone(&x)`. Tests are exempt through `clippy.toml`.
#![warn(clippy::unwrap_used, clippy::expect_used, clippy::clone_on_ref_ptr)]

pub mod classic;
pub mod files;
pub mod find;
mod headset;
pub mod nal;
pub mod pc;

use std::sync::{Mutex, MutexGuard, PoisonError};

use prostir_proto::link::{RecordReceiver, RecordSender};

/// `m` locked, also when a thread panicked while holding it: a fake that a test is
/// driving should show that thread's failure once, not turn it into a panic in every
/// thread that shares the lock (what these locks hold is counts, flags and handles,
/// each assigned whole).
pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The halves of a link with its lanes shuffled with `seed` (see
/// `prostir_proto::link::shuffle`), after the version handshake.
#[cfg(feature = "shuffle")]
fn shuffled(
    sender: Box<dyn RecordSender>,
    mut receiver: Box<dyn RecordReceiver>,
    seed: u64,
    idle: std::time::Duration,
) -> std::io::Result<(Box<dyn RecordSender>, Box<dyn RecordReceiver>)> {
    use prostir_proto::link::shuffle;
    receiver = shuffle::receiver(receiver, seed.rotate_left(32));
    receiver.set_idle_limit(Some(idle));
    Ok((shuffle::sender(sender, seed), receiver))
}

/// Without the feature `shuffle`, a test that asks for it is told so.
#[cfg(not(feature = "shuffle"))]
fn shuffled(
    _sender: Box<dyn RecordSender>,
    _receiver: Box<dyn RecordReceiver>,
    _seed: u64,
    _idle: std::time::Duration,
) -> std::io::Result<(Box<dyn RecordSender>, Box<dyn RecordReceiver>)> {
    Err(std::io::Error::other(
        "the testkit was built without its feature shuffle",
    ))
}

pub use headset::{
    Arrival, ConnectError, CursorAt, FIRST_VOLUME, FakeHeadset, Keys, Stream, VOLUME_STEPS, View,
    sample_scene, stepped,
};
