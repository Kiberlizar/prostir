//! What went wrong and why a session ended: `ApiError`, the name a failure goes by in the
//! JSON and in the D-Bus error; `Failure`, that name with a text for a person; and
//! `Reason`, why a headset's session ended. Names read leniently, so one from a newer
//! Prostir becomes `Other` and does not fail the whole message it came in.

use serde::{Deserialize, Serialize};

lenient!(ApiError: Unsupported, NotAllowed, UnknownDisplay, Limit, BadSize, LastDisplay, NoWindow, Desktop, Encoder, Capture, Locked, SecureDesktop, Sound, NotOnDisplays, NoSuchProfile, Busy, Stale, BadArgument, NotConnected, TimedOut, Disconnected);
lenient!(Reason: Quit, TakenOff, Silence, Forgotten);

/// What went wrong, by name: the D-Bus error is `ERROR_PREFIX` and the name. The
/// first ones are the headset protocol's codes; `NotConnected`, `TimedOut` and
/// `Disconnected` are the local API's own.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub enum ApiError {
    Unsupported,
    NotAllowed,
    UnknownDisplay,
    Limit,
    BadSize,
    LastDisplay,
    NoWindow,
    Desktop,
    Encoder,
    Capture,
    /// The PC's screen is locked.
    Locked,
    /// The PC shows a prompt on a secure desktop (a UAC prompt), which is not streamed.
    SecureDesktop,
    Sound,
    NotOnDisplays,
    NoSuchProfile,
    /// Not now: the monitor is in a hand in the headset, or cinema mode is on.
    Busy,
    /// The monitor was moved in the headset after the arrangement the request went by.
    Stale,
    BadArgument,
    /// No headset is connected for a command for the headset.
    NotConnected,
    /// The headset did not answer within `COMMAND_SECONDS`.
    TimedOut,
    /// The headset left before it answered.
    Disconnected,
    /// Anything else, and any name a newer Prostir sends that this one does not know.
    #[default]
    Other,
}

impl ApiError {
    /// Every one of them.
    pub const ALL: [Self; 22] = [
        Self::Unsupported,
        Self::NotAllowed,
        Self::UnknownDisplay,
        Self::Limit,
        Self::BadSize,
        Self::LastDisplay,
        Self::NoWindow,
        Self::Desktop,
        Self::Encoder,
        Self::Capture,
        Self::Locked,
        Self::SecureDesktop,
        Self::Sound,
        Self::NotOnDisplays,
        Self::NoSuchProfile,
        Self::Busy,
        Self::Stale,
        Self::BadArgument,
        Self::NotConnected,
        Self::TimedOut,
        Self::Disconnected,
        Self::Other,
    ];

    /// The name, as in the JSON and the D-Bus error.
    pub fn name(self) -> &'static str {
        match self {
            Self::Unsupported => "Unsupported",
            Self::NotAllowed => "NotAllowed",
            Self::UnknownDisplay => "UnknownDisplay",
            Self::Limit => "Limit",
            Self::BadSize => "BadSize",
            Self::LastDisplay => "LastDisplay",
            Self::NoWindow => "NoWindow",
            Self::Desktop => "Desktop",
            Self::Encoder => "Encoder",
            Self::Capture => "Capture",
            Self::Locked => "Locked",
            Self::SecureDesktop => "SecureDesktop",
            Self::Sound => "Sound",
            Self::NotOnDisplays => "NotOnDisplays",
            Self::NoSuchProfile => "NoSuchProfile",
            Self::Busy => "Busy",
            Self::Stale => "Stale",
            Self::BadArgument => "BadArgument",
            Self::NotConnected => "NotConnected",
            Self::TimedOut => "TimedOut",
            Self::Disconnected => "Disconnected",
            Self::Other => "Other",
        }
    }

    /// The error of `name`; `Other` for one this build does not know.
    pub fn from_name(name: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|e| e.name() == name)
            .unwrap_or(Self::Other)
    }
}

/// A failure: its name and a text in the PC's language, for people.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub error: ApiError,
    pub text: String,
}

impl Failure {
    pub fn new(error: ApiError, text: impl Into<String>) -> Self {
        Self {
            error,
            text: text.into(),
        }
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.text.is_empty() {
            f.write_str(self.error.name())
        } else {
            write!(f, "{}: {}", self.error.name(), self.text)
        }
    }
}

impl std::error::Error for Failure {}

/// Why a headset's session ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Reason {
    /// The headset app or the PC app quit.
    Quit,
    TakenOff,
    /// Nothing came from it for 5 s.
    Silence,
    Forgotten,
    Other,
}

impl Reason {
    pub fn name(self) -> &'static str {
        match self {
            Self::Quit => "quit",
            Self::TakenOff => "taken-off",
            Self::Silence => "silence",
            Self::Forgotten => "forgotten",
            Self::Other => "other",
        }
    }

    pub fn from_name(name: &str) -> Self {
        [Self::Quit, Self::TakenOff, Self::Silence, Self::Forgotten]
            .into_iter()
            .find(|r| r.name() == name)
            .unwrap_or(Self::Other)
    }
}
