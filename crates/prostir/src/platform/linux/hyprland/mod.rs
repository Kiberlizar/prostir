//! Hyprland: virtual monitors are headless outputs (`output create headless`), placed
//! with monitor rules, and captured with `wlr-screencopy` (see `wlroots/screencopy.rs`).
//! The pointer stays in the frames for now (see [`POINTER_PICTURES_SINCE`]); the
//! pointer apart through `ext-image-copy-capture` (`wlroots/pointer.rs`) is ready for
//! when it can go.
//!
//! Everything goes through Hyprland's IPC socket, the same one `hyprctl` uses.
//! Monitor rules are set with Lua (`eval`) on Lua configs (Hyprland 0.53 and newer)
//! and with `keyword` on `hyprland.conf` ones.

pub mod windows;

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use log::{info, warn};
use serde_json::Value;

use crate::platform::linux::named_virtual;
use crate::platform::linux::wlroots::pointer::{self, Units};
use crate::platform::linux::wlroots::{
    self, Head, Heads, Kept, Rule, SendRules, WlrCursor, WlrOutput, whole_pixel_scales,
};
use crate::platform::{
    AddModel, CursorSource, DeskPlan, Desktop, DesktopCaps, GpuDevices, Injects, OpenInput, Output,
    OutputKey, Outputs, PhysicalDisplay, Pointer, Scales, VirtualSpec, Windows,
};
use windows::HyprWindows;

/// Names of Prostir's outputs; anything else is a real display.
pub const PREFIX: &str = "Prostir-";

/// Whether Prostir runs inside Hyprland: its signature is in the environment and its
/// socket answers (a signature of a Hyprland that is gone may be left in the user's
/// systemd, which passes it on to a Prostir it starts in another desktop).
pub fn running() -> bool {
    let Some(path) = socket_path() else {
        return false;
    };
    let Ok(mut socket) = UnixStream::connect(&path) else {
        return false;
    };
    let limit = Some(Duration::from_millis(500));
    let mut reply = String::new();
    socket.set_read_timeout(limit).is_ok()
        && socket.set_write_timeout(limit).is_ok()
        && socket.write_all(b"j/version").is_ok()
        && socket.read_to_string(&mut reply).is_ok()
        && !reply.trim().is_empty()
}

fn socket_path() -> Option<PathBuf> {
    socket("socket")
}

/// `.socket.sock` takes requests, `.socket2.sock` streams events.
fn socket(kind: &str) -> Option<PathBuf> {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR")?;
    let instance = std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE")?;
    Some(
        PathBuf::from(runtime)
            .join("hypr")
            .join(instance)
            .join(format!(".{kind}.sock")),
    )
}

/// One IPC request, e.g. `j/monitors all` or `output create headless Prostir-1`.
pub fn request(command: &str) -> Result<String> {
    let path = socket_path().context("not running inside Hyprland")?;
    let mut socket =
        UnixStream::connect(&path).with_context(|| format!("cannot reach Hyprland at {path:?}"))?;
    socket.set_read_timeout(Some(Duration::from_secs(2)))?;
    socket.write_all(command.as_bytes())?;
    let mut reply = String::new();
    socket.read_to_string(&mut reply)?;
    Ok(reply)
}

/// An output as Hyprland reports it.
pub type Monitor = Head;

/// One output of `j/monitors`.
fn monitor_from_json(v: &Value) -> Option<Monitor> {
    let int = |k: &str| v.get(k)?.as_i64().map(|n| n as i32);
    let text = |k: &str| {
        v.get(k)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_owned()
    };
    Some(Monitor {
        name: v.get("name")?.as_str()?.to_owned(),
        width: int("width")?,
        height: int("height")?,
        refresh: v.get("refreshRate").and_then(Value::as_f64).unwrap_or(60.0),
        x: int("x")?,
        y: int("y")?,
        scale: v.get("scale").and_then(Value::as_f64).unwrap_or(1.0),
        focused: v.get("focused").and_then(Value::as_bool).unwrap_or(false),
        disabled: v.get("disabled").and_then(Value::as_bool).unwrap_or(false),
        make: text("make"),
        model: text("model"),
        serial: text("serial"),
    })
}

pub fn parse_monitors(json: &str) -> Vec<Monitor> {
    serde_json::from_str::<Value>(json)
        .ok()
        .and_then(|v| {
            v.as_array()
                .map(|a| a.iter().filter_map(monitor_from_json).collect())
        })
        .unwrap_or_default()
}

