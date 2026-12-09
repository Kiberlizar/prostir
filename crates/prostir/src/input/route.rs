//! The input route: a headset's input (`MouseTo`, its buttons, the wheel, touches)
//! goes from its session's reader straight to the input thread, never through the
//! control loop, whose pass may keep it waiting.
//!
//! What the input may do stays the control loop's to decide. For each session it
//! keeps an [`InputRoute`], a snapshot of what the reader needs: where each display
//! shown to the headsets is on the desktop, whether the session has the input right,
//! and whether its headset is worn. The session publishes a new one
//! ([`Route::publish`]) as soon as one of these changes, and closes the route as it
//! ends; the reader only reads it ([`Route::carry`]).
//!
//! Why a right taken away holds from the next event on: the reader looks at the
//! snapshot and hands the event to the input thread while it holds the route's lock,
//! and the control loop replaces the snapshot under the same lock. So an event the
//! reader takes after the snapshot was replaced is checked against the new one, and an
//! event checked against the old one is already in the input thread's queue by then,
//! ahead of whatever the control loop sends after publishing. The control loop
//! publishes first and lets go of what the session holds after (`Ev::Release`: its
//! right taken away, its headset taken off, its end), so nothing pressed under the old
//! snapshot is left pressed behind the release.
//!
//! The headset's own `Presence` is not input: it goes through the control loop, which
//! publishes the new snapshot when it takes it. So for one turn of the loop the route
//! is behind what the headset said: input that follows `worn: true` is dropped until
//! then, and input that follows `worn: false` is still let through until then, and let
//! go with everything else as the loop takes the headset off.
//!
//! Moves are many and only the newest counts: the input thread keeps a few and drops
//! the rest. Every other event holds one of the session's places in the input thread's
//! queue (`input::INPUT_IN_FLIGHT`) until the thread acted on it, and the reader waits
//! for a place before it takes the route's lock, so a headset that sends buttons, the
//! wheel or touches faster than the desktop takes them waits on itself.
//!
//! A headset without the right that tries to use the mouse is said to the control loop
//! once for each snapshot ([`Carried::Wish`]), which asks the person at the PC (see
//! `allow_input`): not once for each of the many moves a second.
//!
//! Nothing here allocates for an event: the snapshot is read in place under the lock,
//! and a display's output name is shared ([`OutputKey`] is reference-counted).

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;

use prostir_proto::ClientMsg;
use prostir_proto::state::{DeskRect, DisplayId};

use super::{Ev, InputSender};
use crate::events::{InFlight, SessionId};
use crate::locks::{Level, Ordered};
use crate::platform::{OutputKey, Sides, Spot};
use crate::screen::ScreenId;

/// Where a display shown to the headsets is on the desktop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// Its output.
    pub output: OutputKey,
    /// Where it is on the desktop.
    pub rect: DeskRect,
    /// The whole desktop around it.
    pub desk: DeskRect,
    /// Its sides no other output is against.
    pub open: Sides,
}

impl Place {
    /// The point `u`, `v` across the display's image (0..=65535 from the top left) on
    /// the desktop: the middle of its first pixel to the middle of its last, as
    /// `CursorAt` says it back (see `cursor.rs`).
    pub fn spot(&self, u: u16, v: u16) -> Spot {
        let at = crate::cursor::point_of;
        Spot {
            x: at(self.rect.x, self.rect.w, u),
            y: at(self.rect.y, self.rect.h, v),
            output: self.output.clone(),
            rect: self.rect,
            desk: self.desk,
            open: self.open,
        }
    }
}

/// Where each display shown to the headsets is on the desktop.
pub type Places = BTreeMap<ScreenId, Place>;

/// What a session's reader needs to know to hand its input on, as the control loop
/// last published it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputRoute {
    /// The displays shown to the headsets, on the desktop (shared by every session).
    pub places: Arc<Places>,
    /// The session has the input right.
    pub input: bool,
    /// Its headset is on the head.
    pub worn: bool,
}

/// What came of a headset's input event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Carried {
    /// Handed to the input thread.
    Sent,
    /// Refused: no input right. The first such event since the snapshot changed, which
    /// the control loop is to hear of.
    Wish,
    /// Refused, or on a display that is not there (any more), and nothing to say.
    Dropped,
}

/// One session's route: its snapshot, which the control loop replaces and its reader
/// reads, and where the input thread takes events.
pub struct Route {
    now: Ordered<Now>,
    to: InputSender,
}

