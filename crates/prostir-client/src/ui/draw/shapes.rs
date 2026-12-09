//! Shapes, and the items made of them: rectangles, circles, texts, buttons.

use prostir_layout::m;
use tiny_skia::{FillRule, Paint, Path, PathBuilder, Rect, Stroke};

use crate::ui::action::Action;
use crate::ui::draw::area::Canvas;
use crate::ui::draw::item::{Item, Style};

/// The smallest a text or label is drawn to make it fit.
pub(in crate::ui) const SMALLEST: f32 = 13.0;

pub(in crate::ui) fn button_font_size(label: &str) -> f32 {
    match label {
        "×" => 32.0,
        "‹" | "›" => 34.0,
        l if l.len() == 1 => 26.0,
        _ => 19.0,
    }
}

pub(in crate::ui) fn overlap(a: &Rect, b: &Rect) -> bool {
    a.left() < b.right() && b.left() < a.right() && a.top() < b.bottom() && b.top() < a.bottom()
}

/// The smallest rectangle holding both.
pub(in crate::ui) fn union(a: &Rect, b: &Rect) -> Rect {
    let (l, t) = (a.left().min(b.left()), a.top().min(b.top()));
    let (r, bottom) = (a.right().max(b.right()), a.bottom().max(b.bottom()));
    rect(l, t, r - l, bottom - t)
}

// Shapes that come out degenerate (negative or non-finite sizes) are a bug, caught
// by the debug asserts in tests. In the app they are drawn as nothing: one bad shape
// must not close the menu, and with it the app.

/// A circle, `None` if degenerate.
pub(in crate::ui) fn circle(cx: f32, cy: f32, r: f32) -> Option<Path> {
    let path = (r > 0.0 && r.is_finite())
        .then(|| {
            let n = (r * std::f32::consts::TAU / 3.0).ceil().clamp(12.0, 128.0) as usize;
            let mut pb = PathBuilder::new();
            pb.move_to(cx + r, cy);
            arc(&mut pb, (cx, cy), r, 0.0, std::f32::consts::TAU, n);
            pb.close();
            pb.finish()
        })
        .flatten();
    debug_assert!(
        path.is_some(),
        "degenerate circle at {cx}, {cy}, radius {r}"
    );
    path
}

/// A rectangle; a degenerate one becomes an empty one at a finite spot.
pub(in crate::ui) fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    let r = Rect::from_xywh(x, y, w, h);
    debug_assert!(r.is_some(), "degenerate rect at {x}, {y}, size {w} x {h}");
    r.unwrap_or_else(|| {
        let finite = |v: f32| {
            if v.is_finite() {
                v.clamp(-1e6, 1e6)
            } else {
                0.0
            }
        };
        let (x, y, w, h) = (finite(x), finite(y), finite(w), finite(h));
        match Rect::from_xywh(x, y, w.max(0.0), h.max(0.0)) {
            Some(r) => r,
            None => unreachable!("{x}, {y}, {w}, {h} are finite, bounded and not negative"),
        }
    })
}

pub(in crate::ui) fn text(
    x: f32,
    baseline: f32,
    size: f32,
    medium: bool,
    color: [u8; 4],
    s: &str,
) -> Item {
    Item::Text {
        x,
        baseline,
        size,
        medium,
        color,
        text: s.to_owned(),
        room: f32::INFINITY,
        shorten: false,
    }
}

/// The texts among `items` with no room of their own stay in the column from `x`, `w`
/// wide: a longer one is drawn smaller rather than run into the next column.
pub(in crate::ui) fn in_column(items: &mut [Item], x: f32, w: f32) {
    for item in items {
        if let Item::Text { x: at, room, .. } = item
            && room.is_infinite()
        {
            *room = (x + w - *at).max(0.0);
        }
    }
}

/// A text that may be at most `room` wide (in a column, on a tile).
pub(in crate::ui) fn text_in(room: f32, item: Item) -> Item {
    match item {
        Item::Text {
            x,
            baseline,
            size,
            medium,
            color,
            text,
            shorten,
            ..
        } => Item::Text {
            x,
            baseline,
            size,
            medium,
            color,
            text,
            room,
            shorten,
        },
        other => other,
    }
}

