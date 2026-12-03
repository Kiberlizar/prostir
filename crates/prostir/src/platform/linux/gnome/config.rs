//! Mutter's display configuration as data: `GetCurrentState` read, and the whole
//! configuration `ApplyMonitorsConfig` takes, built from it with only the places,
//! scales and primary monitor changed. No D-Bus here: it is tested on replies
//! recorded from Mutter (`fixtures/`).
//!
//! What Mutter asks of a configuration (its documentation of `org.gnome.Mutter.
//! DisplayConfig`, and what it refused in tries):
//! - every logical monitor that is on, with its monitors and their modes: one left out
//!   is switched off. Mutter 49.8 crashes when that one is a monitor of `RecordVirtual`,
//!   so a monitor of ours is never left out (a configuration without one is not sent);
//! - no two overlap, each touches another, the smallest x and y are 0;
//! - exactly one primary;
//! - the serial of the state it was built from (a newer state refuses it).
//!
//! In the logical layout mode (Mutter 50 and newer, and Fedora's and Ubuntu's older
//! ones) a logical monitor's size is its mode's divided by its scale; in the physical
//! mode it is the mode's, whatever the scale, and only whole scales are given.

use std::collections::HashMap;

use anyhow::{Result, bail};
use zbus::zvariant::{OwnedValue, Value};

/// Properties of a reply (`a{sv}`).
pub type Props = HashMap<String, OwnedValue>;

/// A monitor as Mutter names it: connector, vendor, product, serial.
pub type RawId = (String, String, String, String);

/// `GetCurrentState`'s reply.
pub type RawState = (
    u32,
    Vec<(
        RawId,
        Vec<(String, i32, i32, f64, f64, Vec<f64>, Props)>,
        Props,
    )>,
    Vec<(i32, i32, f64, u32, bool, Vec<RawId>, Props)>,
    Props,
);

/// The model Mutter gives the monitors of `RecordVirtual`.
pub const VIRTUAL_PRODUCT: &str = "Virtual remote monitor";
/// The vendor Mutter gives its virtual monitors (`RecordVirtual`'s and those of
/// `--virtual-monitor`).
const VIRTUAL_VENDOR: &str = "MetaVendor";

/// How logical monitors are laid out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    /// Sizes are the modes' divided by the scales.
    Logical,
    /// Sizes are the modes' (whole scales only).
    Physical,
}

/// A monitor's mode.
#[derive(Debug, Clone, PartialEq)]
pub struct Mode {
    pub id: String,
    pub w: i32,
    pub h: i32,
    pub refresh: f64,
    /// The scales Mutter gives it.
    pub scales: Vec<f64>,
    pub current: bool,
    pub preferred: bool,
}

/// A monitor Mutter knows, on or off.
#[derive(Debug, Clone, PartialEq)]
pub struct Monitor {
    pub id: RawId,
    pub modes: Vec<Mode>,
    pub builtin: bool,
    /// What people see it called (`display-name`).
    pub name: Option<String>,
    /// Underscanning: on, off, or not supported.
    pub underscanning: Option<bool>,
    /// Its colour mode (Mutter 48 and newer).
    pub color_mode: Option<u32>,
    /// Leased to another program (a VR headset's own display).
    pub for_lease: bool,
}

impl Monitor {
    pub fn connector(&self) -> &str {
        &self.id.0
    }

    /// A virtual monitor of Mutter (ours or another program's), not a display.
    pub fn is_virtual(&self) -> bool {
        self.id.1 == VIRTUAL_VENDOR
    }

    /// A monitor of `RecordVirtual`.
    pub fn is_recorded(&self) -> bool {
        self.is_virtual() && self.id.2 == VIRTUAL_PRODUCT
    }

    pub fn current(&self) -> Option<&Mode> {
        self.modes.iter().find(|m| m.current)
    }
}

/// A logical monitor: a place on the desktop with one monitor, or several mirrored.
#[derive(Debug, Clone, PartialEq)]
pub struct Logical {
    pub x: i32,
    pub y: i32,
    pub scale: f64,
    pub transform: u32,
    pub primary: bool,
    pub monitors: Vec<RawId>,
}

