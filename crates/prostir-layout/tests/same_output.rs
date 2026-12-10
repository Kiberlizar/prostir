//! A guard for rewriting the planner and "Line up" without changing what they decide:
//! the plans and the line-ups of a fixed set of seeded scenes, written down once in
//! `data/same_output.txt`, and compared line by line.
//!
//! The desk plans are whole pixels; the line-ups are the `f32` bits of every
//! placement, the same on every machine (`prostir_layout::m` and glam's `scalar-math`).
//! So a rewrite that keeps this file is one the PC and the headset cannot tell from the
//! code before it.
//!
//! The file is written again only for a change meant to move a monitor:
//! `PROSTIR_LAYOUT_WRITE=1 cargo test -p prostir-layout --test same_output`, and the
//! pull request says why every changed line changed.

mod common;

use std::collections::BTreeMap;
use std::fmt::Write as _;

use common::*;
use prostir_layout::desk::{self, Desk, Spot};
use prostir_layout::space::{Monitor, Placement};
use prostir_layout::tidy::{glued_pairs, line_up_keeping};

const PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/same_output.txt");

/// A plan as one line: each output's key, place and size, by key.
fn plan_line(plan: &[Spot<u8>]) -> String {
    let mut spots = plan.to_vec();
    spots.sort_by_key(|s| s.id);
    let mut s = String::new();
    for p in spots {
        let _ = write!(s, " {}:{},{},{}x{}", p.id, p.x, p.y, p.w, p.h);
    }
    s
}

/// The headset's plan of a scene, and the PC's plan of the boxes the headset sends.
fn write_scene_plan(out: &mut String, name: &str, i: usize, scene: &Scene) {
    let (rows, plan) = pipeline(scene);
    let desk = Desk {
        rows,
        main: scene.main,
        ..Desk::default()
    };
    let pc = desk::plan(&desk, |k| scene.size(k), &desk::as_boxes(&plan));
    let _ = writeln!(out, "plan {name} {i}{}", plan_line(&plan));
    let _ = writeln!(out, "pc {name} {i}{}", plan_line(&pc));
}

/// One placement as the bits of its position, rotation and width.
fn placement_line(p: &Placement) -> String {
    let mut s = String::new();
    for v in p
        .position
        .to_array()
        .into_iter()
        .chain(p.rotation.to_array())
        .chain([p.width])
    {
        let _ = write!(s, " {:08x}", v.to_bits());
    }
    s
}

fn write_lined(out: &mut String, name: &str, i: usize, lined: &BTreeMap<u8, Placement>) {
    for (k, p) in lined {
        let _ = writeln!(out, "line {name} {i} {k}{}", placement_line(p));
    }
}

/// `scene` with every monitor carried `by` times further from the eye: their glued
/// seams open in the room though they still meet as seen.
fn carried(scene: &Scene, by: f32) -> Scene {
    let frame = scene.frame;
    Scene {
        monitors: scene
            .monitors
            .iter()
            .map(|m| {
                let mut p = frame.unplace(m.placement);
                p.position *= by;
                p.width *= by;
                Monitor {
                    placement: frame.place(p),
                    ..*m
                }
            })
            .collect(),
        frame,
        main: scene.main,
    }
}

/// "Line up" of a scene as the headset does it, then again with the monitors carried
/// away from the eye, the pairs glued before kept glued, on a curve when given.
fn write_line_up(out: &mut String, name: &str, i: usize, scene: &Scene, curve: Option<f32>) {
    let rows = rows_now(scene);
    let lid = scene.get(MIRROR).map(|m| m.id);
    let (all, frame, main) = (&scene.monitors, &scene.frame, scene.main);
    let lined = line_up_keeping(all, frame, main, Some(&rows), lid, &[], None, curve);
    write_lined(out, name, i, &lined);
    let glued = glued_pairs(all, frame, main, Some(&rows), lid);
    let far = carried(scene, 1.04);
    let mut kept = Vec::new();
    let again = line_up_keeping(
        &far.monitors,
        &far.frame,
        far.main,
        Some(&rows),
        lid,
        &glued,
        Some(&mut kept),
        curve,
    );
    let _ = writeln!(out, "glued {name} {i} {glued:?} kept {kept:?}");
    write_lined(out, &format!("{name}-carried"), i, &again);
}

