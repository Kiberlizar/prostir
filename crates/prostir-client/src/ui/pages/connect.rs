//! The pages before the tabs: pairing with a PC, connecting, the offer to pair, a PC of another version,
//! the welcome and the first tips.

use crate::lang::Texts;
use crate::platform::store::UpdateHint;
use crate::ui::action::Action;
use crate::ui::colors::{ACCENT, CARD, DANGER, FIELD, MUTED, TEXT};
use crate::ui::draw::item::{Item, Style};
use crate::ui::draw::shapes::{button, rect, text};
use crate::ui::panel::Panel;
use crate::ui::state::{OfferWhy, PairingView, UiState};

/// How many of the PCs found the page with no PC yet lists, in its right column.
pub(super) const FOUND_ON_WELCOME: usize = 5;

/// How many of the PCs found the page of another version lists, under its texts in
/// the left column. Those texts end low on the page, and under them come the list's
/// heading, the PCs (60 px each), a blocked PC's three lines and Type IP, all above
/// the error line: three PCs fit, a fourth would push Type IP into the error line.
/// The state `update-found` of `ui::tests::overflow` checks it in every language.
pub(super) const FOUND_UNDER_UPDATE: usize = 3;

impl Panel {
    /// The code to type on the PC, or a keypad for the PC's code.
    pub(super) fn build_pairing(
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
        // Another headset pairs with the PC: this one dials again by itself.
        if p.busy {
            items.push(text(lx, y, 20.0, false, TEXT, l.t("headset-pairing-busy")));
            return y + 34.0;
        }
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

    /// PCs found on the network (`most` of them) and a keypad for typing an address.
    pub(super) fn build_connection(
        &self,
        s: &UiState,
        items: &mut Vec<Item>,
        (lx, lw): (f32, f32),
        mut y: f32,
        most: usize,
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
            for (i, (name, addr)) in s.found.iter().enumerate().take(most) {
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

/// A PC to pair with (a new one, or one that forgot this headset): pair only if the
/// user says so.
pub(super) fn build_pair_offer(
    l: &Texts,
    items: &mut Vec<Item>,
    x: f32,
    w: f32,
    host: &str,
    why: OfferWhy,
) {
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
/// where this build of the headset app is updated). Where the page goes on.
pub(super) fn build_update(
    l: &Texts,
    items: &mut Vec<Item>,
    x: f32,
    w: f32,
    pc_newer: bool,
    pc_app: &str,
    headset: UpdateHint,
) -> f32 {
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
    y + 10.0
}

/// Prostir's site: the PC part, and which desktops it runs on (kept there, so a new
/// one needs no new headset app).
pub const SITE: &str = "prostir.ishawyha.dev";

/// Before any PC is found: what Prostir needs and where to get the PC part.
pub(super) fn build_welcome(l: &Texts, items: &mut Vec<Item>, x: f32, w: f32, mut y: f32) {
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
pub(super) fn build_intro(l: &Texts, items: &mut Vec<Item>, x: f32, w: f32) {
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
