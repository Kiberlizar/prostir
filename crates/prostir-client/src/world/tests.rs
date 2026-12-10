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

mod property;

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

/// Scenario 1. Three monitors of a PC come to the places `layout.txt` has for them, and
/// the PC hears of their rows once they have stood for 0.8 s; never while a monitor is
/// in a hand.
#[test]
fn connecting_puts_monitors_where_the_file_says() {
    // A desk kept by hand: the right monitor raised a little.
    let mut was = Desk::default();
    let mut laid = layout::arrange(
        Preset::Arc,
        &[(k(1), 2560, 1440), (k(2), 2560, 1440), (k(3), 2560, 1440)],
        None,
        &[],
        None,
    );
    laid.get_mut(&k(3)).unwrap().position.y += 0.05;
    let sizes = laid.keys().map(|k| (*k, QHD)).collect();
    was.keep(
        laid.clone(),
        &sizes,
        ((Vec3::ZERO, 0.0), layout::RADIUS, 0.0),
        false,
    );
    let mut text = String::new();
    was.write_text(&mut text);

    let mut sim = Sim::new(Some(&text));
    // Let go anywhere, a monitor stays there (the magnet has scenarios of its own).
    sim.s.magnet = false;
    sim.connect(PC);
    sim.list(three());
    for n in 1..=3 {
        sim.stream(n, QHD);
        // Nothing told while they arrive one by one.
        sim.after(100);
    }
    assert!(same_places(&sim.places(), &laid), "as the file says");
    assert!(
        sim.arranged.is_empty(),
        "not before they stood for a moment"
    );
    sim.after(500);
    assert!(sim.arranged.is_empty());
    sim.after(400);
    assert_eq!(sim.arranged.len(), 1, "told once they stood");
    let ids: Vec<u32> = sim.arranged[0]
        .iter()
        .flat_map(Row::ids)
        .map(|id| id.0)
        .collect();
    assert_eq!(ids, [1, 2, 3]);

    // In a hand, a monitor goes up and down for two seconds: nothing is told.
    sim.arranged.clear();
    let start = sim.world.hold_any(Thing::Display(k(2)), &sim.s).unwrap();
    for i in 0..200 {
        let mut p = sim.world.place(Thing::Display(k(2))).unwrap();
        p.position.y = start.position.y + 0.6 * m::sin((i as f32) * 0.05);
        sim.world.drag(&sim.s, Thing::Display(k(2)), p, sim.head.0);
        sim.after(11);
    }
    assert!(sim.arranged.is_empty(), "never while it is held");
    // Let go well above the others: told once it stood.
    let mut p = sim.world.place(Thing::Display(k(2))).unwrap();
    p.position.y = start.position.y + 0.9;
    sim.world.drag(&sim.s, Thing::Display(k(2)), p, sim.head.0);
    sim.world.let_go_of(Thing::Display(k(2)), &sim.s, sim.now);
    sim.after(700);
    assert!(sim.arranged.is_empty());
    sim.after(200);
    assert_eq!(sim.arranged.len(), 1);
    assert_eq!(sim.arranged[0].len(), 2, "it is a row of its own now");
}

/// Scenario 2. A monitor asked for shows at once as a placeholder where it will be,
/// and takes that place when its picture comes. One without a picture for 15 s goes,
/// and so does one the PC says failed.
#[test]
fn a_new_monitor_takes_its_placeholders_place() {
    let mut sim = Sim::at_desk();
    sim.world
        .adding_started(&sim.s, Some(ReqId(5)), QHD, sim.head.1, sim.now);
    let shown = *sim.world.adding().unwrap();
    assert_eq!(
        shown.thing(),
        Thing::Adding {
            pc: PC,
            req: ReqId(5)
        }
    );
    // The PC made display 4; its list says so before its stream starts.
    sim.world.adding_made(PC, ReqId(5), Some(k(4)));
    let mut list = three();
    list.push(starting(monitor(4, QHD)));
    sim.list(list.clone());
    assert!(
        sim.world.placement(k(4)).is_none(),
        "placed only once it streams"
    );
    sim.stream(4, QHD);
    assert!(
        near(&sim.place(k(4)), &shown.place),
        "where its placeholder was"
    );
    sim.world.adding_due(sim.now, false);
    assert!(sim.world.adding().is_none(), "its picture is there");

    // Display 5 never streams: its placeholder waits 15 s, then goes.
    sim.world
        .adding_started(&sim.s, Some(ReqId(6)), QHD, sim.head.1, sim.now);
    sim.world.adding_made(PC, ReqId(6), Some(k(5)));
    list.push(starting(monitor(5, QHD)));
    sim.list(list.clone());
    let asked = sim.now;
    sim.world
        .adding_due(asked + PLACEHOLDER_FOR - Duration::from_millis(1), false);
    assert!(sim.world.adding().is_some());
    sim.world.adding_due(asked + PLACEHOLDER_FOR, false);
    assert!(sim.world.adding().is_none(), "waited too long");

    // Display 6 could not start: the menu says why, and its placeholder goes.
    sim.world
        .adding_started(&sim.s, Some(ReqId(7)), QHD, sim.head.1, sim.now);
    list.push(failed(monitor(6, QHD)));
    sim.list(list);
    sim.world.adding_due(sim.now, true);
    assert!(sim.world.adding().is_some(), "waits for the PC's answer");
    sim.world.adding_made(PC, ReqId(7), Some(k(6)));
    sim.world.adding_due(sim.now, false);
    assert!(sim.world.adding().is_none(), "failed");

    // Asked, and the request failed before the PC made it (nothing waits for it).
    sim.world
        .adding_started(&sim.s, Some(ReqId(8)), QHD, sim.head.1, sim.now);
    sim.world.adding_due(sim.now, true);
    assert!(sim.world.adding().is_some(), "waits for its answer");
    sim.world.adding_due(sim.now, false);
    assert!(sim.world.adding().is_none(), "the answer was a failure");
}

/// Cinema on, then off, through `World::set_cinema` as the app does it (the setting
/// changes after).
fn cinema(sim: &mut Sim, on: bool) {
    sim.world.set_cinema(&sim.s, on, sim.head.1, sim.now);
    sim.s.cinema = on;
}

/// Scenario 3. Cinema moved about by hand, through the system menu and resized with
/// both hands, and left: the desk arrangement is the one from before cinema, all in
/// one pass too, with nothing read from a file. A profile saved in cinema keeps that
/// desk.
#[test]
fn cinema_leaves_the_desk_as_it_was() {
    let mut sim = Sim::at_desk();
    // Arranged by hand before cinema.
    let mut p = sim.place(k(3));
    p.position += Vec3::new(0.1, 0.2, 0.0);
    sim.world.hold_any(Thing::Display(k(3)), &sim.s);
    sim.world.drag(&sim.s, Thing::Display(k(3)), p, sim.head.0);
    sim.world.let_go_of(Thing::Display(k(3)), &sim.s, sim.now);
    sim.settled();
    let desk = sim.places();
    let profile_at_desk = sim.world.profile(Vec::new(), |_| 100);

    cinema(&mut sim, true);
    sim.settled();
    assert_eq!(sim.world.placements.len(), 1, "one screen");
    let (&screen, _) = sim.world.placements.iter().next().unwrap();
    // Moved by hand, through the system menu, and resized with both hands.
    sim.world.hold_any(Thing::Display(screen), &sim.s);
    let mut p = sim.place(screen);
    p.position += Vec3::new(0.4, 0.3, 0.5);
    sim.world
        .drag(&sim.s, Thing::Display(screen), p, sim.head.0);
    sim.world.cancel_holds(&sim.s);
    sim.world.hold_any(Thing::Display(screen), &sim.s);
    sim.world.resize_start(screen);
    sim.world.resize(&sim.s, 1.0, sim.head.0);
    sim.world.resize_end();
    sim.world.let_go_of(Thing::Display(screen), &sim.s, sim.now);
    sim.settled();
    // Saved as a profile in cinema: the desk.
    let profile_in_cinema = sim.world.profile(Vec::new(), |_| 100);
    assert_eq!(profile_in_cinema.places.len(), 3);
    for (a, b) in profile_in_cinema.places.iter().zip(&profile_at_desk.places) {
        assert!(near(a, b), "the desk, not the cinema view");
    }
    cinema(&mut sim, false);
    assert!(same_places(&sim.places(), &desk), "the desk as it was");

    // All in one pass: on, moved, off.
    cinema(&mut sim, true);
    let (&screen, _) = sim.world.placements.iter().next().unwrap();
    sim.world.hold_any(Thing::Display(screen), &sim.s);
    let mut p = sim.place(screen);
    p.position.x -= 0.7;
    sim.world
        .drag(&sim.s, Thing::Display(screen), p, sim.head.0);
    sim.world.let_go_of(Thing::Display(screen), &sim.s, sim.now);
    cinema(&mut sim, false);
    assert!(same_places(&sim.places(), &desk), "in one pass too");
    assert!(same_places(
        &sim.world.desk().arrangement().placements,
        &desk
    ));
}

/// Scenario 4. The system menu over the app in the middle of a drag: the monitor is let
/// go where it is, and the desk is written once.
#[test]
fn the_system_menu_lets_a_drag_go() {
    let mut sim = Sim::at_desk();
    sim.world.take_saves();
    sim.world.hold_any(Thing::Display(k(1)), &sim.s);
    for _ in 0..10 {
        let mut p = sim.place(k(1));
        p.position.y += 0.01;
        sim.world.drag(&sim.s, Thing::Display(k(1)), p, sim.head.0);
        sim.after(11);
    }
    assert!(
        sim.world.take_saves().is_empty(),
        "nothing kept while it moves"
    );
    let there = sim.place(k(1));
    sim.world.cancel_holds(&sim.s);
    assert!(!sim.world.holding() && !sim.world.holds(Thing::Display(k(1))));
    let mut saves = sim.world.take_saves();
    assert_eq!(
        saves.take().collect::<Vec<_>>(),
        [File::Desk],
        "the desk, once"
    );
    assert!(near(&sim.place(k(1)), &there), "let go where it was");
    sim.settled();
    assert!(near(&sim.place(k(1)), &there), "and it stays");
}

/// Scenario 5. The PC goes away and comes back: the places stay, and the same
/// numbers come back to them. In a session, a monitor gone from the list loses its
/// place; a display of the PC itself keeps it.
#[test]
fn a_disconnect_keeps_the_places() {
    let mut sim = Sim::new(None);
    sim.connect(PC);
    let mut list = three();
    list.push(laptop(9));
    sim.list(list.clone());
    for n in 1..=3 {
        sim.stream(n, QHD);
    }
    sim.stream(9, (2880, 1800));
    sim.settled();
    assert!(
        sim.world.placement(k(9)).is_some(),
        "the laptop screen is placed"
    );
    let before = sim.places();

    sim.world.disconnected(sim.pc);
    for n in [1, 2, 3, 9] {
        sim.world.stream_ended(k(n));
    }
    sim.settled();
    assert!(same_places(&sim.places(), &before), "kept while away");

    sim.connect(PC);
    sim.list(list);
    for n in 1..=3 {
        sim.stream(n, QHD);
    }
    sim.stream(9, (2880, 1800));
    sim.settled();
    assert!(same_places(&sim.places(), &before), "the same places again");

    // Monitor 2 removed, the laptop screen gone from the list too.
    let gone = sim.list(vec![monitor(1, QHD), monitor(3, QHD)]);
    assert_eq!(gone, [k(2)], "a display of the PC itself is not gone");
    assert!(sim.world.placement(k(2)).is_none());
    assert!(
        !sim.world
            .desk()
            .arrangement()
            .placements
            .contains_key(&k(2))
    );
    assert!(near(&sim.place(k(9)), &before[&k(9)]), "it keeps its place");
    assert!(near(&sim.place(k(1)), &before[&k(1)]));
}

/// Scenario 6. A profile switched to: the PC answers with the numbers of its monitors,
/// and each takes the profile's place by its order. A profile without places waits
/// for its monitors to stream, at most 8 s, and is laid out with what streams then.
#[test]
fn a_profile_places_its_monitors_by_their_numbers() {
    let mut sim = Sim::at_desk();
    // Two of them moved about, and the setup saved.
    let mut p = sim.place(k(1));
    p.position += Vec3::new(-0.2, 0.3, 0.1);
    sim.world.hold_any(Thing::Display(k(1)), &sim.s);
    sim.world.drag(&sim.s, Thing::Display(k(1)), p, sim.head.0);
    sim.world.let_go_of(Thing::Display(k(1)), &sim.s, sim.now);
    sim.settled();
    let saved = sim.world.profile(Vec::new(), |_| 100);
    let at_save = sim.places();
    // The profile's monitors go left to right, as the PC has them.
    let order: Vec<DisplayKey> = sim.world.monitors().iter().map(|m| m.0).collect();

    // Switched to: the PC makes three new monitors, 11, 12 and 13.
    sim.world.switch_to(Some((
        PC,
        ProfileSwitch {
            frame: saved.frame,
            rows: saved.rows,
            ..ProfileSwitch::new(ReqId(3), saved.places)
        },
    )));
    assert!(sim.world.switching_with(PC, ReqId(3)));
    assert!(
        !sim.world.switching_with(OTHER_PC, ReqId(3)),
        "another PC's number 3"
    );
    sim.world
        .profile_made(vec![k(11), k(12), k(13)], &sim.s, sim.head.1, sim.now);
    assert!(!sim.world.switching());
    for (new, old) in [11, 12, 13].into_iter().zip(&order) {
        assert!(
            near(&sim.place(k(new)), &at_save[old]),
            "{new} where {old} was"
        );
    }
    sim.list(vec![monitor(11, QHD), monitor(12, QHD), monitor(13, QHD)]);
    for n in 11..=13 {
        sim.stream(n, QHD);
    }
    sim.settled();
    for (new, old) in [11, 12, 13].into_iter().zip(&order) {
        assert!(near(&sim.place(k(new)), &at_save[old]), "and stays there");
    }

    // A profile saved before its monitors had places: laid out once they stream, or
    // after 8 s with what streams then.
    sim.world
        .switch_to(Some((PC, ProfileSwitch::new(ReqId(4), Vec::new()))));
    sim.list(vec![starting(monitor(21, QHD)), starting(monitor(22, QHD))]);
    sim.world
        .profile_made(vec![k(21), k(22)], &sim.s, sim.head.1, sim.now);
    assert!(sim.world.switching(), "it waits for them");
    sim.stream(21, QHD);
    let made = sim.now;
    sim.world.switch_due(
        &sim.s,
        made + PROFILE_STANDS_WITHIN - Duration::from_millis(1),
    );
    assert!(sim.world.switching());
    assert!(sim.world.placement(k(21)).is_none(), "not one by one");
    sim.world.switch_due(&sim.s, made + PROFILE_STANDS_WITHIN);
    assert!(!sim.world.switching());
    assert!(
        sim.world.placement(k(21)).is_some(),
        "laid out with what streams"
    );
    assert!(sim.world.placement(k(22)).is_none());
}

/// Scenario 12. A monitor easing to another place is hit where it is drawn, not where
/// it goes; once it arrived, where it is.
#[test]
fn a_ray_hits_a_monitor_where_it_is_drawn() {
    let mut sim = Sim::at_desk();
    // The first two from the left: swapped, each goes to the other's place, and is
    // drawn on its way.
    let (one, other) = (sim.world.monitors()[0].0, sim.world.monitors()[1].0);
    let (a, b) = (sim.place(one), sim.place(other));
    sim.world.swap(&sim.s, one, 1);
    assert!(near(&sim.place(one), &b) && near(&sim.place(other), &a));
    sim.after(11);
    let drawn = sim.drawn(one);
    assert!(
        drawn.position.distance(a.position) < drawn.position.distance(b.position),
        "on its way"
    );
    let pick = |sim: &Sim, at: Vec3| {
        sim.world
            .pick(towards(at), &sim.s, Pickable::default(), |_| false)
            .map(|t| t.thing)
    };
    assert_eq!(
        pick(&sim, drawn.position),
        Some(Thing::Display(one)),
        "where it is seen"
    );
    assert_eq!(
        pick(&sim, sim.drawn(other).position),
        Some(Thing::Display(other)),
        "where the other is seen"
    );
    // Where it goes, the other one is still seen: that is what is hit.
    assert_eq!(pick(&sim, b.position), Some(Thing::Display(other)));
    // A monitor asked to go is not hit.
    assert_ne!(
        sim.world
            .pick(
                towards(drawn.position),
                &sim.s,
                Pickable::default(),
                |id| id == one
            )
            .map(|t| t.thing),
        Some(Thing::Display(one))
    );
    sim.settled();
    assert_eq!(pick(&sim, b.position), Some(Thing::Display(one)), "arrived");
    assert_eq!(pick(&sim, a.position), Some(Thing::Display(other)));
}

/// What a ray hits first among things as near: the one higher in the compositor's
/// stack (the palm menu, "Attach", the menu, its button, the placeholder, the
/// monitors, the keyboard window). A placeholder in front of a monitor is hit, not
/// the monitor behind.
#[test]
fn of_two_as_near_the_higher_is_hit() {
    let mut sim = Sim::at_desk();
    let button = sim.world.button().expect("under the first monitor");
    let at = |sim: &Sim, can: Pickable| {
        sim.world
            .pick(towards(button.position), &sim.s, can, |_| false)
            .unwrap()
            .thing
    };
    let open = Pickable {
        menu: true,
        attach: None,
    };
    sim.world.menu = Placement {
        width: panel_width(false),
        ..button
    };
    assert_eq!(at(&sim, Pickable::default()), Thing::MenuButton);
    assert_eq!(at(&sim, open), Thing::Menu, "the menu over its button");
    sim.world.set_wrist(Some(button));
    assert_eq!(at(&sim, open), Thing::Wrist, "the palm menu over all");

    // A placeholder right in front of a monitor.
    let mut sim = Sim::at_desk();
    sim.world
        .adding_started(&sim.s, Some(ReqId(9)), QHD, sim.head.1, sim.now);
    let mut adding = *sim.world.adding().unwrap();
    let m = sim.place(k(2));
    adding.place = Placement {
        position: m.position * 0.95,
        ..m
    };
    sim.world.adding = Some(adding);
    let hit = sim
        .world
        .pick(towards(m.position), &sim.s, Pickable::default(), |_| false)
        .unwrap();
    assert_eq!(
        hit.thing,
        Thing::Adding {
            pc: PC,
            req: ReqId(9)
        }
    );
}