/// Mutter's display configuration now.
#[derive(Debug, Clone, PartialEq)]
pub struct State {
    pub serial: u32,
    pub monitors: Vec<Monitor>,
    pub logical: Vec<Logical>,
    pub layout: Layout,
    /// The layout mode may be given (and so is given, as it is).
    pub layout_settable: bool,
    /// Every logical monitor has the same scale.
    pub global_scale: bool,
}

fn get<'a, T>(props: &'a Props, key: &str) -> Option<T>
where
    T: TryFrom<&'a Value<'a>>,
{
    props.get(key).and_then(|v| T::try_from(v).ok())
}

impl State {
    pub fn from_raw(raw: RawState) -> Self {
        let (serial, monitors, logical, props) = raw;
        let monitors = monitors
            .into_iter()
            .map(|(id, modes, props)| Monitor {
                id,
                modes: modes
                    .into_iter()
                    .map(|(id, w, h, refresh, _, scales, props)| Mode {
                        id,
                        w,
                        h,
                        refresh,
                        scales,
                        current: get(&props, "is-current").unwrap_or(false),
                        preferred: get(&props, "is-preferred").unwrap_or(false),
                    })
                    .collect(),
                builtin: get(&props, "is-builtin").unwrap_or(false),
                name: get::<&str>(&props, "display-name").map(str::to_owned),
                underscanning: get(&props, "is-underscanning"),
                color_mode: get(&props, "color-mode"),
                for_lease: get(&props, "is-for-lease").unwrap_or(false),
            })
            .collect();
        let logical = logical
            .into_iter()
            .map(|(x, y, scale, transform, primary, monitors, _)| Logical {
                x,
                y,
                scale,
                transform,
                primary,
                monitors,
            })
            .collect();
        // Without the property, the layout cannot be changed and is logical.
        let layout = match get::<u32>(&props, "layout-mode") {
            Some(2) => Layout::Physical,
            _ => Layout::Logical,
        };
        Self {
            serial,
            monitors,
            logical,
            layout,
            layout_settable: get(&props, "supports-changing-layout-mode").unwrap_or(false),
            global_scale: get(&props, "global-scale-required").unwrap_or(false),
        }
    }

    pub fn monitor(&self, connector: &str) -> Option<&Monitor> {
        self.monitors.iter().find(|m| m.connector() == connector)
    }

    /// The logical monitor `connector` is in, where it is on.
    pub fn logical_of(&self, connector: &str) -> Option<&Logical> {
        self.logical
            .iter()
            .find(|l| l.monitors.iter().any(|m| m.0 == connector))
    }

    /// The size of logical monitor `l` on the desktop: its first monitor's mode, turned
    /// as it is, divided by its scale in the logical layout mode.
    pub fn size_of(&self, l: &Logical) -> (i32, i32) {
        let mode = l
            .monitors
            .first()
            .and_then(|id| self.monitor(&id.0))
            .and_then(Monitor::current);
        let Some(mode) = mode else {
            return (0, 0);
        };
        size_in(self.layout, mode, l.scale, l.transform)
    }
}

/// The size of a logical monitor of `mode` at `scale`, turned by `transform`.
fn size_in(layout: Layout, mode: &Mode, scale: f64, transform: u32) -> (i32, i32) {
    let (w, h) = if transform % 2 == 1 {
        (mode.h, mode.w)
    } else {
        (mode.w, mode.h)
    };
    match layout {
        Layout::Physical => (w, h),
        Layout::Logical if scale > 0.0 => (
            (f64::from(w) / scale).round() as i32,
            (f64::from(h) / scale).round() as i32,
        ),
        Layout::Logical => (w, h),
    }
}

/// The smallest logical area every Mutter gives a scale for: 49 gives none below
/// 800x480 in area (not 2880x1800 at 3.75, 768x480), 51 gives that one too.
const MIN_AREA: u64 = 800 * 480;
/// The largest scale Mutter gives.
const MAX_SCALE: u16 = 400;

