//! The editor of the headset's arrangement, on the Monitors page: moving monitors with
//! the pointer and the keys, the sliders, and the arrangement's own settings.

use crate::common::{Setup, drag, open, press, press_as, release_at, window};
use eframe::egui::{self, Key, Role};
use egui_kittest::kittest::{NodeT, Queryable};
use prostir_window::api::{ClientError, Request, SceneCurve, SceneMode};
use prostir_window::app::Page;
use prostir_window::mock::Mock;

// The editor of the headset's arrangement (Monitors, Around you), on a mock whose
// headset shows its arrangement: three monitors of this PC and the laptop's screen
// around the user, and two monitors of the PC "Office".

type Win = egui_kittest::Harness<'static, prostir_window::App>;

fn editor() -> (Win, prostir_window::mock::MockHandle) {
    let (mut h, handle) = window(Mock::connected().with_scene(), Setup::default());
    open(&mut h, Page::Monitors);
    (h, handle)
}

fn tile(h: &Win, name: &str) -> egui::Rect {
    h.get_by_role_and_label(Role::Button, name).rect()
}

/// Points on the screen to a degree of the map: a monitor 1.2 m wide at 1.5 m is 43.6
/// degrees across, less the gap kept around each tile.
fn points_per_degree(h: &Win) -> f32 {
    (tile(h, "Prostir-2").width() + 6.0) / 43.6
}

fn placed(calls: &[Request]) -> Vec<&Request> {
    calls
        .iter()
        .filter(|r| matches!(r, Request::PlaceAround { .. }))
        .collect()
}

/// The keyboard is on the tile: a frame to take the focus, and one more for it to say
/// it keeps the arrow keys.
fn focus_tile(h: &mut Win, name: &str) {
    h.get_by_role_and_label(Role::Button, name).focus();
    h.run_steps(3);
}

fn near(a: Option<f64>, b: f64) {
    assert!(
        a.is_some_and(|a| (a - b).abs() < 0.1),
        "{a:?} is not near {b}"
    );
}

#[test]
fn the_editor_opens_first_and_has_every_monitor_with_the_names_of_other_pcs() {
    let (h, _) = editor();
    assert!(h.state().ui.arc_view);
    for name in [
        "Prostir-1",
        "Prostir-2",
        "Prostir-3",
        "Екран ноутбука",
        "Office 1",
        "Office 2",
    ] {
        h.get_by_role_and_label(Role::Button, name);
    }
    // Without a scene the desktop's map stays the first view.
    let (h, _) = window(Mock::connected(), Setup::default());
    assert!(!h.state().ui.arc_view);
}

#[test]
fn dragging_a_monitor_asks_for_its_place_in_degrees_and_it_stands_where_the_headset_put_it() {
    let (mut h, handle) = editor();
    let scale = points_per_degree(&h);
    let at = tile(&h, "Prostir-3").center();
    drag(&mut h, at, at + egui::vec2(30.0, -20.0));
    let calls = handle.calls();
    let asks = placed(&calls);
    let [
        Request::PlaceAround {
            pc: 0,
            id: 3,
            seen: Some(3),
            yaw,
            pitch,
            distance_m: None,
            width_m: None,
        },
    ] = asks[..]
    else {
        panic!("{calls:?}");
    };
    near(*yaw, 33.0 + f64::from(30.0 / scale));
    near(*pitch, f64::from(20.0 / scale));
    // The headset put it there, and the map shows it there, nothing held back.
    let scene = handle.state().scene.unwrap();
    near(Some(scene.monitors[2].yaw), yaw.unwrap());
    assert_eq!(h.state().ui.edit.asked((0, 3)), None);
    let now = tile(&h, "Prostir-3").center();
    assert!((now.x - (at.x + 30.0)).abs() < 3.0, "{now:?} from {at:?}");
    assert_eq!(h.state().ui.selected, Some(3));
}

