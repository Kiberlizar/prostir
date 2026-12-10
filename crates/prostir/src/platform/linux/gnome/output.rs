//! The outputs of the GNOME desktop: a monitor of ours or a display of the PC, streamed
//! from Mutter into the encoder, and how each is made again after the lock screen.

use std::cell::RefCell;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow, bail};
use gstreamer_app::AppSrc;
use log::{debug, info, warn};

use super::super::pipewire::pointer::{CursorTap, SinkSlot};
use super::super::pipewire::{Feed, KEEPALIVE_MS, StreamEnd, input_for};
use super::bus::{Cast, CursorMode, Mutter};
use super::events::{Closed, LOCK_WITHIN};
use super::{
    Book, Gnome, Made, REFRESH, REMAKE_EVERY, apply_plan, given_up, keep_primary, make_monitor,
    still_there,
};
use crate::encoder::{Encoder, Pause};
use crate::platform::{Cursor, FrameSource, Memory, Origin, Output, OutputHealth, OutputKey};

/// A monitor of ours or a display of the PC, streamed.
///
/// Its own stream has the pointer apart (in its metadata) for a monitor of ours, drawn
/// in for a display of the PC (see [`GnomeOutput::own_mode`]). While the pointer is
/// wanted the other way, a second stream of it made so (`RecordMonitor`, a session of
/// its own) feeds the encoder instead; it goes once its own stream will do again.
pub(super) struct GnomeOutput {
    key: OutputKey,
    made: Made,
    mutter: Arc<dyn Mutter>,
    book: Arc<Mutex<Book>>,
    sink: SinkSlot,
    /// What changes as it streams; `health` may make it anew (after the lock screen).
    pub(super) live: RefCell<Live>,
}

pub(super) struct Live {
    // Field order matters: the feed stops before the streams it reads go.
    /// Mutter's frames going into the current encoder.
    feed: Option<Feed>,
    /// When the feed's stream ended (see [`GnomeOutput::health`]).
    pub(super) end: StreamEnd,
    /// The second stream, with the pointer the other way.
    pub(super) other: Option<Cast>,
    /// The stream; none while it is lost to the lock screen.
    cast: Option<Cast>,
    /// The PipeWire node of the stream, the last one it had.
    node: u32,
    /// The monitor's connector (`Meta-N`, or the display's).
    pub(super) connector: String,
    /// The encoder fed: its input and its pause, to feed it again.
    fed: Option<(AppSrc, Arc<Pause>)>,
    /// The next encoder is fed with the pointer apart.
    wants_apart: bool,
    /// Not fed yet: its second stream waits until a closing is told apart.
    pub(super) other_due: bool,
    /// Lost to the lock screen since then; made again once it is unlocked.
    lost: Option<Instant>,
    /// When to try making it again.
    next_try: Instant,
    /// Its size and scale as Mutter listed them, at a count of changes of the displays.
    seen: (Option<u64>, Option<(u32, u32)>, Option<u16>),
    /// Closed for good (its stream could not be made again, or ended quietly): said at
    /// each look until the core lets it go, which may look more than once.
    closed: bool,
}

impl Live {
    fn fed(&mut self, feed: Feed) {
        self.end = feed.end();
        self.feed = Some(feed);
    }

    fn unfed(&mut self) {
        self.feed = None;
        self.end = StreamEnd::default();
    }
}

impl GnomeOutput {
    pub(super) fn new(
        key: OutputKey,
        made: Made,
        cast: Cast,
        connector: String,
        gnome: &Gnome,
    ) -> Self {
        let output = Self {
            key,
            made,
            mutter: gnome.mutter.clone(),
            book: gnome.book.clone(),
            sink: gnome.cursor.sink.clone(),
            live: RefCell::new(Live {
                feed: None,
                end: StreamEnd::default(),
                other: None,
                node: cast.node,
                cast: Some(cast),
                connector,
                fed: None,
                wants_apart: false,
                other_due: false,
                lost: None,
                next_try: Instant::now(),
                seen: (None, None, None),
                closed: false,
            }),
        };
        {
            let live = output.live.borrow();
            let virtual_ = matches!(output.made, Made::Monitor { .. });
            output.own(
                live.cast.as_ref().expect("made with it"),
                &live.connector,
                virtual_,
            );
        }
        output
    }

