//! The menu's colours, each named for what it is for (RGBA, not premultiplied). Nothing
//! in the menu's drawing names a colour by its numbers: a change of the look is a
//! change of this file, and the golden test (`tests/golden`) says what it changed.

/// No fill at all.
pub(in crate::ui) const NONE: [u8; 4] = [0, 0, 0, 0];

// Text

/// Text on the dark panel.
pub(in crate::ui) const TEXT: [u8; 4] = [232, 234, 240, 255];
/// Secondary text: light enough to read comfortably in the headset.
pub(in crate::ui) const MUTED: [u8; 4] = [168, 175, 190, 255];
/// Section titles above groups of options.
pub(in crate::ui) const SECTION: [u8; 4] = [206, 211, 222, 255];
/// Text of a button that is unavailable.
pub(in crate::ui) const DISABLED_TEXT: [u8; 4] = [112, 118, 132, 255];
/// Text on a button that is filled, and the strokes of the pointer and the menu button.
pub(in crate::ui) const WHITE: [u8; 4] = [255, 255, 255, 255];
/// The second line of a tile that is on.
pub(in crate::ui) const TILE_SUB: [u8; 4] = [225, 235, 255, 255];

// Status and accent

/// Status lights.
pub(in crate::ui) const GOOD: [u8; 4] = [74, 222, 128, 255];
pub(in crate::ui) const WAIT: [u8; 4] = [251, 191, 36, 255];
pub(in crate::ui) const ACCENT: [u8; 4] = [61, 126, 255, 255];
pub(in crate::ui) const DANGER: [u8; 4] = [255, 107, 107, 255];
/// A button asking to confirm what cannot be undone, and a dangerous one pointed at.
pub(in crate::ui) const ARMED: [u8; 4] = [220, 70, 70, 255];

// The dark surfaces, a little more or less see-through

/// The menu's panel.
pub(in crate::ui) const PANEL: [u8; 4] = [16, 18, 24, 240];
/// The pills of the buttons on their own layers, the toast and the wrist menu's disc.
pub(in crate::ui) const PILL: [u8; 4] = [16, 18, 24, 235];
/// The round button that opens the menu.
pub(in crate::ui) const MENU_BUTTON: [u8; 4] = [16, 18, 24, 225];
/// The whole name of a monitor, shown over its button pointed at.
pub(in crate::ui) const TIP: [u8; 4] = [16, 18, 24, 245];
/// The box of a note under a button.
pub(in crate::ui) const NOTE_BOX: [u8; 4] = [26, 30, 40, 255];
/// Where a monitor being added will appear: its frame and its inside.
pub(in crate::ui) const PLACEHOLDER_FRAME: [u8; 4] = [120, 160, 255, 150];
pub(in crate::ui) const PLACEHOLDER_FILL: [u8; 4] = [16, 18, 24, 170];
/// The dark rim of the pointer's dot.
pub(in crate::ui) const CURSOR_RIM: [u8; 4] = [20, 22, 28, 200];

// Buttons: white at some opacity over the panel

/// A button, and a sector of the wrist menu.
pub(in crate::ui) const BUTTON: [u8; 4] = [255, 255, 255, 20];
/// A button pointed at.
pub(in crate::ui) const BUTTON_HOVER: [u8; 4] = [255, 255, 255, 46];
/// A sector of the wrist menu pointed at.
pub(in crate::ui) const WEDGE_HOVER: [u8; 4] = [255, 255, 255, 52];
/// The tab that is open.
pub(in crate::ui) const TAB_ON: [u8; 4] = [255, 255, 255, 34];
/// Another tab pointed at.
pub(in crate::ui) const TAB_HOVER: [u8; 4] = [255, 255, 255, 22];
/// The outline of a button that is unavailable.
pub(in crate::ui) const DISABLED_EDGE: [u8; 4] = [255, 255, 255, 26];
/// The edge of the label over a name that is shortened.
pub(in crate::ui) const TIP_EDGE: [u8; 4] = [255, 255, 255, 40];

// Places on the panel: white at some opacity too

/// The map of the monitors, and a row of a list (a window, a display of the PC).
pub(in crate::ui) const BOX_FAINT: [u8; 4] = [255, 255, 255, 8];
/// A strip behind buttons, and a row of the paired PCs.
pub(in crate::ui) const BOX_SOFT: [u8; 4] = [255, 255, 255, 10];
/// A card with a text on it: a step, a tip, a version.
pub(in crate::ui) const CARD: [u8; 4] = [255, 255, 255, 12];
/// A display of the PC itself, on the map.
pub(in crate::ui) const MAP_DISPLAY: [u8; 4] = [255, 255, 255, 14];
/// The line between the list of profiles and what is chosen.
pub(in crate::ui) const DIVIDER: [u8; 4] = [255, 255, 255, 14];
/// What is typed, or the code to type, in a box.
pub(in crate::ui) const FIELD: [u8; 4] = [255, 255, 255, 16];
/// The line under the header.
pub(in crate::ui) const RULE: [u8; 4] = [255, 255, 255, 18];
