//! The Look part of Settings: the background, the keyboard window, the reminders, the brightness.

use crate::settings::{Background, Sky};
use crate::ui::action::Action;
use crate::ui::colors::MUTED;
use crate::ui::draw::item::Item;
use crate::ui::draw::shapes::text;
use crate::ui::state::UiState;
use crate::ui::widgets::segmented;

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

/// Background and hands on the left, focus mode on the right.
pub(in crate::ui) fn build_look(
    s: &UiState,
    items: &mut Vec<Item>,
    lx: f32,
    lw: f32,
    rx: f32,
    rw: f32,
    top: f32,
) {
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
