//! Curved monitors on the random desks: the same desks and steps as the flat ones, on
//! "Gentle" and "Strong", each display taken as drawn (a curved one on its cylinder,
//! windows flat) by the brute-force test (`space::reference`), made a millimetre
//! smaller on every side: none may cut into another. And some desks that stand just
//! so: monitors on one cylinder, over the PC's displays, half cylinders, two rows.

use super::*;

/// What the curved desks came to.
#[derive(Debug, Default)]
struct Tally {
    desks: usize,
    steps: usize,
    /// Desks where two cut into each other by more than a millimetre, the first few.
    cut: usize,
    first: Vec<String>,
    /// The deepest cut and where (metres).
    deepest: (f32, String),
}

impl Tally {
    /// What `desk` came to after `done`: `cut` (and what a resize met on its way).
    fn note(
        &mut self,
        desk: &Trial,
        case: &str,
        done: &[String],
        cut: &[(u32, u32)],
        met: &[String],
    ) {
        if !cut.is_empty() || !met.is_empty() {
            self.cut += 1;
            if self.first.len() < 8 {
                self.first
                    .push(format!("{case}: {done:?}: cut {cut:?} {met:?}"));
            }
        }
        let (depth, pair) = desk.deepest.get();
        if depth > self.deepest.0 {
            self.deepest = (depth, format!("{case}: {done:?}: {pair:?}"));
        }
    }

    fn line(&self, name: &str) -> String {
        format!(
            "curved {name}: {} desks, {} steps, over 1 mm: {}, deepest {:.1} mm ({})",
            self.desks,
            self.steps,
            self.cut,
            self.deepest.0 * 1000.0,
            self.deepest.1
        )
    }
}

/// Cuts a resize met on its way (see `Trial::new_cuts`), taken out of `resized`.
fn met(desk: &mut Trial) -> Vec<String> {
    let (cut, rest): (Vec<String>, Vec<String>) = std::mem::take(&mut desk.resized)
        .into_iter()
        .partition(|r| r.contains(": cut ["));
    desk.resized = rest;
    cut
}

/// [`holds_through_on`]'s desks curved as `curve` says, `cases` of them through six
/// random steps of `steps`: noted in `tally`.
fn curved_desks(
    curve: Curve,
    ppd: Option<f32>,
    sizes: &'static [(u32, u32)],
    steps: &[Step],
    cases: usize,
    tally: &mut Tally,
) {
    let mut rng = Lcg(42);
    for case in 0..cases {
        let n = 2 + rng.below(3);
        let first: Vec<(u32, u32)> = (0..n).map(|_| sizes[rng.below(sizes.len())]).collect();
        let mut desk = Trial::curved(&first, sizes, ppd, curve);
        let name = format!("{curve:?} {ppd:?} {steps:?} case {case} {first:?}");
        tally.desks += 1;
        let mut done = vec!["laid out".to_owned()];
        let mut cut = desk.cutting();
        let mut on_way = Vec::new();
        for _ in 0..6 {
            if !cut.is_empty() || !on_way.is_empty() {
                break;
            }
            let kind = steps[rng.below(steps.len())];
            let Some(step) = desk.take(kind, &mut rng) else {
                continue;
            };
            desk.sim.after(1000);
            tally.steps += 1;
            done.push(step);
            cut = desk.cutting();
            on_way = met(&mut desk);
        }
        tally.note(&desk, &name, &done, &cut, &on_way);
    }
}

/// The step sets of the flat desks, and the curve changed among them.
const STEP_SETS: [&[Step]; 11] = [
    &[Step::Drop],
    &[Step::Carry, Step::Drop],
    &[Step::CarryOne, Step::DropOne],
    &[Step::PcDisplays, Step::CarryOne, Step::DropOne],
    &[Step::CarryAll, Step::PcDisplays],
    &[Step::Swap, Step::Refit, Step::PcDisplays],
    &[Step::Add, Step::AddTwice, Step::LineUp],
    &[Step::Resize],
    &[Step::Resize, Step::PcDisplays, Step::LineUp],
    &[Step::Resize, Step::Drop, Step::Carry],
    &[Step::Curve, Step::Resize, Step::Drop, Step::LineUp],
];

