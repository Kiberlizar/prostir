//! Prostir's local API: what a program of this user on the PC can ask of the PC app
//! (`prostir ctl`, the settings window, scripts, hot keys), what it gets back, what it
//! is told when something happens, and the whole state it can show. The PC app is the
//! service; every client builds on these same types, so the two sides cannot drift.
//!
//! Everything here is JSON and nothing else: no transport (D-Bus on Linux, a named pipe
//! on Windows later), no user interface. `LOCAL-API.md` at the top of the repository
//! describes the D-Bus interface around it and the schema; the tests below pin the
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
mod tests {
    use super::*;

    fn every_request() -> Vec<Request> {
        vec![
            Request::Recenter,
            Request::LineUp,
            Request::ShowMouse,
            Request::ResetArrangement,
            Request::Profile {
                name: "Робота".into(),
            },
            Request::RenameProfile {
                profile: "2".into(),
                name: "Ігри".into(),
            },
            Request::Cinema { on: true },
            Request::Focus { on: false },
            Request::Follow { on: true },
            Request::NoLimits { on: true },
            Request::Lock { on: true },
            Request::Preset { preset: 3 },
            Request::PlaceAround {
                pc: 1,
                id: 103,
                seen: Some(7),
                yaw: Some(-15.5),
                pitch: Some(2.0),
                distance_m: Some(1.4),
                width_m: Some(1.25),
            },
            Request::Curve {
                curve: SceneCurve::Gentle,
            },
            Request::Distance { distance_m: 1.6 },
            Request::AddMonitor {
                w: 2560,
                h: 1440,
                scale: 125,
            },
            Request::RemoveMonitor { id: 103 },
            Request::RetryMonitor { id: 103 },
            Request::ShowPhysical {
                id: 104,
                shown: true,
            },
            Request::SetScale {
                id: 103,
                scale: 150,
            },
            Request::SetScaleAuto { id: 103, on: true },
            Request::SetPrimary { id: 103 },
            Request::Place {
                id: 103,
                x: -1920,
                y: 0,
            },
            Request::Screenshot {
                id: 103,
                no_pairing_code: false,
            },
            Request::SetQuality { mbit: 30 },
            Request::SetSharp { on: true },
            Request::SetCodec {
                codec: CodecChoice::H265,
                cpu: false,
            },
            Request::SoundToHeadset { on: false },
            Request::Volume { level: 40 },
            Request::SetMic { on: true },
            Request::SetCounting {
                counting: Counting::No,
            },
            Request::Autostart { on: true },
            Request::WindowLook {
                theme: ThemeMode::Dark,
                palette: "graphite".into(),
                language: Some("uk".into()),
            },
            Request::PairNewHeadset,
            Request::StopPairing,
            Request::StopPairingAttempt,
            Request::PairingCode {
                code: "123456".into(),
            },
            Request::ForgetHeadset {
                headset: "a1b2c3d4e5f6".into(),
            },
            Request::ForgetAll,
            Request::SetInput {
                headset: "Quest 3".into(),
                on: true,
            },
            Request::ShowSettings,
            Request::Quit,
        ]
    }

