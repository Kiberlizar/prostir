//! The window driven by name and by keyboard, the way a screen reader or a keyboard
//! user would, on the mock service. Nothing is drawn, so no graphics card is needed.

// The pictures test shares `tests/common/` with this program, so it stays where it is.
#[path = "../common/mod.rs"]
mod common;

use common::{Setup, drag, open, press, press_as, release_at, window};
use eframe::egui::{self, Key, Role};
use egui_kittest::kittest::{NodeT, Queryable};
use prostir_window::api::{
    ClientError, Counting, Phase, Request, SceneCurve, SceneMode, ThemeMode,
};
use prostir_window::app::{Conn, Page, Start};
use prostir_window::mock::Mock;

#[test]
fn pairing_by_name_and_keyboard() {
    // As step 6.8 brings it: pairing opened from the window.
    let mock = Mock::connected()
        .pairing()
        .edit(|s| s.pairing = None)
        .live();
    let (mut h, handle) = window(mock, Setup::default());
    open(&mut h, Page::Headsets);
    press(&mut h, "Сполучити новий шолом");
    assert_eq!(handle.calls(), [Request::PairNewHeadset]);
    assert!(h.query_by_label("Зупинити сполучення").is_some());
    let left = h.state().ui.pair.ends - h.ctx.input(|i| i.time);
    assert!((170.0..=180.0).contains(&left), "{left}");

    // The headset shows a code; it is typed here and sent with Enter.
    let (mut h, handle) = window(Mock::connected().pairing(), Setup::default());
    open(&mut h, Page::Headsets);
    h.get_by_label("Код із шолома").focus();
    h.run_steps(1);
    h.get_by_label("Код із шолома").type_text("48a2 913");
    h.run_steps(2);
    assert_eq!(h.state().ui.code, "482913");
    h.key_press(Key::Enter);
    h.run_steps(4);
    assert_eq!(
        handle.calls(),
        [Request::PairingCode {
            code: "482913".into()
        }]
    );
    // Pairing closed with a new headset: the window says who was paired.
    assert!(handle.state().pairing.is_none());
    h.get_by_label("Quest 3S (2) сполучено. Далі він підключатиметься сам.");
    assert_eq!(handle.state().headsets.len(), 3);
}

/// A headset pairs while pairing is open: the window names it, and its attempt can be
/// stopped with pairing left open for another headset.
#[test]
fn the_headset_pairing_is_named_and_can_be_stopped() {
    let (mut h, handle) = window(Mock::connected().pairing(), Setup::default());
    open(&mut h, Page::Headsets);
    h.get_by_label("Quest 3S зараз сполучається.");
    press(&mut h, "Зупинити цю спробу");
    assert_eq!(handle.calls(), [Request::StopPairingAttempt]);
    let pairing = handle.state().pairing.expect("pairing stays open");
    assert_eq!(pairing.headset, None);
    assert!(h.query_by_label("Quest 3S зараз сполучається.").is_none());
    assert!(h.query_by_label("Зупинити сполучення").is_some());
}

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

#[test]
fn forgetting_a_headset_asks_first() {
    let (mut h, handle) = window(Mock::connected(), Setup::default());
    open(&mut h, Page::Headsets);
    press(&mut h, "Забути Quest 3S");
    assert!(handle.calls().is_empty());
    h.get_by_label("Скасувати");
    press(&mut h, "Забути Quest 3S");
    assert_eq!(
        handle.calls(),
        [Request::ForgetHeadset {
            headset: "c81e07".into()
        }]
    );
}

