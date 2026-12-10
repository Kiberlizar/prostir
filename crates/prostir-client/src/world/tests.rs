//! Scenarios of the room on the desktop, with the time passed in (step 7, 10.1): the
//! world is told what the PC and the streams say, the menu's actions and the hands, as
//! the app tells it, and what comes out is checked: the places, what is drawn, what a
//! ray hits, the rows for the PC and the files to write.

use prostir_layout::m;
use prostir_layout::space;
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use glam::{Quat, Vec3};
use prostir_proto::state::{
    Display, DisplayId, DisplayKind, DisplayState, Displays, Mode, ReqId, Row,
};

use super::*;
use crate::ids::{DisplayKey, PcId, Thing};
use crate::layout::{Desk, Placement, Ray};
use crate::pending::{PROFILE_STANDS_WITHIN, ProfileSwitch};
use crate::persist::File;
use crate::settings::{Drag, Preset, Settings};

mod catalog;
mod grabs;
mod pointing;
mod property;
mod screens;

const PC: PcId = PcId([7; 8]);
const OTHER_PC: PcId = PcId([8; 8]);

/// Display `n` of the PC of these scenarios.
fn k(n: u32) -> DisplayKey {
    DisplayKey::new(PC, DisplayId(n))
}

fn monitor(n: u32, (w, h): (u32, u32)) -> Display {
    Display {
        id: DisplayId(n),
        kind: DisplayKind::Virtual,
        name: String::new(),
        mode: Mode::new(w, h),
        desk: None,
        state: DisplayState::Running,
    }
}

/// The laptop's own panel, shown.
fn laptop(n: u32) -> Display {
    Display {
        kind: DisplayKind::Physical {
            builtin: true,
            connector: "eDP-1".into(),
            shown: true,
        },
        ..monitor(n, (2880, 1800))
    }
}

fn starting(d: Display) -> Display {
    Display {
        state: DisplayState::Starting,
        ..d
    }
}

fn failed(d: Display) -> Display {
    Display {
        state: DisplayState::Failed {
            error: ErrorCode::OTHER,
            detail: "no".into(),
        },
        ..d
    }
}

const QHD: (u32, u32) = (2560, 1440);

/// Whether two flat faces (place, height) cut into each other (see `space::cut`).
fn flat_cuts(a: &Placement, ah: f32, b: &Placement, bh: f32) -> bool {
    layout::cut(&Face::flat(*a, ah), &Face::flat(*b, bh))
}

/// Three side by side: the scenarios' usual desk.
fn three() -> Vec<Display> {
    vec![monitor(1, QHD), monitor(2, QHD), monitor(3, QHD)]
}

/// The room, the app's settings, the time, the head, and what came out of the world:
/// the rows the PC was told.
struct Sim {
    world: World,
    s: Settings,
    now: Instant,
    head: (Vec3, Vec3),
    pc: PcId,
    arranged: Vec<Vec<Row>>,
    /// The `seq` of each of `arranged`.
    seqs: Vec<u32>,
    /// Every PC told its rows, in order.
    told: Vec<PcId>,
}

impl World {
    /// The first hand that holds nothing takes `thing` (see [`World::hold`]); `None`
    /// also while both hands hold something.
    fn hold_any(&mut self, thing: Thing, s: &Settings) -> Option<Placement> {
        let hand = (0..2).find(|&h| self.held(h).is_none())?;
        self.hold(hand, thing, s)
    }

    /// The hand that holds `thing` lets go of it (see [`World::let_go`]); false when no
    /// hand holds it.
    fn let_go_of(&mut self, thing: Thing, s: &Settings, now: Instant) -> bool {
        match (0..2).find(|&h| self.held(h) == Some(thing)) {
            Some(hand) => self.let_go(hand, s, now),
            None => false,
        }
    }
}

impl Sim {
    /// Started with `layout.txt` holding `text` (none: no file).
    fn new(text: Option<&str>) -> Self {
        Self::on(text, None)
    }

