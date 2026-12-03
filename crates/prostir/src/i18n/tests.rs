use super::*;
use std::path::PathBuf;

fn built_in(code: &str) -> Strings {
    Catalog::with_dirs(prostir_lang::BUILTIN, Vec::new()).load(code)
}

fn texts_with(dirs: Vec<PathBuf>) -> Texts {
    Texts::new(Catalog::with_dirs(prostir_lang::BUILTIN, dirs))
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("prostir-i18n-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Each language has every text, and the count picks the form.
#[test]
fn counts_take_their_plural_forms() {
    for (code, text) in prostir_lang::BUILTIN {
        let report = prostir_lang::check(prostir_lang::BUILTIN[0].1, text);
        assert!(report.is_clean(), "{code}: {report:?}");
    }
    let uk = built_in("uk");
    let at_most = |n: usize| uk.f("pc-limit-physical", &[("n", n.into())]);
    assert_eq!(at_most(1), "Щонайбільше 1 екран ПК");
    assert_eq!(at_most(2), "Щонайбільше 2 екрани ПК");
    assert_eq!(at_most(5), "Щонайбільше 5 екранів ПК");
    assert_eq!(at_most(21), "Щонайбільше 21 екран ПК");
    let streams = uk.f("pc-limit-streams", &[("n", 12.into())]);
    assert_eq!(streams, "Щонайбільше 12 екранів разом");
    let en = built_in("en");
    assert_eq!(
        en.f("pc-limit-monitors", &[("n", 1.into())]),
        "At most 1 monitor"
    );
    assert_eq!(
        en.f("pc-limit-windows", &[("n", 3.into())]),
        "At most 3 windows"
    );
}

/// The texts `t` renders up front come out whole in each language: Fluent has
/// nothing to report for them (a text that needs arguments is not among them).
#[test]
fn the_texts_rendered_up_front_have_no_fluent_errors() {
    let plain: Vec<String> = plain_ids().collect();
    assert!(plain.len() > 10, "{plain:?}");
    assert!(!plain.iter().any(|id| id == "pc-quality-custom"));
    for code in ["en", "uk"] {
        let strings = built_in(code);
        for id in &plain {
            let errors = strings.errors_without_args(id);
            assert!(errors.is_empty(), "{code} {id}: {errors:?}");
        }
    }
    // A text that does need arguments does report, so the check can fail.
    let needy = built_in("en").errors_without_args("pc-quality-custom");
    assert!(!needy.is_empty());
    // `t` still gives the text of one without placeholders, and the id of one with.
    assert_ne!(t("pc-ctl-done"), "pc-ctl-done");
    assert_eq!(t("pc-quality-custom"), "pc-quality-custom");
}

/// A text is the one of the language shown, and an id nobody wrote shows as itself.
#[test]
fn a_text_is_looked_up_by_its_id() {
    let own = texts().now().strings.t("pc-ctl-done");
    assert_eq!(own, f("pc-ctl-done", &[]));
    assert_eq!(t("pc-ctl-done"), own);
    assert_eq!(t("no-such-text"), "no-such-text");
    assert!(count("pc-quality-custom", 40).contains("40"));
}

/// The window's choice comes first, then the desktop's, then English; a choice
/// there is no file for is passed over.
#[test]
fn the_language_is_the_windows_then_the_desktops_then_english() {
    let texts = texts_with(Vec::new());
    // Nothing chosen and no desktop named: the terminal's, whatever it is.
    texts.follow(None, None);
    assert!(["en", "uk"].contains(&texts.code()));
    texts.use_language("en");
    assert!(texts.follow(Some("uk"), Some("en")));
    assert_eq!(texts.code(), "uk");
    // The same again changes nothing.
    assert!(!texts.follow(Some("uk"), None));
    // No file for the choice: the desktop's.
    assert!(texts.follow(Some("de"), Some("en")));
    assert_eq!(texts.code(), "en");
    assert!(!texts.follow(Some("de"), Some("en")));
    // Nothing usable asked: what the environment says, which is English or
    // Ukrainian here, never another.
    texts.follow(Some("de"), None);
    assert!(["en", "uk"].contains(&texts.code()));
}

/// The language changes without a restart, and a text given out before stays valid.
#[test]
fn switching_the_language_keeps_the_old_texts_valid() {
    let texts = texts_with(Vec::new());
    texts.use_language("en");
    let before = texts.t("pc-ctl-done");
    assert_eq!(before, "Done");
    assert!(texts.use_language("uk"));
    let after = texts.t("pc-ctl-done");
    assert_ne!(after, before);
    assert_eq!(texts.code(), "uk");
    // The old text is still there, whole.
    assert_eq!(before, "Done");
    // A placeholder text and a count follow the language too.
    assert_eq!(
        texts.f("pc-limit-physical", &[("n", 2.into())]),
        "Щонайбільше 2 екрани ПК"
    );
    texts.use_language("en");
    assert_eq!(
        texts.f("pc-limit-physical", &[("n", 2.into())]),
        "At most 2 displays of the PC"
    );
    // No more tables than languages: the one for `de` is English's.
    texts.use_language("de");
    assert!(std::ptr::eq(texts.table("de"), texts.table("en")));
    assert_eq!(texts.code(), "en");
}

/// A file dropped in the folder replaces messages of a language one by one, and
/// a file for a new code adds a language, which falls back to English for the rest.
#[test]
fn a_dropped_file_replaces_messages_and_adds_a_language() {
    let dir = scratch("dropped");
    std::fs::write(
        dir.join("uk.ftl"),
        "pc-ctl-done = Зроблено\npc-ctl-yes = авжеж\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("pl.ftl"),
        "language-name = Polski\npc-ctl-done = Gotowe\n",
    )
    .unwrap();
    let texts = texts_with(vec![dir.clone()]);
    texts.use_language("uk");
    assert_eq!(texts.t("pc-ctl-done"), "Зроблено");
    assert_eq!(texts.t("pc-ctl-yes"), "авжеж");
    // What the file leaves out stays as it was.
    assert_eq!(texts.t("pc-ctl-no"), "ні");
    assert!(texts.follow(Some("pl"), None));
    assert_eq!(texts.code(), "pl");
    assert_eq!(texts.t("pc-ctl-done"), "Gotowe");
    assert_eq!(texts.t("pc-ctl-no"), "no", "English behind it");
    std::fs::remove_dir_all(&dir).unwrap();
}

