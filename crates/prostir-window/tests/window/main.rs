//! The window driven by name and by keyboard, the way a screen reader or a keyboard
//! user would, on the mock service. Nothing is drawn, so no graphics card is needed.

// The pictures test shares `tests/common/` with this program, so it stays where it is.
#[path = "../common/mod.rs"]
mod common;

mod arrange;
mod first_run;
mod headsets;
mod look;
mod monitors;
mod overview;

use common::{Setup, open, press, press_as, window};
use eframe::egui::{self, Key, Role};
use egui_kittest::kittest::Queryable;
use prostir_window::api::{ClientError, Request};
use prostir_window::app::Page;
use prostir_window::mock::Mock;

#[test]
fn the_microphone_is_shown_not_switched_and_the_volume_waits() {
    let (mut h, _) = window(Mock::connected(), Setup::default());
    open(&mut h, Page::Sound);
    assert!(
        h.query_by_role_and_label(Role::Switch, "Мікрофон шолома на ПК")
            .is_none()
    );
    h.get_by_label("Вмикається й вимикається в шоломі.");
    h.get_by_label("Змінюється кнопками шолома.");
}

/// With a headset that shares its volume: a click and a drag on the slider each set it
/// once, when let go, and the keys move it in steps of 5.
#[test]
fn the_volume_slider_sets_the_volume() {
    let mock = Mock::connected().edit(|s| {
        s.sound.volume = Some(prostir_window::api::Volume {
            level: 40,
            muted: false,
        });
    });
    let (mut h, handle) = window(mock, Setup::default());
    open(&mut h, Page::Sound);
    h.get_by_label("Та сама, що на кнопках шолома і в системі.");
    press_as(&mut h, Some(Role::Slider), "Гучність");
    let Some(Request::Volume { level }) = handle.calls().last().cloned() else {
        panic!("no volume asked: {:?}", handle.calls());
    };
    assert!((45..=55).contains(&level), "{level}");

    let rect = h.get_by_role_and_label(Role::Slider, "Гучність").rect();
    let button = |h: &mut egui_kittest::Harness<'static, prostir_window::App>, at, pressed| {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    };
    let calls = handle.calls().len();
    let from = rect.center();
    h.hover_at(from);
    h.run_steps(1);
    button(&mut h, from, true);
    h.run_steps(1);
    for i in 1..=10 {
        h.hover_at(from + egui::vec2(rect.width() * 0.04 * i as f32, 0.0));
        h.run_steps(1);
    }
    assert_eq!(handle.calls().len(), calls, "nothing asked while dragged");
    let to = from + egui::vec2(rect.width() * 0.4, 0.0);
    button(&mut h, to, false);
    h.run_steps(3);
    assert_eq!(handle.calls().len(), calls + 1, "{:?}", handle.calls());
    let Some(Request::Volume { level }) = handle.calls().last().cloned() else {
        panic!("no volume asked: {:?}", handle.calls());
    };
    assert!(level >= 85, "{level}");

    h.get_by_role_and_label(Role::Slider, "Гучність").focus();
    h.run_steps(2);
    let calls = handle.calls().len();
    h.key_press(Key::ArrowLeft);
    h.run_steps(3);
    assert_eq!(handle.calls().len(), calls + 1, "{:?}", handle.calls());
    let Some(Request::Volume { level: by_key }) = handle.calls().last().cloned() else {
        panic!("no volume asked: {:?}", handle.calls());
    };
    assert_eq!(by_key % 5, 0);
    assert!(by_key < level, "{by_key} after {level}");
}

#[test]
fn quality_by_name() {
    let (mut h, handle) = window(Mock::connected(), Setup::default());
    open(&mut h, Page::Quality);
    press(&mut h, "50");
    press(&mut h, "H.264");
    press_as(&mut h, Some(Role::Switch), "Чіткіший текст");
    press_as(&mut h, Some(Role::Switch), "Кодувати процесором");
    assert_eq!(
        handle.calls(),
        [
            Request::SetQuality { mbit: 50 },
            Request::SetCodec {
                codec: prostir_window::api::CodecChoice::H264,
                cpu: false
            },
            // On by default: switched off.
            Request::SetSharp { on: false },
            Request::SetCodec {
                codec: prostir_window::api::CodecChoice::H264,
                cpu: true
            },
        ]
    );
    let e = handle.state().encoding;
    assert_eq!((e.bitrate, e.sharp, e.cpu), (50, false, true));
    assert!(!e.sharp_by_size, "chosen");
}

/// A monitor whose encoder went to the faster setting for dropping frames is said
/// on the Quality page, under Sharper text, and only then.
#[test]
fn a_monitor_that_fell_back_to_the_faster_setting_is_said() {
    let note = "Із чіткішим текстом ПК не встигав кодувати деякі монітори";
    let (mut h, _) = window(Mock::connected(), Setup::default());
    open(&mut h, Page::Quality);
    assert!(h.query_by_label_contains(note).is_none());
    let mock = Mock::connected().edit(|s| {
        s.encoding.outputs = vec![prostir_window::api::OutputEncoding {
            display: 103,
            slowed: true,
            ..Default::default()
        }];
    });
    let (mut h, _) = window(mock, Setup::default());
    open(&mut h, Page::Quality);
    h.get_by_label_contains(note);
}

#[test]
fn what_the_service_does_not_do_is_disabled_quietly() {
    let (mut h, handle) = window(Mock::connected(), Setup::default());
    open(&mut h, Page::Quality);
    handle.refuse_next(ClientError::Refused {
        code: prostir_window::api::ApiError::Unsupported,
        message: "Not on this PC.".into(),
    });
    press_as(&mut h, Some(Role::Switch), "Чіткіший текст");
    assert!(h.query_by_label_contains("Не вдалося").is_none());
    assert!(h.state().ui.unsupported.contains("set_sharp"));
    // Disabled now: a press does nothing.
    press_as(&mut h, Some(Role::Switch), "Чіткіший текст");
    assert_eq!(handle.calls().len(), 1);
}

/// "На ПК" keeps the PC's sound on the PC, "У шоломі" sends it to the headset.
#[test]
fn the_sound_goes_where_the_button_says() {
    let (mut h, handle) = window(Mock::connected(), Setup::default());
    open(&mut h, Page::Sound);
    assert!(handle.state().sound.to_headset);
    press_as(&mut h, Some(Role::RadioButton), "На ПК");
    assert_eq!(
        handle.calls().last(),
        Some(&Request::SoundToHeadset { on: false })
    );
    h.run_steps(2);
    press_as(&mut h, Some(Role::RadioButton), "У шоломі");
    assert_eq!(
        handle.calls().last(),
        Some(&Request::SoundToHeadset { on: true })
    );
    assert_eq!(handle.calls().len(), 2);
}