    /// [`Sim::new`] on a headset of `ppd` pixels per degree (`None`: a model not in the
    /// table, the standard size).
    fn on(text: Option<&str>, ppd: Option<f32>) -> Self {
        let desk = text.map_or_else(Desk::default, |t| Desk::parse(t).unwrap().0);
        let s = Settings::default();
        #[expect(
            clippy::disallowed_methods,
            reason = "a test's own starting time; the code under test takes the time as a parameter"
        )]
        let now = Instant::now();
        Self {
            world: World::new(desk, None, true, ppd, &s),
            s,
            now,
            head: (Vec3::ZERO, -Vec3::Z),
            pc: PC,
            arranged: Vec::new(),
            seqs: Vec::new(),
            told: Vec::new(),
        }
    }

    /// A session with the PC begins.
    fn connect(&mut self, pc: PcId) {
        self.pc = pc;
        self.world.connected(pc);
    }

    /// The PC lists `displays`; those gone.
    fn list(&mut self, displays: Vec<Display>) -> Vec<DisplayKey> {
        self.list_answering(displays, 0)
    }

    /// The PC lists `displays`, their `desk` answering its `Arrange` `arranged`.
    fn list_answering(&mut self, displays: Vec<Display>, arranged: u32) -> Vec<DisplayKey> {
        let displays = Displays {
            displays,
            primary: None,
            arranged,
        };
        self.world
            .listed(self.pc, &displays, &self.s, self.head, self.now)
            .to_vec()
    }

    /// A stream of display `n` of the session's PC starts.
    fn stream(&mut self, n: u32, size: (u32, u32)) {
        let key = DisplayKey::new(self.pc, DisplayId(n));
        self.world
            .stream_started(key, size, &self.s, self.head, self.now);
    }

    /// `ms` pass in frames of about 11 ms, each as the app's frame goes: the button
    /// placed, the drawn places eased, the desktop settled, the drawing ordered, the
    /// brightness of focus mode eased.
    fn after(&mut self, ms: u64) {
        let frames = ms.div_ceil(11).max(1);
        let step = Duration::from_millis(ms) / frames as u32;
        for _ in 0..frames {
            self.now += step;
            self.frame(step.as_secs_f32());
        }
    }

    /// One frame of `dt` seconds, at the time it is now.
    fn frame(&mut self, dt: f32) {
        self.world.follow_head(&self.s, dt, self.head);
        self.world.place_button(&self.s);
        self.world.animate(&self.s, dt);
        self.world.settle(&self.s, self.now);
        while let Some((pc, seq, rows)) = self.world.take_arrange() {
            self.told.push(pc);
            if pc == self.pc {
                self.arranged.push(rows);
                self.seqs.push(seq);
            }
        }
        self.world.order_drawing(self.head.0, |_| false);
        self.world.brighten(&self.s, dt, None);
    }

    /// Long enough for everything drawn to arrive where it goes.
    fn settled(&mut self) {
        self.after(2000);
    }

    fn place(&self, key: DisplayKey) -> Placement {
        *self.world.placement(key).unwrap()
    }

    fn drawn(&self, key: DisplayKey) -> Placement {
        *self.world.shown(key).unwrap()
    }

    /// The places of every display, by key.
    fn places(&self) -> BTreeMap<DisplayKey, Placement> {
        self.world.placements.clone()
    }

    /// Connected, with the usual three placed and streaming, everything drawn and the
    /// PC told.
    fn at_desk() -> Self {
        let mut sim = Self::new(None);
        sim.connect(PC);
        sim.list(three());
        for n in 1..=3 {
            sim.stream(n, QHD);
        }
        sim.settled();
        sim
    }
}

/// A ray from the head towards `at`.
fn towards(at: Vec3) -> Ray {
    Ray {
        origin: Vec3::ZERO,
        dir: at.normalize(),
    }
}

fn near(a: &Placement, b: &Placement) -> bool {
    a.position.distance(b.position) < 1e-5
        && a.rotation.dot(b.rotation).abs() > 1.0 - 1e-6
        && (a.width - b.width).abs() < 1e-6
}

fn same_places(a: &BTreeMap<DisplayKey, Placement>, b: &BTreeMap<DisplayKey, Placement>) -> bool {
    a.len() == b.len() && a.iter().all(|(k, p)| b.get(k).is_some_and(|q| near(p, q)))
}

/// Cinema on, then off, through `World::set_cinema` as the app does it (the setting
/// changes after).
fn cinema(sim: &mut Sim, on: bool) {
    sim.world.set_cinema(&sim.s, on, sim.head.1, sim.now);
    sim.s.cinema = on;
}

/// The way the arrangement faces, seen from the head.
fn facing(sim: &Sim) -> f32 {
    layout::facing_yaw(&sim.places(), sim.head.0).unwrap()
}