/// All outputs, including disabled ones.
pub fn monitors() -> Vec<Monitor> {
    request("j/monitors all")
        .map(|json| parse_monitors(&json))
        .unwrap_or_default()
}

/// The output with the mouse (Hyprland's focused monitor).
fn focused() -> Option<String> {
    let json = request("j/monitors").ok()?;
    parse_monitors(&json)
        .into_iter()
        .find(|m| m.focused)
        .map(|m| m.name)
}

/// Whether Hyprland's output `name` is virtual: ours, or another tool's headless one
/// (`HEADLESS-N`, from Sunshine or wayvnc), which the layout leaves where it is.
fn is_virtual(name: &str) -> bool {
    named_virtual(name) || name.starts_with("HEADLESS-")
}

/// Monitor rules: Hyprland's spellings of a [`Rule`].
impl Rule {
    fn mode(&self) -> String {
        let refresh = format!("{:.3}", self.refresh);
        let refresh = refresh.trim_end_matches('0').trim_end_matches('.');
        format!("{}x{}@{refresh}", self.width, self.height)
    }

    pub fn lua(&self) -> String {
        format!(
            "hl.monitor({{output=\"{}\", mode=\"{}\", position=\"{}x{}\", scale={}}})",
            self.name,
            self.mode(),
            self.x,
            self.y,
            self.scale
        )
    }

    pub fn keyword(&self) -> String {
        format!(
            "keyword monitor {},{},{}x{},{}",
            self.name,
            self.mode(),
            self.x,
            self.y,
            self.scale
        )
    }
}

fn ok(reply: &str) -> bool {
    reply.trim() == "ok" || reply.lines().all(|l| l.trim() == "ok")
}

/// Hyprland's monitor rules while it is the desktop: what Prostir keeps of them
/// ([`Kept`], shared by the desktop, its outputs and the thread that puts the rules
/// back after a config reload) and the way Hyprland takes them.
#[derive(Default)]
struct Rules {
    kept: Kept,
    /// Which way monitor rules are accepted: 0 not known yet, 1 Lua, 2 keyword.
    dialect: AtomicU8,
}

/// The rules of the Hyprland desktop connected now, for the clean-up when quitting
/// hangs (see [`remove_leftovers`]), which runs on another thread while the desktop
/// still exists. Weak: the desktop owns its rules.
static LIVE: Mutex<Weak<Rules>> = Mutex::new(Weak::new());

impl SendRules for Rules {
    fn heads(&self) -> Vec<Head> {
        monitors()
    }

    /// Sends `rules` to Hyprland; whether it took them.
    fn send(&self, rules: &[Rule]) -> bool {
        if rules.is_empty() {
            return true;
        }
        let lua = || {
            format!(
                "eval {}",
                rules.iter().map(Rule::lua).collect::<Vec<_>>().join(" ")
            )
        };
        let keyword = || {
            let all: Vec<String> = rules.iter().map(Rule::keyword).collect();
            format!("[[BATCH]]{}", all.join(";"))
        };
        let attempt = |dialect: u8| {
            let command = if dialect == 1 { lua() } else { keyword() };
            match request(&command) {
                Ok(reply) if ok(&reply) => true,
                Ok(reply) => {
                    if self.dialect.load(Ordering::Relaxed) != 0 {
                        warn!("Hyprland refused {command:?}: {}", reply.trim());
                    }
                    false
                }
                Err(e) => {
                    warn!("Hyprland: {e:#}");
                    false
                }
            }
        };
        match self.dialect.load(Ordering::Relaxed) {
            0 => {
                for dialect in [1, 2] {
                    if attempt(dialect) {
                        self.dialect.store(dialect, Ordering::Relaxed);
                        return true;
                    }
                }
                warn!("Hyprland accepted no monitor rule for {rules:?}");
                false
            }
            d => attempt(d),
        }
    }

    fn ours(&self, name: &str) -> bool {
        name.starts_with(PREFIX)
    }
}

impl Heads for Rules {
    fn list(&self) -> Vec<Head> {
        monitors()
    }

    fn remove(&self, name: &str) {
        Rules::remove(self, name);
    }

    fn take_scale(&self, name: &str, percent: u16) {
        self.kept.take_scale(name, f64::from(percent) / 100.0);
    }
}

impl Rules {
    /// Applies monitor rules in one request and remembers them.
    fn apply(&self, rules: &[Rule]) -> bool {
        self.kept.apply(self, rules)
    }

