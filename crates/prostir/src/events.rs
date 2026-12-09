//! The one channel into the control loop (`main.rs`): every thread with something for
//! it (the listening socket, a connection being set up, a session's reader, the tray,
//! the local API, the signals) sends an [`Event`], and the control loop alone acts on
//! them. It waits for the next event or its next deadline, whichever comes first, and
//! without a session it has no deadline: it sleeps until something happens.
//!
//! The channel has no bound: events are small, and what is big (frames, sound, the
//! microphone's slices inside `Headset`) is few per event.

use std::net::SocketAddr;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Instant;

use prostir_proto::ClientMsg;
use prostir_proto::state::Part;

use crate::api::{Reply, Request};
use crate::pairing;
use crate::platform::TrayCommand;
use crate::platform::sound::SoundEvent;

/// A session's number, new for every connection: a message of a session that ended
/// (or was replaced) is never taken for one of the next.
pub type SessionId = u64;

/// What happened, for the control loop.
pub enum Event {
    /// A connection is set up and trusted, and its headset asked to open a session.
    Accepted(Box<Accepted>),
    /// A message from the headset of a session, with when it came (`Ping`, `Pong` and
    /// `FrameShown` are answered in the session's reader and never come here).
    Headset(SessionId, Instant, ClientMsg),
    /// The sound system changed: the headset's device moved, or a program began or
    /// stopped recording from the headset microphone.
    Sound(SoundEvent),
    /// A session's connection ended: its end (`UnexpectedEof`), silence (`TimedOut`),
    /// or an error. Nothing more comes from it.
    SessionEnded(SessionId, std::io::Error),
    /// An item of the tray.
    Tray(TrayCommand),
    /// A request of the local API (`prostir ctl`, the settings window, D-Bus), and
    /// where its reply goes.
    Ctl(Request, Reply),
    /// The PC began or stopped showing a pairing code, or a headset began or stopped
    /// waiting for its code to be typed in the settings window.
    Pairing,
    /// The headset with key `key` paired, named so (empty: no name given): trusted
    /// from now on, and the pairing window closes.
    Paired { key: [u8; 32], name: String },
    /// A pairing attempt failed: the codes did not match.
    WrongCode,
    /// A headset that is not one of this PC's asked for it (`crate::find`).
    Asked(crate::find::Asker),
    /// The notice of a new headset nearby: its button was pressed (`true`), or it is
    /// gone.
    Notice(bool),
    /// The notice asking whether the headset with this key may use the mouse and
    /// keyboard: allowed (`Some(true)`), not now (`Some(false)`), or gone without an
    /// answer (the tray and the settings window still ask).
    InputAnswer([u8; 32], Option<bool>),
    /// The settings window came onto the session bus (`true`) or left it: while it is
    /// there, the program stays.
    Window(bool),
    /// The desktop's worker did something (see `worker`): which worker, and what.
    Desk(u64, crate::worker::Done),
    /// The sound thread made or let go of the sound or the microphone (see
    /// `worker/sound.rs`): whose (the desktop worker's number), and what.
    SoundDevices(u64, crate::worker::sound::SoundDone),
    /// What the person is to hear of the input from the headset (`crate::input`): told
    /// the headsets with the right to it.
    Input(crate::input::News),
    /// A keyframe was asked of stream `id` while its screen is still: its source is to
    /// send a picture now (see `Router::keyframe_asked`).
    StillPicture(crate::screen::ScreenId),
    /// Stream `id` is larger than every headset with a session decodes, as the router
    /// found when its encoder said its size (on the encoder's thread) or the headsets
    /// changed: its display is to stand failed (see `Displays::too_big`).
    TooBig(crate::screen::ScreenId),
    /// A signal asked the program to quit.
    Quit,
}

