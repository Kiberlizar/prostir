//! Everything there is to show of Prostir at one moment: `State` and the parts it is made
//! of (headsets, displays, encoding, sound, pairing, the arrangement of the monitors and
//! what is wrong). It is the one document `GetState` and `StateChanged` carry. Reading is
//! lenient, because the client and the service may be different versions: a field that is
//! missing takes its default, and a value of a closed set that this build does not know
//! reads as `Other`.

use serde::{Deserialize, Serialize};

use crate::{ApiError, Via, json_of};

// Only for the link in the documentation of `State::v`; the code does not use it.
#[cfg(doc)]
use crate::STATE_VERSION;

lenient!(Phase: Idle, Live, Lingering);
lenient!(ThemeMode: System, Light, Dark);
lenient!(Role: Main, Guest);
lenient!(DisplayKind: Virtual, Physical, Window);
lenient!(DisplayState: Starting, Running, Failed, Absent, Kept, Paused);
lenient!(Codec: H264, H265, Av1);
lenient!(MicState: Off, Ready, Failed);
lenient!(Counting: Unasked, Yes, No);
lenient!(SceneMode: Around, Wall, Lying);
lenient!(SceneCurve: Flat, Gentle, Strong);

/// Everything there is to show of Prostir, as one JSON object (`GetState`,
/// `StateChanged`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    /// [`STATE_VERSION`].
    pub v: u32,
    pub pc: Pc,
    /// The settings window's own look, kept with the rest of the settings.
    pub window: WindowLook,
    /// Starting with the session; `null`: this PC cannot set it from here.
    pub autostart: Option<bool>,
    /// Paired headsets, those with a session first (in the order they connected).
    pub headsets: Vec<Headset>,
    /// A headset being connected now (encryption, versions), by name.
    pub connecting: Option<String>,
    /// In the order of the rows, then the rest.
    pub displays: Vec<Display>,
    /// The desktop's primary display.
    pub primary: Option<u32>,
    pub limits: Limits,
    pub encoding: Encoding,
    pub sound: Sound,
    /// While the PC is pairing.
    pub pairing: Option<Pairing>,
    /// Headsets that asked for this PC recently, by name (from step 6.8).
    pub nearby: Vec<String>,
    /// The answer to "Count this PC among users?"; `null`: this build or this run
    /// never counts (a debug build, no `count` feature or key, `PROSTIR_NO_COUNT=1`), so
    /// there is nothing to ask.
    pub counting: Option<Counting>,
    /// What is wrong now, in the PC's language.
    pub problems: Vec<Problem>,
    /// The PC's Wi-Fi, when it reaches its network over Wi-Fi, as found when the last
    /// headset connected over the network; `null` on a cable or before.
    pub wifi: Option<Wifi>,
    /// How the main headset's monitors stand around the user, and its arrangement's
    /// settings (from a headset that shows them to the PC); `null` without one. After
    /// the headset left, the last it said, with `live` false.
    pub scene: Option<Scene>,
}

impl State {
    pub fn to_json(&self) -> String {
        json_of("the state", self)
    }

    /// Reads a state, leniently.
    pub fn from_json(text: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(text)
    }

    /// The main headset in a session now, else the first one.
    pub fn connected(&self) -> Option<(&Headset, &Session)> {
        let sessions = || {
            self.headsets
                .iter()
                .filter_map(|h| h.session.as_ref().map(|s| (h, s)))
        };
        sessions()
            .find(|(_, s)| s.main)
            .or_else(|| sessions().next())
    }

    pub fn display(&self, id: u32) -> Option<&Display> {
        self.displays.iter().find(|d| d.id == id)
    }
}

/// The PC's own Wi-Fi link.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Wifi {
    /// `wlan0`.
    pub interface: String,
    /// The card's power saving: on, it can hold back what comes for the PC by tens of
    /// milliseconds. `null` when the card does not say.
    pub power_save: Option<bool>,
    /// The channel's frequency and width in MHz; 0 when not known.
    pub freq_mhz: u32,
    pub width_mhz: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pc {
    /// The name headsets see.
    pub name: String,
    /// The PC app's version.
    pub app: String,
    /// `KDE Plasma`, `Hyprland`; empty while there are no monitors.
    pub desktop: String,
    pub phase: Phase,
    /// The PC's addresses on its networks (`192.168.1.10`; a VPN's too), as a person
    /// types one into a headset that does not find the PC by itself (from step 7.9;
    /// empty before).
    pub addresses: Vec<String>,
}

/// Where Prostir is between headsets.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    /// Waiting for a headset, without monitors.
    #[default]
    Idle,
    /// A headset is connected.
    Live,
    /// The monitors wait a while for the headset to come back.
    Lingering,
    Other,
}

