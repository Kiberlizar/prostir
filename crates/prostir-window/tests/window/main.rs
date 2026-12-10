//! The window driven by name and by keyboard, the way a screen reader or a keyboard
//! user would, on the mock service. Nothing is drawn, so no graphics card is needed.

// The pictures test shares `tests/common/` with this program, so it stays where it is.
#[path = "../common/mod.rs"]
mod common;

mod arrange;
mod first_run;
mod headsets;
mod look;
mod monitors;
mod overview;
mod sound;
