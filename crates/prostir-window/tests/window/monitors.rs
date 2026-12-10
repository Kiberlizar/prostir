//! The Monitors page: the map of the desktop, the monitor selected on it and the
//! profiles of the headset.

use crate::common::{Setup, open, press, press_as, window};
use eframe::egui::{Key, Role};
use egui_kittest::kittest::Queryable;
use prostir_window::api::{ClientError, Phase, Request};
use prostir_window::app::Page;
use prostir_window::mock::Mock;

/// The headset's profiles: one is renamed by name and keyboard (its new name typed and
/// sent with Enter, the profile named by its number, as it has no name), one by its
/// name is given back its number with an empty name; a number only is never sent as
/// a name; the one in use says so, on one row even where two have its name.
#[test]
fn a_profile_is_renamed() {
    let mock = Mock::connected().edit(|s| {
        let session = s.headsets[0].session.as_mut().unwrap();
        session.profiles = vec![String::new(), "Робота".into(), "Кіно".into()];
        session.profile = Some("Робота".into());
    });
    let (mut h, handle) = window(mock, Setup::default());
    open(&mut h, Page::Monitors);
    assert_eq!(h.query_all_by_label("Увімкнено зараз").count(), 1);
    press(&mut h, "Перейменувати Профіль 1");
    h.get_by_label("Нова назва для Профіль 1").focus();
    h.run_steps(1);
    h.get_by_label("Нова назва для Профіль 1").type_text("12");
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(4);
    assert!(handle.calls().is_empty(), "a number only is not a name");
    h.get_by_label("Назва не може бути лише числом: число означає місце профілю.");
    press(&mut h, "Скасувати");
    press(&mut h, "Перейменувати Профіль 1");
    assert!(handle.calls().is_empty(), "not before it is saved");
    h.get_by_label("Нова назва для Профіль 1").focus();
    h.run_steps(1);
    h.get_by_label("Нова назва для Профіль 1")
        .type_text("  Ігри ");
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(4);
    assert_eq!(
        handle.calls(),
        [Request::RenameProfile {
            profile: "1".into(),
            name: "Ігри".into()
        }]
    );
    h.get_by_label("Перейменувати Ігри");
    let session = handle.state().headsets[0].session.clone().unwrap();
    assert_eq!(session.profiles, ["Ігри", "Робота", "Кіно"]);
    press_as(&mut h, Some(Role::Button), "Перейменувати Робота");
    h.get_by_label("Нова назва для Робота").focus();
    h.run_steps(1);
    for _ in 0.."Робота".chars().count() {
        h.key_press(Key::Backspace);
    }
    h.run_steps(1);
    press(&mut h, "Зберегти");
    assert_eq!(
        handle.calls().last(),
        Some(&Request::RenameProfile {
            profile: "Робота".into(),
            name: String::new()
        })
    );
    h.get_by_label("Перейменувати Профіль 2");

    // Two of one name: one of them in use, one of them renamed.
    let mock = Mock::connected().edit(|s| {
        let session = s.headsets[0].session.as_mut().unwrap();
        session.profiles = vec!["Робота".into(), "Робота".into()];
        session.profile = Some("Робота".into());
    });
    let (mut h, _) = window(mock, Setup::default());
    open(&mut h, Page::Monitors);
    assert_eq!(h.query_all_by_label("Увімкнено зараз").count(), 1);
    // Under the arrangement, further down the page.
    h.query_all_by_label("Перейменувати Робота")
        .next()
        .unwrap()
        .scroll_to_me();
    h.run_steps(4);
    h.query_all_by_label("Перейменувати Робота")
        .next()
        .unwrap()
        .click();
    h.run_steps(2);
    assert_eq!(h.query_all_by_label("Нова назва для Робота").count(), 1);
}

/// The monitors on the desktop with no headset arranging them: it has left and they wait
/// for it, so the desktop's map moves them.
fn lingering() -> Mock {
    Mock::connected().edit(|s| {
        s.headsets[0].session = None;
        s.pc.phase = Phase::Lingering;
    })
}

#[test]
fn monitors_by_name_and_keyboard() {
    let (mut h, handle) = window(lingering(), Setup::default());
    open(&mut h, Page::Monitors);
    press(&mut h, "1920 × 1080");
    assert!(matches!(
        handle.calls()[..],
        [Request::AddMonitor {
            w: 1920,
            h: 1080,
            ..
        }]
    ));
    // Select a monitor with the keyboard and move it with an arrow key.
    h.get_by_label("Prostir-3").focus();
    h.run_steps(1);
    h.key_press(Key::ArrowDown);
    h.run_steps(3);
    let calls = handle.calls();
    assert!(
        matches!(calls.last(), Some(Request::Place { id: 3, x: 5120, y }) if *y > 0),
        "{calls:?}"
    );
    assert_eq!(h.state().ui.selected, Some(3));
    // The selected monitor's controls.
    // Five scales: as numbers on a line of their own, Auto a switch above them.
    press(&mut h, "125");
    assert_eq!(
        handle.calls().last(),
        Some(&Request::SetScale { id: 3, scale: 125 })
    );
    press_as(&mut h, Some(Role::Switch), "Авто");
    assert_eq!(
        handle.calls().last(),
        Some(&Request::SetScaleAuto { id: 3, on: true })
    );
    press_as(&mut h, Some(Role::Switch), "Головний монітор");
    assert_eq!(handle.calls().last(), Some(&Request::SetPrimary { id: 3 }));
    press(&mut h, "Прибрати монітор");
    assert_eq!(
        handle.calls().last(),
        Some(&Request::RemoveMonitor { id: 3 })
    );
    assert!(h.state().ui.selected.is_none());
}

