//! Where monitors float in the room, how controllers move them, and the files of the
//! arrangement.
//!
//! How the monitors are arranged (the presets, a new monitor, "Line up"), the rows they
//! make and the PC desktop made of those is `prostir_layout`, the code the PC runs too;
//! here the headset's state goes in and out of it. Pure functions, by topic: where a
//! ray meets a monitor ([`hit`]), the magnet ([`stick`]), the presets, a new monitor
//! and "Line up" ([`arrange`]), the room made for one being resized ([`apart`]), cinema
//! ([`cinema`]), a thing held ([`grab`]), where a monitor may stand ([`limit`]), the PC's
//! own displays put clear of the monitors as seen ([`clear`]), the PC's desktop
//! ([`desktop`]), the order of drawing ([`draw`]) and the files ([`saved`]).

#![forbid(unsafe_code)]

mod apart;
mod arrange;
mod cinema;
mod clear;
mod desktop;
mod draw;
mod grab;
mod hit;
mod limit;
mod saved;
mod stick;
#[cfg(test)]
mod tests;

#[cfg(test)]
pub use apart::seen_shared;
pub use apart::{Apart, Begin, Role, Rule, SEEN_SLACK, seen_depth};
pub use arrange::{
    Circle, Physical, ahead, alone_out_of_view, arrange, arrange_sized, carried, clear_along_up,
    covers_any, cut_any, edge_to, facing_yaw, frame, further, glued_pairs, hidden_pairs, in_view,
    kept_to, largest_scale, left_of, level_towards, lifted, line_up, line_up_keeping, make_room,
    meeting_pairs, place_in_view, place_new, place_waiting, preset_radius, preset_radius_sized,
    refit, seam_gaps, spread, tilt,
};
pub use cinema::{cinema, cinema_choice};
pub use clear::{
    Allowed, CLEAR_WORK, Clear, Cleared, Face, Limits, Turn, clear_group, eyes, seen_depths, turned,
};
pub use desktop::{DeskMap, Desktop, DesktopMemo};
pub use draw::{DRAW_HOLD, draw_order};
pub use grab::Grab;
pub use hit::{
    Against, Cylinder, Hit, Ray, against, hit, hit_surface, image_frame, image_point, image_uv,
    image_width,
};
#[cfg(test)]
pub use limit::nearest;
pub use limit::{Bounds, Keep, limit, within};
pub use prostir_layout::space::cut;
pub use saved::{Arrangement, Desk, PixelSize, parse_keyboard, write_keyboard};
pub(crate) use saved::{parse_place, parse_radius, parse_tilt, placed_well, upright, write_place};
pub use stick::{
    MATCH_SIZE, Stick, StickScratch, carried_with, glued_group, seen_as_before, seen_edge_to_edge,
    stick, stick_group, stick_group_on_wall, stick_on_wall,
};

pub use prostir_layout::circle::{OVERHEAD_PITCH, RADIUS, VIEW_RADIUS};

/// What the arrangement's rules take a monitor's number to be: a display of a PC in
/// the headset ([`crate::ids::DisplayKey`]), any number in the tests. The rules never
/// look into it.
pub trait Key: Copy + Ord + std::hash::Hash {}

impl<K: Copy + Ord + std::hash::Hash> Key for K {}
pub use prostir_layout::size::{Size, Sizes, shown_scale};
pub use prostir_layout::space::{METRES_PER_PIXEL, Placement, facing};
