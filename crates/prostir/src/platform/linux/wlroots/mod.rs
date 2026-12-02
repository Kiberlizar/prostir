//! What every wlroots desktop shares (Hyprland, Sway): an output captured with
//! `wlr-screencopy` ([`WlrOutput`], `screencopy.rs`), the pointer apart through
//! `ext-image-copy-capture` ([`WlrCursor`], `pointer.rs`), the outputs as the desktop
//! lists them ([`Head`]), and what Prostir keeps of its layout while it is the desktop
//! ([`Kept`]): the settings of its own outputs, put back after a config reload, and
//! where the real displays stood, put back when it goes.
//!
//! Each desktop speaks its own IPC: it reads its outputs into [`Head`]s and sends
//! [`Rule`]s its own way ([`SendRules`]); its outputs ask it through [`Heads`].

pub mod pointer;
pub mod screencopy;

use std::cell::Cell;
use std::collections::BTreeMap;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use anyhow::Result;
use log::{info, warn};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_registry;
use wayland_client::{Connection, Dispatch, QueueHandle};

use crate::encoder::Encoder;
use crate::platform::linux::{is_panel, screenshot as shot};
use crate::platform::{
    Cursor, CursorSink, CursorSource, FrameSource, Geometry, Memory, Origin, Output, OutputHealth,
    OutputKey, Outputs, PhysicalDisplay, Scales,
};
use pointer::{Overlay, PointerHub, SinkSlot, Units};
use screencopy::Capture;

/// An output as the desktop reports it.
#[derive(Debug, Clone, PartialEq)]
pub struct Head {
    pub name: String,
    /// Mode in pixels.
    pub width: i32,
    pub height: i32,
    pub refresh: f64,
    /// Logical position.
    pub x: i32,
    pub y: i32,
    pub scale: f64,
    pub focused: bool,
    pub disabled: bool,
    /// What the display says it is (its EDID), each empty when it says nothing.
    pub make: String,
    pub model: String,
    pub serial: String,
}

impl Head {
    /// Size on the desktop, after scaling.
    pub fn logical(&self) -> (i32, i32) {
        (
            (f64::from(self.width) / self.scale).round() as i32,
            (f64::from(self.height) / self.scale).round() as i32,
        )
    }
}

/// Every output as [`Outputs`]; `is_virtual` tells ours and other tools' from the
/// displays of the PC.
pub fn geometries(heads: Vec<Head>, is_virtual: &dyn Fn(&str) -> bool) -> Outputs {
    heads
        .into_iter()
        .map(|m| {
            let (w, h) = m.logical();
            let g = Geometry {
                x: m.x,
                y: m.y,
                w,
                h,
                priority: None,
                enabled: !m.disabled,
                is_virtual: is_virtual(&m.name),
            };
            (OutputKey::new(m.name), g)
        })
        .collect()
}

/// The display to show by default: an external monitor if one is on (the one in front
/// of you, as in KDE where the laptop panel goes off with the lid), else the laptop
/// panel, but never the panel of a closed laptop.
pub fn pick_physical(
    heads: &[Head],
    lid_open: bool,
    is_virtual: &dyn Fn(&str) -> bool,
) -> Option<String> {
    let mut names: Vec<&str> = real(heads, lid_open, is_virtual)
        .map(|m| m.name.as_str())
        .collect();
    names.sort_by_key(|n| (is_panel(n), *n));
    names.first().map(|n| (*n).to_owned())
}

/// The displays of the PC itself that are on: not Prostir's or other tools' virtual
/// outputs, nor the panel of a closed laptop.
fn real<'a>(
    heads: &'a [Head],
    lid_open: bool,
    is_virtual: &'a dyn Fn(&str) -> bool,
) -> impl Iterator<Item = &'a Head> {
    heads
        .iter()
        .filter(move |m| !m.disabled && !is_virtual(&m.name))
        .filter(move |m| lid_open || !is_panel(&m.name))
}

