//! Tests of the menu: its pages (`pages`, `monitors`), that nothing runs out of its
//! place (`overflow`), its notes (`notes`), drawing only what changed (`damage`), the
//! map of the monitors (`map`), and the golden test of how it all looks (`golden`).

use std::collections::BTreeMap;

use prostir_proto::Codec;
use prostir_proto::state::{Encoding, Limits};
use tiny_skia::{Pixmap, Rect};

use crate::clarity::Dev;
use crate::ids::DisplayKey;
use crate::lang::{Language, Moment, Texts};
use crate::note::Note;
use crate::platform::store::{NoStore, Store as _};
use crate::settings::{Background, Curve, Drag, HandMode, Preset, Settings, Sky};
use crate::ui::draw::area::Canvas;
use crate::ui::draw::item::{Item, Style};
use crate::ui::draw::shapes::overlap;
use crate::ui::panel::notes::{NOTE_GAP, NOTE_SIZE, NOTE_TOP};
use crate::ui::*;

mod damage;
mod golden;
mod map;
mod monitors;
mod notes;
mod overflow;
mod pages;

/// Display `n` of the one PC of these tests.
fn k(n: u32) -> DisplayKey {
    DisplayKey::new(crate::ids::PcId([7; 8]), prostir_proto::state::DisplayId(n))
}

/// What a PC with an H.265 decoder on the headset offers.
pub(super) fn sample_limits() -> Limits {
    let mode = prostir_proto::state::Mode::new;
    Limits {
        virtual_max: 6,
        windows_max: 3,
        physical_max: 1,
        streams_max: 16,
        min: (640, 480),
        max: (5120, 2880),
        sizes: vec![
            mode(1920, 1080),
            mode(2560, 1440),
            mode(3840, 2160),
            mode(3440, 1440),
            mode(5120, 1440),
            mode(1440, 2560),
        ],
        scales: vec![100, 125, 150],
    }
}

/// The built-in languages, as the menu lists them.
fn languages() -> std::sync::Arc<[crate::lang::Known]> {
    ["en", "uk"]
        .iter()
        .map(|code| {
            let texts = crate::lang::builtin(code);
            crate::lang::Known {
                lang: texts.lang(),
                name: texts.t(prostir_lang::NAME_ID).to_owned(),
            }
        })
        .collect()
}

/// The languages the menu's tests run in: every built-in one (each `lang/<code>.ftl`
/// there is, so a language added is tested the day it is added) and the longer
/// pseudo-language.
pub(super) fn every_language() -> Vec<Texts> {
    crate::lang::BUILTIN
        .iter()
        .map(|(code, _)| crate::lang::builtin(code))
        .chain(std::iter::once(pseudo()))
        .collect()
}

/// The three languages the golden test draws, whatever other languages there are: its
/// hashes are of these, so that a language added changes none of them.
pub(super) fn golden_languages() -> Vec<Texts> {
    vec![
        crate::lang::builtin("uk"),
        crate::lang::builtin("en"),
        pseudo(),
    ]
}

/// The longer pseudo-language (see [`crate::lang::pseudo`]).
fn pseudo() -> Texts {
    let qps: &'static str =
        Box::leak(crate::lang::pseudo(crate::lang::BUILTIN[0].1).into_boxed_str());
    let mut loader =
        crate::lang::Loader::with(&[crate::lang::BUILTIN[0], ("qps", qps)], Vec::new());
    #[expect(clippy::disallowed_methods, reason = "built-in files only, in a test")]
    let texts = loader.load(crate::lang::Lang::new("qps").expect("a code"));
    texts
}

/// "For development", where the build has it.
/// The preview build's own pages ("For development", "Hands (trial)").
fn dev_tab() -> Vec<Tab> {
    #[cfg(feature = "preview")]
    return vec![
        Tab::Settings(Section::Dev),
        Tab::Settings(Section::DevHands),
    ];
    #[cfg(not(feature = "preview"))]
    Vec::new()
}

