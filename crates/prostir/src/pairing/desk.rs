//! The pairing desk: which connection pairs now and which wait for their turn, how
//! pairing slows down after wrong codes, the code the PC shows, and where a code typed
//! in the settings window goes. The control loop owns it (`Brain::pairing`) and alone
//! changes it; the tray and the local API read the code and the headset waiting from
//! it. A connection being set up asks for its turn with `Event::PairTurn` and hears
//! the answer on its own channel: a [`Ticket`] (its turn), [`Turn::Busy`],
//! [`Turn::Paused`] or [`Turn::Closed`]. A headset gets its turn only while the
//! pairing window is open (the `Door`'s, which the control loop tells the desk of as
//! it opens and closes): one window pairs one headset, and opening it lifts the pause
//! after wrong codes. Its attempt ends with `Event::PairEnded`, sent by the ticket,
//! also when the ticket is dropped without saying how it ended (an error, a panic):
//! one attempt at a time, so the wrong codes counted before each attempt hold for
//! every connection, and a ticket goes with the thread of its connection.
//!
//! Nothing here reads the clock: the time comes in as `now`. Nothing here waits
//! either: every answer goes out with `try_send` to a channel with room for it.

use std::collections::VecDeque;
use std::net::IpAddr;
use std::sync::mpsc::{Sender, SyncSender, TrySendError};
use std::time::{Duration, Instant};

use prostir_proto::link::Closer;
use prostir_proto::secure;

use super::limiter::Limiter;
use crate::events::{Event, EventSink};
use crate::platform::sockets::Waker;

/// A code made on the PC stays the same for this long, however many attempts use it.
pub(super) const CODE_LIFETIME: Duration = Duration::from_secs(300);

/// How long a headset that asks to pair waits for the attempt of another connection to
/// end before it is told that another headset pairs: a headset that hung up and dials
/// again (the other way round) finds its earlier attempt ending as it comes.
pub(super) const PAIRING_HANDOVER: Duration = Duration::from_secs(1);

/// A headset turned away for its version is logged and shown once per version, and
/// at most once in this time whatever versions a peer claims.
const TELL_AGAIN_AFTER: Duration = Duration::from_secs(600);

/// What a connection asks for when its headset asks to pair.
pub struct Ask {
    /// The headset's key, from the handshake.
    pub key: [u8; 32],
    /// Where the connection comes from.
    pub from: IpAddr,
    /// The headset shows the code and the PC asks for it (`PairBegin::headset_shows`).
    pub headset_shows: bool,
    /// The headset's name, cleaned (empty: it gave none).
    pub name: String,
    /// Where a code typed in the settings window goes, should the PC wait for one
    /// there (the headset shows its code while the window is on the bus); none where
    /// the connection cannot wait for it (no [`Waker`] on this system).
    pub typed_to: Option<TypedTo>,
    /// Closes the connection: how the person at the PC stops its attempt.
    pub stop: Closer,
}

/// Where a code typed in the settings window goes: the channel of the connection that
/// waits for it, and what wakes that connection's thread. Dropped, it wakes the thread
/// too, which then finds no code will come (the window left, the attempt ended).
pub struct TypedTo {
    // Field order matters: the channel closes before the thread is woken.
    pub to: Sender<String>,
    pub waker: Waker,
}

/// The answer to a connection that asks for its turn to pair.
pub enum Turn {
    /// Its turn: the ticket says where the code comes from, and ends the attempt.
    Go(Ticket),
    /// Another headset pairs.
    Busy,
    /// Attempts wait after wrong codes, this long still.
    Paused(Duration),
    /// The pairing window is closed: no attempt, nothing counted.
    Closed,
}

/// Where the code of an attempt comes from.
pub enum Code {
    /// The PC shows its own code (`123456`), which the headset asks the person for.
    /// `new` when made for this attempt: shown in a notification, once per code.
    Shown { code: String, new: bool },
    /// The headset shows its code: the person at the PC types it in a dialog.
    Dialog,
    /// The headset shows its code: the person types it in the settings window, and it
    /// comes through the connection's [`TypedTo`].
    Window,
}

/// How a pairing attempt ended.
pub enum Outcome {
    /// The codes matched: the headset with key `key`, named so (empty: no name given),
    /// is trusted from now on.
    Paired { key: [u8; 32], name: String },
    /// The codes did not match.
    WrongCode,
    /// No code was typed, the headset hung up, the exchange broke off: counted as a
    /// wrong code.
    Failed,
    /// Nothing was shown to anyone (the PC has no dialog for the code): not counted.
    NotAttempted,
}

