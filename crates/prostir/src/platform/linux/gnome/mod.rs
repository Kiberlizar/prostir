//! GNOME (Mutter on Wayland, 46 and newer): virtual monitors are Mutter's
//! `RecordVirtual` streams, placed through `DisplayConfig.ApplyMonitorsConfig`, read
//! from PipeWire as KWin's are (`pipewire/`); the mouse and the keyboard through
//! Mutter's RemoteDesktop and libei (`input/mutter.rs`). All of it over Mutter's
//! private D-Bus interfaces (`bus.rs`): no dialog, no extension; Mutter shows that the
//! screen is shared in the panel, with a Stop button.
//!
//! Mutter makes a monitor of `RecordVirtual` only once a reader takes its stream, at
//! the size the reader takes: a holder reads it at the monitor's size until the
//! monitor is there (`pipewire/hold.rs`), and the encoder's feed asks for the same
//! size. The monitor is found as the one that was not there before. Mutter names it
//! `Meta-N`, a name it gives again later: the core knows it as `Prostir-N` instead (its
//! number), kept while the monitor is made anew.
//!
//! Without a Shell extension there are no windows: no window panels, no focus, no
//! window brought to a monitor, and no mouse position. Pictures of a monitor come from
//! its stream.
//!
//! The screen locked, gnome-shell closes every stream: the outputs say they are paused
//! (`LOCKED`), and once it is unlocked each is made again where it was, its encoder
//! fed anew without starting over. The panel's Stop closes them too: that is the
//! person's will, nothing is made again, and the headsets' sessions end (see
//! [`Desktop::stopped_on_pc`]). Mutter leaving the bus ends Prostir, as Sway does.

pub mod bus;
pub mod config;
pub mod events;
#[cfg(test)]
mod live;
#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow, bail};
use gstreamer_app::AppSrc;
use log::{debug, info, warn};

use super::pipewire::pointer::{CursorTap, SinkSlot};
use super::pipewire::{Feed, KEEPALIVE_MS, StreamEnd, input_for};
use crate::encoder::{Encoder, Pause};
use crate::errors::UserError;
use crate::platform::{
    AddModel, Cursor, CursorSink, CursorSource, DeskPlan, Desktop, DesktopCaps, FrameSource,
    Geometry, GpuDevices, Injects, Memory, NotYet, OpenInput, Origin, Output, OutputHealth,
    OutputKey, Outputs, PhysicalDisplay, Pointer, Scales, VirtualSpec, Windows,
};
use bus::{Cast, CursorMode, Mutter};
use config::{Changes, Layout, Monitor, State};
use events::{Closed, LOCK_WITHIN};

/// Whether this session is GNOME's: Mutter's `ScreenCast` and `DisplayConfig` are on
/// the session bus.
pub fn running() -> bool {
    zbus::blocking::Connection::session().is_ok_and(|c| bus::present(&c))
}

/// The sizes Mutter makes virtual monitors in, in pixels.
const WIDTHS: std::ops::RangeInclusive<u32> = 320..=7680;
const HEIGHTS: std::ops::RangeInclusive<u32> = 240..=4320;

/// How long a new monitor may take to show up once its stream is read (0.1 to 0.2 s
/// usually, once more than 2.5 s on a busy PC); less in the tests.
const MONITOR_WITHIN: Duration = if cfg!(test) {
    Duration::from_secs(1)
} else {
    Duration::from_secs(5)
};
/// How often the state is asked while waiting for it.
const LOOK_EVERY: Duration = Duration::from_millis(50);
/// The refresh rate of Mutter's virtual monitors, in mHz.
const REFRESH: u32 = 60_000;
/// The primary monitor is looked at after the displays changed, at most this often,
/// and without a change this often.
const PRIMARY_SETTLE: Duration = Duration::from_secs(2);
const PRIMARY_ANYWAY: Duration = Duration::from_secs(10);
/// After the screen is unlocked, an output lost to the lock is made again, tried this
/// often; after this long from the unlock without it, it counts as closed (the core
/// makes it anew).
const REMAKE_EVERY: Duration = Duration::from_secs(1);
const REMAKE_GIVE_UP: Duration = Duration::from_secs(30);

/// Whether an output lost to the lock screen at `lost` is not made again any more:
/// [`REMAKE_GIVE_UP`] from the unlock (`unlocked`, the last one), however long the lock.
fn given_up(lost: Instant, unlocked: Option<Instant>, now: Instant) -> bool {
    let from = unlocked.map_or(lost, |u| u.max(lost));
    now.saturating_duration_since(from) >= REMAKE_GIVE_UP
}

