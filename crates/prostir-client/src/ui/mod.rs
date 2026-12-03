//! The floating menu panel. It is drawn on the CPU into an RGBA image and only
//! re-uploaded when something changes (hover, a click, news from the host). Pointing at
//! another button draws only that button's part of the picture again (see
//! [`Panel::damage`]), from copies kept after the first time.

#![forbid(unsafe_code)]

use prostir_proto::Codec;

#[cfg(feature = "preview")]
use crate::clarity::{Filter, MonitorSize};
use crate::ids::DisplayKey;
use crate::lang::{Language, Moment, Texts};
use crate::platform::store::UpdateHint;
use crate::settings::{Background, Curve, Drag, HandMode, Preset, Sky};
use crate::ui::colors::{
    ACCENT, BOX_FAINT, BOX_SOFT, CARD, DANGER, DIVIDER, FIELD, GOOD, MAP_DISPLAY, MUTED, RULE,
    SECTION, TEXT, WAIT,
};
use crate::ui::draw::item::{Item, Style};
use crate::ui::draw::shapes::{
    SMALLEST, button, button_font_size, in_column, name_button, rect, text, text_in,
};
use crate::ui::widgets::{PAGER_W, hints, pager, segmented, segmented_by, tile};
#[cfg(feature = "preview")]
use crate::ui::widgets::{beside_pager, segmented_rows};

mod action;
mod colors;
mod draw;
mod images;
mod panel;
mod state;
mod widgets;

pub use action::{Action, Section, Tab};
pub use draw::area::Area;
pub use images::{cursor_image, menu_button_image, toast_pill};
pub use panel::Panel;
#[cfg(feature = "preview")]
pub use state::DEV_HANDS_PAGES;
pub use state::{
    Asked, DevHands, DevView, EncodingChange, Failure, MonitorEntry, OfferWhy, PROFILES_PER_PAGE,
    PairingView, PhysicalEntry, Picture, Place, UiState, display_label,
};

pub const WIDTH: u32 = 1280;
pub const HEIGHT: u32 = 960;
/// The small menu by the left wrist, in pixels.
pub const WRIST_WIDTH: u32 = 512;
pub const WRIST_HEIGHT: u32 = 512;
/// The sizes shown before the PC says its own.
const STANDARD_SIZES: [(u32, u32); 5] = [
    (1920, 1080),
    (2560, 1440),
    (3840, 2160),
    (3440, 1440),
    (1440, 2560),
];

impl Panel {
    fn build_page(&mut self, s: &UiState) -> Vec<Item> {
        let mut items = vec![Item::Panel(rect(0.0, 0.0, WIDTH as f32, HEIGHT as f32))];
        self.build_body(s, &mut items);
        // The error line, on every page (each leaves room for it): what went wrong
        // shows whatever the page, pairing and the first screens too.
        if let Some(e) = &s.error {
            items.push(text(44.0, HEIGHT as f32 - 34.0, 21.0, true, DANGER, e));
        }
        items
    }

    /// The page under the error line: the header, then the page itself.
    fn build_body(&mut self, s: &UiState, items: &mut Vec<Item>) {
        let l = &s.texts;
        let w = WIDTH as f32;

        // Header.
        items.push(text(44.0, 70.0, 34.0, true, TEXT, "Prostir"));
        let title_w = self.text_width("Prostir", 34.0, true);
        items.push(text(
            44.0 + title_w + 12.0,
            70.0,
            18.0,
            false,
            MUTED,
            &prostir_proto::app_version(env!("CARGO_PKG_VERSION")),
        ));
        let (status, light) = match &s.host {
            _ if s.update.is_some() => (l.t("headset-status-update-needed").to_owned(), DANGER),
            _ if s.pairing.is_some() => (l.t("headset-status-pairing").to_owned(), WAIT),
            Some(h) => (l.f("headset-status-connected", &[("pc", h.into())]), GOOD),
            None => (l.t("headset-status-searching").to_owned(), WAIT),
        };
        let sw = self.text_width(&status, 21.0, false);
        let change_w = if s.host.is_some() { 190.0 } else { 0.0 };
        let sx = w - 120.0 - change_w - sw;
        items.push(Item::Dot {
            x: sx - 16.0,
            y: 59.0,
            r: 6.0,
            color: light,
        });
        items.push(text(sx, 66.0, 21.0, false, MUTED, &status));
        if s.host.is_some() {
            items.push(button(
                rect(w - 98.0 - 170.0, 32.0, 170.0, 48.0),
                l.t("headset-change-pc"),
                Style::Normal,
                Some(Action::ChangeHost),
            ));
        }
        items.push(button(
            rect(w - 88.0, 28.0, 56.0, 56.0),
            "×",
            Style::Normal,
            Some(Action::Close),
        ));
        items.push(Item::Box(rect(32.0, 108.0, w - 64.0, 2.0), RULE));

        let (lx, lw) = (44.0, 580.0);
        let (rx, rw) = (680.0, 556.0);
        // Each page's texts stay in their column (see `in_column`).
        let at = items.len();
        // Pairing has the page to itself.
        let whole = w - 2.0 * lx;
        if let Some((host, why)) = &s.pair_offer {
            build_pair_offer(l, items, lx, lw, host, *why);
            in_column(&mut items[at..], lx, whole);
            return;
        }
        if let Some(p) = &s.pairing {
            self.build_pairing(l, p, items, lx, lw, 150.0);
            in_column(&mut items[at..], lx, whole);
            return;
        }
        if let Some((pc_newer, pc_app)) = &s.update {
            build_update(l, items, lx, whole, *pc_newer, pc_app, s.update_from);
            in_column(&mut items[at..], lx, whole);
            return;
        }
        if s.intro && s.host.is_some() {
            build_intro(l, items, lx, whole);
            in_column(&mut items[at..], lx, whole);
            return;
        }
        // No PC yet: how to get one, and the PCs found so far.
        if s.host.is_none() {
            build_welcome(l, items, lx, lw, 150.0);
            in_column(&mut items[at..], lx, lw);
            let right = items.len();
            self.build_connection(s, items, rx, rw, 150.0);
            in_column(&mut items[right..], rx, rw);
            return;
        }

        // Tabs: everyday things, the monitors, the profiles, everything set once.
        let tabs = [
            (Tab::Quick, l.t("headset-tab-quick")),
            (Tab::Monitors, l.t("headset-tab-monitors")),
            (Tab::Profiles, l.t("headset-tab-profiles")),
            (
                Tab::Settings(s.tab.section().unwrap_or_default()),
                l.t("headset-tab-settings"),
            ),
        ];
        let tab_w = (w - 2.0 * lx - 3.0 * 10.0) / 4.0;
        // A track the tabs sit in, so they read as one control, apart from the
        // option buttons below.
        items.push(Item::Box(
            rect(lx - 6.0, 122.0, w - 2.0 * lx + 12.0, 62.0),
            BOX_SOFT,
        ));
        for (i, (tab, label)) in tabs.into_iter().enumerate() {
            let r = rect(lx + i as f32 * (tab_w + 10.0), 128.0, tab_w, 50.0);
            if s.tab.same_page(tab) {
                items.push(button(r, label, Style::TabOn, None));
            } else {
                items.push(button(r, label, Style::TabOff, Some(Action::Tab(tab))));
            }
        }

        let top = 230.0;
        let at = items.len();
        match s.tab {
            Tab::Quick => {
                build_quick(s, items, lx, whole, top - 12.0);
                in_column(&mut items[at..], lx, whole);
            }
            Tab::Monitors => {
                monitor_list(s, items, lx, lw, top - 12.0);
                in_column(&mut items[at..], lx, lw);
                let right = items.len();
                build_monitor_options(s, items, rx, rw, top, &|t| self.measured(t, 19.0, true));
                in_column(&mut items[right..], rx, rw);
            }
            Tab::Profiles => {
                let wrap = |t: &str, size: f32, room: f32| self.wrapped(t, size, false, room);
                build_profiles(s, items, top - 12.0, &wrap);
            }
            Tab::Settings(section) => {
                let wrap = |t: &str, size: f32, room: f32| self.wrapped(t, size, false, room);
                build_settings(s, section, items, top - 12.0, &wrap);
            }
        }
    }

    /// The code to type on the PC, or a keypad for the PC's code.
    fn build_pairing(
        &mut self,
        l: &Texts,
        p: &PairingView,
        items: &mut Vec<Item>,
        lx: f32,
        lw: f32,
        mut y: f32,
    ) -> f32 {
        items.push(text(
            lx,
            y,
            21.0,
            false,
            MUTED,
            &l.f("headset-pairing-with", &[("pc", (&p.host).into())]),
        ));
        y += 40.0;
        if p.failed {
            items.push(text(
                lx,
                y,
                20.0,
                true,
                DANGER,
                l.t("headset-pairing-failed"),
            ));
            y += 34.0;
        }
        if let Some(code) = &p.code {
            items.push(text(
                lx,
                y,
                20.0,
                false,
                TEXT,
                l.t("headset-pairing-type-on-pc"),
            ));
            y += 30.0;
            items.push(Item::Box(rect(lx, y, lw, 130.0), FIELD));
            let cw = self.text_width(code, 84.0, true);
            items.push(text(lx + (lw - cw) / 2.0, y + 98.0, 84.0, true, TEXT, code));
            y += 150.0;
            items.push(text(lx, y, 18.0, false, MUTED, l.t("headset-pairing-once")));
            y += 30.0;
            items.push(button(
                rect(lx, y, lw, 50.0),
                l.t("headset-pairing-other-way-type-here"),
                Style::Normal,
                Some(Action::PairOtherWay),
            ));
            return y + 62.0;
        }
        for line in [
            l.t("headset-pairing-type-pc-code"),
            l.t("headset-pairing-where-pc-code"),
        ] {
            items.push(text(lx, y, 20.0, false, TEXT, line));
            y += 30.0;
        }
        items.push(Item::Box(rect(lx, y, lw, 64.0), FIELD));
        let shown: String = (0..6)
            .map(|i| p.typed.chars().nth(i).unwrap_or('·'))
            .flat_map(|c| [c, ' '])
            .collect();
        let sw = self.text_width(shown.trim_end(), 40.0, true);
        items.push(text(
            lx + (lw - sw) / 2.0,
            y + 47.0,
            40.0,
            true,
            TEXT,
            shown.trim_end(),
        ));
        y += 76.0;
        let ready = p.typed.len() == 6;
        let erase = l.t("headset-key-delete");
        let done = l.t("headset-key-done");
        let keys = [
            "1", "2", "3", "4", "5", "6", "7", "8", "9", erase, "0", done,
        ];
        let (kw, kh) = ((lw - 20.0) / 3.0, 50.0);
        for (i, k) in keys.iter().enumerate() {
            let r = rect(
                lx + (i % 3) as f32 * (kw + 10.0),
                y + (i / 3) as f32 * (kh + 8.0),
                kw,
                kh,
            );
            let (style, action) = match i {
                9 => (Style::Normal, Some(Action::Backspace)),
                11 if ready => (Style::Selected, Some(Action::ConnectTyped)),
                11 => (Style::Disabled, None),
                _ => (Style::Normal, k.chars().next().map(Action::Key)),
            };
            items.push(button(r, k, style, action));
        }
        y += 4.0 * (kh + 8.0) + 4.0;
        items.push(button(
            rect(lx, y, lw, 50.0),
            l.t("headset-pairing-other-way-type-on-pc"),
            Style::Normal,
            Some(Action::PairOtherWay),
        ));
        y + 62.0
    }

