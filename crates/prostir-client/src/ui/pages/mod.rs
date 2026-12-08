//! The pages of the menu: the page that is shown (`build_page`) with the header, the tabs and the
//! error line around it (`build_body`). Each page is in a file of its own.

use crate::ui::action::{Action, Tab};
use crate::ui::colors::{BOX_SOFT, DANGER, GOOD, MUTED, RULE, TEXT, WAIT};
use crate::ui::draw::item::{Item, Style};
use crate::ui::draw::shapes::{button, in_column, rect, text};
use crate::ui::pages::connect::{build_intro, build_pair_offer, build_update, build_welcome};
use crate::ui::pages::monitor_options::build_monitor_options;
use crate::ui::pages::monitors::monitor_list;
use crate::ui::pages::profiles::build_profiles;
use crate::ui::pages::quick::build_quick;
use crate::ui::pages::settings::build_settings;
use crate::ui::panel::Panel;
use crate::ui::state::UiState;
use crate::ui::{HEIGHT, WIDTH};

mod connect;
mod controls;
#[cfg(feature = "preview")]
mod dev;
mod look;
mod monitor_options;
mod monitors;
mod pc;
mod profiles;
mod quick;
mod settings;
mod sound;

pub use connect::SITE;

impl Panel {
    pub(super) fn build_page(&mut self, s: &UiState) -> Vec<Item> {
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
        // With a PC of another version there is no session, but its PC is still the
        // one the search goes back to: it can be left too.
        let change = s.host.is_some() || s.update.is_some();
        let change_w = if change { 190.0 } else { 0.0 };
        let sx = w - 120.0 - change_w - sw;
        items.push(Item::Dot {
            x: sx - 16.0,
            y: 59.0,
            r: 6.0,
            color: light,
        });
        items.push(text(sx, 66.0, 21.0, false, MUTED, &status));
        if change {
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
        // Another version: which side to update, and under it the PCs found so far,
        // as with no PC yet (another one can be picked meanwhile).
        if let Some((pc_newer, pc_app)) = &s.update {
            let y = build_update(l, items, lx, whole, *pc_newer, pc_app, s.update_from);
            in_column(&mut items[at..], lx, whole);
            let below = items.len();
            // As many PCs as fit under the page's texts, with a blocked one's lines.
            self.build_connection(s, items, (lx, lw), y, 3);
            in_column(&mut items[below..], lx, lw);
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
            self.build_connection(s, items, (rx, rw), 150.0, 5);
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
}

/// Splits a text at words into lines: `wrap(text, size, room)` (see
/// [`Panel::wrapped`]), for the pages built without the fonts at hand.
type Wrap<'a> = &'a dyn Fn(&str, f32, f32) -> Vec<String>;
