//! The floating menu panel. It is drawn on the CPU into an RGBA image and only
//! re-uploaded when something changes (hover, a click, news from the host). Pointing at
//! another button draws only that button's part of the picture again (see
//! [`Panel::damage`]), from copies kept after the first time.

#![forbid(unsafe_code)]

mod action;
mod colors;
mod draw;
mod images;
mod pages;
mod panel;
mod state;
mod widgets;

pub use action::{Action, Section, Tab};
pub use draw::area::Area;
pub use images::{cursor_image, menu_button_image, toast_pill};
pub use pages::SITE;
pub use panel::Panel;
#[cfg(feature = "preview")]
pub use state::DEV_HANDS_PAGES;
pub use state::{
    Asked, DevHands, DevView, EncodingChange, Failure, MonitorEntry, OfferWhy, PROFILES_PER_PAGE,
    PairingView, PhysicalEntry, Picture, Place, UiState, display_label,
};

pub const WIDTH: u32 = 1280;
pub const HEIGHT: u32 = 960;
/// The small menu by the left wrist, in pixels.
pub const WRIST_WIDTH: u32 = 512;
pub const WRIST_HEIGHT: u32 = 512;

#[cfg(test)]
mod tests;