/// The keyboard window is drawn over the monitors: where a ray meets it, it is what is
/// hit, even with a monitor nearer on the way; past its edge, the monitor is.
#[test]
fn the_keyboard_window_covers_the_monitors() {
    let mut sim = Sim::at_desk();
    sim.s.keyboard_window = true;
    let m = sim.place(k(2));
    let ahead = m.position.normalize();
    // The window 2 m out along the ray, the monitor at 1 m, both facing the eye.
    sim.world.keyboard = Some(Placement {
        position: ahead * 2.0,
        rotation: layout::facing(ahead * 2.0, Vec3::ZERO),
        width: 0.5,
    });
    let nearer = Placement {
        position: ahead,
        rotation: layout::facing(ahead, Vec3::ZERO),
        ..m
    };
    sim.world.placements.insert(k(2), nearer);
    sim.world.screens.get_mut(&k(2)).unwrap().shown = Some(nearer);
    let pick = |sim: &Sim, ray| {
        sim.world
            .pick(ray, &sim.s, Pickable::default(), |_| false)
            .map(|t| t.thing)
    };
    assert_eq!(pick(&sim, towards(ahead)), Some(Thing::Keyboard));
    // Just past the window's side, still on the monitor.
    let side = nearer.rotation * Vec3::X;
    let past = towards(ahead * 2.0 + side * 0.3);
    assert_eq!(pick(&sim, past), Some(Thing::Display(k(2))));
    sim.s.keyboard_window = false;
    assert_eq!(pick(&sim, towards(ahead)), Some(Thing::Display(k(2))));
}

/// Two monitors overlapping, the one drawn over the other 4 cm further away (a
/// monitor glued over a row stays drawn over it, see `layout::DRAW_HOLD`): where they
/// overlap the person sees the one on top, and that is what the ray and the gaze hit,
/// not the nearer one under it. Window panels, flat, are stacked over curved monitors.
#[test]
fn of_monitors_the_one_on_top_is_hit() {
    let mut sim = Sim::new(None);
    sim.connect(PC);
    let panel = Display {
        kind: DisplayKind::Window {
            title: String::new(),
        },
        ..monitor(3, (1280, 720))
    };
    sim.list(vec![monitor(1, QHD), monitor(2, QHD), panel]);
    for (n, size) in [(1, QHD), (2, QHD), (3, (1280, 720))] {
        sim.stream(n, size);
    }
    sim.settled();
    let flat = |x: f32, z: f32| Placement {
        position: Vec3::new(x, 0.0, z),
        rotation: Quat::IDENTITY,
        width: 1.25,
    };
    let stand = |sim: &mut Sim, n: u32, p: Placement| {
        sim.world.placements.insert(k(n), p);
        sim.world.screens.get_mut(&k(n)).unwrap().shown = Some(p);
    };
    stand(&mut sim, 1, flat(0.0, -1.0));
    stand(&mut sim, 2, flat(0.5, -1.04));
    stand(&mut sim, 3, flat(1.0, -2.0));
    // Through where 1 and 2 overlap.
    let ray = towards(Vec3::new(0.3, 0.0, -1.0));
    let hit = |sim: &Sim| {
        let picked = sim
            .world
            .pick(ray, &sim.s, Pickable::default(), |_| false)
            .map(|t| t.thing);
        let looked = sim
            .world
            .looked_at(ray, &sim.s, false, |_| false)
            .map(|l| Thing::Display(l.0));
        assert_eq!(picked, looked, "the ray and the gaze agree");
        picked
    };
    sim.world.drawn = vec![k(3), k(1), k(2)];
    assert_eq!(
        hit(&sim),
        Some(Thing::Display(k(2))),
        "on top, though further"
    );
    sim.world.drawn = vec![k(3), k(2), k(1)];
    assert_eq!(hit(&sim), Some(Thing::Display(k(1))));
    // A monitor asked to go is not drawn: the one under it is hit.
    assert_eq!(
        sim.world
            .pick(ray, &sim.s, Pickable::default(), |id| id == k(1))
            .map(|t| t.thing),
        Some(Thing::Display(k(2)))
    );

    // Curved monitors: the window panel, flat, is over them, wherever it is drawn.
    sim.s.curve = crate::settings::Curve::Gentle;
    stand(&mut sim, 3, flat(0.3, -1.1));
    sim.world.drawn = vec![k(3), k(2), k(1)];
    assert_eq!(
        hit(&sim),
        Some(Thing::Display(k(3))),
        "the window, over both"
    );
}

/// Of two monitors as straight ahead, the one in front is the one of the smaller
/// number, every time.
#[test]
fn the_monitor_in_front_of_two_as_ahead() {
    let mut sim = Sim::at_desk();
    let ahead = Placement {
        position: Vec3::new(0.0, 0.0, -1.0),
        rotation: Quat::IDENTITY,
        width: 1.25,
    };
    for n in [3, 1, 2] {
        sim.world.placements.insert(k(n), ahead);
    }
    assert_eq!(sim.world.monitor_in_front(sim.head, |_| false), Some(k(1)));
    assert_eq!(
        sim.world.monitor_in_front(sim.head, |id| id == k(1)),
        Some(k(2))
    );
}

/// Scenario 13. Two PCs with a display of the same number: two displays, each with a
/// place of its own, and moving one leaves the other.
#[test]
fn two_pcs_with_one_number_have_two_places() {
    let mut sim = Sim::new(None);
    sim.connect(PC);
    sim.list(vec![monitor(1, QHD)]);
    sim.stream(1, QHD);
    sim.settled();
    let first = sim.place(k(1));
    sim.world.disconnected(sim.pc);
    sim.world.stream_ended(k(1));

    let theirs = DisplayKey::new(OTHER_PC, DisplayId(1));
    sim.connect(OTHER_PC);
    sim.list(vec![monitor(1, QHD)]);
    sim.stream(1, QHD);
    sim.settled();
    assert!(sim.world.placement(theirs).is_some());
    assert!(near(&sim.place(k(1)), &first), "the first PC's kept");
    let mut p = sim.place(theirs);
    p.position.x += 0.8;
    sim.world.hold_any(Thing::Display(theirs), &sim.s);
    sim.world
        .drag(&sim.s, Thing::Display(theirs), p, sim.head.0);
    sim.world.let_go_of(Thing::Display(theirs), &sim.s, sim.now);
    assert!(near(&sim.place(theirs), &p));
    assert!(near(&sim.place(k(1)), &first), "not moved with it");
    let kept = &sim.world.desk().arrangement().placements;
    assert!(
        kept.contains_key(&k(1)) && kept.contains_key(&theirs),
        "both kept"
    );
}

/// Scenario 14 (step 7 note, 10.1), the world's part: two PCs in a session at once each
/// have their own list and are told the rows of their own displays only; one ending
/// leaves the other's list as it is.
#[test]
fn two_pcs_at_once_keep_their_own_desktops() {
    let mut sim = Sim::new(None);
    sim.connect(PC);
    sim.list(vec![monitor(1, QHD), monitor(2, QHD)]);
    sim.stream(1, QHD);
    sim.stream(2, QHD);
    sim.connect(OTHER_PC);
    sim.list(vec![monitor(1, QHD)]);
    sim.stream(1, QHD);
    sim.settled();
    assert_eq!(
        sim.world.pc(),
        Some(PC),
        "the first PC in a session is the main one"
    );
    let mut told = sim.told.clone();
    told.sort();
    told.dedup();
    assert_eq!(told, [PC, OTHER_PC], "each PC told its desktop");
    let theirs = DisplayKey::new(OTHER_PC, DisplayId(1));
    // Each PC's monitors in its own order (the desktop it was told), by PC.
    let all: Vec<DisplayKey> = sim.world.monitors().iter().map(|m| m.0).collect();
    assert_eq!(all.len(), 3);
    assert!(
        all[..2].contains(&k(1)) && all[..2].contains(&k(2)),
        "{all:?}"
    );
    assert_eq!(all[2], theirs);
    // The second ends: the first's displays stay listed and placed.
    sim.world.disconnected(OTHER_PC);
    sim.world.stream_ended(theirs);
    assert_eq!(sim.world.pc(), Some(PC));
    sim.pc = PC;
    let gone = sim.list(vec![monitor(1, QHD), monitor(2, QHD)]);
    assert!(gone.is_empty(), "{gone:?}");
    assert!(sim.world.placement(theirs).is_some(), "its place kept");
    let all: Vec<DisplayKey> = sim.world.monitors().iter().map(|m| m.0).collect();
    assert!(all.len() == 2 && all.iter().all(|m| m.pc == PC), "{all:?}");
}

/// Two PCs number their requests each on their own: an answer of the other PC with
/// the same number neither takes the placeholder's monitor nor ends the profile being
/// switched to.
#[test]
fn answers_are_known_by_their_pc() {
    let mut sim = Sim::new(None);
    sim.connect(OTHER_PC);
    sim.connect(PC);
    sim.list(vec![monitor(1, QHD)]);
    sim.stream(1, QHD);
    sim.settled();
    sim.world
        .adding_started(&sim.s, Some(ReqId(5)), QHD, sim.head.1, sim.now);
    let theirs = DisplayKey::new(OTHER_PC, DisplayId(4));
    // The world's main PC is the first in a session, by number.
    let main = sim.world.pc().unwrap();
    let other = if main == PC { OTHER_PC } else { PC };
    sim.world.adding_made(other, ReqId(5), Some(theirs));
    assert_eq!(
        sim.world.adding().and_then(|a| a.id),
        None,
        "not the other PC's"
    );
    let ours = DisplayKey::new(main, DisplayId(4));
    sim.world.adding_made(main, ReqId(5), Some(ours));
    assert_eq!(sim.world.adding().and_then(|a| a.id), Some(ours));
    sim.world
        .switch_to(Some((main, ProfileSwitch::new(ReqId(7), Vec::new()))));
    sim.world.switch_given_up(other, ReqId(7));
    assert!(
        sim.world.switching(),
        "another PC's request 7 timed out, not ours"
    );
    sim.world.switch_given_up(main, ReqId(7));
    assert!(!sim.world.switching());
}

/// Scenario 16 (step 7 note, 10.1), the world's part: the desktop's arrangement is told
/// once it stood, also with no frame drawn (the headset off the head): the passes of
/// the main loop without frames settle it.
#[test]
fn the_desktop_is_told_without_frames() {
    let mut sim = Sim::new(None);
    sim.connect(PC);
    sim.list(three());
    for n in 1..=3 {
        sim.stream(n, QHD);
    }
    let mut told = None;
    for _ in 0..20 {
        sim.now += Duration::from_millis(100);
        sim.world.settle(&sim.s, sim.now);
        if let Some(t) = sim.world.take_arrange() {
            told = Some(t);
            break;
        }
    }
    let (pc, _, rows) = told.expect("told without a frame");
    assert_eq!(pc, PC);
    assert_eq!(rows.iter().map(|r| r.entries.len()).sum::<usize>(), 3);
}

/// Scenario 17. A monitor moved by a hand is drawn at its new place in the same pass
/// (no frame behind the hand), over the others; and one taken on its way goes on from
/// where it is drawn, not from where it was going.
#[test]
fn a_drag_is_drawn_in_the_same_pass() {
    let mut sim = Sim::at_desk();
    sim.world.hold_any(Thing::Display(k(2)), &sim.s);
    let mut p = sim.place(k(2));
    p.position += Vec3::new(0.0, 0.25, 0.1);
    p.rotation = layout::facing(p.position, sim.head.0);
    sim.world.drag(&sim.s, Thing::Display(k(2)), p, sim.head.0);
    sim.world.animate(&sim.s, 0.011);
    assert!(
        near(&sim.drawn(k(2)), &p),
        "drawn where the hand put it, this pass"
    );
    let order = sim.world.order_drawing(sim.head.0, |_| false);
    assert_eq!(order.last().map(|o| o.1), Some(k(2)), "over the others");
    sim.world.let_go_of(Thing::Display(k(2)), &sim.s, sim.now);

    // Swapped, and taken on the way.
    sim.settled();
    sim.world.swap(&sim.s, k(1), 1);
    sim.after(30);
    let drawn = sim.drawn(k(1));
    assert!(!near(&drawn, &sim.place(k(1))), "still on its way");
    let at = sim.world.hold_any(Thing::Display(k(1)), &sim.s).unwrap();
    assert!(near(&at, &drawn), "taken where it is drawn");
    assert!(near(&sim.place(k(1)), &drawn), "and goes on from there");
    sim.after(11);
    assert!(near(&sim.drawn(k(1)), &drawn), "it does not jump");
}

/// With "All together", a monitor taken on its way takes the others along from
/// where they are drawn too: none of them jumps to where it was going.
#[test]
fn moving_all_from_the_way_nothing_jumps() {
    let mut sim = Sim::at_desk();
    sim.s.drag = Drag::All;
    let (one, other) = (sim.world.monitors()[0].0, sim.world.monitors()[1].0);
    sim.world.swap(&sim.s, one, 1);
    sim.after(30);
    let drawn: BTreeMap<DisplayKey, Placement> = sim
        .world
        .monitors()
        .iter()
        .map(|m| (m.0, sim.drawn(m.0)))
        .collect();
    assert!(!near(&drawn[&other], &sim.place(other)), "on its way too");
    sim.world.hold_any(Thing::Display(one), &sim.s);
    for (k, p) in &drawn {
        assert!(
            near(&sim.place(*k), p),
            "{k}: goes on from where it is drawn"
        );
    }
    // Moved a little: all go along, from where they were seen.
    let mut p = sim.place(one);
    p.position.y += 0.1;
    sim.world.drag(&sim.s, Thing::Display(one), p, sim.head.0);
    sim.world.animate(&sim.s, 0.011);
    for (k, was) in &drawn {
        let now = sim.drawn(*k);
        assert!(
            (now.position - was.position - Vec3::new(0.0, 0.1, 0.0)).length() < 1e-4,
            "{k} moved with it, and only that"
        );
    }
}

/// Where the head looks, `yaw` radians from straight ahead (positive to the left, as
/// the arrangement's center counts it).
fn looking(yaw: f32) -> (Vec3, Vec3) {
    (Vec3::ZERO, Quat::from_rotation_y(yaw) * -Vec3::Z)
}

/// The way the arrangement faces, seen from the head.
fn facing(sim: &Sim) -> f32 {
    layout::facing_yaw(&sim.places(), sim.head.0).unwrap()
}

/// Following the head: turned well away, the arrangement glides after it and is kept
/// once in front again; a small turn leaves it. A monitor let go with the head turned
/// stays there until the head comes back near where the arrangement faces.
#[test]
fn following_the_head() {
    let mut sim = Sim::at_desk();
    sim.s.follow = true;
    let was = facing(&sim);
    sim.head = looking(0.2);
    sim.settled();
    assert!((facing(&sim) - was).abs() < 1e-4, "a small turn leaves it");
    sim.world.take_saves();
    sim.head = looking(1.0);
    sim.settled();
    assert!((facing(&sim) - 1.0).abs() < 0.03, "in front again");
    assert!(sim.world.take_saves().has(File::Desk), "kept where it came");

    // Let go with the head turned away: it waits for the head to come back first.
    sim.head = looking(1.0);
    let id = sim.world.monitors()[0].0;
    sim.world.hold_any(Thing::Display(id), &sim.s);
    sim.head = looking(2.0);
    sim.world.let_go_of(Thing::Display(id), &sim.s, sim.now);
    let stays = facing(&sim);
    sim.settled();
    assert!((facing(&sim) - stays).abs() < 1e-4, "waits for the head");
    sim.head = looking(1.0);
    sim.settled();
    sim.head = looking(2.0);
    sim.settled();
    assert!(
        (facing(&sim) - 2.0).abs() < 0.03,
        "back, and following again"
    );
}

/// Turned and moved: the arrangement is carried in front of the head, its shape as it
/// stood.
#[test]
fn recenter_keeps_the_arrangement_shape() {
    let mut sim = Sim::at_desk();
    let before = sim.places();

    sim.head = (
        Vec3::new(0.3, 0.1, -0.2),
        Quat::from_rotation_y(1.2) * -Vec3::Z,
    );
    sim.world.recenter(&sim.s, sim.head, sim.now);
    assert!((facing(&sim) - 1.2).abs() < 1e-3, "in front of the head");
    let ids: Vec<DisplayKey> = before.keys().copied().collect();
    for a in &ids {
        for b in &ids {
            let was = before[a].position.distance(before[b].position);
            let now = sim.place(*a).position.distance(sim.place(*b).position);
            assert!((was - now).abs() < 1e-4, "the shape kept");
        }
    }
}

/// A profile switched to in cinema: its places become the desk arrangement under the
/// cinema view, and they show once cinema ends.
#[test]
fn a_profile_switched_to_in_cinema() {
    let mut sim = Sim::at_desk();
    let mut p = sim.place(k(1));
    p.position += Vec3::new(0.0, 0.3, 0.0);
    sim.world.hold_any(Thing::Display(k(1)), &sim.s);
    sim.world.drag(&sim.s, Thing::Display(k(1)), p, sim.head.0);
    sim.world.let_go_of(Thing::Display(k(1)), &sim.s, sim.now);
    sim.settled();
    let saved = sim.world.profile(Vec::new(), |_| 100);
    let at_save = sim.places();
    let order: Vec<DisplayKey> = sim.world.monitors().iter().map(|m| m.0).collect();
    sim.world.arrange_all(&sim.s, sim.now);
    sim.settled();

    cinema(&mut sim, true);
    sim.world.switch_to(Some((
        PC,
        ProfileSwitch {
            frame: saved.frame,
            rows: saved.rows,
            ..ProfileSwitch::new(ReqId(3), saved.places)
        },
    )));
    sim.list(vec![monitor(11, QHD), monitor(12, QHD), monitor(13, QHD)]);
    sim.world
        .profile_made(vec![k(11), k(12), k(13)], &sim.s, sim.head.1, sim.now);
    for n in 11..=13 {
        sim.stream(n, QHD);
    }
    sim.settled();
    assert_eq!(sim.world.placements.len(), 1, "still the cinema view");
    let desk = &sim.world.desk().arrangement().placements;
    for (new, old) in [11, 12, 13].into_iter().zip(&order) {
        assert!(near(&desk[&k(new)], &at_save[old]), "kept for the desk");
    }
    cinema(&mut sim, false);
    for (new, old) in [11, 12, 13].into_iter().zip(&order) {
        assert!(
            near(&sim.place(k(new)), &at_save[old]),
            "{new} shown where {old} was"
        );
    }
}

/// A PC forgotten: the places of its displays go, from the desk arrangement too, and
/// so does cinema's pick of one of them; another PC's stay.
#[test]
fn forgetting_a_pc_forgets_its_places() {
    let mut sim = Sim::at_desk();
    let theirs = DisplayKey::new(OTHER_PC, DisplayId(1));
    let p = sim.place(k(1));
    sim.world.placements.insert(theirs, p);
    sim.world.save_layout();
    sim.world.pick_cinema(k(2), &sim.s, sim.now);
    sim.world.take_saves();
    sim.world.forget_pc(PC);
    assert!(sim.world.take_saves().has(File::Desk));
    assert_eq!(
        sim.world.placements.keys().copied().collect::<Vec<_>>(),
        [theirs]
    );
    let desk = sim.world.desk();
    assert_eq!(
        desk.arrangement()
            .placements
            .keys()
            .copied()
            .collect::<Vec<_>>(),
        [theirs]
    );
    assert_eq!(desk.cinema(), None);
}

