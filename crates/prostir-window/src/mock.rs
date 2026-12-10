//! A service in memory, for tests, pictures and trying the window without Prostir
//! (`prostir window --mock`). It answers the requests the way the service of
//! LOCAL-API.md does now: the answer carries the revision of the state that has the
//! change, monitors asked for while no headset is connected are kept for the next
//! one, and what the service does not do yet (pairing from the window until step
//! 6.8, the volume until 6.6, the microphone's switch ever) is `Unsupported`.

use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::api::*;
use crate::sync::{lock, wait};

/// How long the pairing window stays open (from step 6.8).
pub const PAIR_SECONDS: u32 = 180;

/// A code that never matches, to try the "wrong code" state.
pub const WRONG_CODE: &str = "000000";

struct Inner {
    state: State,
    revision: u32,
    running: bool,
    sink: Option<Arc<Sink>>,
    /// Real time: the pairing window runs out. Frozen: it stays as made (pictures).
    live: bool,
    /// Pairing from the window as step 6.8 brings it; without, `Unsupported`.
    pairing_steps: bool,
    pairing_since: Option<Instant>,
    calls: Vec<Request>,
    /// The next request is refused with this error.
    refuse: Option<ClientError>,
    /// Asked for the state, it does not answer in time.
    silent: bool,
    /// It owns the name but has not this interface: a Prostir older than the window.
    old: bool,
    /// Monitors added and not placed by the headset yet, as the service has them
    /// (nowhere on the desktop): where the headset puts each, and since when.
    placing: Vec<(u32, DeskRect, Instant)>,
    /// Monitors of the headset's arrangement moved in the headset (by a hand, a profile,
    /// another PC) and the scene number it was at: a placement that went by an earlier
    /// scene is `Stale`.
    moved: Vec<((u8, u32), u32)>,
    /// A `place_around` is not answered while this is on (it waits for the test).
    hold_answers: bool,
}

/// The mock service.
pub struct Mock {
    inner: Arc<Mutex<Inner>>,
    /// Told when `hold_answers` goes off.
    gate: Arc<Condvar>,
}

