//! A monitor removed leaves nothing of it behind: on the random desks, through the
//! steps the arrangement goes through (monitors added, dropped, carried, resized,
//! swapped, refitted, lined up, the PC's own displays shown and hidden, cinema and
//! back, another curve, a wall or lying down), monitors removed by the PC and profiles
//! switched to (whose monitors the PC makes anew, the old ones removed): once the list
//! no longer has a monitor and its stream ended, no per-display state of the world
//! holds it. What the world keeps of a display it no longer has would make a ghost of
//! it: drawn, counted, sized or placed by.
//!
//! Not looked at: scratch made again before each use, which may hold a display gone
//! until then: the magnet's memory (`stick`), what makes room for a resize
//! (`layout::Apart`'s parts), each PC's `sent_layout`, `pending_layout`,
//! `desktop_memo` and `arrange`, a profile switch's `ids`, and `before_dev`.

use super::*;
use crate::pending::ProfileSwitch;

impl Trial {
    /// A random monitor removed by the PC, one at least staying: its stream ends before
    /// the list leaves it out or after (they come in lanes of their own).
    pub(super) fn remove(&mut self, rng: &mut Lcg) -> Option<String> {
        let ms = self.monitors();
        if ms.len() < 2 {
            return None;
        }
        let n = ms[rng.below(ms.len())];
        let stream_first = rng.f() < 0.5;
        if stream_first {
            self.sim.world.stream_ended(k(n));
        }
        self.list.retain(|d| d.id.0 != n);
        self.relist();
        if !stream_first {
            self.sim.world.stream_ended(k(n));
        }
        self.removed.push(n);
        Some(format!("remove {n} (stream ended first: {stream_first})"))
    }

    /// A profile saved now switched to, as the app does it: the PC makes its monitors
    /// anew under new numbers (sized as the profile's), the old ones are removed, their
    /// streams end and the new ones' start. The PC's own displays shown stay.
    pub(super) fn profile(&mut self) -> Option<String> {
        let order: Vec<(u32, (u32, u32))> = self
            .sim
            .world
            .monitors()
            .iter()
            .map(|m| (m.0.id.0, (m.1, m.2)))
            .collect();
        if order.is_empty() {
            return None;
        }
        let shown: Vec<DisplayKey> = self
            .pcs
            .iter()
            .filter(|p| !self.off.contains(&p.0))
            .map(|p| k(p.0))
            .collect();
        let saved = self.sim.world.profile(shown, |_| 100);
        self.req += 1;
        self.sim.world.switch_to(Some((
            PC,
            ProfileSwitch {
                frame: saved.frame,
                rows: saved.rows,
                shown_places: saved.shown_places,
                ..ProfileSwitch::new(ReqId(self.req), saved.places)
            },
        )));
        let made: Vec<(u32, (u32, u32))> = order
            .iter()
            .map(|&(_, size)| {
                self.next += 1;
                (self.next - 1, size)
            })
            .collect();
        let old = self.monitors();
        for &n in &old {
            self.sim.world.stream_ended(k(n));
        }
        self.list.retain(|d| !d.is_virtual());
        self.list
            .extend(made.iter().map(|&(n, size)| monitor(n, size)));
        self.relist();
        let ids: Vec<DisplayKey> = made.iter().map(|m| k(m.0)).collect();
        let sim = &mut self.sim;
        sim.world.profile_made(ids, &sim.s, sim.head.1, sim.now);
        for &(n, size) in &made {
            self.sim.stream(n, size);
        }
        self.removed.extend(old.iter().copied());
        Some(format!("profile: {old:?} made again as {made:?}"))
    }

    /// Cinema on, or off when it is on: in cinema until the next such step, so a monitor
    /// may be removed meanwhile.
    pub(super) fn cinema_switch(&mut self) -> Option<String> {
        let on = !self.sim.s.cinema;
        cinema(&mut self.sim, on);
        Some(format!("cinema {on}"))
    }

