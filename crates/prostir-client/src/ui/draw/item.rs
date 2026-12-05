//! The items a page is made of (a text, a button, a note, a sector of the round menu), and the
//! math of the sectors.

use prostir_layout::m;
use tiny_skia::{Path, PathBuilder, Rect};

use crate::note::Kind;
use crate::ui::action::Action;
use crate::ui::draw::shapes::{circle, rect};

#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::ui) enum Style {
    Normal,
    Selected,
    /// A tab: the current one, or one to switch to.
    TabOn,
    TabOff,
    Danger,
    /// Asking to confirm a destructive action.
    Armed,
    Disabled,
}

#[derive(Debug)]
pub(in crate::ui) enum Item {
    Panel(Rect),
    Box(Rect, [u8; 4]),
    /// A small filled circle: a status light.
    Dot {
        x: f32,
        y: f32,
        r: f32,
        color: [u8; 4],
    },
    Text {
        x: f32,
        baseline: f32,
        size: f32,
        medium: bool,
        color: [u8; 4],
        text: String,
        /// How wide it may be (the panel's edge when wider); a longer text is drawn
        /// smaller (see [`Panel::fit`]).
        room: f32,
        /// It holds a name: shortened with an ellipsis where even the smallest size is
        /// too wide.
        shorten: bool,
    },
    Button {
        rect: Rect,
        label: String,
        /// The label's size: smaller when a long one does not fit (see [`Panel::fit`]).
        size: f32,
        style: Style,
        action: Option<Action>,
        /// The label is a name (a monitor's, as the PC calls it), not a text of the
        /// menu, in full: where it does not fit even at the smallest size, the label is
        /// shortened with an ellipsis (see [`Panel::fit`]), and pointed at, the button
        /// shows it whole above itself.
        full: Option<String>,
        /// What the button stands for, also while it is chosen or unavailable and
        /// `action` is none: the note about it is said under it (see [`Note::on`]).
        key: Option<Action>,
    },
    /// What the menu says under the button pressed (see [`Note`]): drawn over what
    /// lies below the button, on a box `rect` with a point towards the button at `tip`
    /// (x), up from the box's top, or down from its bottom where the box is above the
    /// button; none on the bottom line. Pressed, it goes.
    Note {
        rect: Rect,
        tip: Option<f32>,
        above: bool,
        /// Inside its own (tall) button: a press there is the button's.
        inside: bool,
        kind: Kind,
        text: String,
        size: f32,
        detail: Option<String>,
        detail_size: f32,
    },
    /// A ring sector around (`cx`, `cy`) from radius `r0` to `r1` and angle `a0` to
    /// `a1` (radians, clockwise from straight up), pressed like a button: the round
    /// palm menu. `r0` 0 and a full turn make a round button.
    Wedge {
        cx: f32,
        cy: f32,
        r0: f32,
        r1: f32,
        a0: f32,
        a1: f32,
        label: String,
        size: f32,
        style: Style,
        action: Option<Action>,
    },
}

impl Item {
    /// Where a shape is drawn (`None` for a text and a note, which are drawn wherever
    /// they reach).
    pub(in crate::ui) fn bounds(&self) -> Option<Rect> {
        match self {
            Item::Panel(r) | Item::Box(r, _) | Item::Button { rect: r, .. } => Some(*r),
            Item::Dot { x, y, r, .. } => Some(rect(x - r, y - r, 2.0 * r, 2.0 * r)),
            Item::Wedge { cx, cy, r1, .. } => Some(rect(cx - r1, cy - r1, 2.0 * r1, 2.0 * r1)),
            Item::Text { .. } | Item::Note { .. } => None,
        }
    }

    /// Whether (`x`, `y`) is on this wedge.
    pub(in crate::ui) fn wedge_contains(&self, x: f32, y: f32) -> bool {
        let Item::Wedge {
            cx,
            cy,
            r0,
            r1,
            a0,
            a1,
            ..
        } = self
        else {
            return false;
        };
        let (dx, dy) = (x - cx, y - cy);
        let r = (dx * dx + dy * dy).sqrt();
        let a = m::atan2(dx, -dy).rem_euclid(std::f32::consts::TAU);
        // A sector may run past a full turn (the one straight up).
        let within = |a: f32| a >= *a0 && a <= *a1;
        r >= *r0 && r <= *r1 && (within(a) || within(a + std::f32::consts::TAU))
    }
}

/// Where a wedge's label goes: the middle of the sector.
pub(in crate::ui) fn wedge_center(
    cx: f32,
    cy: f32,
    r0: f32,
    r1: f32,
    a0: f32,
    a1: f32,
) -> (f32, f32) {
    if r0 <= 0.0 {
        return (cx, cy);
    }
    let (r, a) = ((r0 + r1) / 2.0, (a0 + a1) / 2.0);
    (cx + r * m::sin(a), cy - r * m::cos(a))
}

/// The box around a ring sector (see [`Item::Wedge`]).
pub(in crate::ui) fn sector_bounds(cx: f32, cy: f32, r0: f32, r1: f32, a0: f32, a1: f32) -> Rect {
    let at = |r: f32, a: f32| (cx + r * m::sin(a), cy - r * m::cos(a));
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for i in 0..=32 {
        let a = a0 + (a1 - a0) * i as f32 / 32.0;
        for r in [r0.max(0.0), r1] {
            let (x, y) = at(r, a);
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
    }
    rect(x0, y0, x1 - x0, y1 - y0)
}

/// A ring sector as a path (see [`Item::Wedge`]), `None` if degenerate.
pub(in crate::ui) fn sector(cx: f32, cy: f32, r0: f32, r1: f32, a0: f32, a1: f32) -> Option<Path> {
    if r0 <= 0.0 && a1 - a0 >= std::f32::consts::TAU - 1e-3 {
        return circle(cx, cy, r1);
    }
    let at = |r: f32, a: f32| (cx + r * m::sin(a), cy - r * m::cos(a));
    let steps = 32;
    let mut pb = PathBuilder::new();
    let (x, y) = at(r1, a0);
    pb.move_to(x, y);
    for i in 1..=steps {
        let (x, y) = at(r1, a0 + (a1 - a0) * i as f32 / steps as f32);
        pb.line_to(x, y);
    }
    for i in (0..=steps).rev() {
        let (x, y) = at(r0, a0 + (a1 - a0) * i as f32 / steps as f32);
        pb.line_to(x, y);
    }
    pb.close();
    let path = pb.finish();
    debug_assert!(path.is_some(), "degenerate sector at {cx}, {cy}");
    path
}
