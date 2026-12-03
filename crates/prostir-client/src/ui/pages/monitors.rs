//! The Monitors page: the map of the monitors, the displays of the PC itself, the scales.

use crate::ui::HEIGHT;
use crate::ui::action::Action;
use crate::ui::colors::{BOX_FAINT, DANGER, MAP_DISPLAY, MUTED, SECTION, TEXT, WAIT};
use crate::ui::draw::item::{Item, Style};
use crate::ui::draw::shapes::{
    SMALLEST, button, button_font_size, name_button, rect, text, text_in,
};
use crate::ui::state::{Picture, UiState};
use crate::ui::widgets::{PAGER_W, pager};

/// The virtual monitors with reorder / primary / remove, then the laptop screen.
/// The monitors as seen from where the user sits, on a small map: press one to pick
/// it, and its actions show underneath.
pub(super) fn monitor_list(
    s: &UiState,
    items: &mut Vec<Item>,
    lx: f32,
    lw: f32,
    mut y: f32,
) -> f32 {
    let l = &s.texts;
    let map_h = 210.0;
    items.push(Item::Box(rect(lx, y, lw, map_h), BOX_FAINT));
    // Fit everything seen into the box, keeping proportions.
    let all: Vec<[f32; 4]> = s
        .monitors
        .iter()
        .filter_map(|m| m.seen)
        .chain(s.physical_seen.iter().map(|(seen, _)| *seen))
        .collect();
    let (mut x0, mut x1, mut y0, mut y1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
    for [cx, cy, hw, hh] in &all {
        x0 = x0.min(cx - hw);
        x1 = x1.max(cx + hw);
        y0 = y0.min(cy - hh);
        y1 = y1.max(cy + hh);
    }
    let pad = 18.0;
    let scale = if all.is_empty() {
        1.0
    } else {
        ((lw - 2.0 * pad) / (x1 - x0).max(1e-3)).min((map_h - 2.0 * pad) / (y1 - y0).max(1e-3))
    };
    let (mx, my) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let to_rect = |[cx, cy, hw, hh]: [f32; 4]| {
        let gap = 3.0;
        rect(
            lx + lw / 2.0 + (cx - hw - mx) * scale + gap,
            y + map_h / 2.0 - (cy + hh - my) * scale + gap,
            (2.0 * hw * scale - 2.0 * gap).max(8.0),
            (2.0 * hh * scale - 2.0 * gap).max(8.0),
        )
    };
    // The PC's own displays: fainter, each with its name inside, smaller or shortened
    // where it does not fit (they are switched under the map, not picked on it).
    for (seen, name) in &s.physical_seen {
        let r = to_rect(*seen);
        items.push(Item::Box(r, MAP_DISPLAY));
        let size = (r.height() * 0.32).clamp(SMALLEST, 18.0);
        if r.width() > 24.0 && r.height() > size + 4.0 {
            let mut label = text_in(
                r.width() - 12.0,
                text(
                    r.left() + 6.0,
                    r.top() + r.height() / 2.0 + size * 0.36,
                    size,
                    false,
                    MUTED,
                    name,
                ),
            );
            if let Item::Text { shorten, .. } = &mut label {
                *shorten = true;
            }
            items.push(label);
        }
    }
    let selected = s.selected.or(s.primary);
    for m in &s.monitors {
        let Some(seen) = m.seen else { continue };
        let r = to_rect(seen);
        let style = if selected == Some(m.id) {
            Style::Selected
        } else if s.primary == Some(m.id) {
            Style::TabOn
        } else {
            Style::Normal
        };
        // Its name in the middle: smaller on a small tile, then shortened (in full
        // under the map once picked).
        let size = (r.height() * 0.4).clamp(14.0, 30.0);
        items.push(name_button(
            r,
            &m.label,
            size,
            style,
            Some(Action::SelectMonitor(m.id)),
        ));
    }
    // Monitors not placed in view (all but the one shown in cinema mode, say): a row
    // of small buttons along the bottom of the map, so they can still be picked.
    let mut bx = lx + 8.0;
    for m in s.monitors.iter().filter(|m| m.seen.is_none()) {
        let style = if selected == Some(m.id) {
            Style::Selected
        } else if s.primary == Some(m.id) {
            Style::TabOn
        } else {
            Style::Normal
        };
        let r = rect(bx, y + map_h - 44.0, 40.0, 36.0);
        items.push(name_button(
            r,
            &m.label,
            button_font_size(&m.label),
            style,
            Some(Action::SelectMonitor(m.id)),
        ));
        bx += 46.0;
    }
    y += map_h + 12.0;
    // The picked monitor: what it is, and what can be done with it.
    if let Some(m) = selected.and_then(|id| s.monitors.iter().find(|m| m.id == id)) {
        // Its name, left of its buttons: smaller when long, then shortened (whole on
        // its tile when pointed at).
        let mut title = text_in(
            lw - 58.0 - 10.0 - 210.0 - 10.0,
            text(
                lx,
                y + 24.0,
                22.0,
                true,
                TEXT,
                &l.f("headset-monitor-n", &[("n", (&m.label).into())]),
            ),
        );
        if let Item::Text { shorten, .. } = &mut title {
            *shorten = true;
        }
        items.push(title);
        let remove = rect(lx + lw - 58.0, y + 7.0, 48.0, 48.0);
        let primary = rect(lx + lw - 58.0 - 10.0 - 210.0, y + 7.0, 210.0, 48.0);
        // Left of the buttons: its size and place, or what is wrong with its picture.
        let (color, line) = match &m.picture {
            Picture::Shows => (
                MUTED,
                match m.place.name() {
                    Some(place) => format!("{} × {} · {}", m.width, m.height, l.t(place)),
                    None => format!("{} × {}", m.width, m.height),
                },
            ),
            Picture::Recovering => (WAIT, l.t("headset-video-trouble").to_owned()),
            Picture::NotShown(why) => (DANGER, why.clone()),
            Picture::Paused(why) => (MUTED, why.clone()),
            Picture::NoRoom => (WAIT, l.t("headset-picture-no-room").to_owned()),
        };
        let mut info = text_in(
            primary.left() - lx - 10.0,
            text(lx, y + 50.0, 16.0, false, color, &line),
        );
        if let Item::Text { shorten, .. } = &mut info {
            *shorten = true;
        }
        items.push(info);
        // Another scale, where the PC makes monitors at its scales: "Auto" first where
        // the PC changes scales in place, the scale it chose then marked.
        let scales = scales_of(s);
        if !scales.is_empty() {
            let shown = &scales[..scales.len().min(SCALES_SHOWN)];
            let n = shown.len() + usize::from(s.can_auto);
            let bw = if n > 3 { 70.0 } else { 92.0 };
            let y0 = y + 66.0;
            let label = l.t("headset-scale");
            items.push(text_in(
                lw - n as f32 * (bw + 8.0) - 10.0,
                text(lx, y0 + 25.0, 18.0, false, MUTED, label),
            ));
            let auto = s.can_auto && s.auto.contains(&m.id);
            let at = |i: usize| {
                rect(
                    lx + lw - 10.0 - (n - i) as f32 * (bw + 8.0) + 8.0,
                    y0,
                    bw,
                    36.0,
                )
            };
            if s.can_auto {
                let action = Action::ScaleAuto(m.id);
                let mut b = button(
                    at(0),
                    l.t("headset-scale-auto"),
                    if auto { Style::Selected } else { Style::Normal },
                    (!auto).then_some(action),
                );
                if let Item::Button { key, size, .. } = &mut b {
                    *key = Some(action);
                    *size = 17.0;
                }
                items.push(b);
            }
            for (i, &scale) in shown.iter().enumerate() {
                let on = m.scale == scale;
                let action = Action::SetScale(m.id, scale);
                // In Auto: the scale it chose shows, and is still there to keep.
                let style = match (on, auto) {
                    (true, false) => Style::Selected,
                    (true, true) => Style::TabOn,
                    _ => Style::Normal,
                };
                let mut b = button(
                    at(i + usize::from(s.can_auto)),
                    &l.f("headset-percent", &[("value", scale.into())]),
                    style,
                    (!on || auto).then_some(action),
                );
                if let Item::Button { key, size, .. } = &mut b {
                    *key = Some(action);
                    *size = if n > 3 { 16.0 } else { 17.0 };
                }
                items.push(b);
            }
            y += 48.0;
        }
        if s.confirm_remove == Some(m.id) {
            // In the row of the buttons it stands for, never over the scale's row.
            items.push(button(
                rect(
                    primary.left(),
                    remove.top(),
                    remove.right() - primary.left(),
                    remove.height(),
                ),
                l.t("headset-monitor-remove-confirm"),
                Style::Armed,
                Some(Action::Remove(m.id)),
            ));
        } else {
            if s.primary == Some(m.id) {
                items.push(button(
                    primary,
                    l.t("headset-monitor-primary"),
                    Style::Selected,
                    None,
                ));
            } else {
                items.push(button(
                    primary,
                    l.t("headset-monitor-make-primary"),
                    Style::Normal,
                    Some(Action::MakePrimary(m.id)),
                ));
            }
            let removable = s.monitors.len() > 1;
            items.push(button(
                remove,
                "×",
                if removable {
                    Style::Danger
                } else {
                    Style::Disabled
                },
                removable.then_some(Action::Remove(m.id)),
            ));
        }
        y += 70.0;
    }
    // Detached windows: a name, the size and a close button.
    for (i, w) in s.windows.iter().enumerate() {
        items.push(Item::Box(rect(lx, y, lw, 52.0), BOX_FAINT));
        items.push(text(
            lx + 20.0,
            y + 25.0,
            22.0,
            true,
            TEXT,
            &l.f("headset-window-n", &[("n", (i + 1).into())]),
        ));
        items.push(text(
            lx + 20.0,
            y + 46.0,
            16.0,
            false,
            MUTED,
            &format!("{} × {}", w.width, w.height),
        ));
        items.push(button(
            rect(lx + lw - 52.0, y + 6.0, 42.0, 40.0),
            "×",
            Style::Danger,
            Some(Action::CloseWindow(w.id)),
        ));
        y += 58.0;
    }
    y = pc_displays(s, items, lx, lw, y + 34.0);
    items.push(button(
        rect(lx, y, lw, 52.0),
        l.t("headset-monitors-line-up"),
        Style::Normal,
        Some(Action::Tidy),
    ));
    y + 52.0
}

/// Scales a row of the menu offers at most (with "Auto": six buttons).
pub(super) const SCALES_SHOWN: usize = 5;

pub(super) fn scales_of(s: &UiState) -> &[u16] {
    match &s.limits {
        Some(l) if s.can_scale && l.scales.len() > 1 => &l.scales,
        _ => &[],
    }
}

/// The PC's own displays from `y` (those connected first), each on a row: its name,
/// its connector smaller under it, and its switch (shown or hidden, said by the
/// highlighted option). One not connected says so, without a switch (there is
/// nothing to show) unless it is still shown, so it can be hidden; with as many shown
/// as the PC allows, the others' "Shown" waits, saying why. As many rows as fit
/// above "Line up", a page at a time, the pages turned beside the title. Where the
/// next thing goes.
fn pc_displays(s: &UiState, items: &mut Vec<Item>, x: f32, w: f32, mut y: f32) -> f32 {
    let l = &s.texts;
    if s.physical.is_empty() {
        return y - 18.0;
    }
    // Room above "Line up" and the bottom line, where a note has its free place
    // (above the error line, when there is one).
    let error = if s.error.is_some() { 42.0 } else { 0.0 };
    let rows = ((HEIGHT as f32 - 166.0 - error - y) / 60.0)
        .floor()
        .max(1.0) as usize;
    let pages = s.physical.len().div_ceil(rows);
    let page = usize::from(s.physical_page) % pages;
    let title_room = if pages > 1 { w - PAGER_W - 10.0 } else { w };
    items.push(text_in(
        title_room,
        text(x, y, 21.0, true, SECTION, l.t("headset-pc-displays")),
    ));
    if pages > 1 {
        pager(
            items,
            l,
            (x + w, y - 8.0),
            (page, pages),
            Action::PhysicalPage,
        );
    }
    y += 16.0;
    let max = s.limits.as_ref().map(|l| usize::from(l.physical_max));
    let shown = s.physical.iter().filter(|d| d.shown && d.connected).count();
    let full = max.is_some_and(|max| shown >= max);
    let bw = 128.0;
    for d in s.physical.iter().skip(page * rows).take(rows) {
        items.push(Item::Box(rect(x, y, w, 54.0), BOX_FAINT));
        // One shown and then disconnected keeps its switch, to be hidden.
        let switched = d.connected || d.shown;
        let room = if switched {
            w - 2.0 * bw - 10.0 - 32.0
        } else {
            w - 32.0
        };
        let mut name = text_in(room, text(x + 16.0, y + 24.0, 19.0, true, TEXT, &d.name));
        if let Item::Text { shorten, .. } = &mut name {
            *shorten = true;
        }
        items.push(name);
        let note = if !d.connected {
            Some(l.t("headset-pc-display-not-connected"))
        } else if full && !d.shown {
            Some(l.t("headset-pc-display-limit"))
        } else {
            None
        };
        let under = match (&d.connector, note) {
            (Some(c), Some(n)) => format!("{c} · {n}"),
            (Some(c), None) => c.clone(),
            (None, Some(n)) => n.to_owned(),
            (None, None) => String::new(),
        };
        if !under.is_empty() {
            let mut t = text_in(room, text(x + 16.0, y + 45.0, 15.0, false, MUTED, &under));
            if let Item::Text { shorten, .. } = &mut t {
                *shorten = true;
            }
            items.push(t);
        }
        let can_show = !full || d.shown;
        let switch = [
            (l.t("headset-pc-display-shown"), true, can_show),
            (l.t("headset-pc-display-hidden"), false, true),
        ];
        for (i, (label, on, enabled)) in switch.into_iter().enumerate().filter(|_| switched) {
            let r = rect(
                x + w - 2.0 * bw - 14.0 + i as f32 * (bw + 6.0),
                y + 7.0,
                bw,
                40.0,
            );
            let action = Action::ShowPhysical(d.id, on);
            let chosen = d.shown == on;
            let style = match (enabled, chosen) {
                (_, true) => Style::Selected,
                (false, _) => Style::Disabled,
                (true, false) => Style::Normal,
            };
            let mut b = button(r, label, style, (enabled && !chosen).then_some(action));
            if let Item::Button { key, size, .. } = &mut b {
                *key = Some(action);
                *size = 17.0;
            }
            items.push(b);
        }
        y += 60.0;
    }
    y + 4.0
}