/// Let go almost against a neighbour, a monitor sticks to it, edge to edge where it
/// was (true: the hand feels it); with the magnet off it stays where it was let go.
#[test]
fn the_magnet_on_letting_go() {
    for magnet in [true, false] {
        let mut sim = Sim::at_desk();
        sim.s.magnet = magnet;
        let id = sim.world.monitors().last().unwrap().0;
        let was = sim.place(id);
        let mut p = was;
        p.position += p.rotation * Vec3::new(0.04, 0.0, 0.0);
        sim.world.hold_any(Thing::Display(id), &sim.s);
        sim.world.drag(&sim.s, Thing::Display(id), p, sim.head.0);
        let stuck = sim.world.let_go_of(Thing::Display(id), &sim.s, sim.now);
        assert_eq!(stuck, magnet);
        let now = sim.place(id);
        if magnet {
            assert!(
                now.position.distance(was.position) < 1e-3,
                "back against it"
            );
        } else {
            assert!(near(&now, &p), "where it was let go");
        }
    }
}

/// The monitors glued to `id` (step 8.5), `id` first.
fn group_of(sim: &mut Sim, id: DisplayKey) -> Vec<DisplayKey> {
    let mut out = Vec::new();
    let w = &mut sim.world;
    layout::glued_group(
        &w.placements,
        &w.sizes,
        w.center.0,
        id,
        &mut w.stick,
        &mut out,
    );
    out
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

/// A row laid out is one group (step 8.5). Its anchor, the PC's main display, carries
/// it: turned round the eye, every one of it goes along as the eye saw it, and let go
/// the row is one group still. Another monitor of the row goes alone, out of the group,
/// and let go back next to it, it sticks to it again.
#[test]
fn the_anchor_carries_its_group() {
    let mut sim = Sim::at_desk();
    // The way that carries a row.
    sim.s.drag = Drag::Row;
    let eye = sim.head.0;
    let all = group_of(&mut sim, k(1));
    assert_eq!(all.len(), 3, "the row is one group: {all:?}");
    let was = sim.places();
    // The main display, else the one nearest the middle.
    let primary = sim.world.anchor_of(&all).expect("an anchor");
    sim.world
        .hold_any(Thing::Display(primary), &sim.s)
        .expect("taken");
    for step in 1..=10 {
        let to = turned(&was[&primary], eye, 0.03 * step as f32);
        sim.world.drag(&sim.s, Thing::Display(primary), to, eye);
    }
    sim.world
        .let_go_of(Thing::Display(primary), &sim.s, sim.now);
    for (id, p) in &was {
        let want = turned(p, eye, 0.3);
        let now = sim.place(*id);
        assert!(
            now.position.distance(want.position) < 1e-3,
            "{id:?} went along: {now:?}, not {want:?}"
        );
    }
    assert_eq!(group_of(&mut sim, k(1)).len(), 3, "glued still");

    // Another monitor of the row goes alone.
    let other = *all.iter().find(|id| **id != primary).unwrap();
    let before = sim.places();
    sim.world
        .hold_any(Thing::Display(other), &sim.s)
        .expect("taken");
    let mut away = before[&other];
    away.position.y += 1.2;
    sim.world.drag(&sim.s, Thing::Display(other), away, eye);
    for (id, p) in &before {
        if *id != other {
            assert!(near(&sim.place(*id), p), "{id:?} stays");
        }
    }
    sim.world.let_go_of(Thing::Display(other), &sim.s, sim.now);
    assert!(
        !group_of(&mut sim, primary).contains(&other),
        "out of the group"
    );
    // Back almost where it was: it sticks again.
    sim.world
        .hold_any(Thing::Display(other), &sim.s)
        .expect("taken");
    let mut back = before[&other];
    back.position += back.rotation * Vec3::new(0.03, 0.01, 0.0);
    sim.world.drag(&sim.s, Thing::Display(other), back, eye);
    assert!(sim.world.let_go_of(Thing::Display(other), &sim.s, sim.now));
    assert!(group_of(&mut sim, primary).contains(&other), "glued again");
}

/// The other hand takes a monitor of the group the first one carries: it comes out of
/// the group and stays in that hand; with "move all together" or the magnet off, a
/// monitor carries no group (the first all, the second only itself).
#[test]
fn the_other_hand_pulls_one_out_of_the_group() {
    let mut sim = Sim::at_desk();
    // The way that carries a row.
    sim.s.drag = Drag::Row;
    let eye = sim.head.0;
    let all = group_of(&mut sim, k(1));
    let primary = sim.world.anchor_of(&all).unwrap();
    let was = sim.places();
    sim.world.hold_any(Thing::Display(primary), &sim.s).unwrap();
    let other = *was.keys().find(|id| **id != primary).unwrap();
    sim.world.hold_any(Thing::Display(other), &sim.s).unwrap();
    let to = turned(&was[&primary], eye, 0.2);
    sim.world.drag(&sim.s, Thing::Display(primary), to, eye);
    assert!(near(&sim.place(other), &was[&other]), "in the other hand");
    let third = *was
        .keys()
        .find(|id| **id != primary && **id != other)
        .unwrap();
    assert!(
        sim.place(third).position.distance(was[&third].position) > 0.1,
        "the rest went along"
    );
    sim.world.cancel_holds(&sim.s);

    // No group is carried with the magnet off, with all together, or with one monitor.
    for (drag, magnet) in [
        (Drag::Row, false),
        (Drag::All, true),
        (Drag::One, true),
        (Drag::One, false),
    ] {
        let mut sim = Sim::at_desk();
        sim.s.drag = drag;
        sim.s.magnet = magnet;
        sim.world.hold_any(Thing::Display(primary), &sim.s).unwrap();
        assert!(sim.world.grabs.iter().all(|g| g.group.is_empty()));
    }
}

/// Both hands let go, or the hands are no longer the app's (`cancel_holds`): neither
/// keeps anything of its hold, not the group it carried, where it took its monitor, a
/// resize or a carry on after it. One hand holds a row's anchor and carries the row,
/// the other takes one of the row out, makes it wider and carries it on round the eye.
#[test]
fn hands_that_let_go_keep_nothing_of_the_hold() {
    for cancel in [false, true] {
        let mut sim = Sim::at_desk();
        sim.s.drag = Drag::Row;
        let eye = sim.head.0;
        let all = group_of(&mut sim, k(1));
        let anchor = sim.world.anchor_of(&all).unwrap();
        let other = *all.iter().find(|id| **id != anchor).unwrap();
        sim.world.hold_any(Thing::Display(anchor), &sim.s).unwrap();
        let from = sim.world.hold_any(Thing::Display(other), &sim.s).unwrap();
        let wider = Placement {
            width: from.width * 1.2,
            ..from
        };
        sim.world.drag(&sim.s, Thing::Display(other), wider, eye);
        for i in 1..=10 {
            let p = turned(&sim.place(other), eye, 0.02 * i as f32);
            sim.world.drag(&sim.s, Thing::Display(other), p, eye);
            sim.frame(0.011);
        }
        let g = &sim.world.grabs;
        assert!(
            !g[0].group.is_empty() && !g[0].same_size.is_empty(),
            "the row"
        );
        assert!(g[1].taken.is_some_and(|t| t.1), "resized");
        assert!(g[1].sized_at.is_some() || g[1].paused, "carried on");
        // Carried on far enough for a few frames: counted, or long enough that the
        // resize waits.
        assert!(g[1].paused || g[1].carried_for > 0.0, "counted");
        if cancel {
            sim.world.cancel_holds(&sim.s);
        } else {
            sim.world.let_go_of(Thing::Display(other), &sim.s, sim.now);
            sim.world.let_go_of(Thing::Display(anchor), &sim.s, sim.now);
        }
        for grab in &sim.world.grabs {
            assert_eq!(*grab, HandGrab::default(), "cancel {cancel}");
        }
    }
}

/// The magnet gives a monitor its neighbour's size (step 8.5) only when the hand moved
/// it there: taken and let go where it stands, or resized with both hands, it keeps
/// its own, and a row never creeps to the size of one of it.
#[test]
fn the_magnet_resizes_only_a_monitor_moved_to_its_neighbour() {
    let mut sim = Sim::at_desk();
    let eye = sim.head.0;
    let all = group_of(&mut sim, k(1));
    let anchor = sim.world.anchor_of(&all).unwrap();
    let id = *all.iter().find(|id| **id != anchor).unwrap();
    let standard = sim.place(id).width;
    // Resized with both hands, 8 % wider (its neighbours' size is within 15 %).
    sim.world.hold_any(Thing::Display(id), &sim.s).unwrap();
    sim.world.resize_start(id).unwrap();
    sim.world.resize(&sim.s, standard * 1.08, eye);
    sim.world.resize_end();
    sim.world.let_go_of(Thing::Display(id), &sim.s, sim.now);
    sim.settled();
    let wider = sim.place(id).width;
    assert!((wider - standard * 1.08).abs() < 1e-4, "kept: {wider}");
    // Taken and let go where it stands, again and again: as it is.
    for _ in 0..3 {
        sim.world.hold_any(Thing::Display(id), &sim.s).unwrap();
        sim.world.let_go_of(Thing::Display(id), &sim.s, sim.now);
        sim.settled();
        assert!((sim.place(id).width - wider).abs() < 1e-4, "in place");
    }
    for other in all.iter().filter(|o| **o != id) {
        assert!(
            (sim.place(*other).width - standard).abs() < 1e-4,
            "the row as it was"
        );
    }
    // Moved along the row it is glued to: its own size still.
    let home = sim.place(id);
    let mut p = home;
    p.position.y += 0.03;
    sim.world.hold_any(Thing::Display(id), &sim.s).unwrap();
    sim.world.drag(&sim.s, Thing::Display(id), p, eye);
    sim.world.let_go_of(Thing::Display(id), &sim.s, sim.now);
    sim.settled();
    assert!((sim.place(id).width - wider).abs() < 1e-4, "glued already");
    // Taken away from the row, then back next to it: their size.
    p.position.y += 1.2;
    sim.world.hold_any(Thing::Display(id), &sim.s).unwrap();
    sim.world.drag(&sim.s, Thing::Display(id), p, eye);
    sim.world.let_go_of(Thing::Display(id), &sim.s, sim.now);
    sim.settled();
    sim.world.hold_any(Thing::Display(id), &sim.s).unwrap();
    p.position.y = home.position.y + 0.02;
    sim.world.drag(&sim.s, Thing::Display(id), p, eye);
    assert!(sim.world.let_go_of(Thing::Display(id), &sim.s, sim.now));
    assert!(
        (sim.place(id).width - standard).abs() < 1e-3,
        "their size: {}",
        sim.place(id).width
    );
}

/// A group carried never takes one of it into a monitor outside it: where one would
/// go through it, the group stays where it was (step 8.5).
#[test]
fn a_group_carried_goes_into_no_other_monitor() {
    let mut sim = Sim::at_desk();
    // The way that carries a row.
    sim.s.drag = Drag::Row;
    let eye = sim.head.0;
    let all = group_of(&mut sim, k(1));
    let anchor = sim.world.anchor_of(&all).unwrap();
    let others: Vec<DisplayKey> = all.iter().copied().filter(|id| *id != anchor).collect();
    let (out, under) = (others[0], others[1]);
    // One of the row taken out of it, a metre over another of it: where that one goes
    // when the row is carried up.
    let mut lifted = sim.place(under);
    lifted.position.y += 1.0;
    sim.world.placements.insert(out, lifted);
    sim.settled();
    let was = sim.places();
    sim.world.hold_any(Thing::Display(anchor), &sim.s).unwrap();
    let carried: Vec<DisplayKey> = sim
        .world
        .grabs
        .iter()
        .flat_map(|g| &g.group)
        .copied()
        .collect();
    assert!(carried.contains(&under) && !carried.contains(&out));
    let mut p = was[&anchor];
    for _ in 0..20 {
        p.position.y += 0.05;
        sim.world.drag(&sim.s, Thing::Display(anchor), p, eye);
    }
    sim.world.let_go_of(Thing::Display(anchor), &sim.s, sim.now);
    let o = sim.place(out);
    let h = |p: &Placement| p.width * 1440.0 / 2560.0;
    for f in &carried {
        let q = sim.place(*f);
        assert!(!flat_cuts(&q, h(&q), &o, h(&o)), "{f:?} went into {out:?}");
    }
}

/// Locked (step 8.5): no monitor is taken by a hand, the menu and the keyboard window
/// are, and "Line up" from the menu moves monitors still.
#[test]
fn locked_takes_no_monitor() {
    let mut sim = Sim::at_desk();
    sim.s.locked = true;
    for n in 1..=3 {
        assert_eq!(sim.world.hold_any(Thing::Display(k(n)), &sim.s), None);
    }
    assert!(!sim.world.holding());
    assert!(sim.world.hold_any(Thing::Menu, &sim.s).is_some());
    sim.world.let_go_of(Thing::Menu, &sim.s, sim.now);
    sim.world.keyboard_here(sim.head);
    assert!(sim.world.hold_any(Thing::Keyboard, &sim.s).is_some());
    sim.world.let_go_of(Thing::Keyboard, &sim.s, sim.now);
    let mut p = sim.place(k(2));
    p.position.y += 0.2;
    sim.world.placements.insert(k(2), p);
    sim.world.tidy_up(&sim.s, sim.now);
    assert!(
        sim.place(k(2)).position.distance(p.position) > 0.1,
        "lined up"
    );
}

/// The chosen layout chosen again lays the monitors out by it anew, as choosing it
/// does: a monitor moved by hand goes back to its place in the layout.
#[test]
fn the_chosen_layout_again_lays_out_anew() {
    let mut sim = Sim::at_desk();
    sim.world.preset_chosen(&sim.s, sim.now);
    let laid = sim.places();
    let mut p = sim.place(k(1));
    p.position += Vec3::new(0.2, 0.4, 0.1);
    sim.world.hold_any(Thing::Display(k(1)), &sim.s);
    sim.world.drag(&sim.s, Thing::Display(k(1)), p, sim.head.0);
    sim.world.let_go_of(Thing::Display(k(1)), &sim.s, sim.now);
    assert!(!same_places(&sim.places(), &laid));
    sim.world.preset_chosen(&sim.s, sim.now);
    assert!(same_places(&sim.places(), &laid), "laid out anew");
}

/// Laid out anew, what the hands held is let go (the app's grabs follow it).
#[test]
fn laying_out_lets_go() {
    let mut sim = Sim::at_desk();
    sim.world.hold_any(Thing::Display(k(1)), &sim.s);
    sim.world.hold_any(Thing::Menu, &sim.s);
    sim.world.tidy_up(&sim.s, sim.now);
    assert!(!sim.world.holding());
    sim.world.hold_any(Thing::Display(k(3)), &sim.s);
    sim.world.arrange_all(&sim.s, sim.now);
    assert!(!sim.world.holding());
    // A monitor gone from the list is let go; the other hand keeps the menu.
    sim.world.hold_any(Thing::Display(k(3)), &sim.s);
    sim.world.hold_any(Thing::Menu, &sim.s);
    sim.list(vec![monitor(1, QHD), monitor(2, QHD)]);
    assert!(!sim.world.holds(Thing::Display(k(3))));
    assert!(sim.world.holds(Thing::Menu));
}

/// The keyboard window lies flat wherever a hand takes it; on a wall a monitor stays
/// parallel to it; with "move all together" the rest goes along.
#[test]
fn dragging_keeps_the_rules() {
    let mut sim = Sim::at_desk();
    let head = sim.head.0;
    let keyboard = sim.world.keyboard_here(sim.head);
    sim.world.hold_any(Thing::Keyboard, &sim.s);
    let mut p = keyboard;
    p.position += Vec3::new(0.2, 0.1, 0.0);
    p.rotation = Quat::IDENTITY;
    sim.world.drag(&sim.s, Thing::Keyboard, p, head);
    let now = sim.world.keyboard().unwrap();
    assert!(now.rotation.dot(lying_flat(now.position, head)).abs() > 1.0 - 1e-6);
    sim.world.take_saves();
    sim.world.let_go_of(Thing::Keyboard, &sim.s, sim.now);
    assert!(sim.world.take_saves().has(File::Keyboard));

    sim.s.drag = Drag::All;
    let others = (sim.place(k(1)), sim.place(k(3)));
    let mut p = sim.place(k(2));
    p.position.y += 0.3;
    sim.world.hold_any(Thing::Display(k(2)), &sim.s);
    sim.world.drag(&sim.s, Thing::Display(k(2)), p, head);
    assert!((sim.place(k(1)).position.y - others.0.position.y - 0.3).abs() < 1e-5);
    assert!((sim.place(k(3)).position.y - others.1.position.y - 0.3).abs() < 1e-5);
    sim.world.let_go_of(Thing::Display(k(2)), &sim.s, sim.now);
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

/// Whether `a` and `b` (`a_px`, `b_px` pixels: their shape) cover each other as seen
/// from in front: near enough the same plane, and their rectangles overlapping by more
/// than a hair.
fn cover(a: &Placement, a_px: (u32, u32), b: &Placement, b_px: (u32, u32)) -> bool {
    let (ah, bh) = (
        a.width * a_px.1 as f32 / a_px.0 as f32,
        b.width * b_px.1 as f32 / b_px.0 as f32,
    );
    // `b`'s corners on `a`'s plane.
    let corners = [(-1.0, -1.0), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)].map(|(x, y)| {
        let at = b.position + b.rotation * Vec3::new(x * b.width / 2.0, y * bh / 2.0, 0.0);
        a.rotation.inverse() * (at - a.position)
    });
    let (mut x0, mut x1, mut y0, mut y1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
    for c in &corners {
        (x0, x1, y0, y1) = (x0.min(c.x), x1.max(c.x), y0.min(c.y), y1.max(c.y));
    }
    let eps = 1e-4;
    corners.iter().all(|c| c.z.abs() < 0.3)
        && x1 > -a.width / 2.0 + eps
        && x0 < a.width / 2.0 - eps
        && y1 > -ah / 2.0 + eps
        && y0 < ah / 2.0 - eps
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

/// No two of `sizes` (number, pixels) cover each other.
fn none_covers(sim: &Sim, sizes: &[(u32, (u32, u32))]) {
    for (i, &(a, ap)) in sizes.iter().enumerate() {
        for &(b, bp) in &sizes[i + 1..] {
            assert!(
                !cover(&sim.place(k(a)), ap, &sim.place(k(b)), bp),
                "{a} and {b} cover each other: {:?} {:?}",
                sim.place(k(a)),
                sim.place(k(b))
            );
        }
    }
}

/// No two of `sizes` (number, pixels) seen over each other from the eye, by more than
/// a hundredth of the smaller one across and up.
fn none_seen_over(sim: &Sim, sizes: &[(u32, (u32, u32))]) {
    use prostir_layout::space::{Monitor, PixelSize, overlaps, see};
    let frame = layout::frame(sim.world.center, sim.world.tilt);
    let all: Vec<Monitor<u32>> = sizes
        .iter()
        .map(|&(n, (w, h))| Monitor {
            id: n,
            px: PixelSize::new(w, h),
            placement: sim.place(k(n)),
        })
        .collect();
    let seen = see(&frame, &all);
    for (i, a) in seen.iter().enumerate() {
        for b in &seen[i + 1..] {
            assert!(
                !overlaps(a, b, 0.01),
                "{} and {} seen over each other: {a:?} {b:?}",
                a.id,
                b.id
            );
        }
    }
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

/// The PC's displays glued to each other on its desktop stand a little apart in the
/// headset, never over each other; "Line up" takes them along with the first of them
/// and leaves no monitor covering any.
#[test]
fn the_pcs_displays_stand_apart_and_line_up_along() {
    let (mut sim, sizes) = with_three_pc_displays();
    none_covers(&sim, &sizes);
    let (a, b) = (sim.place(k(101)), sim.place(k(102)));
    let side = a.rotation * Vec3::X;
    let gap =
        (b.position - b.rotation * Vec3::X * b.width / 2.0 - (a.position + side * a.width / 2.0))
            .dot(side);
    assert!(gap > 0.0 && gap < 0.01, "glued, a hair apart: {gap}");
    // A monitor pushed down over them, then "Line up": the group is seen whole, and
    // cuts into nothing.
    let mut low = sim.place(k(2));
    low.position.y -= 0.35;
    sim.world.placements.insert(k(2), low);
    sim.world.tidy_up(&sim.s, sim.now);
    sim.settled();
    let (monitors, pcs) = sizes.split_at(3);
    let hidden = pcs_hidden(&sim, pcs, monitors);
    assert!(hidden.iter().all(|h| h.1 == 0.0), "hidden: {hidden:?}");
    none_cut(&sim, &sizes);
}

/// Displays that show one desktop cloned (the same place on it) stand side by side,
/// never on top of each other.
#[test]
fn cloned_displays_stand_side_by_side() {
    let mut sim = Sim::new(None);
    sim.connect(PC);
    let mut displays = three();
    displays.push(pc_display(101, (1920, 1080), [0, 0, 1920, 1080]));
    displays.push(pc_display(102, (1920, 1080), [0, 0, 1920, 1080]));
    sim.list(displays);
    let mut sizes: Vec<(u32, (u32, u32))> = (1..=3).map(|n| (n, QHD)).collect();
    sizes.extend([(101, (1920, 1080)), (102, (1920, 1080))]);
    for &(n, size) in &sizes {
        sim.stream(n, size);
    }
    sim.settled();
    none_covers(&sim, &sizes);
    let (a, b) = (sim.place(k(101)), sim.place(k(102)));
    assert!((a.position.y - b.position.y).abs() < 1e-4, "side by side");
}

/// A display of the PC moved by hand stays where it was put when another one starts
/// showing; the new one stands next to it as the group has it.
#[test]
fn a_display_moved_by_hand_stays_when_another_comes() {
    let mut sim = Sim::new(None);
    sim.connect(PC);
    let first = pc_display(101, (1920, 1080), [0, 0, 1920, 1080]);
    let second = pc_display(102, (1920, 1080), [1920, 0, 1920, 1080]);
    let mut displays = three();
    displays.push(first.clone());
    sim.list(displays);
    for n in 1..=3 {
        sim.stream(n, QHD);
    }
    sim.stream(101, (1920, 1080));
    sim.settled();
    // Moved by hand, down and to the left.
    let mut moved = sim.place(k(101));
    moved.position += Vec3::new(-0.5, -0.1, 0.0);
    sim.world.placements.insert(k(101), moved);
    put_by_hand(&mut sim);
    let mut displays = three();
    displays.extend([first, second]);
    sim.list(displays);
    sim.stream(102, (1920, 1080));
    sim.settled();
    assert!(near(&sim.place(k(101)), &moved), "where it was put");
    let (a, b) = (sim.place(k(101)), sim.place(k(102)));
    let local = a.rotation.inverse() * (b.position - a.position);
    assert!(
        local.x > a.width * 0.9 && local.y.abs() < 1e-3,
        "beside it: {local:?}"
    );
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

/// A monitor that could not start and never had a place (it stays in the list,
/// failed) does not hold the desktop up: a monitor moved by hand is still told.
#[test]
fn a_failed_monitor_never_placed_does_not_hold_the_desktop_up() {
    let mut sim = Sim::new(None);
    sim.s.magnet = false;
    sim.connect(PC);
    sim.list(vec![monitor(1, QHD), monitor(2, QHD)]);
    sim.stream(1, QHD);
    sim.stream(2, QHD);
    sim.settled();
    sim.list(vec![
        monitor(1, QHD),
        monitor(2, QHD),
        failed(monitor(3, QHD)),
    ]);
    sim.settled();
    sim.arranged.clear();
    // Monitor 2 put well above monitor 1, by hand.
    let mut p = sim.place(k(1));
    p.position.y += 1.0;
    sim.world.hold_any(Thing::Display(k(2)), &sim.s);
    sim.world.drag(&sim.s, Thing::Display(k(2)), p, sim.head.0);
    sim.world.let_go_of(Thing::Display(k(2)), &sim.s, sim.now);
    sim.settled();
    assert!(sim.world.placement(k(3)).is_none(), "never placed");
    let told = sim.arranged.last().map(|r| row_ids(r));
    assert_eq!(told, Some(vec![vec![2], vec![1]]), "the PC is told");
}

/// A monitor the PC paused (its lock screen) keeps its place and stream, and says
/// why until the PC lists it running again.
#[test]
fn a_paused_monitor_keeps_its_place_and_says_why() {
    use prostir_proto::state::ErrorCode;
    let mut sim = Sim::new(None);
    sim.connect(PC);
    sim.list(vec![monitor(1, QHD), monitor(2, QHD)]);
    sim.stream(1, QHD);
    sim.stream(2, QHD);
    sim.settled();
    let before = sim.place(k(2));
    let paused = Display {
        state: DisplayState::Paused {
            error: ErrorCode::LOCKED,
        },
        ..monitor(2, QHD)
    };
    assert!(
        sim.list(vec![monitor(1, QHD), paused]).is_empty(),
        "none gone"
    );
    sim.settled();
    assert_eq!(sim.world.paused(k(2)), Some(ErrorCode::LOCKED));
    assert_eq!(sim.world.paused(k(1)), None);
    assert_eq!(sim.place(k(2)).position, before.position, "in its place");
    sim.list(vec![monitor(1, QHD), monitor(2, QHD)]);
    assert_eq!(sim.world.paused(k(2)), None);
}

/// "Add" pressed twice before the first new monitor's picture comes: each new monitor
/// gets a place of its own next to the others, and the placeholder still waiting moves
/// out of the way of the one placed first.
#[test]
fn two_monitors_added_at_once_each_get_a_place() {
    let mut sim = Sim::new(None);
    sim.connect(PC);
    sim.list(vec![monitor(1, QHD), monitor(2, QHD)]);
    sim.stream(1, QHD);
    sim.stream(2, QHD);
    sim.settled();
    let gaze = sim.head.1;
    sim.world
        .adding_started(&sim.s, Some(ReqId(1)), QHD, gaze, sim.now);
    sim.world
        .adding_started(&sim.s, Some(ReqId(2)), QHD, gaze, sim.now);
    sim.world.adding_made(PC, ReqId(1), Some(k(3)));
    sim.world.adding_made(PC, ReqId(2), Some(k(4)));
    let mut list = vec![monitor(1, QHD), monitor(2, QHD), monitor(3, QHD)];
    sim.list(list.clone());
    sim.stream(3, QHD);
    let waiting = sim.world.adding().expect("the second one waits").place;
    assert!(
        !cover(&sim.place(k(3)), QHD, &waiting, QHD),
        "its placeholder is where the first one went"
    );
    list.push(monitor(4, QHD));
    sim.list(list);
    sim.stream(4, QHD);
    sim.settled();
    none_covers(&sim, &[(1, QHD), (2, QHD), (3, QHD), (4, QHD)]);
}

/// Two monitors side by side, the right one raised by hand, a step at a time, until it
/// shares only a third of its height with the other: still one row, as the PC has it
/// (a monitor leaves its row only once clearly moved out of it). The rows the PC was
/// told, top to bottom.
fn raised_beside() -> (Sim, Vec<Vec<u32>>) {
    let mut sim = Sim::new(None);
    sim.s.magnet = false;
    sim.connect(PC);
    sim.list(vec![monitor(1, QHD), monitor(2, QHD)]);
    sim.stream(1, QHD);
    sim.stream(2, QHD);
    sim.settled();
    let h = sim.world.height_of(k(2));
    for _ in 0..13 {
        let mut p = sim.place(k(2));
        p.position.y += h * 0.05;
        sim.world.hold_any(Thing::Display(k(2)), &sim.s);
        sim.world.drag(&sim.s, Thing::Display(k(2)), p, sim.head.0);
        sim.world.let_go_of(Thing::Display(k(2)), &sim.s, sim.now);
        sim.settled();
    }
    let rows = row_ids(sim.arranged.last().expect("told"));
    assert_eq!(rows.len(), 1, "one row: {rows:?}");
    (sim, rows)
}

/// The link drops and comes back with nothing moved: the PC is told its desktop again,
/// the same rows (they are kept, as those it had, through the reconnect).
#[test]
fn a_reconnect_keeps_the_rows() {
    let (mut sim, rows) = raised_beside();
    let places = sim.places();
    sim.world.disconnected(PC);
    sim.world.stream_ended(k(1));
    sim.world.stream_ended(k(2));
    sim.arranged.clear();
    sim.connect(PC);
    sim.list(vec![monitor(1, QHD), monitor(2, QHD)]);
    sim.stream(1, QHD);
    sim.stream(2, QHD);
    sim.settled();
    assert!(same_places(&sim.places(), &places), "nothing moved");
    let told = sim.arranged.last().map(|r| row_ids(r));
    assert_eq!(told, Some(rows), "told again, the same rows");
}

/// The app starts again with what `layout.txt` keeps: the PC is told the rows it had.
#[test]
fn a_restart_keeps_the_rows() {
    let (sim, rows) = raised_beside();
    let mut text = String::new();
    sim.world.desk().write_text(&mut text);
    let mut again = Sim::new(Some(&text));
    again.connect(PC);
    again.list(vec![monitor(1, QHD), monitor(2, QHD)]);
    again.stream(1, QHD);
    again.stream(2, QHD);
    again.settled();
    assert!(
        same_places(&again.places(), &sim.places()),
        "where they were"
    );
    let told = again.arranged.last().map(|r| row_ids(r));
    assert_eq!(told, Some(rows), "the same rows");
}

/// Monitors of different widths moved left or right ("Move" in the menu): the two
/// swapped stand edge to edge where the pair stood, neither over the other or over a
/// neighbour.
#[test]
fn swapping_monitors_of_different_widths_keeps_them_apart() {
    let sizes = [(1, (3440, 1440)), (2, (1920, 1080)), (3, QHD)];
    for (first, delta) in [(0, 1), (1, 1), (2, -1), (1, -1)] {
        let mut sim = Sim::new(None);
        sim.connect(PC);
        sim.list(sizes.iter().map(|&(n, s)| monitor(n, s)).collect());
        for &(n, s) in &sizes {
            sim.stream(n, s);
        }
        sim.settled();
        let order: Vec<DisplayKey> = sim.world.monitors().iter().map(|m| m.0).collect();
        sim.world.swap(&sim.s, order[first], delta);
        none_seen_over(&sim, &sizes);
        none_cut(&sim, &sizes);
    }
}

/// A monitor comes back at a larger resolution under the same number (the PC changed
/// it): the same size of a pixel, so it is wider, and its neighbours in the row move
/// out of its way; none is over another.
#[test]
fn a_monitor_grown_pushes_its_neighbours_clear() {
    for n in 1..=3 {
        let mut sim = Sim::at_desk();
        sim.world.stream_ended(k(n));
        let mut list = three();
        list[n as usize - 1] = monitor(n, (3840, 2160));
        sim.list(list);
        sim.stream(n, (3840, 2160));
        sim.settled();
        let mut sizes = vec![(1, QHD), (2, QHD), (3, QHD)];
        sizes[n as usize - 1].1 = (3840, 2160);
        assert!(
            (sim.place(k(n)).width - 1.875).abs() < 1e-4,
            "as large a pixel"
        );
        none_seen_over(&sim, &sizes);
        none_cut(&sim, &sizes);
    }
}

/// Every monitor of `ns` has its middle in view, and none goes through another.
fn all_in_view(sim: &Sim, ns: &[u32], what: &str) {
    let at = (sim.world.center, sim.world.tilt);
    for (i, &a) in ns.iter().enumerate() {
        assert!(layout::in_view(&sim.place(k(a)), at), "{what}: {a} in view");
        for &b in &ns[i + 1..] {
            let (pa, pb) = (sim.place(k(a)), sim.place(k(b)));
            let (ha, hb) = (sim.world.height_of(k(a)), sim.world.height_of(k(b)));
            assert!(!flat_cuts(&pa, ha, &pb, hb), "{what}: {a} goes through {b}");
        }
    }
}

/// The owner's report of 2026-11-25: a 5120x1440 monitor added to three went right over
/// the head, and stayed there through "Line up" (its row of its own kept as the rows
/// the PC has, in `layout.txt` too) and the preset. Now it goes into the row, which
/// makes room; put back over the head by hand, "Line up" brings it into the row again,
/// after a restart as well; and so does the preset.
#[test]
fn a_wide_monitor_is_always_brought_into_view() {
    const WIDE: (u32, u32) = (5120, 1440);
    let mut sim = Sim::at_desk();
    let before = sim.places();
    let mut list = three();
    list.push(monitor(4, WIDE));
    sim.list(list.clone());
    sim.stream(4, WIDE);
    sim.settled();
    all_in_view(&sim, &[1, 2, 3, 4], "added");
    let rows = row_ids(sim.arranged.last().expect("told"));
    assert_eq!(rows.len(), 1, "into the row: {rows:?}");
    // Where it went before, right over the head, the others where they were.
    let over = prostir_layout::circle::on_cylinder(0.0, 0.67, 2.5, 1.25 * 1.001);
    sim.world.placements.extend(before);
    sim.world.placements.insert(k(4), over);
    sim.world.save_layout();
    sim.settled();
    let rows = row_ids(sim.arranged.last().expect("told"));
    assert_eq!(rows, [vec![4], vec![2, 1, 3]], "a row of its own");
    let mut text = String::new();
    sim.world.desk().write_text(&mut text);
    sim.world.tidy_up(&sim.s, sim.now);
    sim.settled();
    all_in_view(&sim, &[1, 2, 3, 4], "lined up");
    let rows = row_ids(sim.arranged.last().expect("told"));
    assert_eq!(rows.len(), 1, "lined up into the row: {rows:?}");
    // The app started again with that arrangement and its rows.
    let mut again = Sim::new(Some(&text));
    again.connect(PC);
    again.list(list.clone());
    for (n, size) in [(1, QHD), (2, QHD), (3, QHD), (4, WIDE)] {
        again.stream(n, size);
    }
    again.settled();
    assert!(!layout::in_view(
        &again.place(k(4)),
        (again.world.center, again.world.tilt)
    ));
    again.world.tidy_up(&again.s, again.now);
    again.settled();
    all_in_view(&again, &[1, 2, 3, 4], "lined up after a restart");
    // And the preset.
    again.world.preset_chosen(&again.s, again.now);
    again.settled();
    all_in_view(&again, &[1, 2, 3, 4], "the preset");
}

/// A 5120x1440 monitor added to three goes into the row, whose monitors make room only
/// once its picture comes: till then its placeholder waits where it covers none of
/// them and goes through none (not on the seam it will take, over two of them).
#[test]
fn a_wide_monitor_waits_where_it_covers_nothing() {
    const WIDE: (u32, u32) = (5120, 1440);
    let mut sim = Sim::at_desk();
    sim.world
        .adding_started(&sim.s, Some(ReqId(1)), WIDE, sim.head.1, sim.now);
    let waiting = *sim.world.adding().expect("a placeholder");
    assert!(waiting.into_row, "into the row once it comes");
    let at = (sim.world.center, sim.world.tilt);
    let sizes: Vec<(DisplayKey, u32, u32)> = (1..=3).map(|n| (k(n), QHD.0, QHD.1)).collect();
    assert!(
        !layout::covers_any(
            &sim.world.placements,
            &sizes,
            k(4),
            WIDE,
            &waiting.place,
            (at, None)
        ),
        "the placeholder covers none of the three"
    );
    sim.world.adding_made(PC, ReqId(1), Some(k(4)));
    let mut list = three();
    list.push(monitor(4, WIDE));
    sim.list(list);
    sim.stream(4, WIDE);
    sim.settled();
    all_in_view(&sim, &[1, 2, 3, 4], "added");
    let rows = row_ids(sim.arranged.last().expect("told"));
    assert_eq!(rows.len(), 1, "into the row: {rows:?}");
}

/// Monitors 1 and 2 of `lower` (sizes) and 3 and 4 of `upper` laid out by `preset` as
/// it stacked rows before 2026-11-25: on the circle of 1.1 m, each row centred ahead,
/// the upper one standing on the lower one as seen; in the preset's frame.
fn stacked_before(sim: &mut Sim, preset: Preset, lower: [(u32, u32); 2], upper: [(u32, u32); 2]) {
    use prostir_layout::circle::{angular_width, clear_of, on_cylinder};
    let sizes: Vec<(u32, (u32, u32))> = (1..).zip(lower.into_iter().chain(upper)).collect();
    sim.connect(PC);
    sim.list(sizes.iter().map(|&(n, size)| monitor(n, size)).collect());
    for &(n, size) in &sizes {
        sim.stream(n, size);
    }
    sim.settled();
    sim.s.preset = preset;
    sim.world.preset_chosen(&sim.s, sim.now);
    sim.settled();
    let metres = |(w, h): (u32, u32)| {
        (
            w as f32 * layout::METRES_PER_PIXEL,
            h as f32 * layout::METRES_PER_PIXEL,
        )
    };
    let radius = layout::RADIUS;
    let y = if preset == Preset::Overhead {
        0.0
    } else {
        -0.08
    };
    let row = |sizes: [(u32, u32); 2], bottom: f32| {
        let a = sizes.map(|s| angular_width(metres(s).0, radius));
        let start = -(a[0] + a[1]) / 2.0;
        [start + a[0] / 2.0, start + a[0] + a[1] / 2.0]
            .into_iter()
            .zip(sizes)
            .map(|(yaw, s)| {
                let (w, h) = metres(s);
                (on_cylinder(yaw, bottom + h / 2.0, w, radius), h)
            })
            .collect::<Vec<_>>()
    };
    // The lower row's tops on one line, the primary's (none: the tallest) at `y`.
    let tallest = lower.map(|s| metres(s).1).into_iter().fold(0.0, f32::max);
    let low: Vec<(Placement, f32)> = row(lower, y - tallest / 2.0)
        .into_iter()
        .map(|(p, h)| {
            let top = y + tallest / 2.0;
            let mut p = p;
            p.position.y = top - h / 2.0;
            (p, h)
        })
        .collect();
    let shelf = y + tallest / 2.0;
    let high = row(upper, shelf);
    let bottom = clear_of(&high, &low).map_or(shelf, |c| c.max(shelf));
    let high = row(upper, bottom);
    let frame = layout::frame(sim.world.center, sim.world.tilt);
    for (n, (p, _)) in (1..).zip(low.into_iter().chain(high)) {
        sim.world.placements.insert(k(n), frame.place(p));
    }
    sim.world.save_layout();
    sim.settled();
}

/// The owner's report of 2026-11-25: two rows of two as the preset stacked them before,
/// the upper one standing on the lower one as seen, its middle out of view: four
/// 3440x1440 on an arc; three 3440x1440 and a 2560x1440 on an arc; three 3440x1440 and a
/// 1920x1080 overhead. "Line up" takes the whole arrangement a little further away:
/// every monitor in view, the same two rows, every seam closed as seen still closed,
/// nothing going through anything.
#[test]
fn line_up_brings_a_row_over_the_head_into_view() {
    const ULTRA: (u32, u32) = (3440, 1440);
    for (preset, top) in [
        (Preset::Arc, ULTRA),
        (Preset::Arc, QHD),
        (Preset::Overhead, (1920, 1080)),
    ] {
        let case = format!("{preset:?} with {top:?}");
        let mut sim = Sim::new(None);
        stacked_before(&mut sim, preset, [ULTRA; 2], [ULTRA, top]);
        let at = (sim.world.center, sim.world.tilt);
        assert!(
            !layout::in_view(&sim.place(k(3)), at),
            "{case}: the upper row out of view"
        );
        let rows = row_ids(sim.arranged.last().expect("told"));
        assert_eq!(rows, [vec![3, 4], vec![1, 2]], "{case}");
        let glued = sim.world.glued_now();
        assert!(!glued.is_empty(), "{case}: glued {glued:?}");
        let laid = sim.world.sizes.clone();
        let meeting = layout::meeting_pairs(&sim.world.placements, &laid, at, 1.5e-3);
        let before = layout::seam_gaps(&sim.world.placements, &laid, at, &meeting);
        sim.world.tidy_up(&sim.s, sim.now);
        sim.settled();
        all_in_view(&sim, &[1, 2, 3, 4], &case);
        let rows = row_ids(sim.arranged.last().expect("told"));
        assert_eq!(rows, [vec![3, 4], vec![1, 2]], "{case}: the same rows");
        assert!(sim.world.radius > layout::RADIUS, "{case}: further away");
        let after = layout::seam_gaps(&sim.world.placements, &laid, at, &meeting);
        for ((pair, was), now) in meeting.iter().zip(&before).zip(&after) {
            let (p, u) = (pair.0.id.0, pair.1.id.0);
            let (Some(was), Some(now)) = (was, now) else {
                panic!("{case}: {u} and {p} no longer one over the other");
            };
            assert!(
                now - was < 5e-4,
                "{case}: the seam of {u} and {p} opens: {was} to {now}"
            );
        }
    }
}

/// A 3840x2160 added to a 3440x1440, beside which it has no room: over it on its circle
/// it would stand out of view (the middle of a flat ultrawide comes close to the eye,
/// and a tall monitor resting on it stands high). It goes over it further away, in
/// view, resting on it as seen; its placeholder waits there too. Nothing cuts.
#[test]
fn a_monitor_added_over_a_row_is_in_view() {
    const ULTRA: (u32, u32) = (3440, 1440);
    let mut sim = Sim::new(None);
    sim.connect(PC);
    const UHD: (u32, u32) = (3840, 2160);
    let mut list = vec![monitor(1, ULTRA)];
    sim.list(list.clone());
    sim.stream(1, ULTRA);
    sim.settled();
    sim.world
        .adding_started(&sim.s, Some(ReqId(1)), UHD, sim.head.1, sim.now);
    let waiting = *sim.world.adding().expect("a placeholder");
    let at = (sim.world.center, sim.world.tilt);
    assert!(
        layout::in_view(&waiting.place, at),
        "the placeholder in view"
    );
    sim.world.adding_made(PC, ReqId(1), Some(k(2)));
    list.push(monitor(2, UHD));
    sim.list(list);
    sim.stream(2, UHD);
    sim.settled();
    all_in_view(&sim, &[1, 2], "added");
    let rows = row_ids(sim.arranged.last().expect("told"));
    assert_eq!(rows.len(), 2, "over the row: {rows:?}");
    assert!(
        layout::seam_gaps(
            &sim.world.placements,
            &sim.world.sizes,
            at,
            &sim.world.glued_now()
        )
        .iter()
        .all(|g| g.is_some_and(|g| g.abs() < 1e-3)),
        "resting on the row as seen"
    );
}

#[cfg(feature = "preview")]
use crate::clarity::{Filter, MonitorSize};

/// How many of the headset's pixels (25 a degree) a pixel of `n`'s stream takes at its
/// middle, where
/// it is placed, seen from the eye.
fn scale_of(sim: &Sim, n: u32) -> f32 {
    sim.world.shown_scale(k(n)).expect("worked out")
}

/// On a headset of 25 pixels a degree the first monitors are made 1:1: two QHD side by
/// side on the circle of
/// 1.1 m, each pixel one of the headset's at its middle, so larger than the standard
/// size; on a headset not in the table, the standard size as before.
#[test]
fn the_first_monitors_are_made_one_to_one() {
    let mut sim = Sim::on(None, Some(25.0));
    sim.connect(PC);
    sim.list(vec![monitor(1, QHD), monitor(2, QHD)]);
    for n in 1..=2 {
        sim.stream(n, QHD);
    }
    sim.settled();
    let mut standard = Sim::new(None);
    standard.connect(PC);
    standard.list(vec![monitor(1, QHD), monitor(2, QHD)]);
    for n in 1..=2 {
        standard.stream(n, QHD);
    }
    standard.settled();
    for n in 1..=2 {
        let (p, was) = (sim.place(k(n)), standard.place(k(n)));
        assert!(
            (scale_of(&sim, n) - 1.0).abs() < 0.01,
            "{}",
            scale_of(&sim, n)
        );
        assert!(p.width > was.width * 1.1, "{} {}", p.width, was.width);
        // The edges stay 1.1 m from the eye (around it): larger, not nearer.
        let edge = p.position + p.rotation * Vec3::X * p.width / 2.0;
        let around = Vec3::new(edge.x, 0.0, edge.z).length();
        assert!((around - layout::RADIUS).abs() < 1e-3, "{around}");
        assert_eq!(standard.world.shown_scale(k(n)), None, "not known");
        assert_eq!(standard.world.layer_quality(k(n)), Quality::SUPER_SAMPLED);
        // Shown at 1:1: neither supersampled nor sharpened.
        assert_eq!(sim.world.layer_quality(k(n)), Quality::NEITHER);
    }
}

/// The owner's desk (two QHD and a QHD standing on end, the first the primary display;
/// with the laptop's own display under it and without) laid out by the preset on a
/// headset of 25 pixels a degree: no monitor smaller than the standard size shows it,
/// and without the lid the row as large as fits around the user (0.93 of the
/// headset's pixels, the standard size 0.77 and 0.67).
#[test]
fn the_preset_never_makes_a_monitor_smaller_than_the_standard_size() {
    let start = |ppd, lid: bool| {
        let mut sim = Sim::on(None, ppd);
        sim.connect(PC);
        let mut displays = vec![monitor(1, QHD), monitor(2, QHD), monitor(3, (1440, 2560))];
        if lid {
            displays.push(laptop(9));
        }
        let displays = Displays {
            displays,
            primary: Some(DisplayId(1)),
            arranged: 0,
        };
        sim.world
            .listed(sim.pc, &displays, &sim.s, sim.head, sim.now);
        for n in 1..=2 {
            sim.stream(n, QHD);
        }
        sim.stream(3, (1440, 2560));
        if lid {
            sim.stream(9, (2880, 1800));
        }
        sim.settled();
        sim.world.preset_chosen(&sim.s, sim.now);
        sim.settled();
        sim
    };
    for lid in [false, true] {
        let (sim, standard) = (start(Some(25.0), lid), start(None, lid));
        for (n, w) in [(1, 2560), (2, 2560), (3, 1440)] {
            let was = clarity::shown(&standard.place(k(n)), w, Vec3::ZERO, None, 25.0);
            let now = scale_of(&sim, n);
            assert!(now >= was - 1e-3, "{lid} {n}: {now}, standard {was}");
            assert!(lid || (0.9..1.0).contains(&now), "{n}: {now}");
        }
    }
}

/// A monitor the person placed (here as `layout.txt` keeps it, at the standard size)
/// stays exactly where and as large as it was when the headset makes new ones 1:1: the
/// new one goes beside it, as large to the eye as it (the same scale), and nothing else
/// moves. Its layer keeps both filters: it is shown smaller than 0.9.
#[test]
fn a_monitor_placed_by_hand_is_left_as_it_is() {
    let mut was = Desk::default();
    let mut laid = layout::arrange(Preset::Arc, &[(k(1), 2560, 1440)], None, &[], None);
    let p = laid.get_mut(&k(1)).unwrap();
    p.position.x += 0.2;
    p.width *= 0.9;
    let sizes = laid.keys().map(|k| (*k, QHD)).collect();
    was.keep(
        laid.clone(),
        &sizes,
        ((Vec3::ZERO, 0.0), layout::RADIUS, 0.0),
        false,
    );
    let mut text = String::new();
    was.write_text(&mut text);
    let mut sim = Sim::on(Some(&text), Some(25.0));
    sim.connect(PC);
    sim.list(vec![monitor(1, QHD)]);
    sim.stream(1, QHD);
    sim.settled();
    assert!(near(&sim.place(k(1)), &laid[&k(1)]), "as it was kept");
    let kept = sim.place(k(1));
    let scale = scale_of(&sim, 1);
    assert!(scale < 0.9, "{scale}");
    assert_eq!(sim.world.layer_quality(k(1)), Quality::SUPER_SAMPLED);
    // A new monitor of another size comes.
    sim.list(vec![monitor(1, QHD), monitor(2, (1920, 1080))]);
    sim.stream(2, (1920, 1080));
    sim.settled();
    assert_eq!(sim.place(k(1)), kept, "untouched");
    // New ones are made at the scale it is shown at (not the standard size: it was
    // made smaller by hand), as much smaller than their own size as it is than its own.
    let made = sim.world.sized.others;
    let layout::Size::Seen { scale: at, .. } = made else {
        panic!("{made:?}");
    };
    assert!((at - scale).abs() < 1e-4, "{at} {scale}");
    let own = |w: u32, h: u32| made.metres(space::PixelSize::new(w, h), 1.1).0;
    let new = sim.place(k(2)).width / own(1920, 1080);
    let beside = kept.width / own(2560, 1440);
    assert!((new - beside).abs() < 1e-4, "{new} beside {beside}");
}

/// "For development": each size lays the monitors out again at once (1:1, the main one
/// only, 0.85, standard), and "Reset" puts them back where they were; the filters
/// follow the choices with the next frame.
#[cfg(feature = "preview")]
#[test]
fn the_sizes_for_development_and_reset() {
    let mut sim = Sim::on(None, Some(25.0));
    sim.connect(PC);
    sim.list(three());
    for n in 1..=3 {
        sim.stream(n, QHD);
    }
    sim.settled();
    let before = sim.places();
    assert!(!sim.world.can_reset_size());
    let dev = *sim.world.dev();
    let set = |sim: &mut Sim, size| {
        sim.world.set_dev(&sim.s, Dev { size, ..dev }, sim.now);
        sim.settled();
    };
    use prostir_layout::space::PixelSize;
    let made_at = |scale| {
        layout::Size::Seen { ppd: 25.0, scale }
            .metres(PixelSize::new(QHD.0, QHD.1), 1.1)
            .0
    };
    set(&mut sim, MonitorSize::Scale85);
    for n in 1..=3 {
        assert!((sim.place(k(n)).width - made_at(0.85)).abs() < 1e-5);
    }
    set(&mut sim, MonitorSize::Standard);
    let standard: Vec<f32> = (1..=3).map(|n| sim.place(k(n)).width).collect();
    assert!(
        standard
            .iter()
            .all(|w| (w - 2560.0 * layout::METRES_PER_PIXEL).abs() < 1e-5)
    );
    set(&mut sim, MonitorSize::MainOnly);
    let main = sim.world.primary().map_or(2, |k| k.id.0);
    for n in 1..=3 {
        let w = sim.place(k(n)).width;
        if n == main {
            assert!(w > standard[0] && w <= made_at(1.0) + 1e-5, "{n}: {w}");
        } else {
            assert!((w - standard[0]).abs() < 1e-5, "{n}: {w}");
        }
    }
    assert!(sim.world.can_reset_size());
    sim.world.reset_size(&sim.s, sim.head.1, sim.now);
    sim.settled();
    assert!(same_places(&sim.places(), &before), "back as it was");
    assert_eq!(sim.world.dev().size, MonitorSize::default());
    assert!(!sim.world.can_reset_size());
    // The filters: forced on and off over the rule.
    let forced = Dev {
        super_sampling: Filter::On,
        sharpening: Filter::Off,
        ..*sim.world.dev()
    };
    sim.world.set_dev(&sim.s, forced, sim.now);
    sim.after(20);
    assert_eq!(
        sim.world.layer_quality(k(1)),
        Quality {
            super_sampling: true,
            sharpening: false
        }
    );
}

/// A desk kept at the standard size (here by a build before 1:1) stays at it on a
/// headset that makes new monitors 1:1: the PC's own display shown is laid under it at
/// the standard size, and stays so when the curve changes (which lays it out again);
/// new monitors beside it get the standard size too.
#[test]
fn a_standard_desk_from_the_file_keeps_the_standard_size() {
    let mut was = Desk::default();
    let laid = layout::arrange(
        Preset::Arc,
        &[(k(1), 2560, 1440), (k(2), 2560, 1440)],
        None,
        &[],
        None,
    );
    let sizes = laid.keys().map(|k| (*k, QHD)).collect();
    was.keep(
        laid,
        &sizes,
        ((Vec3::ZERO, 0.0), layout::RADIUS, 0.0),
        false,
    );
    let mut text = String::new();
    was.write_text(&mut text);
    let run = |ppd| {
        let mut sim = Sim::on(Some(&text), ppd);
        sim.connect(PC);
        sim.list(vec![monitor(1, QHD), monitor(2, QHD), laptop(9)]);
        for n in 1..=2 {
            sim.stream(n, QHD);
        }
        sim.stream(9, (2880, 1800));
        sim.settled();
        assert_eq!(sim.world.sized, layout::Sizes::default(), "{ppd:?}");
        let lid = sim.place(k(9));
        sim.s.curve = crate::settings::Curve::Gentle;
        sim.world.curve_chosen(&sim.s);
        sim.settled();
        sim.s.curve = crate::settings::Curve::Flat;
        sim.world.curve_chosen(&sim.s);
        sim.settled();
        assert!(near(&sim.place(k(9)), &lid), "{ppd:?}: the lid as it was");
        assert_eq!(sim.world.sized, layout::Sizes::default());
        lid
    };
    let (standard, one) = (run(None), run(Some(25.0)));
    assert!(near(&standard, &one), "{standard:?} {one:?}");
}

/// Step 8.3: whatever a hand does to a monitor (anywhere, any size, a few hundred
/// random drags, the same every run), it stands within the bounds after (or, laid out
/// outside them by the app, no further out than it was), or where it was if the
/// bounds would have put it into another; a resize with both hands keeps it within
/// them where it stands.
#[test]
fn a_hand_keeps_monitors_within_the_bounds() {
    let mut sim = Sim::at_desk();
    // The way that carries a row.
    sim.s.drag = Drag::Row;
    let head = sim.head.0;
    let bounds = layout::Bounds::default();
    let aspect = 1440.0 / 2560.0;
    let mut rng = crate::test_rng::Rng(11);
    let mut f = move || rng.unit();
    let mut kept = 0;
    for step in 0..300 {
        let id = k(1 + (f() * 3.0) as u32 % 3);
        let thing = Thing::Display(id);
        if sim.world.hold_any(thing, &sim.s).is_none() {
            continue;
        }
        let was = sim.place(id);
        let to = Vec3::new(f() * 16.0 - 8.0, f() * 8.0 - 4.0, f() * 16.0 - 8.0);
        let p = Placement {
            position: head + to,
            rotation: layout::facing(head + to, head),
            width: f() * 10.0,
        };
        sim.world.drag(&sim.s, thing, p, head);
        let now = sim.place(id);
        let loose = bounds.loosened_for(&was, aspect, head);
        kept += usize::from(now == was);
        assert!(
            now == was || layout::within(&now, aspect, head, None, &loose),
            "step {step}: {p:?} came to {now:?} from {was:?}"
        );
        if f() < 0.3 && sim.world.resize_start(id).is_some() {
            // The other hand on it too: wider than the bounds let it be.
            sim.world.resize(&sim.s, 20.0, head);
            let resized = sim.place(id);
            let loose = bounds.loosened_for(&now, aspect, head);
            assert!(layout::within(&resized, aspect, head, None, &loose));
            assert_eq!(resized.position, now.position, "where it stood");
            sim.world.resize_end();
        }
        sim.world.let_go_of(thing, &sim.s, sim.now);
        sim.after(20);
    }
    assert!(kept < 150, "mostly moved: {kept} kept");
}

/// A monitor carried in front of another (hiding it, as the hand put it) and pulled
/// nearer than the bounds let it be stops at the bound, rather than staying where it
/// was a frame ago: only trouble the bounds themselves would make keeps it there.
#[test]
fn carried_in_front_of_another_it_stops_at_the_bound() {
    let mut sim = Sim::at_desk();
    let head = sim.head.0;
    let thing = Thing::Display(k(2));
    sim.world.hold_any(thing, &sim.s).expect("taken");
    let one = sim.place(k(1));
    let toward = (one.position - head).normalize();
    let at = |d: f32| Placement {
        position: head + toward * d,
        rotation: layout::facing(head + toward * d, head),
        width: 0.6,
    };
    sim.world.drag(&sim.s, thing, at(0.7), head);
    let before = sim.place(k(2));
    assert!(
        before.position.distance(at(0.7).position) < 1e-4,
        "in front of 1"
    );
    sim.world.drag(&sim.s, thing, at(0.2), head);
    let d = sim.place(k(2)).position.distance(head);
    assert!((d - 0.35).abs() < 2e-3, "stopped at the bound: {d}");
}

// ---- Profiles and the PC's own displays ----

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

/// The PC made the profile's monitors again, 11 to 13, as it does for every switch; its
/// own displays are listed as `shown` says (and stream when they are).
fn made_again(sim: &mut Sim, shown: bool) -> Sized {
    let mut displays: Vec<Display> = (11..=13).map(|n| monitor(n, QHD)).collect();
    let mut sizes: Sized = (11..=13).map(|n| (n, QHD)).collect();
    for (n, size, desk) in pc_displays() {
        let d = pc_display(n, size, desk);
        displays.push(if shown { d } else { hidden(d) });
        sizes.push((n, size));
    }
    sim.list(displays);
    sizes
}

/// What a switch makes of the PC's own displays: a profile saved with three monitors
/// and the PC's three displays (the mirror) moved to a place of their own, then the
/// arrangement laid out afresh by the preset; switched to, the mirror stands where it
/// was saved, in the same snapshot as the monitors, with none cutting another.
/// Without those places in the profile (saved before them) the mirror stays where it
/// is, which does not cut the monitors here.
#[test]
fn a_profile_puts_the_mirror_where_it_was_saved() {
    let (mut sim, _) = with_three_pc_displays();
    // The mirror moved to the right by hand, as a group; nothing else.
    for (n, ..) in pc_displays() {
        let mut p = sim.place(k(n));
        p.position += Vec3::new(0.35, -0.08, 0.0);
        sim.world.placements.insert(k(n), p);
    }
    sim.world.save_layout();
    sim.settled();
    let shown: Vec<DisplayKey> = pc_displays().iter().map(|d| k(d.0)).collect();
    let saved = sim.world.profile(shown, |_| 100);
    assert_eq!(saved.shown_places.len(), 3, "a place for each");
    let at_save = sim.places();
    // Another arrangement: the preset lays all of it out again, the mirror under the
    // primary monitor, not where it was saved.
    sim.world.arrange_all(&sim.s, sim.now);
    sim.settled();
    assert!(
        !near(&sim.place(k(102)), &at_save[&k(102)]),
        "the preset puts it elsewhere"
    );
    // The profile's monitors go left to right, as the PC has them.
    let order: Vec<DisplayKey> = sim.world.monitors().iter().map(|m| m.0).collect();

    sim.world.switch_to(Some((
        PC,
        ProfileSwitch {
            frame: saved.frame,
            rows: saved.rows.clone(),
            shown_places: saved.shown_places.clone(),
            ..ProfileSwitch::new(ReqId(3), saved.places.clone())
        },
    )));
    let sizes = made_again(&mut sim, true);
    sim.world
        .profile_made(vec![k(11), k(12), k(13)], &sim.s, sim.head.1, sim.now);
    assert!(!sim.world.switching());
    for (new, old) in [11, 12, 13].into_iter().zip(&order) {
        assert!(
            near(&sim.place(k(new)), &at_save[old]),
            "monitor {new} where {old} was: {:?} {:?}",
            sim.place(k(new)),
            at_save[old]
        );
    }
    for (n, ..) in pc_displays() {
        assert!(
            near(&sim.place(k(n)), &at_save[&k(n)]),
            "mirror {n} where it was saved"
        );
    }
    // Streams of the new monitors come; nothing moves, nothing cuts.
    for &(n, size) in &sizes[..3] {
        sim.stream(n, size);
    }
    sim.settled();
    for (n, ..) in pc_displays() {
        assert!(near(&sim.place(k(n)), &at_save[&k(n)]), "and stays");
    }
    none_cut(&sim, &sizes);

    // An older profile (no places for its displays): the mirror stays where it is,
    // here under the monitors, where they do not stand in it.
    let before = sim.place(k(102));
    sim.world.switch_to(Some((
        PC,
        ProfileSwitch {
            frame: saved.frame,
            rows: saved.rows.clone(),
            ..ProfileSwitch::new(ReqId(4), saved.places)
        },
    )));
    sim.world
        .profile_made(vec![k(11), k(12), k(13)], &sim.s, sim.head.1, sim.now);
    sim.settled();
    assert!(near(&sim.place(k(102)), &before), "left where it was");
    none_cut(&sim, &sizes);
}

/// A display of the PC the profile shows that is not shown now has its place waiting:
/// it takes it when its stream starts, not another one. Where the monitors stand by
/// then it must not stand in one either.
#[test]
fn a_display_shown_only_later_takes_its_place_when_it_appears() {
    let (mut sim, _) = with_three_pc_displays();
    let shown: Vec<DisplayKey> = pc_displays().iter().map(|d| k(d.0)).collect();
    let saved = sim.world.profile(shown, |_| 100);
    let at_save = sim.places();
    // Now only 101 is shown; the others are put aside (the PC stops their streams).
    sim.world.arrange_all(&sim.s, sim.now);
    sim.settled();
    sim.world.switch_to(Some((
        PC,
        ProfileSwitch {
            frame: saved.frame,
            rows: saved.rows.clone(),
            shown_places: saved.shown_places.clone(),
            ..ProfileSwitch::new(ReqId(3), saved.places)
        },
    )));
    let mut displays: Vec<Display> = (11..=13).map(|n| monitor(n, QHD)).collect();
    for (n, size, desk) in pc_displays() {
        let d = pc_display(n, size, desk);
        displays.push(if n == 101 { d } else { hidden(d) });
    }
    sim.list(displays);
    sim.stream(11, QHD);
    sim.stream(12, QHD);
    sim.stream(13, QHD);
    sim.world.stream_ended(k(102));
    sim.world.stream_ended(k(103));
    sim.world
        .profile_made(vec![k(11), k(12), k(13)], &sim.s, sim.head.1, sim.now);
    sim.settled();
    // The display that streams has its place; the others wait with theirs.
    for n in [101, 102, 103] {
        assert!(
            near(&sim.place(k(n)), &at_save[&k(n)]),
            "{n} at its saved place"
        );
    }
    // The PC shows them; their streams start.
    let mut displays: Vec<Display> = (11..=13).map(|n| monitor(n, QHD)).collect();
    displays.extend(
        pc_displays()
            .into_iter()
            .map(|(n, size, desk)| pc_display(n, size, desk)),
    );
    sim.list(displays);
    sim.stream(102, (2560, 1440));
    sim.stream(103, (1920, 1080));
    sim.settled();
    for n in [101, 102, 103] {
        assert!(near(&sim.place(k(n)), &at_save[&k(n)]), "{n} where saved");
    }
    let sizes: Sized = vec![
        (11, QHD),
        (12, QHD),
        (13, QHD),
        (101, (1920, 1080)),
        (102, (2560, 1440)),
        (103, (1920, 1080)),
    ];
    none_cut(&sim, &sizes);
}

/// A display of the profile that the PC does not have now (unplugged for good, or
/// forgotten by it) is skipped: no place is made for it, the others take theirs, and
/// the profile keeps the place it has for it.
#[test]
fn a_display_the_pc_no_longer_has_is_skipped() {
    let (mut sim, _) = with_three_pc_displays();
    let mut shown: Vec<DisplayKey> = pc_displays().iter().map(|d| k(d.0)).collect();
    let saved_all = sim.world.profile(shown.clone(), |_| 100);
    let at_save = sim.places();
    // A fourth display of the profile that the PC never lists again.
    let gone = k(150);
    shown.push(gone);
    let mut profile = saved_all.clone();
    profile.shown.push(gone);
    profile
        .shown_places
        .push((gone, saved_all.shown_places[0].1));
    sim.world.arrange_all(&sim.s, sim.now);
    sim.settled();
    sim.world.switch_to(Some((
        PC,
        ProfileSwitch {
            frame: profile.frame,
            rows: profile.rows.clone(),
            shown_places: profile.shown_places.clone(),
            ..ProfileSwitch::new(ReqId(3), profile.places.clone())
        },
    )));
    made_again(&mut sim, true);
    sim.world
        .profile_made(vec![k(11), k(12), k(13)], &sim.s, sim.head.1, sim.now);
    assert!(sim.world.placement(gone).is_none(), "skipped");
    for n in [101, 102, 103] {
        assert!(near(&sim.place(k(n)), &at_save[&k(n)]), "{n} where saved");
    }
    assert_eq!(profile.shown_places.len(), 4, "the profile keeps its place");
    // Another PC's display of the same number is not this PC's either.
    let theirs = DisplayKey::new(OTHER_PC, DisplayId(101));
    sim.world.switch_to(Some((
        PC,
        ProfileSwitch {
            shown_places: vec![(theirs, saved_all.shown_places[0].1)],
            ..ProfileSwitch::new(ReqId(4), profile.places.clone())
        },
    )));
    sim.world
        .profile_made(vec![k(11), k(12), k(13)], &sim.s, sim.head.1, sim.now);
    assert!(sim.world.placement(theirs).is_none());
}

/// A profile switched to in cinema keeps the mirror's place for the desk, and it
/// shows once cinema ends, with the monitors.
#[test]
fn the_mirror_is_kept_for_the_desk_when_a_profile_is_switched_to_in_cinema() {
    let (mut sim, _) = with_three_pc_displays();
    let shown: Vec<DisplayKey> = pc_displays().iter().map(|d| k(d.0)).collect();
    for (n, ..) in pc_displays() {
        let mut p = sim.place(k(n));
        p.position += Vec3::new(0.35, -0.08, 0.0);
        sim.world.placements.insert(k(n), p);
    }
    sim.world.save_layout();
    sim.settled();
    let saved = sim.world.profile(shown, |_| 100);
    let at_save = sim.places();
    sim.world.arrange_all(&sim.s, sim.now);
    sim.settled();

    cinema(&mut sim, true);
    sim.world.switch_to(Some((
        PC,
        ProfileSwitch {
            frame: saved.frame,
            rows: saved.rows.clone(),
            shown_places: saved.shown_places.clone(),
            ..ProfileSwitch::new(ReqId(3), saved.places)
        },
    )));
    let sizes = made_again(&mut sim, true);
    sim.world
        .profile_made(vec![k(11), k(12), k(13)], &sim.s, sim.head.1, sim.now);
    for &(n, size) in &sizes[..3] {
        sim.stream(n, size);
    }
    sim.settled();
    let desk = &sim.world.desk().arrangement().placements;
    for (n, ..) in pc_displays() {
        assert!(near(&desk[&k(n)], &at_save[&k(n)]), "{n} kept for the desk");
    }
    cinema(&mut sim, false);
    sim.settled();
    for (n, ..) in pc_displays() {
        assert!(near(&sim.place(k(n)), &at_save[&k(n)]), "{n} shown there");
    }
    none_cut(&sim, &sizes);
}

// ---- How a hand moves monitors ----

/// The usual three, the first of them the PC's main display (an end of the row).
fn desk_with_the_first_as_primary() -> Sim {
    let mut sim = Sim::at_desk();
    let displays = Displays {
        displays: three(),
        primary: Some(DisplayId(1)),
        arranged: 0,
    };
    sim.world
        .listed(sim.pc, &displays, &sim.s, sim.head, sim.now);
    sim.settled();
    sim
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

/// 2026-12-02, the owner: "One monitor" moved everything when the main monitor was
/// taken. Each way a hand moves monitors, the PC's main monitor (one end of a row of
/// three stuck together) taken and lifted: "One monitor" moves it alone, the rest of
/// the row stays exactly where it is; "Row" takes the row with it, as it did; "All
/// together" the whole arrangement; "Locked" takes nothing. Whichever, nothing cuts
/// into anything after, and taking a monitor of the row that is not its main one goes
/// alone in each.
#[test]
fn each_way_of_dragging_moves_what_it_says() {
    let sizes: Sized = (1..=3).map(|n| (n, QHD)).collect();
    for (drag, locked) in [
        (Drag::One, false),
        (Drag::Row, false),
        (Drag::All, false),
        (Drag::Row, true),
    ] {
        let mut sim = desk_with_the_first_as_primary();
        sim.s.drag = drag;
        sim.s.locked = locked;
        let was = sim.places();
        let moved = |sim: &Sim, n: u32| !near(&sim.place(k(n)), &was[&k(n)]);
        if locked {
            assert!(sim.world.hold_any(Thing::Display(k(1)), &sim.s).is_none());
            assert!(sim.places() == was, "nothing moved");
            continue;
        }
        lifted_by_hand(&mut sim, k(1), 0.2);
        assert!(moved(&sim, 1), "{drag:?}: it was lifted");
        match drag {
            Drag::One => {
                assert!(!moved(&sim, 2) && !moved(&sim, 3), "alone");
                assert!(
                    near(&sim.place(k(2)), &was[&k(2)]) && near(&sim.place(k(3)), &was[&k(3)]),
                    "the rest of the row stays"
                );
            }
            Drag::Row | Drag::All => {
                assert!(moved(&sim, 2) && moved(&sim, 3), "{drag:?}: they go along");
            }
        }
        none_cut(&sim, &sizes);

        // Another monitor of the row, not its main one: alone in each way.
        let mut sim = desk_with_the_first_as_primary();
        sim.s.drag = drag;
        let was = sim.places();
        lifted_by_hand(&mut sim, k(3), 0.2);
        let moved = |sim: &Sim, n: u32| !near(&sim.place(k(n)), &was[&k(n)]);
        assert!(moved(&sim, 3));
        if drag != Drag::All {
            assert!(!moved(&sim, 1) && !moved(&sim, 2), "{drag:?}: alone");
        }
        none_cut(&sim, &sizes);
    }
}

/// 2026-12-02, review: with "Row" the anchor took the one of the PC's own displays glued
/// to its row and left the others. Whichever monitor is taken, the PC's own displays go
/// along all together or not at all, and lifted they stay as they stood to each other.
#[test]
fn a_row_carries_all_the_pcs_displays_or_none() {
    let pcs = [101, 102, 103];
    let mut along = 0;
    for m in 1..=3 {
        let (mut sim, sizes) = with_three_pc_displays();
        sim.s.drag = Drag::Row;
        sim.s.magnet = true;
        let was = sim.places();
        let thing = Thing::Display(k(m));
        sim.world.hold_any(thing, &sim.s).expect("taken");
        let group = sim
            .world
            .grabs
            .iter()
            .flat_map(|g| &g.group)
            .copied()
            .collect::<Vec<_>>();
        let taken = pcs.iter().filter(|n| group.contains(&k(**n))).count();
        assert!(taken == 0 || taken == 3, "{m}: {group:?}");
        along += usize::from(taken == 3);
        for step in 1..=10 {
            let mut p = was[&k(m)];
            p.position.y += 0.02 * step as f32;
            sim.world.drag(&sim.s, thing, p, sim.head.0);
        }
        sim.world.let_go_of(thing, &sim.s, sim.now);
        sim.settled();
        // Each as it stood to 101, in 101's own frame.
        let to_first = |places: &BTreeMap<DisplayKey, Placement>, n: u32| {
            let first = places[&k(101)];
            first.rotation.inverse() * (places[&k(n)].position - first.position)
        };
        let now = sim.places();
        for n in pcs {
            let (then, now) = (to_first(&was, n), to_first(&now, n));
            assert!(
                then.distance(now) < 1e-3,
                "{m}: {n} stood {then:?}, now {now:?}"
            );
        }
        none_cut(&sim, &sizes);
    }
    assert!(along > 0, "the row glued to them carries them");
}

/// The same with one of the PC's own displays out of reach (7 m away, past the bounds)
/// or its picture away for now: the row still goes where the hand takes it, and that
/// display with the others, as it stood to them.
#[test]
fn a_row_takes_the_pcs_displays_out_of_reach_or_away() {
    for away in [false, true] {
        let (mut sim, sizes) = with_three_pc_displays();
        sim.s.drag = Drag::Row;
        sim.s.magnet = true;
        if away {
            sim.world.stream_ended(k(103));
        } else {
            let p = sim.world.placements.get_mut(&k(103)).expect("placed");
            p.position = sim.head.0 + (p.position - sim.head.0).normalize() * 7.0;
        }
        sim.settled();
        let was = sim.places();
        // The monitor whose row the PC's displays are glued to.
        let m = (1..=3)
            .find(|m| {
                let thing = Thing::Display(k(*m));
                sim.world.hold_any(thing, &sim.s).expect("taken");
                let carries = sim
                    .world
                    .grabs
                    .iter()
                    .flat_map(|g| &g.group)
                    .any(|f| *f == k(101));
                sim.world.cancel_holds(&sim.s);
                carries
            })
            .expect("one carries them");
        assert!(sim.places() == was, "{away}: nothing moved yet");
        let thing = Thing::Display(k(m));
        sim.world.hold_any(thing, &sim.s).expect("taken");
        for step in 1..=10 {
            let mut p = was[&k(m)];
            p.position.y += 0.02 * step as f32;
            sim.world.drag(&sim.s, thing, p, sim.head.0);
        }
        let lifted = sim.place(k(m)).position.y - was[&k(m)].position.y;
        assert!((lifted - 0.2).abs() < 1e-3, "{away}: lifted {lifted}");
        sim.world.let_go_of(thing, &sim.s, sim.now);
        if away {
            sim.stream(103, (1920, 1080));
        }
        sim.settled();
        let to_first = |places: &BTreeMap<DisplayKey, Placement>, n: u32| {
            let first = places[&k(101)];
            first.rotation.inverse() * (places[&k(n)].position - first.position)
        };
        let now = sim.places();
        for n in [102, 103] {
            let (then, now) = (to_first(&was, n), to_first(&now, n));
            assert!(
                then.distance(now) < 1e-3,
                "{away}: {n} stood {then:?}, now {now:?}"
            );
        }
        none_cut(&sim, &sizes);
    }
}

/// A monitor taken out of the middle of a row with "One monitor" comes out cleanly:
/// the rest of the row stays exactly where it is, with the magnet on or off, none cuts
/// into another, and put back where it was it sticks there again as it did, at its
/// own size.
#[test]
fn a_monitor_taken_out_of_a_row_leaves_the_rest_in_place() {
    let sizes: Sized = (1..=3).map(|n| (n, QHD)).collect();
    for magnet in [true, false] {
        let mut sim = desk_with_the_first_as_primary();
        sim.s.drag = Drag::One;
        sim.s.magnet = magnet;
        let was = sim.places();
        let thing = Thing::Display(k(2));
        let from = sim.world.hold_any(thing, &sim.s).expect("taken");
        assert!(sim.world.grabs.iter().all(|g| g.group.is_empty()), "alone");
        // Up and away from the row.
        let mut away = from;
        away.position.y += 0.9;
        sim.world.drag(&sim.s, thing, away, sim.head.0);
        sim.world.let_go_of(thing, &sim.s, sim.now);
        sim.settled();
        for n in [1, 3] {
            assert!(
                near(&sim.place(k(n)), &was[&k(n)]),
                "{n} stays, magnet {magnet}"
            );
        }
        assert!(!near(&sim.place(k(2)), &was[&k(2)]), "it is out");
        none_cut(&sim, &sizes);
        // Put back: it is in the row again, as wide as it was.
        let again = sim.world.hold_any(thing, &sim.s).expect("taken");
        let mut home = again;
        home.position = was[&k(2)].position;
        home.rotation = was[&k(2)].rotation;
        sim.world.drag(&sim.s, thing, home, sim.head.0);
        sim.world.let_go_of(thing, &sim.s, sim.now);
        sim.settled();
        assert!(
            (sim.place(k(2)).width - was[&k(2)].width).abs() < 1e-5,
            "its own size"
        );
        assert!(
            sim.place(k(2)).position.distance(was[&k(2)].position) < 0.02,
            "back in the row, magnet {magnet}"
        );
        for n in [1, 3] {
            assert!(near(&sim.place(k(n)), &was[&k(n)]), "{n} still stays");
        }
        none_cut(&sim, &sizes);
    }
}

/// The PC's own displays hang under the main monitor with the monitors: taken alone
/// with "One monitor", the main monitor leaves them (and the others) where they are;
/// a display of the PC taken moves alone too.
#[test]
fn one_monitor_leaves_the_pcs_displays_where_they_are() {
    let (mut sim, sizes) = with_three_pc_displays();
    sim.s.drag = Drag::One;
    let was = sim.places();
    let primary = sim.world.monitors()[1].0;
    lifted_by_hand(&mut sim, primary, 0.25);
    for (key, p) in &was {
        if *key != primary {
            assert!(near(&sim.place(*key), p), "{key:?} stays");
        }
    }
    assert!(!near(&sim.place(primary), &was[&primary]));
    none_cut(&sim, &sizes);
    // A display of the PC alone, too.
    let was = sim.places();
    lifted_by_hand(&mut sim, k(102), -0.1);
    for (key, p) in &was {
        if key.id.0 != 102 {
            assert!(near(&sim.place(*key), p), "{key:?} stays");
        }
    }
    none_cut(&sim, &sizes);
}

/// 2026-12-02, review: monitor 3 carried by hand round the eye into monitor 1, the
/// magnet on, and let go: the two were left cut into each other (the magnet had
/// nowhere for it). With "One monitor" or "Row", however far into it, it is pushed
/// clear once it is let go, and the others stay where they are.
#[test]
fn carried_into_a_neighbour_and_let_go_it_cuts_into_nothing() {
    for drag in [Drag::One, Drag::Row] {
        for into in [0.1, 0.2, 0.3, 0.4] {
            let (mut sim, sizes) = with_three_pc_displays();
            sim.s.drag = drag;
            sim.s.magnet = true;
            let (eye, was) = (sim.head.0, sim.places());
            let thing = Thing::Display(k(3));
            sim.world.hold_any(thing, &sim.s).expect("taken");
            for step in 1..=10 {
                let to = turned(&was[&k(3)], eye, into * step as f32 / 10.0);
                sim.world.drag(&sim.s, thing, to, eye);
            }
            sim.world.let_go_of(thing, &sim.s, sim.now);
            sim.settled();
            none_cut(&sim, &sizes);
            // The others where they were.
            for n in [1, 2, 101, 102, 103] {
                assert!(
                    near(&sim.place(k(n)), &was[&k(n)]),
                    "{drag:?} {into}: {n} moved"
                );
            }
        }
    }
}

/// Review of the above: where pushed clear it would go out of the bounds or into
/// another (monitor 3 carried far over monitor 1), the others made room, up to 0.7 m
/// even with "One monitor". It goes back where it was taken instead: none cuts into
/// another, and the others stay where they are.
#[test]
fn let_go_deep_in_another_it_goes_back_rather_than_move_the_others() {
    for into in [0.6, 0.8, 1.0, 1.2, 1.4] {
        let (mut sim, sizes) = with_three_pc_displays();
        sim.s.drag = Drag::One;
        sim.s.magnet = true;
        let (eye, was) = (sim.head.0, sim.places());
        let thing = Thing::Display(k(3));
        sim.world.hold_any(thing, &sim.s).expect("taken");
        for step in 1..=10 {
            let to = turned(&was[&k(3)], eye, into * step as f32 / 10.0);
            sim.world.drag(&sim.s, thing, to, eye);
        }
        sim.world.let_go_of(thing, &sim.s, sim.now);
        sim.settled();
        none_cut(&sim, &sizes);
        for n in [1, 2, 101, 102, 103] {
            assert!(near(&sim.place(k(n)), &was[&k(n)]), "{into}: {n} moved");
        }
    }
}

/// Review: a row carried by its anchor and let go into a monitor outside it (above it,
/// not glued to it) was left cut into it where the magnet had nowhere for the row (7
/// of these 25). However far into it, and turned round the eye, nothing cuts into
/// anything once it is let go.
#[test]
fn a_row_let_go_into_another_cuts_into_nothing() {
    let sizes: Sized = (1..=4).map(|n| (n, QHD)).collect();
    for (up, yaw) in [0.3f32, 0.5, 0.7, 0.9, 1.1]
        .into_iter()
        .flat_map(|up| [-0.4f32, -0.2, 0.0, 0.2, 0.4].map(|yaw| (up, yaw)))
    {
        let mut sim = Sim::new(None);
        sim.connect(PC);
        let displays = Displays {
            displays: (1..=4).map(|n| monitor(n, QHD)).collect(),
            primary: Some(DisplayId(1)),
            arranged: 0,
        };
        sim.world
            .listed(sim.pc, &displays, &sim.s, sim.head, sim.now);
        for n in 1..=4 {
            sim.stream(n, QHD);
        }
        sim.settled();
        // Monitor 4 over the middle of the row, apart from it.
        let mut over = sim.place(k(2));
        over.position.y += 0.95;
        sim.world.placements.insert(k(4), over);
        sim.settled();
        sim.s.drag = Drag::Row;
        sim.s.magnet = true;
        let anchor = (1..=3)
            .find(|m| {
                let thing = Thing::Display(k(*m));
                sim.world.hold_any(thing, &sim.s).expect("taken");
                let carries = sim.world.grabs.iter().flat_map(|g| &g.group).count() >= 2;
                sim.world.cancel_holds(&sim.s);
                carries
            })
            .expect("the row's anchor");
        let was = sim.places();
        let thing = Thing::Display(k(anchor));
        sim.world.hold_any(thing, &sim.s).expect("taken");
        for step in 1..=10 {
            let t = step as f32 / 10.0;
            let mut p = turned(&was[&k(anchor)], sim.head.0, yaw * t);
            p.position.y += up * t;
            sim.world.drag(&sim.s, thing, p, sim.head.0);
        }
        sim.world.let_go_of(thing, &sim.s, sim.now);
        sim.settled();
        none_cut(&sim, &sizes);
    }
}

/// Review: the PC's own displays carried with the row go out of reach and as wide as
/// they look, but not lower than a monitor may be nor nearer: carried far down, the
/// row stops where one of them would.
#[test]
fn a_row_takes_the_pcs_displays_no_lower_than_the_bounds() {
    let (mut sim, sizes) = with_three_pc_displays();
    sim.s.drag = Drag::Row;
    sim.s.magnet = true;
    let (eye, was) = (sim.head.0, sim.places());
    let m = (1..=3)
        .find(|m| {
            let thing = Thing::Display(k(*m));
            sim.world.hold_any(thing, &sim.s).expect("taken");
            let carries = sim
                .world
                .grabs
                .iter()
                .flat_map(|g| &g.group)
                .any(|f| *f == k(101));
            sim.world.cancel_holds(&sim.s);
            carries
        })
        .expect("one carries them");
    let thing = Thing::Display(k(m));
    sim.world.hold_any(thing, &sim.s).expect("taken");
    for step in 1..=30 {
        let mut p = was[&k(m)];
        p.position.y -= 0.05 * step as f32;
        sim.world.drag(&sim.s, thing, p, eye);
        for (n, size) in [
            (101, (1920, 1080)),
            (102, (2560, 1440)),
            (103, (1920, 1080)),
        ] {
            let aspect = size.1 as f32 / size.0 as f32;
            let bounds = layout::Bounds {
                far_m: f32::INFINITY,
                angle: std::f32::consts::PI,
                ..sim.world.bounds.loosened_for(&was[&k(n)], aspect, eye)
            };
            let p = sim.place(k(n));
            assert!(
                layout::within(&p, aspect, eye, sim.world.floor, &bounds),
                "step {step}: {n} at {p:?}"
            );
        }
    }
    sim.world.let_go_of(thing, &sim.s, sim.now);
    sim.settled();
    none_cut(&sim, &sizes);
}

// ---- The PC's displays seen whole (plans/pc-display-placement.md) ----

/// How much of each of the PC's displays `pcs` (number, pixels) the monitors `monitors`
/// hide from the eye: the largest share any one of them hides (rays from the eye to a
/// grid on it, worked out apart from the code under test).
fn pcs_hidden(
    sim: &Sim,
    pcs: &[(u32, (u32, u32))],
    monitors: &[(u32, (u32, u32))],
) -> Vec<(u32, f32)> {
    let eye = sim.world.center.0;
    let height = |p: &Placement, (w, h): (u32, u32)| p.width * h as f32 / w as f32;
    pcs.iter()
        .map(|&(n, px)| {
            let p = sim.place(k(n));
            let share = monitors
                .iter()
                .map(|&(m, mpx)| {
                    let q = sim.place(k(m));
                    property::hidden_by(eye, (&p, height(&p, px)), (&q, height(&q, mpx)))
                })
                .fold(0.0, f32::max);
            (n, share)
        })
        .collect()
}

/// The PC's three displays as `with_three_pc_displays` lays them out: no monitor hides
/// any bit of any of them from the eye.
#[test]
fn the_pcs_displays_are_seen_whole() {
    let (sim, sizes) = with_three_pc_displays();
    let (monitors, pcs) = sizes.split_at(3);
    let hidden = pcs_hidden(&sim, pcs, monitors);
    assert!(
        hidden.iter().all(|h| h.1 == 0.0),
        "hidden from the eye (display, share): {hidden:?}"
    );
}

/// The PC's displays shown together come at one scale, the group's, whichever of their
/// streams comes first: the first one is as large as when all are laid out at once, and
/// the others do not grow by the factor `kept_to` takes from it.
#[test]
fn each_of_the_pcs_displays_comes_at_the_groups_scale() {
    let (mut sim, sizes) = with_three_pc_displays();
    let pcs = &sizes[3..];
    // As streams came: each placed one by one.
    let one_by_one: Vec<f32> = pcs.iter().map(|&(n, _)| sim.place(k(n)).width).collect();
    sim.world.arrange_all(&sim.s, sim.now);
    sim.settled();
    let at_once: Vec<f32> = pcs.iter().map(|&(n, _)| sim.place(k(n)).width).collect();
    let factors: Vec<f32> = one_by_one
        .iter()
        .zip(&at_once)
        .map(|(a, b)| a / b)
        .collect();
    assert!(
        factors.iter().all(|f| (f - 1.0).abs() < 1e-3),
        "as large one by one as all at once, times: {factors:?}"
    );
}

/// The streams of the PC's three displays in each of the six orders: the same places
/// (to a millimetre), and none hidden from the eye.
#[test]
fn the_pcs_displays_stand_the_same_in_every_order_of_their_streams() {
    let orders = [
        [101, 102, 103],
        [101, 103, 102],
        [102, 101, 103],
        [102, 103, 101],
        [103, 101, 102],
        [103, 102, 101],
    ];
    let mut first: Option<BTreeMap<DisplayKey, Placement>> = None;
    for order in orders {
        let mut sim = Sim::new(None);
        sim.connect(PC);
        let mut displays = three();
        displays.extend(
            pc_displays()
                .iter()
                .map(|&(n, size, desk)| pc_display(n, size, desk)),
        );
        sim.list(displays);
        for n in 1..=3 {
            sim.stream(n, QHD);
        }
        for n in order {
            let size = pc_displays()
                .iter()
                .find(|d| d.0 == n)
                .expect("one of them")
                .1;
            sim.stream(n, size);
            sim.after(100);
        }
        sim.settled();
        let monitors: Sized = (1..=3).map(|n| (n, QHD)).collect();
        let pcs: Sized = pc_displays().iter().map(|d| (d.0, d.1)).collect();
        let hidden = pcs_hidden(&sim, &pcs, &monitors);
        assert!(
            hidden.iter().all(|h| h.1 == 0.0),
            "{order:?}: hidden {hidden:?}"
        );
        let places = sim.places();
        match &first {
            None => first = Some(places),
            Some(was) => {
                for (n, _) in &pcs {
                    let (a, b) = (was[&k(*n)], places[&k(*n)]);
                    assert!(
                        a.position.distance(b.position) < 1e-3 && (a.width - b.width).abs() < 1e-3,
                        "{order:?}: {n} at {b:?}, not {a:?}"
                    );
                }
            }
        }
    }
}

/// The PC's three displays (101 to 103) and their sizes in pixels.
fn pcs_sized() -> Sized {
    pc_displays().iter().map(|d| (d.0, d.1)).collect()
}

/// Every display of `sizes` that is one of the PC's is hidden from the eye by none of
/// the others, but where the world found no room for it (its pairs allowed), and none
/// cuts into another.
fn seen_whole(sim: &Sim, sizes: &[(u32, (u32, u32))]) {
    let (pcs, monitors): (Sized, Sized) = sizes.iter().partition(|s| s.0 > 100);
    let allowed = |n: u32| sim.world.pc_base.iter().any(|b| b.0 == k(n));
    let hidden: Vec<(u32, f32)> = pcs_hidden(sim, &pcs, &monitors)
        .into_iter()
        .filter(|h| h.1 > 0.0 && !allowed(h.0))
        .collect();
    assert!(hidden.is_empty(), "hidden from the eye: {hidden:?}");
    none_cut(sim, sizes);
}

/// Whether the PC's displays went from `before` to where they are as one piece turned
/// round the eye (each as far from it as it was, all turned alike): the angle (radians).
fn turned_as_one(sim: &Sim, before: &BTreeMap<DisplayKey, Placement>) -> f32 {
    let eye = sim.world.center.0;
    let turn = |n: u32| sim.place(k(n)).rotation * before[&k(n)].rotation.inverse();
    for n in [101, 102, 103] {
        let (a, b) = (before[&k(n)], sim.place(k(n)));
        assert!(
            (a.position.distance(eye) - b.position.distance(eye)).abs() < 1e-3
                && (a.width - b.width).abs() < 1e-4
                && turn(n).dot(turn(101)).abs() > 1.0 - 1e-5,
            "{n} turned with the others: {a:?} {b:?}"
        );
    }
    turn(101).angle_between(Quat::IDENTITY)
}

/// The floor known: the PC's displays put clear of the monitors stand over it; not
/// known, the group's middle no lower than 60° under the eyes (each display a little
/// more at most) and nothing lower than 1.5 m under them.
#[test]
fn the_pcs_displays_stay_over_the_floor_and_within_45_degrees() {
    assert_eq!(floor_height(-1.2), Some(-1.2));
    assert_eq!(floor_height(-0.3), None, "no floor so near the eyes");
    assert_eq!(floor_height(-3.0), None);
    for floor in [None, Some(-0.75)] {
        let (mut sim, sizes) = with_three_pc_displays();
        sim.world.set_floor(floor);
        // A tall row pushed down over them.
        for n in 1..=3 {
            let mut p = sim.place(k(n));
            p.position.y -= 0.2;
            sim.world.placements.insert(k(n), p);
        }
        sim.world.pc_clear_due = true;
        sim.settled();
        none_cut(&sim, &sizes);
        for (n, (w, h)) in pcs_sized() {
            let p = sim.place(k(n));
            let lowest = p
                .corners(p.width * h as f32 / w as f32)
                .iter()
                .map(|c| c.y)
                .fold(f32::MAX, f32::min);
            match floor {
                Some(y) => assert!(lowest >= y + 0.05 - 1e-3, "{n} over the floor: {lowest}"),
                None => {
                    let to = p.position - sim.world.center.0;
                    let down = m::atan2(-to.y, m::hypot(to.x, to.z));
                    assert!(down <= 62f32.to_radians(), "{n} {down}");
                    assert!(lowest >= sim.world.center.0.y - 1.5 - 1e-3, "{n} {lowest}");
                }
            }
        }
    }
}

/// While a monitor is in a hand the PC's displays do not move, whatever it covers;
/// let go, they move once, and asked again they stay to the bit.
#[test]
fn the_pcs_displays_wait_for_the_hands_and_move_once() {
    let (mut sim, sizes) = with_three_pc_displays();
    sim.s.drag = Drag::One;
    sim.s.magnet = false;
    let before = sim.places();
    // The monitor ahead, over them.
    let ahead = (1..=3)
        .min_by(|a, b| {
            let x = |n: u32| sim.place(k(n)).position.x.abs();
            x(*a).total_cmp(&x(*b))
        })
        .expect("three");
    let thing = Thing::Display(k(ahead));
    let from = sim.world.hold_any(thing, &sim.s).expect("taken");
    for step in 1..=10 {
        let mut p = from;
        p.position.y -= 0.03 * step as f32;
        p.position.z += 0.02 * step as f32;
        sim.world.drag(&sim.s, thing, p, sim.head.0);
        sim.after(50);
        for n in [101, 102, 103] {
            assert!(
                near(&sim.place(k(n)), &before[&k(n)]),
                "{n} stays while held"
            );
        }
    }
    sim.world.let_go_of(thing, &sim.s, sim.now);
    sim.settled();
    let moved = sim.places();
    assert!(
        !near(&moved[&k(102)], &before[&k(102)]),
        "moved once let go"
    );
    turned_as_one(&sim, &before);
    seen_whole(&sim, &sizes);
    // Asked again: nothing to do.
    sim.world.pc_clear_due = true;
    sim.settled();
    assert!(same_places(&moved, &sim.places()), "stays");
}

/// Shown first in cinema (which does not show them), the PC's displays are put clear
/// of the monitors once cinema ends.
#[test]
fn the_pcs_displays_shown_in_cinema_are_clear_after_it() {
    let mut sim = Sim::at_desk();
    cinema(&mut sim, true);
    sim.settled();
    let mut displays = three();
    displays.extend(
        pc_displays()
            .iter()
            .map(|&(n, size, desk)| pc_display(n, size, desk)),
    );
    sim.list(displays);
    for (n, size) in pcs_sized() {
        sim.stream(n, size);
    }
    sim.settled();
    cinema(&mut sim, false);
    sim.settled();
    let mut sizes: Sized = (1..=3).map(|n| (n, QHD)).collect();
    sizes.extend(pcs_sized());
    seen_whole(&sim, &sizes);
}

/// An older profile has no place for the mirror, and the monitors it puts back stand
/// where the mirror stands: the mirror is put clear of them, never through one, and
/// the monitors are where the profile has them.
#[test]
fn an_older_profile_does_not_leave_the_mirror_in_a_monitor() {
    let (mut sim, _) = with_three_pc_displays();
    let shown: Vec<DisplayKey> = pc_displays().iter().map(|d| k(d.0)).collect();
    let mut saved = sim.world.profile(shown, |_| 100);
    saved.shown_places.clear();
    // The whole row was saved lower than it stands now: where the mirror stands.
    let height = |p: &Placement, (w, h): (u32, u32)| p.width * h as f32 / w as f32;
    let in_the_mirror = |places: &[Placement]| {
        pc_displays().iter().any(|&(n, size, _)| {
            let mirror = sim.place(k(n));
            places
                .iter()
                .any(|p| flat_cuts(p, height(p, QHD), &mirror, height(&mirror, size)))
        })
    };
    let lower = (1..20)
        .map(|i| {
            let mut places = saved.places.clone();
            for p in &mut places {
                p.position.y -= 0.05 * i as f32;
            }
            places
        })
        .find(|places| in_the_mirror(places))
        .expect("the profile's monitors stand in the mirror");
    saved.places = lower;
    sim.world.switch_to(Some((
        PC,
        ProfileSwitch {
            frame: None,
            rows: Vec::new(),
            ..ProfileSwitch::new(ReqId(3), saved.places.clone())
        },
    )));
    // The PC's answer comes before its list of the new monitors, and before their
    // streams: the profile's own sizes say how high they are.
    sim.world
        .profile_made(vec![k(11), k(12), k(13)], &sim.s, sim.head.1, sim.now);
    let sizes = made_again(&mut sim, true);
    for &(n, size) in &sizes[..3] {
        sim.stream(n, size);
    }
    sim.settled();
    for (new, place) in [11, 12, 13].into_iter().zip(&saved.places) {
        assert!(
            near(&sim.place(k(new)), place),
            "monitor {new} is where the profile has it"
        );
    }
    seen_whole(&sim, &sizes);
}

/// A place the profile kept for the mirror that is in a monitor now is put apart: the
/// mirror turns down round the eye as one piece, as far as it takes, and nothing else
/// moves.
#[test]
fn a_saved_place_that_stands_in_a_monitor_is_put_apart() {
    let (mut sim, _) = with_three_pc_displays();
    let shown: Vec<DisplayKey> = pc_displays().iter().map(|d| k(d.0)).collect();
    let mut saved = sim.world.profile(shown, |_| 100);
    // The whole mirror saved 10 cm higher, into the middle monitor.
    for (_, p) in &mut saved.shown_places {
        p.position.y += 0.1;
    }
    let kept: BTreeMap<DisplayKey, Placement> = saved.shown_places.iter().copied().collect();
    sim.world.switch_to(Some((
        PC,
        ProfileSwitch {
            frame: saved.frame,
            rows: saved.rows.clone(),
            shown_places: saved.shown_places.clone(),
            ..ProfileSwitch::new(ReqId(3), saved.places.clone())
        },
    )));
    let sizes = made_again(&mut sim, true);
    sim.world
        .profile_made(vec![k(11), k(12), k(13)], &sim.s, sim.head.1, sim.now);
    for &(n, size) in &sizes[..3] {
        sim.stream(n, size);
    }
    sim.settled();
    seen_whole(&sim, &sizes);
    assert!(turned_as_one(&sim, &kept) > 0.0, "it moved");
    assert!(
        sim.place(k(102)).position.y < kept[&k(102)].position.y,
        "down"
    );
    for (n, place) in [11, 12, 13].into_iter().zip(&saved.places) {
        assert!(near(&sim.place(k(n)), place), "monitor {n} stays");
    }
}

// ---- Putting the mirror apart after a switch ----

/// An older profile (no place for the PC's own displays) of two monitors, `places` in
/// the room, switched to: the PC answers before it lists them or streams them. Then
/// everything streams, and the room has settled. The monitors are 11 and 12.
fn switched_to_two(sim: &mut Sim, places: [Placement; 2]) -> Sized {
    sim.world.switch_to(Some((
        PC,
        ProfileSwitch {
            ..ProfileSwitch::new(ReqId(3), places.to_vec())
        },
    )));
    sim.world
        .profile_made(vec![k(11), k(12)], &sim.s, sim.head.1, sim.now);
    let mut displays = vec![monitor(11, QHD), monitor(12, QHD)];
    let mut sizes: Sized = vec![(11, QHD), (12, QHD)];
    for (n, size, desk) in pc_displays() {
        displays.push(pc_display(n, size, desk));
        sizes.push((n, size));
    }
    sim.list(displays);
    sim.stream(11, QHD);
    sim.stream(12, QHD);
    sim.settled();
    sizes
}

/// The leftmost of the usual three monitors, where it stands.
fn leftmost(sim: &Sim) -> Placement {
    (1..=3)
        .map(|n| sim.place(k(n)))
        .min_by(|a, b| a.position.x.total_cmp(&b.position.x))
        .expect("three")
}

/// `p` moved `up` metres along its own up.
fn up_its_own(p: &Placement, up: f32) -> Placement {
    Placement {
        position: p.position + p.rotation * Vec3::Y * up,
        ..*p
    }
}

/// An older profile puts a monitor where a display of the PC stands (as large, facing
/// the same way, or upright), and the mirror is put apart: out of the monitor in the
/// room, and out of its way as the eye sees it.
#[test]
fn a_mirror_put_apart_is_not_left_in_front_of_a_monitor() {
    for upright in [false, true] {
        let (mut sim, _) = with_three_pc_displays();
        let mirror = sim.place(k(102));
        let at = if upright {
            Placement {
                rotation: layout::facing(mirror.position, sim.head.0),
                ..mirror
            }
        } else {
            mirror
        };
        let left = leftmost(&sim);
        let sizes = switched_to_two(&mut sim, [left, at]);
        assert!(near(&sim.place(k(12)), &at), "the monitor stands as saved");
        seen_whole(&sim, &sizes);
        assert!(
            sim.place(k(102)).position.y < mirror.position.y,
            "it went down, upright {upright}"
        );
    }
}

/// A mirror covered by a monitor only at its top goes down only as far as it takes, not
/// past the monitor below it: here 5 cm of overlap and 30 cm of room below, and it stops
/// in that room.
#[test]
fn the_mirror_goes_down_to_the_first_clear_place_not_past_another_monitor() {
    let (mut sim, _) = with_three_pc_displays();
    let mirror = sim.place(k(102));
    let height = mirror.width * 1440.0 / 2560.0;
    // One over the top edge of 102 by 5 cm, one 30 cm under its bottom edge.
    let over = up_its_own(&mirror, height - 0.05);
    let under = up_its_own(&mirror, -(height + 0.30));
    let before = sim.places();
    let sizes = switched_to_two(&mut sim, [over, under]);
    turned_as_one(&sim, &before);
    for n in [101, 102, 103] {
        let down = before[&k(n)].position.y - sim.place(k(n)).position.y;
        assert!(
            down > 0.04 && down < 0.30,
            "{n} went down {down} m: clear of the one over it, short of the one under"
        );
    }
    seen_whole(&sim, &sizes);
}

/// A wide monitor behind the whole mirror, down to the floor: the mirror is put clear
/// of it or, where there is no room within 60° and 1.5 m under the eyes, not even
/// smaller, where it is seen least into it, cutting into nothing; asked again with
/// nothing new, it stays.
#[test]
fn a_mirror_with_no_clear_place_takes_the_least_bad_one() {
    let (mut sim, _) = with_three_pc_displays();
    let mirror = sim.place(k(102));
    // A wide monitor over all of the mirror, just behind it, from its top edge down to
    // the floor.
    let height = mirror.width * 1440.0 / 2560.0;
    let wide = Placement {
        position: up_its_own(&mirror, height / 2.0 - 0.6).position - mirror.normal() * 0.05,
        rotation: mirror.rotation,
        width: 2.2,
    };
    let places = [leftmost(&sim), wide];
    sim.world.switch_to(Some((
        PC,
        ProfileSwitch {
            ..ProfileSwitch::new(ReqId(3), places.to_vec())
        },
    )));
    sim.world
        .profile_made(vec![k(11), k(12)], &sim.s, sim.head.1, sim.now);
    let mut displays = vec![monitor(11, QHD), monitor(12, (2200, 1200))];
    for (n, size, desk) in pc_displays() {
        displays.push(pc_display(n, size, desk));
    }
    sim.list(displays);
    sim.stream(11, QHD);
    sim.stream(12, (2200, 1200));
    sim.settled();
    let mut sizes: Sized = vec![(11, QHD), (12, (2200, 1200))];
    sizes.extend(pcs_sized());
    // Clear of it, or, with no room, said so (its pairs allowed).
    seen_whole(&sim, &sizes);
    let at = sim.places();
    sim.world.pc_clear_due = true;
    sim.settled();
    assert!(
        same_places(&at, &sim.places()),
        "not tried again on nothing new"
    );
}

/// A display of the group that shows only later stands where the group puts it, as
/// the PC has them to each other, after the group went down.
#[test]
fn a_display_shown_later_goes_down_with_its_group() {
    let (mut sim, _) = with_three_pc_displays();
    let mirror = sim.place(k(102));
    let height = mirror.width * 1440.0 / 2560.0;
    let saved = sim.places();
    let over = up_its_own(&mirror, height - 0.05);
    // 103 is not shown when the profile with a monitor over 102 comes.
    sim.world.stream_ended(k(103));
    let mut displays = three();
    for (n, size, desk) in pc_displays() {
        let d = pc_display(n, size, desk);
        displays.push(if n == 103 { hidden(d) } else { d });
    }
    sim.list(displays);
    sim.world.switch_to(Some((
        PC,
        ProfileSwitch {
            ..ProfileSwitch::new(ReqId(3), vec![leftmost(&sim), over])
        },
    )));
    sim.world
        .profile_made(vec![k(11), k(12)], &sim.s, sim.head.1, sim.now);
    let mut displays = vec![monitor(11, QHD), monitor(12, QHD)];
    for (n, size, desk) in pc_displays() {
        let d = pc_display(n, size, desk);
        displays.push(if n == 103 { hidden(d) } else { d });
    }
    sim.list(displays);
    sim.stream(11, QHD);
    sim.stream(12, QHD);
    sim.settled();
    let down = saved[&k(102)].position.y - sim.place(k(102)).position.y;
    assert!(down > 0.04, "the shown ones went down: {down}");
    // 103 appears: where it stood to 102 before, turned with it.
    let mut displays = vec![monitor(11, QHD), monitor(12, QHD)];
    displays.extend(
        pc_displays()
            .into_iter()
            .map(|(n, size, desk)| pc_display(n, size, desk)),
    );
    sim.list(displays);
    sim.stream(103, (1920, 1080));
    sim.settled();
    let rel = |a: &Placement, b: &Placement| a.rotation.inverse() * (b.position - a.position);
    let (was, now) = (
        rel(&saved[&k(102)], &saved[&k(103)]),
        rel(&sim.place(k(102)), &sim.place(k(103))),
    );
    assert!(was.distance(now) < 1e-3, "in the group: {was} {now}");
    let mut sizes: Sized = vec![(11, QHD), (12, QHD)];
    sizes.extend(pcs_sized());
    seen_whole(&sim, &sizes);
}

/// The PC's displays a hand put over the monitors stay there after a restart: the
/// file keeps that a hand put them, and how deep they may be seen into the monitors.
#[test]
fn a_group_put_by_hand_stays_after_a_restart() {
    let (mut sim, sizes) = with_three_pc_displays();
    // Moved by hand up and nearer, seen over the monitors (cutting into none).
    for n in [101, 102, 103] {
        let mut p = sim.place(k(n));
        p.position += Vec3::new(0.0, 0.12, 0.25);
        sim.world.placements.insert(k(n), p);
    }
    none_cut(&sim, &sizes);
    put_by_hand(&mut sim);
    assert!(!sim.world.pc_base.is_empty(), "seen over a monitor");
    sim.world.save_layout();
    sim.settled();
    let mut text = String::new();
    sim.world.desk().write_text(&mut text);
    let mut again = Sim::new(Some(&text));
    again.connect(PC);
    let mut displays = three();
    displays.extend(
        pc_displays()
            .iter()
            .map(|&(n, size, desk)| pc_display(n, size, desk)),
    );
    again.list(displays);
    for &(n, size) in &sizes {
        again.stream(n, size);
    }
    again.settled();
    for n in [101, 102, 103] {
        assert!(
            near(&again.place(k(n)), &sim.place(k(n))),
            "{n} where the hand put it"
        );
    }
}

/// Display `d` at `x, y` on the PC's desktop, its own size there.
fn on_desk(d: Display, x: i32, y: i32, (w, h): (u32, u32)) -> Display {
    Display {
        desk: Some(prostir_proto::state::DeskRect { x, y, w, h }),
        ..d
    }
}

/// The three of [`at_desk`](Sim::at_desk) as a PC that laid them out its own way says
/// they are: 3 left of 1 and 2, at 150 % (1707x960 logical pixels each).
fn three_on_desk() -> Vec<Display> {
    let size = (1707, 960);
    vec![
        on_desk(monitor(1, QHD), 1707, 0, size),
        on_desk(monitor(2, QHD), 3414, 0, size),
        on_desk(monitor(3, QHD), 0, 0, size),
    ]
}

/// Where monitor `n` is on the map in the menu.
fn on_the_map(sim: &Sim, n: u32) -> Option<[f32; 4]> {
    sim.world.map_spots().and_then(|m| m.spot(k(n)))
}

/// The PC alone says where the monitors are on its desktop: the map in the menu shows
/// its `desk`s once they answer the newest `Arrange` sent to it, also where the PC laid
/// them out otherwise than the headset's plan (it once showed the headset's own plan
/// always, which the PC was only trusted to make the same). The headset's plan shows
/// only as a preview: before the answer, and while a changed arrangement waits to be
/// sent.
#[test]
fn the_map_shows_the_pcs_desktop_once_it_answers() {
    let mut sim = Sim::at_desk();
    assert_eq!(sim.seqs, [1], "the arrangement told once");
    let preview = on_the_map(&sim, 3).expect("on the map");
    // The PC's desktop, answering an older `Arrange`: the preview stays.
    sim.list_answering(three_on_desk(), 0);
    assert_eq!(on_the_map(&sim, 3), Some(preview));
    // Answering this one: the PC's desktop, in its own pixels, up positive.
    sim.list_answering(three_on_desk(), 1);
    assert_eq!(on_the_map(&sim, 3), Some([853.5, -480.0, 853.5, 480.0]));
    assert_eq!(on_the_map(&sim, 1), Some([2560.5, -480.0, 853.5, 480.0]));
    // Monitor 3 raised on purpose: its plan shows as soon as it stands, before it is
    // sent...
    sim.s.magnet = false;
    let thing = Thing::Display(k(3));
    let mut p = sim.world.hold_any(thing, &sim.s).expect("taken");
    p.position.y += 0.25;
    sim.world.drag(&sim.s, thing, p, sim.head.0);
    sim.world.let_go_of(thing, &sim.s, sim.now);
    sim.after(100);
    assert!(sim.seqs.len() == 1, "not told yet");
    let raised = on_the_map(&sim, 3).expect("on the map");
    let above = |sim: &Sim| {
        on_the_map(sim, 3).expect("on the map")[1] - on_the_map(sim, 1).expect("on the map")[1]
    };
    assert!(above(&sim) > 400.0, "raised: {}", above(&sim));
    // ...and once sent, until the PC answers it.
    sim.after(2000);
    assert_eq!(sim.seqs, [1, 2]);
    assert_eq!(on_the_map(&sim, 3), Some(raised));
    sim.list_answering(three_on_desk(), 2);
    assert_eq!(on_the_map(&sim, 3), Some([853.5, -480.0, 853.5, 480.0]));
    // An answer with none of them on the desktop (a PC whose desktop has not laid them
    // out): the preview.
    sim.list_answering(three(), 2);
    assert_eq!(on_the_map(&sim, 3), Some(raised));
    // A new session counts its `Arrange`s from 1 again.
    sim.world.disconnected(PC);
    sim.connect(PC);
    sim.list(three());
    for n in 1..=3 {
        sim.stream(n, QHD);
    }
    sim.settled();
    assert_eq!(sim.seqs.last(), Some(&1));
}

/// The headset sends its plan as made from what is seen, every time it changes: a
/// hand's tremor is the PC's to ignore, where the desktop is laid out (it once kept its
/// own last plan through a nudge and sent nothing, so the two sides each decided).
#[test]
fn a_nudge_is_sent_as_the_plan_made_afresh() {
    let mut sim = Sim::at_desk();
    sim.s.magnet = false;
    // Monitor 3 a quarter of a metre higher than its neighbours, on purpose.
    lifted_by_hand(&mut sim, k(3), 0.25);
    assert_eq!(sim.seqs, [1, 2]);
    // How far 3 stands under 1, as sent.
    let middle = |rows: &[Row]| {
        let of = |n| {
            rows.iter()
                .flat_map(|r| &r.entries)
                .find(|e| e.id == DisplayId(n))
                .and_then(|e| e.middle)
                .expect("placed")
        };
        of(3) - of(1)
    };
    let before = middle(&sim.arranged[1]);
    // A centimetre more.
    lifted_by_hand(&mut sim, k(3), 0.01);
    assert_eq!(sim.seqs, [1, 2, 3], "the nudge is told");
    let after = middle(&sim.arranged[2]);
    assert!(after < before, "higher: {after} against {before}");
}

/// While a changed arrangement is held back (a monitor the PC listed has no place
/// yet), the map shows it as the user moved it, not the PC's desktop of the one before.
#[test]
fn the_map_shows_an_arrangement_held_back() {
    let mut sim = Sim::at_desk();
    sim.list_answering(three_on_desk(), 1);
    let pc = [853.5, -480.0, 853.5, 480.0];
    assert_eq!(on_the_map(&sim, 3), Some(pc));
    // A fourth monitor listed, not streaming yet: nothing is sent until it has a place.
    let mut four = three_on_desk();
    four.push(monitor(4, QHD));
    sim.list_answering(four, 1);
    sim.s.magnet = false;
    lifted_by_hand(&mut sim, k(3), 0.25);
    assert_eq!(sim.seqs, [1], "held back");
    let shown = on_the_map(&sim, 3).expect("on the map");
    assert_ne!(shown, pc, "the PC's desktop of the arrangement before");
    assert!(
        shown[1] > on_the_map(&sim, 1).expect("on the map")[1],
        "raised: {shown:?}"
    );
}

/// A monitor that comes back (its PC's session begins again) is drawn at its place from
/// the first frame, also where that place changed while it was away. Before, the spot
/// where it was drawn was kept while it was away and eased toward its place unseen, so
/// one back soon after its place changed eased in from that stale spot, and one back
/// later did not.
#[test]
fn a_monitor_that_comes_back_is_drawn_at_its_place() {
    for away_a_while in [false, true] {
        let mut sim = Sim::at_desk();
        sim.world.disconnected(PC);
        let mut p = sim.place(k(1));
        p.position += Vec3::new(0.0, 0.3, 0.0);
        sim.world.placements.insert(k(1), p);
        if away_a_while {
            sim.after(1000);
        }
        sim.connect(PC);
        sim.list(three());
        sim.stream(1, QHD);
        assert!(
            near(&sim.drawn(k(1)), &sim.place(k(1))),
            "away a while: {away_a_while}"
        );
    }
}
