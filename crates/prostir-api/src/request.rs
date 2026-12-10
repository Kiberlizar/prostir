//! What a client can ask of Prostir: every `Request` and its name on the wire
//! (`REQUESTS`), and the codec choice that one of them carries. Requests are the part of
//! the API that grows with almost every feature, so they live apart from the state and
//! the errors. Unlike the state, a request is read strictly: one the service cannot read
//! is refused rather than guessed at.

use serde::{Deserialize, Serialize};

use crate::{ApiError, Counting, Failure, SceneCurve, ThemeMode, json_of};

/// Anything one can ask of Prostir. On the wire `{"request": "recenter"}`,
/// `{"request": "add_monitor", "w": 2560, "h": 1440, "scale": 125}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "request", rename_all = "snake_case")]
pub enum Request {
    // Commands for the headset: answered once the main headset answers, within
    // `COMMAND_SECONDS`.
    Recenter,
    LineUp,
    ShowMouse,
    ResetArrangement,
    /// Switch to a profile saved in the headset: its name, or its number from 1 as
    /// the headset's menu lists them.
    Profile {
        name: String,
    },
    /// Gives profile `profile` (its name or number) the name `name`; an empty one
    /// gives it back the headset menu's own ("Profile 2").
    RenameProfile {
        profile: String,
        name: String,
    },
    Cinema {
        on: bool,
    },
    Focus {
        on: bool,
    },
    Follow {
        on: bool,
    },
    NoLimits {
        on: bool,
    },
    /// "Locked": the monitors stay where they are, no hand in the headset takes one.
    Lock {
        on: bool,
    },
    Preset {
        preset: u8,
    },
    /// Puts a monitor of the headset's arrangement where the editor asks: monitor `id`
    /// of this PC (`pc` 0) or of another PC (`pc` as `scene.pcs` numbers it), its centre
    /// at `yaw` degrees across (right above 0, within 180) and `pitch` degrees up
    /// (within 90), as `scene.monitors` says them (both or neither), its `distance_m`
    /// from the eye, its `width_m` (with no width it keeps the size it looks and grows
    /// with the distance; with no distance the distance is kept); at least one of the
    /// angles, the distance and the width. `seen` is the `scene.seq` the client went by
    /// (`Stale` when the monitor was moved in the headset after it, or when it is a
    /// number of an earlier session of the headset); left out, the newest the PC has.
    /// The headset puts it as a hand would
    /// (its limits, never inside another monitor, sticking to a neighbour): where it
    /// ended up is in `scene`, which is shown before the answer.
    PlaceAround {
        #[serde(default)]
        pc: u8,
        id: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seen: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        yaw: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pitch: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        distance_m: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        width_m: Option<f64>,
    },
    /// The curve of the monitors in the headset: `flat`, `gentle` or `strong`.
    Curve {
        curve: SceneCurve,
    },
    /// The distance of the whole arrangement, in metres: everything grows or shrinks
    /// about the eye and looks the same; the headset cuts the change short where a
    /// monitor would leave its limits; `distance_m` is within `scene.near_m` and
    /// `far_m` (`BadArgument` otherwise).
    Distance {
        distance_m: f64,
    },
    // The PC's own state: answered in the same pass that changed it, after the
    // `StateChanged` that shows the change.
    /// A virtual monitor of `w`x`h` pixels at `scale` percent: answers its `id` at
    /// once, and the display stands `starting` in the state until it runs.
    AddMonitor {
        w: u32,
        h: u32,
        #[serde(default = "full_scale")]
        scale: u16,
    },
    RemoveMonitor {
        id: u32,
    },
    /// Tries a failed display again now.
    RetryMonitor {
        id: u32,
    },
    /// A display of the PC shown in the headset or not.
    ShowPhysical {
        id: u32,
        shown: bool,
    },
    /// Another scale for a monitor, percent: in place where the desktop does that,
    /// else made anew at it, same id. It takes the monitor out of Auto.
    SetScale {
        id: u32,
        scale: u16,
    },
    /// Auto on or off for a monitor: its scale chosen by the main headset from how
    /// large it shows the monitor (`auto_scale` of the display).
    SetScaleAuto {
        id: u32,
        on: bool,
    },
    SetPrimary {
        id: u32,
    },
    /// Moves a display on the desktop to about `x`, `y` (its top-left corner, logical
    /// pixels); the desktop's arrangement lines it up. While the monitors are on the
    /// desktop; the main headset's next arrangement replaces it.
    Place {
        id: u32,
        x: i32,
        y: i32,
    },
    /// A picture of a virtual monitor or a window panel, saved as a PNG in the
    /// Pictures folder as the headset's screenshots are: answers its `path` (and
    /// `whole` where the desktop could only take all of it), once the desktop took it.
    /// `no_pairing_code`: `NotAllowed` while a pairing code made on the PC is still good
    /// (shown, or made less than 5 minutes ago), also if one came while the desktop took
    /// the picture, which is then deleted: a picture of the desktop may show the code.
    /// `prostir mcp` always asks so; `ctl` does not.
    Screenshot {
        id: u32,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        no_pairing_code: bool,
    },
    /// Mbit/s for each monitor, 5 to 100.
    SetQuality {
        mbit: u32,
    },
    /// The slower preset that keeps small text clearer.
    SetSharp {
        on: bool,
    },
    SetCodec {
        codec: CodecChoice,
        /// Encode on the CPU even where the graphics card could.
        #[serde(default)]
        cpu: bool,
    },
    /// The PC's sound plays in the headset (`true`) or on the PC.
    SoundToHeadset {
        on: bool,
    },
    /// The main headset's volume (0 to 100, unmuted), while the PC shares it
    /// (`sound.volume` is not null); `Unsupported` otherwise, `BadArgument` above 100.
    Volume {
        level: u8,
    },
    /// The headset microphone's switch (`Unsupported`: it is the headset user's,
    /// changed only in the headset).
    SetMic {
        on: bool,
    },
    /// The answer to "Count this PC among users?": `yes`, `no`, or `unasked` to put
    /// the question back.
    SetCounting {
        counting: Counting,
    },
    /// Start Prostir with the session.
    Autostart {
        on: bool,
    },
    /// The settings window's look, kept in `settings.txt`.
    WindowLook {
        theme: ThemeMode,
        palette: String,
        #[serde(default)]
        language: Option<String>,
    },
    /// Lets a new headset pair for a while: answers `seconds_left` (from step 6.8;
    /// until then `Unsupported`).
    PairNewHeadset,
    StopPairing,
    /// Stops the attempt of the headset pairing now (`pairing.headset`), closing its
    /// connection; the pairing window stays open for another headset.
    StopPairingAttempt,
    /// The code a headset shows, typed on the PC (from step 6.8).
    PairingCode {
        code: String,
    },
    /// Forgets one paired headset, by its `key` (fingerprint), its whole key or its
    /// name; its session ends.
    ForgetHeadset {
        headset: String,
    },
    ForgetAll,
    /// Gives a paired headset the input right (the mouse and keyboard from the
    /// headset) or takes it, by its `key`, its whole key or its name: kept in
    /// `settings.txt`, and its session has it at once. Off answers the question
    /// `asks_input` shows as "not now".
    SetInput {
        headset: String,
        on: bool,
    },
    /// Opens the settings window.
    ShowSettings,
    Quit,
}