/// A connection's turn to pair. It ends the attempt with [`Ticket::end`]; dropped
/// without that, it ends it as [`Outcome::Failed`] once its connection holds it
/// ([`Ticket::hold`]), and as [`Outcome::NotAttempted`] before: a turn that never
/// reached its connection (it stopped waiting for the control loop) is no attempt.
pub struct Ticket {
    number: u64,
    code: Code,
    events: EventSink,
    ended: bool,
    held: bool,
}

impl Ticket {
    /// The connection holds its turn now: dropped from here on, the ticket ends the
    /// attempt as failed.
    pub fn hold(&mut self) {
        self.held = true;
    }

    /// Where this attempt's code comes from.
    pub fn code(&self) -> &Code {
        &self.code
    }

    /// The attempt ended so: the control loop is told. `false` once it is gone (the
    /// program quits).
    pub fn end(mut self, outcome: Outcome) -> bool {
        self.ended = true;
        self.events.send(Event::PairEnded {
            ticket: self.number,
            outcome,
        })
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        if !self.ended {
            let outcome = if self.held {
                Outcome::Failed
            } else {
                Outcome::NotAttempted
            };
            self.events.send(Event::PairEnded {
                ticket: self.number,
                outcome,
            });
        }
    }
}

/// The attempt that has the turn.
struct Attempt {
    ticket: u64,
    /// Who asks: its headset's key and its address.
    key: [u8; 32],
    from: IpAddr,
    /// The person at the PC stopped it.
    stopped: bool,
    /// Its headset's name, as the settings window shows it.
    name: String,
    /// Closes its connection.
    stop: Closer,
    /// The code the PC shows for it, as shown (`123 456`).
    shows: Option<String>,
    /// The headset that waits for its code to be typed in the settings window.
    window: Option<WindowCode>,
    /// Its connection is to announce the PC's code in a notification (the first
    /// attempt to show it).
    announces: bool,
}

/// A headset waiting for its code to be typed in the settings window.
struct WindowCode {
    /// Where the code goes; none once one went.
    to: Option<TypedTo>,
}

/// The code the PC made.
struct PcCode {
    code: String,
    /// When it was made.
    at: Instant,
    /// Whether a connection announced it in a notification.
    announced: bool,
}

/// A connection waiting for its turn while another attempt has it.
struct Waiting {
    ask: Ask,
    reply: SyncSender<Turn>,
    /// When it stops waiting and is told that another headset pairs.
    until: Instant,
}

/// See the module's comment.
pub struct PairingDesk {
    limiter: Limiter,
    current: Option<Attempt>,
    /// In the order they asked.
    queue: VecDeque<Waiting>,
    /// The code the PC made: one for every attempt within its lifetime.
    pc_code: Option<PcCode>,
    /// Whether the settings window is on the bus: a code a headset shows is typed
    /// there, not in a dialog.
    window: bool,
    /// Whether the pairing window is open: only then a headset gets its turn.
    open: bool,
    /// Whom the person at the PC stopped since the pairing window opened: told that
    /// pairing is closed until it is opened again. Keys, and addresses but loopback
    /// (USB and the PC itself are everyone's).
    stopped: Vec<Stopped>,
    /// The number of the last ticket given.
    tickets: u64,
    /// The versions of headsets turned away that the person was told about, and when
    /// last.
    told: (Vec<String>, Option<Instant>),
    /// For the tickets.
    events: EventSink,
}

impl PairingDesk {
    /// Nobody pairs, no wrong code yet; tickets send their end to `events`.
    pub fn new(events: EventSink) -> Self {
        Self {
            limiter: Limiter::new(),
            current: None,
            queue: VecDeque::new(),
            pc_code: None,
            window: false,
            open: false,
            stopped: Vec::new(),
            tickets: 0,
            told: (Vec::new(), None),
            events,
        }
    }

    /// A connection asks for its turn at `now`: answered on `reply` at once when
    /// nobody pairs or the pairing window is closed, else once the attempt before it
    /// ends (or after [`PAIRING_HANDOVER`], that another headset pairs).
    pub fn ask(&mut self, ask: Ask, reply: SyncSender<Turn>, now: Instant) {
        if !self.takes(&ask) {
            let _ = reply.try_send(Turn::Closed);
        } else if self.current.is_some() {
            self.queue.push_back(Waiting {
                ask,
                reply,
                until: now + PAIRING_HANDOVER,
            });
        } else {
            self.answer(ask, &reply, now);
        }
    }