    /// Hyprland re-reads its config whenever the file is saved, which resets our
    /// outputs to its own rules. Watches for that and puts Prostir's layout back, until
    /// the rules are dropped (see [`Kept::stop_watching`]).
    fn keep_after_reloads(self: &Arc<Self>) {
        wlroots::watch_events(
            self,
            "hyprland-events",
            |rules| &rules.kept,
            || UnixStream::connect(socket("socket2")?).ok(),
            |rules, stream| {
                for line in BufReader::new(stream).lines() {
                    let Ok(line) = line else { break };
                    if rules.strong_count() == 0 {
                        return;
                    }
                    if line.starts_with("configreloaded>>") {
                        std::thread::sleep(Duration::from_millis(200));
                        let Some(alive) = rules.upgrade() else {
                            return;
                        };
                        alive.kept.reapply(&*alive, "Hyprland");
                    }
                }
            },
        );
    }

    /// Creates a headless output (or takes over one left from an earlier run) and
    /// gives it the size of `spec`. Placement comes later, with the whole layout.
    fn create(&self, spec: &VirtualSpec) -> Result<String> {
        let number = spec.number;
        let name = output_name(number);
        if !monitors().iter().any(|m| m.name == name) {
            let reply = request(&format!("output create headless {name}"))?;
            if !ok(&reply) {
                bail!("Hyprland cannot create {name}: {}", reply.trim());
            }
        }
        // Out of the way until the layout is applied, so it overlaps nothing.
        self.apply(&[Rule {
            name: name.clone(),
            width: spec.w as i32,
            height: spec.h as i32,
            refresh: f64::from(spec.refresh),
            x: 100_000 + 10_000 * number as i32,
            y: 0,
            scale: spec.factor(),
        }]);
        info!("created {name} ({spec})");
        Ok(name)
    }

    fn remove(&self, name: &str) {
        self.kept.forget(name);
        match request(&format!("output remove {name}")) {
            Ok(reply) if ok(&reply) => info!("removed {name}"),
            Ok(reply) => warn!("Hyprland did not remove {name}: {}", reply.trim()),
            Err(e) => warn!("cannot remove {name}: {e:#}"),
        }
    }

    /// Removes outputs a previous run left behind (Hyprland keeps headless outputs
    /// after the program that made them is gone), so the windows on them come back.
    fn remove_leftovers(&self) {
        self.restore_real_outputs();
        for m in monitors() {
            if m.name.starts_with(PREFIX) {
                self.remove(&m.name);
            }
        }
    }

    /// Puts the real displays back where they were and forgets the rules for them, so
    /// a later config reload does not move them again.
    fn restore_real_outputs(&self) {
        self.kept.restore_real_outputs(self);
    }

    /// Moves outputs to new logical positions, keeping their modes, and their scales
    /// but for those of `scales` (outputs of ours: their positions are for the new
    /// size); whether Hyprland took them.
    fn place(&self, positions: &[(String, i32, i32)], scales: &[(String, f64)]) -> bool {
        let current = monitors();
        let rules = self
            .kept
            .plan(&current, positions, scales, &|n| self.ours(n));
        self.apply_without_overlaps(&current, &rules)
    }

    /// Applies the rules; if doing so one by one would overlap outputs for a moment
    /// (Hyprland warns about that), first moves the outputs involved out of the way.
    fn apply_without_overlaps(&self, current: &[Monitor], rules: &[Rule]) -> bool {
        if overlaps_on_the_way(current, rules) {
            let aside: Vec<Rule> = rules
                .iter()
                .enumerate()
                .map(|(i, r)| Rule {
                    x: 200_000 + 10_000 * i as i32,
                    y: 0,
                    ..r.clone()
                })
                .collect();
            let _ = self.send(&aside);
        }
        self.apply(rules)
    }
}

/// Our output's name for monitor number `number` (1-based).
pub fn output_name(number: u32) -> String {
    format!("{PREFIX}{number}")
}

/// Removes the outputs a run that crashed left behind (see
/// `system::clean_up_after_crash`): at the start, before any desktop is connected, and
/// when quitting hangs, with the rules of the desktop still connected, so the real
/// displays it moved go back too.
pub fn remove_leftovers() {
    let live = LIVE.lock().unwrap().upgrade();
    live.unwrap_or_default().remove_leftovers();
}

/// Logical rectangle `(x, y, w, h)` of a rule.
fn rect(r: &Rule) -> (i32, i32, i32, i32) {
    (
        r.x,
        r.y,
        (f64::from(r.width) / r.scale).round() as i32,
        (f64::from(r.height) / r.scale).round() as i32,
    )
}

