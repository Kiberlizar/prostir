//! The PC part of Settings (how the PC encodes) and the list of the paired PCs.

use prostir_proto::Codec;

use crate::ui::action::Action;
use crate::ui::colors::{BOX_SOFT, MUTED, SECTION, TEXT};
use crate::ui::draw::item::{Item, Style};
use crate::ui::draw::shapes::{button, rect, text};
use crate::ui::state::{EncodingChange, UiState};
use crate::ui::widgets::segmented;

/// The PCs this headset is paired with, each with "Forget" (pressed twice).
pub(in crate::ui) fn paired_pcs(s: &UiState, items: &mut Vec<Item>, x: f32, w: f32, mut y: f32) {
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
pub(in crate::ui) fn build_pc(
    s: &UiState,
    items: &mut Vec<Item>,
    x: f32,
    w: f32,
    mut y: f32,
) -> f32 {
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
