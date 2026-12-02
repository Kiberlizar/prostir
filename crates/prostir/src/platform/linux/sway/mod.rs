//! Sway: virtual monitors are outputs Sway makes on request (`create_output`: a
//! headless output, `HEADLESS-N`, or a window `WL-N` when Sway runs inside another
//! desktop), placed with `output` commands and removed with `output … unplug`, all
//! over Sway's IPC (`ipc.rs`). Capture, the pointer apart and the virtual input are
//! those of every wlroots desktop (`wlroots/`, `input/wlr.rs`).
//!
//! Sway cannot name an output it makes, nor say which one it made: the new one is
//! found as the name that was not there before. Which outputs are Prostir's is kept
//! in memory and in a file (`owned.rs`), so a crashed run's are removed at the next
//! start and other programs' headless outputs (wayvnc, Sunshine) never are.
//!
//! Sway answers `success` to an `output` command before it applies it (from 1.10 it
//! applies a batch together 10 ms later), so what it took is read back. A config
//! reload drops the settings given at run time: they are given again (`Kept`). When
//! Sway quits (the session ends) Prostir quits with it, ending its sessions the usual
//! way; systemd's socket starts it again after the next login.

pub mod ipc;
pub mod owned;
pub mod windows;

use std::collections::BTreeSet;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use log::{debug, info, warn};
use serde_json::Value;

use crate::errors::UserError;
use crate::i18n::t;
use crate::platform::linux::named_virtual;
use crate::platform::linux::wlroots::pointer::{self, Units};
use crate::platform::linux::wlroots::{
    self, Head, Heads, Kept, Rule, SendRules, WlrCursor, WlrOutput, whole_pixel_scales,
};
use crate::platform::{
    AddModel, CursorSource, DeskPlan, Desktop, DesktopCaps, GpuDevices, Injects, OpenInput, Output,
    OutputKey, Outputs, PhysicalDisplay, Pointer, Scales, Unavailable, VirtualSpec, Windows,
};
use ipc::{Client, GET_OUTPUTS, GET_VERSION, quoted};
use windows::SwayWindows;

/// Whether this session is Sway's: its socket, from the environment or found (see
/// [`ipc::socket`]).
pub fn present() -> bool {
    ipc::socket().is_some()
}

/// Sway's socket for this session (see [`ipc::socket`]).
pub fn socket() -> Option<PathBuf> {
    ipc::socket()
}

/// Whether Prostir runs inside Sway: the socket in the environment answers.
pub fn running() -> bool {
    Client::from_env().is_some_and(|c| c.request(GET_VERSION, "").is_ok())
}

/// One output of `GET_OUTPUTS`. A disabled output has no mode nor scale; a turned
/// one (90° or 270°) has its mode across as its sides on the desktop go.
fn head_from_json(v: &Value) -> Option<Head> {
    let name = v.get("name")?.as_str()?.to_owned();
    let int = |o: Option<&Value>, k: &str| {
        o.and_then(|o| o.get(k))
            .and_then(Value::as_i64)
            .unwrap_or(0) as i32
    };
    // Sway says `Unknown` of what a display does not say.
    let text = |k: &str| {
        let said = v.get(k).and_then(Value::as_str).unwrap_or_default().trim();
        if said == "Unknown" {
            String::new()
        } else {
            said.to_owned()
        }
    };
    let rect = v.get("rect");
    let mode = v.get("current_mode");
    let scale = v
        .get("scale")
        .and_then(Value::as_f64)
        .filter(|s| *s > 0.0)
        .unwrap_or(1.0);
    let (mut width, mut height) = (int(mode, "width"), int(mode, "height"));
    let turned = v
        .get("transform")
        .and_then(Value::as_str)
        .is_some_and(|t| t.contains("90") || t.contains("270"));
    if turned {
        std::mem::swap(&mut width, &mut height);
    }
    if width <= 0 || height <= 0 {
        width = (f64::from(int(rect, "width")) * scale).round() as i32;
        height = (f64::from(int(rect, "height")) * scale).round() as i32;
    }
    let refresh = f64::from(int(mode, "refresh")) / 1000.0;
    Some(Head {
        name,
        width,
        height,
        // 0: no rate of its own (a mode set without one, or a nested Sway's `WL-N`,
        // a window of another compositor, which refuses a mode that names one).
        refresh,
        x: int(rect, "x"),
        y: int(rect, "y"),
        scale,
        focused: v.get("focused").and_then(Value::as_bool).unwrap_or(false),
        disabled: !v.get("active").and_then(Value::as_bool).unwrap_or(true),
        make: text("make"),
        model: text("model"),
        serial: text("serial"),
    })
}