/// The scales, in percent, a monitor of `w`x`h` pixels gets in the logical layout
/// mode: steps of 25 % whose logical size is whole pixels and not too small (see
/// [`MIN_AREA`]). Mutter gives each mode the scales of whole logical sizes, so each of these is
/// among them (checked against its replies); others it gives (133 %, 167 %) would
/// leave the core's logical sizes a pixel off, and are not offered.
pub fn scales_for(w: u32, h: u32) -> Vec<u16> {
    (100..=MAX_SCALE)
        .step_by(25)
        .filter(|p| {
            let (w100, h100) = (u64::from(w) * 100, u64::from(h) * 100);
            let p = u64::from(*p);
            w100 % p == 0 && h100 % p == 0 && (w100 / p) * (h100 / p) >= MIN_AREA
        })
        .collect()
}

/// The scale of `mode`'s list nearest `percent`, where one is within 1 %.
pub fn mutter_scale(mode: &Mode, percent: u16) -> Option<f64> {
    let want = f64::from(percent) / 100.0;
    mode.scales
        .iter()
        .copied()
        .min_by(|a, b| (a - want).abs().total_cmp(&(b - want).abs()))
        .filter(|s| (s - want).abs() <= 0.01)
}

/// A monitor of a logical monitor to apply: connector, mode, properties.
pub type MonitorConfig = (String, String, HashMap<String, Value<'static>>);
/// A logical monitor to apply: x, y, scale, transform, primary, monitors.
pub type LogicalConfig = (i32, i32, f64, u32, bool, Vec<MonitorConfig>);

/// A whole configuration for `ApplyMonitorsConfig`.
#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub serial: u32,
    pub logical: Vec<LogicalConfig>,
    pub props: HashMap<String, Value<'static>>,
    /// Where each logical monitor is and how big, as checked.
    pub rects: Vec<(i32, i32, i32, i32)>,
}

