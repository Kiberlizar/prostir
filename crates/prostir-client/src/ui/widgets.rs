//! Parts that several pages have: the pager, the hints, a row of choices, a tile.

use tiny_skia::Rect;

use crate::lang::Texts;
use crate::ui::action::Action;
use crate::ui::colors::{MUTED, SECTION, TEXT, TILE_SUB, WHITE};
use crate::ui::draw::item::{Item, Style};
use crate::ui::draw::shapes::{button, rect, text, text_in};

/// How wide [`pager`] is.
pub(super) const PAGER_W: f32 = 250.0;

/// "‹ Page 2 of 3 ›", its right edge at `right` and its middle at `mid` (x, y): the
/// buttons turn to the page before and after (`turn` to it), round.
pub(super) fn pager(
    items: &mut Vec<Item>,
    l: &Texts,
    (right, mid): (f32, f32),
    (page, pages): (usize, usize),
    turn: fn(u8) -> Action,
) {
    let to = |p: usize| turn(u8::try_from(p % pages).unwrap_or(0));
    let (bw, bh) = (44.0, 36.0);
    items.push(button(
        rect(right - PAGER_W, mid - bh / 2.0, bw, bh),
        "‹",
        Style::Normal,
        Some(to(page + pages - 1)),
    ));
    items.push(button(
        rect(right - bw, mid - bh / 2.0, bw, bh),
        "›",
        Style::Normal,
        Some(to(page + 1)),
    ));
    let label = l.f(
        "headset-page-of",
        &[("page", (page + 1).into()), ("pages", pages.into())],
    );
    items.push(text_in(
        PAGER_W - 2.0 * bw - 16.0,
        text(
            right - PAGER_W + bw + 8.0,
            mid + 6.0,
            16.0,
            false,
            MUTED,
            &label,
        ),
    ));
}

/// The hints of Help, each wrapped to `w` (by `wrap`: text, size, width) from `y`
/// down: where the next would go.
pub(super) fn hints(
    l: &Texts,
    items: &mut Vec<Item>,
    lx: f32,
    w: f32,
    mut y: f32,
    wrap: &dyn Fn(&str, f32, f32) -> Vec<String>,
) -> f32 {
    for hint in [
        l.t("headset-hint-finger"),
        l.t("headset-hint-hand"),
        l.t("headset-hint-rest"),
        l.t("headset-hint-controller"),
        l.t("headset-hint-stick"),
    ] {
        for (k, line) in wrap(hint, 19.0, w).iter().enumerate() {
            if k > 0 {
                y += 24.0;
            }
            items.push(text(lx, y, 19.0, false, MUTED, line));
        }
        y += 30.0;
    }
    y
}

/// A titled group of buttons where one option is selected:
/// `(label, action, selected, enabled)`. An empty title continues the previous group.
pub(super) fn segmented(
    items: &mut Vec<Item>,
    x: f32,
    w: f32,
    y: &mut f32,
    title: &str,
    options: Vec<(&str, Action, bool, bool)>,
) {
    segmented_by(items, x, w, y, title, options, None);
}

/// [`segmented`] with the buttons as wide as `wanted` (one width each) say, in
/// proportion, where labels of very different lengths share a row.
pub(super) fn segmented_by(
    items: &mut Vec<Item>,
    x: f32,
    w: f32,
    y: &mut f32,
    title: &str,
    options: Vec<(&str, Action, bool, bool)>,
    wanted: Option<&[f32]>,
) {
    if !title.is_empty() {
        items.push(text_in(w, text(x, *y, 21.0, true, SECTION, title)));
        *y += 18.0;
    } else {
        *y -= 30.0;
    }
    let n = options.len() as f32;
    let room = w - 10.0 * (n - 1.0);
    let wanted: Vec<f32> = match wanted {
        Some(wanted) if wanted.len() == options.len() => wanted.to_vec(),
        _ => vec![1.0; options.len()],
    };
    let total: f32 = wanted.iter().sum();
    let mut at = x;
    for ((label, action, selected, enabled), want) in options.into_iter().zip(wanted) {
        let bw = room * want / total;
        let r = rect(at, *y, bw, 48.0);
        at += bw + 10.0;
        let style = match (enabled, selected) {
            (false, _) => Style::Disabled,
            (true, true) => Style::Selected,
            (true, false) => Style::Normal,
        };
        let mut b = button(r, label, style, (enabled && !selected).then_some(action));
        if let Item::Button { key, .. } = &mut b {
            *key = Some(action);
        }
        items.push(b);
    }
    *y += 48.0 + 40.0;
}

/// [`segmented`] in rows of at most `per`, the buttons of a shorter last row as wide
/// as those of a full one.
#[cfg(feature = "preview")]
pub(super) fn segmented_rows(
    items: &mut Vec<Item>,
    x: f32,
    w: f32,
    y: &mut f32,
    title: &str,
    options: &[(&str, Action, bool, bool)],
    per: usize,
) {
    for (i, row) in options.chunks(per.max(1)).enumerate() {
        let k = row.len() as f32;
        let full = per as f32;
        let width = k * (w - 10.0 * (full - 1.0)) / full + 10.0 * (k - 1.0);
        segmented(
            items,
            x,
            width,
            y,
            if i == 0 { title } else { "" },
            row.to_vec(),
        );
    }
}

/// A big square button with a title and its state underneath: what is on is lit.
#[allow(clippy::too_many_arguments)]
pub(super) fn tile(
    items: &mut Vec<Item>,
    r: Rect,
    title: &str,
    state: &str,
    on: bool,
    action: Option<Action>,
) {
    let style = match (&action, on) {
        (None, _) => Style::Disabled,
        (_, true) => Style::Selected,
        _ => Style::Normal,
    };
    items.push(button(r, "", style, action));
    let (fg, sub) = if on { (WHITE, TILE_SUB) } else { (TEXT, MUTED) };
    let room = r.width() - 48.0;
    items.push(text_in(
        room,
        text(r.left() + 26.0, r.top() + 62.0, 27.0, true, fg, title),
    ));
    items.push(text_in(
        room,
        text(r.left() + 24.0, r.top() + 104.0, 19.0, false, sub, state),
    ));
}

/// The first title of a page of "Hands (trial)", left of its pager: a group of
/// [`segmented`] with no title of its own goes on under it.
#[cfg(feature = "preview")]
pub(super) fn beside_pager(items: &mut Vec<Item>, x: f32, w: f32, y: &mut f32, title: &str) {
    items.push(text_in(
        w - PAGER_W - 20.0,
        text(x, *y, 21.0, true, SECTION, title),
    ));
    // As `segmented` goes on after its title (18), less what it takes off when there
    // is none (30).
    *y += 48.0;
}
