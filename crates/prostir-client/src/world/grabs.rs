//! What the hands do with the room: taking, carrying, resizing and letting go of monitors
//! and the groups that go along with one, and the magnet.
//!
//! These are methods of [`World`](super::World). The fields they work on are in `World`
//! itself, in the parent module.

mod hold;
mod release;
mod resize;