#[test]
fn the_headset_puts_a_monitor_within_its_limits_and_the_map_shows_where() {
    let (mut h, handle) = editor();
    let at = tile(&h, "Prostir-3").center();
    // Far above where the headset lets a monitor go.
    drag(&mut h, at, at + egui::vec2(0.0, -250.0));
    let scene = handle.state().scene.unwrap();
    assert_eq!(scene.monitors[2].pitch, 60.0);
    let asked = placed(&handle.calls())
        .into_iter()
        .filter_map(|r| match r {
            Request::PlaceAround { pitch, .. } => *pitch,
            _ => None,
        })
        .next()
        .unwrap();
    assert!(asked > 60.0, "{asked}");
}

#[test]
fn arrows_move_the_monitor_by_a_degree_and_shift_by_five() {
    let (mut h, handle) = editor();
    focus_tile(&mut h, "Prostir-2");
    h.key_press(Key::ArrowRight);
    h.run_steps(3);
    let angles = |h: &prostir_window::mock::MockHandle| match placed(&h.calls()).last() {
        Some(Request::PlaceAround { yaw, pitch, .. }) => (*yaw, *pitch),
        other => panic!("{other:?}"),
    };
    assert_eq!(angles(&handle), (Some(1.0), Some(0.0)));
    assert_eq!(h.state().ui.selected, Some(2));
    h.key_press_modifiers(egui::Modifiers::SHIFT, Key::ArrowUp);
    h.run_steps(3);
    assert_eq!(angles(&handle), (Some(1.0), Some(5.0)));
    // Two presses before the window looks are one ask, two degrees.
    let before = placed(&handle.calls()).len();
    for _ in 0..2 {
        h.input_mut().events.push(egui::Event::Key {
            key: Key::ArrowLeft,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
            physical_key: None,
        });
    }
    h.run_steps(3);
    assert_eq!(placed(&handle.calls()).len(), before + 1);
    assert_eq!(angles(&handle), (Some(-1.0), Some(5.0)));
    // And the monitor is there in the scene.
    let scene = handle.state().scene.unwrap();
    assert_eq!(
        (scene.monitors[1].yaw, scene.monitors[1].pitch),
        (-1.0, 5.0)
    );
}

#[test]
fn a_monitor_of_another_pc_is_moved_too() {
    let (mut h, handle) = editor();
    focus_tile(&mut h, "Office 1");
    h.key_press(Key::ArrowRight);
    h.run_steps(3);
    let calls = handle.calls();
    let [
        Request::PlaceAround {
            pc: 1,
            id: 1,
            yaw: Some(yaw),
            ..
        },
    ] = placed(&calls)[..]
    else {
        panic!("{calls:?}");
    };
    assert_eq!(*yaw, 79.0);
    // Its card says whose it is, and has the sliders.
    h.get_by_label("Інший ПК");
    assert_eq!(h.state().ui.selected_other, Some((1, 1)));
    assert!(
        h.get_all_by_role_and_label(Role::Slider, "Відстань")
            .count()
            >= 1
    );
    assert_eq!(
        h.get_all_by_role_and_label(Role::Slider, "Розмір").count(),
        1
    );
}

#[test]
fn in_cinema_a_move_is_not_asked_and_the_window_says_why() {
    let mock = Mock::connected()
        .with_scene()
        .edit(|s| s.scene.as_mut().unwrap().cinema = true);
    let (mut h, handle) = window(mock, Setup::default());
    open(&mut h, Page::Monitors);
    h.get_by_label("Кінотеатр увімкнено. Щоб переставляти монітори, вимкніть його.");
    focus_tile(&mut h, "Prostir-2");
    h.key_press(Key::ArrowRight);
    h.run_steps(3);
    let at = tile(&h, "Prostir-3").center();
    drag(&mut h, at, at + egui::vec2(30.0, 0.0));
    assert!(placed(&handle.calls()).is_empty(), "{:?}", handle.calls());
    // The distance of a monitor and of the whole arrangement wait for cinema to end;
    // the switch that ends it does not.
    for slider in h.get_all_by_role_and_label(Role::Slider, "Відстань") {
        assert!(slider.accesskit_node().is_disabled());
    }
    press_as(&mut h, Some(Role::Switch), "Кінотеатр");
    assert_eq!(handle.calls().last(), Some(&Request::Cinema { on: false }));
    assert!(!handle.state().scene.unwrap().cinema);
    h.run_steps(2);
    assert!(
        h.query_by_label("Кінотеатр увімкнено. Щоб переставляти монітори, вимкніть його.")
            .is_none()
    );
}

