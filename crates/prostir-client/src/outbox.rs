//! Messages from the headset to the PC, most important first. Sending only queues
//! them: one writer thread puts them on the network packet by packet, so the frame
//! loop, the microphone and the decoders never wait on Wi-Fi.
//!
//! Two classes, each in a lane of its own:
//! - control (requests, settings, the layout, pairing): always sent, in order;
//! - up streams (the microphone) and the "frame shown" acknowledgements: sent after
//!   control, and their data and acknowledgements dropped while the network is stuck
//!   (sound would be late anyway, the acknowledgements are for latency figures only);
//!   the start and end of an up stream go in the same lane, in order, and are never
//!   dropped.
//!
//! The input's small messages (the mouse, its buttons, the wheel, fingers), sent up to
//! once a frame, are written into the bodies of those sent before: queuing one takes
//! no new memory.

#![expect(
    clippy::disallowed_methods,
    reason = "the queue to the PC belongs to the network thread, part of the shell: it keeps the clock of its pings"
)]

use std::collections::VecDeque;
use std::io;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use prostir_proto::link::{Class, RecordSender};
use prostir_proto::packet::{Encoded, FRAGMENT, Outgoing, lane};
use prostir_proto::stats::{Histogram, Pings};
use prostir_proto::{ClientMsg, HeadsetGoodbye};

/// About 200 ms of microphone sound: more than that waiting means the network is
/// stuck, and sound that late is no use (the PC would play it that much behind).
pub const MAX_LOSSY: usize = 20;
/// In a session the headset pings the PC this often: for the round trip, and so the
/// connection never falls silent while it is fine.
pub const PING_EVERY: Duration = Duration::from_secs(1);

/// Messages that go in the sound lane.
fn in_sound_lane(msg: &ClientMsg) -> bool {
    matches!(
        msg,
        ClientMsg::Up { .. }
            | ClientMsg::UpStart { .. }
            | ClientMsg::UpEnd { .. }
            | ClientMsg::FrameShown { .. }
    )
}

/// The input's small messages, written into the bodies of those sent before.
fn is_input(msg: &ClientMsg) -> bool {
    matches!(
        msg,
        ClientMsg::MouseTo { .. }
            | ClientMsg::MouseButton { .. }
            | ClientMsg::MouseScroll { .. }
            | ClientMsg::Touch { .. }
    )
}

/// What a message may go through on the way (see [`Class`]): the microphone's sound
/// may be lost, only the newest acknowledgement counts, the rest must arrive. Those
/// that are not [`Class::Reliable`] cost little to lose when the network is stuck.
fn class(msg: &ClientMsg) -> Class {
    match msg {
        ClientMsg::Up { .. } => Class::Droppable,
        // One kind for each display: a newer acknowledgement of another display does
        // not make this one useless.
        ClientMsg::FrameShown { id, .. } => Class::Latest(id.0),
        _ => Class::Reliable,
    }
}

#[derive(Default)]
struct State {
    control: VecDeque<Encoded>,
    /// The sound lane's messages, each with its class: all but the reliable ones may
    /// be dropped.
    lossy: VecDeque<(Encoded, Class)>,
    pings: Pings,
    /// When the next ping is due; `None` until the session is open.
    next_ping: Option<Instant>,
    round_trip: Histogram,
    /// The most lossy messages waiting at once since the last look.
    lossy_max: usize,
    /// A goodbye is queued: control messages go out up to it, nothing else does.
    leaving: bool,
    closed: bool,
    /// Bodies of microphone slices sent, to be filled again (see
    /// [`Outbox::up_buffer`]).
    spare: Vec<Vec<u8>>,
    /// Bodies of the input's small messages sent, to be filled again.
    spare_input: Vec<Vec<u8>>,
}

/// How many bodies of microphone slices sent are kept to be filled again: as many as
/// may wait, and a few more on their way.
const SPARE_UP: usize = MAX_LOSSY + 4;
/// How many bodies of the input's small messages sent are kept: a few frames of them.
const SPARE_INPUT: usize = 16;

#[derive(Default)]
pub struct Outbox {
    state: Mutex<State>,
    ready: Condvar,
}

/// The lane the writer sends a packet in next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    Control,
    Lossy,
}

/// The messages the writer has started: at most one per lane.
#[derive(Default)]
pub struct Lanes {
    control: Option<Outgoing>,
    lossy: Option<Outgoing>,
}

