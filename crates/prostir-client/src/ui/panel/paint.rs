//! Drawing the items of a page on a canvas: shapes, texts, the note and the label of a shortened name.

use std::collections::BTreeMap;

use fontdue::{Font, Metrics};
use tiny_skia::{PathBuilder, Rect};

use crate::note::Kind;
use crate::ui::colors::{
    ACCENT, ARMED, BUTTON, BUTTON_HOVER, DANGER, DISABLED_EDGE, DISABLED_TEXT, GOOD, MUTED, NONE,
    NOTE_BOX, PANEL, TAB_HOVER, TAB_ON, TEXT, TIP, TIP_EDGE, WAIT, WEDGE_HOVER, WHITE,
};
use crate::ui::draw::area::{Canvas, pixmap};
use crate::ui::draw::item::{Item, Style, sector, wedge_center};
use crate::ui::draw::shapes::{circle, fill, rect, rounded, stroke};
use crate::ui::panel::Panel;
use crate::ui::panel::notes::{NOTE_CLOSE, NOTE_GAP, NOTE_PAD};
use crate::ui::{HEIGHT, WIDTH, WRIST_HEIGHT, WRIST_WIDTH};

impl Panel {
    /// The whole picture drawn anew, nothing pointed at.
    pub(super) fn render(&mut self) {
        let mut pixmap = std::mem::replace(&mut self.pixmap, pixmap(1, 1));
        pixmap.fill(tiny_skia::Color::TRANSPARENT);
        let items = std::mem::take(&mut self.items);
        self.paint(&mut Canvas::whole(&mut pixmap), &items, None);
        self.items = items;
        self.pixmap = pixmap;
    }

    /// `items` drawn on `c`, with item `lit` pointed at. Shapes wholly outside `c`
    /// are passed over.
    pub(in crate::ui) fn paint(&mut self, c: &mut Canvas<'_>, items: &[Item], lit: Option<usize>) {
        for (i, item) in items.iter().enumerate() {
            if item.bounds().is_some_and(|b| !c.meets(b)) {
                continue;
            }
            match item {
                Item::Panel(r) => fill(c, rounded(*r, 36.0), PANEL),
                // Drawn last, over everything (see `Panel::draw_note`).
                Item::Note { .. } => {}
                Item::Box(r, color) => fill(c, rounded(*r, 14.0), *color),
                Item::Dot { x, y, r, color } => fill(c, circle(*x, *y, *r), *color),
                Item::Text {
                    x,
                    baseline,
                    size,
                    medium,
                    color,
                    text,
                    ..
                } => self.draw_text(c, *x, *baseline, *size, *medium, *color, text),
                Item::Wedge {
                    cx,
                    cy,
                    r0,
                    r1,
                    a0,
                    a1,
                    label,
                    size,
                    style,
                    ..
                } => {
                    let hovered = lit == Some(i);
                    let bg = match (style, hovered) {
                        (Style::Selected, _) => ACCENT,
                        (_, true) => WEDGE_HOVER,
                        _ => BUTTON,
                    };
                    fill(c, sector(*cx, *cy, *r0, *r1, *a0, *a1), bg);
                    let (mx, my) = wedge_center(*cx, *cy, *r0, *r1, *a0, *a1);
                    let tw = self.text_width(label, *size, true);
                    self.draw_text(
                        c,
                        mx - tw / 2.0,
                        my + size * 0.36,
                        *size,
                        true,
                        WHITE,
                        label,
                    );
                }
                Item::Button {
                    rect: r,
                    label,
                    size,
                    style,
                    ..
                } => {
                    let size = *size;
                    let hovered = lit == Some(i);
                    let (bg, fg) = match (style, hovered) {
                        (Style::Selected, _) => (ACCENT, WHITE),
                        (Style::TabOn, _) => (TAB_ON, WHITE),
                        (Style::TabOff, true) => (TAB_HOVER, WHITE),
                        (Style::TabOff, false) => (NONE, MUTED),
                        (Style::Armed, _) => (ARMED, WHITE),
                        // Unavailable: an outline only, so it does not look pressable.
                        (Style::Disabled, _) => (NONE, DISABLED_TEXT),
                        (Style::Danger, true) => (ARMED, WHITE),
                        (_, true) => (BUTTON_HOVER, WHITE),
                        _ => (BUTTON, TEXT),
                    };
                    fill(c, rounded(*r, 12.0), bg);
                    match style {
                        Style::Disabled => {
                            stroke(c, rounded(*r, 12.0), DISABLED_EDGE, 1.5);
                        }
                        // The current tab: an accent bar along its bottom edge. The
                        // primary monitor on the map can be narrower than a tab.
                        Style::TabOn => {
                            let inset = (r.width() / 4.0).min(28.0);
                            let bar = rect(
                                r.left() + inset,
                                r.bottom() - 6.0,
                                r.width() - 2.0 * inset,
                                4.0,
                            );
                            fill(c, rounded(bar, 2.0), ACCENT);
                        }
                        _ => {}
                    }
                    let tw = self.text_width(label, size, true);
                    let baseline = r.top() + r.height() / 2.0 + size * 0.36;
                    self.draw_text(
                        c,
                        r.left() + (r.width() - tw) / 2.0,
                        baseline,
                        size,
                        true,
                        fg,
                        label,
                    );
                }
            }
        }
        if let Some(Item::Note {
            rect: r,
            tip,
            above,
            kind,
            text,
            size,
            detail,
            detail_size,
            ..
        }) = items.iter().rev().find(|i| matches!(i, Item::Note { .. }))
        {
            let hovered = matches!(lit.and_then(|i| items.get(i)), Some(Item::Note { .. }));
            self.draw_note(
                c,
                (*r, *tip, *above, *kind, hovered),
                (text, *size),
                detail.as_deref().map(|d| (d, *detail_size)),
            );
        }
        // A name shortened on its button, pointed at: whole, above it.
        if let Some(Item::Button {
            rect: r,
            label,
            full: Some(full),
            ..
        }) = lit.and_then(|i| items.get(i))
            && label != full
        {
            self.draw_tip(c, *r, full);
        }
    }