    /// Session `cast` is this output's, of `connector`: Mutter closing it is news.
    /// `virtual_`: the monitor's own (`RecordVirtual`).
    pub(super) fn own(&self, cast: &Cast, connector: &str, virtual_: bool) {
        let events = self.mutter.events();
        if virtual_ {
            events.ours_virtual(&cast.session);
        } else {
            let shows = (self.made == Made::Display).then_some(connector);
            events.ours(&cast.session, shows);
        }
    }

    /// The pointer mode of its own stream: apart for a monitor of ours (Mutter sends
    /// a picture as soon as a reader takes `RecordVirtual`'s stream, which 49 does not
    /// for `RecordMonitor` of such a monitor on a still screen, and the pointer goes
    /// apart for every headset of now), drawn in for a display of the PC.
    fn own_mode(&self) -> CursorMode {
        match self.made {
            Made::Monitor { .. } => CursorMode::Metadata,
            Made::Display => CursorMode::Embedded,
        }
    }

    /// Feeds the encoder `live.fed` from its own stream where that has the pointer as
    /// wanted, else from a second stream of it that has (made if there is none yet).
    pub(super) fn feed(&self, live: &mut Live) -> Result<()> {
        live.unfed();
        live.other_due = false;
        let wanted = if live.wants_apart {
            CursorMode::Metadata
        } else {
            CursorMode::Embedded
        };
        let own = self.own_mode();
        // A second stream waits while a closing is told apart (see `refuse_new`):
        // fed once it is over (see `health`).
        if wanted != own && live.other.is_none() && self.mutter.events().deciding() {
            debug!(
                "{}: its second stream waits while a closing is told apart",
                self.key
            );
            live.other_due = true;
            return Ok(());
        }
        let Some((appsrc, pause)) = live.fed.clone() else {
            return Ok(());
        };
        let every = Duration::from_millis(KEEPALIVE_MS.into());
        let start = |node: u32, tap: Option<CursorTap>, size| {
            Feed::start(
                node,
                &format!("{} node {node}", self.key),
                appsrc.clone(),
                pause.clone(),
                every,
                tap,
                size,
            )
        };
        let tap = || {
            let tap = CursorTap::new(self.key.clone(), self.sink.clone());
            // A display of the PC, copied off it (see `pipewire::pointer`).
            if self.made == Made::Display {
                tap.on_a_pc_display()
            } else {
                tap
            }
        };
        // Its own stream, at the size it was made (Mutter takes the size read).
        let own_feed = |live: &Live| {
            let size = match self.made {
                Made::Monitor { w, h, .. } => Some((w, h)),
                Made::Display => None,
            };
            start(live.node, (own == CursorMode::Metadata).then(tap), size)
        };
        if wanted == own {
            if let Some(other) = live.other.take() {
                self.mutter.stop(&other.session);
            }
            let feed = own_feed(live)?;
            live.fed(feed);
            return Ok(());
        }
        if live.other.is_none() {
            match self.mutter.record_monitor(&live.connector, wanted) {
                Ok(cast) => {
                    info!(
                        "{}: a stream with the pointer {}, PipeWire node {}",
                        self.key,
                        if live.wants_apart {
                            "apart"
                        } else {
                            "drawn in"
                        },
                        cast.node
                    );
                    self.own(&cast, &live.connector, false);
                    live.other = Some(cast);
                }
                Err(e) => warn!("{}: no second stream: {e:#}", self.key),
            }
        }
        if let Some(other) = &live.other {
            match start(other.node, live.wants_apart.then(tap), None) {
                Ok(feed) => {
                    live.fed(feed);
                    return Ok(());
                }
                Err(e) => warn!("{}: no second stream: {e:#}", self.key),
            }
            if let Some(other) = live.other.take() {
                self.mutter.stop(&other.session);
            }
        }
        // Its own stream, the pointer as it has it, rather than no picture.
        let feed = own_feed(live)?;
        live.fed(feed);
        Ok(())
    }