/// What is to change: places of logical monitors by any of their connectors (in the
/// units of the layout), scales of monitors (percent), the primary one.
#[derive(Debug, Default, Clone)]
pub struct Changes<'a> {
    pub places: Vec<(&'a str, i32, i32)>,
    pub scales: Vec<(&'a str, u16)>,
    pub primary: Option<&'a str>,
}

/// The whole configuration `state` is, with `changes`; the monitors of `keep` (ours)
/// must all be in it. Checked as Mutter checks it, and moved so that its top left is
/// at 0, 0.
pub fn configure(state: &State, changes: &Changes<'_>, keep: &[&str]) -> Result<Config> {
    for k in keep {
        if state.logical_of(k).is_none() {
            bail!("{k} is not on the desktop now: Mutter is not asked to leave it out");
        }
    }
    let primary_named = changes.primary.filter(|p| state.logical_of(p).is_some());
    let mut logical = Vec::new();
    let mut rects = Vec::new();
    for l in &state.logical {
        let has = |c: &str| l.monitors.iter().any(|m| m.0 == c);
        let (mut x, mut y) = (l.x, l.y);
        if let Some((_, px, py)) = changes.places.iter().find(|(c, ..)| has(c)) {
            (x, y) = (*px, *py);
        }
        let first = l.monitors.first().and_then(|id| state.monitor(&id.0));
        let Some(mode) = first.and_then(Monitor::current) else {
            bail!("a logical monitor of Mutter has no monitor with a mode");
        };
        let mut scale = l.scale;
        if let Some((c, percent)) = changes.scales.iter().find(|(c, _)| has(c)) {
            if state.global_scale {
                bail!("Mutter gives every monitor the same scale: {c} keeps its own");
            }
            match mutter_scale(mode, *percent) {
                Some(s) => scale = s,
                None => bail!(
                    "Mutter gives {c} ({}x{}) no scale of {percent} %",
                    mode.w,
                    mode.h
                ),
            }
        }
        let primary = match primary_named {
            Some(p) => has(p),
            None => l.primary,
        };
        let mut monitors = Vec::new();
        for id in &l.monitors {
            let Some(m) = state.monitor(&id.0) else {
                bail!("Mutter lists {} on the desktop but not as a monitor", id.0);
            };
            let Some(mode) = m.current() else {
                bail!("{} has no mode", id.0);
            };
            monitors.push((id.0.clone(), mode.id.clone(), monitor_props(m)));
        }
        let (w, h) = size_in(state.layout, mode, scale, l.transform);
        rects.push((x, y, w, h));
        logical.push((x, y, scale, l.transform, primary, monitors));
    }
    if logical.is_empty() {
        bail!("Mutter lists no monitor on the desktop");
    }
    // Exactly one primary: the first if none is.
    if !logical.iter().any(|l| l.4) {
        logical[0].4 = true;
    }
    let mut seen = false;
    for l in &mut logical {
        let was = seen;
        seen |= l.4;
        l.4 &= !was;
    }
    // The top left at 0, 0.
    let min_x = rects.iter().map(|r| r.0).min().unwrap_or(0);
    let min_y = rects.iter().map(|r| r.1).min().unwrap_or(0);
    for (l, r) in logical.iter_mut().zip(&mut rects) {
        l.0 -= min_x;
        l.1 -= min_y;
        r.0 -= min_x;
        r.1 -= min_y;
    }
    check(&rects)?;
    let mut props = HashMap::new();
    if state.layout_settable {
        let mode: u32 = match state.layout {
            Layout::Logical => 1,
            Layout::Physical => 2,
        };
        props.insert("layout-mode".to_owned(), Value::from(mode));
    }
    // Monitors leased to another program stay so.
    let leased: Vec<RawId> = state
        .monitors
        .iter()
        .filter(|m| m.for_lease)
        .map(|m| m.id.clone())
        .collect();
    if !leased.is_empty() {
        props.insert("monitors-for-lease".to_owned(), Value::from(leased));
    }
    Ok(Config {
        serial: state.serial,
        logical,
        props,
        rects,
    })
}

/// Each logical monitor of `config` by its first connector: place, scale, primary.
fn placed(config: &Config) -> Vec<(&str, i32, i32, f64, bool)> {
    config
        .logical
        .iter()
        .filter_map(|l| Some((l.5.first()?.0.as_str(), l.0, l.1, l.2, l.4)))
        .collect()
}

/// Whether `state` is laid out as `config` already: nothing to send.
pub fn unchanged(state: &State, config: &Config) -> bool {
    config.logical.len() == state.logical.len() && taken(state, config)
}

/// Whether `state` has every logical monitor of `config` where it puts it, at its
/// scale, primary as it says.
pub fn taken(state: &State, config: &Config) -> bool {
    placed(config).into_iter().all(|(c, x, y, scale, primary)| {
        state.logical_of(c).is_some_and(|l| {
            (l.x, l.y, l.primary) == (x, y, primary) && (l.scale - scale).abs() < 1e-6
        })
    })
}

/// A monitor's settings that are kept as they are: underscanning where it is on, its
/// colour mode (HDR) where Mutter says one. Mutter 46 documents the first as
/// `enable_underscanning`, later ones as `underscanning`: both are given.
fn monitor_props(m: &Monitor) -> HashMap<String, Value<'static>> {
    let mut props = HashMap::new();
    if m.underscanning == Some(true) {
        props.insert("underscanning".to_owned(), Value::from(true));
        props.insert("enable_underscanning".to_owned(), Value::from(true));
    }
    if let Some(mode) = m.color_mode {
        props.insert("color-mode".to_owned(), Value::from(mode));
    }
    props
}

/// Whether two rectangles cover a common area.
fn overlap(a: (i32, i32, i32, i32), b: (i32, i32, i32, i32)) -> bool {
    a.0 < b.0 + b.2 && b.0 < a.0 + a.2 && a.1 < b.1 + b.3 && b.1 < a.1 + a.3
}

/// Whether two rectangles touch along a side (a corner alone does not count, as for
/// Mutter).
fn touch(a: (i32, i32, i32, i32), b: (i32, i32, i32, i32)) -> bool {
    let rows = a.1 < b.1 + b.3 && b.1 < a.1 + a.3;
    let columns = a.0 < b.0 + b.2 && b.0 < a.0 + a.2;
    (rows && (a.0 + a.2 == b.0 || b.0 + b.2 == a.0))
        || (columns && (a.1 + a.3 == b.1 || b.1 + b.3 == a.1))
}

