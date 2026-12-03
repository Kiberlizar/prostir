//! The round menu of the wrist: six sectors, the time, the date and the battery.

use crate::ui::action::Action;
use crate::ui::colors::{DANGER, MUTED, PILL, WHITE};
use crate::ui::draw::item::{Item, Style};
use crate::ui::draw::shapes::{text, text_in};
use crate::ui::panel::Panel;
use crate::ui::state::UiState;
use crate::ui::{WRIST_HEIGHT, WRIST_WIDTH};

impl Panel {
    /// The palm menu: a round menu of what is needed without opening the main one.
    /// Six sectors around a round button in the middle (clock, date, battery).
    pub(in crate::ui) fn build_wrist(&mut self, s: &UiState) -> Vec<Item> {
        use std::f32::consts::TAU;
        let l = &s.texts;
        let st = s.settings;
        let (w, h) = (WRIST_WIDTH as f32, WRIST_HEIGHT as f32);
        let (cx, cy) = (w / 2.0, h / 2.0);
        let outer = w / 2.0 - 4.0;
        let mut items = vec![Item::Dot {
            x: cx,
            y: cy,
            r: outer,
            color: PILL,
        }];
        let sectors = [
            (l.t("headset-wrist-in-front"), false, Action::Recenter),
            (l.t("headset-focus"), st.focus, Action::Focus(!st.focus)),
            (l.t("headset-cinema"), st.cinema, Action::Cinema(!st.cinema)),
            (l.t("headset-wrist-mouse"), false, Action::FindMouse),
            (l.t("headset-wrist-screenshot"), false, Action::Screenshot),
            (l.t("headset-line-up"), false, Action::Tidy),
        ];
        let (r0, r1) = (outer * 0.4, outer - 10.0);
        let step = TAU / sectors.len() as f32;
        let gap = 0.035;
        for (i, (label, on, action)) in sectors.into_iter().enumerate() {
            // The first sector straight up.
            let mid = i as f32 * step;
            let (a0, a1) = (mid - step / 2.0 + gap, mid + step / 2.0 - gap);
            let (a0, a1) = if a0 < 0.0 {
                (a0 + TAU, a1 + TAU)
            } else {
                (a0, a1)
            };
            // As big as fits.
            let room = (r0 + r1) / 2.0 * (a1 - a0) * 0.85;
            let mut size = 28.0;
            while size > 16.0 && self.text_width(label, size, true) > room {
                size -= 1.0;
            }
            items.push(Item::Wedge {
                cx,
                cy,
                r0,
                r1,
                a0,
                a1,
                label: label.to_owned(),
                size,
                style: if on { Style::Selected } else { Style::Normal },
                action: Some(action),
            });
        }
        // The middle: the time, and the main menu under it (the whole circle is the
        // button).
        items.push(Item::Wedge {
            cx,
            cy,
            r0: 0.0,
            r1: r0 - 12.0,
            a0: 0.0,
            a1: TAU,
            label: String::new(),
            size: 28.0,
            style: Style::Normal,
            action: Some(Action::OpenMenu),
        });
        let (date, time, menu) = (18.0, 42.0, 18.0);
        // In the middle, as big as fits across the circle at that height (`room`).
        let centred = |this: &mut Self, s: &str, size: f32, medium: bool, room: f32| {
            let size = this.fitting(s, size, medium, room);
            let x = cx - this.text_width(s, size, medium) / 2.0;
            (x, size)
        };
        // Across the middle, `above` (or below) it, inside the sectors around it.
        let inner = r0 - 12.0;
        let free = r0 - 4.0;
        let across = |above: f32| 2.0 * (free * free - above * above).max(0.0).sqrt();
        // The battery line: measured at the middle of its letters (its digits reach a
        // little higher, still clear of the sectors).
        if let Some((percent, charging)) = s.battery {
            let id = if charging {
                "headset-battery-charging"
            } else {
                "headset-battery-level"
            };
            let battery = l.f(id, &[("percent", percent.into())]);
            let (x, size) = centred(self, &battery, 15.0, false, across(56.0));
            let color = if percent <= 15 && !charging {
                DANGER
            } else {
                MUTED
            };
            items.push(text_in(
                across(56.0),
                text(x, cy - 52.0, size, false, color, &battery),
            ));
        }
        let (x, date) = centred(self, &s.date, date, false, across(40.0));
        items.push(text_in(
            across(40.0),
            text(x, cy - 26.0, date, false, MUTED, &s.date),
        ));
        // "12:05 PM" is wider than "14:05": smaller, to stay in the circle.
        let mut time = time;
        while time > 22.0 && self.text_width(&s.clock, time, true) > 1.6 * inner {
            time -= 1.0;
        }
        let (x, time) = centred(self, &s.clock, time, true, 1.6 * inner);
        items.push(text(x, cy + 16.0, time, true, WHITE, &s.clock));
        let label = l.t("headset-menu");
        let (x, menu) = centred(self, label, menu, false, across(50.0));
        items.push(text_in(
            across(50.0),
            text(x, cy + 46.0, menu, false, MUTED, label),
        ));
        items
    }
}