/// The snapshot, and whether the control loop heard of a refused event since it came.
struct Now {
    /// None before the first and after the session ended: nothing goes.
    route: Option<Arc<InputRoute>>,
    wished: bool,
}

impl Route {
    /// A route with no snapshot yet: nothing goes until the first is published.
    pub fn new(to: InputSender) -> Self {
        Self {
            now: Ordered::new(
                Level::Route,
                Now {
                    route: None,
                    wished: false,
                },
            ),
            to,
        }
    }

    /// The control loop's new snapshot, which holds from the reader's next event on
    /// (see the module). The same as the last one, nothing changes.
    pub fn publish(&self, route: InputRoute) {
        let mut now = self.now.lock();
        if now.route.as_deref() == Some(&route) {
            return;
        }
        let old = now.route.replace(Arc::new(route));
        now.wished = false;
        drop(now);
        // The old snapshot goes after the lock is let go.
        drop(old);
    }

    /// The session ended: nothing more goes, from the reader's next event on.
    pub fn close(&self) {
        let old = self.now.lock().route.take();
        drop(old);
    }

    /// Hands input event `msg` of session `from`, which came at `came`, to the input
    /// thread if the snapshot lets it through, holding `place` in its queue until the
    /// thread acted on it; else says why not (and the place is free again).
    pub fn carry(
        &self,
        from: SessionId,
        msg: &ClientMsg,
        came: Instant,
        place: Option<InFlight>,
    ) -> Carried {
        let mut now = self.now.lock();
        let Some(route) = now.route.as_deref() else {
            return Carried::Dropped;
        };
        if !route.input {
            return if std::mem::replace(&mut now.wished, true) {
                Carried::Dropped
            } else {
                Carried::Wish
            };
        }
        // Off the head nothing is pressed (and what was held was let go).
        if !route.worn {
            return Carried::Dropped;
        }
        match event(from, msg, came, &route.places) {
            // Sent while the lock is held: see the module.
            Some(ev) => {
                self.to.send(ev, place);
                Carried::Sent
            }
            None => Carried::Dropped,
        }
    }
}

/// The input thread's event for input message `msg` of session `from`, on `places`:
/// none for a move onto a display that is not there, or for a message that is not
/// input. A button or a finger on a display gone meanwhile still goes, with no spot,
/// so that it is let go.
fn event(from: SessionId, msg: &ClientMsg, came: Instant, places: &Places) -> Option<Ev> {
    let spot = |id: DisplayId, u, v| places.get(&ScreenId::from_wire(id)).map(|p| p.spot(u, v));
    Some(match *msg {
        ClientMsg::MouseTo { id, u, v } => Ev::To {
            from,
            at: spot(id, u, v)?,
        },
        ClientMsg::MouseButton {
            id,
            u,
            v,
            button,
            down,
        } => Ev::Button {
            from,
            at: spot(id, u, v),
            button: mouse_button(button),
            down,
        },
        ClientMsg::MouseScroll { dx, dy, .. } => Ev::Scroll {
            from,
            dx: dx.clamp(-SCROLL_MOST, SCROLL_MOST),
            dy: dy.clamp(-SCROLL_MOST, SCROLL_MOST),
        },
        ClientMsg::Touch {
            id,
            slot,
            u,
            v,
            phase,
        } => Ev::Touch {
            from,
            slot,
            phase: touch_phase(phase),
            at: spot(id, u, v),
            came,
        },
        _ => return None,
    })
}

/// The most of the wheel one `MouseScroll` turns, each way: 50 notches.
const SCROLL_MOST: i32 = 50 * prostir_proto::input::SCROLL_NOTCH;

/// The PC's button for the headset's.
fn mouse_button(b: prostir_proto::input::Button) -> crate::platform::MouseButton {
    use crate::platform::MouseButton;
    use prostir_proto::input::Button;
    match b {
        Button::Left => MouseButton::Left,
        Button::Right => MouseButton::Right,
        Button::Middle => MouseButton::Middle,
        Button::Back => MouseButton::Back,
        Button::Forward => MouseButton::Forward,
    }
}

