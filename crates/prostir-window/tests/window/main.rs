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

use common::{Setup, open, press, press_as, window};
use eframe::egui::{self, Key, Role};
use egui_kittest::kittest::Queryable;
use prostir_window::api::{ClientError, Counting, Request};
use prostir_window::app::{Conn, Page, Start};
use prostir_window::mock::Mock;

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