/// The displays of the PC itself connected and on now, and the one shown by default.
pub fn physical_displays(
    heads: &[Head],
    is_virtual: &dyn Fn(&str) -> bool,
) -> Vec<PhysicalDisplay> {
    let lid_open = crate::platform::linux::system::lid_open();
    let default = pick_physical(heads, lid_open, is_virtual);
    real(heads, lid_open, is_virtual)
        .map(|m| {
            let said: Vec<&str> = [&m.make, &m.model, &m.serial]
                .into_iter()
                .map(String::as_str)
                .filter(|w| !w.is_empty())
                .collect();
            PhysicalDisplay {
                key: OutputKey::new(m.name.clone()),
                label: crate::platform::display_label(&m.make, &m.model, &m.name),
                edid: (!said.is_empty()).then(|| said.join(" ")),
                builtin: is_panel(&m.name),
                size: u32::try_from(m.width)
                    .ok()
                    .zip(u32::try_from(m.height).ok()),
                default: default.as_ref() == Some(&m.name),
            }
        })
        .collect()
}

/// Mode, logical position and scale of one output, as Prostir sets them.
#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    pub name: String,
    pub width: i32,
    pub height: i32,
    pub refresh: f64,
    pub x: i32,
    pub y: i32,
    pub scale: f64,
}

/// A desktop's own way to its outputs, for [`Kept`].
pub trait SendRules: Send + Sync {
    /// Every output now, including disabled ones; empty when the desktop does not
    /// answer.
    fn heads(&self) -> Vec<Head>;
    /// Sends `rules` in one request; whether the desktop took them.
    fn send(&self, rules: &[Rule]) -> bool;
    /// Whether output `name` is Prostir's.
    fn ours(&self, name: &str) -> bool;
}

/// What an output of ours asks of its desktop.
pub trait Heads: Send + Sync {
    /// Every output now (see [`SendRules::heads`]).
    fn list(&self) -> Vec<Head>;
    /// Removes output `name` from the desktop (and forgets its rule).
    fn remove(&self, name: &str);
    /// Output `name` is at `percent` from now on, set with the desktop's own means:
    /// the rule put back after a config reload has it.
    fn take_scale(&self, name: &str, percent: u16);
}

/// What Prostir keeps of the layout while it is the desktop: shared by the desktop,
/// its outputs (which forget their rules when removed) and the thread that puts the
/// rules back after a config reload.
#[derive(Default)]
pub struct Kept {
    /// Every rule Prostir has set, by output: a config reload drops runtime settings,
    /// and these are put back afterwards.
    applied: Mutex<BTreeMap<String, Rule>>,
    /// Where real displays stood before Prostir moved them, to put them back after.
    original: Mutex<BTreeMap<String, (i32, i32)>>,
    /// The reload watcher's event stream, closed when the desktop goes so the watcher
    /// ends.
    watch: Mutex<Watch>,
}

/// The reload watcher, as [`Kept::stop_watching`] finds it.
#[derive(Default)]
struct Watch {
    /// The event stream it reads now.
    events: Option<UnixStream>,
    /// The desktop is gone: the watcher keeps no stream and ends.
    stopped: bool,
}

impl Kept {
    /// See [`Heads::take_scale`].
    pub fn take_scale(&self, name: &str, scale: f64) {
        if let Some(rule) = self.applied.lock().unwrap().get_mut(name) {
            rule.scale = scale;
        }
    }

    /// Applies rules in one request and remembers them.
    pub fn apply(&self, desk: &dyn SendRules, rules: &[Rule]) -> bool {
        let mut applied = self.applied.lock().unwrap();
        for r in rules {
            applied.insert(r.name.clone(), r.clone());
        }
        drop(applied);
        desk.send(rules)
    }

    /// Forgets the rule of output `name` (removed).
    pub fn forget(&self, name: &str) {
        self.applied.lock().unwrap().remove(name);
    }

    /// The remembered rules to put back after a config reload: always those of our
    /// outputs, and those of real displays only while they are on (the config may
    /// have just switched one off, e.g. a closed lid).
    pub fn to_reapply(&self, present: &[Head], ours: &dyn Fn(&str) -> bool) -> Vec<Rule> {
        self.applied
            .lock()
            .unwrap()
            .values()
            .filter(|r| ours(&r.name) || present.iter().any(|m| m.name == r.name && !m.disabled))
            .cloned()
            .collect()
    }