#[test]
fn a_monitor_in_a_hand_is_not_moved_from_the_window() {
    let (mut h, handle) = editor();
    handle.hold(0, 2, true);
    h.run_steps(3);
    press(&mut h, "Prostir-2");
    h.get_by_label(
        "Цей монітор зараз у руці в шоломі. Його можна переставити, коли його відпустять.",
    );
    focus_tile(&mut h, "Prostir-2");
    h.key_press(Key::ArrowRight);
    h.run_steps(3);
    assert!(placed(&handle.calls()).is_empty());
    // The hand lets go: it can be moved again.
    handle.hold(0, 2, false);
    h.run_steps(3);
    h.key_press(Key::ArrowRight);
    h.run_steps(3);
    assert_eq!(placed(&handle.calls()).len(), 1);
}

#[test]
fn what_the_headset_refuses_is_said_under_the_map() {
    let (mut h, handle) = editor();
    focus_tile(&mut h, "Prostir-2");
    handle.refuse_next(ClientError::Refused {
        code: prostir_window::api::ApiError::Stale,
        message: "Монітор перемістили.".into(),
    });
    h.key_press(Key::ArrowRight);
    h.run_steps(3);
    h.get_by_label("Монітор щойно перемістили в шоломі. Вигляд оновлено, спробуйте ще раз.");
    // The generic notice is not shown as well, and the ghost is gone.
    assert!(h.query_by_label_contains("Не вдалося").is_none());
    assert_eq!(h.state().ui.edit.asked((0, 2)), None);
    // The next ask clears it.
    h.key_press(Key::ArrowRight);
    h.run_steps(3);
    assert!(h.query_by_label_contains("щойно перемістили").is_none());
    handle.refuse_next(ClientError::Refused {
        code: prostir_window::api::ApiError::Busy,
        message: String::new(),
    });
    h.key_press(Key::ArrowRight);
    h.run_steps(3);
    h.get_by_label("Зараз не можна: монітор у руці або увімкнено кінотеатр.");
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert!(h.query_by_label_contains("Зараз не можна").is_none());
}

#[test]
fn a_monitor_moved_in_the_headset_is_moved_on_the_map() {
    let (mut h, handle) = editor();
    let before = tile(&h, "Prostir-3").center();
    handle.hand_moves(0, 3, 20.0, 0.0);
    h.run_steps(3);
    assert!(tile(&h, "Prostir-3").center().x < before.x - 10.0);
}