fn overlap(a: (i32, i32, i32, i32), b: (i32, i32, i32, i32)) -> bool {
    a.0 < b.0 + b.2 && b.0 < a.0 + a.2 && a.1 < b.1 + b.3 && b.1 < a.1 + a.3
}

/// Whether applying `rules` one after another (as Hyprland does) passes through a
/// moment where two outputs overlap.
fn overlaps_on_the_way(current: &[Monitor], rules: &[Rule]) -> bool {
    let mut at: Vec<(String, (i32, i32, i32, i32))> = current
        .iter()
        .filter(|m| !m.disabled)
        .map(|m| {
            let (w, h) = m.logical();
            (m.name.clone(), (m.x, m.y, w, h))
        })
        .collect();
    for r in rules {
        let moved = rect(r);
        if at
            .iter()
            .any(|(n, other)| n != &r.name && overlap(moved, *other))
        {
            return true;
        }
        match at.iter_mut().find(|(n, _)| n == &r.name) {
            Some(entry) => entry.1 = moved,
            None => at.push((r.name.clone(), moved)),
        }
    }
    false
}

/// Hyprland as the desktop.
pub struct Hyprland {
    caps: DesktopCaps,
    windows: HyprWindows,
    rules: Arc<Rules>,
    /// The pointer apart from the frames, where Hyprland offers pointer sessions.
    cursor: Option<WlrCursor>,
    /// How to open its virtual input (see `linux/input`).
    input: Option<Arc<dyn OpenInput>>,
    /// The graphics devices to share (wlr-screencopy hands buffers over: none taken
    /// yet).
    _gpu: GpuDevices,
}

impl Hyprland {
    /// Takes over the desktop: removes what an earlier run left and keeps Prostir's
    /// monitor rules across config reloads.
    pub fn connect(gpu: GpuDevices) -> Self {
        let rules = Arc::new(Rules::default());
        rules.remove_leftovers();
        rules.keep_after_reloads();
        *LIVE.lock().unwrap() = Arc::downgrade(&rules);
        let input = super::input::for_wlroots();
        Self {
            caps: DesktopCaps {
                name: "Hyprland",
                virtual_monitors: Ok(AddModel::OneByOne),
                has_primary: false,
                origin_is_primary: false,
                scales: Scales::Any { min: 50, max: 400 },
                // A monitor rule with another scale, taken live.
                scales_in_place: true,
                refresh: vec![60],
                screenshot_one_output: true,
                // Virtual pointers and keyboards.
                injects: input.as_ref().map_or(Injects::NONE, |(i, _)| *i),
                // Hyprland keeps headless outputs after the program that made them.
                cleans_up_after_crash: false,
            },
            windows: HyprWindows::new(),
            rules,
            cursor: cursor_apart()
                .then(|| WlrCursor::start("Hyprland", Box::new(units_of)))
                .flatten(),
            input: input.map(|(_, open)| open),
            _gpu: gpu,
        }
    }
}

/// The first Hyprland whose pointer sessions give the pictures of its own (themed)
/// pointers: none yet. Up to 0.57 at least they are clear (hyprwm/Hyprland#15895), so
/// the headset would draw nothing, and the pointer stays in the frames on every
/// Hyprland. Once one does, its frames are to be checked too: Hyprland draws the
/// pointer of a headless output in software, and may draw it into captured frames
/// even with `overlay_cursor` 0.
const POINTER_PICTURES_SINCE: Option<(u32, u32, u32)> = None;

/// Hyprland's version from `j/version`: `version` (`0.57.2`), else `tag` (`v0.57.2`).
fn parse_version(reply: &str) -> Option<(u32, u32, u32)> {
    let v: Value = serde_json::from_str(reply).ok()?;
    let text = v
        .get("version")
        .and_then(Value::as_str)
        .filter(|t| !t.is_empty())
        .or_else(|| v.get("tag").and_then(Value::as_str))?;
    let text = text.trim_start_matches('v');
    let mut parts = text
        .split(|c: char| !c.is_ascii_digit())
        .map(|n| n.parse::<u32>().ok());
    Some((
        parts.next()??,
        parts.next()??,
        parts.next().flatten().unwrap_or(0),
    ))
}

/// Whether Hyprland `version` gives the pointer's pictures (from `since`, if any).
fn gives_pictures(version: Option<(u32, u32, u32)>, since: Option<(u32, u32, u32)>) -> bool {
    matches!((version, since), (Some(v), Some(s)) if v >= s)
}

