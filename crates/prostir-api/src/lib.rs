//! Prostir's local API: what a program of this user on the PC can ask of the PC app
//! (`prostir ctl`, the settings window, scripts, hot keys), what it gets back, what it
//! is told when something happens, and the whole state it can show. The PC app is the
//! service; every client builds on these same types, so the two sides cannot drift.
//!
//! Everything here is JSON and nothing else: no transport (D-Bus on Linux, a named pipe
//! on Windows later), no user interface. `LOCAL-API.md` at the top of the repository
//! describes the D-Bus interface around it and the schema; the tests in `tests.rs` pin the
//! schema, so a change shows in review.
//!
//! Reading is lenient where a newer service or client may send more: unknown fields
//! are ignored, a missing field of the state takes its default, and an unknown value
//! of a closed set reads as `Other`. Requests are read strictly by the service: a
//! request it cannot read is refused (`Unsupported` for a kind it does not know,
//! `BadArgument` otherwise) rather than guessed at.

// Types and their (de)serialisation: no unsafe code at all.
#![forbid(unsafe_code)]
// No `unwrap` or `expect` outside tests (a panic is `unreachable!` or `assert!` with a
// message), and a clone of an `Arc` or `Rc` is written `Arc::clone(&x)`. Tests are
// exempt through `clippy.toml`.
#![warn(clippy::unwrap_used, clippy::expect_used, clippy::clone_on_ref_ptr)]

use serde::{Deserialize, Serialize};

/// `value` as JSON text. These types are plain data (structs, enums and lists with
/// text keys), which `serde_json` always writes; one that could not be would be a type
/// added here with a map key that is not text.
fn json_of<T: Serialize>(what: &str, value: &T) -> String {
    match serde_json::to_string(value) {
        Ok(text) => text,
        Err(why) => unreachable!("{what} always serializes: {why}"),
    }
}

/// Reads an enum of names leniently: a name this build does not know, or a value
/// that is no name at all, reads as `Other` (what a newer side may send). The names
/// are those `Serialize` writes.
macro_rules! lenient {
    ($ty:ident: $($var:ident),+) => {
        impl<'de> Deserialize<'de> for $ty {
            fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                let value = serde_json::Value::deserialize(d)?;
                Ok([$($ty::$var),+]
                    .into_iter()
                    .find(|v| serde_json::to_value(v).ok().as_ref() == Some(&value))
                    .unwrap_or($ty::Other))
            }
        }
    };
}

lenient!(Via: Wifi, Usb);

/// The service's name on the session bus.
pub const BUS_NAME: &str = "io.github.prostir_app.Prostir";
/// Its object.
pub const OBJECT_PATH: &str = "/io/github/prostir_app/Prostir";
/// Its interface. An incompatible change gets `Prostir2` next to it.
pub const INTERFACE: &str = "io.github.prostir_app.Prostir1";
/// Prefix of the service's D-Bus errors: `<prefix>NotConnected` and so on.
pub const ERROR_PREFIX: &str = "io.github.prostir_app.Prostir1.Error.";
/// The settings window's name on the bus (one window per user).
pub const SETTINGS_NAME: &str = "io.github.prostir_app.Prostir.Settings";

/// How long the service waits for the headset to answer a command.
pub const COMMAND_SECONDS: u64 = 30;
/// How long a client waits for a reply: a little more than a command takes.
pub const CALL_SECONDS: u64 = 35;
/// `StateChanged` goes out at most this many times a second.
pub const STATES_PER_SECOND: u32 = 10;

/// The version of [`State`] (its `v`): a change that older clients would misread gets
/// a new number. New fields do not.
pub const STATE_VERSION: u32 = 1;

mod error;
mod request;
mod state;

pub use error::{ApiError, Failure, Reason};
pub use request::{CodecChoice, REQUESTS, Request};
pub use state::{
    Battery, Codec, Counting, DeskRect, Display, DisplayKind, DisplayState, Edges, Encoding,
    Headset, Limits, MicState, Mode, OtherMonitor, OutputEncoding, PairResult, Pairing, Pc, Phase,
    Problem, Role, Scene, SceneCurve, SceneMode, SceneMonitor, ScenePc, Session, Sound, State,
    StreamStats, ThemeMode, Using, Volume, Wifi, WindowLook,
};

/// What a request gave, as one JSON object: `{"revision": 7}`,
/// `{"id": 103, "revision": 8}` (a display made), `{"seconds_left": 180, "revision":
/// 9}` (pairing open), `{"path": "/home/me/Pictures/Prostir/1.png", "whole": false,
/// "revision": 9}` (a screenshot). `revision` is that of the state that already has
/// the change.
///
/// On D-Bus a failure is a D-Bus error instead (its name and text); a transport
/// without errors of its own (the named pipe) puts `error` and `text` here.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Answer {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seconds_left: Option<u32>,
    /// The file a screenshot was saved to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The screenshot shows the whole desktop, not only the display asked for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub whole: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<ApiError>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    pub revision: u32,
}

impl Answer {
    pub fn to_json(&self) -> String {
        json_of("an answer", self)
    }

    /// The failure it carries, if it is one.
    pub fn failure(&self) -> Option<Failure> {
        self.error
            .map(|e| Failure::new(e, self.text.clone().unwrap_or_default()))
    }
}

/// How a headset is connected.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Via {
    #[default]
    Wifi,
    Usb,
    Other,
}

impl Via {
    pub fn name(self) -> &'static str {
        match self {
            Self::Wifi => "wifi",
            Self::Usb => "usb",
            Self::Other => "other",
        }
    }
}

/// What happened to a headset (each is a D-Bus signal too). `headset` is its `key`
/// (as in [`Headset::key`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    HeadsetConnected {
        headset: String,
        name: String,
        via: Via,
    },
    HeadsetDisconnected {
        headset: String,
        reason: Reason,
    },
    HeadsetWorn {
        headset: String,
        worn: bool,
    },
    /// An event this build does not know (from a newer Prostir).
    #[serde(other)]
    Other,
}

#[cfg(test)]
mod tests;