#[test]
fn the_sliders_ask_when_let_go_and_in_the_units_a_person_reads() {
    let (mut h, handle) = editor();
    press(&mut h, "Prostir-2");
    // The monitor's distance and the whole arrangement's, and the monitor's diagonal.
    assert_eq!(h.get_all_by_label("1,5 м").count(), 2);
    h.get_by_label("54″");
    // A slider brought into view, then where it is.
    let slider = |h: &mut Win, name: &str, i: usize| {
        h.get_all_by_role_and_label(Role::Slider, name)
            .nth(i)
            .unwrap()
            .scroll_to_me();
        // The page scrolls smoothly.
        h.run_steps(40);
        h.get_all_by_role_and_label(Role::Slider, name)
            .nth(i)
            .unwrap()
            .rect()
    };
    // The selected monitor's distance: nothing is asked while the knob is held.
    let rect = slider(&mut h, "Відстань", 0);
    let from = egui::pos2(rect.left() + rect.width() * 0.2, rect.center().y);
    let to = egui::pos2(rect.left() + rect.width() * 0.6, rect.center().y);
    h.hover_at(from);
    h.run_steps(2);
    h.drag_at(from);
    h.run_steps(1);
    for i in 1..=8 {
        h.hover_at(from + (to - from) * (i as f32 / 8.0));
        h.run_steps(1);
    }
    assert!(handle.calls().is_empty(), "{:?}", handle.calls());
    release_at(&mut h, to);
    let calls = handle.calls();
    let [
        Request::PlaceAround {
            pc: 0,
            id: 2,
            yaw: None,
            pitch: None,
            distance_m: Some(d),
            width_m: None,
            ..
        },
    ] = calls[..]
    else {
        panic!("{calls:?}");
    };
    assert!(
        (1.0..4.0).contains(&d) && (d * 100.0).fract().abs() < 1e-6,
        "{d}"
    );
    // The headset keeps the size it looks: the width grew with the distance.
    let scene = handle.state().scene.unwrap();
    assert!((scene.monitors[1].distance_m - d).abs() < 1e-9);
    assert!(scene.monitors[1].width_m > 1.2);

    // The size is a diagonal in inches, asked as a width.
    let rect = slider(&mut h, "Розмір", 0);
    let at = egui::pos2(rect.left() + rect.width() * 0.5, rect.center().y);
    h.hover_at(at);
    h.run_steps(2);
    h.drag_at(at);
    h.run_steps(1);
    release_at(&mut h, at);
    let Some(Request::PlaceAround {
        distance_m: None,
        width_m: Some(width),
        ..
    }) = handle.calls().last().cloned()
    else {
        panic!("{:?}", handle.calls());
    };
    let scene = handle.state().scene.unwrap();
    assert!((scene.monitors[1].width_m - width).abs() < 1e-9);

    // The distance of all the monitors is the headset's one command.
    let rect = slider(&mut h, "Відстань", 1);
    let at = egui::pos2(rect.left() + rect.width() * 0.5, rect.center().y);
    h.hover_at(at);
    h.run_steps(2);
    h.drag_at(at);
    h.run_steps(1);
    release_at(&mut h, at);
    let Some(Request::Distance { distance_m }) = handle.calls().last().cloned() else {
        panic!("{:?}", handle.calls());
    };
    assert_eq!(handle.state().scene.unwrap().distance_m, distance_m);
}

#[test]
fn a_slider_moves_with_the_keys_and_asks_at_once() {
    let (mut h, handle) = editor();
    press(&mut h, "Prostir-2");
    h.get_all_by_role_and_label(Role::Slider, "Відстань")
        .next()
        .unwrap()
        .focus();
    h.run_steps(2);
    h.key_press(Key::ArrowRight);
    h.run_steps(3);
    let Some(Request::PlaceAround {
        distance_m: Some(d),
        ..
    }) = handle.calls().last().cloned()
    else {
        panic!("{:?}", handle.calls());
    };
    assert!((d - 1.6).abs() < 1e-9, "{d}");
}

#[test]
fn the_arrangement_settings_are_the_headsets_commands() {
    let (mut h, handle) = editor();
    let last = |h: &prostir_window::mock::MockHandle| h.calls().last().cloned();
    press_as(&mut h, Some(Role::RadioButton), "Стіна");
    assert_eq!(last(&handle), Some(Request::Preset { preset: 1 }));
    assert_eq!(handle.state().scene.unwrap().mode, SceneMode::Wall);
    press_as(&mut h, Some(Role::RadioButton), "Лежачи");
    assert_eq!(last(&handle), Some(Request::Preset { preset: 2 }));
    press_as(&mut h, Some(Role::RadioButton), "Навколо мене");
    assert_eq!(last(&handle), Some(Request::Preset { preset: 0 }));
    press_as(&mut h, Some(Role::RadioButton), "Сильний");
    assert_eq!(
        last(&handle),
        Some(Request::Curve {
            curve: SceneCurve::Strong
        })
    );
    press_as(&mut h, Some(Role::Switch), "Слідом за головою");
    assert_eq!(last(&handle), Some(Request::Follow { on: true }));
    press_as(&mut h, Some(Role::Switch), "Заблоковано");
    assert_eq!(last(&handle), Some(Request::Lock { on: true }));
    press_as(&mut h, Some(Role::Button), "Вирівняти");
    assert_eq!(last(&handle), Some(Request::LineUp));
    press_as(&mut h, Some(Role::Button), "Перед собою");
    assert_eq!(last(&handle), Some(Request::Recenter));
    let scene = handle.state().scene.unwrap();
    assert!(scene.follow && scene.locked && scene.curve == SceneCurve::Strong);
}