/// A second handle on the same mock: switch it on and off, read what was asked.
#[derive(Clone)]
pub struct MockHandle {
    inner: Arc<Mutex<Inner>>,
    gate: Arc<Condvar>,
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn display(id: u32, name: &str, w: u32, h: u32, x: i32, y: i32) -> Display {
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
fn kept(id: u32, name: &str, w: u32, h: u32) -> Display {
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

fn headset(key: &str, name: &str, hours_ago: u64) -> Headset {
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
fn reseen(m: &mut SceneMonitor) {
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

/// The monitor of PC `pc` (0: this one) in `scene`.
fn monitor_mut(scene: &mut Scene, pc: u8, id: u32) -> Option<&mut SceneMonitor> {
    if pc == 0 {
        scene.monitors.iter_mut().find(|m| m.id == id)
    } else {
        scene
            .others
            .iter_mut()
            .find(|o| (o.pc, o.monitor.id) == (pc, id))
            .map(|o| &mut o.monitor)
    }
}

/// The farthest up or down the headset lets a monitor's centre go.
const PITCH_LIMIT: f64 = 60.0;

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

    pub fn handle(&self) -> MockHandle {
        MockHandle {
            inner: Arc::clone(&self.inner),
            gate: Arc::clone(&self.gate),
        }
    }

    /// The state now (tests).
    pub fn state(&self) -> State {
        lock(&self.inner).state.clone()
    }
}

impl MockHandle {
    /// Starts or stops the service, telling the window as the bus would.
    pub fn set_running(&self, on: bool) {
        let sink = {
            let mut i = lock(&self.inner);
            i.running = on;
            i.sink.clone()
        };
        if let Some(sink) = sink {
            sink(if on {
                Change::Appeared
            } else {
                Change::Vanished
            });
        }
    }

    /// Refuses the next request with `e`, as a service with a problem would.
    pub fn refuse_next(&self, e: ClientError) {
        lock(&self.inner).refuse = Some(e);
    }

    /// Starts or stops the service without the bus telling the window: what a missed
    /// signal looks like.
    pub fn set_running_quietly(&self, on: bool) {
        lock(&self.inner).running = on;
    }

    /// Lets the service stop answering for its state, or answer again.
    pub fn set_silent(&self, on: bool) {
        lock(&self.inner).silent = on;
    }

    /// Makes it a Prostir older than the window, or this version again.
    pub fn set_old(&self, on: bool) {
        lock(&self.inner).old = on;
    }

    /// Holds the answers to `place_around` back (the requests are read at once, the
    /// headset takes its time), or lets them through. For a window that talks to the
    /// service on a thread of its own.
    pub fn hold_answers(&self, on: bool) {
        lock(&self.inner).hold_answers = on;
        if !on {
            self.gate.notify_all();
        }
    }

    /// Every request asked so far.
    pub fn calls(&self) -> Vec<Request> {
        lock(&self.inner).calls.clone()
    }

    pub fn state(&self) -> State {
        lock(&self.inner).state.clone()
    }

    /// Changes the state and tells the window, as a change on the PC would.
    pub fn change(&self, f: impl FnOnce(&mut State)) {
        let mut i = lock(&self.inner);
        f(&mut i.state);
        i.publish();
    }

    /// A hand in the headset puts monitor `id` of PC `pc` (0: this one) at `yaw`, `pitch`.
    pub fn hand_moves(&self, pc: u8, id: u32, yaw: f64, pitch: f64) {
        let mut i = lock(&self.inner);
        let Some(seq) = i.state.scene.as_mut().and_then(|scene| {
            let m = monitor_mut(scene, pc, id)?;
            m.yaw = yaw;
            m.pitch = pitch;
            reseen(m);
            scene.seq += 1;
            Some(scene.seq)
        }) else {
            return;
        };
        i.moved.push(((pc, id), seq));
        i.publish();
    }

    /// A hand in the headset takes monitor `id` of PC `pc` (or lets it go).
    pub fn hold(&self, pc: u8, id: u32, on: bool) {
        let mut i = lock(&self.inner);
        if let Some(scene) = i.state.scene.as_mut()
            && let Some(m) = monitor_mut(scene, pc, id)
        {
            m.held = on;
            scene.seq += 1;
        }
        i.publish();
    }

    /// The headset placed the monitors added: they stand where it put them, running.
    pub fn place_new(&self) {
        let mut i = lock(&self.inner);
        if i.place_new(None) {
            i.publish();
        }
    }

    /// Moves time on: the pairing window, a headset turning up, a monitor added placed
    /// (live mocks only).
    pub fn tick(&self) {
        let mut i = lock(&self.inner);
        if i.tick() {
            i.publish();
        }
    }
}

impl Inner {
    fn publish(&mut self) {
        self.revision += 1;
        if let Some(sink) = self.sink.clone() {
            let snap = Snapshot {
                revision: self.revision,
                state: Box::new(self.state.clone()),
            };
            sink(Change::State(snap));
        }
    }

    /// Places the monitors added (those added `after` ago at least, if given): whether
    /// any was.
    fn place_new(&mut self, after: Option<Duration>) -> bool {
        let due = |since: &Instant| after.is_none_or(|a| since.elapsed() >= a);
        let (now, later): (Vec<_>, Vec<_>) = std::mem::take(&mut self.placing)
            .into_iter()
            .partition(|(_, _, t)| due(t));
        self.placing = later;
        for (id, rect, _) in &now {
            if let Some(d) = self.state.displays.iter_mut().find(|d| d.id == *id) {
                d.desk = Some(*rect);
                d.placing = false;
                d.state = DisplayState::Running;
            }
        }
        !now.is_empty()
    }

    /// The pairing window in real time, a monitor added placed about a second later;
    /// whether anything changed.
    fn tick(&mut self) -> bool {
        let placed = self.live && self.place_new(Some(Duration::from_secs(1)));
        placed | self.pairing_tick()
    }

    fn pairing_tick(&mut self) -> bool {
        let (Some(since), true) = (self.pairing_since, self.live) else {
            return false;
        };
        let gone = since.elapsed().as_secs() as u32;
        let Some(p) = &mut self.state.pairing else {
            return false;
        };
        if gone >= PAIR_SECONDS {
            self.state.pairing = None;
            self.state.nearby.clear();
            self.pairing_since = None;
            return true;
        }
        p.seconds_left = PAIR_SECONDS - gone;
        if gone >= 4 && p.code_for.is_none() {
            p.code_for = Some("Quest 3S".into());
            p.headset = Some("Quest 3S".into());
            self.state.nearby = vec!["Quest 3S".into()];
            return true;
        }
        false
    }

    /// What the headset's arrangement answers: `None` for a request that is not about it
    /// (or one it does not change here), else what became of it. The headset puts a
    /// monitor within its limits, and says where in the scene it publishes before the
    /// answer.
    fn scene_request(&mut self, r: &Request, connected: bool) -> Option<Result<(), ClientError>> {
        let asks_scene = matches!(
            r,
            Request::PlaceAround { .. } | Request::Curve { .. } | Request::Distance { .. }
        );
        let changes = matches!(
            r,
            Request::Preset { .. }
                | Request::Follow { .. }
                | Request::Cinema { .. }
                | Request::Lock { .. }
                | Request::ResetArrangement
        );
        if !asks_scene && !changes {
            return None;
        }
        if !connected {
            return Some(Err(refused(ApiError::NotConnected, "Шолом не підключено.")));
        }
        let Some(scene) = self.state.scene.as_mut() else {
            return asks_scene.then(|| {
                Err(refused(
                    ApiError::Unsupported,
                    "Цей шолом не показує розстановку ПК.",
                ))
            });
        };
        let busy = || {
            refused(
                ApiError::Busy,
                "Зараз не можна: монітор у руці або кінотеатр.",
            )
        };
        Some(match r {
            Request::PlaceAround {
                pc,
                id,
                seen,
                yaw,
                pitch,
                distance_m,
                width_m,
            } => {
                if scene.cinema {
                    return Some(Err(busy()));
                }
                let stale = seen.is_some_and(|seen| {
                    self.moved
                        .iter()
                        .any(|(key, at)| *key == (*pc, *id) && *at > seen)
                });
                let (near, far) = (scene.near_m, scene.far_m);
                let (min, max) = (scene.width_min_m, scene.width_max_m);
                let Some(m) = monitor_mut(scene, *pc, *id) else {
                    return Some(Err(refused(
                        ApiError::UnknownDisplay,
                        "Такого монітора немає.",
                    )));
                };
                if m.held {
                    return Some(Err(busy()));
                }
                if stale {
                    return Some(Err(refused(
                        ApiError::Stale,
                        "Монітор перемістили в шоломі.",
                    )));
                }
                if let (Some(yaw), Some(pitch)) = (yaw, pitch) {
                    m.yaw = *yaw;
                    m.pitch = pitch.clamp(-PITCH_LIMIT, PITCH_LIMIT);
                }
                let ratio = m.height_m / m.width_m;
                if let Some(d) = distance_m {
                    // It keeps the size it looks: its width grows with the distance.
                    let d = d.clamp(near, far);
                    m.width_m = (m.width_m * d / m.distance_m).clamp(min, max);
                    m.distance_m = d;
                }
                if let Some(w) = width_m {
                    m.width_m = w.clamp(min, max);
                }
                m.height_m = m.width_m * ratio;
                reseen(m);
                scene.seq += 1;
                Ok(())
            }
            Request::Curve { curve } => {
                if !scene.curves {
                    return Some(Err(refused(
                        ApiError::Unsupported,
                        "Цей шолом не малює вигнуті монітори.",
                    )));
                }
                scene.curve = *curve;
                scene.seq += 1;
                Ok(())
            }
            Request::Distance { distance_m } => {
                if scene.cinema {
                    return Some(Err(busy()));
                }
                if !(scene.near_m..=scene.far_m).contains(distance_m) {
                    return Some(Err(refused(ApiError::BadArgument, "Поза межами шолома.")));
                }
                // Everything grows or shrinks about the eye and looks the same.
                let k = distance_m / scene.distance_m;
                let scale = |m: &mut SceneMonitor| {
                    m.distance_m *= k;
                    m.width_m *= k;
                    m.height_m *= k;
                    reseen(m);
                };
                scene.monitors.iter_mut().for_each(scale);
                scene.others.iter_mut().for_each(|o| scale(&mut o.monitor));
                scene.distance_m = *distance_m;
                scene.seq += 1;
                Ok(())
            }
            Request::Preset { preset } => {
                scene.mode = match preset {
                    0 => SceneMode::Around,
                    1 => SceneMode::Wall,
                    2 => SceneMode::Lying,
                    _ => return Some(Err(refused(ApiError::BadArgument, "Такого режиму немає."))),
                };
                scene.seq += 1;
                Ok(())
            }
            Request::Follow { on } => {
                scene.follow = *on;
                scene.seq += 1;
                Ok(())
            }
            Request::Cinema { on } => {
                scene.cinema = *on;
                scene.seq += 1;
                Ok(())
            }
            Request::Lock { on } => {
                scene.locked = *on;
                scene.seq += 1;
                Ok(())
            }
            Request::ResetArrangement => {
                // The monitors of this PC in a row in front, at the standard size.
                let n = scene.monitors.len() as f64;
                let distance = scene.distance_m;
                for (i, m) in scene.monitors.iter_mut().enumerate() {
                    *m = SceneMonitor {
                        yaw: (i as f64 - (n - 1.0) / 2.0) * 40.0,
                        pitch: 0.0,
                        distance_m: distance,
                        width_m: 1.2,
                        height_m: 0.675,
                        ..m.clone()
                    };
                    reseen(m);
                }
                scene.seq += 1;
                Ok(())
            }
            _ => return None,
        })
    }

    fn display_mut(&mut self, id: u32) -> Result<&mut Display, ClientError> {
        self.state
            .displays
            .iter_mut()
            .find(|d| d.id == id)
            .ok_or_else(|| refused(ApiError::UnknownDisplay, "Такого дисплея немає."))
    }

    /// What the request changes; `Ok(Some(id))` for a monitor made.
    fn apply(&mut self, r: &Request) -> Result<Option<u32>, ClientError> {
        let connected = self.state.connected().is_some();
        if let Some(done) = self.scene_request(r, connected) {
            return done.map(|()| None);
        }
        let s = &mut self.state;
        let virtuals = s
            .displays
            .iter()
            .filter(|d| d.kind == DisplayKind::Virtual)
            .count();
        match r {
            Request::Recenter
            | Request::LineUp
            | Request::ShowMouse
            | Request::ResetArrangement
            | Request::Profile { .. }
            | Request::Cinema { .. }
            | Request::Focus { .. }
            | Request::Follow { .. }
            | Request::Lock { .. }
            | Request::Preset { .. }
            | Request::PlaceAround { .. }
            | Request::Curve { .. }
            | Request::Distance { .. } => {
                if !connected {
                    return Err(refused(ApiError::NotConnected, "Шолом не підключено."));
                }
            }
            Request::NoLimits { on } => {
                let Some(session) = s.headsets.iter_mut().find_map(|h| h.session.as_mut()) else {
                    return Err(refused(ApiError::NotConnected, "Шолом не підключено."));
                };
                session.no_limits = Some(*on);
            }
            Request::RenameProfile { profile, name } => {
                let Some(session) = s.headsets.iter_mut().find_map(|h| h.session.as_mut()) else {
                    return Err(refused(ApiError::NotConnected, "Шолом не підключено."));
                };
                let at = session
                    .profiles
                    .iter()
                    .position(|p| p == profile)
                    .or_else(|| {
                        profile
                            .parse::<usize>()
                            .ok()
                            .and_then(|n| n.checked_sub(1))
                            .filter(|i| *i < session.profiles.len())
                    });
                let Some(at) = at else {
                    return Err(refused(ApiError::NoSuchProfile, "Такого профілю немає."));
                };
                session.profiles[at].clone_from(name);
            }
            Request::AddMonitor { w, h, scale } => {
                if s.limits.displays_max.is_some_and(|m| virtuals as u32 >= m) {
                    return Err(refused(ApiError::Limit, "Більше моніторів не вміщається."));
                }
                let id = s.displays.iter().map(|d| d.id).max().unwrap_or(0) + 1;
                let n = (1..)
                    .find(|n| !s.displays.iter().any(|d| d.name == format!("Prostir-{n}")))
                    .unwrap_or(1);
                let name = format!("Prostir-{n}");
                let mut d = if connected {
                    let right = s
                        .displays
                        .iter()
                        .filter_map(|d| d.desk)
                        .map(|r| r.x + r.w as i32)
                        .max()
                        .unwrap_or(0);
                    // Nowhere until the headset placed it (see `MockHandle::place_new`).
                    let mut d = display(id, &name, *w, *h, right, 0);
                    let Some(desk) = d.desk.take() else {
                        unreachable!("`display` gives a monitor a place on the desktop");
                    };
                    self.placing.push((id, desk, Instant::now()));
                    d.state = DisplayState::Starting;
                    d.placing = true;
                    d
                } else {
                    // Kept for the next headset.
                    kept(id, &name, *w, *h)
                };
                d.mode.scale = *scale;
                s.displays.insert(virtuals, d);
                return Ok(Some(id));
            }
            Request::RemoveMonitor { id } => {
                let Some(d) = s.displays.iter().find(|d| d.id == *id) else {
                    return Err(refused(ApiError::UnknownDisplay, "Такого монітора немає."));
                };
                if d.kind != DisplayKind::Virtual {
                    return Err(refused(ApiError::UnknownDisplay, "Такого монітора немає."));
                }
                if connected && virtuals == 1 {
                    return Err(refused(
                        ApiError::LastDisplay,
                        "Останній монітор лишається.",
                    ));
                }
                s.displays.retain(|d| d.id != *id);
                if s.primary == Some(*id) {
                    s.primary = s.displays.first().map(|d| d.id);
                }
            }
            Request::RetryMonitor { id } => {
                let d = self.display_mut(*id)?;
                d.state = DisplayState::Running;
                d.failure = None;
                d.desk = Some(DeskRect {
                    x: 0,
                    y: 0,
                    w: d.mode.w,
                    h: d.mode.h,
                });
            }
            Request::ShowPhysical { id, shown } => self.display_mut(*id)?.shown = *shown,
            Request::SetScale { id, scale } => {
                if !self.state.limits.scales.contains(scale) {
                    return Err(refused(ApiError::BadSize, "Такого масштабу немає."));
                }
                let d = self.display_mut(*id)?;
                d.mode.scale = *scale;
                d.auto_scale = false;
            }
            Request::SetScaleAuto { id, on } => {
                let d = self.display_mut(*id)?;
                if d.kind != DisplayKind::Virtual {
                    return Err(refused(ApiError::BadArgument, "Лише монітор Prostir."));
                }
                d.auto_scale = *on;
            }
            Request::SetPrimary { id } => {
                self.display_mut(*id)?;
                self.state.primary = Some(*id);
            }
            Request::Place { id, x, y } => {
                // The monitors are on the desktop while a headset is connected, and
                // while they wait for it to come back.
                if !connected && s.pc.phase == Phase::Idle {
                    return Err(refused(
                        ApiError::Unsupported,
                        "Монітори ще не на стільниці.",
                    ));
                }
                let d = self.display_mut(*id)?;
                if let Some(r) = &mut d.desk {
                    r.x = *x;
                    r.y = *y;
                }
            }
            Request::SetQuality { mbit } => {
                if !(5..=100).contains(mbit) {
                    return Err(refused(ApiError::BadArgument, "Від 5 до 100 Мбіт/с."));
                }
                s.encoding.bitrate = *mbit;
            }
            Request::SetSharp { on } => {
                s.encoding.sharp_by_size &= *on == s.encoding.sharp;
                s.encoding.sharp = *on;
            }
            Request::SetCodec { codec, cpu } => {
                s.encoding.codec = match codec {
                    CodecChoice::H264 => Codec::H264,
                    CodecChoice::H265 | CodecChoice::Auto => Codec::H265,
                };
                s.encoding.cpu = *cpu;
            }
            Request::SetCounting { counting } => s.counting = Some(*counting),
            Request::PairNewHeadset
            | Request::StopPairing
            | Request::StopPairingAttempt
            | Request::PairingCode { .. }
                if !self.pairing_steps =>
            {
                return Err(refused(
                    ApiError::Unsupported,
                    "Сполучення з вікна з'явиться в наступній версії.",
                ));
            }
            Request::PairNewHeadset => {
                s.pairing = Some(Pairing {
                    seconds_left: PAIR_SECONDS,
                    seconds_total: PAIR_SECONDS,
                    ..Default::default()
                });
                self.pairing_since = Some(Instant::now());
            }
            Request::StopPairing => {
                s.pairing = None;
                s.nearby.clear();
                self.pairing_since = None;
            }
            // The headset goes; the window stays open for the next one.
            Request::StopPairingAttempt => {
                if let Some(p) = &mut s.pairing {
                    p.code_for = None;
                    p.headset = None;
                }
            }
            Request::PairingCode { code } => {
                let Some(p) = &mut s.pairing else {
                    return Err(refused(ApiError::NotAllowed, "Сполучення не відкрито."));
                };
                let Some(name) = p.code_for.clone() else {
                    return Err(refused(
                        ApiError::NotAllowed,
                        "Жоден шолом не чекає на код.",
                    ));
                };
                if code == WRONG_CODE || code.len() != 6 {
                    p.last = Some(PairResult::Wrong);
                } else {
                    let taken = s.headsets.iter().filter(|h| h.name == name).count();
                    let shown = if taken == 0 {
                        name
                    } else {
                        format!("{name} ({})", taken + 1)
                    };
                    let key = format!("{:06x}", 0xa0000 + s.headsets.len());
                    s.headsets.push(headset(&key, &shown, 0));
                    // Pairing closes once a headset is paired.
                    s.pairing = None;
                    s.nearby.clear();
                    self.pairing_since = None;
                }
            }
            Request::ForgetHeadset { headset } => {
                let before = s.headsets.len();
                s.headsets
                    .retain(|h| h.key != *headset && h.name != *headset);
                if s.headsets.len() == before {
                    return Err(refused(ApiError::BadArgument, "Такого шолома немає."));
                }
            }
            Request::ForgetAll => s.headsets.clear(),
            Request::SetInput { headset, on } => {
                let Some(h) = s
                    .headsets
                    .iter_mut()
                    .find(|h| h.key == *headset || h.name == *headset)
                else {
                    return Err(refused(ApiError::BadArgument, "Такого шолома немає."));
                };
                h.rights.retain(|r| r != "input");
                if *on {
                    h.rights.insert(0, "input".into());
                }
                h.asks_input = false;
            }
            Request::SoundToHeadset { on } => s.sound.to_headset = *on,
            // As the service: only while the headset shares its volume.
            Request::Volume { level } => match &mut s.sound.volume {
                Some(v) => v.level = (*level).min(100),
                None => {
                    return Err(refused(
                        ApiError::Unsupported,
                        "Гучність цього шолома з ПК не змінюється: лише його кнопками.",
                    ));
                }
            },
            Request::SetMic { .. } => {
                return Err(refused(
                    ApiError::Unsupported,
                    "Мікрофон вмикають і вимикають у шоломі.",
                ));
            }
            // The window never asks for one; a made-up PC has no picture.
            Request::Screenshot { .. } => {
                return Err(refused(ApiError::Capture, "Знімка немає."));
            }
            Request::Autostart { on } => s.autostart = Some(*on),
            Request::WindowLook {
                theme,
                palette,
                language,
            } => {
                s.window = WindowLook {
                    theme: *theme,
                    palette: palette.clone(),
                    language: language.clone(),
                }
            }
            Request::ShowSettings | Request::Quit => {}
        }
        Ok(None)
    }
}

fn refused(code: ApiError, message: &str) -> ClientError {
    ClientError::Refused {
        code,
        message: message.into(),
    }
}

impl Client for Mock {
    fn get_state(&self) -> Result<Snapshot, ClientError> {
        let mut i = lock(&self.inner);
        if !i.running {
            return Err(ClientError::NotRunning);
        }
        if i.silent {
            return Err(ClientError::TimedOut);
        }
        if i.old {
            return Err(ClientError::TooOld);
        }
        i.tick();
        Ok(Snapshot {
            revision: i.revision,
            state: Box::new(i.state.clone()),
        })
    }

    fn call(&self, request: &Request) -> Result<Answer, ClientError> {
        let mut i = lock(&self.inner);
        if !i.running {
            return Err(ClientError::NotRunning);
        }
        i.calls.push(request.clone());
        while i.hold_answers && matches!(request, Request::PlaceAround { .. }) {
            i = wait(&self.gate, i);
        }
        if let Some(e) = i.refuse.take() {
            return Err(e);
        }
        let id = i.apply(request)?;
        // As the service: the state with the change goes out before the answer.
        i.publish();
        Ok(Answer {
            id,
            seconds_left: matches!(request, Request::PairNewHeadset).then_some(PAIR_SECONDS),
            revision: i.revision,
            ..Default::default()
        })
    }

    fn watch(&self, sink: Sink) -> Result<(), ClientError> {
        let live = {
            let mut i = lock(&self.inner);
            i.sink = Some(Arc::new(sink));
            i.live
        };
        if live {
            // The pairing window counts down without the window asking.
            let handle = self.handle();
            std::thread::Builder::new()
                .name("mock-clock".into())
                .spawn(move || {
                    loop {
                        std::thread::sleep(Duration::from_millis(500));
                        if Arc::strong_count(&handle.inner) < 2 {
                            return;
                        }
                        handle.tick();
                    }
                })
                .map_err(|e| ClientError::Broken(e.to_string()))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_change_the_state_and_answer_its_revision() {
        let m = Mock::connected();
        let a = m
            .call(&Request::AddMonitor {
                w: 1920,
                h: 1080,
                scale: 125,
            })
            .unwrap();
        let id = a.id.unwrap();
        assert_eq!(a.revision, 2);
        let s = m.state();
        let d = s.display(id).unwrap();
        assert_eq!((d.name.as_str(), d.mode.scale), ("Prostir-4", 125));
        assert_eq!(
            (d.desk, d.state),
            (None, DisplayState::Starting),
            "being placed"
        );
        m.handle().place_new();
        let d = m.state().display(id).unwrap().clone();
        assert!(d.desk.is_some() && d.state == DisplayState::Running);
        m.call(&Request::SetPrimary { id }).unwrap();
        let a = m.call(&Request::Place { id, x: -1920, y: 0 }).unwrap();
        assert_eq!(a.revision, 5);
        assert_eq!(m.state().primary, Some(id));
        assert_eq!(m.state().display(id).unwrap().desk.unwrap().x, -1920);
        m.call(&Request::RemoveMonitor { id }).unwrap();
        assert!(m.state().display(id).is_none());
        assert!(matches!(
            m.call(&Request::RemoveMonitor { id: 4 }),
            Err(ClientError::Refused {
                code: ApiError::UnknownDisplay,
                ..
            })
        ));
        assert!(
            m.call(&Request::Volume { level: 3 })
                .unwrap_err()
                .unsupported()
        );
        assert!(
            m.call(&Request::SetMic { on: false })
                .unwrap_err()
                .unsupported()
        );
        assert!(m.call(&Request::PairNewHeadset).unwrap_err().unsupported());
    }

    #[test]
    fn without_a_headset_monitors_are_kept_for_the_next() {
        let m = Mock::waiting();
        let id = m
            .call(&Request::AddMonitor {
                w: 1920,
                h: 1080,
                scale: 100,
            })
            .unwrap()
            .id
            .unwrap();
        let s = m.state();
        let d = s.display(id).unwrap();
        assert_eq!((d.state, d.desk), (DisplayState::Kept, None));
        assert!(
            m.call(&Request::Place { id, x: 0, y: 0 })
                .unwrap_err()
                .unsupported()
        );
    }

    #[test]
    fn pairing_as_step_6_8_takes_a_right_code_and_closes() {
        let m = Mock::connected().pairing();
        m.call(&Request::PairingCode {
            code: WRONG_CODE.into(),
        })
        .unwrap();
        assert_eq!(m.state().pairing.unwrap().last, Some(PairResult::Wrong));
        m.call(&Request::PairingCode {
            code: "482913".into(),
        })
        .unwrap();
        let s = m.state();
        assert!(s.pairing.is_none());
        assert_eq!(s.headsets.last().unwrap().name, "Quest 3S (2)");
    }

    #[test]
    fn not_running_says_so() {
        let m = Mock::not_running();
        assert_eq!(m.get_state(), Err(ClientError::NotRunning));
        assert_eq!(m.call(&Request::StopPairing), Err(ClientError::NotRunning));
    }
}
