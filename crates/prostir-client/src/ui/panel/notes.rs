//! The note under a button: where it goes (under its button, or the nearest place that covers
//! nothing), and its sizes.

use tiny_skia::Rect;

use crate::note::{Kind, Note};
use crate::ui::action::{Action, Tab};
use crate::ui::draw::item::Item;
use crate::ui::draw::shapes::{overlap, rect, union};
use crate::ui::panel::{Page, Panel};
use crate::ui::{HEIGHT, WIDTH};

/// A note's sizes: its text, the PC's detail under it, the room on either side.
pub(in crate::ui) const NOTE_SIZE: f32 = 19.0;

const NOTE_DETAIL_SIZE: f32 = 15.0;

pub(in crate::ui) const NOTE_PAD: f32 = 18.0;

/// The gap between a button and its note, where the note's point is.
pub(in crate::ui) const NOTE_GAP: f32 = 10.0;

/// The least room a note keeps from what it does not cover.
const NOTE_CLEAR: f32 = 6.0;

/// Room on a note's right for its "×".
pub(in crate::ui) const NOTE_CLOSE: f32 = 26.0;

/// The highest a note reaches: under the tabs, which stay in view.
pub(in crate::ui) const NOTE_TOP: f32 = 192.0;

impl Panel {
    /// Where the note about button `on` goes: under the button where it was pressed,
    /// on this page; else under the button of the page that stands for `on` (the same
    /// action, then the same switch); none where the page has no such button.
    fn note_anchor(&self, on: Action, items: &[Item]) -> Option<Rect> {
        if let Some((pressed, at, page)) = self.pressed
            && page == self.page
            && pressed.same_control(on)
        {
            return Some(at);
        }
        let find = |same: &dyn Fn(Action) -> bool| {
            items.iter().find_map(|item| match item {
                Item::Button {
                    rect,
                    key: Some(key),
                    ..
                } if same(*key) => Some(*rect),
                _ => None,
            })
        };
        find(&|key| key == on).or_else(|| find(&|key| key.same_control(on)))
    }

    /// `note` as drawn, never over another control: right under its button (above it
    /// where the space below is taken), with its point at the button; else in the
    /// nearest free space of the button's column, then of another column (without a
    /// point); inside the lower part of a tall button (a tile, whose state line it
    /// covers) where it fits across it; on the bottom line (above the error line, when
    /// there is one), else under the tabs, else the lowest free place, for a wait and
    /// where the page has no button for it. As wide as its text and at least as the
    /// button, within the panel under the tabs. Only on a page with no free space at
    /// all does it go over what lies there, grown over whatever it would cut through
    /// (see [`Panel::covering`]). Its texts are made to fit by [`Panel::fit`].
    pub(in crate::ui) fn note_item(&mut self, note: &Note, items: &[Item], error: bool) -> Item {
        let (pw, ph) = (WIDTH as f32, HEIGHT as f32);
        let text_w = self.text_width(&note.text, NOTE_SIZE, true);
        let detail_w = note
            .detail
            .as_deref()
            .map_or(0.0, |d| self.text_width(d, NOTE_DETAIL_SIZE, false));
        let h = if note.detail.is_some() { 66.0 } else { 46.0 };
        // A little more than the text and its "×", which then never measure wider than
        // their room.
        let wanted = text_w.max(detail_w) + 2.0 * NOTE_PAD + NOTE_CLOSE + 2.0;
        let widest = pw - 64.0;
        // The lowest it reaches: above the error line, when there is one.
        let lowest = if error { ph - 66.0 } else { ph - 24.0 };
        let anchor = match note.kind {
            Kind::Waiting => None,
            _ => note.on.and_then(|on| self.note_anchor(on, items)),
        };
        // What lies on the page, made once (it measures every text) and only when a
        // place is looked for.
        let mut taken: Option<Vec<Rect>> = None;
        let placed = anchor.and_then(|b| {
            // A tile: room enough under its title, for a text that fits across it.
            if b.height() >= 2.0 * h + 20.0 && wanted <= b.width() - 20.0 {
                let w = (b.width() - 20.0).min(widest);
                let r = rect(b.left() + 10.0, b.bottom() - 10.0 - h, w, h);
                return Some((r, None, false, true));
            }
            let taken = taken.insert(self.taken(items));
            self.free_by(b, wanted, h, taken, lowest)
                .map(|(r, tip, above)| (r, tip, above, false))
        });
        let (rect_, tip, above, inside) = match placed {
            Some(placed) => placed,
            // On the bottom line where it is free, else under the tabs; else over
            // what lies on the bottom line, grown over what it would cut through, or
            // under the tabs where the bottom of the page is too full for that.
            None => {
                let w = wanted.min(widest);
                let x = (pw - w) / 2.0;
                let bottom = rect(x, lowest - h, w, h);
                let top = rect(x, NOTE_TOP, w, h);
                let taken = match taken {
                    Some(taken) => taken,
                    None => self.taken(items),
                };
                let free = |r: &Rect| !taken.iter().any(|t| overlap(r, t));
                let r = match [bottom, top]
                    .into_iter()
                    .find(free)
                    .or_else(|| self.free_low(wanted, h, &taken, lowest))
                {
                    Some(r) => r,
                    None => {
                        let nothing = rect(0.0, ph, pw, 1.0);
                        let whole = (44.0, pw - 44.0);
                        [bottom, top]
                            .into_iter()
                            .find_map(|r| self.covering(r, nothing, false, items, whole, lowest))
                            .unwrap_or(bottom)
                    }
                };
                (r, None, false, false)
            }
        };
        Item::Note {
            rect: rect_,
            tip,
            above,
            inside,
            kind: note.kind,
            text: note.text.to_string(),
            size: NOTE_SIZE,
            detail: note.detail.as_deref().map(str::to_owned),
            detail_size: NOTE_DETAIL_SIZE,
        }
    }

