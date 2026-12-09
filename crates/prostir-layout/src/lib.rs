//! Where Prostir's monitors go, as pure functions both sides share: only vector math
//! (`glam`), no input or output and nothing tied to an operating system, so the PC and
//! the headset use the same code and everything here is tested on the PC. The
//! invariants each part keeps, and why, are in `plans/layout-math.md`; the tests in
//! `tests/` check them over thousands of seeded arrangements.
//!
//! The pipeline, from the room to the PC desktop:
//!
//! 1. [`space::see`]: every monitor as the eye sees it, an angular rectangle in the
//!    arrangement's frame (upright, or tilted for lying down).
//! 2. [`rows::rows_of`]: rows from what is seen, with hysteresis (a monitor between two
//!    rows joins one; a hand's tremor moves nothing between rows).
//! 3. [`desk::plan`]: the desktop from the rows and a [`desk::View`] of how monitors
//!    stand along the edges they share: the headset passes the room
//!    ([`view::Room`]) for its preview and what it sends, the PC the headset's plan as
//!    boxes ([`desk::Boxes`]) and lays the desktop out, the one result that counts.
//!    Planning a plan again gives the same plan, so the preview is usually the
//!    desktop; nothing between the two relies on it.
//!
//! And the arrangement in the room, on request only (the headset):
//!
//! - [`circle::arrange`]: the widening circle (one row up to 210°, the radius grows to
//!   1.5 m, then two and three rows above the main one).
//! - [`place::place_new`]: a new monitor next to the arrangement, moving nothing; or
//!   [`place::into_row`], into the main row, for one far wider than its circle that
//!   would otherwise be out of view ([`space::in_view`]).
//! - [`tidy::line_up`]: every row straightened on its own surface, rows never merged.
//! - [`size::Size`]: how large a new monitor is made for its pixels (the same metres per
//!   pixel for all, or as the headset shows it, "1:1"), and [`circle::largest_scale`]:
//!   the largest scale at which a preset keeps its circle and every monitor in view.
//!
//! Every number it works out is the same on every C library, operating system and CPU
//! architecture: [`m`] has the sine, the arctangent and the rest from the pure Rust
//! `libm`, not the C library of the system (which differs in the last bits), and `glam`
//! is built with `scalar-math`, so x86 and ARM do the same operations in the same order
//! (see [`m`]). The tests of the random desks and the pinned desks rely on it. Nothing
//! between the PC and the headset depends on these bits: the PC alone computes the
//! desktop and sends where each monitor went.
//!
//! Every function is generic over the key that names a monitor (`K: Copy + Ord`), so
//! the numbers each side uses can change without changing the rules.

// Pure maths on vectors: no unsafe code at all.
#![forbid(unsafe_code)]
// No `unwrap` or `expect` outside tests (a panic is `unreachable!` or `assert!` with a
// message), and a clone of an `Arc` or `Rc` is written `Arc::clone(&x)`. Tests are
// exempt through `clippy.toml`.
#![warn(clippy::unwrap_used, clippy::expect_used, clippy::clone_on_ref_ptr)]

pub mod circle;
pub mod desk;
pub mod m;
pub mod place;
pub mod rows;
pub mod size;
pub mod space;
pub mod tidy;
pub mod view;
