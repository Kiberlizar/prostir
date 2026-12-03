//! The Sound part of Settings: what the PC sends, the clock, the date, the display.

use crate::ui::action::Action;
use crate::ui::colors::{DANGER, MUTED};
use crate::ui::draw::item::{Item, Style};
use crate::ui::draw::shapes::{button, rect, text};
use crate::ui::state::UiState;
use crate::ui::widgets::segmented;

/// PC sound and headset microphone.
pub(in crate::ui) fn build_sound(s: &UiState, items: &mut Vec<Item>, lx: f32, lw: f32, mut y: f32) {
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