/// The person's answer to "Count this PC among users?". Nothing is counted until it
/// is `Yes`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Counting {
    /// Not asked yet, or not answered: the settings window asks.
    #[default]
    Unasked,
    Yes,
    No,
    Other,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    /// As the desktop says.
    #[default]
    System,
    Light,
    Dark,
    Other,
}

impl ThemeMode {
    pub fn name(self) -> &'static str {
        match self {
            Self::System | Self::Other => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowLook {
    pub theme: ThemeMode,
    /// `ink` or `graphite`.
    pub palette: String,
    /// A language code (`uk`, `en`); `null`: the desktop's.
    pub language: Option<String>,
}

impl Default for WindowLook {
    fn default() -> Self {
        Self {
            theme: ThemeMode::System,
            palette: "ink".into(),
            language: None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Headset {
    /// Its key's fingerprint (12 hex digits): how requests and events name it.
    pub key: String,
    pub name: String,
    /// The model it says it is, while connected.
    pub model: String,
    /// Its Prostir app's version as it last connected (`0.2.0`), where known: two
    /// apps on one headset (a release and a test build) are two headsets.
    pub app: String,
    /// When it last connected or left, in Unix seconds, where known.
    pub last_seen: Option<u64>,
    /// Its role by its line in `settings.txt` (a headset without one is `main`).
    pub role: Role,
    /// Its rights: `input`, `mic`, `clipboard`, `changes`, `private`. A
    /// headset without a line in `settings.txt` has every one but `input` and
    /// `clipboard`.
    pub rights: Vec<String>,
    /// It tried to use the mouse without the input right, and the person at the PC is
    /// asked whether it may (`set_input` answers).
    pub asks_input: bool,
    /// Its session, while it is connected.
    pub session: Option<Session>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    #[default]
    Main,
    Guest,
    Other,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    pub via: Via,
    /// On the head; streaming pauses while no headset is.
    pub worn: bool,
    pub battery: Option<Battery>,
    /// The headset's profile in use, where it says: its name, or its number from 1
    /// where it has none (what `profile` takes).
    pub profile: Option<String>,
    /// The profiles saved in the headset, in its menu's order, where it says: the name
    /// each was given, empty for one called by its number ("Profile 2").
    pub profiles: Vec<String>,
    /// Whether the headset's system lets it record its microphone, where known.
    pub mic_allowed: Option<bool>,
    /// Its microphone switch is on.
    pub mic_on: bool,
    /// The main session now: its arrangement is the desktop's, commands go to it.
    pub main: bool,
    /// It takes commands at all.
    pub commands: bool,
    /// Its "No limits", where it takes commands.
    pub no_limits: Option<bool>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Battery {
    pub percent: u8,
    pub charging: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DisplayKind {
    /// A monitor made for the headset.
    #[default]
    Virtual,
    /// A display of the PC itself.
    Physical,
    /// A small output for one window (a floating panel in the headset).
    Window,
    Other,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DisplayState {
    #[default]
    Starting,
    Running,
    /// Could not start; see `failure`. It keeps its place and is tried again.
    Failed,
    /// A display of the PC that is not connected now (the lid closed, the cable out).
    Absent,
    /// A monitor of the set kept for the next headset, while there are no monitors on
    /// the desktop (no headset, or it was taken off).
    Kept,
    /// There, but sending no pictures for a while (the PC's lock screen, a UAC
    /// prompt); see `failure` for why. It comes back by itself.
    Paused,
    Other,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Mode {
    pub w: u32,
    pub h: u32,
    /// Percent: 100, 125, 150.
    pub scale: u16,
}

/// Where a display is on the PC's desktop, in logical pixels.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DeskRect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Display {
    pub id: u32,
    pub kind: DisplayKind,
    /// `Prostir-2`, or a display of the PC's label.
    pub name: String,
    /// The desktop's name for the output (`eDP-1`), while it has one.
    pub output: String,
    /// A display of the PC: the laptop's own panel.
    pub builtin: bool,
    /// A display of the PC: shown in the headset.
    pub shown: bool,
    pub mode: Mode,
    pub desk: Option<DeskRect>,
    /// A monitor just added that the headset is placing: no `desk` until it stands
    /// where the headset put it. Left out when false.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub placing: bool,
    /// A monitor in Auto: the main headset chooses its scale. Left out when false.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub auto_scale: bool,
    pub state: DisplayState,
    pub failure: Option<Problem>,
}

/// What the PC allows: for the main headset while one is connected, else what any
/// headset gets.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Limits {
    /// Sizes to offer for a new monitor, `[w, h]`.
    pub sizes: Vec<[u32; 2]>,
    /// Scales to offer, percent.
    pub scales: Vec<u16>,
    /// How many virtual monitors at once.
    pub displays_max: Option<u32>,
    /// How many displays of the PC shown at once.
    pub physical_max: Option<u32>,
    /// How many streams of every kind at once.
    pub streams_max: Option<u32>,
    /// The smallest and the largest monitor, `[w, h]`.
    pub min: Option<[u32; 2]>,
    pub max: Option<[u32; 2]>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Codec {
    #[default]
    H264,
    H265,
    Av1,
    Other,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Encoding {
    /// Mbit/s for each monitor.
    pub bitrate: u32,
    /// Mbit/s for each monitor of 2560x1440 or more now, where another: over USB while
    /// the quality is not chosen.
    pub large: Option<u32>,
    pub sharp: bool,
    /// Clearer text is not chosen: on for every monitor, and off for one whose encoder
    /// keeps dropping frames with it (`slowed` of its output).
    pub sharp_by_size: bool,
    /// As chosen.
    pub codec: Codec,
    /// On the CPU, as chosen.
    pub cpu: bool,
    /// What it encodes with now, while there are monitors.
    pub using: Option<Using>,
    /// How each display that streams now encodes, in the order of `displays`.
    pub outputs: Vec<OutputEncoding>,
}

/// How one display that streams encodes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OutputEncoding {
    pub display: u32,
    /// The encoder, for people: `VA-API`, `NVENC`, `x264`.
    pub encoder: String,
    pub codec: Codec,
    /// On the graphics card.
    pub hardware: bool,
    /// Its frames go through the CPU on their way to the encoder.
    pub copies: bool,
    /// Why it is not on the best encoder this PC has for it, in the PC's language;
    /// `null` when it is.
    pub note: Option<String>,
    /// Its encoder kept dropping frames with clearer text and went to the faster
    /// setting, until clearer text is chosen again.
    pub slowed: bool,
    /// What its encoder made over the last window of the PC's report (about 10 s,
    /// while a headset is connected); `null` before one ended.
    pub stats: Option<StreamStats>,
}

/// What one display's encoder made over a window, whoever got it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StreamStats {
    /// How long the window was, in milliseconds.
    pub window_ms: u32,
    /// Frames encoded, and of them those that only repeat the picture before (a
    /// still screen's keepalive).
    pub frames: u32,
    pub repeats: u32,
    pub bytes: u64,
    pub keyframes: u32,
    /// The largest keyframe, in bytes.
    pub keyframe_max: u32,
    /// From a frame entering the encoder's converter to leaving its parser,
    /// microseconds.
    pub encode_us_avg: u32,
    pub encode_us_max: u32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Using {
    pub codec: Codec,
    /// On the graphics card.
    pub hardware: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MicState {
    #[default]
    Off,
    Ready,
    Failed,
    Other,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sound {
    /// The PC's sound plays in the headset.
    pub to_headset: bool,
    /// The main headset's volume, while the PC's volume device follows it.
    pub volume: Option<Volume>,
    /// The microphone switch of the headset whose microphone the PC takes is on.
    pub mic_on: bool,
    /// The PC's end of it (the virtual microphone programs record from).
    pub mic: MicState,
    pub mic_failure: Option<Problem>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Volume {
    pub level: u8,
    pub muted: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pairing {
    /// Seconds until the pairing window closes, when this state was made (from step
    /// 6.8; 0 until then).
    pub seconds_left: u32,
    /// How long it was opened for; 0: no time limit.
    pub seconds_total: u32,
    /// A code made here, to type in the headset, while the PC shows one.
    pub pc_code: Option<String>,
    /// A headset showing a code and waiting for it to be typed here, by name.
    pub code_for: Option<String>,
    /// The headset pairing now, by name: its attempt has the turn (from 0.2.0).
    pub headset: Option<String>,
    /// How the last attempt ended, if one did.
    pub last: Option<PairResult>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PairResult {
    /// A new headset is trusted now.
    Paired {
        name: String,
    },
    /// The codes did not match.
    Wrong,
    Other,
}

/// Lenient: an ending this build does not know, with data or without, reads as
/// `Other`; `paired` without a name reads with an empty one.
impl<'de> Deserialize<'de> for PairResult {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(d)?;
        if value.as_str() == Some("wrong") {
            return Ok(Self::Wrong);
        }
        let name = value.get("paired").map(|p| {
            p.get("name")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
        });
        Ok(match name {
            Some(name) => Self::Paired { name: name.into() },
            None => Self::Other,
        })
    }
}

/// The arrangement's mode, as `preset` numbers it. A mode this build does not know
/// reads as `other`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SceneMode {
    /// On a circle around the user.
    #[default]
    Around,
    /// On a flat wall in front.
    Wall,
    /// The frame tilted up, for lying down.
    Lying,
    Other,
}

/// The curve of the monitors, as `curve` names it. A curve this build does not know
/// reads as `other`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SceneCurve {
    #[default]
    Flat,
    Gentle,
    Strong,
    Other,
}

/// How the headset's monitors stand around the user: what an editor shows and what
/// `place_around`, `curve`, `distance`, `preset`, `follow`, `cinema` and `lock` change.
/// Angles are in degrees (right and up above 0, in the frame of the arrangement: the
/// eye and "straight ahead" it keeps, which `recenter` and following the head move with
/// the monitors in it), lengths in metres.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Scene {
    /// The number of this arrangement: it grows with each change the headset says, and
    /// never goes back, also when the headset reconnects or another headset becomes the
    /// main one (the PC numbers each session above the one before). What `place_around`
    /// goes by (its `seen`).
    pub seq: u32,
    /// The headset is connected. `false`: the last it said before it left, kept until
    /// Prostir restarts or another headset says its own.
    pub live: bool,
    pub mode: SceneMode,
    pub curve: SceneCurve,
    /// "Follow the head".
    pub follow: bool,
    pub cinema: bool,
    /// "Locked".
    pub locked: bool,
    /// A hand moves a monitor now: more changes are coming.
    pub moving: bool,
    /// The headset shows curved monitors (`curve` does something).
    pub curves: bool,
    /// The distance of the arrangement: its circle's radius, or to the wall.
    pub distance_m: f64,
    /// How far the frame is tilted up (lying down); every angle here is in the tilted
    /// frame.
    pub tilt_deg: f64,
    /// The headset's limits of a monitor's distance and width: the ends of a slider.
    pub near_m: f64,
    pub far_m: f64,
    pub width_min_m: f64,
    pub width_max_m: f64,
    /// The monitors of this PC: its virtual monitors and the displays of it the headset
    /// shows (`displays[].id`).
    pub monitors: Vec<SceneMonitor>,
    /// The other PCs with a session to the same headset, by the headset's number for
    /// each.
    pub pcs: Vec<ScenePc>,
    /// The monitors of the other PCs. Any PC may move another's.
    pub others: Vec<OtherMonitor>,
}

/// A monitor of the arrangement.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SceneMonitor {
    pub id: u32,
    /// Where its centre is as the eye sees it, degrees: `yaw` across (right above 0,
    /// within 180), `pitch` up (within 90).
    pub yaw: f64,
    pub pitch: f64,
    /// From the eye to its centre.
    pub distance_m: f64,
    /// Its flat rectangle (a curved monitor's chord).
    pub width_m: f64,
    pub height_m: f64,
    /// How far it is turned and leaned from facing the eye, degrees (on a wall or lying
    /// down they are not 0).
    pub turn: f64,
    pub lean: f64,
    /// The radius of the curve it is drawn on; 0: flat.
    pub bend_m: f64,
    /// In a hand now: it cannot be placed.
    pub held: bool,
    /// Shown in the headset: `false` for one with no picture or one that did not fit.
    pub shown: bool,
    /// As the eye sees it: the edges of its rectangle, degrees, worked out by the PC
    /// from the numbers above.
    pub seen: Edges,
}

/// A monitor's rectangle as the eye sees it, in degrees: `left` and `right` across
/// (right above 0), `bottom` and `top` up from the eye's level.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Edges {
    pub left: f64,
    pub right: f64,
    pub bottom: f64,
    pub top: f64,
}

/// Another PC with a session to the same headset.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScenePc {
    /// The headset's number for it (not 0), the same while the headset app runs: the
    /// `pc` of `place_around` and of `others`.
    pub pc: u8,
    pub name: String,
}

/// A monitor of another PC.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OtherMonitor {
    /// Its PC, as `scene.pcs` numbers it.
    pub pc: u8,
    #[serde(flatten)]
    pub monitor: SceneMonitor,
}

// The numbers of a scene are made from whole numbers (millimetres, hundredths of a
// degree), so none is NaN: each equal to itself, as `State` needs.
impl Eq for Edges {}
impl Eq for SceneMonitor {}
impl Eq for OtherMonitor {}
impl Eq for Scene {}

/// Something wrong: its name and its text in the PC's language.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Problem {
    pub code: ApiError,
    pub text: String,
}