/// A headset that tried to use the mouse without the right: the window asks, and
/// allowing it sends the right; the switch takes it back.
#[test]
fn a_headset_is_allowed_the_mouse_and_keyboard() {
    let mock = Mock::connected().edit(|s| {
        s.headsets.truncate(1);
        s.headsets[0].rights.retain(|r| r != "input");
        s.headsets[0].asks_input = true;
    });
    let (mut h, handle) = window(mock, Setup::default());
    open(&mut h, Page::Headsets);
    h.get_by_label("Quest 3 хоче керувати мишею й клавіатурою на цьому ПК. Дозволити?");
    h.get_by_label("Не зараз");
    press(&mut h, "Дозволити");
    let allowed = Request::SetInput {
        headset: "5f2a9c".into(),
        on: true,
    };
    assert_eq!(handle.calls(), [allowed]);
    h.run_steps(4);
    assert!(h.query_by_label("Не зараз").is_none(), "answered");
    press_as(&mut h, Some(Role::Switch), "Керування мишею й клавіатурою");
    assert_eq!(
        handle.calls().last(),
        Some(&Request::SetInput {
            headset: "5f2a9c".into(),
            on: false
        })
    );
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

#[test]
fn the_pages_are_reached_with_the_keyboard() {
    let (mut h, _) = window(Mock::connected(), Setup::default());
    // Tab from nothing lands on the first page in the sidebar, then the next.
    h.key_press(Key::Tab);
    h.run_steps(1);
    assert!(h.get_by_role_and_label(Role::Tab, "Огляд").is_focused());
    h.key_press(Key::Tab);
    h.run_steps(1);
    assert!(h.get_by_role_and_label(Role::Tab, "Монітори").is_focused());
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state().ui.page, Page::Monitors);
    h.key_press(Key::Tab);
    h.key_press(Key::Tab);
    h.run_steps(1);
    assert!(h.get_by_role_and_label(Role::Tab, "Звук").is_focused());
    h.key_press(Key::Space);
    h.run_steps(2);
    assert_eq!(h.state().ui.page, Page::Sound);
}

#[test]
fn the_look_is_chosen_and_kept_by_the_service() {
    let (mut h, handle) = window(Mock::connected(), Setup::default());
    open(&mut h, Page::Look);
    press(&mut h, "Світла");
    press(&mut h, "Нейтральна");
    // More than four languages are a list that opens: open it, then pick.
    h.get_by_role(Role::ComboBox).click();
    h.run_steps(2);
    press(&mut h, "English");
    let window = handle.state().window;
    assert_eq!(window.theme, ThemeMode::Light);
    assert_eq!(window.palette, "graphite");
    assert_eq!(window.language.as_deref(), Some("en"));
    // The window follows: the texts are English now.
    h.get_by_label("Theme");
}

/// A look chosen while Prostir does not run holds for the window, and once Prostir
/// starts it is kept there too, not replaced by the look Prostir had.
#[test]
fn a_look_chosen_before_prostir_runs_is_kept_once_it_does() {
    let (mut h, handle) = window(Mock::not_running(), Setup::default());
    open(&mut h, Page::Look);
    press(&mut h, "Світла");
    assert_eq!(h.state().look().theme, ThemeMode::Light);
    handle.set_running(true);
    h.run_steps(4);
    assert!(matches!(h.state().conn, Conn::Live { .. }));
    assert_eq!(h.state().look().theme, ThemeMode::Light);
    assert_eq!(handle.state().window.theme, ThemeMode::Light);
}

/// A look chosen before Prostir ran, then another once it answers: the later one
/// holds, never the earlier one sent again.
#[test]
fn the_look_chosen_last_holds() {
    let (mut h, handle) = window(Mock::not_running(), Setup::default());
    open(&mut h, Page::Look);
    press(&mut h, "Світла");
    handle.set_running_quietly(true);
    press(&mut h, "Темна");
    handle.set_running(true);
    h.run_steps(4);
    assert!(matches!(h.state().conn, Conn::Live { .. }));
    assert_eq!(handle.state().window.theme, ThemeMode::Dark);
    assert_eq!(h.state().look().theme, ThemeMode::Dark);
}

#[test]
fn starting_prostir_from_the_window() {
    let setup = Setup::default();
    let starts = setup.starts.clone();
    let (mut h, handle) = window(Mock::not_running(), setup);
    assert!(matches!(h.state().conn, Conn::Absent { .. }));
    press(&mut h, "Запустити Prostir");
    assert_eq!(*starts.lock().unwrap(), 1);
    assert!(matches!(
        h.state().conn,
        Conn::Absent {
            start: Start::Waiting { .. },
            ..
        }
    ));
    h.get_by_label("Запуск Prostir");
    handle.set_running(true);
    h.run_steps(2);
    assert!(matches!(h.state().conn, Conn::Live { .. }));
    // And it going away again.
    handle.set_running(false);
    h.run_steps(2);
    // In the sidebar and on the page.
    assert_eq!(h.get_all_by_label("Prostir не запущено").count(), 2);
}

