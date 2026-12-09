//! The menu panel: what it shows (`set_state`), what it is pointed at with (`hover`, `press`) and
//! which part of its picture is drawn again (`render_if_dirty`). Measuring and fitting texts is in
//! `fit`, the notes under the buttons in `notes`, the drawing in `paint` and the round menu of
//! the wrist in `wrist`.

use std::collections::BTreeMap;

use fontdue::{Font, FontSettings, Metrics};
use tiny_skia::{Pixmap, PixmapMut, Rect};

use crate::ui::action::{Action, Tab};
use crate::ui::draw::area::{
    Area, Canvas, LIT_MARGIN, LitPart, PART_PAD, copy_in, copy_out, pixmap,
};
use crate::ui::draw::item::{Item, Style, sector_bounds};
use crate::ui::draw::shapes::{rect, union};
use crate::ui::panel::notes::NOTE_GAP;
use crate::ui::state::UiState;
use crate::ui::{HEIGHT, WIDTH, WRIST_HEIGHT, WRIST_WIDTH};

mod fit;
pub(super) mod notes;
mod paint;
mod wrist;

static REGULAR: &[u8] = include_bytes!("../../../assets/NotoSans-Regular.ttf");
static MEDIUM: &[u8] = include_bytes!("../../../assets/NotoSans-Medium.ttf");

pub struct Panel {
    regular: Font,
    medium: Font,
    glyphs: BTreeMap<(bool, char, u32), (Metrics, Vec<u8>)>,
    pub(super) items: Vec<Item>,
    state: Option<UiState>,
    pub(super) hovered: Option<usize>,
    pub(super) pixmap: Pixmap,
    /// The items changed: the whole picture is drawn again.
    dirty: bool,
    /// The item drawn pointed at in `pixmap` now (the rest is drawn as not pointed at).
    lit: Option<usize>,
    /// Each item pointed at since the picture was last drawn whole: its part of the
    /// picture, as not pointed at and as pointed at, kept in `lit_pixels`; pointing at
    /// it again copies them back without drawing (see [`Panel::render_if_dirty`]).
    lit_parts: Vec<LitPart>,
    lit_pixels: Vec<u8>,
    /// Where a part is drawn before it is kept (its memory kept between parts).
    pub(super) scratch: Vec<u8>,
    /// What the last [`Panel::render_if_dirty`] changed: `None` for all of it.
    damage: Option<Area>,
    /// The wrist menu rather than the main one.
    wrist: bool,
    /// The page shown.
    page: Page,
    /// The button pressed last, where it was, and on which page: a note about it is
    /// said there, also when the button has gone since (a monitor removed) or another
    /// one took its place (the next PC in the list after one was forgotten).
    pressed: Option<(Action, Rect, Page)>,
}

/// Which page the menu shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Offer,
    Pairing,
    Update,
    Intro,
    Welcome,
    Tab(Tab),
}

impl Page {
    /// The page `s` shows (as [`Panel::build`] picks it).
    fn of(s: &UiState) -> Self {
        if s.pair_offer.is_some() {
            Self::Offer
        } else if s.pairing.is_some() {
            Self::Pairing
        } else if s.update.is_some() {
            Self::Update
        } else if s.intro && s.host.is_some() {
            Self::Intro
        } else if s.host.is_none() {
            Self::Welcome
        } else {
            Self::Tab(s.tab)
        }
    }
}

impl Default for Panel {
    fn default() -> Self {
        Self::new()
    }
}

impl Panel {
    pub fn new() -> Self {
        let load = |bytes| match Font::from_bytes(bytes, FontSettings::default()) {
            Ok(font) => font,
            Err(why) => unreachable!("the bundled font does not load: {why}"),
        };
        Self {
            regular: load(REGULAR),
            medium: load(MEDIUM),
            glyphs: BTreeMap::new(),
            items: Vec::new(),
            state: None,
            hovered: None,
            pixmap: pixmap(WIDTH, HEIGHT),
            dirty: true,
            lit: None,
            lit_parts: Vec::new(),
            lit_pixels: Vec::new(),
            scratch: Vec::new(),
            damage: None,
            wrist: false,
            page: Page::Welcome,
            pressed: None,
        }
    }