#[test]
fn reset_asks_first() {
    let (mut h, handle) = editor();
    let calls = handle.calls().len();
    press_as(&mut h, Some(Role::Button), "Скинути");
    h.get_by_label(
        "Скинути розстановку? Монітори стануть перед вами за розкладкою, стандартного розміру.",
    );
    assert_eq!(handle.calls().len(), calls);
    press(&mut h, "Скасувати");
    assert!(h.query_by_label_contains("Скинути розстановку").is_none());
    assert_eq!(handle.calls().len(), calls);
    press_as(&mut h, Some(Role::Button), "Скинути");
    press_as(&mut h, Some(Role::Button), "Скинути");
    assert_eq!(handle.calls().last(), Some(&Request::ResetArrangement));
    assert!(h.query_by_label_contains("Скинути розстановку").is_none());
}

#[test]
fn a_headset_without_curved_monitors_has_no_curve_to_choose() {
    let mock = Mock::connected()
        .with_scene()
        .edit(|s| s.scene.as_mut().unwrap().curves = false);
    let (mut h, handle) = window(mock, Setup::default());
    open(&mut h, Page::Monitors);
    h.get_by_label("Цей шолом не малює вигнуті монітори.");
    press_as(&mut h, Some(Role::RadioButton), "Легкий");
    assert!(handle.calls().is_empty());
}

#[test]
fn with_no_headset_the_last_arrangement_is_shown_and_nothing_changes() {
    let mock = Mock::waiting().with_scene();
    let (mut h, handle) = window(mock, Setup::default());
    open(&mut h, Page::Monitors);
    assert!(h.state().ui.arc_view);
    h.get_by_label("Шолом не підключено. Розстановку видно, змінити не можна.");
    for name in ["Prostir-1", "Prostir-2", "Prostir-3", "Office 1"] {
        h.get_by_role_and_label(Role::Button, name);
    }
    focus_tile(&mut h, "Prostir-2");
    h.key_press(Key::ArrowRight);
    h.run_steps(3);
    let at = tile(&h, "Prostir-3").center();
    drag(&mut h, at, at + egui::vec2(30.0, 0.0));
    press_as(&mut h, Some(Role::RadioButton), "Стіна");
    press_as(&mut h, Some(Role::Switch), "Слідом за головою");
    press_as(&mut h, Some(Role::Button), "Вирівняти");
    assert!(handle.calls().is_empty(), "{:?}", handle.calls());
}

#[test]
fn a_headset_that_does_not_show_its_arrangement_greys_the_editor_and_says_so() {
    let (mut h, handle) = window(Mock::connected(), Setup::default());
    h.state_mut().ui.arc_view = true;
    open(&mut h, Page::Monitors);
    h.get_by_label("Цей шолом не дає ПК змінювати його розстановку. Оновіть Prostir у шоломі.");
    press_as(&mut h, Some(Role::RadioButton), "Стіна");
    press_as(&mut h, Some(Role::Switch), "Кінотеатр");
    assert!(handle.calls().is_empty());
    // And with no headset at all, when it will come.
    let (mut h, _) = window(Mock::waiting(), Setup::default());
    h.state_mut().ui.arc_view = true;
    open(&mut h, Page::Monitors);
    h.get_by_label("З'явиться, коли шолом підключиться.");
}

#[test]
fn the_desktops_map_does_not_move_monitors_while_the_headset_arranges_them() {
    let (mut h, handle) = window(Mock::connected(), Setup::default());
    open(&mut h, Page::Monitors);
    h.get_by_label("Поки шолом підключено, розстановку задає він. Щоб змінити її, перейдіть на вигляд «Навколо вас».");
    focus_tile(&mut h, "Prostir-3");
    h.key_press(Key::ArrowDown);
    h.run_steps(3);
    assert!(handle.calls().is_empty(), "{:?}", handle.calls());
    // It can still be selected there.
    press(&mut h, "Prostir-2");
    assert_eq!(h.state().ui.selected, Some(2));
}