/// Mutter's rules for the places of logical monitors (`rects`, at 0, 0 already).
fn check(rects: &[(i32, i32, i32, i32)]) -> Result<()> {
    for (i, a) in rects.iter().enumerate() {
        if a.2 <= 0 || a.3 <= 0 {
            bail!("a monitor of no size at {},{}", a.0, a.1);
        }
        for b in &rects[i + 1..] {
            if overlap(*a, *b) {
                bail!(
                    "monitors over each other: {}x{} at {},{} and {}x{} at {},{}",
                    a.2,
                    a.3,
                    a.0,
                    a.1,
                    b.2,
                    b.3,
                    b.0,
                    b.1
                );
            }
        }
        if rects.len() > 1
            && !rects
                .iter()
                .enumerate()
                .any(|(j, b)| j != i && touch(*a, *b))
        {
            bail!(
                "the monitor {}x{} at {},{} touches no other",
                a.2,
                a.3,
                a.0,
                a.1
            );
        }
    }
    Ok(())
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use zbus::zvariant::LE;
    use zbus::zvariant::serialized::{Context, Data};

    /// A recorded `GetCurrentState` reply: `version/name`, as the body of a D-Bus
    /// message (little endian), recorded by `scripts/check-gnome.sh`
    /// (`tests/env-matrix/inside/mutter_record.py`).
    pub fn fixture(name: &str) -> State {
        let path = format!(
            "{}/src/platform/linux/gnome/fixtures/{name}.bin",
            env!("CARGO_MANIFEST_DIR")
        );
        let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
        let data = Data::new(bytes, Context::new_dbus(LE, 0));
        let (raw, _): (RawState, _) = data.deserialize().expect(name);
        State::from_raw(raw)
    }

    /// Every recorded reply, by name.
    pub fn all_fixtures() -> Vec<(String, State)> {
        let dir = format!(
            "{}/src/platform/linux/gnome/fixtures",
            env!("CARGO_MANIFEST_DIR")
        );
        let mut all = Vec::new();
        for version in std::fs::read_dir(&dir).unwrap() {
            let version = version.unwrap().path();
            if !version.is_dir() {
                continue;
            }
            for file in std::fs::read_dir(&version).unwrap() {
                let file = file.unwrap().path();
                if file.extension().is_some_and(|e| e == "bin") {
                    let name = format!(
                        "{}/{}",
                        version.file_name().unwrap().to_string_lossy(),
                        file.file_stem().unwrap().to_string_lossy()
                    );
                    all.push((name.clone(), fixture(&name)));
                }
            }
        }
        all.sort_by(|a, b| a.0.cmp(&b.0));
        assert!(!all.is_empty(), "no fixtures in {dir}");
        all
    }

    #[test]
    fn a_reply_with_monitors_of_ours_is_read() {
        let s = fixture("51.2/two-virtual");
        assert_eq!(s.layout, Layout::Logical);
        assert!(s.layout_settable);
        let ours: Vec<&str> = s
            .monitors
            .iter()
            .filter(|m| m.is_recorded())
            .map(Monitor::connector)
            .collect();
        assert_eq!(ours, ["Meta-1", "Meta-2"]);
        let headless = s.monitor("Meta-0").unwrap();
        assert!(headless.is_virtual() && !headless.is_recorded());
        let m = s.monitor("Meta-1").unwrap().current().unwrap();
        assert_eq!((m.w, m.h), (2560, 1440));
        assert_eq!(s.color_modes(), vec![Some(0); 3]);
        // A new monitor goes to the right of the others.
        let l = s.logical_of("Meta-2").unwrap();
        assert_eq!((l.x, l.y), (1920 + 2560, 0));
        assert_eq!(s.size_of(l), (1920, 1080));
    }

    impl State {
        fn color_modes(&self) -> Vec<Option<u32>> {
            self.monitors.iter().map(|m| m.color_mode).collect()
        }
    }

    /// Placed and scaled through `ApplyMonitorsConfig`, as recorded: the size of a
    /// logical monitor is its mode's divided by its scale.
    #[test]
    fn logical_sizes_follow_the_scale() {
        let s = fixture("51.2/placed-scaled");
        let l = s.logical_of("Meta-1").unwrap();
        assert!(l.primary);
        assert_eq!((l.x, l.y, l.scale), (0, 0, 1.25));
        assert_eq!(s.size_of(l), (2048, 1152));
        let l = s.logical_of("Meta-0").unwrap();
        assert_eq!((l.x, l.y), (2048, 0));
    }

    /// The scales offered are among those Mutter gives each mode it lists, and are
    /// all the steps of 25 % among them (exactly so: 48 also gives scales near the
    /// steps, 1.4953 for 2560x1440, whose logical sizes are not whole) down to 800x480
    /// in area.
    #[test]
    fn the_scales_offered_are_mutters() {
        for (name, s) in all_fixtures() {
            if s.layout != Layout::Logical {
                continue;
            }
            for m in &s.monitors {
                for mode in &m.modes {
                    let ours = scales_for(mode.w as u32, mode.h as u32);
                    let area = |p: u16| {
                        let p = f64::from(p) / 100.0;
                        (f64::from(mode.w) / p) * (f64::from(mode.h) / p)
                    };
                    let quarters: Vec<u16> = mode
                        .scales
                        .iter()
                        .filter(|s| ((*s * 4.0).round() - *s * 4.0).abs() < 1e-4)
                        .map(|s| (s * 100.0).round() as u16)
                        .filter(|p| area(*p) >= MIN_AREA as f64)
                        .collect();
                    assert_eq!(ours, quarters, "{name}: {}x{}", mode.w, mode.h);
                    for p in ours {
                        let exact = mutter_scale(mode, p).unwrap();
                        assert!((exact * 100.0 - f64::from(p)).abs() < 1e-3, "{name} {p}");
                    }
                }
            }
        }
    }

    /// Mutter 46 (Ubuntu 24.04 without its session's settings) lays out in physical
    /// pixels: a logical monitor is its mode's size whatever its scale, and only whole
    /// scales are given.
    #[test]
    fn the_physical_layout_mode() {
        let s = fixture("46.2/placed-scaled");
        assert_eq!(s.layout, Layout::Physical);
        assert!(!s.layout_settable, "Mutter 46 says nothing of changing it");
        let l = s.logical_of("Meta-1").unwrap();
        assert!(l.primary);
        assert_eq!(s.size_of(l), (2560, 1440));
        let l = s.logical_of("Meta-2").unwrap();
        assert_eq!((l.x, l.y), (2560 + 1920, 300));
        let mode = s.monitor("Meta-1").unwrap().current().unwrap();
        assert_eq!(mode.scales, [1.0, 2.0, 3.0]);
        assert!(mutter_scale(mode, 125).is_none());
        // At 200 % its size on the desktop stays the mode's.
        let c = configure(
            &s,
            &Changes {
                scales: vec![("Meta-1", 200)],
                ..Changes::default()
            },
            &["Meta-1", "Meta-2"],
        )
        .unwrap();
        assert_eq!(c.rects[1], (0, 0, 2560, 1440));
        assert!(
            c.props.is_empty(),
            "no layout mode given where it cannot change"
        );
    }

    /// Every recorded reply is read, with our monitors among the monitors.
    #[test]
    fn every_version_is_read() {
        let names: Vec<String> = all_fixtures().into_iter().map(|(n, _)| n).collect();
        for v in ["46.2", "48.7", "49.8", "51.2"] {
            let s = fixture(&format!("{v}/two-virtual"));
            assert_eq!(
                s.monitors.iter().filter(|m| m.is_recorded()).count(),
                2,
                "{v}"
            );
            assert!(names.contains(&format!("{v}/sizes")), "{v}");
        }
    }

    #[test]
    fn scales_of_common_sizes() {
        assert_eq!(scales_for(1920, 1080), [100, 125, 150, 200]);
        assert_eq!(scales_for(2560, 1440), [100, 125, 200, 250]);
        assert_eq!(scales_for(1280, 720), [100, 125]);
        assert_eq!(
            scales_for(3840, 2160),
            [100, 125, 150, 200, 250, 300, 375, 400]
        );
        assert_eq!(scales_for(2880, 1800), [100, 125, 150, 200, 225, 250, 300]);
        assert_eq!(scales_for(1440, 2560), [100, 125, 200, 250]);
    }

    /// The whole state goes back with only what changed: our monitor to the left and
    /// primary, the other at its right, the scale from Mutter's list.
    #[test]
    fn a_configuration_changes_only_what_is_asked() {
        let s = fixture("51.2/two-virtual");
        let changes = Changes {
            places: vec![("Meta-1", 0, 0), ("Meta-0", 2048, 0), ("Meta-2", 3968, 300)],
            scales: vec![("Meta-1", 125)],
            primary: Some("Meta-1"),
        };
        let c = configure(&s, &changes, &["Meta-1", "Meta-2"]).unwrap();
        assert_eq!(c.serial, s.serial);
        let by: HashMap<&str, &LogicalConfig> =
            c.logical.iter().map(|l| (l.5[0].0.as_str(), l)).collect();
        assert_eq!(by.len(), 3, "every monitor stays");
        let l = by["Meta-1"];
        assert_eq!((l.0, l.1, l.2, l.4), (0, 0, 1.25, true));
        assert_eq!(l.5[0].1, "2560x1440@60.000");
        assert_eq!((by["Meta-0"].0, by["Meta-0"].4), (2048, false));
        assert_eq!((by["Meta-2"].0, by["Meta-2"].1), (3968, 300));
        assert_eq!(c.props.get("layout-mode"), Some(&Value::from(1u32)));
        assert_eq!(c.logical.iter().filter(|l| l.4).count(), 1);
        assert!(!unchanged(&s, &c));
        // As recorded once Mutter took it.
        let after = fixture("51.2/placed-scaled");
        let mut c = c;
        c.serial = after.serial;
        assert!(taken(&after, &c) && unchanged(&after, &c));
        let same = configure(&after, &Changes::default(), &[]).unwrap();
        assert!(unchanged(&after, &same));
    }

    #[test]
    fn mutters_rules_are_kept() {
        let s = fixture("51.2/two-virtual");
        // Over each other.
        let over = Changes {
            places: vec![("Meta-1", 100, 0)],
            ..Changes::default()
        };
        assert!(configure(&s, &over, &[]).is_err());
        // Touching nothing.
        let apart = Changes {
            places: vec![("Meta-2", 9000, 0)],
            ..Changes::default()
        };
        assert!(configure(&s, &apart, &[]).is_err());
        // A scale Mutter does not give this mode.
        let odd = Changes {
            scales: vec![("Meta-1", 150)],
            ..Changes::default()
        };
        assert!(configure(&s, &odd, &[]).is_err());
        // Ours left out: nothing is sent.
        assert!(configure(&s, &Changes::default(), &["Meta-9"]).is_err());
        // Negative places are moved to 0.
        let left = Changes {
            places: vec![("Meta-0", -1920, 0), ("Meta-1", 0, 0), ("Meta-2", 2560, 0)],
            ..Changes::default()
        };
        let c = configure(&s, &left, &[]).unwrap();
        assert_eq!(c.rects[0], (0, 0, 1920, 1080));
        assert_eq!(c.rects[1], (1920, 0, 2560, 1440));
    }

    #[test]
    fn touching_and_overlapping() {
        let a = (0, 0, 100, 100);
        assert!(touch(a, (100, 50, 10, 10)));
        assert!(touch(a, (0, 100, 10, 10)));
        assert!(!touch(a, (100, 100, 10, 10)), "a corner");
        assert!(!touch(a, (101, 0, 10, 10)));
        assert!(!overlap(a, (100, 0, 10, 10)));
        assert!(overlap(a, (99, 99, 10, 10)));
    }
}