    /// Where the world still holds display `gone`: the name of each piece of its state
    /// that does.
    fn holding(&self, gone: DisplayKey) -> Vec<&'static str> {
        let w = &self.sim.world;
        let thing = Some(Thing::Display(gone));
        let found = [
            ("screens", w.screens.contains_key(&gone)),
            ("placements", w.placements.contains_key(&gone)),
            ("placed_for", w.placed_for.contains_key(&gone)),
            ("lineup", w.lineup.iter().any(|m| m.0 == gone)),
            ("sizes", w.sizes.iter().any(|m| m.0 == gone)),
            ("draw_order", w.draw_order.iter().any(|d| d.1 == gone)),
            ("drawn", w.drawn.contains(&gone)),
            // What makes room for a resize still on keeps a display gone until the next
            // `look_round` or the end of the resize (a paused resize: until let go), and
            // what moves this frame comes partly from it.
            ("moving", !w.in_resize() && w.moving.contains(&gone)),
            (
                "unbent_first",
                !w.holding() && w.unbent_first.keys().any(|p| p.0 == gone || p.1 == gone),
            ),
            // Which displays the curve put apart last, made again as soon as the
            // arrangement is still (see `World::settle`).
            (
                "curved_among",
                !w.holding()
                    && !w.in_resize()
                    && !w.cinema
                    && !w.switching()
                    && w.curved_among.contains(&gone),
            ),
            ("held", w.grabs.iter().any(|g| g.held == thing)),
            ("groups", w.grabs.iter().any(|g| g.group.contains(&gone))),
            (
                "same_size",
                w.grabs.iter().any(|g| g.same_size.contains(&gone)),
            ),
            ("resizing", w.resizing == Some(gone)),
            (
                "owed",
                w.owed.iter().any(|o| o.mine == gone || o.other == gone),
            ),
            ("grown", w.grown.contains(&gone)),
            (
                "pc_base",
                w.pc_base.iter().any(|a| a.0 == gone || a.1 == gone),
            ),
            (
                "adding",
                w.adding.as_ref().is_some_and(|a| a.id == Some(gone)),
            ),
            (
                "the PC's order",
                w.pcs.values().any(|v| v.order.contains(&gone)),
            ),
            (
                "the PC's primary",
                w.pcs.values().any(|v| v.primary == Some(gone)),
            ),
            (
                "the PC's own displays",
                w.pcs
                    .values()
                    .any(|v| v.physical.iter().any(|p| p.0 == gone)),
            ),
            (
                "the PC's desktop sizes",
                w.pcs.values().any(|v| v.sizes.iter().any(|m| m.0 == gone)),
            ),
            (
                "the PC's desktop as it says",
                w.pcs
                    .values()
                    .any(|v| v.on_desk.iter().any(|s| s.id == gone)),
            ),
            (
                "the desk arrangement",
                w.desk.arrangement().placements.contains_key(&gone),
            ),
            (
                "the desk arrangement's sizes",
                w.desk.arrangement().sizes.contains_key(&gone),
            ),
            (
                "the desk's rows",
                w.desk.rows(gone.pc).iter().any(|r| r.contains(&gone)),
            ),
            ("the cinema's pick", w.desk.cinema() == Some(gone)),
            (
                "the desk's allowed",
                w.desk
                    .pc_allowed()
                    .1
                    .iter()
                    .any(|a| a.0 == gone || a.1 == gone),
            ),
        ];
        found
            .into_iter()
            .filter(|(_, held)| *held)
            .map(|(name, _)| name)
            .collect()
    }
}