    /// PCs found on the network and a keypad for typing an address.
    fn build_connection(
        &self,
        s: &UiState,
        items: &mut Vec<Item>,
        lx: f32,
        lw: f32,
        mut y: f32,
    ) -> f32 {
        let l = &s.texts;
        y += 18.0;
        if let Some(typed) = &s.ip_input {
            let shown = if typed.is_empty() {
                "192.168.1.10"
            } else {
                typed.as_str()
            };
            let color = if typed.is_empty() { MUTED } else { TEXT };
            items.push(Item::Box(rect(lx, y, lw, 56.0), FIELD));
            items.push(text(lx + 20.0, y + 38.0, 26.0, true, color, shown));
            y += 68.0;
            let keys = [
                "1",
                "2",
                "3",
                "4",
                "5",
                "6",
                "7",
                "8",
                "9",
                ".",
                "0",
                l.t("headset-key-delete"),
            ];
            let (kw, kh) = ((lw - 20.0) / 3.0, 50.0);
            for (i, k) in keys.iter().enumerate() {
                let r = rect(
                    lx + (i % 3) as f32 * (kw + 10.0),
                    y + (i / 3) as f32 * (kh + 8.0),
                    kw,
                    kh,
                );
                let action = match k.chars().next() {
                    Some(c) if k.len() == 1 => Action::Key(c),
                    _ => Action::Backspace,
                };
                items.push(button(r, k, Style::Normal, Some(action)));
            }
            y += 4.0 * (kh + 8.0) + 4.0;
            let half = (lw - 10.0) / 2.0;
            let ready = !typed.is_empty();
            items.push(button(
                rect(lx, y, half, 50.0),
                l.t("headset-connect"),
                if ready {
                    Style::Selected
                } else {
                    Style::Disabled
                },
                ready.then_some(Action::ConnectTyped),
            ));
            items.push(button(
                rect(lx + half + 10.0, y, half, 50.0),
                l.t("headset-cancel"),
                Style::Normal,
                Some(Action::CancelKeypad),
            ));
            return y + 62.0;
        }
        if s.found.is_empty() {
            items.push(text(
                lx,
                y + 20.0,
                21.0,
                true,
                MUTED,
                l.t("headset-connect-searching"),
            ));
            y += 48.0;
            if let Some(hint) = s.hint {
                let (title, body) = match hint {
                    crate::session::Hint::NewPc => {
                        ("headset-connect-new-title", "headset-connect-new-pair")
                    }
                    crate::session::Hint::Silent => (
                        "headset-connect-silent-title",
                        "headset-connect-silent-check",
                    ),
                };
                items.push(text(lx, y + 16.0, 21.0, true, TEXT, l.t(title)));
                y += 32.0;
                for body in [body, "headset-connect-or-type"] {
                    for line in self.wrapped(l.t(body), 19.0, false, lw) {
                        items.push(text(lx, y + 16.0, 19.0, false, MUTED, &line));
                        y += 27.0;
                    }
                    y += 6.0;
                }
            }
        } else {
            items.push(text(
                lx,
                y + 14.0,
                21.0,
                false,
                MUTED,
                l.t("headset-connect-found"),
            ));
            y += 30.0;
            for (i, (name, addr)) in s.found.iter().enumerate().take(5) {
                let label = format!("{name}   {addr}");
                items.push(button(
                    rect(lx, y, lw, 52.0),
                    &label,
                    Style::Normal,
                    Some(Action::ConnectTo(i)),
                ));
                y += 60.0;
            }
            if let Some(name) = &s.unreachable {
                // Seen on the network, but the connection itself is blocked.
                let name: String = name.chars().take(30).collect();
                for line in [
                    name,
                    l.t("headset-connect-blocked").to_owned(),
                    l.t("headset-connect-allow-port").to_owned(),
                ] {
                    items.push(text(lx, y + 16.0, 18.0, false, DANGER, &line));
                    y += 28.0;
                }
                y += 6.0;
            }
        }
        items.push(button(
            rect(lx, y + 6.0, 280.0, 48.0),
            l.t("headset-connect-type-ip"),
            Style::Normal,
            Some(Action::ShowKeypad),
        ));
        y += 66.0;
        // A cable needs developer mode and adb: not something a store install has.
        if s.found.is_empty() && s.hint.is_some() && !cfg!(feature = "store") {
            for line in self.wrapped(l.t("headset-connect-or-usb"), 19.0, false, lw) {
                items.push(text(lx, y + 16.0, 19.0, false, MUTED, &line));
                y += 27.0;
            }
        }
        y
    }
}

/// The virtual monitors with reorder / primary / remove, then the laptop screen.
/// The monitors as seen from where the user sits, on a small map: press one to pick
/// it, and its actions show underneath.
fn monitor_list(s: &UiState, items: &mut Vec<Item>, lx: f32, lw: f32, mut y: f32) -> f32 {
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
const SCALES_SHOWN: usize = 5;

/// Scales the PC makes monitors at, where it makes them at more than one: what the
/// menu offers.
/// The line under "Keyboard window": whether it follows the keyboard now, may follow
/// it, or is placed by hand.
fn keyboard_note(s: &UiState) -> &'static str {
    if s.keyboard_follows {
        "headset-keyboard-window-follows"
    } else if s.keyboard_tracking {
        "headset-keyboard-window-note-tracked"
    } else {
        "headset-keyboard-window-note"
    }
}