#[test]
fn starting_gives_up_after_ten_seconds() {
    let (mut h, _) = window(
        Mock::not_running(),
        Setup {
            step: 0.5,
            ..Setup::default()
        },
    );
    press(&mut h, "Запустити Prostir");
    h.run_steps(18);
    assert!(matches!(
        h.state().conn,
        Conn::Absent {
            start: Start::Waiting { .. },
            ..
        }
    ));
    h.run_steps(4);
    assert!(matches!(
        h.state().conn,
        Conn::Absent {
            start: Start::TimedOut,
            ..
        }
    ));
    h.get_by_label("Prostir не запустився");
}

#[test]
fn a_prostir_that_runs_already_is_not_started_again() {
    let setup = Setup {
        started: prostir_window::app::Started::AlreadyRunning,
        ..Setup::default()
    };
    let (mut h, handle) = window(Mock::not_running(), setup);
    press(&mut h, "Запустити Prostir");
    h.get_by_label("Ця версія Prostir старіша за вікно");
    assert!(h.query_by_label("Запустити Prostir").is_none());
    // Once it answers, "Try again" finds it.
    handle.set_running_quietly(true);
    press(&mut h, "Спробувати ще раз");
    assert!(matches!(h.state().conn, Conn::Live { .. }));
}

#[test]
fn the_code_can_be_pasted() {
    let (mut h, handle) = window(Mock::connected().pairing(), Setup::default());
    open(&mut h, Page::Headsets);
    h.get_by_label("Код із шолома").focus();
    h.run_steps(1);
    h.event(egui::Event::Paste("482 913\n".into()));
    h.run_steps(2);
    assert_eq!(h.state().ui.code, "482913");
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(
        handle.calls(),
        [Request::PairingCode {
            code: "482913".into()
        }]
    );
}

