//! Which of the headset's `Arrange`s the desktop's layout answers (`Displays.arranged`,
//! see `PROTOCOL.md`, "Layout"): the PC alone lays its desktop out, and the headset
//! shows its own plan on its map only until the `desk` it is told answers the newest
//! `Arrange` it sent.

/// The headset's newest `Arrange` and the newest one answered. `M` is a moment in
/// what the desktop's worker was handed over (`worker::Mark`).
#[derive(Debug, Clone, Copy)]
pub struct Arranged<M> {
    /// Taken and not answered yet: its `seq`, and the moment the desktop's layout
    /// answers it once the worker did all it was handed over by then.
    asked: Option<(u32, M)>,
    /// What `Displays.arranged` says.
    answered: u32,
}

impl<M> Default for Arranged<M> {
    fn default() -> Self {
        Self {
            asked: None,
            answered: 0,
        }
    }
}

impl<M: Copy> Arranged<M> {
    /// `Arrange` `seq` came, everything it changed handed over to the worker by `mark`
    /// (nothing, for a guest's or one that changed nothing).
    pub fn asked(&mut self, seq: u32, mark: M) {
        self.asked = Some((seq, mark));
    }

    /// The `seq` the desktop's layout answers now that `did` says what the worker did:
    /// the newest `Arrange` once the worker did all it was handed over with it, else
    /// the one answered before.
    pub fn answered(&mut self, did: impl Fn(M) -> bool) -> u32 {
        if let Some((seq, mark)) = self.asked
            && did(mark)
        {
            self.answered = seq;
            self.asked = None;
        }
        self.answered
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An `Arrange` is answered only once the worker did what was handed over with it,
    /// so the `desk` that comes with the answer is the layout made after it: never at
    /// once, never by an earlier layout.
    #[test]
    fn an_arrange_is_answered_once_the_worker_laid_it_out() {
        let mut a = Arranged::<u64>::default();
        assert_eq!(a.answered(|_| true), 0, "none yet");
        // Handed over as the worker's 4th thing; it did 3 so far.
        a.asked(1, 4);
        let done = 3;
        assert_eq!(a.answered(|m| done >= m), 0, "not laid out yet");
        let done = 4;
        assert_eq!(a.answered(|m| done >= m), 1);
        // A newer one, while the worker is still at 4: the answer stays at 1.
        a.asked(2, 6);
        assert_eq!(a.answered(|m| done >= m), 1);
        // One that changed nothing (nothing handed over since): answered with the next
        // look, once the 6th is done.
        a.asked(3, 6);
        let done = 6;
        assert_eq!(a.answered(|m| done >= m), 3);
        assert_eq!(a.answered(|_| false), 3, "an answer stays");
    }
}
