//! A session's threads on the connection: the writer (the outbox to the network,
//! paced) and the reader (the headset's input to the input thread, the rest to the
//! control loop, at most [`crate::events::IN_FLIGHT`] waiting there at once).

use super::*;
use crate::events::{Quota, Took};
use crate::input::INPUT_STUCK;
use crate::input::route::{Carried, Route};
use crate::locks::{Level, Ordered};

/// Ends the session once the writer thread stops, however it stops: the outbox takes
/// nothing more and the connection closes, so the reader and the headset notice at once.
/// After a goodbye the connection stays open for the control loop to close.
struct EndSession {
    outbox: Arc<outbox::Outbox>,
    closer: Option<Closer>,
}

impl Drop for EndSession {
    fn drop(&mut self) {
        self.outbox.close();
        if let Some(closer) = &self.closer {
            closer.close();
        }
    }
}

/// The writer thread: the only one sending, packet after packet, most important first,
/// pacing the connection by what it measures of the network.
pub(super) fn spawn_writer(
    outbox: Arc<outbox::Outbox>,
    mut sender: Box<dyn prostir_proto::link::RecordSender>,
    closer: Closer,
    via: Via,
) -> Result<JoinHandle<()>> {
    Ok(std::thread::Builder::new()
        .name("net-writer".into())
        .spawn(move || {
            let mut end = EndSession {
                outbox: outbox.clone(),
                closer: Some(closer),
            };
            let mut lanes = outbox::Lanes::default();
            let mut pacer = pacing::Pacer::new(via);
            let mut next_look = Instant::now();
            let mut report = Period::new(PACING_REPORT_EVERY);
            // The pace last logged: changes of a quarter or more go into the log.
            let mut logged = 0u64;
            // How long sending waited on the socket since the last look: most of the
            // time means the network (or the pace) held the PC back.
            let mut waited = Duration::ZERO;
            let mut last_look = Instant::now();
            while let Some(pick) = outbox.next(&mut lanes) {
                let sending = Instant::now();
                if let Err(e) = lanes.send(pick, &mut *sender) {
                    info!("connection closed while sending: {e}");
                    return;
                }
                let now = Instant::now();
                waited += now - sending;
                if now < next_look {
                    continue;
                }
                next_look = now + LOOK_AT_THE_LINK;
                let held_back = waited * 2 >= now - last_look;
                (waited, last_look) = (Duration::ZERO, now);
                let queued = outbox.take_queued();
                if let Some(rtt) = outbox.take_round_trip() {
                    pacer.pong(now, rtt);
                }
                let Some(link) = sender.link_info() else {
                    continue;
                };
                let look = pacing::Look {
                    now,
                    link,
                    held_back,
                    queued,
                };
                if let Some(pace) = pacer.look(look) {
                    sender.set_pace(pace);
                    let ms = |d: Duration| d.as_secs_f64() * 1e3;
                    let line = format!(
                        "pacing at {} Mbit/s, {} (the streams need {}; round trip {:.1} ms, \
                         lowest {:.1} ms)",
                        mbit(pace),
                        pacer.phase(),
                        mbit(pacer.floor()),
                        ms(link.rtt),
                        ms(pacer.min_rtt().unwrap_or_default()),
                    );
                    if pace.abs_diff(logged) > logged / 4 {
                        logged = pace;
                        info!("{line}");
                    } else {
                        debug!("{line}");
                    }
                }
                if report.due(now).is_some() {
                    info!("pacing: {}", pacer.take_stats().summary());
                }
            }
            // After the goodbye nothing more goes out, but what the headset sends
            // until it closes the connection is still read (see `Closing`).
            if outbox.said_goodbye() {
                let _ = sender.finish();
                end.closer = None;
            }
        })?)
}

/// What the reader shares with the rest of the PC app.
pub(super) struct Shared {
    /// The session's outbox, which also keeps what its headset has of each stream.
    pub outbox: Arc<outbox::Outbox>,
    /// The session's up streams.
    pub ups: Arc<ups::Ups>,
    /// The PC's end of the headset microphone.
    pub mic: Arc<crate::displays::MicTap>,
    /// Where the headset's input goes, as the control loop allows it.
    pub route: Arc<Route>,
    /// The session's places in the control loop's queue.
    pub quota: Arc<Quota>,
    /// Its places in the input thread's queue.
    pub input_quota: Arc<Quota>,
    /// Its newest messages where only the newest counts.
    pub latest: Arc<Latest>,
}