/// Each step set on `cases` desks of [`SIZES`] and of [`WIDE`], on `curve`.
fn tally_of(curve: Curve, cases: usize) -> Tally {
    let mut tally = Tally::default();
    for steps in STEP_SETS {
        curved_desks(curve, None, &SIZES, steps, cases, &mut tally);
        curved_desks(curve, None, &WIDE, steps, cases, &mut tally);
    }
    special_desks(curve, &mut tally);
    tally
}

/// Monitor `id` of `desk` held in both hands and made `factor` times as wide in twenty
/// frames, the head `off` the eye, then let go: what cuts on the way and after. Taken
/// as `drag` says (with `Drag::All` the whole arrangement grows with it).
fn grow(
    desk: &mut Trial,
    (id, drag): (u32, Drag),
    factor: f32,
    off: Vec3,
) -> (String, Vec<(u32, u32)>, Vec<String>) {
    let before = desk.cutting();
    let thing = Thing::Display(k(id));
    let sim = &mut desk.sim;
    (sim.s.magnet, sim.s.drag) = (false, drag);
    let Some(from) = sim.world.hold_any(thing, &sim.s) else {
        return (format!("{id} not taken"), Vec::new(), Vec::new());
    };
    if sim.world.resize_start(k(id)).is_none() {
        return (format!("{id} not resized"), Vec::new(), Vec::new());
    }
    let head = sim.head.0 + off;
    for i in 1..=20 {
        let sim = &mut desk.sim;
        let width = from.width * (1.0 + (factor - 1.0) * i as f32 / 20.0);
        sim.world.resize(&sim.s, width, head);
        let p = sim.world.place(thing).expect("held");
        sim.world.drag(&sim.s, thing, p, head);
        desk.new_cuts(&before, &format!("{id} x{factor} frame {i}"));
    }
    let sim = &mut desk.sim;
    sim.world.resize_end();
    sim.world.let_go_of(thing, &sim.s, sim.now);
    sim.after(1000);
    let on_way = met(desk);
    let mut cut = desk.cutting();
    cut.retain(|c| !before.contains(c));
    (format!("{id} x{factor}"), cut, on_way)
}

/// Desks that stand just so: three 2560x1440 side by side (on "Strong", one cylinder),
/// the middle one made twice as wide, alone and all together (everything grows about
/// the eye, the cylinders do not); a 3440x1440 over two of the PC's displays, two
/// and a half times; two 5120x1440 (on "Strong", nearly half cylinders) resized,
/// carried and lined up; two rows, one in the lower made twice as wide into the upper;
/// and the head 15 cm off the eye as one is resized.
fn special_desks(curve: Curve, tally: &mut Tally) {
    const QHD: (u32, u32) = (2560, 1440);
    let each =
        |tally: &mut Tally, name: &str, desk: &mut Trial, id: u32, factor: f32, off: Vec3| {
            tally.desks += 1;
            tally.steps += 1;
            let at_first = desk.cutting();
            let (done, cut, on_way) = grow(desk, (id, Drag::One), factor, off);
            let cut: Vec<_> = cut.into_iter().chain(at_first).collect();
            tally.note(desk, &format!("{curve:?} {name}"), &[done], &cut, &on_way);
        };
    let mut three = Trial::curved(&[QHD, QHD, QHD], &SIZES, None, curve);
    each(tally, "three side by side", &mut three, 2, 2.0, Vec3::ZERO);
    // All together: everything grows about the eye, the cylinders do not.
    for desk in [
        &[QHD, QHD, QHD][..],
        &[QHD; 5],
        &[(1440, 2560), (3440, 1440), (1440, 2560), (3840, 2160)],
        &[(5120, 1440), (5120, 1440), (3840, 2160)],
    ] {
        let mut all = Trial::curved(desk, &WIDE, None, curve);
        tally.desks += 1;
        tally.steps += 1;
        let at_first = all.cutting();
        let (done, cut, on_way) = grow(&mut all, (1, Drag::All), 2.5, Vec3::ZERO);
        let cut: Vec<_> = cut.into_iter().chain(at_first).collect();
        let name = format!("{curve:?} all together {desk:?}");
        tally.note(&all, &name, &[done], &cut, &on_way);
    }
    let mut over_pcs = Trial::curved(&[(3440, 1440)], &SIZES, None, curve).with_pc_displays(2);
    over_pcs.sim.after(1000);
    each(
        tally,
        "over the PC's displays",
        &mut over_pcs,
        1,
        2.5,
        Vec3::ZERO,
    );
    for id in [1, 2] {
        let mut wide = Trial::curved(&[(5120, 1440), (5120, 1440)], &WIDE, None, curve);
        each(tally, "two 5120", &mut wide, id, 1.6, Vec3::ZERO);
    }
    let mut rng = Lcg(5);
    let mut wide = Trial::curved(&[(5120, 1440), (5120, 1440)], &WIDE, None, curve);
    for step in [Step::Carry, Step::LineUp, Step::Carry, Step::LineUp] {
        tally.desks += 1;
        tally.steps += 1;
        let done = wide.take(step, &mut rng).unwrap_or_default();
        wide.sim.after(1000);
        let cut = wide.cutting();
        let on_way = met(&mut wide);
        tally.note(
            &wide,
            &format!("{curve:?} two 5120"),
            &[done],
            &cut,
            &on_way,
        );
    }
    let mut rows = Trial::curved(&[QHD; 5], &SIZES, None, curve);
    for id in [1, 2, 3] {
        each(tally, "two rows", &mut rows, id, 2.0, Vec3::ZERO);
    }
    let mut off = Trial::curved(&[QHD, QHD, QHD], &SIZES, None, curve);
    each(
        tally,
        "the head off the eye",
        &mut off,
        1,
        1.8,
        Vec3::new(0.15, 0.0, 0.0),
    );
}

