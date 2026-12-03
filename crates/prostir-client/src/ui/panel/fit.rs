//! Measuring texts and fitting them in their places: what does not fit, and what is made smaller.

use tiny_skia::Rect;

use crate::ui::draw::item::{Item, Style};
use crate::ui::draw::shapes::{SMALLEST, overlap, rect};
use crate::ui::panel::Panel;
use crate::ui::panel::notes::{NOTE_CLOSE, NOTE_PAD, NOTE_TOP};

impl Panel {
    /// Labels and texts that do not fit: a button label wider than its button, text
    /// running off the panel or into another text or button. Empty when the layout is
    /// clean; checked by the tests for every page in both languages.
    pub fn overflows(&mut self) -> Vec<String> {
        let items = std::mem::take(&mut self.items);
        let (width, height) = (self.pixmap.width() as f32, self.pixmap.height() as f32);
        let mut boxes: Vec<(Rect, String, bool)> = Vec::new(); // (bounds, text, is_button)
        // Buttons that ask to confirm: they take the place of others, never cover any.
        let mut armed: Vec<(Rect, String)> = Vec::new();
        let mut found = Vec::new();
        for item in &items {
            match item {
                Item::Wedge {
                    r0,
                    r1,
                    a0,
                    a1,
                    label,
                    size,
                    ..
                } => {
                    found.extend(self.missing_glyphs(label));
                    let tw = self.text_width(label, *size, true);
                    // Room for the label: the arc through the middle, or the circle.
                    let room = if *r0 <= 0.0 {
                        2.0 * r1 * 0.8
                    } else {
                        (r0 + r1) / 2.0 * (a1 - a0) * 0.85
                    };
                    if tw > room {
                        found.push(format!("wedge too narrow: {label:?} ({tw:.0} > {room:.0})"));
                    }
                }
                Item::Button {
                    rect: r,
                    label,
                    size,
                    style,
                    ..
                } => {
                    if *style == Style::Armed {
                        armed.push((*r, label.clone()));
                    }
                    found.extend(self.missing_glyphs(label));
                    if r.bottom() > height - 36.0 {
                        found.push(format!("below the bottom: button {label:?}"));
                    }
                    let tw = self.text_width(label, *size, true);
                    if tw > r.width() - 16.0 {
                        found.push(format!(
                            "button too narrow: {label:?} ({tw:.0} > {:.0})",
                            r.width() - 16.0
                        ));
                    }
                    // An empty label: a tile, whose own texts are drawn on top of it.
                    if !label.is_empty() {
                        boxes.push((*r, label.clone(), true));
                    }
                }
                Item::Text {
                    x,
                    baseline,
                    size,
                    medium,
                    text,
                    room,
                    ..
                } => {
                    found.extend(self.missing_glyphs(text));
                    let tw = self.text_width(text, *size, *medium);
                    if tw > *room + 0.5 {
                        found.push(format!(
                            "wider than its room: {text:?} ({tw:.0} > {room:.0})"
                        ));
                    }
                    // Below the error line (which itself sits at HEIGHT - 34).
                    if *baseline > height - 34.0 {
                        found.push(format!("below the bottom: {text:?}"));
                    }
                    if x + tw > width - 32.0 {
                        found.push(format!("off the panel: {text:?}"));
                    }
                    let r = rect(*x, baseline - size * 0.75, tw, size * 0.95);
                    boxes.push((r, text.clone(), false));
                }
                // Over the page on purpose: only itself is checked.
                Item::Note {
                    rect: r,
                    text,
                    size,
                    detail,
                    detail_size,
                    ..
                } => {
                    found.extend(self.missing_glyphs(text));
                    let room = r.width() - 2.0 * NOTE_PAD - NOTE_CLOSE;
                    let tw = self.text_width(text, *size, true);
                    if tw > room + 0.5 {
                        found.push(format!("note wider than its box: {text:?}"));
                    }
                    if let Some(detail) = detail {
                        found.extend(self.missing_glyphs(detail));
                        if self.text_width(detail, *detail_size, false) > room + 0.5 {
                            found.push(format!("note detail wider than its box: {detail:?}"));
                        }
                    }
                    if r.left() < 16.0 || r.right() > width - 16.0 {
                        found.push(format!("note off the panel: {text:?}"));
                    }
                    if r.top() < NOTE_TOP || r.bottom() > height - 12.0 {
                        found.push(format!("note over the tabs or off the panel: {text:?}"));
                    }
                }
                _ => {}
            }
        }
        found.extend(self.under_the_note(&items));
        for (a, ta) in &armed {
            for (b, tb, _) in &boxes {
                if (b != a || tb != ta) && overlap(a, b) {
                    found.push(format!("the confirmation {ta:?} covers {tb:?}"));
                }
            }
        }
        for (i, (a, ta, a_button)) in boxes.iter().enumerate() {
            for (b, tb, b_button) in &boxes[i + 1..] {
                if (*a_button && *b_button) || !overlap(a, b) {
                    continue;
                }
                found.push(format!("{ta:?} overlaps {tb:?}"));
            }
        }
        self.items = items;
        found
    }