/// Everything the guard holds, as the text of `data/same_output.txt`.
fn everything() -> String {
    let mut out = String::new();

    // Desk plans: the headset's from the room, the PC's from its boxes.
    let mut rng = Rng::new(0x655_0001);
    for i in 0..120 {
        let scene = preset_scene(&mut rng).0;
        write_scene_plan(&mut out, "preset", i, &scene);
    }
    let mut rng = Rng::new(0x655_0002);
    for i in 0..120 {
        let (deliberate, below) = (rng.chance(50), rng.chance(25));
        let noise = rng.pick(&[0.0, 0.01, 0.03]);
        let scene = rows_scene(&mut rng, deliberate, noise, below);
        write_scene_plan(&mut out, "rows", i, &scene);
    }
    let mut rng = Rng::new(0x655_0003);
    for i in 0..200 {
        let scene = hand_scene(&mut rng);
        write_scene_plan(&mut out, "hand", i, &scene);
    }
    let mut rng = Rng::new(0x655_0004);
    for i in 0..60 {
        let scene = symmetric_scene(&mut rng).0;
        write_scene_plan(&mut out, "symmetric", i, &scene);
    }
    // Nonsense boxes, with a laptop screen, other displays and window panels: the plan
    // and the plan of that plan.
    let mut rng = Rng::new(0x655_0005);
    for i in 0..200 {
        let (desk, boxes, sizes) = random_desk(&mut rng);
        let size = |k: u8| sizes.get(&k).copied();
        let plan = desk::plan(&desk, size, &boxes);
        let again = desk::plan(&desk, size, &desk::as_boxes(&plan));
        let _ = writeln!(out, "plan boxes {i}{}", plan_line(&plan));
        let _ = writeln!(out, "pc boxes {i}{}", plan_line(&again));
    }

    // "Line up".
    let mut rng = Rng::new(0x655_0006);
    for i in 0..60 {
        let (scene, _, factor) = preset_scene_curved(&mut rng);
        write_line_up(&mut out, "preset", i, &scene, factor.map(|f| 1.2 * f));
    }
    let mut rng = Rng::new(0x655_0007);
    for i in 0..100 {
        let scene = hand_scene(&mut rng);
        write_line_up(&mut out, "hand", i, &scene, None);
    }
    let mut rng = Rng::new(0x655_0008);
    for i in 0..30 {
        let scene = symmetric_scene(&mut rng).0;
        write_line_up(&mut out, "symmetric", i, &scene, None);
    }
    let mut rng = Rng::new(0x655_0009);
    for i in 0..30 {
        let scene = tidy_row(&mut rng);
        write_line_up(&mut out, "tidy", i, &scene, Some(1.2));
    }
    out
}

#[test]
fn plans_and_line_ups_stay_as_written_down() {
    let now = everything();
    if std::env::var_os("PROSTIR_LAYOUT_WRITE").is_some_and(|v| v == "1") {
        std::fs::write(PATH, &now).expect("write the guard file");
        return;
    }
    let written = include_str!("data/same_output.txt");
    // Every line that differs, so one run shows the whole of a change.
    let (mut a, mut b) = (written.lines(), now.lines());
    let (mut line, mut differ) = (0, String::new());
    loop {
        line += 1;
        match (a.next(), b.next()) {
            (None, None) => break,
            (was, is) if was != is => {
                let _ = writeln!(
                    differ,
                    "line {line}:\n  as written: {}\n  now:        {}",
                    was.unwrap_or("(none)"),
                    is.unwrap_or("(none)")
                );
            }
            _ => {}
        }
    }
    assert!(
        differ.is_empty(),
        "data/same_output.txt differs from what the code gives now:\n{differ}"
    );
}