pub(in crate::ui) fn button(rect: Rect, label: &str, style: Style, action: Option<Action>) -> Item {
    Item::Button {
        rect,
        label: label.to_owned(),
        size: button_font_size(label),
        style,
        action,
        full: None,
        key: action,
    }
}

/// A button labelled with a monitor's `name` at `size`, centred on it: smaller where
/// it does not fit, then shortened with an ellipsis (see [`Panel::fit`]).
pub(in crate::ui) fn name_button(
    rect: Rect,
    name: &str,
    size: f32,
    style: Style,
    action: Option<Action>,
) -> Item {
    Item::Button {
        rect,
        label: name.to_owned(),
        size,
        style,
        action,
        full: Some(name.to_owned()),
        key: action,
    }
}

/// A rounded rectangle, `None` if degenerate.
pub(in crate::ui) fn rounded(r: Rect, radius: f32) -> Option<Path> {
    use std::f32::consts::{FRAC_PI_2, PI};
    let rad = radius.min(r.width() / 2.0).min(r.height() / 2.0).max(0.0);
    let (l, t, rt, b) = (r.left(), r.top(), r.right(), r.bottom());
    // Each corner a few straight steps (a tenth of a pixel off the arc at most).
    let n = (rad / 1.5).ceil().clamp(2.0, 24.0) as usize;
    let mut pb = PathBuilder::new();
    pb.move_to(l + rad, t);
    pb.line_to(rt - rad, t);
    arc(&mut pb, (rt - rad, t + rad), rad, -FRAC_PI_2, 0.0, n);
    pb.line_to(rt, b - rad);
    arc(&mut pb, (rt - rad, b - rad), rad, 0.0, FRAC_PI_2, n);
    pb.line_to(l + rad, b);
    arc(&mut pb, (l + rad, b - rad), rad, FRAC_PI_2, PI, n);
    pb.line_to(l, t + rad);
    arc(&mut pb, (l + rad, t + rad), rad, PI, 1.5 * PI, n);
    pb.close();
    let path = pb.finish();
    debug_assert!(path.is_some(), "degenerate rounded rect {r:?}");
    path
}

/// An arc around `center` of radius `r` from angle `a0` to `a1` (radians, clockwise on
/// the screen from the right), in `n` straight steps, its start already in `pb`.
/// Straight steps rather than curves: a shape cut at the edge of a part of the picture
/// is then drawn there as it is in the whole picture (see `Panel::draw_part`).
fn arc(pb: &mut PathBuilder, (cx, cy): (f32, f32), r: f32, a0: f32, a1: f32, n: usize) {
    for i in 1..=n {
        let a = a0 + (a1 - a0) * i as f32 / n as f32;
        pb.line_to(cx + r * m::cos(a), cy + r * m::sin(a));
    }
}

/// Outlines `path`; nothing when there is none (a degenerate shape).
pub(in crate::ui) fn stroke(
    c: &mut Canvas<'_>,
    path: Option<Path>,
    [r, g, b, a]: [u8; 4],
    width: f32,
) {
    let Some(path) = path else { return };
    let mut paint = Paint::default();
    paint.set_color_rgba8(r, g, b, a);
    paint.anti_alias = true;
    let stroke = Stroke {
        width,
        ..Stroke::default()
    };
    let t = c.transform();
    c.pm.stroke_path(&path, &paint, &stroke, t, None);
}

/// Fills `path`; nothing when there is none (a degenerate shape).
pub(in crate::ui) fn fill(c: &mut Canvas<'_>, path: Option<Path>, [r, g, b, a]: [u8; 4]) {
    let Some(path) = path else { return };
    let mut paint = Paint::default();
    paint.set_color_rgba8(r, g, b, a);
    paint.anti_alias = true;
    let t = c.transform();
    c.pm.fill_path(&path, &paint, FillRule::Winding, t, None);
}