    /// Its streams closed by Mutter: why.
    fn why_closed(&self, live: &Live) -> Closed {
        let events = self.mutter.events();
        let mut why = Closed::No;
        for cast in [&live.cast, &live.other].into_iter().flatten() {
            let there = |shown: &[String]| still_there(&*self.mutter, shown);
            match events.why_closed(&cast.session, || self.mutter.locked_now(), there) {
                Closed::No => {}
                Closed::NotYet if why == Closed::No => why = Closed::NotYet,
                Closed::NotYet => {}
                other => return other,
            }
        }
        why
    }

    /// Mutter closed a stream of it alone while what it shows is still there: Mutter
    /// 46 closes every `RecordMonitor` session when the displays are configured (a
    /// layout placed), so a display of the PC (or a monitor's second stream) shown
    /// would close at each layout, and its going would lay the desktop out again. That
    /// stream is made again and the encoder fed anew (its stream's break starts it
    /// over). An error where it cannot be: a monitor of ours whose own stream
    /// (`RecordVirtual`) closed is gone, as is a display no longer on.
    fn reopen(&self, live: &mut Live) -> Result<()> {
        let events = self.mutter.events();
        let own_closed = live
            .cast
            .as_ref()
            .is_some_and(|c| events.has_closed(&c.session));
        if own_closed && self.made != Made::Display {
            bail!("its monitor is gone");
        }
        let on = self
            .mutter
            .state()
            .is_ok_and(|s| s.logical_of(&live.connector).is_some());
        if !on {
            bail!("{} is not on any more", live.connector);
        }
        live.unfed();
        if let Some(other) = live.other.take_if(|o| events.has_closed(&o.session)) {
            events.forget(&other.session);
        }
        if own_closed && let Some(old) = live.cast.take() {
            events.forget(&old.session);
            let cast = self
                .mutter
                .record_monitor(&live.connector, CursorMode::Embedded)?;
            self.own(&cast, &live.connector, false);
            live.node = cast.node;
            live.cast = Some(cast);
        }
        info!(
            "{}: Mutter closed its stream alone, {} still there: streamed again",
            self.key, live.connector
        );
        self.feed(live)
    }

    /// Lost to the lock screen: its streams are gone, the encoder waits.
    fn lose(&self, live: &mut Live) {
        live.unfed();
        let events = self.mutter.events();
        for cast in [live.other.take(), live.cast.take()].into_iter().flatten() {
            events.forget(&cast.session);
        }
        live.lost = Some(Instant::now());
        live.seen = (None, None, None);
        // Its connector may go to another monitor meanwhile.
        if matches!(self.made, Made::Monitor { .. }) {
            self.book.lock().unwrap().ours.remove(&self.key);
        }
        info!(
            "{}: closed by the lock screen; made again once it is unlocked",
            self.key
        );
    }

    /// Makes it again after the lock screen, where it was, and feeds the encoder.
    fn remake(&self, live: &mut Live) -> Result<()> {
        let cast = match self.made {
            Made::Monitor { .. } => {
                let (cast, connector) =
                    make_monitor(&*self.mutter, &self.book, self.made, &self.key)?;
                let book = self.book.lock().unwrap();
                if let Some(plan) = &book.plan
                    && let Err(e) = apply_plan(&*self.mutter, &book, plan)
                {
                    warn!("{}: not back in its place: {e:#}", self.key);
                }
                live.connector = connector;
                cast
            }
            Made::Display => self
                .mutter
                .record_monitor(&live.connector, CursorMode::Embedded)?,
        };
        info!(
            "{}: made again on {}, PipeWire node {}",
            self.key, live.connector, cast.node
        );
        self.own(
            &cast,
            &live.connector,
            matches!(self.made, Made::Monitor { .. }),
        );
        live.node = cast.node;
        live.cast = Some(cast);
        live.lost = None;
        self.feed(live)
    }