/// A monitor just added stands nowhere until the headset placed it: a line under the
/// map says so and can remove it; placed, it is on the map instead.
#[test]
fn a_monitor_being_placed_is_named_under_the_map() {
    let (mut h, handle) = window(Mock::connected(), Setup::default());
    open(&mut h, Page::Monitors);
    press(&mut h, "1920 × 1080");
    h.run_steps(2);
    h.get_by_label("Prostir-4: розставляється…");
    assert!(h.query_by_label("Prostir-4").is_none(), "not on the map");
    press(&mut h, "Прибрати Prostir-4");
    assert_eq!(
        handle.calls().last(),
        Some(&Request::RemoveMonitor { id: 5 })
    );
    assert!(h.query_by_label("Prostir-4: розставляється…").is_none());

    press(&mut h, "2560 × 1440");
    h.run_steps(2);
    h.get_by_label("Prostir-4: розставляється…");
    handle.place_new();
    h.run_steps(3);
    assert!(h.query_by_label("Prostir-4: розставляється…").is_none());
    h.get_by_label("Prostir-4");
}

#[test]
fn a_refused_request_says_why_until_closed() {
    let (mut h, handle) = window(Mock::connected(), Setup::default());
    open(&mut h, Page::Monitors);
    handle.refuse_next(ClientError::Refused {
        code: prostir_window::api::ApiError::Desktop,
        message: "KWin не відповів.".into(),
    });
    press(&mut h, "2560 × 1440");
    h.get_by_label("Не вдалося: KWin не відповів.");
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert!(h.query_by_label("Не вдалося: KWin не відповів.").is_none());
}

#[test]
fn monitors_kept_for_the_next_headset() {
    let (mut h, handle) = window(Mock::waiting(), Setup::default());
    open(&mut h, Page::Monitors);
    h.get_by_label("Чекають на шолом");
    // Added without a headset: kept too.
    press(&mut h, "1920 × 1080");
    let added = handle
        .state()
        .displays
        .into_iter()
        .find(|d| d.name == "Prostir-4")
        .unwrap();
    assert_eq!(added.state, prostir_window::api::DisplayState::Kept);
    press(&mut h, "Прибрати Prostir-1");
    assert_eq!(
        handle.calls().last(),
        Some(&Request::RemoveMonitor { id: 1 })
    );
    open(&mut h, Page::Overview);
    assert!(h.get_all_by_label("Чекає на шолом").count() >= 3);
}

#[test]
fn a_move_holds_until_the_state_with_it_is_in() {
    let (mut h, handle) = window(lingering(), Setup::default());
    open(&mut h, Page::Monitors);
    h.get_by_label("Prostir-3").focus();
    h.run_steps(1);
    h.key_press(Key::ArrowDown);
    h.run_steps(3);
    assert!(matches!(handle.calls().last(), Some(Request::Place { .. })));
    // The answer came with the state that has the move: nothing is held any more.
    assert_eq!(h.state().ui.pending_place, None);
}

/// Three monitors streaming and a monitor of the PC hidden from the headset, with the
/// laptop's panel not connected: the map has all four on the desktop, the hidden one
/// with its size, and no display says a size of 0 × 0.
#[test]
fn the_map_has_every_display_on_the_desktop() {
    use prostir_window::api::{DeskRect, Display, DisplayKind, DisplayState, Mode};
    let monitor = |id: u32, name: &str, x: i32| Display {
        id,
        kind: DisplayKind::Virtual,
        name: name.into(),
        output: format!("Virtual-{name}"),
        shown: true,
        mode: Mode {
            w: 2560,
            h: 1440,
            scale: 100,
        },
        desk: Some(DeskRect {
            x,
            y: 560,
            w: 2560,
            h: 1440,
        }),
        state: DisplayState::Running,
        ..Display::default()
    };
    let mock = Mock::connected().edit(|s| {
        s.displays = vec![
            monitor(1, "Prostir-4", 0),
            monitor(2, "Prostir-2", 2560),
            monitor(3, "Prostir-1", 5120),
            Display {
                id: 117,
                kind: DisplayKind::Physical,
                name: "HDMI-A-1".into(),
                output: "HDMI-A-1".into(),
                shown: false,
                mode: Mode {
                    w: 1920,
                    h: 1080,
                    scale: 100,
                },
                desk: Some(DeskRect {
                    x: 2560,
                    y: 2000,
                    w: 1920,
                    h: 1080,
                }),
                state: DisplayState::Running,
                ..Display::default()
            },
            Display {
                id: 100,
                kind: DisplayKind::Physical,
                name: "eDP-1".into(),
                output: "eDP-1".into(),
                builtin: true,
                shown: true,
                mode: Mode {
                    w: 0,
                    h: 0,
                    scale: 100,
                },
                state: DisplayState::Absent,
                ..Display::default()
            },
        ];
        s.primary = Some(2);
    });
    let (mut h, _handle) = window(mock, Setup::default());
    open(&mut h, Page::Monitors);
    for name in ["Prostir-4", "Prostir-2", "Prostir-1", "HDMI-A-1"] {
        h.get_by_role_and_label(Role::Button, name);
    }
    assert!(h.query_by_label_contains("0 × 0").is_none());
    h.get_by_role_and_label(Role::Button, "HDMI-A-1").focus();
    h.run_steps(2);
    h.get_by_label_contains("1920 × 1080");
    open(&mut h, Page::Overview);
    assert!(h.query_by_label_contains("0 × 0").is_none());
    assert!(h.query_by_label("Монітор не додано").is_none());
}