    /// The turn for `ask`, which nobody else has: the pairing window and the pause
    /// after wrong codes looked at now, so connections that waited for the turn do not
    /// slip past a pause the attempt before them set, nor into a window that closed
    /// (a headset paired).
    fn answer(&mut self, ask: Ask, reply: &SyncSender<Turn>, now: Instant) {
        if !self.takes(&ask) {
            let _ = reply.try_send(Turn::Closed);
            return;
        }
        if let Some(wait) = self.limiter.wait(now) {
            let _ = reply.try_send(Turn::Paused(wait));
            return;
        }
        let turn = Turn::Go(self.go(ask, now));
        // A connection that stopped waiting (the loop answered too late) never had
        // its turn: no attempt, nothing counted against its headset, and the code is
        // announced to the next.
        if let Err(
            TrySendError::Full(Turn::Go(mut ticket))
            | TrySendError::Disconnected(Turn::Go(mut ticket)),
        ) = reply.try_send(turn)
        {
            ticket.ended = true;
            let _ = self.ended(ticket.number, &Outcome::NotAttempted, now);
        }
    }

    /// Whether `ask` may have a turn: the pairing window is open, and the person at
    /// the PC did not stop it (its key or its address) since it opened.
    fn takes(&self, ask: &Ask) -> bool {
        self.open
            && !self.stopped.iter().any(|s| match s {
                Stopped::Key(key) => *key == ask.key,
                Stopped::From(ip) => *ip == ask.from,
            })
    }

    /// The attempt of `ask` begins at `now`: counted as a wrong code until it succeeds.
    fn go(&mut self, ask: Ask, now: Instant) -> Ticket {
        self.limiter.begin(now);
        self.tickets += 1;
        let name = if ask.name.is_empty() {
            crate::i18n::t("pc-pairing-headset").to_owned()
        } else {
            ask.name
        };
        let mut attempt = Attempt {
            ticket: self.tickets,
            key: ask.key,
            from: ask.from,
            stopped: false,
            name,
            stop: ask.stop,
            shows: None,
            window: None,
            announces: false,
        };
        let code = if !ask.headset_shows {
            let code = match &mut self.pc_code {
                Some(made) if now.saturating_duration_since(made.at) < CODE_LIFETIME => made,
                pc_code => pc_code.insert(PcCode {
                    code: secure::pairing_code(),
                    at: now,
                    announced: false,
                }),
            };
            let new = !code.announced;
            code.announced = true;
            attempt.announces = new;
            attempt.shows = Some(spaced(&code.code));
            Code::Shown {
                code: code.code.clone(),
                new,
            }
        } else if let Some(to) = ask.typed_to.filter(|_| self.window) {
            attempt.window = Some(WindowCode { to: Some(to) });
            Code::Window
        } else {
            Code::Dialog
        };
        self.current = Some(attempt);
        Ticket {
            number: self.tickets,
            code,
            events: self.events.clone(),
            ended: false,
            held: false,
        }
    }

    /// The attempt of ticket `ticket` ended at `now` so: the next connection waiting
    /// gets its turn. Whether the person at the PC is to be told now that attempts
    /// wait (once, at the first pause). An end of an attempt that is not the current
    /// one changes nothing.
    #[must_use]
    pub fn ended(&mut self, ticket: u64, outcome: &Outcome, now: Instant) -> bool {
        let Some(attempt) = self.current.take_if(|a| a.ticket == ticket) else {
            return false;
        };
        // Stopped by the person at the PC before the codes were compared: the headset
        // was told nothing, so no code was tried, and a pause it set would only keep
        // the right headset waiting.
        let outcome = match outcome {
            Outcome::Failed if attempt.stopped => &Outcome::NotAttempted,
            other => other,
        };
        let tell = match outcome {
            Outcome::Paired { .. } => {
                self.limiter.succeeded();
                // One window pairs one headset: the next asks for it again.
                self.open = false;
                // Used: a code that is not good any more is not in the way of a
                // screenshot either.
                self.pc_code = None;
                false
            }
            Outcome::WrongCode | Outcome::Failed => self.limiter.failed(now),
            Outcome::NotAttempted => {
                self.limiter.not_attempted();
                // Its code was not shown to anyone: the next attempt announces it.
                if attempt.announces
                    && let Some(code) = &mut self.pc_code
                {
                    code.announced = false;
                }
                false
            }
        };
        self.next(now);
        tell
    }

    /// Gives the turn to the first connection waiting, if nobody has it.
    fn next(&mut self, now: Instant) {
        while self.current.is_none() {
            let Some(waiting) = self.queue.pop_front() else {
                return;
            };
            self.answer(waiting.ask, &waiting.reply, now);
        }
    }

    /// When the first connection waiting for its turn stops waiting.
    pub fn due(&self) -> Option<Instant> {
        self.queue.iter().map(|w| w.until).min()
    }

    /// The connections that waited for their turn until `now` are told that another
    /// headset pairs.
    pub fn expire(&mut self, now: Instant) {
        self.queue.retain(|w| {
            let over = now >= w.until;
            if over {
                let _ = w.reply.try_send(Turn::Busy);
            }
            !over
        });
    }