    /// Puts back the remembered rules after `who` reloaded its config (see
    /// [`Kept::to_reapply`]).
    pub fn reapply(&self, desk: &dyn SendRules, who: &str) {
        let rules = self.to_reapply(&desk.heads(), &|n| desk.ours(n));
        if !rules.is_empty() {
            info!(
                "{who} reloaded its config: restoring {} monitor rules",
                rules.len()
            );
            let _ = desk.send(&rules);
        }
    }

    /// The rules that put the real displays back where they were, given the outputs
    /// `current`; the rules for them are forgotten, so a later config reload does not
    /// move them again.
    pub fn take_originals(&self, current: &[Head]) -> Vec<Rule> {
        let original = std::mem::take(&mut *self.original.lock().unwrap());
        {
            let mut applied = self.applied.lock().unwrap();
            for name in original.keys() {
                applied.remove(name);
            }
        }
        original
            .into_iter()
            .filter_map(|(name, (x, y))| {
                let m = current.iter().find(|m| m.name == name && !m.disabled)?;
                ((m.x, m.y) != (x, y)).then_some(Rule {
                    name,
                    width: m.width,
                    height: m.height,
                    refresh: m.refresh,
                    x,
                    y,
                    scale: m.scale,
                })
            })
            .collect()
    }

    /// Puts the real displays back where they were (see [`Kept::take_originals`]).
    pub fn restore_real_outputs(&self, desk: &dyn SendRules) {
        let rules = self.take_originals(&desk.heads());
        if !rules.is_empty() {
            info!("putting {} display(s) back where they were", rules.len());
            let _ = desk.send(&rules);
        }
    }

    /// The rules that move outputs to new logical positions, keeping their modes, and
    /// their scales but for those of `scales` (outputs of ours: their positions are
    /// for the new size). Where a real display stood first is remembered.
    pub fn plan(
        &self,
        current: &[Head],
        positions: &[(String, i32, i32)],
        scales: &[(String, f64)],
        ours: &dyn Fn(&str) -> bool,
    ) -> Vec<Rule> {
        {
            let mut original = self.original.lock().unwrap();
            for (name, _, _) in positions {
                if !ours(name)
                    && let Some(m) = current.iter().find(|m| &m.name == name)
                {
                    original.entry(name.clone()).or_insert((m.x, m.y));
                }
            }
        }
        let new_scale = |name: &str| {
            scales
                .iter()
                .find(|(n, _)| n == name)
                .map(|(_, scale)| *scale)
        };
        let mut rules: Vec<Rule> = positions
            .iter()
            .filter_map(|(name, x, y)| {
                let m = current.iter().find(|m| &m.name == name)?;
                let scale = new_scale(name).unwrap_or(m.scale);
                ((m.x, m.y) != (*x, *y) || scale != m.scale).then(|| Rule {
                    name: name.clone(),
                    width: m.width,
                    height: m.height,
                    refresh: m.refresh,
                    x: *x,
                    y: *y,
                    scale,
                })
            })
            .collect();
        // A new scale for an output the plan does not move.
        for (name, scale) in scales {
            if rules.iter().any(|r| &r.name == name) {
                continue;
            }
            if let Some(m) = current.iter().find(|m| &m.name == name) {
                rules.push(Rule {
                    name: name.clone(),
                    width: m.width,
                    height: m.height,
                    refresh: m.refresh,
                    x: m.x,
                    y: m.y,
                    scale: *scale,
                });
            }
        }
        rules
    }