/// What the core knows of GNOME's monitors of ours, shared by the desktop and its
/// outputs.
#[derive(Default)]
struct Book {
    /// Each monitor of ours: its connector now (`Meta-N`).
    ours: HashMap<OutputKey, String>,
    /// The last layout placed: a monitor made again goes back to it.
    plan: Option<DeskPlan>,
}

impl Book {
    /// The connector of output `key`: ours by the book, else the key itself (a display
    /// of the PC, another program's monitor).
    fn connector(&self, key: &OutputKey) -> String {
        self.ours
            .get(key)
            .cloned()
            .unwrap_or_else(|| key.as_str().to_owned())
    }

    /// The key of the output on `connector`.
    fn key(&self, connector: &str) -> OutputKey {
        self.ours
            .iter()
            .find(|(_, c)| *c == connector)
            .map_or_else(|| OutputKey::new(connector), |(k, _)| k.clone())
    }

    /// The connectors of our monitors Mutter lists, which a configuration keeps.
    fn kept<'a>(&'a self, state: &State) -> Vec<&'a str> {
        self.ours
            .values()
            .map(String::as_str)
            .filter(|c| state.monitor(c).is_some())
            .collect()
    }
}

/// GNOME as the desktop.
pub struct Gnome {
    caps: DesktopCaps,
    mutter: Arc<dyn Mutter>,
    book: Arc<Mutex<Book>>,
    layout: Layout,
    cursor: GnomeCursor,
    input: Option<Arc<dyn OpenInput>>,
    /// The primary monitor was last looked at: at which change of the displays, when.
    primary_looked: (u64, Option<Instant>),
    _gpu: GpuDevices,
}

impl Gnome {
    pub fn connect(gpu: GpuDevices) -> Result<Self> {
        let mutter: Arc<dyn Mutter> = Arc::new(bus::Bus::connect()?);
        Self::with(mutter, super::input::for_gnome(), gpu)
    }

    fn with(mutter: Arc<dyn Mutter>, input: super::input::Found, gpu: GpuDevices) -> Result<Self> {
        let state = mutter.state()?;
        info!(
            "GNOME: {} layout, {} monitor(s)",
            match state.layout {
                Layout::Logical => "logical",
                Layout::Physical => "physical",
            },
            state.monitors.len()
        );
        Ok(Self {
            caps: DesktopCaps {
                name: "GNOME",
                virtual_monitors: Ok(AddModel::OneByOne),
                has_primary: true,
                origin_is_primary: false,
                // Each size has its own (see `scales_for`): these all common sizes have.
                scales: Scales::Steps(match state.layout {
                    Layout::Logical => vec![100, 125, 200],
                    Layout::Physical => vec![100],
                }),
                scales_in_place: state.layout == Layout::Logical,
                refresh: vec![60],
                // No screenshot of one output without a Shell extension.
                screenshot_one_output: false,
                injects: input.as_ref().map_or(Injects::NONE, |(i, _)| *i),
                // Mutter closes the sessions of a connection that is gone.
                cleans_up_after_crash: true,
            },
            mutter,
            book: Arc::default(),
            layout: state.layout,
            cursor: GnomeCursor::default(),
            input: input.map(|(_, open)| open),
            primary_looked: (0, None),
            _gpu: gpu,
        })
    }

    /// Whether the person stopped Prostir's streams, or the screen is locked: no new
    /// monitor then. Mutter closed a stream of ours a moment ago: not yet
    /// ([`NotYet`], until why is told apart, up to [`LOCK_WITHIN`]), as a session
    /// started meanwhile would turn the person's Stop into each stream's end alone.
    /// Never waited for here: the core goes on with the other outputs meanwhile.
    fn refuse_new(&self) -> Result<()> {
        let events = self.mutter.events();
        settle(&*self.mutter);
        if events.stopped() {
            bail!("the screen sharing was stopped on the PC");
        }
        if events.locked() {
            return Err(anyhow!("the PC's screen is locked").context(UserError::Locked));
        }
        if let Some(left) = events.deciding_for() {
            return Err(anyhow!(NotYet(left.max(LOOK_EVERY)))
                .context("Mutter closed a stream a moment ago; why is not known yet"));
        }
        Ok(())
    }
}

/// Whether Mutter still lists every display of `shown`.
fn still_there(mutter: &dyn Mutter, shown: &[String]) -> bool {
    mutter
        .state()
        .is_ok_and(|s| shown.iter().all(|c| s.monitor(c).is_some()))
}

/// Tells apart each closing heard whose moment is over (see [`events::Events::why_closed`]),
/// so that the person's Stop is known before anything new is started.
fn settle(mutter: &dyn Mutter) {
    let events = mutter.events();
    for path in events.closings() {
        events.why_closed(&path, || mutter.locked_now(), |s| still_there(mutter, s));
    }
}