#[test]
fn a_theme_font_that_is_not_a_font_does_not_stop_the_window() {
    let dir = std::env::temp_dir().join(format!("prostir-window-font-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let text = dir.join("words.ttf");
    std::fs::write(&text, "not a font at all").unwrap();
    let path = dir.join("window-theme.toml");
    std::fs::write(
        &path,
        format!(
            "[type]\nfont = '{}'\nfont_medium = '{}'\n",
            text.display(),
            dir.display()
        ),
    )
    .unwrap();
    let (mut h, _) = window(
        Mock::connected(),
        Setup {
            theme_file: path.clone(),
            ..Setup::default()
        },
    );
    open(&mut h, Page::Look);
    assert_eq!(h.get_all_by_label_contains("шрифт не читається").count(), 2);
    // The same when the file changes while the window is open.
    std::fs::write(&path, format!("[type]\nfont = '{}'\n", dir.display())).unwrap();
    h.state_mut().ui.page = Page::Overview;
    h.run_steps(90);
    open(&mut h, Page::Look);
    assert_eq!(h.get_all_by_label_contains("шрифт не читається").count(), 1);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn going_on_in_the_first_run_opens_pairing() {
    let (mut h, handle) = window(Mock::no_headsets(), Setup::default());
    assert_eq!(h.state().ui.page, Page::FirstRun);
    press(&mut h, "Далі");
    assert_eq!(handle.calls(), [Request::PairNewHeadset]);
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
fn a_service_that_does_not_answer_is_asked_again() {
    let mock = Mock::connected();
    mock.handle().set_silent(true);
    let (mut h, handle) = window(mock, Setup::default());
    assert_eq!(h.get_all_by_label("Prostir не відповідає").count(), 2);
    assert!(h.query_by_label("Запустити Prostir").is_none());
    handle.set_silent(false);
    press(&mut h, "Спробувати ще раз");
    assert!(matches!(h.state().conn, Conn::Live { .. }));
}

#[test]
fn the_first_run_says_when_pairing_is_closed() {
    let (mut h, handle) = window(Mock::no_headsets(), Setup::default());
    h.state_mut().ui.fr_step = 1;
    h.run_steps(3);
    h.get_by_label("Сполучення закрито, тож новий шолом не знайде цей ПК.");
    assert!(h.query_by_label("Пошук шолома в мережі").is_none());
    press(&mut h, "Відкрити знову");
    assert_eq!(handle.calls(), [Request::PairNewHeadset]);
}

#[test]
fn a_new_theme_file_pins_nothing() {
    let dir = std::env::temp_dir().join(format!("prostir-window-new-{}", std::process::id()));
    let path = dir.join("window-theme.toml");
    let (mut h, _) = window(
        Mock::connected(),
        Setup {
            theme_file: path.clone(),
            ..Setup::default()
        },
    );
    open(&mut h, Page::Look);
    press(&mut h, "Створити файл");
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("format = 1"));
    h.run_steps(90);
    // The file is in use, clean, and the palette still changes the colours.
    h.get_by_label("Застосовано. Зміни у файлі видно одразу, перезапуск не потрібен.");
    press(&mut h, "Нейтральна");
    h.run_steps(30);
    let graphite =
        prostir_window::theme::Theme::builtin(prostir_window::theme::PaletteName::Graphite);
    assert_eq!(h.state().theme().dark, graphite.dark);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn tab_meets_back_before_next_as_seen() {
    let (mut h, _) = window(Mock::no_headsets(), Setup::default());
    h.state_mut().ui.fr_step = 1;
    h.run_steps(3);
    let back = h.get_by_label("Назад").rect();
    let next = h.get_by_label("Далі").rect();
    assert!(back.right() < next.left(), "Back is left of Next");
    h.get_by_label("Назад").focus();
    h.run_steps(1);
    h.key_press(Key::Tab);
    h.run_steps(1);
    assert!(h.get_by_label("Далі").is_focused());
}

#[test]
fn pairing_this_prostir_does_not_open_says_what_to_do_instead() {
    let (mut h, handle) = window(Mock::connected(), Setup::default());
    open(&mut h, Page::Headsets);
    press(&mut h, "Сполучити новий шолом");
    assert_eq!(handle.calls(), [Request::PairNewHeadset]);
    // No failure: the button gives way to what to do.
    assert!(h.query_by_label_contains("Не вдалося").is_none());
    assert!(h.query_by_label("Сполучити новий шолом").is_none());
    h.get_by_label_contains("ПК покаже тут код");
}

#[test]
fn a_code_shown_on_the_pc_has_no_countdown_and_never_runs_out() {
    let (mut h, handle) = window(Mock::connected().pc_code("482913"), Setup::default());
    open(&mut h, Page::Headsets);
    h.get_by_label("Введіть цей код у шоломі:");
    h.get_by_label("482 913");
    assert!(h.query_by_label_contains("ще ").is_none(), "no countdown");
    // The code goes away (paired with another headset or closed): no "time is over".
    handle.change(|s| s.pairing = None);
    h.run_steps(3);
    assert!(h.query_by_label_contains("Час сполучення минув").is_none());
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
fn an_older_prostir_is_told_apart_from_none() {
    let mock = Mock::connected();
    mock.handle().set_old(true);
    let (mut h, handle) = window(mock, Setup::default());
    h.get_by_label("Ця версія Prostir старіша за вікно");
    assert!(h.query_by_label("Запустити Prostir").is_none());
    h.get_by_label("Prostir старіший за це вікно");
    handle.set_old(false);
    press(&mut h, "Спробувати ще раз");
    assert!(matches!(h.state().conn, Conn::Live { .. }));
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

/// A monitor that could not be made: the overview names it once, its reason a
/// sentence of its own before the rest.
#[test]
fn a_failed_monitor_is_named_once() {
    let mock = Mock::failed_monitor().edit(|s| {
        let d = s
            .displays
            .iter_mut()
            .find(|d| d.name == "Prostir-4")
            .unwrap();
        d.failure.as_mut().unwrap().text = "2560x1440 більше, ніж шолом декодує в HEVC".into();
    });
    let (mut h, _handle) = window(mock, Setup::default());
    open(&mut h, Page::Overview);
    h.get_by_label(
        "Prostir-4: 2560x1440 більше, ніж шолом декодує в HEVC. Решта моніторів працює.",
    );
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

/// "Вийти з Prostir" quits the whole program as the tray's "Quit" does; it is there
/// only while Prostir runs.
#[test]
fn the_window_quits_prostir() {
    let (mut h, handle) = window(Mock::connected(), Setup::default());
    press(&mut h, "Вийти з Prostir");
    assert_eq!(handle.calls(), [Request::Quit]);
    let (h, _) = window(Mock::not_running(), Setup::default());
    assert!(h.query_by_label("Вийти з Prostir").is_none());
}

/// Prostir quitting (the tray's "Quit", the desktop session ending) closes the window,
/// without the note that Prostir goes on.
#[test]
fn prostir_quitting_closes_the_window() {
    use egui_kittest::Harness;
    use prostir_window::App;
    use prostir_window::app::CloseNote;
    use prostir_window::instance::Presented;
    use std::sync::{Arc, Mutex};
    let said: Arc<Mutex<Vec<String>>> = Arc::default();
    let told = said.clone();
    let presented = Presented::default();
    let (mut h, _) = window(
        Mock::connected(),
        Setup {
            presented: Some(presented.clone()),
            close_note: Some(CloseNote {
                shown: std::env::temp_dir().join("prostir-no-such-dir/window-closed-note"),
                notify: Box::new(move |summary, _| {
                    told.lock().unwrap().push(summary.to_owned());
                    true
                }),
            }),
            ..Setup::default()
        },
    );
    let closes = |h: &Harness<'static, App>| {
        h.output().viewport_output[&egui::ViewportId::ROOT]
            .commands
            .contains(&egui::ViewportCommand::Close)
    };
    h.step();
    assert!(!closes(&h), "open while Prostir runs");
    presented.close();
    h.step();
    assert!(closes(&h));
    h.state_mut().window_closes();
    assert!(said.lock().unwrap().is_empty(), "no note: Prostir quit");
}

/// The first time the window closes while Prostir runs, a note says it goes on in the
/// tray and how to open the window again; never again after that.
#[test]
fn the_first_close_says_prostir_goes_on() {
    use prostir_window::app::CloseNote;
    use std::sync::{Arc, Mutex};
    let dir = std::env::temp_dir().join(format!("prostir-close-note-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let shown = dir.join("prostir/window-closed-note");
    let said: Arc<Mutex<Vec<String>>> = Arc::default();
    let note = |said: Arc<Mutex<Vec<String>>>| CloseNote {
        shown: shown.clone(),
        notify: Box::new(move |summary, body| {
            said.lock().unwrap().push(format!("{summary}: {body}"));
            true
        }),
    };
    let setup = || Setup {
        close_note: Some(note(said.clone())),
        ..Setup::default()
    };
    let (mut h, _) = window(Mock::not_running(), setup());
    h.state_mut().window_closes();
    assert!(said.lock().unwrap().is_empty(), "nothing goes on");
    let (mut h, _) = window(Mock::connected(), setup());
    h.state_mut().window_closes();
    assert_eq!(
        *said.lock().unwrap(),
        [
            "Prostir працює далі: Prostir працює далі у треї. Відкрити знову: значок Prostir у меню або в треї."
        ]
    );
    assert!(shown.exists());
    h.state_mut().window_closes();
    let (mut h, _) = window(Mock::connected(), setup());
    h.state_mut().window_closes();
    assert_eq!(said.lock().unwrap().len(), 1, "once only");
    let _ = std::fs::remove_dir_all(&dir);
}

/// "Count this PC among users?" on the first start: at the top of the first run and
/// the overview, with two equal answers and neither chosen, while the rest of the
/// window works. An answer is sent once and the question goes; the overview's
/// switch then shows the answer and changes it.
#[test]
fn the_counting_question_and_both_answers() {
    const QUESTION: &str = "Рахувати цей ПК серед користувачів Prostir?";
    const SWITCH: &str = "Рахувати цей ПК серед користувачів";
    let unasked = |s: &mut prostir_window::api::State| s.counting = Some(Counting::Unasked);
    for (answer, counting, other) in [
        ("Так, рахувати цей ПК", Counting::Yes, Counting::No),
        ("Ні, не рахувати цей ПК", Counting::No, Counting::Yes),
    ] {
        let (mut h, handle) = window(Mock::no_headsets().edit(unasked), Setup::default());
        assert_eq!(h.state().ui.page, Page::FirstRun);
        h.get_by_label(QUESTION);
        // Neither answer is favoured: buttons of the same size, Yes first, neither
        // focused; and the question comes before the page's own title.
        let yes = h.get_by_role_and_label(Role::Button, "Так, рахувати цей ПК");
        let no = h.get_by_role_and_label(Role::Button, "Ні, не рахувати цей ПК");
        assert_eq!(yes.rect().size(), no.rect().size());
        assert!(yes.rect().right() < no.rect().left());
        assert!(!yes.is_focused() && !no.is_focused());
        let question = h.get_by_label(QUESTION).rect();
        assert!(question.bottom() < h.get_by_label("Крок 1 з 4").rect().top());
        // The first run goes on meanwhile.
        press(&mut h, "Далі");
        assert_eq!(handle.calls(), [Request::PairNewHeadset]);
        h.get_by_label(QUESTION);
        // The overview asks too, and has no switch until the answer.
        open(&mut h, Page::Overview);
        h.get_by_label(QUESTION);
        assert!(h.query_by_role_and_label(Role::Switch, SWITCH).is_none());
        press(&mut h, answer);
        assert_eq!(
            handle.calls(),
            [Request::PairNewHeadset, Request::SetCounting { counting }]
        );
        assert_eq!(handle.state().counting, Some(counting));
        assert!(h.query_by_label(QUESTION).is_none());
        open(&mut h, Page::FirstRun);
        assert!(h.query_by_label(QUESTION).is_none());
        open(&mut h, Page::Overview);
        press_as(&mut h, Some(Role::Switch), SWITCH);
        assert_eq!(
            handle.calls().last(),
            Some(&Request::SetCounting { counting: other })
        );
    }
    // Where this build or run never counts, nothing is asked or shown; nor for an
    // answer this window does not know (an older Prostir's `true`).
    for counting in [None, Some(Counting::Other)] {
        let (mut h, _) = window(
            Mock::connected().edit(|s| s.counting = counting),
            Setup::default(),
        );
        open(&mut h, Page::Overview);
        assert!(h.query_by_label(QUESTION).is_none());
        assert!(h.query_by_role_and_label(Role::Switch, SWITCH).is_none());
    }
}

/// The question's link opens the privacy policy in the window's language.
#[test]
fn the_counting_question_links_the_privacy_policy() {
    let unasked = |s: &mut prostir_window::api::State| s.counting = Some(Counting::Unasked);
    let (mut h, handle) = window(
        Mock::connected().edit(unasked),
        Setup {
            language: "en",
            ..Setup::default()
        },
    );
    h.get_by_label("Count this PC among Prostir's users?");
    let link = h
        .get_by_role_and_label(Role::Link, "Privacy policy")
        .rect()
        .center();
    h.hover_at(link);
    h.run_steps(2);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: link,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    h.run_steps(1);
    let opened: Vec<String> = h
        .output()
        .platform_output
        .commands
        .iter()
        .filter_map(|c| match c {
            egui::OutputCommand::OpenUrl(u) => Some(u.url.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        opened,
        ["https://prostir.ishawyha.dev/privacy.html#counting"]
    );
    assert!(handle.calls().is_empty());
}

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

/// A language file that names its translators in a comment at the top: the Look page,
/// where the language is chosen, says who translated it; a language that names nobody
/// has no such line.
#[test]
fn the_translators_are_named_beside_the_language() {
    let dir = std::env::temp_dir().join(format!("prostir-window-credit-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("xx.ftl"),
        "# Translators: Anna Kowalska, Jan Nowak\nlanguage-name = Testish\n",
    )
    .unwrap();
    let (mut h, _) = window(
        Mock::connected(),
        Setup {
            language: "xx",
            lang_dirs: vec![dir.clone()],
            ..Setup::default()
        },
    );
    open(&mut h, Page::Look);
    h.get_by_label("Translation: Anna Kowalska, Jan Nowak");
    std::fs::remove_dir_all(&dir).unwrap();
    // Ukrainian, written by the authors, names nobody.
    let (mut h, _) = window(Mock::connected(), Setup::default());
    open(&mut h, Page::Look);
    assert_eq!(h.query_all_by_label_contains("Переклад:").count(), 0);
}