fn full_scale() -> u16 {
    100
}

/// Every request there is, by its name on the wire: tells a request of another
/// version from a mistyped one.
pub const REQUESTS: &[&str] = &[
    "recenter",
    "line_up",
    "show_mouse",
    "reset_arrangement",
    "profile",
    "rename_profile",
    "cinema",
    "focus",
    "follow",
    "no_limits",
    "lock",
    "preset",
    "place_around",
    "curve",
    "distance",
    "add_monitor",
    "remove_monitor",
    "retry_monitor",
    "show_physical",
    "set_scale",
    "set_scale_auto",
    "set_primary",
    "place",
    "screenshot",
    "set_quality",
    "set_sharp",
    "set_codec",
    "sound_to_headset",
    "volume",
    "set_mic",
    "set_counting",
    "autostart",
    "window_look",
    "pair_new_headset",
    "stop_pairing",
    "stop_pairing_attempt",
    "pairing_code",
    "forget_headset",
    "forget_all",
    "set_input",
    "show_settings",
    "quit",
];

impl Request {
    /// Reads a request; what is wrong with it otherwise.
    pub fn from_json(text: &str) -> Result<Self, Failure> {
        let value: serde_json::Value = serde_json::from_str(text)
            .map_err(|e| Failure::new(ApiError::BadArgument, format!("not JSON: {e}")))?;
        let known = value
            .get("request")
            .and_then(serde_json::Value::as_str)
            .map(|d| REQUESTS.contains(&d));
        let request = serde_json::from_value(value).map_err(|e| match known {
            Some(false) => Failure::new(ApiError::Unsupported, e.to_string()),
            _ => Failure::new(ApiError::BadArgument, e.to_string()),
        })?;
        // The state reads an answer it does not know leniently; a request may not.
        if let Self::SetCounting {
            counting: Counting::Other,
        } = request
        {
            return Err(Failure::new(
                ApiError::BadArgument,
                "counting: expected yes, no or unasked",
            ));
        }
        if let Self::Curve {
            curve: SceneCurve::Other,
        } = request
        {
            return Err(Failure::new(
                ApiError::BadArgument,
                "curve: expected flat, gentle or strong",
            ));
        }
        Ok(request)
    }

    pub fn to_json(&self) -> String {
        json_of("a request", self)
    }

    /// Whether this is a command for the headset (answered by the headset).
    pub fn for_headset(&self) -> bool {
        matches!(
            self,
            Self::Recenter
                | Self::LineUp
                | Self::ShowMouse
                | Self::ResetArrangement
                | Self::Profile { .. }
                | Self::RenameProfile { .. }
                | Self::Cinema { .. }
                | Self::Focus { .. }
                | Self::Follow { .. }
                | Self::NoLimits { .. }
                | Self::Lock { .. }
                | Self::Preset { .. }
                | Self::PlaceAround { .. }
                | Self::Curve { .. }
                | Self::Distance { .. }
        )
    }
}

/// The codec asked for: `auto` lets the PC pick (H.265 where the headset and the PC
/// can, else H.264).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CodecChoice {
    H264,
    H265,
    Auto,
}