/// Every output of `state`, by key.
fn outputs_of(state: &State, book: &Book) -> Outputs {
    state
        .monitors
        .iter()
        .map(|m| {
            let geometry = match state.logical_of(m.connector()) {
                Some(l) => {
                    let (w, h) = state.size_of(l);
                    Geometry {
                        x: l.x,
                        y: l.y,
                        w,
                        h,
                        priority: l.primary.then_some(1),
                        enabled: true,
                        is_virtual: m.is_virtual(),
                    }
                }
                None => Geometry {
                    x: 0,
                    y: 0,
                    w: 0,
                    h: 0,
                    priority: None,
                    enabled: false,
                    is_virtual: m.is_virtual(),
                },
            };
            (book.key(m.connector()), geometry)
        })
        .collect()
}

/// The PC's own displays that are on (not the panel of a closed laptop), the one to
/// show by default first among externals.
fn physical_of(state: &State, lid_open: bool) -> Vec<PhysicalDisplay> {
    let mut real: Vec<&Monitor> = state
        .monitors
        .iter()
        .filter(|m| !m.is_virtual() && state.logical_of(m.connector()).is_some())
        .filter(|m| lid_open || !m.builtin)
        .collect();
    real.sort_by_key(|m| (m.builtin, m.connector().to_owned()));
    real.iter()
        .enumerate()
        .map(|(i, m)| {
            let (_, vendor, product, serial) = &m.id;
            let said: Vec<&str> = [vendor, product, serial]
                .into_iter()
                .map(String::as_str)
                .filter(|w| !w.is_empty())
                .collect();
            PhysicalDisplay {
                key: OutputKey::new(m.connector()),
                label: m
                    .name
                    .clone()
                    .filter(|n| !n.trim().is_empty())
                    .unwrap_or_else(|| {
                        crate::platform::display_label(vendor, product, m.connector())
                    }),
                edid: (!said.is_empty()).then(|| said.join(" ")),
                builtin: m.builtin,
                size: m
                    .current()
                    .and_then(|c| u32::try_from(c.w).ok().zip(u32::try_from(c.h).ok())),
                default: i == 0,
            }
        })
        .collect()
}

/// Waits for the monitor of ours Mutter makes at `w`x`h`: one of `RecordVirtual` that
/// `before` did not have, on the desktop. Its connector.
fn new_monitor(mutter: &dyn Mutter, before: &State, w: u32, h: u32) -> Result<String> {
    let until = Instant::now() + MONITOR_WITHIN;
    loop {
        let state = mutter.state()?;
        let new: Vec<&Monitor> = state
            .monitors
            .iter()
            .filter(|m| m.is_recorded() && !before.monitors.iter().any(|b| b.id == m.id))
            .filter(|m| state.logical_of(m.connector()).is_some())
            .collect();
        let sized: Vec<&&Monitor> = new
            .iter()
            .filter(|m| {
                m.current()
                    .is_some_and(|c| (c.w, c.h) == (w as i32, h as i32))
            })
            .collect();
        match sized.as_slice() {
            [one] => return Ok(one.connector().to_owned()),
            [] => {}
            _ => bail!("Mutter made more than one monitor of {w}x{h} at once"),
        }
        if Instant::now() >= until {
            bail!(
                "Mutter made no monitor of {w}x{h} in {} s",
                MONITOR_WITHIN.as_secs()
            );
        }
        std::thread::sleep(LOOK_EVERY);
    }
}

/// Lays the displays out as `plan` says (by key, through `book`), only where that
/// differs from Mutter's state; checked as it was taken. A serial that went stale in
/// between is tried once more.
fn apply_plan(mutter: &dyn Mutter, book: &Book, plan: &DeskPlan) -> Result<()> {
    let places: Vec<(String, i32, i32)> = plan
        .positions
        .iter()
        .map(|(k, x, y)| (book.connector(k), *x, *y))
        .collect();
    let scales: Vec<(String, u16)> = plan
        .scales
        .iter()
        .map(|(k, p)| (book.connector(k), *p))
        .collect();
    let primary = plan.primary.as_ref().map(|k| book.connector(k));
    let changes = Changes {
        places: places
            .iter()
            .map(|(c, x, y)| (c.as_str(), *x, *y))
            .collect(),
        scales: scales.iter().map(|(c, p)| (c.as_str(), *p)).collect(),
        primary: primary.as_deref(),
    };
    apply_changes(mutter, book, &changes)
}

