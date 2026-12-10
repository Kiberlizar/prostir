//! Shrinking of a failing case: a scene is cut down to the fewest monitors that still
//! fail, because a failure on three monitors is easier to read than the same one on
//! twelve. Next to it are the sizes the monitors of a scene stream at, which a plan is
//! checked against, and the plan as a short text for the message of a failure.

use prostir_layout::desk::{Size, Spot};

use super::generator::Scene;

// ---------------------------------------------------------------- shrinking

/// The smallest scene (fewest monitors) for which `fails` still holds: monitors are taken
/// out one at a time while it does.
pub fn shrink(scene: &Scene, fails: impl Fn(&Scene) -> bool) -> Scene {
    let mut best = scene.clone();
    'outer: loop {
        for i in 0..best.monitors.len() {
            if best.monitors.len() <= 1 {
                break 'outer;
            }
            let mut s = best.clone();
            let gone = s.monitors.remove(i).id;
            if s.main == Some(gone) {
                s.main = s.monitors.first().map(|m| m.id);
            }
            if fails(&s) {
                best = s;
                continue 'outer;
            }
        }
        break;
    }
    best
}

pub fn sizes_of(scene: &Scene) -> Vec<(u8, Size)> {
    scene
        .monitors
        .iter()
        .map(|m| {
            (
                m.id,
                Size {
                    w: m.px.w as i32,
                    h: m.px.h as i32,
                },
            )
        })
        .collect()
}

/// The plan as a short text.
pub fn describe_plan(plan: &[Spot<u8>]) -> String {
    let mut v = plan.to_vec();
    v.sort_by_key(|s| s.id);
    v.iter()
        .map(|s| format!("{}:{}x{}@{},{}", s.id, s.w, s.h, s.x, s.y))
        .collect::<Vec<_>>()
        .join(" ")
}