/// No curved display cuts into another by more than a millimetre, on random desks and
/// desks that stand just so, on "Gentle" and "Strong": 20 of each step set and sizes,
/// `PROSTIR_CURVED_CASES` where set (more: `PROSTIR_CURVED_CASES=100 cargo test
/// --release -p prostir-client curved_desks -- --nocapture`).
#[test]
fn curved_desks_cut_into_nothing() {
    let cases = std::env::var("PROSTIR_CURVED_CASES")
        .ok()
        .and_then(|c| c.parse().ok())
        .unwrap_or(20);
    let mut wrong = Vec::new();
    for curve in [Curve::Gentle, Curve::Strong] {
        let tally = tally_of(curve, cases);
        let line = tally.line(&format!("{curve:?}"));
        println!("{line}");
        if tally.cut > 0 {
            wrong.push(line);
            wrong.extend(tally.first);
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Two flat monitors standing clear, one 10 cm behind the other's chord and half
/// behind it: turned curved ("Strong"), the bow of the one in front goes into the one
/// behind, and the two are put apart once, as after a resize, the one behind a little
/// further, nothing else.
#[test]
fn turning_the_curve_on_puts_apart_what_its_bow_cuts() {
    const QHD: (u32, u32) = (2560, 1440);
    let mut desk = Trial::of(&[QHD, QHD], &SIZES);
    let front = desk.sim.place(k(1));
    let behind = Placement {
        position: front.position - front.normal() * 0.10 + front.rotation * Vec3::X * 0.9,
        ..front
    };
    desk.sim.world.placements.insert(k(2), behind);
    desk.sim.after(1000);
    assert_eq!(desk.sim.place(k(2)), behind, "flat, it stays");
    desk.exact = true;
    assert_eq!(desk.cutting(), [], "flat");
    desk.sim.s.curve = Curve::Strong;
    desk.sim.world.curve_chosen(&desk.sim.s);
    desk.sim.after(1000);
    assert_eq!(desk.cutting(), [], "curved, put apart");
    assert_eq!(
        desk.sim.place(k(1)),
        front,
        "the wider (the first of two) stays"
    );
    let moved = desk.sim.place(k(2)).position.distance(behind.position);
    assert!(moved > 0.001 && moved < 0.5, "moved {moved}");
}

/// "All together": one monitor 25 cm behind another's chord, half behind it, clear of
/// its bow ("Strong"); made two and a half times as large, everything grows about the
/// hand but the cylinder does not, and the bow would reach the one behind: the size
/// stops short of that.
#[test]
fn all_together_grows_no_bow_into_another() {
    const QHD: (u32, u32) = (2560, 1440);
    let mut desk = Trial::curved(&[QHD, QHD], &SIZES, None, Curve::Strong);
    let front = desk.sim.place(k(1));
    let behind = Placement {
        position: front.position - front.normal() * 0.25 + front.rotation * Vec3::X * 0.9,
        ..front
    };
    desk.sim.world.placements.insert(k(2), behind);
    desk.sim.after(1000);
    assert_eq!(desk.cutting(), [], "clear of the bow");
    let (done, cut, on_way) = grow(&mut desk, (1, Drag::All), 2.5, Vec3::ZERO);
    assert_eq!((cut, on_way), (Vec::new(), Vec::<String>::new()), "{done}");
    let width = desk.sim.place(k(1)).width;
    assert!(
        width > front.width * 1.2 && width < front.width * 2.4,
        "{width}"
    );
}

/// "All together" on desks of as many displays as an arrangement may have
/// (`MAX_DISPLAYS`, curved "Strong"), one made two and a half times as large: as laid
/// out, and 2560x1440 ones stacked 12 cm behind each other, every other one half
/// beside it, every pair near enough to be looked at, and each bow growing into those
/// behind. Nothing else is put apart, so all a frame looks at closely is the
/// check that no bow comes to cut (see `World::unbent`): no frame looks at more pairs
/// than four steps may, and nothing comes to cut that did not. Stacked, that runs out
/// of pairs before it knows the size to a millimetre: it stops short of what it does
/// not know.
#[test]
fn all_together_on_the_largest_desk_takes_little_work() {
    use prostir_proto::state::MAX_DISPLAYS;
    const QHD: (u32, u32) = (2560, 1440);
    let mixed: Vec<(u32, u32)> = (0..MAX_DISPLAYS).map(|i| SIZES[i % SIZES.len()]).collect();
    for stacked in [false, true] {
        let sizes = if stacked {
            vec![QHD; MAX_DISPLAYS]
        } else {
            mixed.clone()
        };
        let mut desk = Trial::curved(&sizes, &SIZES, None, Curve::Strong);
        if stacked {
            let front = desk.sim.place(k(1));
            for n in 2..=MAX_DISPLAYS as u32 {
                let back = front.normal() * 0.12 * (n - 1) as f32;
                let side = front.rotation * Vec3::X * front.width * 0.6 * (n % 2) as f32;
                let p = Placement {
                    position: front.position - back + side,
                    ..front
                };
                desk.sim.world.placements.insert(k(n), p);
            }
            desk.sim.after(1000);
        }
        let before = desk.cutting();
        let thing = Thing::Display(k(1));
        let sim = &mut desk.sim;
        (sim.s.magnet, sim.s.drag) = (false, Drag::All);
        let from = sim.world.hold_any(thing, &sim.s).expect("taken");
        sim.world.resize_start(k(1)).expect("resized");
        let (head, mut most) = (sim.head.0, 0);
        for i in 1..=20 {
            let was = sim.world.apart.work();
            let width = from.width * (1.0 + 1.5 * i as f32 / 20.0);
            sim.world.resize(&sim.s, width, head);
            let p = sim.world.place(thing).expect("held");
            sim.world.drag(&sim.s, thing, p, head);
            let work = sim.world.apart.work() - was;
            assert!(
                work <= 4 * STEP_WORK,
                "stacked {stacked}: frame {i}: {work}"
            );
            most = most.max(work);
        }
        let grown = sim.place(k(1)).width / from.width;
        sim.world.resize_end();
        sim.world.let_go_of(thing, &sim.s, sim.now);
        sim.after(1000);
        let mut cut = desk.cutting();
        cut.retain(|c| !before.contains(c));
        eprintln!("stacked {stacked}: the most in a frame: {most} pairs; x{grown}");
        assert_eq!(cut, [], "stacked {stacked}: x{grown}");
        assert!(grown > 1.0, "stacked {stacked}: it grows, x{grown}");
        if stacked {
            // Every pair near (those cutting at first remembered how deep after the
            // first look, so the later frames look at fewer).
            assert!(most > 2 * STEP_WORK, "stacked: {most}: every pair near");
        }
    }
}

/// [`all_together_on_the_largest_desk_takes_little_work`] with a group: half the
/// stacked desk goes with the one resized, the rest makes room. The check that no bow
/// of the group comes to cut looks at a step's worth of pairs, and the steps after it
/// take that out of theirs: no frame looks at more pairs than four steps may.
#[test]
fn a_group_on_the_largest_desk_takes_little_work() {
    use prostir_proto::state::MAX_DISPLAYS;
    const QHD: (u32, u32) = (2560, 1440);
    let mut desk = Trial::curved(&[QHD; MAX_DISPLAYS], &SIZES, None, Curve::Strong);
    let front = desk.sim.place(k(1));
    for n in 2..=MAX_DISPLAYS as u32 {
        let back = front.normal() * 0.12 * (n - 1) as f32;
        let side = front.rotation * Vec3::X * front.width * 0.6 * (n % 2) as f32;
        let p = Placement {
            position: front.position - back + side,
            ..front
        };
        desk.sim.world.placements.insert(k(n), p);
    }
    desk.sim.after(1000);
    let before = desk.cutting();
    let thing = Thing::Display(k(1));
    let sim = &mut desk.sim;
    (sim.s.magnet, sim.s.drag) = (false, Drag::Row);
    let from = sim.world.hold_any(thing, &sim.s).expect("taken");
    sim.world.resize_start(k(1)).expect("resized");
    let slot = sim.world.slot_of(k(1)).expect("held");
    sim.world.grabs[slot].group = (2..=MAX_DISPLAYS as u32 / 2).map(k).collect();
    let (head, mut most, mut unbent) = (sim.head.0, 0, 0);
    for i in 1..=20 {
        let (was, elsewhere) = (sim.world.apart.work(), sim.world.apart.elsewhere());
        let width = from.width * (1.0 + 1.5 * i as f32 / 20.0);
        sim.world.resize(&sim.s, width, head);
        let p = sim.world.place(thing).expect("held");
        sim.world.drag(&sim.s, thing, p, head);
        let work = sim.world.apart.work() - was;
        assert!(work <= 4 * STEP_WORK, "frame {i}: {work}");
        most = most.max(work);
        unbent = unbent.max(sim.world.apart.elsewhere() - elsewhere);
    }
    let grown = sim.place(k(1)).width / from.width;
    sim.world.resize_end();
    sim.world.let_go_of(thing, &sim.s, sim.now);
    sim.after(1000);
    let mut cut = desk.cutting();
    cut.retain(|c| !before.contains(c));
    eprintln!("the most in a frame: {most} pairs, {unbent} for the group's bows; x{grown}");
    assert_eq!(cut, [], "x{grown}");
    // Most of a step's worth, never more (those cutting at first are remembered how
    // deep after the first look).
    assert!(
        unbent > STEP_WORK / 2 && unbent <= STEP_WORK,
        "the group's bows take {unbent}, a step may {STEP_WORK}"
    );
}

/// 2026-12-05, CI (glibc 2.39, where `atan2f`, `asinf` and `acosf` round otherwise than
/// glibc 2.43's): on a "Gentle" desk "All together" made smaller with both hands, the
/// hand turning it. A turn of the hand left two of it, 1 and 4, in each other by a hair
/// (0.09 mm past the slack) where they had touched; the next frame, which halved the
/// way to a size a fifth smaller, took them 4.3 mm into each other: what cut as a step
/// began was let cut however deep. Here the arrangement as it stood after that turn.
#[test]
fn all_together_made_smaller_cuts_no_deeper_than_it_did() {
    let at = |x: f32, y: f32, z: f32, q: [f32; 4], width: f32| Placement {
        position: Vec3::new(x, y, z),
        rotation: Quat::from_array(q),
        width,
    };
    let places = [
        (
            1,
            at(
                0.511_459_8,
                -0.060_217_045,
                -0.892_366_9,
                [-0.009_344_851, -0.251_138_03, -0.076_122, 0.964_908_2],
                0.690_725_15,
            ),
        ),
        (
            2,
            at(
                -0.818_04,
                0.131_081_22,
                -0.273_671_27,
                [0.052_798_677, 0.584_877_9, -0.055_625_394, 0.807_487_4],
                1.227_955_7,
            ),
        ),
        (
            3,
            at(
                0.700_286_75,
                -0.109_331_24,
                0.093_314_81,
                [-0.050_522_16, -0.750_141_9, -0.057_700_913, 0.656_814_34],
                1.650_065_5,
            ),
        ),
        (
            4,
            at(
                -0.097_356_08,
                0.128_401_43,
                -1.012_784_8,
                [0.021_320_19, 0.063_324_93, -0.075_622_84, 0.994_895_3],
                0.775_085_33,
            ),
        ),
        (
            101,
            at(
                -0.874_408_6,
                -0.619_344_2,
                -0.513_582_47,
                [-0.089_230_01, 0.364_700_08, -0.018_160_913, 0.926_661_8],
                0.490_272_76,
            ),
        ),
        (
            102,
            at(
                -0.514_211_06,
                -0.667_844_6,
                -0.843_984_25,
                [-0.089_230_01, 0.364_700_08, -0.018_160_913, 0.926_661_8],
                0.490_272_76,
            ),
        ),
    ];
    let sizes = [(1440, 2560), (2560, 1440), (3440, 1440), (1440, 2560)];
    let mut desk = Trial::curved(&sizes, &SIZES, None, Curve::Gentle).with_pc_displays(2);
    desk.sim.after(1000);
    for (id, p) in places {
        desk.sim.world.placements.insert(k(id), p);
        desk.sim.world.screens.get_mut(&k(id)).unwrap().shown = Some(p);
    }
    let depth = |desk: &Trial| {
        let w = &desk.sim.world;
        let face = |n: u32| {
            let p = *w.placement(k(n)).expect("placed");
            w.face(&desk.sim.s, k(n), &p, desk.height(n, &p))
        };
        space::cut_depth(&face(1), &face(4))
    };
    let was = depth(&desk);
    assert!(was > 0.0 && was < 0.0002, "{was}");
    let sim = &mut desk.sim;
    (sim.s.drag, sim.s.magnet) = (Drag::All, false);
    let thing = Thing::Display(k(3));
    sim.world.hold_any(thing, &sim.s).expect("taken");
    sim.world.resize_start(k(3)).expect("resized");
    sim.world.resize(&sim.s, 1.215_527_8, sim.head.0);
    // No deeper than the slack's half more (`cut_depth` finds it to a tenth of a
    // millimetre).
    let now = depth(&desk);
    assert!(
        now <= was + space::CUT_SLACK / 2.0 + 1e-4,
        "{was} m deep before, {now} after"
    );
}

/// Review of e61ef8cf: two of a piece that cut into each other as it is taken may go
/// on so as it is made larger "All together", as deep as at first scaled as the piece
/// is (a fixed depth let it grow by 0.06 % on the stacked largest desk). Two
/// 2560x1440 on "Gentle", one turned 50 degrees through the other's middle, made 1.4
/// times as large: it grows, and they are no deeper than at first times that.
#[test]
fn all_together_grows_with_two_in_each_other_as_deep_scaled() {
    const QHD: (u32, u32) = (2560, 1440);
    let mut desk = Trial::curved(&[QHD, QHD], &SIZES, None, Curve::Gentle);
    let one = desk.sim.place(k(1));
    let through = Placement {
        rotation: (Quat::from_rotation_y(0.87) * one.rotation).normalize(),
        ..one
    };
    desk.sim.world.placements.insert(k(2), through);
    desk.sim.world.screens.get_mut(&k(2)).unwrap().shown = Some(through);
    let depth = |desk: &Trial| {
        let w = &desk.sim.world;
        let face = |n: u32| {
            let p = *w.placement(k(n)).expect("placed");
            w.face(&desk.sim.s, k(n), &p, desk.height(n, &p))
        };
        space::cut_depth(&face(1), &face(2))
    };
    let was = depth(&desk);
    assert!(was > 0.05, "in each other: {was}");
    let sim = &mut desk.sim;
    (sim.s.drag, sim.s.magnet) = (Drag::All, false);
    let thing = Thing::Display(k(1));
    let from = sim.world.hold_any(thing, &sim.s).expect("taken");
    sim.world.resize_start(k(1)).expect("resized");
    for i in 1..=10 {
        let sim = &mut desk.sim;
        sim.world
            .resize(&sim.s, from.width * (1.0 + 0.04 * i as f32), sim.head.0);
        sim.after(11);
    }
    let grown = desk.sim.place(k(1)).width / from.width;
    let now = depth(&desk);
    eprintln!("x{grown}: {was} m deep at first, {now} now");
    assert!(grown > 1.3, "it grows: x{grown}");
    assert!(
        now <= was * grown + space::CUT_SLACK / 2.0 + 1e-4,
        "{was} m deep at first, {now} at x{grown}"
    );
}
