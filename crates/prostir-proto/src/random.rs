//! Random bytes for secrets, nonces and codes, from the system.

/// Fills `out` with random bytes from the system. A system that gives none cannot make
/// a key, a nonce or a code that is safe to use, and a fallback to something weaker
/// would go unseen, so this stops the program and says why.
pub(crate) fn fill(out: &mut [u8]) {
    if let Err(why) = getrandom::fill(out) {
        panic!("the system gives no random bytes: {why}");
    }
}