fn scales_of(s: &UiState) -> &[u16] {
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

/// Add a monitor, layout, curve.
fn build_monitor_options(
    s: &UiState,
    items: &mut Vec<Item>,
    rx: f32,
    rw: f32,
    mut y: f32,
    measure: &dyn Fn(&str) -> f32,
) -> f32 {
    let l = &s.texts;
    let scales = scales_of(s);
    // The scale the new monitor gets, beside the title: small choices on its right,
    // "Auto" first where the PC changes scales in place. With more than three, no
    // word before them (the title needs the room).
    let scales = &scales[..scales.len().min(SCALES_SHOWN)];
    let auto = s.can_auto && !scales.is_empty();
    let shown = scales.len() + usize::from(auto);
    let (sw, sgap) = if shown > 3 { (58.0, 5.0) } else { (76.0, 6.0) };
    let choices_w = shown as f32 * (sw + sgap);
    let label_w = if shown > 3 { 0.0 } else { 120.0 };
    if shown > 0 {
        if label_w > 0.0 {
            let label = l.t("headset-scale");
            items.push(text_in(
                label_w,
                text(rx + rw - choices_w - label_w, y, 17.0, false, MUTED, label),
            ));
        }
        let at = |i: usize| {
            rect(
                rx + rw - choices_w + sgap + i as f32 * (sw + sgap),
                y - 26.0,
                sw,
                36.0,
            )
        };
        if auto {
            let on = s.add_auto;
            let action = Action::AddAuto;
            let mut b = button(
                at(0),
                l.t("headset-scale-auto"),
                if on { Style::Selected } else { Style::Normal },
                (!on).then_some(action),
            );
            if let Item::Button { key, size, .. } = &mut b {
                *key = Some(action);
                *size = 15.0;
            }
            items.push(b);
        }
        for (i, &scale) in scales.iter().enumerate() {
            let r = at(i + usize::from(auto));
            let on = !(auto && s.add_auto) && s.add_scale == scale;
            let action = Action::AddScale(scale);
            // More than three: numbers alone, as the PC's window shows them.
            let label = if shown > 3 {
                scale.to_string()
            } else {
                l.f("headset-percent", &[("value", scale.into())])
            };
            let mut b = button(
                r,
                &label,
                if on { Style::Selected } else { Style::Normal },
                (!on).then_some(action),
            );
            if let Item::Button { key, size, .. } = &mut b {
                *key = Some(action);
                *size = if shown > 3 { 15.0 } else { 16.0 };
            }
            items.push(b);
        }
    }
    let title_room = if shown > 0 {
        rw - choices_w - label_w - 10.0
    } else {
        rw
    };
    items.push(text_in(
        title_room,
        text(rx, y, 21.0, false, MUTED, l.t("headset-add-monitor")),
    ));
    y += 18.0;
    // The sizes the PC offers (it says them when the headset connects), six at most.
    let max = s.limits.as_ref().map(|l| usize::from(l.virtual_max));
    let full = s.host.is_none() || max.is_none_or(|max| s.monitors.len() >= max);
    let sizes: Vec<(u32, u32)> = match &s.limits {
        Some(l) if !l.sizes.is_empty() => {
            let mut sizes: Vec<(u32, u32)> = Vec::new();
            for m in &l.sizes {
                if !sizes.contains(&(m.w, m.h)) {
                    sizes.push((m.w, m.h));
                }
            }
            sizes.truncate(6);
            sizes
        }
        _ => STANDARD_SIZES.to_vec(),
    };
    let bw = (rw - 2.0 * 10.0) / 3.0;
    for (i, (width, height)) in sizes.iter().enumerate() {
        let label = format!("{width}×{height}");
        let r = rect(
            rx + (i % 3) as f32 * (bw + 10.0),
            y + (i / 3) as f32 * 58.0,
            bw,
            48.0,
        );
        let (style, action) = if full {
            (Style::Disabled, None)
        } else {
            (
                Style::Normal,
                Some(Action::Add {
                    width: *width,
                    height: *height,
                }),
            )
        };
        items.push(button(r, &label, style, action));
    }
    y += sizes.len().div_ceil(3) as f32 * 58.0 + 40.0;
    if let Some(max) = max.filter(|max| s.monitors.len() >= *max) {
        items.push(text(
            rx,
            y - 22.0,
            18.0,
            false,
            MUTED,
            &l.f("headset-monitors-at-most", &[("count", max.into())]),
        ));
        y += 10.0;
    }

    let st = s.settings;
    // "Reset" beside the title: the arrangement as the layout makes it (asks again
    // first).
    let reset_w = 220.0;
    let (label, style) = if s.confirm_reset {
        (l.t("headset-layout-reset-confirm"), Style::Armed)
    } else {
        (l.t("headset-layout-reset"), Style::Normal)
    };
    let mut b = button(
        rect(rx + rw - reset_w, y - 30.0, reset_w, 40.0),
        label,
        style,
        Some(Action::ResetArrangement),
    );
    if let Item::Button { size, .. } = &mut b {
        *size = size.min(17.0);
    }
    items.push(b);
    items.push(text_in(
        rw - reset_w - 16.0,
        text(rx, y, 21.0, true, SECTION, l.t("headset-layout")),
    ));
    // The title is drawn: the choices where `segmented` puts them under one.
    y += 48.0;
    let layouts = items.len();
    segmented(
        items,
        rx,
        rw,
        &mut y,
        "",
        vec![
            (
                l.t("headset-layout-around"),
                Action::Preset(Preset::Arc),
                st.preset == Preset::Arc,
                true,
            ),
            (
                l.t("headset-layout-wall"),
                Action::Preset(Preset::Wall),
                st.preset == Preset::Wall,
                true,
            ),
            (
                l.t("headset-layout-lying"),
                Action::Preset(Preset::Overhead),
                st.preset == Preset::Overhead,
                true,
            ),
        ],
    );
    // The chosen layout pressed again lays the monitors out by it anew, as choosing it
    // does (without going through another one first).
    for item in items.get_mut(layouts..).into_iter().flatten() {
        if let Item::Button {
            style: Style::Selected,
            action,
            ..
        } = item
        {
            *action = Some(Action::Preset(st.preset));
        }
    }
    segmented(
        items,
        rx,
        rw,
        &mut y,
        l.t("headset-curve"),
        vec![
            (
                l.t("headset-curve-flat"),
                Action::Curve(Curve::Flat),
                st.curve == Curve::Flat,
                true,
            ),
            (
                l.t("headset-curve-gentle"),
                Action::Curve(Curve::Gentle),
                st.curve == Curve::Gentle,
                s.curve_available,
            ),
            (
                l.t("headset-curve-strong"),
                Action::Curve(Curve::Strong),
                st.curve == Curve::Strong,
                s.curve_available,
            ),
        ],
    );
    // Two switches side by side.
    let half = (rw - 16.0) / 2.0;
    let mut y2 = y;
    segmented(
        items,
        rx,
        half,
        &mut y,
        l.t("headset-follow-head"),
        vec![
            (l.t("headset-no"), Action::Follow(false), !st.follow, true),
            (l.t("headset-yes"), Action::Follow(true), st.follow, true),
        ],
    );
    segmented(
        items,
        rx + half + 16.0,
        half,
        &mut y2,
        l.t("headset-magnet"),
        vec![
            (l.t("headset-no"), Action::Magnet(false), !st.magnet, true),
            (l.t("headset-yes"), Action::Magnet(true), st.magnet, true),
        ],
    );
    y = y.max(y2);
    // How a hand moves monitors: the one taken, the row it is the main monitor of, the
    // whole arrangement, or none ("Locked"). Four in a row, each as wide as its label
    // wants: four equal buttons are too narrow for the longest labels in some
    // languages, and a two by two grid does not fit under the other controls.
    let drag = [
        (
            l.t("headset-drag-one"),
            Action::Drag(Drag::One),
            !st.locked && st.drag == Drag::One,
        ),
        (
            l.t("headset-drag-row"),
            Action::Drag(Drag::Row),
            !st.locked && st.drag == Drag::Row,
        ),
        (
            l.t("headset-drag-all"),
            Action::Drag(Drag::All),
            !st.locked && st.drag == Drag::All,
        ),
        (l.t("headset-drag-locked"), Action::Lock(true), st.locked),
    ];
    let wanted: Vec<f32> = drag.iter().map(|d| measure(d.0) + 28.0).collect();
    segmented_by(
        items,
        rx,
        rw,
        &mut y,
        l.t("headset-drag"),
        drag.iter().map(|&(t, a, on)| (t, a, on, true)).collect(),
        Some(&wanted),
    );
    // The cinema screen can be picked before switching to cinema.
    if s.monitors.len() > 1 {
        let sizes: Vec<(DisplayKey, u32, u32)> = s
            .monitors
            .iter()
            .map(|m| (m.id, m.width, m.height))
            .collect();
        let shown = crate::layout::cinema_choice(&sizes, s.cinema_screen);
        let short = s.monitors.len() > 3;
        let labels: Vec<String> = s
            .monitors
            .iter()
            .map(|m| {
                if short {
                    m.label.clone()
                } else {
                    l.f("headset-monitor-n", &[("n", (&m.label).into())])
                }
            })
            .collect();
        let from = items.len();
        segmented(
            items,
            rx,
            rw,
            &mut y,
            l.t("headset-cinema-screen"),
            s.monitors
                .iter()
                .zip(&labels)
                .map(|(m, label)| {
                    (
                        label.as_str(),
                        Action::CinemaScreen(m.id),
                        shown == Some(m.id),
                        true,
                    )
                })
                .collect(),
        );
        // The monitors' names, as the PC calls them: shortened where long.
        for item in items.get_mut(from..).into_iter().flatten() {
            if let Item::Button { label, full, .. } = item {
                *full = Some(label.clone());
            }
        }
    }
    y
}

/// Background and hands on the left, focus mode on the right.
fn build_look(s: &UiState, items: &mut Vec<Item>, lx: f32, lw: f32, rx: f32, rw: f32, top: f32) {
    let l = &s.texts;
    let st = s.settings;
    let mut y = top;
    let bg = |b: Background| (Action::Background(b), st.background == b);
    let (a1, s1) = bg(Background::Black);
    let (a2, s2) = bg(Background::Room);
    let (a3, s3) = bg(Background::Custom);
    let (a4, s4) = bg(Background::RoomDim);
    segmented(
        items,
        lx,
        lw,
        &mut y,
        l.t("headset-background"),
        vec![
            (l.t("headset-background-black"), a1, s1, true),
            (l.t("headset-background-room"), a2, s2, s.room_available),
            (l.t("headset-background-dimmed"), a4, s4, s.room_available),
            (
                l.t("headset-background-own"),
                a3,
                s3,
                s.panorama_available && s.custom_available,
            ),
        ],
    );
    // Where an own photo comes from, while there is none yet.
    if s.panorama_available && !s.custom_available {
        for (k, line) in [
            l.t("headset-background-own-where"),
            "Android/data/dev.prostir.client/files/background.jpg",
        ]
        .into_iter()
        .enumerate()
        {
            items.push(text(
                lx,
                y - 10.0 + 24.0 * k as f32,
                17.0,
                false,
                MUTED,
                line,
            ));
        }
        y += 68.0;
    }
    let skies = [
        (l.t("headset-sky-night"), Sky::Night),
        (l.t("headset-sky-sunset"), Sky::Sunset),
        (l.t("headset-sky-space"), Sky::Space),
        (l.t("headset-sky-aurora"), Sky::Aurora),
    ];
    segmented(
        items,
        lx,
        lw,
        &mut y,
        "",
        skies
            .iter()
            .map(|(label, sky)| {
                let (a, sel) = bg(Background::Sky(*sky));
                (*label, a, sel, s.panorama_available)
            })
            .collect(),
    );

    // Side by side, or (one column) under the background and hands.
    let mut y = if rx == lx { y - 10.0 } else { top };
    segmented(
        items,
        rx,
        rw,
        &mut y,
        l.t("headset-focus"),
        vec![
            (l.t("headset-off"), Action::Focus(false), !st.focus, true),
            (
                l.t("headset-focus-dim-others"),
                Action::Focus(true),
                st.focus,
                true,
            ),
        ],
    );
    y -= 12.0;
    items.push(text(rx, y, 19.0, false, MUTED, l.t("headset-focus-note")));
    y += 48.0;
    segmented(
        items,
        rx,
        rw,
        &mut y,
        l.t("headset-keyboard-window"),
        vec![
            (
                l.t("headset-off"),
                Action::KeyboardWindow(false),
                !st.keyboard_window,
                s.keyboard_available,
            ),
            (
                l.t("headset-show"),
                Action::KeyboardWindow(true),
                st.keyboard_window,
                s.keyboard_available,
            ),
        ],
    );
    y -= 12.0;
    items.push(text(rx, y, 19.0, false, MUTED, l.t(keyboard_note(s))));
    y += 48.0;
    let every = st.rest_every;
    segmented(
        items,
        rx,
        rw,
        &mut y,
        l.t("headset-rest"),
        [
            (0, l.t("headset-off")),
            (20, l.t("headset-rest-every-20")),
            (60, l.t("headset-rest-hourly")),
        ]
        .into_iter()
        .map(|(m, label)| (label, Action::RestEvery(m), every == m, true))
        .collect(),
    );
    let levels = [100u8, 80, 60, 40];
    let labels = levels.map(|p| l.f("headset-percent", &[("value", p.into())]));
    segmented(
        items,
        rx,
        rw,
        &mut y,
        l.t("headset-brightness"),
        levels
            .iter()
            .zip(&labels)
            .map(|(&p, label)| {
                (
                    label.as_str(),
                    Action::Brightness(p),
                    st.brightness == p,
                    true,
                )
            })
            .collect(),
    );
}

/// A PC to pair with (a new one, or one that forgot this headset): pair only if the
/// user says so.
fn build_pair_offer(l: &Texts, items: &mut Vec<Item>, x: f32, w: f32, host: &str, why: OfferWhy) {
    let mut y = 180.0;
    let title = match why {
        OfferWhy::New => l.t("headset-offer-new"),
        OfferWhy::WrongCodes => l.t("headset-offer-wrong-codes"),
        OfferWhy::Forgotten => l.t("headset-offer-forgotten"),
        OfferWhy::PcRefused { .. } => l.t("headset-offer-pc-refused"),
    };
    items.push(text(x, y, 34.0, true, TEXT, title));
    y += 60.0;
    let host: String = host.chars().take(40).collect();
    items.push(text(x, y, 24.0, false, TEXT, &host));
    y += 44.0;
    for line in [l.t("headset-offer-own-pc"), l.t("headset-offer-code")] {
        items.push(text(x, y, 20.0, false, MUTED, line));
        y += 32.0;
    }
    y += 20.0;
    // Refused by the PC: the other side may show the code.
    if let OfferWhy::PcRefused { pc_shows } = why {
        let other = if pc_shows {
            l.t("headset-pairing-other-way-type-on-pc")
        } else {
            l.t("headset-pairing-other-way-type-here")
        };
        items.push(button(
            rect(x, y, w, 56.0),
            other,
            Style::Normal,
            Some(Action::PairOtherWay),
        ));
        y += 68.0;
    }
    let half = (w - 12.0) / 2.0;
    let pair = match why {
        OfferWhy::New => l.t("headset-offer-pair"),
        OfferWhy::WrongCodes | OfferWhy::PcRefused { .. } => l.t("headset-offer-try-again"),
        OfferWhy::Forgotten => l.t("headset-offer-pair-again"),
    };
    items.push(button(
        rect(x, y, half, 56.0),
        pair,
        Style::Selected,
        Some(Action::PairAnswer(true)),
    ));
    items.push(button(
        rect(x + half + 12.0, y, half, 56.0),
        l.t("headset-offer-not-now"),
        Style::Normal,
        Some(Action::PairAnswer(false)),
    ));
}

/// The headset and the PC cannot talk: which one to update, and where (`headset`:
/// where this build of the headset app is updated).
fn build_update(
    l: &Texts,
    items: &mut Vec<Item>,
    x: f32,
    w: f32,
    pc_newer: bool,
    pc_app: &str,
    headset: UpdateHint,
) {
    let ours = prostir_proto::app_version(env!("CARGO_PKG_VERSION"));
    let mut y = 180.0;
    let title = if pc_newer {
        l.t("headset-update-headset")
    } else {
        l.t("headset-update-pc")
    };
    items.push(text(x, y, 34.0, true, TEXT, title));
    y += 60.0;
    let versions = l.f(
        "headset-update-versions",
        &[("pc", pc_app.into()), ("headset", ours.into())],
    );
    items.push(text(x, y, 22.0, false, MUTED, &versions));
    y += 36.0;
    items.push(text(
        x,
        y,
        22.0,
        false,
        MUTED,
        l.t("headset-update-versions-differ"),
    ));
    y += 50.0;
    items.push(Item::Box(rect(x, y, w, 130.0), CARD));
    let (how, where_) = if pc_newer {
        (l.t(headset.how), headset.place)
    } else {
        (l.t("headset-update-pc-from"), SITE)
    };
    items.push(text(x + 28.0, y + 50.0, 22.0, false, TEXT, how));
    items.push(text(x + 28.0, y + 100.0, 32.0, true, ACCENT, where_));
    y += 170.0;
    items.push(text(
        x,
        y,
        19.0,
        false,
        MUTED,
        l.t("headset-update-connects-by-itself"),
    ));
}

/// Prostir's site: the PC part, and which desktops it runs on (kept there, so a new
/// one needs no new headset app).
pub const SITE: &str = "prostir.ishawyha.dev";

/// Before any PC is found: what Prostir needs and where to get the PC part.
fn build_welcome(l: &Texts, items: &mut Vec<Item>, x: f32, w: f32, mut y: f32) {
    items.push(text(
        x,
        y + 6.0,
        26.0,
        true,
        TEXT,
        l.t("headset-welcome-title"),
    ));
    y += 36.0;
    items.push(text(
        x,
        y,
        19.0,
        false,
        MUTED,
        &l.f("headset-welcome-pc-app", &[("site", SITE.into())]),
    ));
    y += 30.0;
    let steps: [(&str, &str, bool); 3] = [
        (l.t("headset-welcome-install"), SITE, true),
        (
            l.t("headset-welcome-start"),
            l.t("headset-welcome-start-note"),
            false,
        ),
        // USB needs developer mode and adb: not something a store install has.
        (
            l.t("headset-welcome-finds"),
            l.t(if cfg!(feature = "store") {
                "headset-welcome-finds-wifi"
            } else {
                "headset-welcome-finds-wifi-usb"
            }),
            false,
        ),
    ];
    for (n, (title, note, link)) in steps.into_iter().enumerate() {
        y += 16.0;
        let h = if link { 116.0 } else { 96.0 };
        items.push(Item::Box(rect(x, y, w, h), CARD));
        items.push(text(
            x + 22.0,
            y + 40.0,
            28.0,
            true,
            ACCENT,
            &format!("{}", n + 1),
        ));
        items.push(text(x + 64.0, y + 38.0, 23.0, true, TEXT, title));
        let (size, color, medium) = if link {
            (30.0, ACCENT, true)
        } else {
            (19.0, MUTED, false)
        };
        items.push(text(
            x + 64.0,
            y + if link { 88.0 } else { 72.0 },
            size,
            medium,
            color,
            note,
        ));
        y += h;
    }
}

/// The first-run page: how to reach the menu, move and line up monitors, and what
/// happens when the headset comes off.
fn build_intro(l: &Texts, items: &mut Vec<Item>, x: f32, w: f32) {
    let mut y = 160.0;
    items.push(text(x, y, 28.0, true, TEXT, l.t("headset-intro-title")));
    y += 34.0;
    let tips = [
        ("headset-intro-menu", "headset-intro-menu-text"),
        ("headset-intro-move", "headset-intro-move-text"),
        ("headset-intro-line-up", "headset-intro-line-up-text"),
        ("headset-intro-finger", "headset-intro-finger-text"),
        ("headset-intro-off", "headset-intro-off-text"),
    ];
    for (title, tip) in tips {
        y += 28.0;
        items.push(Item::Box(rect(x, y, w, 96.0), CARD));
        items.push(text(x + 24.0, y + 38.0, 23.0, true, TEXT, l.t(title)));
        items.push(text(x + 24.0, y + 74.0, 20.0, false, MUTED, l.t(tip)));
        y += 96.0;
    }
    y += 36.0;
    items.push(button(
        rect(x, y, 280.0, 56.0),
        l.t("headset-intro-done"),
        Style::Selected,
        Some(Action::IntroDone),
    ));
}

/// Everyday things in one place: profiles to switch to, and toggles as tiles.
fn build_quick(s: &UiState, items: &mut Vec<Item>, x: f32, w: f32, mut y: f32) {
    let l = &s.texts;
    let st = s.settings;
    let connected = s.host.is_some();
    items.push(text(
        x,
        y + 14.0,
        21.0,
        true,
        SECTION,
        l.t("headset-profiles"),
    ));
    y += 32.0;
    // The first three, the one in use among them (in place of the third where it is
    // further down the list), and the way to all of them.
    let cw = (w - 3.0 * 12.0) / 4.0;
    let mut first: Vec<usize> = (0..s.profiles.len().min(3)).collect();
    if let Some(a) = s
        .active_profile
        .filter(|a| *a >= 3 && *a < s.profiles.len())
    {
        first[2] = a;
    }
    for (k, &i) in first.iter().enumerate() {
        let r = rect(x + k as f32 * (cw + 12.0), y, cw, 72.0);
        let active = s.active_profile == Some(i);
        let style = match (connected, active) {
            (false, _) => Style::Disabled,
            (true, true) => Style::Selected,
            (true, false) => Style::Normal,
        };
        // The one in use too: pressed again, its monitors go back where it has them.
        let action = connected.then_some(Action::ApplyProfile(i));
        let mut b = name_button(r, &s.profiles[i], 19.0, style, action);
        if let Item::Button { key, .. } = &mut b {
            *key = Some(Action::ApplyProfile(i));
        }
        items.push(b);
    }
    if s.profiles.is_empty() {
        let none = l.t("headset-profiles-none-short");
        items.push(text_in(
            3.0 * (cw + 12.0) - 12.0,
            text(x, y + 44.0, 19.0, false, MUTED, none),
        ));
    }
    items.push(button(
        rect(x + 3.0 * (cw + 12.0), y, cw, 72.0),
        l.t("headset-profiles-all"),
        Style::Normal,
        Some(Action::Tab(Tab::Profiles)),
    ));
    y += 72.0 + 40.0;
    let on_off = |on: bool| {
        if on {
            l.t("headset-on")
        } else {
            l.t("headset-off")
        }
    };
    let tw = (w - 2.0 * 12.0) / 3.0;
    let th = 140.0;
    let full = s
        .limits
        .as_ref()
        .is_none_or(|l| s.windows.len() >= usize::from(l.windows_max));
    let tiles: [(&str, String, bool, Option<Action>); 9] = [
        (
            l.t("headset-quick-in-front"),
            l.t("headset-quick-in-front-state").to_owned(),
            false,
            Some(Action::Recenter),
        ),
        (
            l.t("headset-focus"),
            on_off(st.focus).to_owned(),
            st.focus,
            Some(Action::Focus(!st.focus)),
        ),
        (
            l.t("headset-cinema"),
            on_off(st.cinema).to_owned(),
            st.cinema,
            Some(Action::Cinema(!st.cinema)),
        ),
        (
            l.t("headset-keyboard-window"),
            on_off(st.keyboard_window).to_owned(),
            st.keyboard_window,
            s.keyboard_available
                .then_some(Action::KeyboardWindow(!st.keyboard_window)),
        ),
        (
            l.t("headset-pc-sound"),
            if s.audio_wanted {
                l.t("headset-sound-in-headset")
            } else {
                l.t("headset-sound-on-pc")
            }
            .to_owned(),
            s.audio_wanted,
            connected.then_some(Action::SetAudio(!s.audio_wanted)),
        ),
        (
            l.t("headset-microphone"),
            if s.mic_wanted {
                l.t("headset-quick-mic-headset")
            } else {
                l.t("headset-quick-mic-pc")
            }
            .to_owned(),
            s.mic_wanted,
            connected.then_some(Action::SetMic(!s.mic_wanted)),
        ),
        (
            l.t("headset-quick-detach"),
            if full {
                l.t("headset-quick-detach-full")
            } else {
                l.t("headset-quick-detach-state")
            }
            .to_owned(),
            false,
            (connected && !full).then_some(Action::DetachWindow),
        ),
        (
            l.t("headset-quick-window-here"),
            l.t("headset-quick-window-here-state").to_owned(),
            false,
            connected.then_some(Action::WindowHere),
        ),
        (
            l.t("headset-quick-screenshot"),
            l.t("headset-quick-screenshot-state").to_owned(),
            false,
            connected.then_some(Action::Screenshot),
        ),
    ];
    for (i, (title, state, on, action)) in tiles.into_iter().enumerate() {
        let r = rect(
            x + (i % 3) as f32 * (tw + 12.0),
            y + (i / 3) as f32 * (th + 12.0),
            tw,
            th,
        );
        tile(items, r, title, &state, on, action);
    }
}

/// Every profile, ten to a page, two to a row across the page, each with its name to
/// switch to it (the one in use highlighted), "Save here" to save the setup over it and
/// "×" to delete it (each asks again first); "New profile" saves the setup as one
/// more; with more than ten, the pages turn beside it. Under the list, how many there
/// may be and where they are named.
fn build_profiles(s: &UiState, items: &mut Vec<Item>, mut y: f32, wrap: Wrap<'_>) {
    let l = &s.texts;
    let (x, w) = (44.0, WIDTH as f32 - 88.0);
    let at = items.len();
    let connected = s.host.is_some();
    // Something to save: the PC's monitors.
    let can_save = connected && !s.monitors.is_empty();
    let full = s.profiles.len() >= crate::profiles::MAX_PROFILES;
    let pages = s.profiles.len().div_ceil(PROFILES_PER_PAGE).max(1);
    let page = usize::from(s.profile_page) % pages;
    let pager_room = if pages > 1 { PAGER_W + 20.0 } else { 0.0 };
    items.push(text_in(
        w - 330.0 - pager_room,
        text(x, y + 30.0, 21.0, true, SECTION, l.t("headset-profiles")),
    ));
    if pages > 1 {
        pager(
            items,
            l,
            (x + w - 320.0, y + 24.0),
            (page, pages),
            Action::ProfilePage,
        );
    }
    let new = Action::NewProfile;
    let mut b = button(
        rect(x + w - 300.0, y, 300.0, 48.0),
        l.t("headset-profile-new"),
        if can_save && !full {
            Style::Normal
        } else {
            Style::Disabled
        },
        (can_save && !full).then_some(new),
    );
    if let Item::Button { key, .. } = &mut b {
        *key = Some(new);
    }
    items.push(b);
    y += 70.0;
    if s.profiles.is_empty() {
        let none = l.t("headset-profiles-none");
        for (k, line) in wrap(none, 19.0, w).iter().enumerate() {
            items.push(text(
                x,
                y + 30.0 + k as f32 * 28.0,
                19.0,
                false,
                MUTED,
                line,
            ));
        }
    }
    let col_w = (w - 32.0) / 2.0;
    let on_page = s
        .profiles
        .len()
        .saturating_sub(page * PROFILES_PER_PAGE)
        .min(PROFILES_PER_PAGE);
    for (k, (i, name)) in s
        .profiles
        .iter()
        .enumerate()
        .skip(page * PROFILES_PER_PAGE)
        .take(PROFILES_PER_PAGE)
        .enumerate()
    {
        let cx = x + (k % 2) as f32 * (col_w + 32.0);
        let ry = y + (k / 2) as f32 * 62.0;
        let active = s.active_profile == Some(i);
        let (save_w, del_w) = (170.0, 52.0);
        let name_w = col_w - save_w - del_w - 20.0;
        let style = match (connected, active) {
            (false, _) => Style::Disabled,
            (true, true) => Style::Selected,
            (true, false) => Style::Normal,
        };
        let apply = Action::ApplyProfile(i);
        let mut b = name_button(
            rect(cx, ry, name_w, 52.0),
            name,
            19.0,
            style,
            connected.then_some(apply),
        );
        if let Item::Button { key, .. } = &mut b {
            *key = Some(apply);
        }
        items.push(b);
        let tools = rect(cx + name_w + 10.0, ry, save_w + del_w + 10.0, 52.0);
        if s.confirm_delete == Some(i) {
            items.push(button(
                tools,
                l.t("headset-profile-delete-confirm"),
                Style::Armed,
                Some(Action::DeleteProfile(i)),
            ));
            continue;
        }
        let save = Action::SaveProfile(i);
        let armed = s.confirm_save == Some(i);
        let mut b = button(
            rect(tools.left(), ry, save_w, 52.0),
            if armed {
                l.t("headset-profile-replace")
            } else {
                l.t("headset-profile-save-here")
            },
            match (can_save, armed) {
                (false, _) => Style::Disabled,
                (true, true) => Style::Armed,
                (true, false) => Style::Normal,
            },
            can_save.then_some(save),
        );
        if let Item::Button { key, .. } = &mut b {
            *key = Some(save);
        }
        items.push(b);
        items.push(button(
            rect(tools.right() - del_w, ry, del_w, 52.0),
            "×",
            Style::Danger,
            Some(Action::DeleteProfile(i)),
        ));
    }
    y += on_page.div_ceil(2) as f32 * 62.0;
    if s.profiles.is_empty() {
        y += 90.0;
    }
    if full {
        items.push(text(
            x,
            y + 10.0,
            18.0,
            false,
            MUTED,
            &l.f(
                "headset-profiles-at-most",
                &[("count", crate::profiles::MAX_PROFILES.into())],
            ),
        ));
        y += 34.0;
    }
    for (k, line) in wrap(l.t("headset-profiles-rename-hint"), 17.0, w)
        .iter()
        .enumerate()
    {
        items.push(text(
            x,
            y + 20.0 + k as f32 * 26.0,
            17.0,
            false,
            MUTED,
            line,
        ));
    }
    in_column(&mut items[at..], x, w);
}

/// Splits a text at words into lines: `wrap(text, size, room)` (see
/// [`Panel::wrapped`]), for the pages built without the fonts at hand.
type Wrap<'a> = &'a dyn Fn(&str, f32, f32) -> Vec<String>;

/// Settings: the parts listed on the left, the chosen one on the right.
fn build_settings(s: &UiState, section: Section, items: &mut Vec<Item>, top: f32, wrap: Wrap<'_>) {
    let l = &s.texts;
    let (nx, nw) = (44.0, 230.0);
    let sections = [
        (Section::Look, l.t("headset-section-look")),
        (Section::Controls, l.t("headset-section-controls")),
        (Section::Sound, l.t("headset-section-sound")),
        (Section::Language, l.t("headset-section-language")),
        (Section::Pc, l.t("headset-section-pc")),
        (Section::Paired, l.t("headset-section-paired")),
        (Section::Help, l.t("headset-section-help")),
    ];
    // "For development" only where the build has it.
    #[cfg(feature = "preview")]
    let dev = s.dev.is_some().then(|| {
        [
            (Section::Dev, l.t("headset-section-dev")),
            (Section::DevHands, l.t("headset-section-dev-hands")),
        ]
    });
    #[cfg(not(feature = "preview"))]
    let dev: Option<[(Section, &str); 0]> = None;
    for (i, (sec, label)) in sections
        .into_iter()
        .chain(dev.into_iter().flatten())
        .enumerate()
    {
        let r = rect(nx, top + i as f32 * 60.0, nw, 52.0);
        if sec == section {
            items.push(button(r, label, Style::TabOn, None));
        } else {
            items.push(button(
                r,
                label,
                Style::TabOff,
                Some(Action::Tab(Tab::Settings(sec))),
            ));
        }
    }
    // A thin line between the list and the content.
    items.push(Item::Box(rect(nx + nw + 20.0, top, 2.0, 640.0), DIVIDER));
    let (cx, cw) = (nx + nw + 50.0, WIDTH as f32 - (nx + nw + 50.0) - 44.0);
    let ctop = top + 12.0;
    let at = items.len();
    settings_page(s, section, items, cx, cw, ctop, wrap);
    in_column(&mut items[at..], cx, cw);
}

/// The chosen part of Settings, in the column from `cx`, `cw` wide.
fn settings_page(
    s: &UiState,
    section: Section,
    items: &mut Vec<Item>,
    cx: f32,
    cw: f32,
    ctop: f32,
    wrap: Wrap<'_>,
) {
    let l = &s.texts;
    match section {
        Section::Look => {
            let col = cw.min(640.0);
            build_look(s, items, cx, col, cx, col, ctop);
        }
        Section::Sound => build_sound(s, items, cx, cw.min(620.0), ctop - 12.0),
        Section::Language => {
            let w = cw.min(620.0);
            let mut y = ctop;
            let chosen = s.settings.language;
            let choice = |label, language: Language| {
                (label, Action::Language(language), chosen == language, true)
            };
            segmented(
                items,
                cx,
                w,
                &mut y,
                l.t("headset-language-title"),
                vec![
                    choice(l.t("headset-language-like-pc"), Language::LikePc),
                    choice(l.t("headset-language-like-system"), Language::LikeSystem),
                ],
            );
            // Every language there is a file for, by the name it calls itself, three
            // to a row, three rows at most: with more, eight at a time and "More…" to
            // the next ones.
            let all = &s.languages;
            let (shown, more) = if all.len() <= 9 {
                (&all[..], None)
            } else {
                let pages = all.len().div_ceil(8);
                let page = usize::from(s.language_page) % pages;
                let next = u8::try_from((page + 1) % pages).unwrap_or(0);
                let end = (page * 8 + 8).min(all.len());
                (&all[page * 8..end], Some(next))
            };
            let mut options: Vec<_> = shown
                .iter()
                .map(|k| choice(k.name.as_str(), Language::Fixed(k.lang)))
                .collect();
            if let Some(next) = more {
                options.push((
                    l.t("headset-language-more"),
                    Action::LanguagePage(next),
                    false,
                    true,
                ));
            }
            for row in options.chunks(3) {
                let options = row.to_vec();
                // The buttons of a shorter last row as wide as those of a full one.
                let k = options.len() as f32;
                let width = k * (w - 20.0) / 3.0 + 10.0 * (k - 1.0);
                segmented(items, cx, width, &mut y, "", options);
            }
            // The clock and date on the palm menu, each choice shown as it looks.
            let st = s.settings;
            let example = Moment::EXAMPLE;
            let clocks = [false, true].map(|twelve| l.clock(twelve, &example));
            segmented(
                items,
                cx,
                w,
                &mut y,
                l.t("headset-time"),
                vec![
                    (
                        clocks[0].as_str(),
                        Action::Clock12h(false),
                        !st.clock_12h,
                        true,
                    ),
                    (
                        clocks[1].as_str(),
                        Action::Clock12h(true),
                        st.clock_12h,
                        true,
                    ),
                ],
            );
            use crate::settings::DateStyle;
            let styles = [DateStyle::Ukrainian, DateStyle::English, DateStyle::Numbers];
            let dates = styles.map(|style| l.date(style, &example));
            let mut options = vec![(
                l.t("headset-date-like-menu"),
                Action::DateStyle(DateStyle::LikeMenu),
                st.date_style == DateStyle::LikeMenu,
                true,
            )];
            options.extend(styles.iter().zip(&dates).map(|(&style, label)| {
                (
                    label.as_str(),
                    Action::DateStyle(style),
                    st.date_style == style,
                    true,
                )
            }));
            segmented(items, cx, w, &mut y, l.t("headset-date"), options);
        }
        Section::Pc => {
            let w = cw.min(700.0);
            let mut y = build_pc(s, items, cx, w, ctop);
            // Two switches side by side.
            let half = (w - 16.0) / 2.0;
            let mut y2 = y;
            let on = s.settings.notifications;
            segmented(
                items,
                cx,
                half,
                &mut y,
                l.t("headset-pc-notifications"),
                vec![
                    (l.t("headset-off"), Action::Notifications(false), !on, true),
                    (l.t("headset-on"), Action::Notifications(true), on, true),
                ],
            );
            let on = s.settings.no_limits;
            segmented(
                items,
                cx + half + 16.0,
                half,
                &mut y2,
                l.t("headset-no-limits"),
                vec![
                    (l.t("headset-off"), Action::NoLimits(false), !on, true),
                    (l.t("headset-on"), Action::NoLimits(true), on, true),
                ],
            );
            // What it costs, under its own switch.
            for (k, line) in wrap(l.t("headset-no-limits-note"), 17.0, half)
                .iter()
                .enumerate()
            {
                items.push(text(
                    cx + half + 16.0,
                    y2 - 18.0 + k as f32 * 23.0,
                    17.0,
                    false,
                    MUTED,
                    line,
                ));
            }
        }
        Section::Paired => paired_pcs(s, items, cx, cw.min(700.0), ctop + 10.0),
        Section::Controls => build_controls(s, items, cx, cw.min(640.0), ctop),
        #[cfg(feature = "preview")]
        Section::Dev => {
            if let Some(dev) = s.dev {
                build_dev(s, dev, items, cx, cw.min(700.0), ctop);
            }
        }
        #[cfg(feature = "preview")]
        Section::DevHands => {
            if let Some(dev) = s.dev {
                build_dev_hands(s, dev.hands, items, cx, cw.min(700.0), ctop, wrap);
            }
        }
        Section::Help => {
            hints(l, items, cx, ctop + 10.0);
            items.push(button(
                rect(cx, ctop + 170.0, 300.0, 50.0),
                l.t("headset-help-show-tips"),
                Style::Normal,
                Some(Action::ShowTips),
            ));
            items.push(text(
                cx,
                ctop + 270.0,
                19.0,
                false,
                MUTED,
                &format!("Prostir {} · {SITE}", env!("CARGO_PKG_VERSION")),
            ));
        }
    }
}

/// Hands, the mouse, the menu's size and which hand does what.
fn build_controls(s: &UiState, items: &mut Vec<Item>, x: f32, w: f32, mut y: f32) {
    let l = &s.texts;
    let st = s.settings;
    let (lx, lw) = (x, w);
    // Without tracked hands there is nothing to choose for them.
    if s.hands_available {
        segmented(
            items,
            lx,
            lw,
            &mut y,
            l.t("headset-hands"),
            vec![
                (
                    l.t("headset-hide"),
                    Action::Hands(HandMode::Hidden),
                    st.hands == HandMode::Hidden,
                    true,
                ),
                (
                    l.t("headset-show"),
                    Action::Hands(HandMode::Visible),
                    st.hands == HandMode::Visible,
                    true,
                ),
                (
                    l.t("headset-hands-use"),
                    Action::Hands(HandMode::Control),
                    st.hands == HandMode::Control,
                    true,
                ),
            ],
        );
    }
    let on_off = |on: bool, act: fn(bool) -> Action, enabled: bool| {
        vec![
            (l.t("headset-off"), act(false), !on, enabled),
            (l.t("headset-on"), act(true), on, enabled),
        ]
    };
    segmented(
        items,
        lx,
        lw,
        &mut y,
        l.t("headset-gaze-mouse"),
        on_off(st.gaze_mouse, Action::GazeMouse, s.can_move_mouse),
    );
    items.push(text(
        lx,
        y - 18.0,
        18.0,
        false,
        MUTED,
        if s.can_move_mouse || s.host.is_none() {
            l.t("headset-gaze-mouse-note")
        } else {
            l.t("headset-gaze-mouse-unavailable")
        },
    ));
    y += 22.0;
    segmented(
        items,
        lx,
        lw,
        &mut y,
        l.t("headset-menu-size"),
        vec![
            (
                l.t("headset-menu-size-normal"),
                Action::LargeMenu(false),
                !st.large_menu,
                true,
            ),
            (
                l.t("headset-menu-size-large"),
                Action::LargeMenu(true),
                st.large_menu,
                true,
            ),
        ],
    );
    // The palm menu needs tracked hands.
    if s.hands_available {
        segmented(
            items,
            lx,
            lw,
            &mut y,
            l.t("headset-palm-menu"),
            vec![
                (
                    l.t("headset-palm-menu-left"),
                    Action::LeftHanded(false),
                    !st.left_handed,
                    true,
                ),
                (
                    l.t("headset-palm-menu-right"),
                    Action::LeftHanded(true),
                    st.left_handed,
                    true,
                ),
            ],
        );
    }
    // The rates the runtime offers, by the rule; none to choose from: hidden.
    if let Some((usual, saver)) = s.display_rates {
        let usual_text = l.f("headset-display-rate-normal", &[("hz", usual.into())]);
        let saver_text = l.f("headset-display-rate-saver", &[("hz", saver.into())]);
        segmented(
            items,
            lx,
            lw,
            &mut y,
            l.t("headset-display-rate"),
            vec![
                (
                    usual_text.as_str(),
                    Action::BatterySaver(false),
                    !st.battery_saver,
                    true,
                ),
                (
                    saver_text.as_str(),
                    Action::BatterySaver(true),
                    st.battery_saver,
                    true,
                ),
            ],
        );
        // What the display shows now, when that is not what was chosen (the system
        // changed it); else why the slower rate loses nothing.
        let chosen = if st.battery_saver { saver } else { usual };
        let note = match s.display_rate_now {
            Some(now) if now != chosen => l.f("headset-display-rate-now", &[("hz", now.into())]),
            _ => l.f("headset-display-rate-note", &[("hz", saver.into())]),
        };
        items.push(text(lx, y - 18.0, 18.0, false, MUTED, &note));
        y += 22.0;
    }
    segmented(
        items,
        lx,
        lw,
        &mut y,
        l.t("headset-menu-button"),
        vec![
            (
                l.t("headset-show"),
                Action::MenuButton(true),
                st.menu_button,
                true,
            ),
            (
                l.t("headset-hide"),
                Action::MenuButton(false),
                !st.menu_button,
                true,
            ),
        ],
    );
}

/// The PCs this headset is paired with, each with "Forget" (pressed twice).
fn paired_pcs(s: &UiState, items: &mut Vec<Item>, x: f32, w: f32, mut y: f32) {
    let l = &s.texts;
    items.push(text(x, y, 21.0, true, SECTION, l.t("headset-paired-pcs")));
    y += 14.0;
    if s.paired.is_empty() {
        items.push(text(
            x,
            y + 26.0,
            19.0,
            false,
            MUTED,
            l.t("headset-paired-none"),
        ));
        return;
    }
    // Eight fit; with more, seven and how many others.
    let shown = if s.paired.len() > 8 {
        7
    } else {
        s.paired.len()
    };
    for (i, name) in s.paired.iter().take(shown).enumerate() {
        items.push(Item::Box(rect(x, y, w, 56.0), BOX_SOFT));
        // Long names are cut, not run under the button.
        let mut label: String = name.chars().take(32).collect();
        if name.chars().count() > 32 {
            label.push('…');
        }
        items.push(text(x + 18.0, y + 36.0, 20.0, true, TEXT, &label));
        let armed = s.confirm_forget == Some(i);
        items.push(button(
            rect(x + w - 200.0, y + 6.0, 192.0, 44.0),
            if armed {
                l.t("headset-paired-forget-confirm")
            } else {
                l.t("headset-paired-forget")
            },
            if armed { Style::Armed } else { Style::Normal },
            Some(Action::ForgetPc(i)),
        ));
        y += 62.0;
    }
    if s.paired.len() > shown {
        items.push(text(
            x,
            y + 20.0,
            18.0,
            false,
            MUTED,
            &l.f(
                "headset-paired-more",
                &[("count", (s.paired.len() - shown).into())],
            ),
        ));
    }
}

/// How the PC encodes: quality, codec, graphics card or CPU, text preset.
fn build_pc(s: &UiState, items: &mut Vec<Item>, x: f32, w: f32, mut y: f32) -> f32 {
    let l = &s.texts;
    let Some(pc) = &s.pc else {
        items.push(text(
            x,
            y + 20.0,
            21.0,
            false,
            MUTED,
            l.t("headset-pc-not-connected"),
        ));
        return y + 70.0;
    };
    let wanted = pc.wanted;
    let can = |codec: Codec, gpu: bool| pc.choices.contains(&(codec, gpu));
    let any_gpu = pc.choices.iter().any(|(_, gpu)| *gpu);
    let set = |change: EncodingChange| Action::SetEncoding(change);
    let none = EncodingChange::default();
    segmented(
        items,
        x,
        w,
        &mut y,
        l.t("headset-pc-quality"),
        [
            (15, l.t("headset-pc-quality-economy")),
            (30, l.t("headset-pc-quality-normal")),
            (50, l.t("headset-pc-quality-high")),
        ]
        .into_iter()
        .map(|(q, label)| {
            let change = EncodingChange {
                bitrate: Some(q),
                ..none
            };
            (label, set(change), wanted.bitrate == q, true)
        })
        .collect(),
    );
    let gpu = !wanted.software;
    segmented(
        items,
        x,
        w,
        &mut y,
        l.t("headset-pc-encoding-on"),
        vec![
            (
                l.t("headset-pc-gpu"),
                set(EncodingChange {
                    software: Some(false),
                    ..none
                }),
                gpu,
                any_gpu,
            ),
            (
                l.t("headset-pc-cpu"),
                set(EncodingChange {
                    software: Some(true),
                    codec: Some(Codec::H264),
                    ..none
                }),
                !gpu,
                can(Codec::H264, false),
            ),
        ],
    );
    segmented(
        items,
        x,
        w,
        &mut y,
        l.t("headset-pc-codec"),
        vec![
            (
                "HEVC",
                set(EncodingChange {
                    codec: Some(Codec::H265),
                    ..none
                }),
                wanted.codec == Some(Codec::H265),
                gpu && can(Codec::H265, true),
            ),
            (
                "H.264",
                set(EncodingChange {
                    codec: Some(Codec::H264),
                    ..none
                }),
                wanted.codec == Some(Codec::H264),
                can(Codec::H264, true) || can(Codec::H264, false),
            ),
        ],
    );
    items.push(text(
        x,
        y - 18.0,
        18.0,
        false,
        MUTED,
        l.t("headset-pc-codec-note"),
    ));
    y += 22.0;
    segmented(
        items,
        x,
        w,
        &mut y,
        l.t("headset-pc-sharp"),
        vec![
            (
                l.t("headset-off"),
                set(EncodingChange {
                    sharp: Some(false),
                    ..none
                }),
                !wanted.sharp,
                gpu,
            ),
            (
                l.t("headset-on"),
                set(EncodingChange {
                    sharp: Some(true),
                    ..none
                }),
                wanted.sharp,
                gpu,
            ),
        ],
    );
    y
}

/// "Hands (trial)" (the preview build): monitors touched and clicked and how a hand
/// takes one, how the hands and the effects look, the input recorded, `feel.txt`.
#[cfg(feature = "preview")]
fn build_dev_hands(
    s: &UiState,
    v: DevHands,
    items: &mut Vec<Item>,
    x: f32,
    w: f32,
    y: f32,
    wrap: Wrap<'_>,
) {
    let l = &s.texts;
    let t = v.trial;
    let page = usize::from(v.page) % DEV_HANDS_PAGES;
    // Two pages: it does not fit in one.
    pager(
        items,
        l,
        (x + w, y - 7.0),
        (page, DEV_HANDS_PAGES),
        Action::DevHandsPage,
    );
    if page == 0 {
        dev_hands_monitors(s, t, items, x, w, y, wrap);
    } else {
        dev_hands_look(s, v, items, x, w, y, wrap);
    }
}

/// "Hands (trial)", its first page: monitors touched and clicked, how a hand takes
/// one and how it moves in the hand.
#[cfg(feature = "preview")]
fn dev_hands_monitors(
    s: &UiState,
    t: crate::interaction::trial::Trial,
    items: &mut Vec<Item>,
    x: f32,
    w: f32,
    mut y: f32,
    wrap: Wrap<'_>,
) {
    use crate::interaction::Take;
    use crate::interaction::trial::Movement;
    let l = &s.texts;
    beside_pager(items, x, w, &mut y, l.t("headset-dev-monitors"));
    segmented(
        items,
        x,
        w,
        &mut y,
        "",
        vec![
            (
                l.t("headset-off"),
                Action::DevMonitors(false),
                !t.monitors,
                true,
            ),
            (
                l.t("headset-dev-monitors-on"),
                Action::DevMonitors(true),
                t.monitors,
                true,
            ),
        ],
    );
    let note = wrap(l.t("headset-dev-monitors-note"), 16.0, w);
    for (k, line) in note.iter().enumerate() {
        items.push(text(
            x,
            y - 20.0 + k as f32 * 21.0,
            16.0,
            false,
            MUTED,
            line,
        ));
    }
    y += note.len() as f32 * 21.0 + 6.0;
    let take = |label, take: Take| (label, Action::DevTake(take), t.take == take, t.monitors);
    segmented(
        items,
        x,
        w,
        &mut y,
        l.t("headset-dev-take"),
        vec![
            take(l.t("headset-dev-take-fist"), Take::Fist),
            take(l.t("headset-dev-take-middle"), Take::Middle),
            take(l.t("headset-dev-take-hold"), Take::Hold),
        ],
    );
    let powers: Vec<String> = Movement::ALL
        .iter()
        .map(|m| match m {
            Movement::AsNow => l.t("headset-dev-move-as-now").to_owned(),
            Movement::Sphere(p) => l.f("headset-dev-move-sphere", &[("power", (*p).into())]),
        })
        .collect();
    segmented_rows(
        items,
        x,
        w,
        &mut y,
        l.t("headset-dev-move"),
        &Movement::ALL
            .into_iter()
            .zip(&powers)
            .map(|(m, label)| {
                (
                    label.as_str(),
                    Action::DevMovement(m),
                    t.movement == m,
                    true,
                )
            })
            .collect::<Vec<_>>(),
        2,
    );
}

/// "Hands (trial)", its second page: how the hands and the effects look, the input
/// recorded, `feel.txt`.
#[cfg(feature = "preview")]
fn dev_hands_look(
    s: &UiState,
    v: DevHands,
    items: &mut Vec<Item>,
    x: f32,
    w: f32,
    mut y: f32,
    wrap: Wrap<'_>,
) {
    use crate::interaction::trial::{FxSet, HandLook};
    let l = &s.texts;
    let t = v.trial;
    let percents: Vec<String> = HandLook::ALL
        .iter()
        .map(|look| match look {
            HandLook::Percent(p) => l.f("headset-dev-hand-percent", &[("percent", (*p).into())]),
            HandLook::Solid => l.t("headset-dev-hand-standard").to_owned(),
            HandLook::Tips => l.t("headset-dev-hand-tips").to_owned(),
        })
        .collect();
    beside_pager(items, x, w, &mut y, l.t("headset-dev-hand-look"));
    segmented_rows(
        items,
        x,
        w,
        &mut y,
        "",
        &HandLook::ALL
            .into_iter()
            .zip(&percents)
            .map(|(look, label)| {
                (
                    label.as_str(),
                    Action::DevHandLook(look),
                    t.look == look,
                    true,
                )
            })
            .collect::<Vec<_>>(),
        3,
    );
    let models = |label, own: bool| (label, Action::DevOwnModels(own), t.own_models == own, true);
    segmented(
        items,
        x,
        w,
        &mut y,
        l.t("headset-dev-models"),
        vec![
            models(l.t("headset-dev-models-runtime"), false),
            models(l.t("headset-dev-models-own"), true),
        ],
    );
    let fx = |fx: FxSet| {
        let label = l.t(match fx {
            FxSet::Thin => "headset-dev-fx-thin",
            FxSet::Standard => "headset-dev-fx-standard",
            FxSet::Bold => "headset-dev-fx-bold",
        });
        (label, Action::DevFx(fx), t.fx == fx, true)
    };
    segmented(
        items,
        x,
        w,
        &mut y,
        l.t("headset-dev-fx"),
        FxSet::ALL.into_iter().map(fx).collect(),
    );
    // The recording of the input and `feel.txt`, side by side.
    let half = (w - 16.0) / 2.0;
    let recording = v
        .recording
        .map(|left| l.f("headset-dev-recording", &[("seconds", left.into())]));
    items.push(button(
        rect(x, y - 10.0, half, 48.0),
        recording
            .as_deref()
            .unwrap_or_else(|| l.t("headset-dev-record")),
        if recording.is_some() {
            Style::Disabled
        } else {
            Style::Normal
        },
        recording.is_none().then_some(Action::DevRecord),
    ));
    items.push(button(
        rect(x + half + 16.0, y - 10.0, half, 48.0),
        l.t("headset-dev-read-feel"),
        Style::Normal,
        Some(Action::DevReadFeel),
    ));
    let said = match v.feel {
        Some((false, _, _)) => Some(l.t("headset-dev-feel-none").to_owned()),
        Some((true, changed, skipped)) => Some(l.f(
            "headset-dev-feel-read",
            &[("changed", changed.into()), ("skipped", skipped.into())],
        )),
        None => None,
    };
    if let Some(said) = said {
        for (k, line) in wrap(&said, 16.0, half).iter().enumerate() {
            items.push(text(
                x + half + 16.0,
                y + 60.0 + k as f32 * 21.0,
                16.0,
                false,
                MUTED,
                line,
            ));
        }
    }
}

/// "For development" (the preview build): how large the monitors are made and "Reset",
/// the layers' filters, the numbers next to the monitor looked at, and the PC's
/// settings that change how text looks, side by side.
#[cfg(feature = "preview")]
fn build_dev(s: &UiState, v: DevView, items: &mut Vec<Item>, x: f32, w: f32, mut y: f32) {
    let l = &s.texts;
    let dev = v.dev;
    let (half, gap) = ((w - 16.0) / 2.0, 16.0);
    let size = |label, size: MonitorSize, known: bool| {
        (label, Action::DevSize(size), dev.size == size, known)
    };
    let top_of_size = y;
    segmented(
        items,
        x,
        w,
        &mut y,
        l.t("headset-dev-size"),
        vec![
            size(
                l.t("headset-dev-size-standard"),
                MonitorSize::Standard,
                true,
            ),
            size(l.t("headset-dev-size-one"), MonitorSize::OneToOne, v.known),
            size(l.t("headset-dev-size-main"), MonitorSize::MainOnly, v.known),
            size(l.t("headset-dev-size-85"), MonitorSize::Scale85, v.known),
        ],
    );
    // "Reset" of the size, small on the right of its title.
    let reset_w = 220.0;
    let mut reset = button(
        rect(x + w - reset_w, top_of_size - 26.0, reset_w, 36.0),
        l.t("headset-dev-reset"),
        if v.can_reset {
            Style::Normal
        } else {
            Style::Disabled
        },
        v.can_reset.then_some(Action::DevSizeReset),
    );
    if let Item::Button { size, .. } = &mut reset {
        *size = 16.0;
    }
    items.push(reset);
    if !v.known {
        items.push(text(
            x,
            y - 24.0,
            17.0,
            false,
            MUTED,
            l.t("headset-dev-unknown"),
        ));
        y += 16.0;
    }
    let filter = |title, now: Filter, make: fn(Filter) -> Action| {
        let option = |label, f: Filter| (label, make(f), now == f, true);
        (
            title,
            vec![
                option(l.t("headset-dev-auto"), Filter::Auto),
                option(l.t("headset-on"), Filter::On),
                option(l.t("headset-off"), Filter::Off),
            ],
        )
    };
    let (title, options) = filter(
        l.t("headset-dev-super-sampling"),
        dev.super_sampling,
        Action::DevSuperSampling,
    );
    segmented(items, x, w, &mut y, title, options);
    let (title, options) = filter(
        l.t("headset-dev-sharpening"),
        dev.sharpening,
        Action::DevSharpening,
    );
    segmented(items, x, w, &mut y, title, options);
    // The numbers, and on their right the line of Auto's scale: headset pixels a
    // logical pixel takes at least.
    let top = y;
    let on = dev.metrics;
    segmented(
        items,
        x,
        half,
        &mut y,
        l.t("headset-dev-metrics"),
        vec![
            (l.t("headset-off"), Action::DevMetrics(false), !on, true),
            (l.t("headset-on"), Action::DevMetrics(true), on, true),
        ],
    );
    let lines = crate::autoscale::LINES.map(|line| {
        let label = l.t(match line {
            85 => "headset-dev-line-85",
            90 => "headset-dev-line-90",
            _ => "headset-dev-line-100",
        });
        (
            label,
            Action::DevAutoLine(line),
            v.auto_line == line,
            v.known,
        )
    });
    let mut right = top;
    segmented(
        items,
        x + half + gap,
        half,
        &mut right,
        l.t("headset-dev-auto-line"),
        lines.to_vec(),
    );
    // The PC's settings that change how text looks, as on its own page.
    let Some(pc) = &s.pc else {
        items.push(text(
            x,
            y + 10.0,
            19.0,
            false,
            MUTED,
            l.t("headset-pc-not-connected"),
        ));
        return;
    };
    let wanted = pc.wanted;
    let can = |codec: Codec, gpu: bool| pc.choices.contains(&(codec, gpu));
    let gpu = !wanted.software;
    let none = EncodingChange::default();
    let set = Action::SetEncoding;
    const RATES: [u16; 3] = [33, 60, 100];
    let rates: Vec<String> = RATES
        .iter()
        .map(|&q| l.f("headset-dev-mbit", &[("rate", q.into())]))
        .collect();
    segmented(
        items,
        x,
        w,
        &mut y,
        l.t("headset-pc-quality"),
        RATES
            .into_iter()
            .zip(&rates)
            .map(|(q, label)| {
                let change = EncodingChange {
                    bitrate: Some(q),
                    ..none
                };
                (label.as_str(), set(change), wanted.bitrate == q, true)
            })
            .collect(),
    );
    let mut y2 = y;
    segmented(
        items,
        x,
        half,
        &mut y,
        l.t("headset-pc-codec"),
        vec![
            (
                "HEVC",
                set(EncodingChange {
                    codec: Some(Codec::H265),
                    ..none
                }),
                wanted.codec == Some(Codec::H265),
                gpu && can(Codec::H265, true),
            ),
            (
                "H.264",
                set(EncodingChange {
                    codec: Some(Codec::H264),
                    ..none
                }),
                wanted.codec == Some(Codec::H264),
                can(Codec::H264, true) || can(Codec::H264, false),
            ),
        ],
    );
    segmented(
        items,
        x + half + gap,
        half,
        &mut y2,
        l.t("headset-pc-sharp"),
        vec![
            (
                l.t("headset-off"),
                set(EncodingChange {
                    sharp: Some(false),
                    ..none
                }),
                !wanted.sharp,
                gpu,
            ),
            (
                l.t("headset-on"),
                set(EncodingChange {
                    sharp: Some(true),
                    ..none
                }),
                wanted.sharp,
                gpu,
            ),
        ],
    );
}

/// PC sound and headset microphone.
fn build_sound(s: &UiState, items: &mut Vec<Item>, lx: f32, lw: f32, mut y: f32) {
    let l = &s.texts;
    // The current state is the highlighted option, not a button label to decode.
    y += 18.0;
    segmented(
        items,
        lx,
        lw,
        &mut y,
        l.t("headset-sound-plays"),
        vec![
            (
                l.t("headset-sound-in-headset"),
                Action::SetAudio(true),
                s.audio_wanted,
                true,
            ),
            (
                l.t("headset-sound-on-pc"),
                Action::SetAudio(false),
                !s.audio_wanted,
                true,
            ),
        ],
    );
    segmented(
        items,
        lx,
        lw,
        &mut y,
        l.t("headset-sound-apps-hear"),
        vec![
            (
                l.t("headset-sound-mic-headset"),
                Action::SetMic(true),
                s.mic_wanted,
                true,
            ),
            (
                l.t("headset-sound-mic-pc"),
                Action::SetMic(false),
                !s.mic_wanted,
                true,
            ),
        ],
    );
    y -= 24.0;
    if s.mic_denied {
        for line in [
            l.t("headset-sound-mic-denied-1"),
            l.t("headset-sound-mic-denied-2"),
        ] {
            items.push(text(lx, y, 19.0, false, DANGER, line));
            y += 30.0;
        }
        items.push(button(
            rect(lx, y - 8.0, 260.0, 48.0),
            l.t("headset-sound-ask-again"),
            Style::Normal,
            Some(Action::AskMic),
        ));
        y += 52.0;
    }
    y += 24.0;
    segmented(
        items,
        lx,
        lw,
        &mut y,
        l.t("headset-sound-from-screen"),
        vec![
            (
                l.t("headset-off"),
                Action::SoundFromScreen(false),
                !s.settings.sound_from_screen,
                true,
            ),
            (
                l.t("headset-on"),
                Action::SoundFromScreen(true),
                s.settings.sound_from_screen,
                true,
            ),
        ],
    );
    items.push(text(
        lx,
        y - 18.0,
        18.0,
        false,
        MUTED,
        l.t("headset-sound-from-screen-note"),
    ));
    y += 30.0;
    for line in [
        l.t("headset-sound-about-1"),
        l.t("headset-sound-about-2"),
        l.t("headset-sound-about-3"),
        l.t("headset-sound-about-4"),
    ] {
        items.push(text(lx, y, 19.0, false, MUTED, line));
        y += 30.0;
    }
}

#[cfg(test)]
mod tests;