    /// The small menu by the left wrist: four big buttons.
    pub fn wrist() -> Self {
        Self {
            pixmap: pixmap(WRIST_WIDTH, WRIST_HEIGHT),
            wrist: true,
            ..Self::new()
        }
    }

    pub fn set_state(&mut self, state: &UiState) {
        if self.state.as_ref() == Some(state) {
            return;
        }
        let mut items = if self.wrist {
            self.build_wrist(state)
        } else {
            self.build(state)
        };
        self.fit(&mut items);
        self.items = items;
        self.state = Some(state.clone());
        self.hovered = None;
        self.dirty = true;
    }

    /// The picture as last drawn (premultiplied RGBA, top row first).
    pub fn pixels(&self) -> &[u8] {
        self.pixmap.data()
    }

    /// The part of the picture the last [`Panel::render_if_dirty`] changed: `None` for
    /// all of it (the items changed), else the parts of the button pointed at before and
    /// of the one pointed at now (empty when neither changes how it looks).
    pub fn damage(&self) -> Option<Area> {
        self.damage
    }

    /// Updates the hovered button from a point in panel pixels (`None`: not pointing at the panel).
    pub fn hover(&mut self, point: Option<(f32, f32)>) {
        let hovered = point.and_then(|(x, y)| {
            // A note lies over the buttons below its own one; one inside its own tile
            // leaves the press to the tile.
            let on_note = self.items.iter().rposition(|item| {
                matches!(item, Item::Note { rect, inside: false, .. }
                    if x >= rect.left() && x <= rect.right() && y >= rect.top() && y <= rect.bottom())
            });
            on_note.or_else(|| self.items.iter().position(|item| match item {
                Item::Button {
                    rect,
                    action: Some(_),
                    style,
                    ..
                } => {
                    *style != Style::Disabled
                        && x >= rect.left()
                        && x <= rect.right()
                        && y >= rect.top()
                        && y <= rect.bottom()
                }
                Item::Wedge {
                    action: Some(_),
                    style,
                    ..
                } => *style != Style::Disabled && item.wedge_contains(x, y),
                _ => false,
            }))
        });
        self.hovered = hovered;
    }

    pub fn hovered_action(&self) -> Option<Action> {
        match self.items.get(self.hovered?)? {
            Item::Button { action, .. } | Item::Wedge { action, .. } => *action,
            Item::Note { .. } => Some(Action::HideNote),
            _ => None,
        }
    }

    /// The hovered button is pressed: its action. Where it is, is kept for the note
    /// about it (see [`Panel::pressed`]).
    pub fn press(&mut self) -> Option<Action> {
        let action = self.hovered_action()?;
        if let Some(Item::Button { rect, .. }) = self.hovered.and_then(|i| self.items.get(i)) {
            self.pressed = Some((action, *rect, self.page));
        }
        Some(action)
    }

    /// Premultiplied RGBA, top row first, when it changed since the last call; what
    /// changed is [`Panel::damage`]. New items are drawn whole, nothing pointed at;
    /// then only the button pointed at before and the one pointed at now are drawn
    /// again, each from the copies of its part kept the first time it was pointed at
    /// (see [`LitPart`]): a ray trembling on a button's edge copies a few kilobytes,
    /// without drawing and without taking memory.
    pub fn render_if_dirty(&mut self) -> Option<&[u8]> {
        if !self.dirty && self.hovered == self.lit {
            return None;
        }
        let mut damage = if self.dirty {
            self.dirty = false;
            self.render();
            self.lit = None;
            self.lit_parts.clear();
            self.lit_pixels.clear();
            None
        } else {
            Some(Area::EMPTY)
        };
        if self.hovered != self.lit {
            if let Some(i) = self.lit
                && let Some(part) = self.lit_parts.iter().find(|p| p.item == i)
            {
                let (area, at) = (part.area, part.plain);
                copy_in(&mut self.pixmap, area, &self.lit_pixels[at..]);
                damage = damage.map(|d| d.union(area));
            }
            if let Some(area) = self.hovered.and_then(|i| self.light(i)) {
                damage = damage.map(|d| d.union(area));
            }
            self.lit = self.hovered;
        }
        self.damage = damage;
        Some(self.pixmap.data())
    }

