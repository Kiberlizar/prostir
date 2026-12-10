//! The Headsets page: pairing, the headsets paired and what each is allowed.

use crate::common::{Setup, open, press, press_as, window};
use eframe::egui::{self, Key, Role};
use egui_kittest::kittest::Queryable;
use prostir_window::api::Request;
use prostir_window::app::Page;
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