    /// Ends the reload watcher: its event stream closes under it.
    pub fn stop_watching(&self) {
        let mut watch = self.watch.lock().unwrap();
        watch.stopped = true;
        if let Some(stream) = watch.events.take() {
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
    }

    /// Whether the desktop is gone ([`Kept::stop_watching`]).
    pub fn stopped(&self) -> bool {
        self.watch.lock().unwrap().stopped
    }
}

/// Watches the desktop's events on a thread named `thread`, while `desk` lives and
/// until its [`Kept::stop_watching`]: `connect` opens the event stream (`None` while
/// it cannot), `read` reads it until it ends; then, after 2 s, it is opened again.
pub fn watch_events<D: Send + Sync + 'static>(
    desk: &Arc<D>,
    thread: &str,
    kept: fn(&D) -> &Kept,
    connect: fn() -> Option<UnixStream>,
    read: fn(&Weak<D>, UnixStream),
) {
    let desk = Arc::downgrade(desk);
    let spawned = std::thread::Builder::new()
        .name(thread.into())
        .spawn(move || {
            loop {
                if let Some(stream) = connect() {
                    let Some(alive) = desk.upgrade() else {
                        return;
                    };
                    // Under the same lock as `stop_watching`: a desktop gone in
                    // between is seen here, and the stream is not kept.
                    let mut watch = kept(&alive).watch.lock().unwrap();
                    if watch.stopped {
                        return;
                    }
                    watch.events = stream.try_clone().ok();
                    drop(watch);
                    drop(alive);
                    read(&desk, stream);
                }
                let stopped = desk.upgrade().is_none_or(|alive| kept(&alive).stopped());
                if stopped {
                    return;
                }
                std::thread::sleep(Duration::from_secs(2));
            }
        });
    if let Err(e) = spawned {
        warn!("cannot watch the desktop's events: {e}");
    }
}

/// The scales, in steps of 5 % from 50 % to 400 %, that make an output of `w`x`h`
/// pixels a whole number of logical pixels both ways (2560x1440 at 150 % would be
/// 1706.67 wide, which Hyprland does not take and which blurs on Sway; 125 % and 200 %
/// do). A step of 5 % is a whole number of KWin's and Wayland's 1/120.
pub fn whole_pixel_scales(w: u32, h: u32) -> Scales {
    let whole = |px: u32, percent: u32| (px * 100).is_multiple_of(percent);
    Scales::Steps(
        (10..=80)
            .map(|fives| fives * 5)
            .filter(|&p| whole(w, p) && whole(h, p))
            .filter_map(|p| u16::try_from(p).ok())
            .collect(),
    )
}

/// The interfaces the compositor of this session offers this program (one look at
/// its registry, on a connection of its own); empty when it cannot be reached.
pub fn protocols() -> Vec<String> {
    let Ok(conn) = Connection::connect_to_env() else {
        return Vec::new();
    };
    let Ok((globals, _queue)) = registry_queue_init::<Probe>(&conn) else {
        return Vec::new();
    };
    globals
        .contents()
        .clone_list()
        .into_iter()
        .map(|g| g.interface)
        .collect()
}