/// While the headset has not answered, the next ask waits and replaces the one that
/// waits: of three presses, the first goes at once and the other two go as one.
#[test]
fn one_ask_is_in_flight_and_the_next_replaces_the_one_that_waits() {
    let mock = Mock::connected().with_scene();
    let handle = mock.handle();
    handle.hold_answers(true);
    let (mut h, _) = window(
        mock,
        Setup {
            threaded: true,
            ..Setup::default()
        },
    );
    let wait = |h: &mut Win, until: &dyn Fn(&Win) -> bool| {
        for _ in 0..400 {
            h.run_steps(1);
            if until(h) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("it did not come: {:?}", handle.calls());
    };
    wait(&mut h, &|h| {
        h.state().state().is_some_and(|s| s.scene.is_some())
    });
    open(&mut h, Page::Monitors);
    focus_tile(&mut h, "Prostir-2");
    h.key_press(Key::ArrowRight);
    wait(&mut h, &|_| placed(&handle.calls()).len() == 1);
    h.key_press(Key::ArrowRight);
    h.run_steps(2);
    h.key_press(Key::ArrowRight);
    h.run_steps(2);
    assert_eq!(placed(&handle.calls()).len(), 1, "one in flight");
    // The ghost is where the last ask wants the monitor, and the next key goes on from there.
    near(h.state().ui.edit.asked((0, 2)).unwrap().yaw, 3.0);
    handle.hold_answers(false);
    wait(&mut h, &|_| placed(&handle.calls()).len() == 2);
    let calls = handle.calls();
    let asks = placed(&calls);
    let Request::PlaceAround { yaw, .. } = asks[1] else {
        panic!();
    };
    assert_eq!(*yaw, Some(3.0));
    wait(&mut h, &|h| h.state().ui.edit.asked((0, 2)).is_none());
    assert_eq!(handle.state().scene.unwrap().monitors[1].yaw, 3.0);
}

#[test]
fn an_empty_spot_of_the_map_moves_the_view_and_a_double_click_brings_it_back() {
    let (mut h, handle) = editor();
    let before = tile(&h, "Prostir-2").center();
    let map = h.get_by_role_and_label(Role::Image, "Навколо вас").rect();
    // Below the monitors, where nothing is.
    let from = egui::pos2(map.left() + 80.0, map.bottom() - 60.0);
    drag(&mut h, from, from + egui::vec2(25.0, -10.0));
    let moved = tile(&h, "Prostir-2").center();
    assert!(
        (moved.x - before.x - 25.0).abs() < 1.5,
        "{moved:?} from {before:?}"
    );
    assert!(
        (moved.y - before.y + 10.0).abs() < 1.5,
        "{moved:?} from {before:?}"
    );
    assert!(handle.calls().is_empty());
    h.hover_at(from);
    h.run_steps(2);
    for _ in 0..2 {
        h.drag_at(from);
        h.run_steps(1);
        release_at(&mut h, from);
    }
    let back = tile(&h, "Prostir-2").center();
    assert!((back - before).length() < 1.5, "{back:?} from {before:?}");
}

/// A service that gives no edges for a monitor still has it on the map, as a flat face.
#[test]
fn a_monitor_with_no_edges_is_still_drawn() {
    let mock = Mock::connected().with_scene().edit(|s| {
        for m in &mut s.scene.as_mut().unwrap().monitors {
            m.seen = prostir_window::api::Edges::default();
        }
    });
    let (mut h, _) = window(mock, Setup::default());
    open(&mut h, Page::Monitors);
    let (a, b) = (tile(&h, "Prostir-1"), tile(&h, "Prostir-2"));
    assert!(a.width() > 20.0 && b.width() > 20.0 && a.right() < b.left() + 8.0);
}

#[test]
fn a_headset_that_is_slow_to_answer_is_said_to_be_slow_and_then_is_not() {
    let mock = Mock::connected().with_scene();
    let handle = mock.handle();
    handle.hold_answers(true);
    let (mut h, _) = window(
        mock,
        Setup {
            threaded: true,
            // A second of the window's time in every frame.
            step: 1.0,
            ..Setup::default()
        },
    );
    let wait = |h: &mut Win, until: &dyn Fn(&Win) -> bool| {
        for _ in 0..400 {
            h.run_steps(1);
            if until(h) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("it did not come: {:?}", handle.calls());
    };
    wait(&mut h, &|h| {
        h.state().state().is_some_and(|s| s.scene.is_some())
    });
    open(&mut h, Page::Monitors);
    focus_tile(&mut h, "Prostir-2");
    h.key_press(Key::ArrowRight);
    wait(&mut h, &|_| placed(&handle.calls()).len() == 1);
    assert!(h.query_by_label("Шолом не відповідає.").is_none());
    h.run_steps(6);
    h.get_by_label("Шолом не відповідає.");
    handle.hold_answers(false);
    wait(&mut h, &|h| {
        h.query_by_label("Шолом не відповідає.").is_none()
    });
}

/// A monitor clicked on the map has the keyboard: the arrow keys move it, as they move
/// the one reached with Tab.
#[test]
fn a_monitor_that_was_clicked_is_moved_with_the_arrow_keys() {
    let (mut h, handle) = editor();
    press(&mut h, "Prostir-3");
    h.run_steps(3);
    h.key_press(Key::ArrowUp);
    h.run_steps(3);
    let calls = handle.calls();
    let [
        Request::PlaceAround {
            id: 3,
            yaw: Some(yaw),
            pitch: Some(pitch),
            ..
        },
    ] = placed(&calls)[..]
    else {
        panic!("{calls:?}");
    };
    assert_eq!((*yaw, *pitch), (33.0, 1.0));
}

/// The pointer is down on `name` and has moved by `by`, not let go: where it began and
/// where it is.
fn hold_monitor(h: &mut Win, name: &str, by: egui::Vec2) -> (egui::Pos2, egui::Pos2) {
    let from = tile(h, name).center();
    h.hover_at(from);
    h.run_steps(2);
    h.drag_at(from);
    h.run_steps(1);
    for i in 1..=6 {
        h.hover_at(from + by * (i as f32 / 6.0));
        h.run_steps(1);
    }
    (from, from + by)
}

#[test]
fn a_monitor_held_goes_back_and_asks_nothing_when_the_headset_goes_meanwhile() {
    let (mut h, handle) = editor();
    let (_, to) = hold_monitor(&mut h, "Prostir-3", egui::vec2(30.0, -20.0));
    assert!(h.state().ui.map.holding());
    handle.change(|s| s.scene.as_mut().unwrap().live = false);
    h.run_steps(3);
    assert!(!h.state().ui.map.holding(), "the preview is back");
    release_at(&mut h, to);
    assert!(placed(&handle.calls()).is_empty(), "{:?}", handle.calls());
}

#[test]
fn a_monitor_held_goes_back_and_asks_nothing_when_cinema_comes_on_meanwhile() {
    let (mut h, handle) = editor();
    let (_, to) = hold_monitor(&mut h, "Prostir-3", egui::vec2(30.0, -20.0));
    handle.change(|s| s.scene.as_mut().unwrap().cinema = true);
    h.run_steps(3);
    assert!(!h.state().ui.map.holding());
    release_at(&mut h, to);
    assert!(placed(&handle.calls()).is_empty(), "{:?}", handle.calls());
}

#[test]
fn a_monitor_held_goes_back_and_asks_nothing_when_a_hand_takes_it_meanwhile() {
    let (mut h, handle) = editor();
    let (_, to) = hold_monitor(&mut h, "Prostir-3", egui::vec2(30.0, -20.0));
    handle.hold(0, 3, true);
    h.run_steps(3);
    assert!(!h.state().ui.map.holding());
    release_at(&mut h, to);
    assert!(placed(&handle.calls()).is_empty(), "{:?}", handle.calls());
}

#[test]
fn escape_while_a_monitor_is_held_puts_it_back_and_asks_nothing() {
    let (mut h, handle) = editor();
    let (_, to) = hold_monitor(&mut h, "Prostir-3", egui::vec2(30.0, -20.0));
    assert!(h.state().ui.map.holding());
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert!(!h.state().ui.map.holding());
    release_at(&mut h, to);
    assert!(placed(&handle.calls()).is_empty(), "{:?}", handle.calls());
    // The next drag is a drag like any other.
    let at = tile(&h, "Prostir-3").center();
    drag(&mut h, at, at + egui::vec2(30.0, 0.0));
    assert_eq!(placed(&handle.calls()).len(), 1);
}

#[test]
fn how_to_move_monitors_is_told_only_where_they_can_be_moved() {
    let hint = "Перетягніть монітор або виберіть його й рухайте стрілками";
    let (h, _) = editor();
    h.get_by_label_contains(hint);
    let cinema = Mock::connected()
        .with_scene()
        .edit(|s| s.scene.as_mut().unwrap().cinema = true);
    let (mut h, _) = window(cinema, Setup::default());
    open(&mut h, Page::Monitors);
    assert!(h.query_by_label_contains(hint).is_none());
    let (mut h, _) = window(Mock::waiting().with_scene(), Setup::default());
    open(&mut h, Page::Monitors);
    assert!(h.query_by_label_contains(hint).is_none());
}

#[test]
fn a_request_the_headset_does_not_do_is_tried_again_when_the_headset_stands_otherwise() {
    let (mut h, handle) = editor();
    let lacks = "Цей шолом не дає ПК змінювати його розстановку. Оновіть Prostir у шоломі.";
    focus_tile(&mut h, "Prostir-2");
    handle.refuse_next(ClientError::Refused {
        code: prostir_window::api::ApiError::Unsupported,
        message: String::new(),
    });
    h.key_press(Key::ArrowRight);
    h.run_steps(3);
    h.get_by_label(lacks);
    let asked = placed(&handle.calls()).len();
    h.key_press(Key::ArrowRight);
    h.run_steps(3);
    assert_eq!(
        placed(&handle.calls()).len(),
        asked,
        "nothing asked while it is not done"
    );
    // Another scene from the headset: the move is open again.
    handle.hold(0, 3, false);
    h.run_steps(3);
    assert!(h.query_by_label(lacks).is_none());
    h.key_press(Key::ArrowRight);
    h.run_steps(3);
    assert_eq!(placed(&handle.calls()).len(), asked + 1);
}

/// A monitor asked to go over the back of the user is shown there on the side it was
/// taken to, and the view does not zoom out after it before the headset has answered.
#[test]
fn a_ghost_does_not_zoom_the_view_out() {
    let (mut h, handle) = editor();
    handle.hand_moves(0, 3, 170.0, 0.0);
    h.run_steps(3);
    let before = tile(&h, "Prostir-2");
    h.state_mut().ui.edit.ask(
        Request::PlaceAround {
            pc: 0,
            id: 3,
            seen: None,
            yaw: Some(-170.0),
            pitch: Some(0.0),
            distance_m: None,
            width_m: None,
        },
        0.0,
    );
    h.run_steps(3);
    assert_eq!(tile(&h, "Prostir-2"), before);
}

#[test]
fn reset_asks_with_the_keyboard_on_its_button_and_the_question_does_not_outlive_the_view() {
    let (mut h, handle) = editor();
    press_as(&mut h, Some(Role::Button), "Скинути");
    h.run_steps(3);
    let question =
        "Скинути розстановку? Монітори стануть перед вами за розкладкою, стандартного розміру.";
    h.get_by_label(question);
    // The keyboard is on the button that confirms.
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(handle.calls().last(), Some(&Request::ResetArrangement));
    assert!(h.query_by_label(question).is_none());
    // Asked and left: another page, and the other view, close it.
    press_as(&mut h, Some(Role::Button), "Скинути");
    press_as(&mut h, Some(Role::Tab), "Огляд");
    press_as(&mut h, Some(Role::Tab), "Монітори");
    assert!(h.query_by_label(question).is_none());
    press_as(&mut h, Some(Role::Button), "Скинути");
    press_as(&mut h, Some(Role::RadioButton), "Пласка");
    press_as(&mut h, Some(Role::RadioButton), "Навколо вас");
    assert!(h.query_by_label(question).is_none());
}