/// `p` turned round `eye` by `yaw`.
fn turned(p: &Placement, eye: Vec3, yaw: f32) -> Placement {
    let turn = Quat::from_rotation_y(yaw);
    Placement {
        position: eye + turn * (p.position - eye),
        rotation: (turn * p.rotation).normalize(),
        width: p.width,
    }
}

/// A display of the PC itself, shown, where `desk` (x, y, width, height) says it is on
/// the PC's desktop, `size` pixels.
fn pc_display(n: u32, size: (u32, u32), desk: [i32; 4]) -> Display {
    Display {
        kind: DisplayKind::Physical {
            builtin: false,
            connector: format!("DP-{n}"),
            shown: true,
        },
        desk: Some(prostir_proto::state::DeskRect {
            x: desk[0],
            y: desk[1],
            w: desk[2].unsigned_abs(),
            h: desk[3].unsigned_abs(),
        }),
        ..monitor(n, size)
    }
}

/// Displays by number, with their sizes in pixels.
type Sized = Vec<(u32, (u32, u32))>;

/// The monitors and three displays of the PC side by side on its desktop, all
/// streaming and drawn.
fn with_three_pc_displays() -> (Sim, Sized) {
    let mut sim = Sim::new(None);
    sim.connect(PC);
    let pcs = [
        (101, (1920, 1080), [0, 0, 1920, 1080]),
        (102, (2560, 1440), [1920, 0, 2560, 1440]),
        (103, (1920, 1080), [4480, 360, 1920, 1080]),
    ];
    let mut displays = three();
    displays.extend(pcs.iter().map(|&(n, size, desk)| pc_display(n, size, desk)));
    sim.list(displays);
    let mut sizes: Vec<(u32, (u32, u32))> = (1..=3).map(|n| (n, QHD)).collect();
    sizes.extend(pcs.iter().map(|&(n, size, _)| (n, size)));
    for &(n, size) in &sizes {
        sim.stream(n, size);
    }
    sim.settled();
    (sim, sizes)
}

/// No two of `sizes` (number, pixels) cut into each other in the room.
fn none_cut(sim: &Sim, sizes: &[(u32, (u32, u32))]) {
    let height = |p: &Placement, (w, h): (u32, u32)| p.width * h as f32 / w as f32;
    for (i, &(a, ap)) in sizes.iter().enumerate() {
        for &(b, bp) in &sizes[i + 1..] {
            let (pa, pb) = (sim.place(k(a)), sim.place(k(b)));
            assert!(
                !flat_cuts(&pa, height(&pa, ap), &pb, height(&pb, bp)),
                "{a} and {b} cut into each other: {pa:?} {pb:?}"
            );
        }
    }
}

/// What a hand leaves as it lets go of one of the PC's displays moved here by setting
/// its place (see `World::let_go`): the group stays where it stands, seen into the
/// monitors as deep as it is now, no deeper.
fn put_by_hand(sim: &mut Sim) {
    sim.world.pc_by_hand = true;
    sim.world.pc_base = sim.world.pc_depths_now(&sim.s);
}

/// The ids of each row, top to bottom.
fn row_ids(rows: &[Row]) -> Vec<Vec<u32>> {
    rows.iter()
        .map(|r| r.ids().map(|id| id.0).collect())
        .collect()
}

/// `d` as the PC lists it while it is not shown.
fn hidden(d: Display) -> Display {
    match d.kind {
        DisplayKind::Physical {
            builtin, connector, ..
        } => Display {
            kind: DisplayKind::Physical {
                builtin,
                connector,
                shown: false,
            },
            ..d
        },
        _ => d,
    }
}

/// The three displays of the PC of `with_three_pc_displays` (101 to 103) and their
/// sizes in pixels.
fn pc_displays() -> [(u32, (u32, u32), [i32; 4]); 3] {
    [
        (101, (1920, 1080), [0, 0, 1920, 1080]),
        (102, (2560, 1440), [1920, 0, 2560, 1440]),
        (103, (1920, 1080), [4480, 360, 1920, 1080]),
    ]
}

/// `id` taken, moved up by `by` metres in steps, and let go.
fn lifted_by_hand(sim: &mut Sim, id: DisplayKey, by: f32) {
    let thing = Thing::Display(id);
    let from = sim.world.hold_any(thing, &sim.s).expect("taken");
    for step in 1..=10 {
        let mut p = from;
        p.position.y += by * step as f32 / 10.0;
        sim.world.drag(&sim.s, thing, p, sim.head.0);
    }
    sim.world.let_go_of(thing, &sim.s, sim.now);
    sim.settled();
}