    /// A display of the PC that Mutter no longer lists (unplugged while the screen was
    /// locked): it will not be shown again.
    fn unplugged(&self, live: &Live) -> bool {
        self.made == Made::Display
            && self
                .mutter
                .state()
                .is_ok_and(|s| s.monitor(&live.connector).is_none())
    }

    /// Its size and scale as Mutter lists them, asked again only after the displays
    /// changed.
    fn look(&self, live: &mut Live) -> (Option<(u32, u32)>, Option<u16>) {
        let changes = self.mutter.events().changes();
        if live.seen.0 != Some(changes) {
            let state = self.mutter.state().ok();
            let listed = state.as_ref().and_then(|s| {
                let mode = s.monitor(&live.connector)?.current()?;
                let size = (u32::try_from(mode.w).ok()?, u32::try_from(mode.h).ok()?);
                let scale = s
                    .logical_of(&live.connector)
                    .map(|l| (l.scale * 100.0).round() as u16);
                Some((size, scale))
            });
            live.seen = (
                state.is_some().then_some(changes),
                listed.map(|l| l.0),
                listed.and_then(|l| l.1),
            );
        }
        (live.seen.1, live.seen.2)
    }
}

impl Output for GnomeOutput {
    fn key(&self) -> &OutputKey {
        &self.key
    }

    fn desk_scale(&self) -> Option<u16> {
        let mut live = self.live.borrow_mut();
        if live.lost.is_some() || self.made == Made::Display {
            return None;
        }
        self.look(&mut live).1
    }