    /// A note (see [`Item::Note`]): a dark box with an edge in its kind's colour, a
    /// point towards its button, its text in the middle and the detail under it, and
    /// a "×" on its right (pressing anywhere on it takes it away).
    fn draw_note(
        &mut self,
        c: &mut Canvas<'_>,
        (r, tip, above, kind, hovered): (Rect, Option<f32>, bool, Kind, bool),
        (text, size): (&str, f32),
        detail: Option<(&str, f32)>,
    ) {
        let (edge, fg) = match kind {
            Kind::Done => (GOOD, TEXT),
            Kind::Waiting => (WAIT, TEXT),
            Kind::Failed => (DANGER, DANGER),
            Kind::Info => (MUTED, TEXT),
        };
        if let Some(tx) = tip {
            let (base, point) = if above {
                (r.bottom() - 1.0, r.bottom() + NOTE_GAP - 1.0)
            } else {
                (r.top() + 1.0, r.top() - NOTE_GAP + 1.0)
            };
            let mut pb = PathBuilder::new();
            pb.move_to(tx - 10.0, base);
            pb.line_to(tx, point);
            pb.line_to(tx + 10.0, base);
            pb.close();
            fill(c, pb.finish(), edge);
        }
        let shape = rounded(r, 12.0);
        fill(c, shape.clone(), NOTE_BOX);
        let [er, eg, eb, _] = edge;
        let alpha = if hovered { 255 } else { 190 };
        stroke(c, shape, [er, eg, eb, alpha], 2.0);
        // In the middle of the box (which may have grown over what it covers), left
        // of the "×".
        let mid = r.top() + r.height() / 2.0;
        let close = if hovered { TEXT } else { MUTED };
        let cw = self.text_width("×", 26.0, true);
        let cx = r.right() - NOTE_PAD / 2.0 - NOTE_CLOSE / 2.0 - cw / 2.0;
        let cy = mid.min(r.top() + 23.0) + 8.0;
        self.draw_text(c, cx, cy, 26.0, true, close, "×");
        let (left, room) = (r.left() + NOTE_PAD, r.width() - 2.0 * NOTE_PAD - NOTE_CLOSE);
        let tw = self.text_width(text, size, true);
        let x = left + (room - tw) / 2.0;
        match detail {
            None => self.draw_text(c, x, mid + size * 0.36, size, true, fg, text),
            Some((detail, dsize)) => {
                self.draw_text(c, x, mid - 4.0, size, true, fg, text);
                let dw = self.text_width(detail, dsize, false);
                let dx = left + (room - dw) / 2.0;
                self.draw_text(c, dx, mid + dsize + 4.0, dsize, false, MUTED, detail);
            }
        }
    }