/// Every output of a `GET_OUTPUTS` reply.
pub fn parse_outputs(v: &Value) -> Vec<Head> {
    v.as_array()
        .map(|a| a.iter().filter_map(head_from_json).collect())
        .unwrap_or_default()
}

/// Every output, including disabled ones; `None` when Sway did not answer.
fn outputs_of(client: &Client) -> Option<Vec<Head>> {
    client
        .get(GET_OUTPUTS)
        .inspect_err(|e| debug!("Sway: {e:#}"))
        .ok()
        .map(|v| parse_outputs(&v))
}

/// `60`, `59.951`: a refresh rate as a command takes it.
fn hz(refresh: f64) -> String {
    let text = format!("{refresh:.3}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// The command for a rule: an output of ours gets its mode, place and scale; a display
/// of the PC only its place (its mode and scale are the person's). A mode with no rate
/// (0) names none.
fn rule_command(r: &Rule, ours: bool) -> String {
    let name = quoted(&r.name);
    if ours {
        let rate = if r.refresh > 0.0 {
            format!("@{}Hz", hz(r.refresh))
        } else {
            String::new()
        };
        format!(
            "output {name} mode {}x{}{rate} position {} {} scale {}",
            r.width, r.height, r.x, r.y, r.scale
        )
    } else {
        format!("output {name} position {} {}", r.x, r.y)
    }
}

/// Whether `heads` show `rule` taken: the place, and for an output of ours its mode
/// and scale.
fn took(heads: &[Head], rule: &Rule, ours: bool) -> bool {
    heads.iter().any(|h| {
        h.name == rule.name
            && !h.disabled
            && (h.x, h.y) == (rule.x, rule.y)
            && (!ours
                || ((h.width, h.height) == (rule.width, rule.height)
                    && (h.scale - rule.scale).abs() < 0.005))
    })
}

/// The outputs in `after` that were not in `before`: the one `create_output` made,
/// unless another program made one at the same moment.
fn new_outputs(before: &[Head], after: &[Head]) -> Vec<String> {
    after
        .iter()
        .map(|h| h.name.clone())
        .filter(|n| !before.iter().any(|b| &b.name == n))
        .collect()
}

/// Asks `look` every `every` until it says something, for at most `within`.
fn wait_for<T>(
    every: Duration,
    within: Duration,
    mut look: impl FnMut() -> Option<T>,
) -> Option<T> {
    let until = Instant::now() + within;
    loop {
        if let Some(found) = look() {
            return Some(found);
        }
        if Instant::now() >= until {
            return None;
        }
        std::thread::sleep(every);
    }
}

/// What a Sway event means here.
#[derive(Debug, PartialEq, Eq)]
enum Heard {
    /// The config was read again: the settings given at run time are gone.
    Reload,
    /// Sway quits.
    Shutdown,
    Other,
}

fn heard(kind: u32, payload: &[u8]) -> Heard {
    let change = || {
        serde_json::from_slice::<Value>(payload)
            .ok()
            .and_then(|v| v.get("change")?.as_str().map(str::to_owned))
    };
    match kind {
        ipc::EVENT_WORKSPACE if change().as_deref() == Some("reload") => Heard::Reload,
        ipc::EVENT_SHUTDOWN => Heard::Shutdown,
        // Outputs come and go: the core sees that in `outputs` by itself.
        ipc::EVENT_OUTPUT => Heard::Other,
        _ => Heard::Other,
    }
}

/// Sway's outputs while it is the desktop: shared by the desktop, its outputs and the
/// thread that hears its events.
struct State {
    client: Client,
    kept: Kept,
    /// Prostir's outputs, also in the file `owned`.
    ours: Mutex<BTreeSet<String>>,
    owned: PathBuf,
    /// Sway's process, as its socket says it, and which run of Sway it is.
    pid: Option<u32>,
    run: owned::Run,
}

/// The state of the Sway desktop connected now, for the clean-up when quitting hangs
/// (see [`remove_leftovers`]). Weak: the desktop owns it.
static LIVE: Mutex<Weak<State>> = Mutex::new(Weak::new());

impl State {
    fn new(client: Client, owned: PathBuf) -> Self {
        let pid = client.peer_pid();
        Self {
            run: owned::Run::of(client.path(), pid),
            pid,
            client,
            kept: Kept::default(),
            ours: Mutex::new(BTreeSet::new()),
            owned,
        }
    }

    /// Whether Sway has gone, its events having ended: its process is gone (a moment
    /// after its sockets close), or, where its process is not known, it has not
    /// answered for 10 s.
    fn sway_gone(&self) -> bool {
        match self.pid {
            Some(pid) => wait_for(Duration::from_millis(200), Duration::from_secs(3), || {
                (!owned::alive(pid, self.run.started)).then_some(())
            })
            .is_some(),
            None => wait_for(Duration::from_secs(1), Duration::from_secs(10), || {
                self.client.request(GET_VERSION, "").ok()
            })
            .is_none(),
        }
    }

    fn heads(&self) -> Vec<Head> {
        outputs_of(&self.client).unwrap_or_default()
    }

    /// Whether `name` is virtual: ours, or another program's headless output.
    fn is_virtual(&self, name: &str) -> bool {
        named_virtual(name) || name.starts_with("HEADLESS-") || self.ours(name)
    }

    /// `name` is ours from now on: kept in the file at once, so a crash right after
    /// leaves no output nobody knows.
    fn own(&self, name: &str) {
        let mut ours = self.ours.lock().unwrap();
        ours.insert(name.to_owned());
        let names: Vec<String> = ours.iter().cloned().collect();
        owned::write(&self.owned, &self.run, &names);
    }

    fn disown(&self, name: &str) {
        let mut ours = self.ours.lock().unwrap();
        ours.remove(name);
        let names: Vec<String> = ours.iter().cloned().collect();
        owned::write(&self.owned, &self.run, &names);
    }

    /// A new output of `spec`'s mode and scale, out of the way until the layout is
    /// applied, so it overlaps nothing.
    fn create(&self, spec: &VirtualSpec) -> Result<String> {
        let before = outputs_of(&self.client).context("Sway does not answer")?;
        self.client
            .run("create_output")
            .context("Sway cannot make an output")?;
        let fresh = wait_for(Duration::from_millis(50), Duration::from_secs(1), || {
            let fresh = new_outputs(&before, &outputs_of(&self.client)?);
            (!fresh.is_empty()).then_some(fresh)
        })
        .context("Sway made no new output")?;
        // Two at once: which is Prostir's cannot be told, so neither is taken (and
        // neither is ever removed as Prostir's).
        let [name] = <[String; 1]>::try_from(fresh).map_err(|fresh| {
            anyhow::anyhow!("Sway made {fresh:?} at once: none is taken as Prostir's")
        })?;
        self.own(&name);
        // An output with no rate of its own (in a nested Sway) refuses a mode with one.
        let rateless = self
            .heads()
            .iter()
            .any(|h| h.name == name && h.refresh <= 0.0);
        let rule = Rule {
            name: name.clone(),
            width: spec.w as i32,
            height: spec.h as i32,
            refresh: if rateless {
                0.0
            } else {
                f64::from(spec.refresh)
            },
            x: 100_000 + 10_000 * spec.number as i32,
            y: 0,
            scale: spec.factor(),
        };
        let applied = self.kept.apply(self, std::slice::from_ref(&rule));
        let taken = applied
            && wait_for(
                Duration::from_millis(30),
                Duration::from_millis(500),
                || took(&self.heads(), &rule, true).then_some(()),
            )
            .is_some();
        if !taken {
            self.remove(&name);
            bail!("Sway did not take {} for {name}", rule_command(&rule, true));
        }
        info!("created {name} ({spec})");
        Ok(name)
    }

    /// Unplugs output `name`. It stays Prostir's (in the file, for the next start)
    /// until Sway took the command or no longer lists it.
    fn remove(&self, name: &str) {
        self.kept.forget(name);
        let done = self.client.run(&format!("output {} unplug", quoted(name)));
        // The answer may be lost while the command was taken: Sway lists it no more.
        let gone = done.is_ok()
            || outputs_of(&self.client).is_some_and(|now| !now.iter().any(|h| h.name == name));
        if gone {
            info!("removed {name}");
            self.disown(name);
        } else if let Err(e) = done {
            warn!("cannot remove {name} (the next start tries again): {e:#}");
        }
    }

    /// Moves outputs where `positions` say, with new scales for those of `scales`
    /// (ours), in one request, and waits until Sway shows them so.
    fn place(&self, positions: &[(String, i32, i32)], scales: &[(String, f64)]) -> Result<()> {
        let current = outputs_of(&self.client).context("Sway does not answer")?;
        let rules = self
            .kept
            .plan(&current, positions, scales, &|n| self.ours(n));
        if rules.is_empty() {
            return Ok(());
        }
        anyhow::ensure!(self.kept.apply(self, &rules), "Sway refused the layout");
        let placed = wait_for(
            Duration::from_millis(30),
            Duration::from_millis(500),
            || {
                let now = self.heads();
                rules
                    .iter()
                    .all(|r| took(&now, r, self.ours(&r.name)))
                    .then_some(())
            },
        );
        anyhow::ensure!(placed.is_some(), "Sway did not take the layout");
        Ok(())
    }

    /// Removes what a run left behind: the real displays go back where they were (a
    /// desktop still connected), and Prostir's outputs (in memory, and in the file for
    /// this very Sway) go. Other programs' headless outputs stay.
    /// When Sway does not answer, nothing is known: the list stays as it is.
    fn remove_leftovers(&self) {
        self.kept.restore_real_outputs(self);
        let Some(present) = outputs_of(&self.client) else {
            warn!("Sway does not answer: outputs Prostir left on it stay until it does");
            return;
        };
        let mut names: BTreeSet<String> = self.ours.lock().unwrap().clone();
        names.extend(owned::read(&self.owned, &self.run));
        for name in names {
            self.own(&name);
            if present.iter().any(|h| h.name == name) {
                self.remove(&name);
            } else {
                self.disown(&name);
            }
        }
        // Written for this Sway: what could not be removed (a file of another run of
        // Sway goes).
        let left: Vec<String> = self.ours.lock().unwrap().iter().cloned().collect();
        owned::write(&self.owned, &self.run, &left);
    }

    /// Hears Sway's events: puts the layout back after a config reload, quits with
    /// Sway (it said so, or its events ended and it no longer answers).
    fn watch_events(self: &Arc<Self>) {
        wlroots::watch_events(
            self,
            "sway-events",
            |state| &state.kept,
            || {
                Client::from_env()?
                    .subscribe(&["workspace", "output", "shutdown"])
                    .inspect_err(|e| debug!("Sway events: {e:#}"))
                    .ok()
            },
            |state, mut stream: UnixStream| {
                while let Ok((kind, payload)) = ipc::read_message(&mut stream) {
                    if state.strong_count() == 0 {
                        return;
                    }
                    match heard(kind, &payload) {
                        Heard::Reload => {
                            std::thread::sleep(Duration::from_millis(200));
                            let Some(alive) = state.upgrade() else {
                                return;
                            };
                            alive.kept.reapply(&*alive, "Sway");
                        }
                        Heard::Shutdown => {
                            quit_with_sway();
                            return;
                        }
                        Heard::Other => {}
                    }
                }
                // Sway often ends before it sends `shutdown`: the events stop, and
                // its socket is gone. Not so when the desktop let go of them.
                let Some(alive) = state.upgrade() else {
                    return;
                };
                if alive.kept.stopped() {
                    return;
                }
                if alive.sway_gone() && !alive.kept.stopped() {
                    quit_with_sway();
                }
            },
        );
    }
}

/// Sway quits, so the session ends: Prostir quits the usual way (as on a quit signal),
/// telling the headsets, and systemd's socket starts it again after the next login.
fn quit_with_sway() {
    info!("Sway is quitting: Prostir quits with it");
    // SAFETY: sends this process a signal whose handler `quit_on_signals` installed;
    // without one it ends the process, which is what Sway quitting asks too.
    unsafe {
        libc::kill(libc::getpid(), libc::SIGTERM);
    }
}

impl SendRules for State {
    fn heads(&self) -> Vec<Head> {
        State::heads(self)
    }

    /// All in one request (`;` between them), which Sway 1.10 and newer apply
    /// together.
    fn send(&self, rules: &[Rule]) -> bool {
        if rules.is_empty() {
            return true;
        }
        let commands: Vec<String> = rules
            .iter()
            .map(|r| rule_command(r, self.ours(&r.name)))
            .collect();
        match self.client.run(&commands.join("; ")) {
            Ok(()) => true,
            Err(e) => {
                warn!("{e:#}");
                false
            }
        }
    }

    fn ours(&self, name: &str) -> bool {
        self.ours.lock().unwrap().contains(name)
    }
}

impl Heads for State {
    fn list(&self) -> Vec<Head> {
        self.heads()
    }

    fn remove(&self, name: &str) {
        State::remove(self, name);
    }

    fn take_scale(&self, name: &str, percent: u16) {
        self.kept.take_scale(name, f64::from(percent) / 100.0);
    }
}

/// Removes the outputs a run that crashed left behind (see
/// `system::clean_up_after_crash`): at the start, before any desktop is connected, and
/// when quitting hangs, with the state of the desktop still connected, so the real
/// displays it moved go back too.
pub fn remove_leftovers() {
    let live = LIVE.lock().unwrap().upgrade();
    match live {
        Some(state) => state.remove_leftovers(),
        None => {
            if let Some(client) = Client::from_env() {
                State::new(client, owned::path()).remove_leftovers();
            }
        }
    }
}

/// Why the pointer stays in the frames on this Sway, if it does: no pointer sessions
/// (Sway 1.10 and older), or `WLR_NO_HARDWARE_CURSORS` (the pointer is drawn into
/// every frame, and apart there would be two).
fn pointer_in_frames(sessions: bool, no_hardware_cursors: Option<&str>) -> Option<&'static str> {
    if !sessions {
        Some("no pointer sessions (ext-image-copy-capture, Sway 1.11 and newer)")
    } else if no_hardware_cursors.is_some_and(|v| !v.is_empty() && v != "0") {
        Some("WLR_NO_HARDWARE_CURSORS draws the pointer into the frames")
    } else {
        None
    }
}

/// Variable `name` of Sway's environment (its process `pid`'s), where it can be read;
/// else of this program's.
fn sway_var(pid: Option<u32>, name: &str) -> Option<String> {
    let environ = pid.and_then(|p| std::fs::read(format!("/proc/{p}/environ")).ok());
    match environ {
        Some(all) => environ_var(&all, name),
        None => std::env::var(name).ok(),
    }
}

/// Variable `name` of a process environment as `/proc/<pid>/environ` has it.
fn environ_var(all: &[u8], name: &str) -> Option<String> {
    all.split(|b| *b == 0).find_map(|entry| {
        let value = entry.strip_prefix(name.as_bytes())?.strip_prefix(b"=")?;
        Some(String::from_utf8_lossy(value).into_owned())
    })
}

/// Sway as the desktop.
pub struct Sway {
    caps: DesktopCaps,
    windows: SwayWindows,
    state: Arc<State>,
    /// The pointer apart from the frames, where Sway offers pointer sessions.
    cursor: Option<WlrCursor>,
    /// How to open its virtual input (see `linux/input`).
    input: Option<Arc<dyn OpenInput>>,
    /// The graphics devices to share (wlr-screencopy hands buffers over: none taken
    /// yet).
    _gpu: GpuDevices,
}

impl Sway {
    /// Takes over the desktop: removes what an earlier run left and keeps Prostir's
    /// settings across config reloads.
    pub fn connect(gpu: GpuDevices) -> Result<Self> {
        let client = Client::from_env().context("not running inside Sway")?;
        let version = client.get(GET_VERSION).context("Sway does not answer")?;
        info!(
            "Sway {}",
            version
                .get("human_readable")
                .and_then(Value::as_str)
                .unwrap_or("of an unknown version")
        );
        let state = Arc::new(State::new(client.clone(), owned::path()));
        state.remove_leftovers();
        let others: Vec<String> = state
            .heads()
            .into_iter()
            .map(|h| h.name)
            .filter(|n| n.starts_with("HEADLESS-"))
            .collect();
        for n in others {
            info!(
                "Sway's output {n} is not known as Prostir's (another program's, or left \
                 by a run whose list is gone); if it is a leftover: swaymsg output {n} unplug"
            );
        }
        state.watch_events();
        *LIVE.lock().unwrap() = Arc::downgrade(&state);
        let protocols = wlroots::protocols();
        let has = |p: &str| protocols.iter().any(|q| q == p);
        let virtual_monitors = if has("zwlr_screencopy_manager_v1") {
            Ok(AddModel::OneByOne)
        } else {
            warn!("Sway offers no zwlr_screencopy_manager_v1: no virtual monitors");
            Err(Unavailable {
                error: UserError::Unsupported,
                why: t("pc-sway-no-screencopy").into(),
            })
        };
        let cursor = match pointer_in_frames(
            pointer::offers_sessions(protocols.iter().map(String::as_str)),
            sway_var(state.pid, "WLR_NO_HARDWARE_CURSORS").as_deref(),
        ) {
            Some(why) => {
                info!("Sway: the pointer stays in the frames: {why}");
                None
            }
            None => WlrCursor::start("Sway", Box::new(|_| Units::PROTOCOL)),
        };
        let input = super::input::for_wlroots();
        Ok(Self {
            caps: DesktopCaps {
                name: "Sway",
                virtual_monitors,
                has_primary: false,
                origin_is_primary: false,
                scales: Scales::Any { min: 50, max: 400 },
                // An `output … scale` command, taken live.
                scales_in_place: true,
                refresh: vec![60],
                screenshot_one_output: true,
                // Virtual pointers and keyboards.
                injects: input.as_ref().map_or(Injects::NONE, |(i, _)| *i),
                // Sway keeps the outputs it made after the program that asked is gone.
                cleans_up_after_crash: false,
            },
            windows: SwayWindows::new(client),
            state,
            cursor,
            input: input.map(|(_, open)| open),
            _gpu: gpu,
        })
    }
}

impl Drop for Sway {
    fn drop(&mut self) {
        // Real displays moved for the layout go back where they were.
        self.state.kept.restore_real_outputs(&*self.state);
        self.state.kept.stop_watching();
    }
}

impl Desktop for Sway {
    fn caps(&self) -> &DesktopCaps {
        &self.caps
    }

    fn outputs(&self) -> Outputs {
        wlroots::geometries(self.state.heads(), &|n| self.state.is_virtual(n))
    }

    fn physical(&self) -> Vec<PhysicalDisplay> {
        wlroots::physical_displays(&self.state.heads(), &|n| self.state.is_virtual(n))
    }

    fn make(&mut self, spec: &VirtualSpec) -> Result<Box<dyn Output>> {
        let name = self.state.create(spec)?;
        Ok(Box::new(WlrOutput::new(
            name,
            Some(self.state.clone()),
            self.cursor.as_ref().map(WlrCursor::hub),
        )))
    }

    fn show(&mut self, key: &OutputKey) -> Result<Box<dyn Output>> {
        Ok(Box::new(WlrOutput::new(
            key.to_string(),
            None,
            self.cursor.as_ref().map(WlrCursor::hub),
        )))
    }

    /// Scales of whole logical pixels only (see [`whole_pixel_scales`]): Sway takes
    /// any, but a fraction of a logical pixel blurs and leaves seams.
    fn scales_for(&self, w: u32, h: u32) -> Scales {
        whole_pixel_scales(w, h)
    }

    /// Sway has no primary output. New scales go with the places, live.
    fn place(&mut self, plan: &DeskPlan, _current: &Outputs) -> Result<()> {
        let positions: Vec<(String, i32, i32)> = plan
            .positions
            .iter()
            .map(|(key, x, y)| (key.to_string(), *x, *y))
            .collect();
        let scales: Vec<(String, f64)> = plan
            .scales
            .iter()
            .map(|(key, percent)| (key.to_string(), f64::from(*percent) / 100.0))
            .collect();
        self.state.place(&positions, &scales)
    }

    fn windows(&mut self) -> Option<&mut dyn Windows> {
        Some(&mut self.windows)
    }

    /// Sway's IPC does not say where the mouse is.
    fn pointer(&mut self) -> Option<&mut dyn Pointer> {
        None
    }

    fn cursor(&mut self) -> Option<&mut dyn CursorSource> {
        match &mut self.cursor {
            Some(c) => Some(c),
            None => None,
        }
    }

    fn input(&mut self) -> Option<Arc<dyn OpenInput>> {
        self.input.clone()
    }
}

#[cfg(test)]
mod tests;
