//! The floating menu panel. It is drawn on the CPU into an RGBA image and only
//! re-uploaded when something changes (hover, a click, news from the host). Pointing at
//! another button draws only that button's part of the picture again (see
//! [`Panel::damage`]), from copies kept after the first time.
//!
//! The files: `state` (what the app tells the menu to show), `action` (what its buttons
//! do), `colors` (every colour, named for what it is for), `draw` (the items of a page,
//! the parts of its picture, the shapes), `panel` (the panel itself: pointing, fitting
//! texts, notes, painting), `pages` (what each page puts on the panel), `widgets` (parts
//! several pages share), `images` (the pictures of the layers apart from the menu's) and
//! `tests`. The golden test among them keeps hashes of what the menu draws and answers:
//! a change that is not meant to change the look leaves them as they are, and one that
//! is writes them anew (`PROSTIR_BLESS=1`, see `tests/golden`).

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