    /// Paused while the screen is locked, and made again once it is unlocked (a display
    /// of the PC unplugged meanwhile is closed then); closed when the person stopped it
    /// on the PC, or when Mutter closed it alone and it cannot be streamed again (a
    /// display unplugged; see [`GnomeOutput::reopen`]). Closed a moment ago for a
    /// reason not known yet, or its stream ended a moment ago with no word from Mutter
    /// yet, it is paused too: its stream breaking meanwhile makes nothing anew. Its
    /// stream ended quietly (nothing on the encoder's bus) with no word from
    /// Mutter in [`LOCK_WITHIN`], it is closed: nothing else would ever feed it.
    fn health(&self) -> OutputHealth {
        let mut live = self.live.borrow_mut();
        let live = &mut *live;
        if live.closed {
            return OutputHealth::Closed;
        }
        if live.lost.is_none() {
            let not_yet = OutputHealth::Paused {
                error: prostir_proto::state::ErrorCode::OTHER,
                why: "Mutter closed its stream; why is not known yet".into(),
            };
            match self.why_closed(live) {
                // Its stream ended before Mutter said it closed the session (the
                // signal may come later): the encoder's break makes nothing anew
                // meanwhile. No word in a while, it goes on: its encoder broke and
                // starts over; where it did not (the stream ended quietly), the output
                // is closed, and made again or shown again after a rest.
                Closed::No if live.end.at().is_some_and(|at| at.elapsed() < LOCK_WITHIN) => {
                    return not_yet;
                }
                Closed::No if live.end.at().is_some() && !live.end.told() => {
                    warn!(
                        "{}: its stream ended without a word from Mutter or an error: closed",
                        self.key
                    );
                    live.closed = true;
                    return OutputHealth::Closed;
                }
                Closed::No => {}
                Closed::NotYet => return not_yet,
                Closed::Stopped => return OutputHealth::Closed,
                Closed::Gone => {
                    if let Err(e) = self.reopen(live) {
                        warn!("{}: closed by Mutter: {e:#}", self.key);
                        live.closed = true;
                        return OutputHealth::Closed;
                    }
                }
                Closed::Locked => self.lose(live),
            }
        }
        if let Some(since) = live.lost {
            let paused = OutputHealth::Paused {
                error: prostir_proto::state::ErrorCode::LOCKED,
                why: "the PC's screen is locked".into(),
            };
            let events = self.mutter.events();
            if events.stopped() {
                return OutputHealth::Closed;
            }
            // Not while a closing is told apart: its session would turn the
            // person's Stop into each stream's end alone.
            if events.locked() || events.deciding() || Instant::now() < live.next_try {
                return paused;
            }
            if let Err(e) = self.remake(live) {
                if self.unplugged(live) || given_up(since, events.unlocked_at(), Instant::now()) {
                    warn!("{}: not made again after the lock screen: {e:#}", self.key);
                    return OutputHealth::Closed;
                }
                debug!("{}: not made again yet: {e:#}", self.key);
                live.next_try = Instant::now() + REMAKE_EVERY;
                return paused;
            }
        }
        if live.other_due {
            if self.mutter.events().deciding() {
                return OutputHealth::Paused {
                    error: prostir_proto::state::ErrorCode::OTHER,
                    why: "Mutter closed a stream a moment ago; why is not known yet".into(),
                };
            }
            if let Err(e) = self.feed(live) {
                warn!("{}: not fed: {e:#}", self.key);
            }
        }
        if let Made::Monitor { w, h, .. } = self.made
            && let (Some(size), _) = self.look(live)
            && size != (w, h)
        {
            return OutputHealth::Resized {
                w: size.0,
                h: size.1,
            };
        }
        OutputHealth::Live
    }

    fn source(&self) -> FrameSource {
        let live = self.live.borrow();
        FrameSource {
            input: input_for(live.node, REFRESH),
            origin: match self.made {
                Made::Monitor { .. } => Origin::Monitor,
                Made::Display => Origin::Capture,
            },
            memory: Memory::DmaBuf,
            cursor: if live.wants_apart {
                Cursor::Separate
            } else {
                Cursor::InFrame
            },
        }
    }

    /// Mutter's stream is read from PipeWire into the encoder (see [`Feed`]); while
    /// the output is lost to the lock screen, once it is made again.
    fn attach(&mut self, encoder: &Encoder) -> Result<()> {
        let mut live = self.live.borrow_mut();
        live.unfed();
        let appsrc = encoder
            .appsrc()
            .ok_or_else(|| anyhow!("the encoder takes no pushed frames"))?;
        live.fed = Some((appsrc, encoder.paused()));
        if live.lost.is_some() {
            return Ok(());
        }
        let result = self.feed(&mut live);
        if result.is_err() {
            live.fed = None;
        }
        result
    }

    fn detach(&mut self) {
        let live = self.live.get_mut();
        live.unfed();
        live.fed = None;
    }

    fn set_cursor_apart(&mut self, apart: bool) {
        self.live.get_mut().wants_apart = apart;
    }

    fn make_primary(&self) {
        let book = self.book.lock().unwrap();
        if let Err(e) = keep_primary(&*self.mutter, &book, &self.key) {
            warn!("GNOME: {e:#}");
        }
    }
}

impl Drop for GnomeOutput {
    fn drop(&mut self) {
        let live = self.live.get_mut();
        live.feed = None;
        for cast in [live.other.take(), live.cast.take()].into_iter().flatten() {
            self.mutter.stop(&cast.session);
        }
        if matches!(self.made, Made::Monitor { .. }) {
            self.book.lock().unwrap().ours.remove(&self.key);
        }
        info!("{}: stream stopped", self.key);
    }
}
