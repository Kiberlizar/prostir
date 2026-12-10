//! The Look page: theme, palette and language, and the theme file.

use crate::common::{Setup, open, press, window};
use eframe::egui::Role;
use egui_kittest::kittest::Queryable;
use prostir_window::api::ThemeMode;
use prostir_window::app::{Conn, Page};
use prostir_window::mock::Mock;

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