    /// Item `i` drawn pointed at, over the picture drawn as not pointed at: its part
    /// drawn the first time and kept, copied back after. Where, if anywhere.
    fn light(&mut self, i: usize) -> Option<Area> {
        if let Some(part) = self.lit_parts.iter().find(|p| p.item == i) {
            let (area, at) = (part.area, part.lit);
            copy_in(&mut self.pixmap, area, &self.lit_pixels[at..]);
            return Some(area);
        }
        let area = self.lit_area(i)?;
        let plain = self.lit_pixels.len();
        copy_out(&self.pixmap, area, &mut self.lit_pixels);
        let lit = self.lit_pixels.len();
        self.draw_part(area, Some(i));
        self.lit_pixels.extend_from_slice(&self.scratch);
        self.lit_parts.push(LitPart {
            item: i,
            area,
            plain,
            lit,
        });
        copy_in(&mut self.pixmap, area, &self.lit_pixels[lit..]);
        Some(area)
    }

    /// The part of the picture item `i` changes when pointed at: its own place, and the
    /// whole name shown above a shortened one; none for what is not pointed at.
    fn lit_area(&mut self, i: usize) -> Option<Area> {
        let r = match self.items.get(i)? {
            Item::Button {
                rect: r,
                label,
                full: Some(full),
                ..
            } if full != label => {
                let (r, full) = (*r, full.clone());
                let (tip, _) = self.tip_rect(r, &full);
                union(&r, &tip)
            }
            Item::Button { rect: r, .. } => *r,
            Item::Wedge {
                cx,
                cy,
                r0,
                r1,
                a0,
                a1,
                ..
            } => sector_bounds(*cx, *cy, *r0, *r1, *a0, *a1),
            Item::Note { rect: r, tip, .. } => match tip {
                Some(_) => rect(
                    r.left(),
                    r.top() - NOTE_GAP,
                    r.width(),
                    r.height() + 2.0 * NOTE_GAP,
                ),
                None => *r,
            },
            _ => return None,
        };
        Area::around(r, LIT_MARGIN, self.pixmap.width(), self.pixmap.height())
    }

    /// `area` of the picture drawn anew into `scratch` (its rows one after another),
    /// with item `lit` pointed at. Drawn a little larger and cut, so the edges of the
    /// part are what drawing the whole picture makes there.
    pub(super) fn draw_part(&mut self, area: Area, lit: Option<usize>) {
        let (pw, ph) = (self.pixmap.width(), self.pixmap.height());
        let outer = area.grown(PART_PAD, pw, ph);
        let mut scratch = std::mem::take(&mut self.scratch);
        scratch.clear();
        scratch.resize(outer.len(), 0);
        let items = std::mem::take(&mut self.items);
        if let Some(pm) = PixmapMut::from_bytes(&mut scratch, outer.w, outer.h) {
            let mut c = Canvas {
                pm,
                at: (outer.x as i32, outer.y as i32),
            };
            self.paint(&mut c, &items, lit);
        }
        self.items = items;
        // The inner part's rows, moved to the front.
        let row = outer.w as usize * 4;
        let (dx, dy) = ((area.x - outer.x) as usize * 4, (area.y - outer.y) as usize);
        let inner = area.w as usize * 4;
        for y in 0..area.h as usize {
            let from = (dy + y) * row + dx;
            scratch.copy_within(from..from + inner, y * inner);
        }
        scratch.truncate(area.len());
        self.scratch = scratch;
    }

    /// The page `s` shows, and the note over it.
    pub(super) fn build(&mut self, s: &UiState) -> Vec<Item> {
        self.page = Page::of(s);
        let mut items = self.build_page(s);
        if let Some(note) = &s.note {
            let item = self.note_item(note, &items, s.error.is_some());
            items.push(item);
        }
        items
    }
}