/// Applies `changes` to Mutter's state now (see [`apply_plan`]).
fn apply_changes(mutter: &dyn Mutter, book: &Book, changes: &Changes<'_>) -> Result<()> {
    let mut tried = false;
    let config = loop {
        let state = mutter.state()?;
        let config = config::configure(&state, changes, &book.kept(&state))?;
        if config::unchanged(&state, &config) {
            return Ok(());
        }
        match mutter.apply(&config) {
            Ok(()) => break config,
            Err(e) if !tried && mutter.state().is_ok_and(|s| s.serial != state.serial) => {
                debug!("GNOME: the displays changed meanwhile: {e:#}");
                tried = true;
            }
            Err(e) => return Err(e),
        }
    };
    let state = mutter.state()?;
    if !config::taken(&state, &config) {
        bail!("Mutter did not take the layout");
    }
    Ok(())
}

impl Desktop for Gnome {
    fn caps(&self) -> &DesktopCaps {
        &self.caps
    }

    fn outputs(&self) -> Outputs {
        match self.mutter.state() {
            Ok(state) => outputs_of(&state, &self.book.lock().unwrap()),
            Err(e) => {
                warn!("GNOME: {e:#}");
                Outputs::new()
            }
        }
    }

    fn physical(&self) -> Vec<PhysicalDisplay> {
        match self.mutter.state() {
            Ok(state) => physical_of(&state, crate::platform::linux::system::lid_open()),
            Err(e) => {
                warn!("GNOME: {e:#}");
                Vec::new()
            }
        }
    }

    fn scales_for(&self, w: u32, h: u32) -> Scales {
        Scales::Steps(match self.layout {
            Layout::Logical => config::scales_for(w, h),
            Layout::Physical => vec![100],
        })
    }

    fn make(&mut self, spec: &VirtualSpec) -> Result<Box<dyn Output>> {
        self.refuse_new()?;
        if !WIDTHS.contains(&spec.w)
            || !HEIGHTS.contains(&spec.h)
            || !self.scales_for(spec.w, spec.h).allows(spec.scale)
        {
            bail!("monitor {spec} is out of range");
        }
        let key = OutputKey::new(format!("Prostir-{}", spec.number));
        let made = Made::Monitor {
            w: spec.w,
            h: spec.h,
            scale: spec.scale,
        };
        let (cast, connector) = make_monitor(&*self.mutter, &self.book, made, &key)?;
        info!(
            "GNOME: {key} is {connector}, {spec}, PipeWire node {}",
            cast.node
        );
        Ok(Box::new(GnomeOutput::new(key, made, cast, connector, self)))
    }

    fn show(&mut self, key: &OutputKey) -> Result<Box<dyn Output>> {
        self.refuse_new()?;
        let cast = self
            .mutter
            .record_monitor(key.as_str(), CursorMode::Embedded)?;
        info!("GNOME: showing {key}, PipeWire node {}", cast.node);
        Ok(Box::new(GnomeOutput::new(
            key.clone(),
            Made::Display,
            cast,
            key.as_str().to_owned(),
            self,
        )))
    }

    fn place(&mut self, plan: &DeskPlan, _current: &Outputs) -> Result<()> {
        let mut book = self.book.lock().unwrap();
        book.plan = Some(plan.clone());
        apply_plan(&*self.mutter, &book, plan)
    }

    /// Mutter can give the primary monitor to another after the displays changed
    /// (one came or went): looked at after each change (not more often than every 2
    /// s), and every 10 s anyway. GNOME's panel follows the primary by itself.
    fn keep_primary(&mut self, ours: &OutputKey) {
        let now = Instant::now();
        let changes = self.mutter.events().changes();
        let (seen, last) = self.primary_looked;
        let due = last.is_none_or(|t| {
            let since = now.duration_since(t);
            (changes != seen && since >= PRIMARY_SETTLE) || since >= PRIMARY_ANYWAY
        });
        if !due {
            return;
        }
        self.primary_looked = (changes, Some(now));
        let book = self.book.lock().unwrap();
        if let Err(e) = keep_primary(&*self.mutter, &book, ours) {
            warn!("GNOME: {e:#}");
        }
    }

    fn windows(&mut self) -> Option<&mut dyn Windows> {
        None
    }

    fn pointer(&mut self) -> Option<&mut dyn Pointer> {
        None
    }

    fn cursor(&mut self) -> Option<&mut dyn CursorSource> {
        Some(&mut self.cursor)
    }

    fn input(&mut self) -> Option<Arc<dyn OpenInput>> {
        self.input.clone()
    }

    fn stopped_on_pc(&self) -> bool {
        self.mutter.events().stopped()
    }