    /// Where the page has something a note must not cover: its buttons, texts (as
    /// wide as they measure) and boxes, under the tabs, each with [`NOTE_CLEAR`]
    /// around it.
    fn taken(&mut self, items: &[Item]) -> Vec<Rect> {
        let mut taken = Vec::new();
        for item in items {
            let r = match item {
                Item::Button { rect, .. } | Item::Box(rect, _) => *rect,
                Item::Text {
                    x,
                    baseline,
                    size,
                    medium,
                    text,
                    ..
                } => {
                    let tw = self.text_width(text, *size, *medium);
                    rect(*x, baseline - size * 0.8, tw.max(1.0), size * 1.05)
                }
                _ => continue,
            };
            if r.bottom() > NOTE_TOP {
                let c = NOTE_CLEAR;
                taken.push(rect(
                    r.left() - c,
                    r.top() - c,
                    r.width() + 2.0 * c,
                    r.height() + 2.0 * c,
                ));
            }
        }
        taken
    }

    /// A free place (one that overlaps nothing `taken`) for a note `wanted` wide and
    /// `h` high about button `b`: right under it, else right above it (with its point
    /// at the button, and whether above); else the nearest free place in the button's
    /// column, then in another column wide enough (no point). Under the tabs and down
    /// to `lowest`; none where the page has no free place.
    fn free_by(
        &self,
        b: Rect,
        wanted: f32,
        h: f32,
        taken: &[Rect],
        lowest: f32,
    ) -> Option<(Rect, Option<f32>, bool)> {
        let free = |r: &Rect| !taken.iter().any(|t| overlap(r, t));
        let (cl, cr) = self.column(b);
        let w = wanted.max(b.width()).min(cr - cl);
        let mid = b.left() + b.width() / 2.0;
        let x = (mid - w / 2.0).clamp(cl, cr - w);
        let fits = |y: f32| y >= NOTE_TOP && y + h <= lowest;
        let (below, above) = (b.bottom() + NOTE_GAP, b.top() - NOTE_GAP - h);
        for (y, up) in [(below, false), (above, true)] {
            let r = rect(x, y, w, h);
            if fits(y) && free(&r) {
                let tip = mid.clamp(r.left() + 18.0, r.right() - 18.0);
                return Some((r, Some(tip), up));
            }
        }
        // The nearest free place, down or up from the button in 2-pixel steps: across
        // its middle, else to one side of the column.
        let nearest = |xs: [f32; 3], w: f32, from: f32| {
            let steps = ((lowest - NOTE_TOP) / 2.0).ceil() as usize + 1;
            (0..=steps).find_map(|i| {
                let d = i as f32 * 2.0;
                [from + d, from - d]
                    .into_iter()
                    .filter(|y| fits(*y))
                    .flat_map(|y| xs.map(|x| rect(x, y, w, h)))
                    .find(free)
            })
        };
        if let Some(r) = nearest([x, cl, cr - w], w, below) {
            return Some((r, None, false));
        }
        self.columns()
            .into_iter()
            .filter(|&(l, r)| (l, r) != (cl, cr) && r - l >= wanted.min(cr - cl))
            .find_map(|(l, r)| {
                let w = wanted.max(b.width()).min(r - l);
                nearest([l + (r - l - w) / 2.0, l, r - w], w, b.top())
            })
            .map(|r| (r, None, false))
    }

    /// The lowest free place on the page for a note `wanted` wide (narrower to fit a
    /// column) and `h` high, in any column: none where the page has none.
    fn free_low(&self, wanted: f32, h: f32, taken: &[Rect], lowest: f32) -> Option<Rect> {
        let free = |r: &Rect| !taken.iter().any(|t| overlap(r, t));
        let columns: Vec<(f32, f32)> = self
            .columns()
            .into_iter()
            .filter(|&(l, r)| r - l >= wanted.min(WIDTH as f32 - 88.0) * 0.5)
            .collect();
        let mut y = lowest - h;
        while y >= NOTE_TOP {
            for &(l, r) in &columns {
                let w = wanted.min(r - l);
                let found = [l + (r - l - w) / 2.0, l, r - w]
                    .into_iter()
                    .map(|x| rect(x, y, w, h))
                    .find(free);
                if found.is_some() {
                    return found;
                }
            }
            y -= 2.0;
        }
        None
    }