impl Lanes {
    /// Sends the next packet in `pick`'s lane: the message, once that was its last
    /// packet (its body can be filled again, see [`Outbox::sent`]).
    pub fn send(&mut self, pick: Pick, tx: &mut dyn RecordSender) -> io::Result<Option<Encoded>> {
        let out = match pick {
            Pick::Control => &mut self.control,
            Pick::Lossy => &mut self.lossy,
        };
        if let Some(o) = out
            && o.send_next(tx, FRAGMENT)?
        {
            return Ok(out.take().map(Outgoing::into_message));
        }
        Ok(None)
    }
}

impl Outbox {
    /// Queues `msg`. With [`MAX_LOSSY`] waiting in the sound lane, a lossy message
    /// takes the place of the oldest lossy one there (the start and end of an up
    /// stream stay): what goes out after a stall is the newest sound. An error means
    /// the session is over, or the message cannot be sent at all.
    pub fn push(&self, msg: ClientMsg) -> io::Result<()> {
        let (sound, class) = (in_sound_lane(&msg), class(&msg));
        let is_lossy = class != Class::Reliable;
        let body = if is_input(&msg) {
            lock(&self.state).spare_input.pop()
        } else {
            None
        };
        let msg = msg.encode_into(body.unwrap_or_default())?;
        let mut s = lock(&self.state);
        if s.closed || s.leaving {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        if sound {
            if is_lossy && s.lossy.len() >= MAX_LOSSY {
                match s.lossy.iter().position(|(_, c)| *c != Class::Reliable) {
                    Some(oldest) => {
                        s.lossy.remove(oldest);
                    }
                    None => return Ok(()),
                }
            }
            s.lossy.push_back((msg, class));
            s.lossy_max = s.lossy_max.max(s.lossy.len());
        } else {
            s.control.push_back(msg);
        }
        self.ready.notify_one();
        Ok(())
    }

    /// An empty buffer for a slice of the microphone of `bytes`: one of the slices sent
    /// before when there is one, so recording needs no new memory for each.
    pub fn up_buffer(&self, bytes: usize) -> Vec<u8> {
        let spare = lock(&self.state).spare.pop();
        match spare {
            Some(mut b) => {
                b.clear();
                b.reserve(bytes);
                b
            }
            None => Vec::with_capacity(bytes),
        }
    }

    /// Message `msg` was sent: the body of a slice of the microphone, or of one of the
    /// input's small messages, is kept to be filled again.
    pub fn sent(&self, msg: Encoded) {
        let tag = msg.tag();
        if tag == ClientMsg::UP_TAG {
            let mut s = lock(&self.state);
            if s.spare.len() < SPARE_UP {
                s.spare.push(msg.into_body());
            }
        } else if ClientMsg::INPUT_TAGS.contains(&tag) {
            let mut s = lock(&self.state);
            if s.spare_input.len() < SPARE_INPUT {
                s.spare_input.push(msg.into_body());
            }
        }
    }

    /// The session is open: pings start.
    pub fn start_pings(&self) {
        let mut s = lock(&self.state);
        s.next_ping = Some(Instant::now());
        self.ready.notify_one();
    }

    /// The PC answered ping `seq`.
    pub fn pong(&self, seq: u32) {
        let mut s = lock(&self.state);
        if let Some(rtt) = s.pings.pong(seq, Instant::now()) {
            s.round_trip.add(rtt);
        }
    }

    /// The round trips since the last call.
    pub fn take_round_trips(&self) -> Histogram {
        std::mem::take(&mut lock(&self.state).round_trip)
    }

    /// The most microphone sound and acknowledgements waiting at once since the last
    /// call.
    pub fn take_lossy_max(&self) -> usize {
        std::mem::take(&mut lock(&self.state).lossy_max)
    }

    /// Ends the session on purpose: the control messages waiting go out, then a
    /// goodbye saying `reason`, and nothing else.
    pub fn say_goodbye(&self, reason: HeadsetGoodbye) {
        let mut s = lock(&self.state);
        if s.closed || s.leaving {
            return;
        }
        s.lossy.clear();
        if let Ok(goodbye) = (ClientMsg::Goodbye {
            reason: reason.code(),
        })
        .encode()
        {
            s.control.push_back(goodbye);
        }
        s.leaving = true;
        self.ready.notify_all();
    }

    /// Waits until the session is over (the reader saw the PC close the connection),
    /// at most `within`.
    pub fn wait_closed(&self, within: Duration) {
        let s = lock(&self.state);
        let _ = self.ready.wait_timeout_while(s, within, |s| !s.closed);
    }

    /// The writer sent the goodbye.
    pub fn said_goodbye(&self) -> bool {
        lock(&self.state).leaving
    }

    /// The session is over: nothing more is taken or sent.
    pub fn close(&self) {
        let mut s = lock(&self.state);
        s.closed = true;
        s.control.clear();
        s.lossy.clear();
        self.ready.notify_all();
    }

    /// The lane to send the next packet in, waiting until there is one; `None` once
    /// closed. A message taken from the queues moves into `lanes`.
    pub fn next(&self, lanes: &mut Lanes) -> Option<Pick> {
        let mut s = lock(&self.state);
        loop {
            if s.closed {
                return None;
            }
            if s.leaving {
                // Up to the goodbye, then done.
                return s.pick_control(lanes);
            }
            let now = Instant::now();
            if let Some(at) = s.next_ping
                && now >= at
            {
                s.next_ping = Some(now + PING_EVERY);
                let seq = s.pings.ping(now);
                if let Ok(ping) = (ClientMsg::Ping { seq }).encode() {
                    s.control.push_back(ping);
                }
            }
            if let Some(pick) = s.pick(lanes) {
                return Some(pick);
            }
            s = match s.next_ping {
                Some(at) => {
                    let wait = at.saturating_duration_since(now);
                    self.ready
                        .wait_timeout(s, wait)
                        .unwrap_or_else(PoisonError::into_inner)
                        .0
                }
                None => self.ready.wait(s).unwrap_or_else(PoisonError::into_inner),
            };
        }
    }
}

/// Takes a lock, also after a thread panicked while it held it. This is for the queue's
/// `State`, which has no rule between its fields that a change cut short breaks: what
/// a panic leaves is still a queue (at worst a ping or a message is lost), and the
/// frame loop must not end because the writer did.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl State {
    fn pick_control(&mut self, lanes: &mut Lanes) -> Option<Pick> {
        if lanes.control.is_none()
            && let Some(msg) = self.control.pop_front()
        {
            lanes.control = Some(Outgoing::new(lane::CONTROL, Class::Reliable, msg));
        }
        lanes.control.is_some().then_some(Pick::Control)
    }