struct Probe;

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Probe {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

/// A picture of `output` (or of every output) with `grim`.
pub fn screenshot(output: Option<&OutputKey>) -> Result<PathBuf> {
    let mut cmd = std::process::Command::new("grim");
    if let Some(o) = output {
        cmd.args(["-o", o.as_str()]);
    }
    shot::take("grim", cmd)
}

/// The pointer apart from the frames: the outputs' pointer sessions tell the core's
/// sink, kept here. Switching needs no new stream: each frame is captured with the
/// pointer in or out as its output's [`Overlay`] asks.
pub struct WlrCursor {
    sink: SinkSlot,
    hub: Arc<PointerHub>,
}

impl WlrCursor {
    /// Starts the pointer sessions of desktop `who`, counted in the `units` it gives
    /// for each output.
    pub fn start(who: &str, units: Box<dyn Fn(&str) -> Units + Send>) -> Option<Self> {
        let sink = SinkSlot::default();
        let hub = PointerHub::start(sink.clone(), units)
            .inspect_err(|e| warn!("{who}: no pointer sessions: {e:#}"))
            .ok()?;
        Some(Self {
            sink,
            hub: Arc::new(hub),
        })
    }

    /// The sessions, for an output.
    pub fn hub(&self) -> Arc<PointerHub> {
        self.hub.clone()
    }
}

impl CursorSource for WlrCursor {
    fn set_apart(&mut self, sink: Option<CursorSink>) {
        *self.sink.lock().unwrap() = sink;
    }
}

/// How long the scale the desktop said for an output of ours is taken as it is.
const SCALE_READ: Duration = Duration::from_secs(2);

/// An output of ours, or a display of the PC, captured with wlr-screencopy.
///
/// While the pointer is apart (and it is no window panel), the pointer hub watches it:
/// its session tells the pointer and has the capture leave it out of the frames
/// (through its overlay), while the output lives, whatever its encoder does.
pub struct WlrOutput {
    key: OutputKey,
    capture: Option<Capture>,
    /// Ours (removed when dropped, with its rule), not a display of the PC shown as it
    /// is.
    owned: Option<Arc<dyn Heads>>,
    /// When the desktop was last asked for its scale, and what it said.
    scale_read: Cell<(Option<Instant>, Option<u16>)>,
    /// The pointer sessions, where the pointer can go apart, and whether they watch
    /// this output.
    hub: Option<Arc<PointerHub>>,
    watched: bool,
    /// How its frames have the pointer, read for each frame.
    overlay: Arc<Overlay>,
}

impl WlrOutput {
    pub fn new(name: String, owned: Option<Arc<dyn Heads>>, hub: Option<Arc<PointerHub>>) -> Self {
        Self {
            key: OutputKey::new(name),
            capture: None,
            owned,
            scale_read: Cell::new((None, None)),
            hub,
            watched: false,
            overlay: Arc::new(Overlay::default()),
        }
    }
}

impl Drop for WlrOutput {
    fn drop(&mut self) {
        // Stop capturing before the output goes away.
        self.set_cursor_apart(false);
        self.capture.take();
        if let Some(heads) = &self.owned {
            heads.remove(self.key.as_str());
        }
    }
}

impl Output for WlrOutput {
    fn key(&self) -> &OutputKey {
        &self.key
    }

    /// Asked of the desktop at most every [`SCALE_READ`], for an output of ours.
    fn desk_scale(&self) -> Option<u16> {
        let heads = self.owned.as_ref()?;
        let (at, said) = self.scale_read.get();
        if at.is_some_and(|t| t.elapsed() < SCALE_READ) {
            return said;
        }
        let said = heads
            .list()
            .iter()
            .find(|m| m.name == self.key.as_str())
            .map(|m| (m.scale * 100.0).round() as u16);
        self.scale_read.set((Some(Instant::now()), said));
        said
    }

    fn scale_taken(&self, percent: u16) {
        if let Some(heads) = &self.owned {
            heads.take_scale(self.key.as_str(), percent);
        }
    }

    /// Its outputs change size only through the desktop's settings, not through
    /// capture.
    fn health(&self) -> OutputHealth {
        if self.capture.as_ref().is_some_and(Capture::closed) {
            OutputHealth::Closed
        } else {
            OutputHealth::Live
        }
    }

    fn source(&self) -> FrameSource {
        FrameSource {
            input: screencopy::input(self.key.as_str()),
            origin: Origin::Capture,
            // GPU buffers for an encoder that takes them, else shared memory.
            memory: Memory::DmaBuf,
            cursor: if self.watched {
                Cursor::Separate
            } else {
                Cursor::InFrame
            },
        }
    }

    fn attach(&mut self, encoder: &Encoder) -> Result<()> {
        let appsrc = encoder
            .appsrc()
            .ok_or_else(|| anyhow::anyhow!("the encoder takes no pushed frames"))?;
        self.capture = Some(Capture::start(
            self.key.to_string(),
            appsrc,
            encoder.paused(),
            encoder.takes_dmabuf(),
            self.overlay.clone(),
        )?);
        Ok(())
    }

    /// At once, also for the running capture: the hub watches it or no longer
    /// (without pointer sessions the pointer stays in the frames).
    fn set_cursor_apart(&mut self, apart: bool) {
        let Some(hub) = &self.hub else {
            return;
        };
        if apart && !self.watched {
            hub.watch(self.key.as_str(), self.overlay.clone());
        } else if !apart && self.watched {
            hub.unwatch(self.key.as_str());
        }
        self.watched = apart;
    }

    fn detach(&mut self) {
        self.capture = None;
    }

    /// wlroots desktops have no such thing.
    fn make_primary(&self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Scales of whole logical pixels: 150 % gives 1920x1080 and 3840x2160 but not
    /// 2560x1440 (1706.67) nor its portrait; 125 % and 200 % give every size Prostir
    /// offers.
    #[test]
    fn scales_of_whole_logical_pixels() {
        let allows = |w, h, p| whole_pixel_scales(w, h).allows(p);
        for (w, h) in crate::publish::SIZES {
            assert!(allows(w, h, 100) && allows(w, h, 125) && allows(w, h, 200));
        }
        assert!(allows(1920, 1080, 150) && allows(3840, 2160, 150));
        assert!(!allows(2560, 1440, 150) && !allows(1440, 2560, 150));
        assert!(!allows(1920, 1080, 175) && !allows(2560, 1440, 175));
        assert!(!allows(2560, 1440, 133) && allows(2560, 1440, 160));
    }

    /// Without pointer sessions the pointer stays in the frames: asked apart, an
    /// output starts none and its frames keep the pointer.
    #[test]
    fn without_pointer_sessions_the_pointer_stays_in_the_frames() {
        let mut output = WlrOutput::new("Prostir-1".into(), None, None);
        output.set_cursor_apart(true);
        assert!(!output.watched);
        assert_eq!(output.source().cursor, Cursor::InFrame);
        assert!(!output.overlay.asked());
    }

    fn head(name: &str, x: i32, y: i32, disabled: bool) -> Head {
        Head {
            name: name.into(),
            width: 1920,
            height: 1080,
            refresh: 60.0,
            x,
            y,
            scale: 1.0,
            focused: false,
            disabled,
            make: String::new(),
            model: String::new(),
            serial: String::new(),
        }
    }

    fn ours(name: &str) -> bool {
        name.starts_with("Prostir-")
    }

    /// A display moved for the layout goes back where it stood first, and its rule is
    /// forgotten; one that was not moved, or is off now, gets none.
    #[test]
    fn real_displays_go_back_where_they_stood_first() {
        let kept = Kept::default();
        let current = [
            head("DP-1", 0, 0, false),
            head("HDMI-A-1", 1920, 0, false),
            head("Prostir-1", 100_000, 0, false),
        ];
        let positions = [
            ("DP-1".to_owned(), 0, 0),
            ("HDMI-A-1".to_owned(), 0, 1080),
            ("Prostir-1".to_owned(), 1920, 0),
        ];
        let rules = kept.plan(&current, &positions, &[], &ours);
        let names: Vec<&str> = rules.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["HDMI-A-1", "Prostir-1"], "only what moves");
        // Moved once more: it still goes back to where it was before the first move.
        let moved = [head("HDMI-A-1", 0, 1080, false)];
        kept.plan(&moved, &[("HDMI-A-1".to_owned(), 5, 5)], &[], &ours);
        let back = kept.take_originals(&[head("HDMI-A-1", 5, 5, false)]);
        assert_eq!(back.len(), 1);
        assert_eq!((back[0].x, back[0].y), (1920, 0));
        // Off now: nothing to send.
        kept.plan(&current, &positions, &[], &ours);
        assert!(
            kept.take_originals(&[head("HDMI-A-1", 0, 1080, true)])
                .is_empty()
        );
    }

    /// After a reload: our rules always, a display's only while it is on.
    #[test]
    fn a_reload_puts_back_ours_and_the_displays_that_are_on() {
        struct Nobody;
        impl SendRules for Nobody {
            fn heads(&self) -> Vec<Head> {
                Vec::new()
            }
            fn send(&self, _: &[Rule]) -> bool {
                true
            }
            fn ours(&self, name: &str) -> bool {
                ours(name)
            }
        }
        let kept = Kept::default();
        let rule = |name: &str| Rule {
            name: name.into(),
            width: 1920,
            height: 1080,
            refresh: 60.0,
            x: 0,
            y: 0,
            scale: 1.0,
        };
        kept.apply(&Nobody, &[rule("Prostir-1"), rule("eDP-1"), rule("DP-1")]);
        kept.take_scale("Prostir-1", 1.25);
        let present = [head("eDP-1", 0, 0, true), head("DP-1", 0, 0, false)];
        let again = kept.to_reapply(&present, &ours);
        let names: Vec<&str> = again.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["DP-1", "Prostir-1"]);
        assert_eq!(again[1].scale, 1.25);
        kept.forget("Prostir-1");
        assert_eq!(kept.to_reapply(&present, &ours).len(), 1);
    }
}
