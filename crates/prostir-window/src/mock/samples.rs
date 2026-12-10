//! The mock's sample states: a PC with no headset, a headset in a session, a monitor
//! that could not be made, pairing open, and the headset's arrangement. Each is a
//! constructor of `Mock` (or a change to one) that tests, pictures and
//! `prostir window --mock` start from, built from the few functions here that make a
//! display, a headset and a whole state.

use std::sync::{Arc, Condvar, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use super::{Inner, Mock, PAIR_SECONDS};
use crate::api::*;
use crate::sync::lock;

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

pub(super) fn display(id: u32, name: &str, w: u32, h: u32, x: i32, y: i32) -> Display {
    Display {
        id,
        kind: DisplayKind::Virtual,
        name: name.into(),
        output: format!("Virtual-{name}"),
        builtin: false,
        shown: true,
        mode: Mode { w, h, scale: 100 },
        desk: Some(DeskRect { x, y, w, h }),
        placing: false,
        auto_scale: false,
        state: DisplayState::Running,
        failure: None,
    }
}

/// A monitor of the set kept for the next headset: no output, nowhere on the desk.
pub(super) fn kept(id: u32, name: &str, w: u32, h: u32) -> Display {
    Display {
        output: String::new(),
        desk: None,
        state: DisplayState::Kept,
        ..display(id, name, w, h, 0, 0)
    }
}

/// The PC's own screen, as a laptop has.
fn laptop(id: u32) -> Display {
    Display {
        kind: DisplayKind::Physical,
        name: "eDP-1".into(),
        output: "eDP-1".into(),
        builtin: true,
        mode: Mode {
            w: 1920,
            h: 1200,
            scale: 125,
        },
        desk: Some(DeskRect {
            x: 2880,
            y: 2000,
            w: 1536,
            h: 960,
        }),
        ..display(id, "eDP-1", 1920, 1200, 0, 0)
    }
}

pub(super) fn headset(key: &str, name: &str, hours_ago: u64) -> Headset {
    Headset {
        key: key.into(),
        name: name.into(),
        model: String::new(),
        app: "0.2.0".into(),
        last_seen: Some(now_unix() - hours_ago * 3600),
        role: Role::Main,
        rights: ["input", "mic", "clipboard", "changes", "private"]
            .map(String::from)
            .to_vec(),
        asks_input: false,
        session: None,
    }
}

fn base() -> State {
    State {
        v: STATE_VERSION,
        pc: Pc {
            name: "workstation".into(),
            app: env!("CARGO_PKG_VERSION").into(),
            desktop: String::new(),
            phase: Phase::Idle,
            addresses: Vec::new(),
        },
        window: WindowLook::default(),
        autostart: Some(true),
        headsets: vec![
            headset("5f2a9c", "Quest 3", 2),
            headset("c81e07", "Quest 3S", 26),
        ],
        connecting: None,
        displays: vec![
            kept(1, "Prostir-1", 2560, 1440),
            kept(2, "Prostir-2", 2560, 1440),
            kept(3, "Prostir-3", 1440, 2560),
            laptop(4),
        ],
        primary: None,
        limits: Limits {
            sizes: vec![
                [1920, 1080],
                [2560, 1440],
                [3840, 2160],
                [3440, 1440],
                [1440, 2560],
            ],
            scales: vec![100, 125, 150, 175, 200],
            displays_max: Some(6),
            physical_max: Some(2),
            streams_max: Some(8),
            min: Some([640, 360]),
            max: Some([3840, 2160]),
        },
        encoding: Encoding {
            bitrate: 30,
            large: None,
            sharp: true,
            sharp_by_size: true,
            codec: Codec::H265,
            cpu: false,
            using: None,
            outputs: Vec::new(),
        },
        sound: Sound {
            to_headset: true,
            volume: None,
            mic_on: false,
            mic: MicState::Off,
            mic_failure: None,
        },
        pairing: None,
        nearby: Vec::new(),
        counting: Some(Counting::Yes),
        problems: Vec::new(),
        wifi: None,
        scene: None,
    }
}

/// A monitor seen from the eye as a flat face turned to it: its edges worked out the
/// way a headset's scene would give them for one.
pub(super) fn reseen(m: &mut SceneMonitor) {
    let half = |size: f64| (size / 2.0 / m.distance_m).atan().to_degrees();
    let (across, up) = (half(m.width_m), half(m.height_m));
    let round = |v: f64| (v * 100.0).round() / 100.0;
    m.seen = Edges {
        left: round(m.yaw - across),
        right: round(m.yaw + across),
        bottom: round(m.pitch - up),
        top: round(m.pitch + up),
    };
}

fn spot(
    id: u32,
    yaw: f64,
    pitch: f64,
    distance_m: f64,
    width_m: f64,
    height_m: f64,
) -> SceneMonitor {
    let mut m = SceneMonitor {
        id,
        yaw,
        pitch,
        distance_m,
        width_m,
        height_m,
        shown: true,
        ..SceneMonitor::default()
    };
    reseen(&mut m);
    m
}

/// The headset's arrangement of [`Mock::with_scene`]: monitors 1, 2 and 3 of this PC (the
/// laptop's screen, 4, below the middle one) and two monitors of another PC, at 1.5 m.
pub fn sample_scene() -> Scene {
    let other = |id, yaw| OtherMonitor {
        pc: 1,
        monitor: spot(id, yaw, 4.0, 1.5, 1.0, 0.5625),
    };
    Scene {
        seq: 3,
        live: true,
        mode: SceneMode::Around,
        curve: SceneCurve::Gentle,
        curves: true,
        distance_m: 1.5,
        near_m: 0.35,
        far_m: 6.0,
        width_min_m: 0.2,
        width_max_m: 8.0,
        monitors: vec![
            spot(1, -43.6, 0.0, 1.5, 1.2, 0.675),
            spot(2, 0.0, 0.0, 1.5, 1.2, 0.675),
            spot(3, 33.0, 0.0, 1.5, 0.6, 1.0667),
            spot(4, 0.0, -25.0, 1.5, 0.5, 0.3125),
        ],
        pcs: vec![ScenePc {
            pc: 1,
            name: "Office".into(),
        }],
        others: vec![other(1, 78.0), other(2, 120.0)],
        ..Scene::default()
    }
}

impl Mock {
    fn with(state: State, running: bool) -> Self {
        Self {
            inner: Arc::new(Mutex::new(Inner {
                state,
                revision: 1,
                running,
                sink: None,
                live: false,
                pairing_steps: false,
                pairing_since: None,
                calls: Vec::new(),
                refuse: None,
                silent: false,
                old: false,
                placing: Vec::new(),
                moved: Vec::new(),
                hold_answers: false,
            })),
            gate: Arc::new(Condvar::new()),
        }
    }

    /// The main headset in a session with three monitors and the laptop's screen shown.
    pub fn connected() -> Self {
        let mut s = base();
        s.pc.desktop = "KDE Plasma".into();
        s.pc.phase = Phase::Live;
        s.headsets[0].model = "Quest 3".into();
        s.headsets[0].session = Some(Session {
            via: Via::Wifi,
            worn: true,
            battery: Some(Battery {
                percent: 72,
                charging: false,
            }),
            profile: Some("1".into()),
            profiles: Vec::new(),
            mic_allowed: Some(true),
            mic_on: true,
            main: true,
            commands: true,
            no_limits: Some(false),
        });
        s.headsets[0].last_seen = None;
        s.displays = vec![
            display(1, "Prostir-1", 2560, 1440, 0, 560),
            display(2, "Prostir-2", 2560, 1440, 2560, 560),
            display(3, "Prostir-3", 1440, 2560, 5120, 0),
            laptop(4),
        ];
        s.primary = Some(2);
        s.encoding.using = Some(Using {
            codec: Codec::H265,
            hardware: true,
        });
        s.sound.mic_on = true;
        s.sound.mic = MicState::Ready;
        Self::with(s, true)
    }

    /// Connected with five monitors at mixed scales, two of them upright, and the
    /// laptop's screen: tiles as large as the desktop has them, some narrow.
    pub fn many_monitors() -> Self {
        let m = Self::connected();
        {
            let mut i = lock(&m.inner);
            let scaled = |id, name, (w, h): (u32, u32), scale: u16, (x, y)| {
                let logical = |px: u32| px * 100 / u32::from(scale);
                Display {
                    mode: Mode { w, h, scale },
                    desk: Some(DeskRect {
                        x,
                        y,
                        w: logical(w),
                        h: logical(h),
                    }),
                    ..display(id, name, w, h, x, y)
                }
            };
            i.state.displays = vec![
                scaled(1, "Prostir-1", (2560, 1440), 100, (0, 560)),
                scaled(2, "Prostir-2", (2560, 1440), 125, (2560, 704)),
                scaled(3, "Prostir-3", (1440, 2560), 150, (4608, 0)),
                scaled(5, "Prostir-4", (1440, 2560), 100, (5568, 0)),
                scaled(6, "Prostir-12", (1920, 1080), 150, (7008, 1000)),
                laptop(4),
            ];
        }
        m
    }

    /// Paired headsets, none connected: the monitors kept for the next one and the
    /// PC's own screen.
    pub fn waiting() -> Self {
        Self::with(base(), true)
    }

    /// A headset found this PC and the connection is being set up.
    pub fn connecting() -> Self {
        let mut s = base();
        s.connecting = Some("Quest 3".into());
        Self::with(s, true)
    }

    /// Connected, but one monitor could not be made.
    pub fn failed_monitor() -> Self {
        let m = Self::connected();
        {
            let mut i = lock(&m.inner);
            let mut d = display(5, "Prostir-4", 1920, 1080, 0, 0);
            d.desk = None;
            d.output = String::new();
            d.state = DisplayState::Failed;
            d.failure = Some(Problem {
                code: ApiError::Desktop,
                text: "KWin не відповів за 10 секунд, Prostir спробує ще раз.".into(),
            });
            i.state.displays.insert(3, d);
        }
        m
    }

    /// A PC that has never paired a headset.
    pub fn no_headsets() -> Self {
        let mut s = base();
        s.headsets.clear();
        s.displays = vec![laptop(4)];
        Self::with(s, true)
    }

    /// The service is not on the bus.
    pub fn not_running() -> Self {
        Self::with(base(), false)
    }

    /// Pairing from the window as step 6.8 brings it, open now: a headset shows a
    /// code to type here.
    pub fn pairing(self) -> Self {
        {
            let mut i = lock(&self.inner);
            i.pairing_steps = true;
            i.live = false;
            i.state.pairing = Some(Pairing {
                seconds_left: 161,
                seconds_total: PAIR_SECONDS,
                pc_code: None,
                code_for: Some("Quest 3S".into()),
                headset: Some("Quest 3S".into()),
                last: None,
            });
            i.state.nearby = vec!["Quest 3S".into()];
        }
        self
    }

    /// The PC shows a code to type in the headset, as the service does now: no time
    /// limit, nothing but the code.
    pub fn pc_code(self, code: &str) -> Self {
        lock(&self.inner).state.pairing = Some(Pairing {
            pc_code: Some(code.into()),
            ..Default::default()
        });
        self
    }

    /// With the window's look as the service keeps it.
    pub fn look(self, theme: ThemeMode, palette: &str) -> Self {
        lock(&self.inner).state.window = WindowLook {
            theme,
            palette: palette.into(),
            language: None,
        };
        self
    }

    /// With the headset's arrangement in the state, as a headset that shows it to the PC
    /// has it: three monitors of this PC and the laptop's screen around the user, and two
    /// monitors of another PC. Live where a headset is connected, else the last it said.
    pub fn with_scene(self) -> Self {
        {
            let mut i = lock(&self.inner);
            let live = i.state.connected().is_some();
            i.state.scene = Some(Scene {
                live,
                ..sample_scene()
            });
        }
        self
    }

    /// Changes the state before the window sees it (tests).
    pub fn edit(self, f: impl FnOnce(&mut State)) -> Self {
        f(&mut lock(&self.inner).state);
        self
    }

    /// Time runs: with pairing from the window, its time runs out, and a headset
    /// turns up a few seconds after it opens.
    pub fn live(self) -> Self {
        lock(&self.inner).live = true;
        self
    }
}
