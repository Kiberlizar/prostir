//! When the encoders are asked for keyframes for the headsets: what the router says of
//! a stream goes into the control loop's decision (`crate::keyframes`), and the
//! decision comes out as an ask of the stream's encoder.

use super::*;
use crate::events::SessionId;
use crate::keyframes::Facts;

impl Displays {
    /// The headset asked for a keyframe of stream `id`: asked of its encoder now, or
    /// once a keyframe asked for a moment ago is far enough behind (see
    /// [`Displays::keyframes_due`]).
    pub fn keyframe_asked(&mut self, id: ScreenId) {
        let Some(facts) = self.keyframe_facts(id) else {
            return;
        };
        if self.keyframes.headset_asked(id, Instant::now(), &facts) {
            self.ask_keyframe(id, &facts);
        }
    }

    /// The router found the headset of `session` waiting for a keyframe of stream `id`
    /// since `since`: asked for now if the stream may, else once it may.
    pub fn keyframe_waits(&mut self, session: SessionId, id: ScreenId, since: Instant) {
        self.keyframes.waits(session, id, since);
        self.keyframes_decide(id, Instant::now());
    }

    /// On a pass of the control loop: the keyframes whose time came.
    pub fn keyframes_in_time(&mut self) {
        let now = Instant::now();
        for id in self.keyframes.due_streams(now) {
            self.keyframes_decide(id, now);
        }
    }

    /// When a keyframe that waits is next to be looked at: the control loop wakes then.
    pub fn keyframes_due(&self) -> Option<Instant> {
        self.keyframes.due(Instant::now())
    }

    /// The session of `session` ended: nothing waits for its headset any more.
    pub fn keyframes_detach(&mut self, session: SessionId) {
        self.keyframes.forget(session);
    }

    /// Decides stream `id` at `now`, and asks its encoder if the decision says so.
    fn keyframes_decide(&mut self, id: ScreenId, now: Instant) {
        let facts = self.keyframe_facts(id);
        if self.keyframes.decide(id, now, facts.as_ref())
            && let Some(facts) = &facts
        {
            self.ask_keyframe(id, facts);
        }
    }

    /// What the router says of stream `id`, and whether a keyframe of it still waits in
    /// the queue of each headset that waits for one, where others get it too (the only
    /// time that counts). Each outbox is read alone, after the stream's lock is let go.
    fn keyframe_facts(&self, id: ScreenId) -> Option<Facts> {
        let (mut facts, outboxes) = self.router.keyframe_facts(id)?;
        if facts.takers.len() > 1 {
            for (taker, outbox) in facts.takers.iter_mut().zip(&outboxes) {
                taker.queued = taker.waits && outbox.keyframe_waiting(id.wire());
            }
        }
        Some(facts)
    }

    /// Asks the encoder of stream `id` for a keyframe; on a still screen, which sends
    /// nothing until its keepalive, for its picture too, or it starts over to send it
    /// (see [`Displays::fresh_picture`]).
    fn ask_keyframe(&mut self, id: ScreenId, facts: &Facts) {
        let still = !facts.flowing;
        self.router.ask_keyframe(id, still);
        if still {
            self.fresh_picture(id);
        }
    }
}