/// Whether the pointer can go apart from the frames: this Hyprland gives the pointer's
/// pictures, offers pointer sessions (0.54 and newer), and gives Prostir the pointer's
/// place without asking (with `ecosystem:enforce_permissions` it may not: its pictures
/// would be black and the pointer gone). Says why not, once.
fn cursor_apart() -> bool {
    let version = request("j/version").ok().and_then(|r| parse_version(&r));
    let enforced = || {
        request("j/getoption ecosystem:enforce_permissions").is_ok_and(|reply| option_on(&reply))
    };
    let why = if !gives_pictures(version, POINTER_PICTURES_SINCE) {
        "its pointer sessions give clear pictures of its own pointers (hyprwm/Hyprland#15895)"
    } else if !pointer::offered() {
        "no pointer sessions (ext-image-copy-capture, Hyprland 0.54 and newer)"
    } else if enforced() {
        "Hyprland enforces permissions (ecosystem:enforce_permissions)"
    } else {
        info!("Hyprland: the pointer can go apart from the frames");
        return true;
    };
    info!("Hyprland: the pointer stays in the frames: {why}");
    false
}

/// Whether `getoption`'s answer (JSON) says the option is on.
fn option_on(reply: &str) -> bool {
    serde_json::from_str::<Value>(reply)
        .ok()
        .and_then(|v| v.get("int").and_then(Value::as_i64))
        .is_some_and(|n| n != 0)
}

/// Hyprland's way of counting what it says of the pointer.
impl Units {
    /// Hyprland's, for an output at `scale` while the highest scale of its outputs is
    /// `highest` (its own pointers are drawn at it).
    pub fn hyprland(scale: f64, highest: f64) -> Self {
        let scale = if scale > 0.0 { scale } else { 1.0 };
        Self {
            place: scale,
            hotspot: scale,
            image: scale / highest.max(scale),
        }
    }
}

/// How Hyprland counts what it says of the pointer on output `name` (see
/// [`Units::hyprland`]): its scale, and the highest one of the outputs that are on,
/// at least 1 (Hyprland's own pointers are drawn at it).
fn units_of(name: &str) -> Units {
    let all = monitors();
    let on = all.iter().filter(|m| !m.disabled);
    let highest = on.clone().map(|m| m.scale).fold(1.0, f64::max);
    let scale = on.clone().find(|m| m.name == name).map_or(1.0, |m| m.scale);
    Units::hyprland(scale, highest)
}

impl Drop for Hyprland {
    fn drop(&mut self) {
        // Real displays moved for the layout go back where they were.
        self.rules.restore_real_outputs();
        self.rules.kept.stop_watching();
    }
}

impl Desktop for Hyprland {
    fn caps(&self) -> &DesktopCaps {
        &self.caps
    }

    fn outputs(&self) -> Outputs {
        wlroots::geometries(monitors(), &is_virtual)
    }

    fn physical(&self) -> Vec<PhysicalDisplay> {
        wlroots::physical_displays(&monitors(), &is_virtual)
    }

