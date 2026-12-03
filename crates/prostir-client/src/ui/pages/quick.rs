//! The Quick page: large tiles for what is used every day.

use crate::ui::action::{Action, Tab};
use crate::ui::colors::{MUTED, SECTION};
use crate::ui::draw::item::{Item, Style};
use crate::ui::draw::shapes::{button, name_button, rect, text, text_in};
use crate::ui::state::UiState;
use crate::ui::widgets::tile;

/// Everyday things in one place: profiles to switch to, and toggles as tiles.
pub(in crate::ui) fn build_quick(s: &UiState, items: &mut Vec<Item>, x: f32, w: f32, mut y: f32) {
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
