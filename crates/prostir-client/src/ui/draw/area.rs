//! A part of the menu's picture: the area, the canvas it is drawn on, and the copies kept of it.

use tiny_skia::{Pixmap, PixmapMut, Rect, Transform};

/// A part of the menu's picture, in whole pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Area {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

impl Area {
    pub const EMPTY: Area = Area {
        x: 0,
        y: 0,
        w: 0,
        h: 0,
    };

    /// `r` and `margin` around it, within a picture `pw`×`ph`; none outside it.
    pub(in crate::ui) fn around(r: Rect, margin: f32, pw: u32, ph: u32) -> Option<Self> {
        let clamp = |v: f32, max: u32| v.clamp(0.0, max as f32) as u32;
        let (x0, y0) = (
            clamp((r.left() - margin).floor(), pw),
            clamp((r.top() - margin).floor(), ph),
        );
        let (x1, y1) = (
            clamp((r.right() + margin).ceil(), pw),
            clamp((r.bottom() + margin).ceil(), ph),
        );
        (x1 > x0 && y1 > y0).then_some(Self {
            x: x0,
            y: y0,
            w: x1 - x0,
            h: y1 - y0,
        })
    }

    /// Larger by `by` on each side, within a picture `pw`×`ph`.
    pub(in crate::ui) fn grown(self, by: u32, pw: u32, ph: u32) -> Self {
        let (x0, y0) = (self.x.saturating_sub(by), self.y.saturating_sub(by));
        let (x1, y1) = (
            (self.x + self.w + by).min(pw),
            (self.y + self.h + by).min(ph),
        );
        Self {
            x: x0,
            y: y0,
            w: x1 - x0,
            h: y1 - y0,
        }
    }

    /// The smallest area holding both.
    pub fn union(self, other: Self) -> Self {
        if self.is_empty() {
            return other;
        }
        if other.is_empty() {
            return self;
        }
        let (x0, y0) = (self.x.min(other.x), self.y.min(other.y));
        let x1 = (self.x + self.w).max(other.x + other.w);
        let y1 = (self.y + self.h).max(other.y + other.h);
        Self {
            x: x0,
            y: y0,
            w: x1 - x0,
            h: y1 - y0,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.w == 0 || self.h == 0
    }

    /// Its pixels' bytes.
    pub(in crate::ui) fn len(&self) -> usize {
        self.w as usize * self.h as usize * 4
    }
}

/// An item's part of the picture, kept as not pointed at and as pointed at (see
/// [`Panel::render_if_dirty`]).
#[derive(Debug, Clone, Copy)]
pub(in crate::ui) struct LitPart {
    pub(in crate::ui) item: usize,
    pub(in crate::ui) area: Area,
    /// Where its two copies start in `Panel::lit_pixels`.
    pub(in crate::ui) plain: usize,
    pub(in crate::ui) lit: usize,
}

/// How far around an item pointed at its look changes (its outline, smoothing).
pub(in crate::ui) const LIT_MARGIN: f32 = 3.0;

/// How much larger than its area a part is drawn before it is cut: shapes cut at the
/// edge of a part are smoothed a little differently there.
pub(in crate::ui) const PART_PAD: u32 = 2;

/// A transparent picture of `width`×`height` pixels. Every caller passes a size it
/// fixed itself (a constant, or one clamped to a range), so a size that tiny-skia
/// refuses (zero, or too large) is a mistake of that caller: it stops here, saying
/// which size.
pub(in crate::ui) fn pixmap(width: u32, height: u32) -> Pixmap {
    match Pixmap::new(width, height) {
        Some(p) => p,
        None => unreachable!("a picture of {width}x{height} pixels cannot be made"),
    }
}

/// `area` of `pixmap`, row by row, added to `out`.
pub(in crate::ui) fn copy_out(pixmap: &Pixmap, area: Area, out: &mut Vec<u8>) {
    let row = pixmap.width() as usize * 4;
    let (x, w) = (area.x as usize * 4, area.w as usize * 4);
    for y in area.y as usize..(area.y + area.h) as usize {
        let at = y * row + x;
        out.extend_from_slice(&pixmap.data()[at..at + w]);
    }
}

/// `area` of `pixmap` from `from`, its rows one after another.
pub(in crate::ui) fn copy_in(pixmap: &mut Pixmap, area: Area, from: &[u8]) {
    let row = pixmap.width() as usize * 4;
    let (x, w) = (area.x as usize * 4, area.w as usize * 4);
    let data = pixmap.data_mut();
    for (k, y) in (area.y as usize..(area.y + area.h) as usize).enumerate() {
        let at = y * row + x;
        data[at..at + w].copy_from_slice(&from[k * w..k * w + w]);
    }
}

/// Where shapes and texts are drawn: a whole picture, or a part of the menu's picture
/// whose top left corner is `at` (each moved by it).
pub(in crate::ui) struct Canvas<'a> {
    pub(in crate::ui) pm: PixmapMut<'a>,
    pub(in crate::ui) at: (i32, i32),
}

impl Canvas<'_> {
    pub(in crate::ui) fn whole(pixmap: &mut Pixmap) -> Canvas<'_> {
        Canvas {
            pm: pixmap.as_mut(),
            at: (0, 0),
        }
    }

    pub(super) fn transform(&self) -> Transform {
        Transform::from_translate(-self.at.0 as f32, -self.at.1 as f32)
    }

    /// Whether `r` (in the whole picture) reaches into it.
    pub(in crate::ui) fn meets(&self, r: Rect) -> bool {
        let (x, y) = (self.at.0 as f32, self.at.1 as f32);
        let (w, h) = (self.pm.width() as f32, self.pm.height() as f32);
        r.right() + 2.0 >= x
            && r.left() - 2.0 <= x + w
            && r.bottom() + 2.0 >= y
            && r.top() - 2.0 <= y + h
    }
}
