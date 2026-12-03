//! The pictures of the layers made apart from the menu's: a button's pill, the placeholder
//! of a monitor being added, a toast, the pointer, the round menu button.

use tiny_skia::Pixmap;

use crate::ui::Panel;
use crate::ui::colors::{
    ACCENT, CURSOR_RIM, MENU_BUTTON, PILL, PLACEHOLDER_FILL, PLACEHOLDER_FRAME, TEXT, WHITE,
};
use crate::ui::draw::area::Canvas;
use crate::ui::draw::shapes::{circle, fill, rect, rounded};

impl Panel {
    /// A button on its own layer: `label` on a pill, accent-coloured when `lit`.
    /// Premultiplied RGBA.
    pub fn pill_image(&mut self, label: &str, width: u32, height: u32, lit: bool) -> Vec<u8> {
        let mut p = Pixmap::new(width, height).expect("pill size");
        let c = &mut Canvas::whole(&mut p);
        let (w, h) = (width as f32, height as f32);
        let bg = if lit { ACCENT } else { PILL };
        fill(c, rounded(rect(0.0, 0.0, w, h), h / 2.0), bg);
        let mut size = h * 0.4;
        while size > 12.0 && self.text_width(label, size, true) > w - h * 0.6 {
            size -= 1.0;
        }
        let tw = self.text_width(label, size, true);
        let fg = WHITE;
        self.draw_text(
            c,
            (w - tw) / 2.0,
            h / 2.0 + size * 0.36,
            size,
            true,
            fg,
            label,
        );
        p.take()
    }

    /// Where a monitor being added will appear, `width`×`height` (its own shape): a
    /// faint frame with `label` in the middle, until its picture comes.
    /// Premultiplied RGBA.
    pub fn placeholder_image(&mut self, label: &str, width: u32, height: u32) -> Vec<u8> {
        let mut p = Pixmap::new(width, height).expect("placeholder size");
        let c = &mut Canvas::whole(&mut p);
        let (w, h) = (width as f32, height as f32);
        let edge = (w.min(h) * 0.02).max(4.0);
        fill(
            c,
            rounded(rect(0.0, 0.0, w, h), edge * 3.0),
            PLACEHOLDER_FRAME,
        );
        fill(
            c,
            rounded(rect(edge, edge, w - 2.0 * edge, h - 2.0 * edge), edge * 2.0),
            PLACEHOLDER_FILL,
        );
        let mut size = h * 0.12;
        while size > 12.0 && self.text_width(label, size, true) > w * 0.8 {
            size -= 2.0;
        }
        let tw = self.text_width(label, size, true);
        self.draw_text(
            c,
            (w - tw) / 2.0,
            h / 2.0 + size * 0.36,
            size,
            true,
            TEXT,
            label,
        );
        p.take()
    }

    /// A short message on a dark pill, `width`×`height`, for a toast layer: one
    /// line, or two when long (the end cut off with "…" if even that is not enough).
    /// Premultiplied RGBA.
    pub fn toast_image(&mut self, message: &str, width: u32, height: u32) -> Vec<u8> {
        let mut p = toast_pill(width, height);
        let c = &mut Canvas::whole(&mut p);
        let (w, h) = (width as f32, height as f32);
        let room = w - 72.0;
        let one = h * 0.3;
        if self.text_width(message, one, true) <= room {
            let tw = self.text_width(message, one, true);
            self.draw_text(
                c,
                (w - tw) / 2.0,
                h / 2.0 + one * 0.36,
                one,
                true,
                TEXT,
                message,
            );
            return p.take();
        }
        // Two lines, split at a word.
        let size = h * 0.24;
        let mut first = String::new();
        let mut rest = message;
        for (at, _) in message.match_indices(' ') {
            if self.text_width(&message[..at], size, true) > room {
                break;
            }
            message[..at].clone_into(&mut first);
            rest = message[at + 1..].trim_start();
        }
        if first.is_empty() {
            message.clone_into(&mut first);
            rest = "";
        }
        let mut second = rest.to_owned();
        while self.text_width(&second, size, true) > room && second.chars().count() > 1 {
            second = second
                .chars()
                .take(second.chars().count() - 2)
                .collect::<String>()
                + "…";
        }
        for (k, line) in [first, second].iter().enumerate() {
            let tw = self.text_width(line, size, true).min(room);
            let baseline = h / 2.0 - size * 0.25 + k as f32 * size * 1.25;
            self.draw_text(c, (w - tw) / 2.0, baseline, size, k == 0, TEXT, line);
        }
        p.take()
    }
}

/// The dark pill of a toast, `width`×`height`, with nothing written on it.
pub fn toast_pill(width: u32, height: u32) -> Pixmap {
    let mut p = Pixmap::new(width, height).expect("toast size");
    let c = &mut Canvas::whole(&mut p);
    fill(
        c,
        rounded(rect(0.0, 0.0, width as f32, height as f32), 28.0),
        PILL,
    );
    p
}

impl Panel {
    /// `message` on one line in the middle of `pill` (a [`toast_pill`] or a copy of
    /// one), smaller where it would not fit, never in two lines: for a label drawn
    /// again and again. With the glyphs of its letters and size drawn once before,
    /// nothing is allocated.
    pub fn write_line(&mut self, pill: &mut Pixmap, message: &str) {
        let (w, h) = (pill.width() as f32, pill.height() as f32);
        let room = w - 72.0;
        let mut size = h * 0.3;
        while size > 12.0 && self.text_width(message, size, true) > room {
            size -= 2.0;
        }
        let tw = self.text_width(message, size, true);
        let c = &mut Canvas::whole(pill);
        self.draw_text(
            c,
            (w - tw) / 2.0,
            h / 2.0 + size * 0.36,
            size,
            true,
            TEXT,
            message,
        );
    }
}

/// Pointer dot: white with a dark rim so it shows on light and dark content, for a
/// layer of its own where the hands' layer (which draws the dots itself) could not be
/// made. Premultiplied RGBA, `size`×`size`.
pub fn cursor_image(size: u32) -> Vec<u8> {
    let mut p = Pixmap::new(size, size).expect("cursor size");
    let canvas = &mut Canvas::whole(&mut p);
    let c = size as f32 / 2.0;
    fill(canvas, circle(c, c, c - 1.0), CURSOR_RIM);
    fill(canvas, circle(c, c, c * 0.62), WHITE);
    p.take()
}

/// Round "☰" button that opens the menu. Premultiplied RGBA, `size`×`size`.
pub fn menu_button_image(size: u32, hovered: bool) -> Vec<u8> {
    let mut p = Pixmap::new(size, size).expect("button size");
    let c = &mut Canvas::whole(&mut p);
    let s = size as f32;
    let bg = if hovered { ACCENT } else { MENU_BUTTON };
    fill(c, circle(s / 2.0, s / 2.0, s / 2.0 - 1.0), bg);
    for i in -1..=1 {
        let y = s / 2.0 + i as f32 * s * 0.15;
        fill(
            c,
            rounded(rect(s * 0.3, y - s * 0.035, s * 0.4, s * 0.07), s * 0.035),
            WHITE,
        );
    }
    p.take()
}