fn touch_phase(p: prostir_proto::input::TouchPhase) -> crate::platform::TouchPhase {
    use crate::platform::TouchPhase;
    use prostir_proto::input::TouchPhase as Wire;
    match p {
        Wire::Down => TouchPhase::Down,
        Wire::Move => TouchPhase::Move,
        Wire::Up => TouchPhase::Up,
        Wire::Cancel => TouchPhase::Cancel,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::time::Duration;

    use prostir_proto::input::Button;

    use super::*;
    use crate::input::Watched;

    /// Display 1 on a desktop of its own, 640 by 480 at the top left.
    pub(crate) fn one_display() -> Arc<Places> {
        let rect = DeskRect {
            x: 0,
            y: 0,
            w: 640,
            h: 480,
        };
        let place = Place {
            output: OutputKey::new("Fake-1"),
            rect,
            desk: rect,
            open: Sides::default(),
        };
        Arc::new(Places::from([(ScreenId::from_wire(DisplayId(1)), place)]))
    }

    pub(crate) fn route_of(places: &Arc<Places>, input: bool, worn: bool) -> InputRoute {
        InputRoute {
            places: Arc::clone(places),
            input,
            worn,
        }
    }

    /// The pointer to the middle of display `id`.
    pub(crate) fn to(id: u32) -> ClientMsg {
        ClientMsg::MouseTo {
            id: DisplayId(id),
            u: 32768,
            v: 32768,
        }
    }

    fn press(id: u32) -> ClientMsg {
        ClientMsg::MouseButton {
            id: DisplayId(id),
            u: 0,
            v: 0,
            button: Button::Left,
            down: true,
        }
    }

    fn watched() -> (Route, Watched) {
        let (to, watched) = InputSender::watched();
        (Route::new(to), watched)
    }

    /// Nothing goes before the first snapshot; then only with the input right and the
    /// headset on the head, each from the next event on; a headset without the right
    /// is said to the control loop once for each snapshot; nothing goes after the end.
    #[test]
    fn the_snapshot_decides_what_goes() {
        let places = one_display();
        let (route, input) = watched();
        let now = Instant::now();
        assert_eq!(
            route.carry(1, &to(1), now, None),
            Carried::Dropped,
            "no snapshot"
        );

        route.publish(route_of(&places, false, true));
        assert_eq!(route.carry(1, &to(1), now, None), Carried::Wish);
        assert_eq!(
            route.carry(1, &press(1), now, None),
            Carried::Dropped,
            "said once"
        );
        // The same snapshot again changes nothing, nor says it again.
        route.publish(route_of(&places, false, true));
        assert_eq!(route.carry(1, &to(1), now, None), Carried::Dropped);
        assert_eq!(input.next(), None, "nothing went without the right");

        route.publish(route_of(&places, true, true));
        assert_eq!(route.carry(1, &to(1), now, None), Carried::Sent);
        match input.next() {
            Some(Ev::To { from: 1, at }) => {
                assert_eq!((at.x.round(), at.y.round()), (320.0, 240.0));
                assert_eq!(at.output.as_str(), "Fake-1");
            }
            other => panic!("{other:?}"),
        }

        // Taken away: the next event already does not go, and the loop hears of it.
        route.publish(route_of(&places, false, true));
        assert_eq!(route.carry(1, &press(1), now, None), Carried::Wish);
        assert_eq!(input.next(), None);

        // Off the head: nothing goes, and there is nothing to ask.
        route.publish(route_of(&places, true, false));
        assert_eq!(route.carry(1, &press(1), now, None), Carried::Dropped);
        assert_eq!(input.next(), None);

        route.publish(route_of(&places, true, true));
        route.close();
        assert_eq!(
            route.carry(1, &press(1), now, None),
            Carried::Dropped,
            "ended"
        );
        assert_eq!(input.next(), None);
    }

    /// A move onto a display that is not there goes nowhere; a button there still
    /// goes, without a spot, so that it is let go; the wheel goes as far as it may.
    #[test]
    fn events_on_displays_that_are_not_there() {
        let (route, input) = watched();
        route.publish(route_of(&one_display(), true, true));
        let now = Instant::now();
        assert_eq!(route.carry(1, &to(2), now, None), Carried::Dropped);
        assert_eq!(route.carry(1, &press(2), now, None), Carried::Sent);
        assert!(matches!(
            input.within(Duration::ZERO),
            Some(Ev::Button {
                at: None,
                down: true,
                ..
            })
        ));
        let wheel = ClientMsg::MouseScroll {
            id: DisplayId(2),
            dx: i32::MAX,
            dy: -3,
        };
        assert_eq!(route.carry(1, &wheel, now, None), Carried::Sent);
        assert_eq!(
            input.next(),
            Some(Ev::Scroll {
                from: 1,
                dx: SCROLL_MOST,
                dy: -3
            })
        );
        assert_eq!(
            route.carry(1, &ClientMsg::Asleep, now, None),
            Carried::Dropped
        );
    }
}
