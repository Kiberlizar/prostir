//! The headset's pipeline as the tests run it: the rows from the view, then the plan
//! from the room, with no history of earlier frames. Every test that checks a plan
//! takes it from here, so they all start from the same plan.

use prostir_layout::desk::{self, Desk, Spot};
use prostir_layout::rows::rows_of;

use super::generator::Scene;

/// The headset's pipeline without history: rows from the view, the plan from the room.
pub fn pipeline(scene: &Scene) -> (Vec<Vec<u8>>, Vec<Spot<u8>>) {
    let room = scene.room();
    let ids: Vec<u8> = scene.monitors.iter().map(|m| m.id).collect();
    let rows = rows_of(&ids, &room, None);
    let desk = Desk {
        rows: rows.clone(),
        main: scene.main,
        ..Desk::default()
    };
    let plan = desk::plan(&desk, |k| scene.size(k), &room);
    (rows, plan)
}

pub fn spot(plan: &[Spot<u8>], id: u8) -> Option<Spot<u8>> {
    plan.iter().find(|s| s.id == id).copied()
}

/// Relative to `reference`, sorted by id.
pub fn relative(plan: &[Spot<u8>], reference: u8) -> Vec<Spot<u8>> {
    let r = spot(plan, reference).expect("reference placed");
    let mut v: Vec<Spot<u8>> = plan
        .iter()
        .map(|s| Spot {
            x: s.x - r.x,
            y: s.y - r.y,
            ..*s
        })
        .collect();
    v.sort_by_key(|s| s.id);
    v
}
