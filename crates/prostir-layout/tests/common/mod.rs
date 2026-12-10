//! What the layout tests share: a seeded generator of arrangements (the same failing
//! case comes back from the same seed), the headset's pipeline, a checker for every
//! invariant of `plans/layout-math.md`, the continuity measure, and a shrinker that
//! turns a failing case into a smallest one.

#![allow(
    dead_code,
    unused_imports,
    reason = "each test binary that includes this module uses only some of its helpers"
)]

mod check;
mod generator;
mod lining_up;
mod pipeline;
mod shrink;

pub use check::*;
pub use generator::*;
pub use lining_up::*;
pub use pipeline::*;
pub use shrink::*;