    /// The whole picture's size (the main menu's or the palm menu's).
    fn picture_size(&self) -> (f32, f32) {
        if self.wrist {
            (WRIST_WIDTH as f32, WRIST_HEIGHT as f32)
        } else {
            (WIDTH as f32, HEIGHT as f32)
        }
    }

    /// Where [`Panel::draw_tip`] puts `text` for `over`, and its size.
    pub(super) fn tip_rect(&mut self, over: Rect, text: &str) -> (Rect, f32) {
        let (pw, ph) = self.picture_size();
        let size = self.fitting(text, 20.0, true, pw - 64.0);
        let tw = self.text_width(text, size, true);
        let (w, h) = (tw + 28.0, size + 18.0);
        let x = (over.left() + over.width() / 2.0 - w / 2.0).clamp(16.0, (pw - 16.0 - w).max(16.0));
        let y = if over.top() - h - 6.0 >= 8.0 {
            over.top() - h - 6.0
        } else {
            (over.bottom() + 6.0).min(ph - h - 8.0)
        };
        (rect(x, y, w, h), size)
    }

    /// `text` on a dark label just above `over` (below it where there is no room above),
    /// within the panel, drawn smaller where it is wide.
    fn draw_tip(&mut self, c: &mut Canvas<'_>, over: Rect, text: &str) {
        let (r, size) = self.tip_rect(over, text);
        fill(c, rounded(r, 10.0), TIP);
        stroke(c, rounded(r, 10.0), TIP_EDGE, 1.5);
        self.draw_text(
            c,
            r.left() + 14.0,
            r.top() + r.height() / 2.0 + size * 0.36,
            size,
            true,
            TEXT,
            text,
        );
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "the canvas, where the text starts, its size, weight and colour, and the text: each caller has them as separate values"
    )]
    pub(in crate::ui) fn draw_text(
        &mut self,
        c: &mut Canvas<'_>,
        x: f32,
        baseline: f32,
        size: f32,
        medium: bool,
        color: [u8; 4],
        s: &str,
    ) {
        let (pw, ph) = (c.pm.width() as i32, c.pm.height() as i32);
        let (ox, oy) = c.at;
        let data = c.pm.data_mut();
        // The cache and the fonts are separate fields: each glyph is borrowed from the
        // cache, not copied out of it.
        let font = if medium { &self.medium } else { &self.regular };
        let mut pen = x;
        for ch in s.chars() {
            let (m, coverage) = cached_glyph(&mut self.glyphs, font, medium, ch, size);
            // Where it is in the whole picture, then in the part drawn.
            let gx = (pen + m.xmin as f32).round() as i32 - ox;
            let gy = (baseline - m.height as f32 - m.ymin as f32).round() as i32 - oy;
            pen += m.advance_width;
            let (w, h) = (m.width as i32, m.height as i32);
            // Only the part of the glyph inside the pixmap.
            let (rows, cols) = (
                gy.max(0) - gy..h.min(ph - gy),
                gx.max(0) - gx..w.min(pw - gx),
            );
            if rows.is_empty() || cols.is_empty() {
                continue;
            }
            for row in rows {
                let py = gy + row;
                for col in cols.clone() {
                    let px = gx + col;
                    let cov = coverage[(row * w + col) as usize] as u32;
                    let a = cov * color[3] as u32 / 255;
                    if a == 0 {
                        continue;
                    }
                    let i = ((py * pw + px) * 4) as usize;
                    for k in 0..3 {
                        let src = color[k] as u32 * a / 255;
                        data[i + k] = (src + data[i + k] as u32 * (255 - a) / 255) as u8;
                    }
                    data[i + 3] = (a + data[i + 3] as u32 * (255 - a) / 255) as u8;
                }
            }
        }
    }

    pub(super) fn glyph(&mut self, medium: bool, c: char, size: f32) -> &(Metrics, Vec<u8>) {
        let font = if medium { &self.medium } else { &self.regular };
        cached_glyph(&mut self.glyphs, font, medium, c, size)
    }
}

/// Glyph `c` of `font` (the medium one if `medium`) at `size`, rasterized once and
/// kept in `glyphs`.
fn cached_glyph<'a>(
    glyphs: &'a mut BTreeMap<(bool, char, u32), (Metrics, Vec<u8>)>,
    font: &Font,
    medium: bool,
    c: char,
    size: f32,
) -> &'a (Metrics, Vec<u8>) {
    glyphs
        .entry((medium, c, size.to_bits()))
        .or_insert_with(|| font.rasterize(c, size))
}