    /// Every request reads back as itself, under the name [`REQUESTS`] gives it.
    #[test]
    fn requests_round_trip() {
        let all = every_request();
        assert_eq!(all.len(), REQUESTS.len());
        for (request, name) in all.iter().zip(REQUESTS) {
            let json = request.to_json();
            let value: serde_json::Value = serde_json::from_str(&json).unwrap();
            assert_eq!(value["request"], *name, "{json}");
            assert_eq!(&Request::from_json(&json).unwrap(), request, "{json}");
        }
        assert_eq!(
            Request::AddMonitor {
                w: 1920,
                h: 1080,
                scale: 125
            }
            .to_json(),
            r#"{"request":"add_monitor","w":1920,"h":1080,"scale":125}"#
        );
        // What is left out of a placement stays out of its JSON.
        assert_eq!(
            Request::PlaceAround {
                pc: 0,
                id: 103,
                seen: None,
                yaw: Some(-15.5),
                pitch: Some(2.0),
                distance_m: None,
                width_m: None,
            }
            .to_json(),
            r#"{"request":"place_around","pc":0,"id":103,"yaw":-15.5,"pitch":2.0}"#
        );
        assert_eq!(
            Request::Curve {
                curve: SceneCurve::Strong
            }
            .to_json(),
            r#"{"request":"curve","curve":"strong"}"#
        );
        assert_eq!(
            Request::Distance { distance_m: 1.6 }.to_json(),
            r#"{"request":"distance","distance_m":1.6}"#
        );
        // A screenshot is as it was unless it asks to stay clear of a pairing code.
        let shot = |no_pairing_code| Request::Screenshot {
            id: 103,
            no_pairing_code,
        };
        assert_eq!(
            shot(false).to_json(),
            r#"{"request":"screenshot","id":103}"#
        );
        assert_eq!(
            shot(true).to_json(),
            r#"{"request":"screenshot","id":103,"no_pairing_code":true}"#
        );
        assert_eq!(
            Request::from_json(r#"{"request":"screenshot","id":103}"#).unwrap(),
            shot(false)
        );
        assert_eq!(
            Request::from_json(r#"{"request":"screenshot","id":103,"no_pairing_code":true}"#)
                .unwrap(),
            shot(true)
        );
    }

    /// The JSON as clients write it: fields with a default may be left out, unknown
    /// fields are let be, and what is wrong says why.
    #[test]
    fn requests_as_written() {
        let read = Request::from_json;
        assert_eq!(
            read(r#"{"request":"add_monitor","w":1920,"h":1080}"#).unwrap(),
            Request::AddMonitor {
                w: 1920,
                h: 1080,
                scale: 100
            }
        );
        assert_eq!(
            read(r#"{"request":"set_codec","codec":"auto","later":1}"#).unwrap(),
            Request::SetCodec {
                codec: CodecChoice::Auto,
                cpu: false
            }
        );
        let error = |s: &str| read(s).unwrap_err().error;
        assert_eq!(error(r#"{"request":"fly"}"#), ApiError::Unsupported);
        assert_eq!(error(r#"{"request":"cinema"}"#), ApiError::BadArgument);
        assert_eq!(
            error(r#"{"request":"preset","preset":300}"#),
            ApiError::BadArgument
        );
        assert_eq!(error("recenter"), ApiError::BadArgument);
        assert_eq!(error("{}"), ApiError::BadArgument);
        // A placement needs only its monitor; the rest may be left out, whole numbers
        // are numbers.
        assert_eq!(
            read(r#"{"request":"place_around","id":3,"yaw":10,"pitch":-5,"later":1}"#).unwrap(),
            Request::PlaceAround {
                pc: 0,
                id: 3,
                seen: None,
                yaw: Some(10.0),
                pitch: Some(-5.0),
                distance_m: None,
                width_m: None,
            }
        );
        assert_eq!(
            error(r#"{"request":"place_around","yaw":10}"#),
            ApiError::BadArgument
        );
        assert_eq!(
            error(r#"{"request":"place_around","id":3,"yaw":"left"}"#),
            ApiError::BadArgument
        );
        // A curve is one of three names.
        assert_eq!(
            read(r#"{"request":"curve","curve":"flat"}"#).unwrap(),
            Request::Curve {
                curve: SceneCurve::Flat
            }
        );
        assert_eq!(
            error(r#"{"request":"curve","curve":"wavy"}"#),
            ApiError::BadArgument
        );
        assert_eq!(error(r#"{"request":"curve"}"#), ApiError::BadArgument);
        assert_eq!(error(r#"{"request":"distance"}"#), ApiError::BadArgument);
        assert!(
            Request::Curve {
                curve: SceneCurve::Flat
            }
            .for_headset()
        );
        // The answer about counting is one of three, and never left out.
        assert_eq!(
            read(r#"{"request":"set_counting","counting":"yes"}"#).unwrap(),
            Request::SetCounting {
                counting: Counting::Yes
            }
        );
        assert_eq!(
            error(r#"{"request":"set_counting","counting":"maybe"}"#),
            ApiError::BadArgument
        );
        assert_eq!(
            error(r#"{"request":"set_counting"}"#),
            ApiError::BadArgument
        );
        assert_eq!(
            error(r#"{"request":"set_counting","on":true}"#),
            ApiError::BadArgument
        );
        assert!(Request::Recenter.for_headset());
        assert!(!Request::Quit.for_headset());
    }

    /// Answers and events as clients read them.
    #[test]
    fn answers_and_events_on_the_wire() {
        let done = Answer {
            revision: 3,
            ..Answer::default()
        };
        assert_eq!(done.to_json(), r#"{"revision":3}"#);
        let added = Answer {
            id: Some(105),
            revision: 4,
            ..Answer::default()
        };
        assert_eq!(added.to_json(), r#"{"id":105,"revision":4}"#);
        let saved = Answer {
            path: Some("/home/me/Pictures/Prostir/1.png".into()),
            whole: Some(false),
            revision: 5,
            ..Answer::default()
        };
        assert_eq!(
            saved.to_json(),
            r#"{"path":"/home/me/Pictures/Prostir/1.png","whole":false,"revision":5}"#
        );
        let failed = Answer {
            error: Some(ApiError::NotConnected),
            text: Some("No headset".into()),
            revision: 4,
            ..Answer::default()
        };
        let json = failed.to_json();
        assert_eq!(
            json,
            r#"{"error":"NotConnected","text":"No headset","revision":4}"#
        );
        let back: Answer = serde_json::from_str(&json).unwrap();
        assert_eq!(
            back.failure(),
            Some(Failure::new(ApiError::NotConnected, "No headset"))
        );
        let newer: Answer = serde_json::from_str(r#"{"error":"Later","more":[1]}"#).unwrap();
        assert_eq!(newer.error, Some(ApiError::Other));
        let gone = Event::HeadsetDisconnected {
            headset: "a1b2c3d4e5f6".into(),
            reason: Reason::TakenOff,
        };
        assert_eq!(
            serde_json::to_string(&gone).unwrap(),
            r#"{"event":"headset_disconnected","headset":"a1b2c3d4e5f6","reason":"taken-off"}"#
        );
        for e in ApiError::ALL {
            assert_eq!(serde_json::to_value(e).unwrap(), e.name());
            assert_eq!(ApiError::from_name(e.name()), e);
        }
        assert_eq!(Reason::from_name("taken-off"), Reason::TakenOff);
    }

    fn sample() -> State {
        State {
            v: STATE_VERSION,
            pc: Pc {
                name: "desk".into(),
                app: "0.2.0".into(),
                desktop: "KDE Plasma".into(),
                phase: Phase::Live,
                addresses: vec!["192.168.1.10".into()],
            },
            window: WindowLook::default(),
            autostart: Some(true),
            headsets: vec![Headset {
                key: "a1b2c3d4e5f6".into(),
                name: "Quest 3".into(),
                model: "Quest 3".into(),
                app: "0.2.0".into(),
                last_seen: Some(1_795_000_000),
                role: Role::Main,
                rights: vec!["input".into(), "mic".into()],
                asks_input: false,
                session: Some(Session {
                    via: Via::Wifi,
                    worn: true,
                    battery: Some(Battery {
                        percent: 80,
                        charging: false,
                    }),
                    profile: Some("Робота".into()),
                    profiles: vec![String::new(), "Робота".into()],
                    mic_allowed: Some(true),
                    mic_on: false,
                    main: true,
                    commands: true,
                    no_limits: Some(false),
                }),
            }],
            connecting: None,
            displays: vec![Display {
                id: 103,
                kind: DisplayKind::Virtual,
                name: "Prostir-1".into(),
                output: "Virtual-Prostir-1".into(),
                builtin: false,
                shown: true,
                mode: Mode {
                    w: 2560,
                    h: 1440,
                    scale: 125,
                },
                desk: Some(DeskRect {
                    x: 0,
                    y: 0,
                    w: 2048,
                    h: 1152,
                }),
                placing: false,
                auto_scale: true,
                state: DisplayState::Failed,
                failure: Some(Problem {
                    code: ApiError::Desktop,
                    text: "KScreen".into(),
                }),
            }],
            primary: Some(103),
            limits: Limits {
                sizes: vec![[1920, 1080]],
                scales: vec![100, 125],
                displays_max: Some(6),
                physical_max: Some(2),
                streams_max: Some(8),
                min: Some([640, 360]),
                max: Some([3840, 2160]),
            },
            encoding: Encoding {
                bitrate: 30,
                large: Some(60),
                sharp: false,
                sharp_by_size: false,
                codec: Codec::H265,
                cpu: false,
                using: Some(Using {
                    codec: Codec::H264,
                    hardware: true,
                }),
                outputs: vec![OutputEncoding {
                    display: 103,
                    encoder: "x264".into(),
                    codec: Codec::H264,
                    hardware: false,
                    copies: true,
                    note: Some("y".into()),
                    slowed: true,
                    stats: Some(StreamStats {
                        window_ms: 10_000,
                        frames: 600,
                        repeats: 5,
                        bytes: 30_000_000,
                        keyframes: 1,
                        keyframe_max: 750_000,
                        encode_us_avg: 4300,
                        encode_us_max: 9100,
                    }),
                }],
            },
            sound: Sound {
                to_headset: true,
                volume: Some(Volume {
                    level: 40,
                    muted: false,
                }),
                mic_on: false,
                mic: MicState::Off,
                mic_failure: None,
            },
            pairing: None,
            nearby: Vec::new(),
            counting: Some(Counting::Unasked),
            problems: vec![Problem {
                code: ApiError::Sound,
                text: "x".into(),
            }],
            wifi: Some(Wifi {
                interface: "wlan0".into(),
                power_save: Some(true),
                freq_mhz: 5180,
                width_mhz: 80,
            }),
            scene: None,
        }
    }

    /// The state as clients read it: a change of the format shows here in review.
    #[test]
    fn state_on_the_wire() {
        let state = sample();
        let json = state.to_json();
        let expected = concat!(
            r#"{"v":1,"pc":{"name":"desk","app":"0.2.0","desktop":"KDE Plasma","phase":"live","addresses":["192.168.1.10"]},"#,
            r#""window":{"theme":"system","palette":"ink","language":null},"autostart":true,"#,
            r#""headsets":[{"key":"a1b2c3d4e5f6","name":"Quest 3","model":"Quest 3","#,
            r#""app":"0.2.0","last_seen":1795000000,"role":"main","rights":["input","mic"],"#,
            r#""asks_input":false,"#,
            r#""session":{"via":"wifi","worn":true,"battery":{"percent":80,"charging":false},"#,
            r#""profile":"Робота","profiles":["","Робота"],"mic_allowed":true,"mic_on":false,"#,
            r#""main":true,"commands":true,"#,
            r#""no_limits":false}}],"connecting":null,"#,
            r#""displays":[{"id":103,"kind":"virtual","name":"Prostir-1","#,
            r#""output":"Virtual-Prostir-1","builtin":false,"shown":true,"#,
            r#""mode":{"w":2560,"h":1440,"scale":125},"desk":{"x":0,"y":0,"w":2048,"h":1152},"#,
            r#""auto_scale":true,"state":"failed","failure":{"code":"Desktop","text":"KScreen"}}],"primary":103,"#,
            r#""limits":{"sizes":[[1920,1080]],"scales":[100,125],"displays_max":6,"#,
            r#""physical_max":2,"streams_max":8,"min":[640,360],"max":[3840,2160]},"#,
            r#""encoding":{"bitrate":30,"large":60,"sharp":false,"sharp_by_size":false,"#,
            r#""codec":"h265","#,
            r#""cpu":false,"#,
            r#""using":{"codec":"h264","hardware":true},"outputs":[{"display":103,"#,
            r#""encoder":"x264","codec":"h264","hardware":false,"copies":true,"note":"y","slowed":true,"#,
            r#""stats":{"window_ms":10000,"frames":600,"repeats":5,"bytes":30000000,"#,
            r#""keyframes":1,"keyframe_max":750000,"encode_us_avg":4300,"#,
            r#""encode_us_max":9100}}]},"#,
            r#""sound":{"to_headset":true,"volume":{"level":40,"muted":false},"mic_on":false,"#,
            r#""mic":"off","mic_failure":null},"pairing":null,"nearby":[],"counting":"unasked","#,
            r#""problems":[{"code":"Sound","text":"x"}],"#,
            r#""wifi":{"interface":"wlan0","power_save":true,"freq_mhz":5180,"width_mhz":80},"#,
            r#""scene":null}"#,
        );
        assert_eq!(json, expected);
        assert_eq!(State::from_json(&json).unwrap(), state);
    }

    /// A newer service's state still reads: unknown fields and values, missing ones.
    #[test]
    fn a_state_reads_leniently() {
        let s = State::from_json(
            r#"{"v":2,"future":{"x":1},"headsets":[{"name":"Quest 3",
                "session":{"via":"bluetooth","worn":true}}],
                "displays":[{"id":3,"kind":"hologram","state":"failed",
                "failure":{"code":"Later","text":"No."}}],
                "pairing":{"seconds_left":100,"last":{"paired":{"name":"Quest 3S"}}}}"#,
        )
        .unwrap();
        let (h, session) = s.connected().unwrap();
        assert_eq!(h.name, "Quest 3");
        assert_eq!(session.via, Via::Other);
        assert_eq!(s.displays[0].kind, DisplayKind::Other);
        assert_eq!(s.displays[0].state, DisplayState::Failed);
        assert_eq!(
            s.displays[0].failure.as_ref().unwrap().code,
            ApiError::Other
        );
        assert_eq!(s.window, WindowLook::default());
        // Without the answer about counting: nothing to ask.
        assert_eq!(s.counting, None);
        assert_eq!(
            s.pairing.unwrap().last,
            Some(PairResult::Paired {
                name: "Quest 3S".into()
            })
        );
        assert!(State::from_json("[1").is_err());
    }

    /// Every closed set reads what a newer side may send: an unknown name, a name
    /// with data, a value that is no name.
    #[test]
    fn closed_sets_read_leniently() {
        let read = |json: &str| serde_json::from_str::<PairResult>(json).unwrap();
        assert_eq!(read(r#""wrong""#), PairResult::Wrong);
        assert_eq!(
            read(r#"{"paired":{"name":"Quest 3S"}}"#),
            PairResult::Paired {
                name: "Quest 3S".into()
            }
        );
        assert_eq!(read(r#"{"locked":{"until":5}}"#), PairResult::Other);
        assert_eq!(read(r#""later""#), PairResult::Other);
        assert_eq!(read("7"), PairResult::Other);
        let kind = |json: &str| serde_json::from_str::<DisplayKind>(json).unwrap();
        assert_eq!(kind(r#""physical""#), DisplayKind::Physical);
        assert_eq!(kind(r#"{"hologram":{"depth":2}}"#), DisplayKind::Other);
        assert_eq!(
            serde_json::from_str::<ApiError>(r#"{"Later":1}"#).unwrap(),
            ApiError::Other
        );
        assert_eq!(
            serde_json::from_str::<Reason>(r#""taken-off""#).unwrap(),
            Reason::TakenOff
        );
        assert_eq!(serde_json::from_str::<Via>("null").unwrap(), Via::Other);
        assert_eq!(
            serde_json::from_str::<Counting>(r#""later""#).unwrap(),
            Counting::Other
        );
        let event: Event =
            serde_json::from_str(r#"{"event":"headset_charging","headset":"a1"}"#).unwrap();
        assert_eq!(event, Event::Other);
        // Every name reads back as itself.
        for e in ApiError::ALL {
            let json = serde_json::to_string(&e).unwrap();
            assert_eq!(serde_json::from_str::<ApiError>(&json).unwrap(), e);
        }
    }
    fn scene_sample() -> Scene {
        let monitor = SceneMonitor {
            id: 2,
            yaw: -15.0,
            pitch: 0.0,
            distance_m: 1.4,
            width_m: 1.0,
            height_m: 0.56,
            turn: 0.0,
            lean: 0.0,
            bend_m: 2.8,
            held: false,
            shown: true,
            seen: Edges {
                left: -27.04,
                right: -2.96,
                bottom: -11.44,
                top: 11.44,
            },
        };
        Scene {
            seq: 3,
            live: true,
            mode: SceneMode::Around,
            curve: SceneCurve::Gentle,
            follow: true,
            cinema: false,
            locked: false,
            moving: false,
            curves: true,
            distance_m: 1.4,
            tilt_deg: 0.0,
            near_m: 0.35,
            far_m: 6.0,
            width_min_m: 0.2,
            width_max_m: 8.0,
            monitors: vec![monitor.clone()],
            pcs: vec![ScenePc {
                pc: 1,
                name: "Laptop".into(),
            }],
            others: vec![OtherMonitor {
                pc: 1,
                monitor: SceneMonitor {
                    id: 1,
                    shown: false,
                    held: true,
                    ..monitor
                },
            }],
        }
    }

    /// The scene as clients read it: a change of the format shows here in review.
    #[test]
    fn scene_on_the_wire() {
        let scene = scene_sample();
        let json = serde_json::to_string(&scene).unwrap();
        let expected = concat!(
            r#"{"seq":3,"live":true,"mode":"around","curve":"gentle","follow":true,"#,
            r#""cinema":false,"locked":false,"moving":false,"curves":true,"#,
            r#""distance_m":1.4,"tilt_deg":0.0,"near_m":0.35,"far_m":6.0,"#,
            r#""width_min_m":0.2,"width_max_m":8.0,"#,
            r#""monitors":[{"id":2,"yaw":-15.0,"pitch":0.0,"distance_m":1.4,"width_m":1.0,"#,
            r#""height_m":0.56,"turn":0.0,"lean":0.0,"bend_m":2.8,"held":false,"shown":true,"#,
            r#""seen":{"left":-27.04,"right":-2.96,"bottom":-11.44,"top":11.44}}],"#,
            r#""pcs":[{"pc":1,"name":"Laptop"}],"#,
            r#""others":[{"pc":1,"id":1,"yaw":-15.0,"pitch":0.0,"distance_m":1.4,"width_m":1.0,"#,
            r#""height_m":0.56,"turn":0.0,"lean":0.0,"bend_m":2.8,"held":true,"shown":false,"#,
            r#""seen":{"left":-27.04,"right":-2.96,"bottom":-11.44,"top":11.44}}]}"#,
        );
        assert_eq!(json, expected);
        assert_eq!(serde_json::from_str::<Scene>(&json).unwrap(), scene);
        let state = State {
            scene: Some(scene),
            ..State::default()
        };
        assert_eq!(State::from_json(&state.to_json()).unwrap(), state);
    }

    /// A newer headset's scene still reads: a mode or curve this build does not know is
    /// `other`, a field it does not know is let be, a missing one takes its default.
    #[test]
    fn a_scene_reads_leniently() {
        let scene: Scene = serde_json::from_str(
            r#"{"seq":9,"mode":"ceiling","curve":{"bowl":2},"future":1,
                "monitors":[{"id":4,"yaw":5,"roll":3}],
                "others":[{"pc":2,"id":8}]}"#,
        )
        .unwrap();
        assert_eq!(scene.seq, 9);
        assert!(!scene.live, "a scene that does not say is not live");
        assert_eq!(scene.mode, SceneMode::Other);
        assert_eq!(scene.curve, SceneCurve::Other);
        assert_eq!(scene.monitors[0].id, 4);
        assert_eq!(scene.monitors[0].yaw, 5.0);
        assert_eq!((scene.others[0].pc, scene.others[0].monitor.id), (2, 8));
        let state = State::from_json(r#"{"v":1}"#).unwrap();
        assert_eq!(
            state.scene, None,
            "no scene without a headset that shows one"
        );
    }
}