    fn no_windows_why(&self) -> Option<&'static str> {
        Some(crate::i18n::t("pc-gnome-no-windows"))
    }
}

/// Makes `ours` the primary monitor if Mutter has another.
fn keep_primary(mutter: &dyn Mutter, book: &Book, ours: &OutputKey) -> Result<()> {
    let connector = book.connector(ours);
    let state = mutter.state()?;
    if state.logical_of(&connector).is_none_or(|l| l.primary) {
        return Ok(());
    }
    info!("GNOME: the primary monitor is not {ours}: making it so again");
    apply_changes(
        mutter,
        book,
        &Changes {
            primary: Some(&connector),
            ..Changes::default()
        },
    )
}

/// A new monitor `made` for output `key`: its session and its connector, at its
/// scale.
fn make_monitor(
    mutter: &dyn Mutter,
    book: &Mutex<Book>,
    made: Made,
    key: &OutputKey,
) -> Result<(Cast, String)> {
    let Made::Monitor { w, h, scale } = made else {
        bail!("{key} is a display of the PC");
    };
    let before = mutter.state()?;
    let cast = mutter.record_virtual(CursorMode::Metadata)?;
    let made = (|| {
        let holder = mutter.hold(cast.node, w, h)?;
        let connector = new_monitor(mutter, &before, w, h);
        drop(holder);
        let connector = connector?;
        let mut book = book.lock().unwrap();
        book.ours.insert(key.clone(), connector.clone());
        if scale != 100 {
            let changes = Changes {
                scales: vec![(connector.as_str(), scale)],
                ..Changes::default()
            };
            if let Err(e) = apply_changes(mutter, &book, &changes) {
                book.ours.remove(key);
                return Err(e.context(format!("{connector} at {scale} %")));
            }
        }
        Ok(connector)
    })();
    match made {
        Ok(connector) => Ok((cast, connector)),
        Err(e) => {
            mutter.stop(&cast.session);
            Err(e)
        }
    }
}

/// Mutter tells the pointer apart in the metadata of streams made so (`cursor-mode`
/// 2): each output's stream with the pointer apart tells the core's sink, kept here.
#[derive(Default)]
struct GnomeCursor {
    sink: SinkSlot,
}

impl CursorSource for GnomeCursor {
    fn set_apart(&mut self, sink: Option<CursorSink>) {
        *self.sink.lock().unwrap() = sink;
    }

    /// The pointer mode is a stream's from when it is made: an output's encoder starts
    /// over on a stream that has it apart (see [`GnomeOutput`]).
    fn restarts_streams(&self) -> bool {
        true
    }
}

/// What an output is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Made {
    /// A monitor of ours of this size and scale.
    Monitor { w: u32, h: u32, scale: u16 },
    /// A display of the PC, streamed as it is.
    Display,
}

/// A monitor of ours or a display of the PC, streamed.
///
/// Its own stream has the pointer apart (in its metadata) for a monitor of ours, drawn
/// in for a display of the PC (see [`GnomeOutput::own_mode`]). While the pointer is
/// wanted the other way, a second stream of it made so (`RecordMonitor`, a session of
/// its own) feeds the encoder instead; it goes once its own stream will do again.
struct GnomeOutput {
    key: OutputKey,
    made: Made,
    mutter: Arc<dyn Mutter>,
    book: Arc<Mutex<Book>>,
    sink: SinkSlot,
    /// What changes as it streams; `health` may make it anew (after the lock screen).
    live: RefCell<Live>,
}

struct Live {
    // Field order matters: the feed stops before the streams it reads go.
    /// Mutter's frames going into the current encoder.
    feed: Option<Feed>,
    /// When the feed's stream ended (see [`GnomeOutput::health`]).
    end: StreamEnd,
    /// The second stream, with the pointer the other way.
    other: Option<Cast>,
    /// The stream; none while it is lost to the lock screen.
    cast: Option<Cast>,
    /// The PipeWire node of the stream, the last one it had.
    node: u32,
    /// The monitor's connector (`Meta-N`, or the display's).
    connector: String,
    /// The encoder fed: its input and its pause, to feed it again.
    fed: Option<(AppSrc, Arc<Pause>)>,
    /// The next encoder is fed with the pointer apart.
    wants_apart: bool,
    /// Not fed yet: its second stream waits until a closing is told apart.
    other_due: bool,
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
    fn new(key: OutputKey, made: Made, cast: Cast, connector: String, gnome: &Gnome) -> Self {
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
    fn own(&self, cast: &Cast, connector: &str, virtual_: bool) {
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
    fn feed(&self, live: &mut Live) -> Result<()> {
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