/// One session's newest messages where only the newest counts (`Gaze`, `Battery`):
/// the headset sends them on its own, several times a second while the user looks
/// around, so they wait here, one of each kind, taking no place in the control loop's
/// queue (see `events::IN_FLIGHT`): a busy loop then never holds up the reader for
/// them. Not `Presence`, whose order with `Asleep` counts, nor `Volume`, whose counters
/// tell the PC's answer from a change made on the headset, which a newer one could
/// hide.
pub struct Latest {
    pending: Ordered<Pending>,
}

/// The newest of each kind not taken yet, and whether the control loop was told.
#[derive(Default)]
struct Pending {
    gaze: Option<ClientMsg>,
    battery: Option<ClientMsg>,
    told: bool,
}

impl Default for Latest {
    fn default() -> Self {
        Self {
            pending: Ordered::new(Level::Latest, Pending::default()),
        }
    }
}

impl Latest {
    /// Keeps `msg` (a `Gaze` or a `Battery`) in place of one of its kind not taken yet:
    /// whether the control loop is to be told (`Event::Latest`), as none waited.
    pub fn keep(&self, msg: ClientMsg) -> bool {
        let mut pending = self.pending.lock();
        if matches!(msg, ClientMsg::Gaze { .. }) {
            pending.gaze = Some(msg);
        } else {
            pending.battery = Some(msg);
        }
        !std::mem::replace(&mut pending.told, true)
    }

    /// What waits, for the control loop.
    pub fn take(&self) -> [Option<ClientMsg>; 2] {
        let mut pending = self.pending.lock();
        pending.told = false;
        [pending.gaze.take(), pending.battery.take()]
    }
}

/// Tells the control loop that the session's connection ended once the reader thread
/// stops, however it stops: also when it panics, or the session would stay in the
/// control loop's list. The panic itself is in the log already (the panic hook).
struct ReportEnd {
    id: SessionId,
    events: EventSink,
    /// Why reading stopped; nothing when the thread unwinds (or the control loop is
    /// gone).
    why: Option<std::io::Error>,
}

impl Drop for ReportEnd {
    fn drop(&mut self) {
        let why = self
            .why
            .take()
            .unwrap_or_else(|| std::io::Error::other("the session's reader stopped abnormally"));
        // Once the control loop is gone (the reader's own way out when a send fails),
        // this goes nowhere.
        self.events.send(Event::SessionEnded(self.id, why));
    }
}