/// Random desks of two to four monitors (the same every run) through eight random steps
/// each, monitors removed and profiles switched to among them: after every step, no
/// per-display state of the world holds a monitor removed. 300 desks, or
/// `PROSTIR_REMOVED_CASES` (more: `PROSTIR_REMOVED_CASES=3000 cargo test --release -p
/// prostir-client removed_monitor -- --nocapture`).
#[test]
fn a_removed_monitor_leaves_nothing_behind() {
    use Step::*;
    let cases = std::env::var("PROSTIR_REMOVED_CASES")
        .ok()
        .and_then(|c| c.parse().ok())
        .unwrap_or(300);
    let steps = [
        Remove,
        Remove,
        Profile,
        Profile,
        Add,
        AddTwice,
        Drop,
        DropOne,
        Carry,
        CarryOne,
        CarryAll,
        Resize,
        Swap,
        Refit,
        LineUp,
        PcShown,
        Toggle,
        Cinema,
        CinemaSwitch,
        Curve,
        Wall,
        Overhead,
    ];
    let mut rng = Lcg(54);
    let mut failures = Vec::new();
    for case in 0..cases {
        let n = 2 + rng.below(3);
        let first: Vec<(u32, u32)> = (0..n).map(|_| SIZES[rng.below(SIZES.len())]).collect();
        let mut desk = Trial::new(&first);
        let mut done = Vec::new();
        for _ in 0..8 {
            let kind = steps[rng.below(steps.len())];
            let Some(step) = desk.take(kind, &mut rng) else {
                continue;
            };
            desk.sim.after(1000);
            // As the app's pass does: the placeholder goes once its monitor shows.
            desk.sim.world.adding_due(desk.sim.now, false);
            done.push(step);
            let held: Vec<(u32, Vec<&str>)> = desk
                .removed
                .iter()
                .map(|&n| (n, desk.holding(k(n))))
                .filter(|(_, at)| !at.is_empty())
                .collect();
            if !held.is_empty() {
                failures.push(format!(
                    "case {case} {first:?}: {done:?}: still held {held:?}"
                ));
                break;
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {cases} desks:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// What the property test above found left of a monitor removed, all on one desk: its
/// brightness in focus mode, the stream size its place was made for, how deep it was
/// allowed to be seen into the PC's own displays a hand put over it, the sizes the
/// magnet was not to give a monitor a hand held next to it (kept after the hand let
/// go), and, held when removed, what that hand carried and how it took it.
#[test]
fn a_removed_monitor_leaves_no_brightness_size_allowance_or_hold() {
    let (mut sim, _) = with_three_pc_displays();
    // The PC's displays put by hand over the monitors.
    for n in [101, 102, 103] {
        let mut p = sim.place(k(n));
        p.position += Vec3::new(0.0, 0.12, 0.25);
        sim.world.placements.insert(k(n), p);
    }
    put_by_hand(&mut sim);
    let gone = sim
        .world
        .pc_base
        .iter()
        .map(|a| a.1)
        .find(|m| m.id.0 <= 3)
        .expect("seen over a monitor");
    // Its neighbour taken with the magnet on, the row glued to it, and let go.
    sim.s.magnet = true;
    let other = if gone == k(2) { k(1) } else { k(2) };
    sim.world
        .hold_any(Thing::Display(other), &sim.s)
        .expect("taken");
    assert!(sim.world.grabs[0].same_size.contains(&gone), "glued to it");
    sim.world.let_go_of(Thing::Display(other), &sim.s, sim.now);
    assert!(
        sim.world.grabs.iter().all(|g| g.same_size.is_empty()),
        "let go"
    );
    // Taken again and held, and the monitor itself in the other hand, resized.
    sim.world
        .hold_any(Thing::Display(other), &sim.s)
        .expect("taken");
    sim.world
        .hold_any(Thing::Display(gone), &sim.s)
        .expect("taken");
    sim.world.resize_start(gone).expect("resized");
    // Focus mode on the third: the others ease towards dim (the ones held do not).
    sim.s.focus = true;
    let third = (1..=3).map(k).find(|m| *m != gone && *m != other);
    sim.world.brighten(&sim.s, 0.1, third);
    assert!(
        sim.world.screens[&gone].brightness.is_some(),
        "its brightness"
    );

    sim.world.stream_ended(gone);
    let mut displays: Vec<Display> = three().into_iter().filter(|d| k(d.id.0) != gone).collect();
    displays.extend(
        pc_displays()
            .iter()
            .map(|&(n, size, desk)| pc_display(n, size, desk)),
    );
    sim.list(displays);
    sim.settled();
    let w = &sim.world;
    assert!(
        !w.screens.contains_key(&gone),
        "its Screen, brightness and all"
    );
    assert!(!w.placed_for.contains_key(&gone), "placed_for");
    assert!(
        !w.pc_base.iter().any(|a| a.0 == gone || a.1 == gone),
        "pc_base"
    );
    assert!(
        !w.grabs.iter().any(|g| g.same_size.contains(&gone)),
        "same_size"
    );
    assert_eq!(
        w.grabs.each_ref().map(|g| g.held),
        [Some(Thing::Display(other)), None],
        "held"
    );
    assert!(w.grabs[1].taken.is_none(), "taken");
    assert_eq!(w.resizing, None, "resizing");
}

/// A monitor removed in cinema, which stays on: the desk kept aside forgets how deep it
/// was allowed to be seen into the PC's own displays a hand put over it, or
/// `layout.txt` would keep that for a monitor there is not (the world's own allowance
/// is copied to the desk only outside cinema).
#[test]
fn a_monitor_removed_in_cinema_leaves_no_allowance_in_the_desk() {
    let (mut sim, _) = with_three_pc_displays();
    for n in [101, 102, 103] {
        let mut p = sim.place(k(n));
        p.position += Vec3::new(0.0, 0.12, 0.25);
        sim.world.placements.insert(k(n), p);
    }
    put_by_hand(&mut sim);
    sim.settled();
    let gone = sim
        .world
        .desk
        .pc_allowed()
        .1
        .iter()
        .map(|a| a.1)
        .find(|m| m.id.0 <= 3)
        .expect("kept in the desk");
    cinema(&mut sim, true);
    sim.settled();

    sim.world.stream_ended(gone);
    let mut displays: Vec<Display> = three().into_iter().filter(|d| k(d.id.0) != gone).collect();
    displays.extend(
        pc_displays()
            .iter()
            .map(|&(n, size, desk)| pc_display(n, size, desk)),
    );
    sim.list(displays);
    sim.settled();
    assert!(sim.world.cinema(), "still in cinema");
    let allowed = sim.world.desk.pc_allowed().1;
    assert!(
        !allowed.iter().any(|a| a.0 == gone || a.1 == gone),
        "{allowed:?}"
    );
}