    fn pick(&mut self, lanes: &mut Lanes) -> Option<Pick> {
        if let Some(pick) = self.pick_control(lanes) {
            return Some(pick);
        }
        if lanes.lossy.is_none()
            && let Some((msg, class)) = self.lossy.pop_front()
        {
            lanes.lossy = Some(Outgoing::new(lane::SOUND, class, msg));
        }
        lanes.lossy.is_some().then_some(Pick::Lossy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prostir_proto::link::memory;
    use prostir_proto::request::Request;
    use prostir_proto::state::{DisplayId, Gen, Presence, ReqId, UpFormat, UpKind};

    fn worn(worn: bool) -> ClientMsg {
        ClientMsg::Presence {
            part: Presence { worn },
        }
    }

    /// Sends everything waiting through a link and reads it back as the PC would.
    fn sent(o: &Outbox) -> Vec<(u8, ClientMsg)> {
        let (mut headset, mut pc) = memory::pair(4096);
        let mut lanes = Lanes::default();
        o.drain_into(&mut lanes, &mut *headset.sender);
        headset.closer.close();
        let mut asm = ClientMsg::assembler();
        asm.set_limits(ClientMsg::limits(true));
        let mut out = Vec::new();
        while let Ok(record) = pc.receiver.recv() {
            let lane = record[1];
            if let Some(m) = asm.push(record).unwrap() {
                out.push((lane, ClientMsg::from_message(m).unwrap().unwrap()));
            }
        }
        out
    }

    impl Outbox {
        /// Sends what is waiting, without blocking.
        fn drain_into(&self, lanes: &mut Lanes, tx: &mut dyn RecordSender) {
            loop {
                let pick = lock(&self.state).pick(lanes);
                match pick {
                    Some(pick) => {
                        if let Some(done) = lanes.send(pick, tx).unwrap() {
                            self.sent(done);
                        }
                    }
                    None => break,
                }
            }
        }
    }

    /// A slice of the microphone sent is filled again: no new memory for each.
    #[test]
    fn microphone_slices_are_filled_again() {
        let o = Outbox::default();
        let mut first = o.up_buffer(960);
        assert!(first.capacity() >= 960);
        first.resize(960, 0);
        let at = first.as_ptr();
        o.push(ClientMsg::Up {
            up: 0,
            seq: 0,
            at: 0,
            data: first,
        })
        .unwrap();
        o.push(worn(true)).unwrap();
        assert_eq!(sent(&o).len(), 2);
        let again = o.up_buffer(960);
        assert_eq!(again.as_ptr(), at, "the same memory");
        assert!(again.is_empty());
        // Only the microphone's: a control message's body is not kept.
        let fresh = o.up_buffer(960);
        assert_ne!(fresh.as_ptr(), at);
    }

    /// The input's small messages are written into the bodies of those sent: in
    /// order, as they were, and once one of each went out, with no more kept than a
    /// few.
    #[test]
    fn the_inputs_messages_are_filled_again() {
        use prostir_proto::input::{Button, TouchPhase};
        let o = Outbox::default();
        let id = DisplayId(3);
        let msgs = [
            ClientMsg::MouseTo { id, u: 1, v: 2 },
            ClientMsg::MouseButton {
                id,
                u: 1,
                v: 2,
                button: Button::Left,
                down: true,
            },
            ClientMsg::MouseScroll {
                id,
                dx: 0,
                dy: -120,
            },
            ClientMsg::Touch {
                id,
                slot: 1,
                u: 3,
                v: 4,
                phase: TouchPhase::Move,
            },
        ];
        for _ in 0..2 {
            for m in &msgs {
                o.push(m.clone()).unwrap();
            }
            let got: Vec<ClientMsg> = sent(&o).into_iter().map(|(_, m)| m).collect();
            assert_eq!(got, msgs);
            assert_eq!(lock(&o.state).spare_input.len(), msgs.len());
        }
        for _ in 0..SPARE_INPUT * 2 {
            o.push(msgs[0].clone()).unwrap();
        }
        sent(&o);
        assert_eq!(lock(&o.state).spare_input.len(), SPARE_INPUT);
        // Not a control message's.
        o.push(worn(false)).unwrap();
        sent(&o);
        assert_eq!(lock(&o.state).spare_input.len(), SPARE_INPUT);
    }

    #[test]
    fn control_goes_first_and_each_class_has_its_lane() {
        let o = Outbox::default();
        o.push(ClientMsg::Up {
            up: 0,
            seq: 0,
            at: 0,
            data: vec![1; 960],
        })
        .unwrap();
        o.push(ClientMsg::FrameShown {
            id: DisplayId(0),
            generation: Gen(1),
            seq: 5,
        })
        .unwrap();
        o.push(worn(true)).unwrap();
        assert_eq!(
            sent(&o),
            [
                (lane::CONTROL, worn(true)),
                (
                    lane::SOUND,
                    ClientMsg::Up {
                        up: 0,
                        seq: 0,
                        at: 0,
                        data: vec![1; 960],
                    }
                ),
                (
                    lane::SOUND,
                    ClientMsg::FrameShown {
                        id: DisplayId(0),
                        generation: Gen(1),
                        seq: 5,
                    }
                ),
            ]
        );
    }

    /// Takes the records sent, with the lane and class said for each.
    #[derive(Default)]
    struct Said(Vec<(u8, Class, Vec<u8>)>);

    impl RecordSender for Said {
        fn send(&mut self, lane: u8, class: Class, parts: &[&[u8]]) -> io::Result<()> {
            self.0.push((lane, class, parts.concat()));
            Ok(())
        }

        fn finish(&mut self) -> io::Result<()> {
            Ok(())
        }

        fn set_pace(&mut self, _bytes_per_sec: u64) {}

        fn link_info(&mut self) -> Option<prostir_proto::link::LinkInfo> {
            None
        }
    }

    /// The writer tells the transport what each message may go through: control (the
    /// input among it) and the start and end of an up stream must arrive, only the
    /// newest acknowledgement of each display counts, the microphone's sound may be
    /// lost.
    #[test]
    fn each_message_goes_in_its_class() {
        let o = Outbox::default();
        let up_start = ClientMsg::UpStart {
            up: 0,
            kind: UpKind::Mic,
            format: UpFormat::Pcm16 {
                rate: 48_000,
                channels: 1,
            },
        };
        let msgs = [
            (up_start, Class::Reliable),
            (
                ClientMsg::Up {
                    up: 0,
                    seq: 0,
                    at: 0,
                    data: vec![1; 960],
                },
                Class::Droppable,
            ),
            (
                ClientMsg::FrameShown {
                    id: DisplayId(0),
                    generation: Gen(1),
                    seq: 5,
                },
                Class::Latest(0),
            ),
            (
                ClientMsg::FrameShown {
                    id: DisplayId(7),
                    generation: Gen(1),
                    seq: 9,
                },
                Class::Latest(7),
            ),
            (ClientMsg::UpEnd { up: 0 }, Class::Reliable),
            (worn(true), Class::Reliable),
            (
                ClientMsg::MouseTo {
                    id: DisplayId(0),
                    u: 1,
                    v: 2,
                },
                Class::Reliable,
            ),
        ];
        for (m, _) in &msgs {
            o.push(m.clone()).unwrap();
        }
        let mut said = Said::default();
        o.drain_into(&mut Lanes::default(), &mut said);
        let mut asm = ClientMsg::assembler();
        asm.set_limits(ClientMsg::limits(true));
        let mut got = Vec::new();
        for (lane, class, record) in &said.0 {
            assert_eq!(record[1], *lane, "the transport is told the packet's lane");
            if let Some(m) = asm.push(record).unwrap() {
                got.push((ClientMsg::from_message(m).unwrap().unwrap(), *class));
            }
        }
        // Control first.
        let mut want = msgs.to_vec();
        want.rotate_left(5);
        assert_eq!(got, want);
    }

    /// While the network is stuck, sound and acknowledgements beyond a limit are
    /// dropped, the oldest first; control messages never are.
    #[test]
    fn only_lossy_messages_are_dropped() {
        let o = Outbox::default();
        o.push(ClientMsg::UpStart {
            up: 0,
            kind: UpKind::Mic,
            format: UpFormat::Pcm16 {
                rate: 48_000,
                channels: 1,
            },
        })
        .unwrap();
        for k in 0..MAX_LOSSY + 10 {
            o.push(ClientMsg::Up {
                up: 0,
                seq: 0,
                at: 0,
                data: vec![k as u8; 2],
            })
            .unwrap();
        }
        o.push(ClientMsg::UpEnd { up: 0 }).unwrap();
        for i in 0..MAX_LOSSY + 10 {
            let id = DisplayId((i % 100) as u32);
            o.push(ClientMsg::request(
                ReqId(i as u32),
                Request::RemoveDisplay { id },
            ))
            .unwrap();
        }
        let msgs = sent(&o);
        let mic: Vec<&ClientMsg> = msgs
            .iter()
            .filter(|(l, _)| *l == lane::SOUND)
            .map(|(_, m)| m)
            .collect();
        // The stream's start and end, never dropped, around the data that fit.
        assert_eq!(mic.len(), MAX_LOSSY + 1);
        assert!(matches!(mic[0], ClientMsg::UpStart { .. }));
        // The oldest sound went, the newest stayed.
        let kept: Vec<u8> = mic
            .iter()
            .filter_map(|m| match m {
                ClientMsg::Up { data, .. } => Some(data[0]),
                _ => None,
            })
            .collect();
        let newest = (MAX_LOSSY + 10 - (MAX_LOSSY - 1)) as u8..(MAX_LOSSY + 10) as u8;
        assert_eq!(kept, newest.collect::<Vec<u8>>());
        assert_eq!(mic.last(), Some(&&ClientMsg::UpEnd { up: 0 }));
        assert_eq!(msgs.len() - mic.len(), MAX_LOSSY + 10);
        assert_eq!(o.take_lossy_max(), MAX_LOSSY + 1, "with the stream's end");
        assert_eq!(o.take_lossy_max(), 0, "since the last look");
    }

    /// Pings start with the session, one a second, and pongs give the round trip.
    #[test]
    fn pings_start_with_the_session() {
        let o = Outbox::default();
        let mut lanes = Lanes::default();
        let nothing = lock(&o.state).pick(&mut lanes);
        assert_eq!(nothing, None, "no ping before the session");
        o.start_pings();
        assert_eq!(o.next(&mut lanes), Some(Pick::Control));
        let (mut headset, mut pc) = memory::pair(8);
        lanes.send(Pick::Control, &mut *headset.sender).unwrap();
        let mut asm = ClientMsg::assembler();
        let m = asm.push(pc.receiver.recv().unwrap()).unwrap().unwrap();
        let Some(ClientMsg::Ping { seq }) = ClientMsg::from_message(m).unwrap() else {
            panic!("a ping")
        };
        o.pong(seq);
        assert_eq!(o.take_round_trips().count(), 1);
        // The next one a second later.
        let start = Instant::now();
        assert_eq!(o.next(&mut lanes), Some(Pick::Control));
        assert!(start.elapsed() >= PING_EVERY - Duration::from_millis(50));
    }

    /// A goodbye goes after the control messages waiting, and nothing after it.
    #[test]
    fn a_goodbye_is_the_last_thing_sent() {
        let o = Outbox::default();
        o.push(ClientMsg::Up {
            up: 0,
            seq: 0,
            at: 0,
            data: vec![1; 960],
        })
        .unwrap();
        o.push(worn(false)).unwrap();
        o.say_goodbye(HeadsetGoodbye::OtherPc);
        assert!(o.push(ClientMsg::Open { parts: Vec::new() }).is_err());
        assert_eq!(
            sent(&o),
            [
                (lane::CONTROL, worn(false)),
                (
                    lane::CONTROL,
                    ClientMsg::Goodbye {
                        reason: HeadsetGoodbye::OtherPc.code()
                    }
                ),
            ]
        );
        assert!(o.said_goodbye());
        assert_eq!(o.next(&mut Lanes::default()), None, "done, without waiting");
    }

    /// Leaves the queue's lock poisoned, as a writer that panics while it holds the queue
    /// does.
    fn poison(o: &Outbox) {
        let held = std::thread::scope(|s| {
            s.spawn(|| {
                let _held = o.state.lock();
                panic!("the writer stopped while it held the queue");
            })
            .join()
        });
        assert!(held.is_err());
        assert!(o.state.is_poisoned());
    }

    /// A thread that panics while it holds the queue (the writer, say) leaves its lock
    /// poisoned: the frame loop still queues, the writer's next one still takes, and
    /// the session still closes, instead of each panicking in turn.
    #[test]
    fn a_panic_while_the_queue_is_held_ends_nothing_else() {
        let o = Outbox::default();
        poison(&o);

        o.push(worn(true)).unwrap();
        o.start_pings();
        o.pong(0);
        let _ = (o.take_round_trips(), o.take_lossy_max());
        drop(o.up_buffer(16));
        let mut lanes = Lanes::default();
        assert_eq!(o.next(&mut lanes), Some(Pick::Control));
        let (mut headset, _pc) = memory::pair(4096);
        let done = lanes.send(Pick::Control, &mut *headset.sender).unwrap();
        o.sent(done.expect("one packet"));
        o.say_goodbye(HeadsetGoodbye::Quit);
        assert!(o.said_goodbye());
        o.close();
        o.wait_closed(Duration::ZERO);
        assert_eq!(o.next(&mut lanes), None);
    }

    /// The writer's normal state is waiting in `next` with nothing queued and no pings.
    /// When a message wakes it, the wait hands back the poison error of a lock that
    /// another thread poisoned meanwhile, and the writer must go on with the message.
    /// The writer starts first (it says so before it calls `next`), so that its wait
    /// comes before the message; a message already queued would be taken with no wait.
    #[test]
    fn a_writer_waiting_on_a_poisoned_queue_wakes_for_a_message() {
        let o = Outbox::default();
        poison(&o);
        let (running, started) = std::sync::mpsc::channel();
        let picked = std::thread::scope(|s| {
            let writer = s.spawn(|| {
                running.send(()).unwrap();
                o.next(&mut Lanes::default())
            });
            started.recv().unwrap();
            o.push(worn(true)).unwrap();
            writer.join()
        });
        assert_eq!(picked.unwrap(), Some(Pick::Control));
    }

    /// The same for the wait that ends by itself when the next ping is due.
    #[test]
    fn a_writer_waiting_for_a_ping_on_a_poisoned_queue_goes_on() {
        let o = Outbox::default();
        poison(&o);
        o.start_pings();
        let mut lanes = Lanes::default();
        // The first ping is due at once.
        assert_eq!(o.next(&mut lanes), Some(Pick::Control));
        let (mut headset, _pc) = memory::pair(4096);
        let done = lanes.send(Pick::Control, &mut *headset.sender).unwrap();
        o.sent(done.expect("one packet"));
        // The next one is a second away: the writer waits for it, and the wait ends on
        // the poisoned lock.
        assert_eq!(o.next(&mut lanes), Some(Pick::Control));
    }

    #[test]
    fn nothing_is_taken_once_closed() {
        let o = Outbox::default();
        o.close();
        assert!(o.push(ClientMsg::Open { parts: Vec::new() }).is_err());
        assert_eq!(o.next(&mut Lanes::default()), None);
        // Nor what cannot be sent at all.
        let o = Outbox::default();
        let long = ClientMsg::PairBegin {
            headset_shows: true,
            name: "x".repeat(65),
        };
        assert_eq!(
            o.push(long).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
    }
}