impl Event {
    /// Whether an event of this kind can change what the control loop's pass publishes
    /// (the state for the headsets, the desktop, the tray and the local API). The pass
    /// builds and compares all of it, so it runs only after an event for which this is
    /// true, or when a deadline falls due.
    ///
    /// Decided by the kind alone, here: a kind that is not named is taken to change
    /// something, so a new event never goes unpublished by accident. Only these do not:
    ///
    /// - `MouseTo`, which the headset sends up to once a frame: it moves the pointer
    ///   through the input thread and changes nothing the pass looks at (where the
    ///   pointer is, is read from the desktop on the control loop's own clock).
    /// - `FrameShown`, the headset's note of a frame it showed: the session's reader
    ///   takes it for the router and it never reaches the loop, so it only costs a pass
    ///   if a future path sends it here.
    ///
    /// Everything else keeps its pass, also a button, the wheel and a touch: they are
    /// the rare, deliberate input (a click can focus another window, and a headset
    /// without the input right asks the person at the PC when it presses), and only
    /// the stream of pointer positions is the cost worth saving.
    ///
    /// A `MouseTo` from a headset without the input right asks the person at the PC
    /// too, which the tray and the settings window show; the loop sees that from the
    /// session's answer (see `Brain::handle`).
    pub fn may_change_published_state(&self) -> bool {
        !matches!(
            self,
            Event::Headset(
                _,
                _,
                ClientMsg::MouseTo { .. } | ClientMsg::FrameShown { .. }
            )
        )
    }
}

/// A connection ready for its session.
pub struct Accepted {
    pub conn: pairing::Connection,
    /// The parts of the headset's state its `Open` carried.
    pub open: Vec<Part>,
    pub from: SocketAddr,
}

/// Where a thread sends what happened. Every thread has its own (it is cloned).
#[derive(Clone)]
pub struct EventSink(Sender<Event>);

impl EventSink {
    /// Sends `event`; `false` once the control loop is gone (the program quits).
    pub fn send(&self, event: Event) -> bool {
        self.0.send(event).is_ok()
    }

    /// Sends an item of the tray.
    pub fn tray(&self, command: TrayCommand) -> bool {
        self.send(Event::Tray(command))
    }
}

/// The channel: the sinks for the threads, and the control loop's end.
pub fn channel() -> (EventSink, Receiver<Event>) {
    let (tx, rx) = mpsc::channel();
    (EventSink(tx), rx)
}

#[cfg(test)]
mod tests {
    use prostir_proto::input::{Button, TouchPhase};
    use prostir_proto::state::{DisplayId, Gen};

    use super::*;

    fn of_headset(msg: ClientMsg) -> Event {
        Event::Headset(1, Instant::now(), msg)
    }

    /// The pass is skipped for the pointer's positions and the notes of shown frames
    /// and for nothing else: not for the input that looks the same (a click, the
    /// wheel, a finger), not for the rest of a headset's messages, not for any other
    /// kind of event.
    #[test]
    fn only_pointer_positions_and_shown_frames_skip_the_pass() {
        let id = DisplayId(1);
        for msg in [
            ClientMsg::MouseTo { id, u: 1, v: 2 },
            ClientMsg::FrameShown {
                id,
                generation: Gen(3),
                seq: 7,
            },
        ] {
            assert!(!of_headset(msg).may_change_published_state());
        }
        for msg in [
            ClientMsg::MouseButton {
                id,
                u: 1,
                v: 2,
                button: Button::Left,
                down: true,
            },
            ClientMsg::MouseScroll { id, dx: 0, dy: 120 },
            ClientMsg::Touch {
                id,
                slot: 0,
                u: 1,
                v: 2,
                phase: TouchPhase::Down,
            },
            ClientMsg::Gaze {
                display: Some(id),
                u: 1,
                v: 2,
            },
            ClientMsg::RequestKeyframe {
                id,
                generation: Gen(3),
            },
            ClientMsg::Asleep,
            ClientMsg::Goodbye { reason: 0 },
        ] {
            let name = format!("{msg:?}");
            assert!(of_headset(msg).may_change_published_state(), "{name}");
        }
        for event in [
            Event::Window(true),
            Event::Pairing,
            Event::WrongCode,
            Event::Notice(true),
            Event::Quit,
        ] {
            assert!(event.may_change_published_state());
        }
    }
}
