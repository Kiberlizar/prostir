//! The Controls part of Settings: hands, the mouse, the menu, moving monitors.

use crate::settings::HandMode;
use crate::ui::action::Action;
use crate::ui::colors::MUTED;
use crate::ui::draw::item::Item;
use crate::ui::draw::shapes::text;
use crate::ui::state::UiState;
use crate::ui::widgets::segmented;

/// Hands, the mouse, the menu's size and which hand does what.
pub(in crate::ui) fn build_controls(
    s: &UiState,
    items: &mut Vec<Item>,
    x: f32,
    w: f32,
    mut y: f32,
) {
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
