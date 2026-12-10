//! The first run page: the steps until a headset is paired.

use crate::common::{Setup, press, window};
use eframe::egui::Key;
use egui_kittest::kittest::Queryable;
use prostir_window::api::Request;
use prostir_window::app::Page;
use prostir_window::mock::Mock;

#[test]
fn going_on_in_the_first_run_opens_pairing() {
    let (mut h, handle) = window(Mock::no_headsets(), Setup::default());
    assert_eq!(h.state().ui.page, Page::FirstRun);
    press(&mut h, "Далі");
    assert_eq!(handle.calls(), [Request::PairNewHeadset]);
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