    /// What a note over the page (not one inside its own tile) leaves half covered: a
    /// button or a text it covers only in part (peeking out from under it), and the
    /// error line it covers at all.
    fn under_the_note(&mut self, items: &[Item]) -> Vec<String> {
        let height = self.pixmap.height() as f32;
        let mut found = Vec::new();
        let Some(note) = items.iter().find_map(|i| match i {
            Item::Note {
                rect,
                inside: false,
                ..
            } => Some(*rect),
            _ => None,
        }) else {
            return found;
        };
        let inside = |c: &Rect| {
            c.left() >= note.left() - 0.5
                && c.right() <= note.right() + 0.5
                && c.top() >= note.top() - 0.5
                && c.bottom() <= note.bottom() + 0.5
        };
        for item in items {
            let (c, what) = match item {
                Item::Button { rect, label, .. } => (*rect, label.clone()),
                Item::Text {
                    x,
                    baseline,
                    size,
                    medium,
                    text,
                    ..
                } => {
                    let tw = self.text_width(text, *size, *medium);
                    let c = rect(*x, baseline - size * 0.75, tw.max(1.0), size * 0.95);
                    if *baseline > height - 40.0 && overlap(&c, &note) {
                        found.push(format!("the note covers the error line {text:?}"));
                    }
                    (c, text.clone())
                }
                _ => continue,
            };
            if overlap(&c, &note) && !inside(&c) {
                found.push(format!("{what:?} peeks out from under the note"));
            }
        }
        found
    }

    /// Texts and labels longer than their room (a language with longer words than
    /// those the layout was made with) drawn smaller, down to [`SMALLEST`], so they
    /// stay on their button and off their neighbours. What fits stays as it is.
    pub(in crate::ui) fn fit(&mut self, items: &mut [Item]) {
        let width = self.pixmap.width() as f32;
        for item in items.iter_mut() {
            match item {
                Item::Button {
                    rect,
                    label,
                    size,
                    full,
                    ..
                } => {
                    let room = rect.width() - 16.0;
                    *size = self.fitting(label, *size, true, room);
                    if full.is_some() {
                        self.shorten(label, *size, true, room);
                    }
                }
                Item::Text {
                    x,
                    size,
                    medium,
                    text,
                    room,
                    shorten,
                    ..
                } => {
                    let room = room.min(width - 32.0 - *x);
                    *size = self.fitting(text, *size, *medium, room);
                    if *shorten {
                        self.shorten(text, *size, *medium, room);
                    }
                }
                // As big as fits, then shortened: a reason or the PC's detail can be
                // longer than the panel is wide.
                Item::Note {
                    rect,
                    text,
                    size,
                    detail,
                    detail_size,
                    ..
                } => {
                    let room = rect.width() - 2.0 * NOTE_PAD - NOTE_CLOSE;
                    *size = self.fitting(text, *size, true, room);
                    self.shorten(text, *size, true, room);
                    if let Some(detail) = detail {
                        *detail_size = self.fitting(detail, *detail_size, false, room);
                        self.shorten(detail, *detail_size, false, room);
                    }
                }
                _ => {}
            }
        }
    }

    /// The size up to `size` at which `s` is at most `room` wide, but not below
    /// [`SMALLEST`].
    pub(in crate::ui) fn fitting(&mut self, s: &str, size: f32, medium: bool, room: f32) -> f32 {
        let mut size = size;
        while size > SMALLEST && self.text_width(s, size, medium) > room {
            size = (size - 1.0).max(SMALLEST);
        }
        size
    }

    fn missing_glyphs(&self, text: &str) -> Option<String> {
        let missing: String = text
            .chars()
            .filter(|c| !c.is_whitespace() && self.regular.lookup_glyph_index(*c) == 0)
            .collect();
        (!missing.is_empty()).then(|| format!("no glyph for {missing:?} in {text:?}"))
    }

    /// `text` at `size` broken into lines at most `room` wide, between words (a word
    /// wider than `room` is a line of its own).
    pub(in crate::ui) fn wrapped(
        &self,
        text: &str,
        size: f32,
        medium: bool,
        room: f32,
    ) -> Vec<String> {
        let mut lines: Vec<String> = Vec::new();
        let mut line = String::new();
        for word in text.split_whitespace() {
            let was = line.len();
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
            if was > 0 && self.measured(&line, size, medium) > room {
                line.truncate(was);
                lines.push(std::mem::take(&mut line));
                line.push_str(word);
            }
        }
        if !line.is_empty() {
            lines.push(line);
        }
        lines
    }

    /// `name`, at `size`, shortened with an ellipsis by whole letters where it is wider
    /// than `room` (see `prostir_lang::shortened`); nothing where not even a letter
    /// fits.
    fn shorten(&self, name: &mut String, size: f32, medium: bool, room: f32) {
        if self.measured(name, size, medium) > room {
            *name = prostir_lang::shortened(name, |s| self.measured(s, size, medium) <= room)
                .unwrap_or_default();
        }
    }

    /// [`Panel::text_width`] without the glyph cache, for a question asked many times
    /// over one text (how much of a name fits).
    pub(in crate::ui) fn measured(&self, s: &str, size: f32, medium: bool) -> f32 {
        let font = if medium { &self.medium } else { &self.regular };
        s.chars().map(|c| font.metrics(c, size).advance_width).sum()
    }

    pub(in crate::ui) fn text_width(&mut self, s: &str, size: f32, medium: bool) -> f32 {
        s.chars()
            .map(|c| self.glyph(medium, c, size).0.advance_width)
            .sum()
    }
}