pub(super) fn sample_state() -> UiState {
    UiState {
        pairing: None,
        unreachable: Some("workstation-with-a-long-name".into()),
        pair_offer: None,
        mic_denied: true,
        limits: Some(sample_limits()),
        streams: 3,
        streams_max: 8,
        pc: Some(Encoding {
            wanted: prostir_proto::state::Wanted {
                bitrate: 30,
                codec: Some(Codec::H265),
                software: false,
                sharp: true,
            },
            using: Some((Codec::H265, true)),
            choices: vec![
                (Codec::H265, true),
                (Codec::H264, true),
                (Codec::H264, false),
            ],
        }),
        can_move_mouse: false,
        paired: vec!["workstation".into(), "a-much-longer-laptop-name".into()],
        battery: Some((100, true)),
        clock: "12:59 PM".into(),
        date: "Wed, Nov 18".into(),
        confirm_forget: Some(1),
        windows: vec![MonitorEntry {
            id: k(110),
            label: "5".into(),
            width: 1200,
            height: 800,
            place: Place::Unknown,
            seen: None,
            scale: 100,
            picture: Picture::Shows,
        }],
        host: Some("workstation".into()),
        found: Vec::new(),
        ip_input: None,
        hint: None,
        monitors: vec![
            MonitorEntry {
                id: k(101),
                label: "1".into(),
                width: 2560,
                height: 1440,
                place: Place::Unknown,
                seen: Some([-1.0, 0.0, 0.5, 0.28]),
                scale: 100,
                picture: Picture::Shows,
            },
            MonitorEntry {
                id: k(102),
                label: "2".into(),
                width: 2560,
                height: 1440,
                place: Place::Unknown,
                seen: Some([0.0, 0.0, 0.5, 0.28]),
                scale: 100,
                picture: Picture::Shows,
            },
            MonitorEntry {
                id: k(103),
                label: "4".into(),
                width: 1440,
                height: 2560,
                place: Place::Unknown,
                seen: Some([0.78, 0.12, 0.28, 0.5]),
                scale: 100,
                picture: Picture::Shows,
            },
        ],
        selected: None,
        physical_seen: vec![([0.0, -0.55, 0.35, 0.22], "DELL U2720Q".into())],
        physical_page: 0,
        physical: vec![
            PhysicalEntry {
                id: k(100),
                name: "Екран ноутбука".into(),
                connector: Some("eDP-1".into()),
                shown: false,
                connected: false,
            },
            PhysicalEntry {
                id: k(117),
                name: "DELL U2720Q".into(),
                connector: Some("HDMI-A-1".into()),
                shown: true,
                connected: true,
            },
        ],
        primary: Some(k(102)),
        cinema_screen: None,
        audio_wanted: true,
        mic_wanted: true,
        settings: Settings::default(),
        room_available: true,
        panorama_available: true,
        custom_available: false,
        curve_available: true,
        keyboard_available: true,
        keyboard_tracking: false,
        keyboard_follows: false,
        hands_available: true,
        display_rates: Some((90, 72)),
        display_rate_now: Some(90),
        error: None,
        confirm_remove: None,
        confirm_save: None,
        confirm_reset: false,
        tab: Tab::Monitors,
        texts: crate::lang::builtin("uk"),
        languages: languages(),
        language_page: 0,
        intro: false,
        update: None,
        update_from: NoStore.update_hint(),
        profiles: vec!["Профіль 1".into(), "Робота".into(), "Профіль 3".into()],
        profile_page: 0,
        confirm_delete: None,
        can_scale: true,
        add_scale: 100,
        can_auto: false,
        add_auto: false,
        auto: Vec::new(),
        active_profile: None,
        note: None,
        dev: Some(DevView {
            dev: Dev::default(),
            known: true,
            can_reset: true,
            auto_line: 85,
            hands: DevHands::default(),
        }),
    }
}