    /// The columns of the page: left and right edges.
    fn columns(&self) -> Vec<(f32, f32)> {
        let pw = WIDTH as f32;
        match self.page {
            Page::Tab(Tab::Monitors) | Page::Welcome => vec![(44.0, 624.0), (680.0, pw - 44.0)],
            Page::Tab(Tab::Settings(_)) => vec![(44.0, 274.0), (324.0, pw - 44.0)],
            _ => vec![(44.0, pw - 44.0)],
        }
    }

    /// The column of the page button `b` is in: left and right edge.
    fn column(&self, b: Rect) -> (f32, f32) {
        let pw = WIDTH as f32;
        match self.page {
            // Two columns: the monitors' map and their options; the welcome and the
            // PCs found.
            Page::Tab(Tab::Monitors) | Page::Welcome if b.right() <= 640.0 => (44.0, 624.0),
            Page::Tab(Tab::Monitors) | Page::Welcome => (680.0, pw - 44.0),
            // The list of parts, and the part shown.
            Page::Tab(Tab::Settings(_)) if b.right() <= 300.0 => (44.0, 274.0),
            Page::Tab(Tab::Settings(_)) => (324.0, pw - 44.0),
            _ => (44.0, pw - 44.0),
        }
    }

    /// Note box `r`, below its button `b` (or `above` it), made so that nothing peeks
    /// out from under it: grown over each button and text of its column (`cl` to `cr`)
    /// it covers only in part, up and down and to the sides; a title goes with the
    /// buttons right under it, so a row is never left without its title. Above its
    /// button, it stays above the button's own title. Under the tabs and down to
    /// `lowest`; none where it does not fit there, or would cover its own button.
    fn covering(
        &mut self,
        r: Rect,
        b: Rect,
        above: bool,
        items: &[Item],
        (cl, cr): (f32, f32),
        lowest: f32,
    ) -> Option<Rect> {
        // What lies in the column: buttons, and texts as wide as they measure.
        let mut buttons = Vec::new();
        let mut texts = Vec::new();
        for item in items {
            match item {
                Item::Button { rect: c, .. } if *c != b => buttons.push(*c),
                Item::Text {
                    x,
                    baseline,
                    size,
                    medium,
                    text,
                    ..
                } => {
                    let tw = self.text_width(text, *size, *medium);
                    texts.push(rect(*x, baseline - size * 0.8, tw.max(1.0), size * 1.05));
                }
                _ => {}
            }
        }
        // A text with buttons starting right under it, from its left edge on: their
        // title, covered with them or not at all.
        let row_under = |t: &Rect, c: &Rect| {
            c.top() >= t.bottom() - 2.0
                && c.top() <= t.bottom() + 34.0
                && c.left() >= t.left() - 4.0
                && c.left() < t.left() + 720.0
        };
        let in_column = |c: &Rect| c.left() >= cl - 1.0 && c.right() <= cr + 1.0;
        buttons.retain(in_column);
        texts.retain(in_column);
        let mut units: Vec<Rect> = buttons.iter().chain(&texts).copied().collect();
        for t in &texts {
            let group = buttons
                .iter()
                .filter(|c| row_under(t, c))
                .fold(None, |u: Option<Rect>, c| {
                    Some(u.map_or(*c, |u| union(&u, c)))
                });
            if let Some(group) = group {
                units.push(union(t, &group));
            }
        }
        let mut r = r;
        if above {
            // The button's own title stays readable: the note goes above it.
            let own = texts
                .iter()
                .filter(|t| row_under(t, &b))
                .map(Rect::top)
                .fold(f32::MAX, f32::min);
            if own < f32::MAX && r.bottom() > own - NOTE_GAP {
                let h = r.height();
                r = rect(r.left(), own - NOTE_GAP - h, r.width(), h);
            }
        }
        // Growing can reach the next thing: a few passes settle it.
        for _ in 0..6 {
            let mut grown = r;
            for u in &units {
                // What its own button is part of stays as it is.
                if overlap(u, &b) || !overlap(&grown, u) {
                    continue;
                }
                grown = union(&grown, u);
            }
            if grown == r {
                break;
            }
            r = grown;
        }
        // Within the column, under the tabs, above the error line, off its button.
        let fits = r.top() >= NOTE_TOP
            && r.bottom() <= lowest
            && r.left() >= cl - 1.0
            && r.right() <= cr + 1.0;
        (fits && !overlap(&r, &b)).then_some(r)
    }
}