    fn make(&mut self, spec: &VirtualSpec) -> Result<Box<dyn Output>> {
        let name = self.rules.create(spec)?;
        Ok(Box::new(WlrOutput::new(
            name,
            Some(self.rules.clone()),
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

    /// Scales of whole logical pixels only (see [`whole_pixel_scales`]).
    fn scales_for(&self, w: u32, h: u32) -> Scales {
        whole_pixel_scales(w, h)
    }

    /// Hyprland has no primary output. New scales go in the monitor rules with the
    /// places, live.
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
        anyhow::ensure!(
            self.rules.place(&positions, &scales),
            "Hyprland refused the layout"
        );
        Ok(())
    }

    fn windows(&mut self) -> Option<&mut dyn Windows> {
        Some(&mut self.windows)
    }

    fn pointer(&mut self) -> Option<&mut dyn Pointer> {
        Some(&mut self.windows)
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
mod tests {
    use super::*;

    const MONITORS: &str = r#"[{"id":0,"name":"eDP-1","width":2880,"height":1800,
        "refreshRate":120.00000,"x":0,"y":0,"scale":2.0,"focused":false,"disabled":false},
        {"id":1,"name":"Prostir-1","width":2560,"height":1440,"refreshRate":60.0,
        "x":1440,"y":0,"scale":1.0,"focused":true,"disabled":false}]"#;

    /// `getoption` as Hyprland answers it.
    #[test]
    fn reads_whether_an_option_is_on() {
        assert!(option_on(
            r#"{"option": "ecosystem:enforce_permissions", "int": 1, "set": true}"#
        ));
        assert!(!option_on(
            r#"{"option": "ecosystem:enforce_permissions", "int": 0, "set": false}"#
        ));
        assert!(!option_on("no such option"));
    }

    /// Every Hyprland keeps the pointer in the frames until one gives its pictures.
    #[test]
    fn hyprland_keeps_the_pointer_in_the_frames_until_it_gives_its_pictures() {
        let reply = r#"{"branch": "", "commit": "11cbc6c", "version": "0.57.2", "tag": "v0.57.2"}"#;
        let version = parse_version(reply);
        assert_eq!(version, Some((0, 57, 2)));
        assert_eq!(
            parse_version(r#"{"tag": "v0.54.0-13-gb4ee467"}"#),
            Some((0, 54, 0))
        );
        assert_eq!(parse_version("unknown request"), None);
        assert!(!gives_pictures(version, POINTER_PICTURES_SINCE));
        assert!(!gives_pictures(version, Some((0, 58, 0))));
        assert!(gives_pictures(Some((0, 58, 1)), Some((0, 58, 0))));
        assert!(!gives_pictures(None, Some((0, 58, 0))));
    }

    #[test]
    fn other_tools_headless_outputs_are_virtual() {
        assert!(is_virtual("HEADLESS-2"));
        assert!(is_virtual(&output_name(1)));
        assert!(!is_virtual("eDP-1"));
        assert!(!is_virtual("HDMI-A-1"));
    }

    #[test]
    fn reads_monitors() {
        let m = parse_monitors(MONITORS);
        assert_eq!(m.len(), 2);
        assert_eq!(m[0].logical(), (1440, 900));
        assert!(m[1].focused);
        assert_eq!(m[1].name, output_name(1));
    }

    #[test]
    fn writes_rules_in_both_dialects() {
        let r = Rule {
            name: "Prostir-2".into(),
            width: 1920,
            height: 1080,
            refresh: 60.0,
            x: -1920,
            y: 360,
            scale: 1.25,
        };
        assert_eq!(
            r.lua(),
            r#"hl.monitor({output="Prostir-2", mode="1920x1080@60", position="-1920x360", scale=1.25})"#
        );
        assert_eq!(
            r.keyword(),
            "keyword monitor Prostir-2,1920x1080@60,-1920x360,1.25"
        );
        let odd = Rule {
            refresh: 59.951,
            ..r
        };
        assert!(odd.lua().contains("1920x1080@59.951"));
    }

    #[test]
    fn mirrors_the_external_monitor_and_never_a_closed_lid() {
        let mut m = parse_monitors(MONITORS);
        m.push(Monitor {
            name: "HDMI-A-1".into(),
            ..m[0].clone()
        });
        let pick = |m: &[Monitor], lid_open| wlroots::pick_physical(m, lid_open, &is_virtual);
        assert_eq!(pick(&m, true).as_deref(), Some("HDMI-A-1"));
        m.pop();
        assert_eq!(pick(&m, true).as_deref(), Some("eDP-1"));
        assert_eq!(pick(&m, false), None);
    }

    #[test]
    fn notices_overlaps_on_the_way() {
        let hdmi = Monitor {
            name: "HDMI-A-1".into(),
            width: 1920,
            height: 1080,
            refresh: 60.0,
            x: 0,
            y: 0,
            scale: 1.0,
            focused: false,
            disabled: false,
            make: String::new(),
            model: String::new(),
            serial: String::new(),
        };
        let rule = |name: &str, x, y| Rule {
            name: name.into(),
            width: 2560,
            height: 1440,
            refresh: 60.0,
            x,
            y,
            scale: 1.0,
        };
        let hdmi_down = Rule {
            name: "HDMI-A-1".into(),
            width: 1920,
            height: 1080,
            ..rule("", 320, 2000)
        };
        // Prostir-3 lands on the HDMI display before the HDMI display moves away.
        assert!(overlaps_on_the_way(
            std::slice::from_ref(&hdmi),
            &[rule("Prostir-3", 0, 560), hdmi_down.clone()]
        ));
        // The other way round there is no such moment.
        assert!(!overlaps_on_the_way(
            &[hdmi],
            &[hdmi_down, rule("Prostir-3", 0, 560)]
        ));
    }
}