/// The reader thread: what is instant is answered here, not in the control loop
/// (which may wait on a desktop tool for a while), so the round trip is the
/// network's, the microphone goes to the PC as it comes, and the input to the input
/// thread through the session's route (see `input::route`); the rest goes to the
/// control loop as events of session `id`, the newest gaze and battery through
/// [`Latest`]. While the control loop has [`crate::events::IN_FLIGHT`] of them waiting,
/// or the input thread [`crate::input::INPUT_IN_FLIGHT`] of its input, the reader waits
/// before it reads more, so the headset's sending waits on TCP; once the session
/// ended, what it still reads is dropped.
pub(super) fn spawn_reader(
    id: SessionId,
    mut receiver: Box<dyn prostir_proto::link::RecordReceiver>,
    mut packets: prostir_proto::packet::Assembler,
    shared: Shared,
    events: EventSink,
) -> Result<()> {
    receiver.set_idle_limit(Some(SILENCE));
    let Shared {
        outbox,
        ups,
        mic,
        route,
        quota,
        input_quota,
        latest,
    } = shared;
    std::thread::Builder::new()
        .name("net-reader".into())
        .spawn(move || {
            let mut end = ReportEnd {
                id,
                events,
                why: None,
            };
            // A stereo microphone's piece in mono, kept between pieces.
            let mut mono = Vec::new();
            // The input thread took nothing for too long, as last said in the log.
            let mut stuck = false;
            loop {
                let msg = match ClientMsg::recv(&mut *receiver, &mut packets) {
                    Ok(msg) => msg,
                    Err(e) => {
                        end.why = Some(e);
                        return;
                    }
                };
                match msg {
                    ClientMsg::Ping { seq } => {
                        outbox.control(HostMsg::Pong { seq });
                    }
                    ClientMsg::Pong { seq } => outbox.pong(seq),
                    // Also here: how long a frame took to show is the headset's and the
                    // network's time, not the control loop's.
                    ClientMsg::FrameShown {
                        id: display,
                        generation,
                        seq,
                    } => outbox.frame_shown(display, generation, seq),
                    // A keyframe for frames long gone is dropped here; one for the
                    // generation it streams now goes to the control loop with the
                    // other messages (see below), which decides when to ask for it.
                    ClientMsg::RequestKeyframe {
                        id: display,
                        generation,
                    } if !outbox.is_current(display, generation) => {
                        info!(
                            "{}: a keyframe asked for {generation:?}, not the generation it \
                             streams now: none made",
                            ScreenId::from_wire(display)
                        );
                    }
                    ClientMsg::Up { up, seq, at, data } => {
                        ups.piece(up, (seq, at), &data, &mic, &mut mono);
                    }
                    msg @ (ClientMsg::MouseTo { .. }
                    | ClientMsg::MouseButton { .. }
                    | ClientMsg::MouseScroll { .. }
                    | ClientMsg::Touch { .. }) => {
                        let came = Instant::now();
                        // A move needs no place (the newest will do); anything else
                        // waits for one, though not for an input thread that is stuck.
                        let place = match msg {
                            ClientMsg::MouseTo { .. } => None,
                            _ => match input_quota.take_within(INPUT_STUCK) {
                                Took::Place(place) => {
                                    stuck = false;
                                    Some(place)
                                }
                                Took::Closed => continue,
                                Took::Late => {
                                    if !std::mem::replace(&mut stuck, true) {
                                        warn!(
                                            "input: the PC's input takes nothing from the \
                                             headset: its input is dropped until it does"
                                        );
                                    }
                                    continue;
                                }
                            },
                        };
                        let carried = route.carry(id, &msg, came, place);
                        if carried == Carried::Wish && !end.events.send(Event::InputWish(id)) {
                            return;
                        }
                    }
                    msg @ (ClientMsg::Gaze { .. } | ClientMsg::Battery { .. }) => {
                        if latest.keep(msg) && !end.events.send(Event::Latest(id)) {
                            return;
                        }
                    }
                    msg => {
                        let came = Instant::now();
                        // Which up streams there are counts at once; the control loop
                        // then looks at which session has the microphone.
                        match &msg {
                            ClientMsg::UpStart { up, kind, format } => {
                                ups.start(*up, *kind, *format);
                            }
                            ClientMsg::UpEnd { up } => ups.end(*up),
                            _ => {}
                        }
                        // Waits while the control loop has too many of the session's
                        // events; after its end, what comes is read and dropped.
                        let Some(place) = quota.take() else {
                            continue;
                        };
                        if !end.events.send(Event::Headset(id, came, msg, place)) {
                            return;
                        }
                    }
                }
            }
        })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::sync::mpsc::RecvTimeoutError;

    use std::sync::atomic::{AtomicUsize, Ordering};

    use prostir_proto::link::{Class, RecordReceiver, RecordSender};
    use prostir_proto::packet;
    use prostir_proto::request::{Asked, Request};
    use prostir_proto::state::{DisplayId, ReqId};

    use super::*;
    use crate::events::IN_FLIGHT;
    use crate::input::INPUT_IN_FLIGHT;
    use crate::input::route::tests::{one_display, route_of, to};
    use crate::router::Router;

    /// A connection whose reading has a bug.
    struct Panics;

    impl RecordReceiver for Panics {
        fn recv(&mut self) -> io::Result<&[u8]> {
            panic!("a bug while reading");
        }

        fn set_idle_limit(&mut self, _: Option<Duration>) {}
    }

    /// A connection the headset closed.
    struct Closed;

    impl RecordReceiver for Closed {
        fn recv(&mut self) -> io::Result<&[u8]> {
            Err(io::ErrorKind::UnexpectedEof.into())
        }

        fn set_idle_limit(&mut self, _: Option<Duration>) {}
    }

    fn read(receiver: Box<dyn RecordReceiver>) -> std::sync::mpsc::Receiver<Event> {
        reader(receiver, true).events
    }

    /// A reader of session 7 at work, and what it hands on.
    struct Reading {
        /// The control loop's end of the event channel.
        events: std::sync::mpsc::Receiver<Event>,
        /// What reached the input thread.
        input: crate::input::Watched,
        route: Arc<Route>,
        quota: Arc<Quota>,
        input_quota: Arc<Quota>,
        latest: Arc<Latest>,
        outbox: Arc<outbox::Outbox>,
    }

    /// A reader of `receiver`, its input route with display 1, the headset worn and
    /// with the input right as `input` says.
    fn reader(receiver: Box<dyn RecordReceiver>, input: bool) -> Reading {
        let ups = Arc::new(ups::Ups::new(false, false));
        let mic = Arc::new(crate::displays::MicTap::default());
        reader_with(receiver, input, ups, mic)
    }

    /// The same, with the session's up streams and the PC's end of the microphone as
    /// the caller has them.
    fn reader_with(
        receiver: Box<dyn RecordReceiver>,
        input: bool,
        ups: Arc<ups::Ups>,
        mic: Arc<crate::displays::MicTap>,
    ) -> Reading {
        reader_routed(
            receiver,
            input,
            ups,
            mic,
            Arc::new(outbox::Outbox::default()),
        )
    }

    /// The same, with the session's outbox as the caller has it.
    fn reader_routed(
        receiver: Box<dyn RecordReceiver>,
        input: bool,
        ups: Arc<ups::Ups>,
        mic: Arc<crate::displays::MicTap>,
        outbox: Arc<outbox::Outbox>,
    ) -> Reading {
        let (events, rx) = crate::events::channel();
        let (to, watched) = crate::input::InputSender::watched();
        let route = Arc::new(Route::new(to));
        route.publish(route_of(&one_display(), input, true));
        let quota = Quota::new();
        let input_quota = Quota::with(INPUT_IN_FLIGHT);
        let latest = Arc::new(Latest::default());
        let shared = Shared {
            outbox: Arc::clone(&outbox),
            ups,
            mic,
            route: Arc::clone(&route),
            quota: Arc::clone(&quota),
            input_quota: Arc::clone(&input_quota),
            latest: Arc::clone(&latest),
        };
        spawn_reader(7, receiver, ClientMsg::assembler(), shared, events).unwrap();
        Reading {
            events: rx,
            input: watched,
            route,
            quota,
            input_quota,
            latest,
            outbox,
        }
    }

    /// A connection on which the headset sends what `next` gives, one message a
    /// record, and then closes it; `read` counts the messages read off it.
    struct Script {
        next: Box<dyn FnMut() -> Option<ClientMsg> + Send>,
        record: Vec<u8>,
        read: Arc<AtomicUsize>,
    }

    impl Script {
        fn new(
            next: impl FnMut() -> Option<ClientMsg> + Send + 'static,
        ) -> (Self, Arc<AtomicUsize>) {
            let read = Arc::new(AtomicUsize::new(0));
            let script = Self {
                next: Box::new(next),
                record: Vec::new(),
                read: Arc::clone(&read),
            };
            (script, read)
        }
    }

    impl RecordReceiver for Script {
        fn recv(&mut self) -> io::Result<&[u8]> {
            let Some(msg) = (self.next)() else {
                return Err(io::ErrorKind::UnexpectedEof.into());
            };
            self.read.fetch_add(1, Ordering::SeqCst);
            self.record.clear();
            let mut into = Into(&mut self.record);
            packet::send_whole(&mut into, 0, Class::Reliable, msg.encode()?, usize::MAX)?;
            Ok(&self.record)
        }

        fn set_idle_limit(&mut self, _: Option<Duration>) {}
    }

    /// Where `Script` writes a message's one record.
    struct Into<'a>(&'a mut Vec<u8>);

    impl RecordSender for Into<'_> {
        fn send(&mut self, _: u8, _: Class, parts: &[&[u8]]) -> io::Result<()> {
            for p in parts {
                self.0.extend_from_slice(p);
            }
            Ok(())
        }

        fn finish(&mut self) -> io::Result<()> {
            Ok(())
        }

        fn set_pace(&mut self, _: u64) {}

        fn link_info(&mut self) -> Option<prostir_proto::link::LinkInfo> {
            None
        }
    }

    /// A connection on which the test sends the headset's messages as it goes.
    fn fed() -> (Script, std::sync::mpsc::Sender<ClientMsg>) {
        let (tx, rx) = std::sync::mpsc::channel();
        (Script::new(move || rx.recv().ok()).0, tx)
    }

    /// Request `n` of the headset, which the control loop answers.
    fn request(n: u32) -> ClientMsg {
        ClientMsg::Request {
            req: ReqId(n),
            asked: Asked::Known(Request::SetPrimary { id: DisplayId(1) }),
        }
    }

    const WAIT: Duration = Duration::from_secs(10);

    /// Waits until `read` stays at `n` (the reader waits), at most `WAIT`.
    fn stays_at(read: &AtomicUsize, n: usize) {
        let until = Instant::now() + WAIT;
        while read.load(Ordering::SeqCst) < n && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(read.load(Ordering::SeqCst), n, "the reader waits there");
    }

    /// The control loop holds back what it has (it is busy): a move after the
    /// headset's requests still reaches the input thread at once, past them.
    #[test]
    fn a_move_reaches_the_input_thread_while_the_loop_is_busy() {
        let (script, headset) = fed();
        let reading = reader(Box::new(script), true);
        for n in 1..=3 {
            headset.send(request(n)).unwrap();
        }
        headset.send(to(1)).unwrap();
        assert!(
            matches!(
                reading.input.within(WAIT),
                Some(crate::input::Ev::To { from: 7, .. })
            ),
            "the move reached the input thread"
        );
        // Only the requests wait for the loop.
        let waiting: Vec<Event> = reading.events.try_iter().collect();
        assert_eq!(waiting.len(), 3);
        assert!(
            waiting
                .iter()
                .all(|e| matches!(e, Event::Headset(7, _, ClientMsg::Request { .. }, _)))
        );
    }

    /// The PC's end of the microphone that tells the test each piece it is given.
    struct Written(std::sync::mpsc::Sender<Vec<u8>>);

    impl crate::displays::MicWriter for Written {
        fn push(&self, pcm: &[u8]) {
            let _ = self.0.send(pcm.to_vec());
        }
    }

    /// The control loop holds back what it has (it is busy, and the headset's requests
    /// wait for it): a second of the headset's microphone, sent after them, still
    /// reaches the PC's end of it whole and in order, piece by piece as the reader
    /// reads it. The loop hears of the stream's start and no more of it. Were the
    /// pieces to go through the loop, none would come: the test takes no event. Only 4
    /// of the `IN_FLIGHT` places in the loop's queue are taken: with all of them taken
    /// the reader stops, and the microphone waits with it, by design.
    #[test]
    fn the_microphone_reaches_the_sound_writer_while_the_loop_is_busy() {
        const PIECES: u32 = 100;
        let (written, at_the_writer) = std::sync::mpsc::channel();
        let mic = Arc::new(crate::displays::MicTap::with(Arc::new(Written(written))));
        let ups = Arc::new(ups::Ups::new(true, true));
        let (script, headset) = fed();
        let reading = reader_with(Box::new(script), true, Arc::clone(&ups), mic);
        for n in 1..=3 {
            headset.send(request(n)).unwrap();
        }
        headset
            .send(ClientMsg::UpStart {
                up: 0,
                kind: UpKind::Mic,
                format: state::UpFormat::Pcm16 {
                    rate: prostir_proto::AUDIO_RATE,
                    channels: 1,
                },
            })
            .unwrap();
        // 10 ms of mono each, every piece with a sound of its own.
        let sound = |seq: u32| vec![seq as u8; 960];
        for seq in 0..PIECES {
            headset
                .send(ClientMsg::Up {
                    up: 0,
                    seq,
                    at: u64::from(seq) * 480,
                    data: sound(seq),
                })
                .unwrap();
        }
        for seq in 0..PIECES {
            assert_eq!(
                at_the_writer.recv_timeout(WAIT),
                Ok(sound(seq)),
                "piece {seq} did not reach the sound writer"
            );
        }
        assert!(ups.mic_streams(), "the stream is the reader's");
        // The reader sent each event before it read the next message, so what waits for
        // the loop is all there is: the requests and the start, no piece.
        let waiting: Vec<Event> = reading.events.try_iter().collect();
        assert_eq!(waiting.len(), 4);
        assert!(
            waiting[..3]
                .iter()
                .all(|e| matches!(e, Event::Headset(7, _, ClientMsg::Request { .. }, _)))
        );
        assert!(matches!(
            waiting[3],
            Event::Headset(7, _, ClientMsg::UpStart { .. }, _)
        ));
    }

    /// Without the right a move goes nowhere, and the control loop hears of it once;
    /// given, the next move goes; taken away while the headset moves, the very next
    /// move goes nowhere again.
    #[test]
    fn the_input_right_holds_from_the_next_move() {
        let (script, headset) = fed();
        let reading = reader(Box::new(script), false);
        let places = one_display();
        // A request after the moves: once the loop has it, the moves were read.
        let read_up_to = |n: u32| {
            headset.send(request(n)).unwrap();
            loop {
                match reading.events.recv_timeout(WAIT) {
                    Ok(Event::Headset(7, _, ClientMsg::Request { req, .. }, _)) if req.0 == n => {
                        return;
                    }
                    Ok(Event::InputWish(7)) => panic!("a wish not expected here"),
                    Ok(_) => {}
                    Err(e) => panic!("{e}"),
                }
            }
        };

        headset.send(to(1)).unwrap();
        headset.send(to(1)).unwrap();
        assert!(matches!(
            reading.events.recv_timeout(WAIT),
            Ok(Event::InputWish(7))
        ));
        read_up_to(1);
        assert_eq!(reading.input.next(), None, "no move without the right");

        reading.route.publish(route_of(&places, true, true));
        headset.send(to(1)).unwrap();
        assert!(matches!(
            reading.input.within(WAIT),
            Some(crate::input::Ev::To { .. })
        ));

        reading.route.publish(route_of(&places, false, true));
        headset.send(to(1)).unwrap();
        assert!(matches!(
            reading.events.recv_timeout(WAIT),
            Ok(Event::InputWish(7))
        ));
        read_up_to(2);
        assert_eq!(reading.input.next(), None, "the next move went nowhere");
    }

    /// A headset that sends 100 000 requests the control loop does not answer yet:
    /// the loop's queue never holds more than the quota of them, the reader waits
    /// (and with it TCP and the headset), and every one still comes as the loop takes
    /// them.
    #[test]
    fn a_flood_of_requests_stays_within_the_quota() {
        const MANY: u32 = 100_000;
        let mut n = 0;
        let (script, read) = Script::new(move || {
            n += 1;
            (n <= MANY).then(|| request(n))
        });
        let reading = reader(Box::new(script), true);
        // The quota's worth waits for the loop, and the reader holds one more.
        stays_at(&read, IN_FLIGHT + 1);
        assert_eq!(reading.quota.taken(), IN_FLIGHT);

        let mut taken = 0;
        loop {
            match reading.events.recv_timeout(WAIT) {
                Ok(Event::Headset(7, _, ClientMsg::Request { req, .. }, place)) => {
                    taken += 1;
                    assert_eq!(req.0, taken);
                    let behind = read.load(Ordering::SeqCst) - taken as usize;
                    assert!(behind <= IN_FLIGHT, "{behind} more read than the loop took");
                    drop(place);
                }
                Ok(Event::SessionEnded(7, e)) => {
                    assert_eq!(e.kind(), io::ErrorKind::UnexpectedEof);
                    break;
                }
                Ok(_) => panic!("not one of the requests"),
                Err(e) => panic!("after {taken}: {e}"),
            }
        }
        assert_eq!(taken, MANY);
    }

    /// A headset that sends 10 000 requests for a keyframe the control loop does not
    /// take yet: they go to the loop like the other requests, so the loop's queue
    /// never holds more than the quota of them and the reader waits; one for a
    /// generation the stream does not send now goes nowhere.
    #[test]
    fn a_flood_of_keyframe_requests_stays_within_the_quota() {
        use prostir_proto::Codec;
        use prostir_proto::state::{Decoder, Gen, HeadsetCaps};

        use crate::encoder::EncoderEvent;

        const MANY: usize = 10_000;
        // Session 7 gets display 1's stream, in the generation its start says.
        let router = Arc::new(Router::new());
        let display = ScreenId::from_wire(DisplayId(1));
        let decoder = Decoder {
            codec: 0,
            max_w: 7680,
            max_h: 4320,
        };
        let caps = HeadsetCaps {
            decoders: vec![decoder],
            ..HeadsetCaps::default()
        };
        let gets = Arc::new(outbox::Outbox::default());
        let route = crate::router::Route {
            tx: Arc::clone(&gets),
            headset: caps,
            worn: true,
            published: [display].into(),
        };
        router.set_routes(Arc::new(crate::router::Routes::new([(7, route)].into())));
        router.add_stream(display, Codec::H264, "test".into());
        router.on_event(
            display,
            EncoderEvent::Size {
                width: 64,
                height: 32,
                kbps: 30_000,
                sharpens: false,
            },
        );
        router.on_event(
            display,
            EncoderEvent::Frame {
                pts_us: 0,
                keyframe: true,
                data: vec![0],
                timing: None,
            },
        );
        let generation = gets
            .sent()
            .iter()
            .find_map(|m| match m {
                HostMsg::StreamStart { generation, .. } => Some(*generation),
                _ => None,
            })
            .expect("the stream started for it");
        // Every other one is for a generation long gone.
        let mut n = 0;
        let (script, read) = Script::new(move || {
            n += 1;
            let old = Gen(generation.0.wrapping_sub(1));
            (n <= 2 * MANY).then_some(ClientMsg::RequestKeyframe {
                id: DisplayId(1),
                generation: if n % 2 == 0 { generation } else { old },
            })
        });
        let ups = Arc::new(ups::Ups::new(false, false));
        let mic = Arc::new(crate::displays::MicTap::default());
        let reading = reader_routed(Box::new(script), true, ups, mic, Arc::clone(&gets));
        // The quota's worth waits for the loop, and the reader holds one more (the
        // requests for the old generation in between were dropped).
        stays_at(&read, 2 * IN_FLIGHT + 2);
        assert_eq!(reading.quota.taken(), IN_FLIGHT);

        let mut taken = 0;
        loop {
            match reading.events.recv_timeout(WAIT) {
                Ok(Event::Headset(
                    7,
                    _,
                    ClientMsg::RequestKeyframe { generation: g, .. },
                    place,
                )) => {
                    taken += 1;
                    assert_eq!(g, generation);
                    let behind = read.load(Ordering::SeqCst) - 2 * taken;
                    assert!(
                        behind <= 2 * IN_FLIGHT + 2,
                        "{behind} more read than the loop took"
                    );
                    assert!(reading.quota.taken() <= IN_FLIGHT);
                    drop(place);
                }
                Ok(Event::SessionEnded(7, e)) => {
                    assert_eq!(e.kind(), io::ErrorKind::UnexpectedEof);
                    break;
                }
                Ok(_) => panic!("not one of the requests"),
                Err(e) => panic!("after {taken}: {e}"),
            }
        }
        assert_eq!(taken, MANY);
    }

    /// The loop takes nothing more of a session that ended, and the session's reader
    /// waiting at the quota stops waiting: it reads the rest, drops it, and ends.
    #[test]
    fn a_session_that_ends_does_not_stay_at_the_quota() {
        const SENT: u32 = 1000;
        let mut n = 0;
        let (script, read) = Script::new(move || {
            n += 1;
            (n <= SENT).then(|| request(n))
        });
        let reading = reader(Box::new(script), true);
        stays_at(&read, IN_FLIGHT + 1);
        reading.quota.close();
        // What waits is kept, as a busy loop would: only the end frees the reader.
        let mut kept = Vec::new();
        loop {
            match reading.events.recv_timeout(WAIT) {
                Ok(Event::SessionEnded(7, _)) => break,
                Ok(event) => kept.push(event),
                Err(e) => panic!("the reader did not end: {e}"),
            }
        }
        assert_eq!(
            read.load(Ordering::SeqCst),
            SENT as usize,
            "read to the end"
        );
        assert_eq!(kept.len(), IN_FLIGHT, "dropped after the end");
    }

    #[test]
    fn a_reader_that_panics_still_ends_its_session() {
        let rx = read(Box::new(Panics));
        match rx.recv_timeout(Duration::from_secs(10)) {
            // The reason says the reader ended abnormally, not that the connection did.
            Ok(Event::SessionEnded(7, e)) => assert_eq!(e.kind(), io::ErrorKind::Other),
            _ => panic!("the control loop was not told the session ended"),
        }
    }

    #[test]
    fn a_reader_that_ends_says_so_once() {
        let rx = read(Box::new(Closed));
        match rx.recv_timeout(Duration::from_secs(10)) {
            Ok(Event::SessionEnded(7, e)) => assert_eq!(e.kind(), io::ErrorKind::UnexpectedEof),
            _ => panic!("no SessionEnded for the closed connection"),
        }
        // The reader is gone with its sink: nothing more can come.
        assert!(matches!(
            rx.recv_timeout(Duration::from_secs(10)),
            Err(RecvTimeoutError::Disconnected)
        ));
    }

    fn wheel() -> ClientMsg {
        ClientMsg::MouseScroll {
            id: DisplayId(1),
            dx: 0,
            dy: 1,
        }
    }

    /// A headset with the right that turns the wheel 100 000 times faster than the
    /// desktop takes it: the input thread's queue never holds more than the session's
    /// places, the reader waits (and with it TCP and the headset), and every turn still
    /// comes, none dropped, as the thread takes them.
    #[test]
    fn a_flood_of_input_stays_within_its_places() {
        const MANY: usize = 100_000;
        let mut n = 0;
        let (script, read) = Script::new(move || {
            n += 1;
            (n <= MANY).then(wheel)
        });
        let reading = reader(Box::new(script), true);
        stays_at(&read, INPUT_IN_FLIGHT + 1);
        assert_eq!(reading.input_quota.taken(), INPUT_IN_FLIGHT);

        for taken in 1..=MANY {
            match reading.input.within(WAIT) {
                Some(crate::input::Ev::Scroll { from: 7, dy: 1, .. }) => {}
                other => panic!("after {taken}: {other:?}"),
            }
            // The places waiting, and the one the reader holds as it waits for one.
            let behind = read.load(Ordering::SeqCst) - taken;
            assert!(
                behind <= INPUT_IN_FLIGHT + 1,
                "{behind} more read than taken"
            );
        }
        assert!(matches!(
            reading.events.recv_timeout(WAIT),
            Ok(Event::SessionEnded(7, _))
        ));
    }

    /// An input thread that takes nothing at all (a desktop that hangs) holds the
    /// reader up only for a while: then the input is dropped, and what comes after it,
    /// a ping, is answered.
    #[test]
    fn a_stuck_input_thread_does_not_stop_the_connection() {
        let (script, headset) = fed();
        let reading = reader(Box::new(script), true);
        for _ in 0..=INPUT_IN_FLIGHT {
            headset.send(wheel()).unwrap();
        }
        headset.send(ClientMsg::Ping { seq: 5 }).unwrap();
        let until = Instant::now() + WAIT;
        let answered = loop {
            let sent = reading.outbox.sent();
            if sent.iter().any(|m| matches!(m, HostMsg::Pong { seq: 5 })) {
                break true;
            }
            if Instant::now() > until {
                break false;
            }
            std::thread::sleep(Duration::from_millis(50));
        };
        assert!(answered, "the ping was not answered");
    }

    /// A gaze stream while the control loop takes nothing (it is busy): the gazes take
    /// no place in its queue, only the newest waits, the loop is told once, and the
    /// pointer and the answers to pings behind them go on.
    #[test]
    fn a_gaze_stream_and_a_busy_loop_stop_nothing() {
        let (script, headset) = fed();
        let reading = reader(Box::new(script), true);
        for u in 0..100 {
            headset
                .send(ClientMsg::Gaze {
                    display: Some(DisplayId(1)),
                    u,
                    v: 0,
                })
                .unwrap();
        }
        headset.send(ClientMsg::Ping { seq: 9 }).unwrap();
        headset.send(to(1)).unwrap();
        assert!(
            matches!(
                reading.input.within(WAIT),
                Some(crate::input::Ev::To { from: 7, .. })
            ),
            "the move reached the input thread"
        );
        assert!(
            reading
                .outbox
                .sent()
                .iter()
                .any(|m| matches!(m, HostMsg::Pong { seq: 9 })),
            "the ping was answered"
        );
        assert_eq!(reading.quota.taken(), 0, "no place taken");
        let told: Vec<Event> = reading.events.try_iter().collect();
        assert_eq!(told.len(), 1);
        assert!(matches!(told[0], Event::Latest(7)));
        match reading.latest.take() {
            [Some(ClientMsg::Gaze { u: 99, .. }), None] => {}
            other => panic!("{other:?}"),
        }
        // Taken: the next one tells the loop again.
        headset
            .send(ClientMsg::Gaze {
                display: None,
                u: 0,
                v: 0,
            })
            .unwrap();
        assert!(matches!(
            reading.events.recv_timeout(WAIT),
            Ok(Event::Latest(7))
        ));
    }
}