    /// The settings window came onto the bus (`true`) or left it: a code a headset
    /// shows is typed there from now on, or not. Whether a headset that waited for
    /// its code there waits no more (its connection is told no code was typed).
    pub fn window(&mut self, on: bool) -> bool {
        self.window = on;
        !on && self
            .current
            .as_mut()
            .and_then(|a| a.window.take())
            .is_some()
    }

    /// The pairing window opened, or opened again: a headset may have its turn, and
    /// the pause after wrong codes is lifted, the person at the PC asking to pair now.
    pub fn pairing_opened(&mut self) {
        self.open = true;
        self.stopped.clear();
        self.limiter.lift();
    }

    /// The pairing window closed: a headset that asks from now on is told so, and
    /// so are the connections waiting for their turn. An attempt under way goes on.
    pub fn pairing_closed(&mut self) {
        self.open = false;
        for waiting in self.queue.drain(..) {
            let _ = waiting.reply.try_send(Turn::Closed);
        }
    }

    /// The person at the PC stops the attempt that has the turn: its connection is
    /// closed, and the attempt ends once its thread finds that, not counted as a wrong
    /// code. Its headset, by key and by address, is told that pairing is closed until
    /// the pairing window opens again; the window stays as it is. Whether an attempt
    /// had the turn.
    pub fn stop_attempt(&mut self) -> bool {
        let Some(attempt) = &mut self.current else {
            return false;
        };
        // No code goes to it any more, and the window stops showing it at once.
        attempt.window = None;
        attempt.stopped = true;
        attempt.stop.close();
        self.stopped.push(Stopped::Key(attempt.key));
        if !attempt.from.is_loopback() {
            self.stopped.push(Stopped::From(attempt.from));
        }
        true
    }

    /// The code a headset shows, typed in the settings window: `false` when no
    /// headset waits for one (or one was typed for it already).
    pub fn type_code(&mut self, code: String) -> bool {
        let Some(to) = self
            .current
            .as_mut()
            .and_then(|a| a.window.as_mut())
            .and_then(|w| w.to.take())
        else {
            return false;
        };
        let sent = to.to.send(code).is_ok();
        // Let go of, it wakes the connection's thread, which finds the code.
        drop(to);
        sent
    }

    /// Whether an attempt has the turn or a connection waits for it.
    #[cfg(test)]
    pub fn busy(&self) -> bool {
        self.current.is_some() || !self.queue.is_empty()
    }

    /// Until when the program must not leave when idle: the wrong codes counted are
    /// remembered until the longest pause after the last of them is over, or a fresh
    /// start would forget them (see `Limiter::remember_until`).
    pub fn remember_until(&self) -> Option<Instant> {
        self.limiter.remember_until()
    }

    /// The name of the headset waiting for its code to be typed in the settings
    /// window.
    pub fn code_for(&self) -> Option<String> {
        self.current
            .as_ref()
            .filter(|a| a.window.is_some())
            .map(|a| a.name.clone())
    }

    /// The name of the headset whose attempt has the turn.
    pub fn pairing_now(&self) -> Option<String> {
        self.current.as_ref().map(|a| a.name.clone())
    }

    /// The pairing code the PC shows now, as shown (`123 456`).
    pub fn code_shown(&self) -> Option<String> {
        self.current.as_ref().and_then(|a| a.shows.clone())
    }

    /// Whether a pairing code of the PC is good at `now`: shown, or made less than
    /// [`CODE_LIFETIME`] ago and not used yet. After the attempt that showed it ended,
    /// a notification with it may still be on the screen, and the headset can still
    /// be given it.
    pub fn code_alive(&self, now: Instant) -> bool {
        self.code_shown().is_some()
            || self
                .pc_code
                .as_ref()
                .is_some_and(|made| now.saturating_duration_since(made.at) < CODE_LIFETIME)
    }

    /// A headset of version `app` was turned away at `now`: whether the person at the
    /// PC is to be told (and the log to say it), once per version and at most once in
    /// [`TELL_AGAIN_AFTER`] whatever versions a peer claims, not on every attempt to
    /// reconnect.
    pub fn turned_away(&mut self, app: &str, now: Instant) -> bool {
        let (versions, last) = &mut self.told;
        let quiet = last.is_some_and(|t| now.saturating_duration_since(t) < TELL_AGAIN_AFTER);
        let first = !quiet && !versions.iter().any(|v| v == app);
        if first {
            versions.push(app.to_owned());
            *last = Some(now);
        }
        first
    }
}

/// A headset the person at the PC stopped: by its key, or by its address.
enum Stopped {
    Key([u8; 32]),
    From(IpAddr),
}

/// A code as shown to the person: `123 456`.
pub(super) fn spaced(code: &str) -> String {
    match code.split_at_checked(3) {
        Some((a, b)) => format!("{a} {b}"),
        None => code.to_owned(),
    }
}

#[cfg(test)]
mod tests;
