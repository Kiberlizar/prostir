//! The texts of the PC app, from the `pc-` messages of `lang/<code>.ftl` at the root of
//! the repository (one file per language, shared with the settings window and the
//! headset app), built in and named by id: `t("pc-ctl-done")`.
//!
//! Which language shows depends on who reads:
//!
//! - what a person sees at the PC (the tray, the notices, the dialogs, the reasons shown
//!   in the headset) is in the language chosen in the settings window, else the
//!   desktop's, else English: [`follow_window`], called when Prostir starts and each
//!   time the choice changes, with no restart;
//! - what a terminal shows (`prostir ctl`, `prostir --help`, a message before Prostir
//!   runs) is in the terminal's language (`LANGUAGE`, `LC_ALL`, `LC_MESSAGES`, `LANG`):
//!   what a process uses until it is told otherwise.
//!
//! Besides the built-in files, a file dropped into the settings window's folder
//! (`$XDG_DATA_HOME/prostir/lang/settings/<code>.ftl`, and the same under each of
//! `$XDG_DATA_DIRS`) adds a language or replaces messages of one, as in the window.
//! Whatever the language lacks comes from English, message by message.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Mutex, OnceLock, PoisonError, RwLock};

use prostir_lang::{Arg, Catalog, Strings};

/// What the ids of the PC app's messages start with in the shared language files.
const PREFIX: &str = "pc-";

/// The folder of dropped files the PC app and the settings window share.
const DOMAIN: &str = "settings";

/// One language's messages. Made once and kept to the end of the program, so a text
/// given out as `&'static str` stays valid after the language changes.
pub struct Table {
    code: String,
    strings: Strings,
    /// The texts of the messages with no placeholders, rendered up front.
    plain: HashMap<String, &'static str>,
}

impl Table {
    fn new(strings: Strings) -> Self {
        let plain = plain_ids()
            .map(|id| {
                // Kept for the life of the program, as the texts in the code were.
                let text: &'static str = Box::leak(strings.t(&id).into_boxed_str());
                (id, text)
            })
            .collect();
        Self {
            code: strings.code().to_owned(),
            strings,
            plain,
        }
    }
}

/// The ids of the PC's messages that have no placeholders: the ones `t` can show.
fn plain_ids() -> impl Iterator<Item = String> {
    prostir_lang::plain_ids(prostir_lang::BUILTIN[0].1)
        .into_iter()
        .filter(|id| id.starts_with(PREFIX))
}

/// The languages there are, and the one shown now.
pub struct Texts {
    catalog: Catalog,
    /// A table for each language used so far: not more of them than there are languages.
    tables: Mutex<BTreeMap<String, &'static Table>>,
    current: RwLock<Option<&'static Table>>,
    /// What [`Texts::follow`] was last asked, so that asking the same again (the main
    /// loop does, on every pass) costs nothing.
    asked: Mutex<Option<(Option<String>, Option<String>)>>,
}

impl Texts {
    pub fn new(catalog: Catalog) -> Self {
        Self {
            catalog,
            tables: Mutex::new(BTreeMap::new()),
            current: RwLock::new(None),
            asked: Mutex::new(None),
        }
    }

    /// The table of `code` (English where there is no file for it).
    fn table(&self, code: &str) -> &'static Table {
        let mut tables = self.tables.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(table) = tables.get(code) {
            return table;
        }
        let strings = self.catalog.load(code);
        // Under the code it ended up as: a language with no file is English.
        let actual = strings.code().to_owned();
        let table = match tables.get(&actual) {
            Some(table) => table,
            None => {
                let table: &'static Table = Box::leak(Box::new(Table::new(strings)));
                tables.insert(actual, table);
                table
            }
        };
        tables.insert(code.to_owned(), table);
        table
    }

    /// The table in use; the terminal's language until told otherwise.
    fn now(&self) -> &'static Table {
        let table = *self.current.read().unwrap_or_else(PoisonError::into_inner);
        match table {
            Some(table) => table,
            None => {
                self.follow(None, None);
                self.now()
            }
        }
    }

    /// Shows the language `code` from now on (English if there is no file for it).
    /// Whether that changed the language.
    pub fn use_language(&self, code: &str) -> bool {
        let table = self.table(code);
        let mut current = self.current.write().unwrap_or_else(PoisonError::into_inner);
        let changed = current.is_none_or(|c| !std::ptr::eq(c, table));
        *current = Some(table);
        changed
    }

    /// Shows the language the order of `prostir_lang::choose_language` gives: the
    /// `chosen` one (in the settings window), else the `desktop`'s (a test names it),
    /// else the terminal's. Whether that changed the language. Asked what it was asked
    /// last, it does nothing: the main loop asks on every pass, and a file dropped
    /// meanwhile is read when the choice changes.
    pub fn follow(&self, chosen: Option<&str>, desktop: Option<&str>) -> bool {
        let same = |asked: &Option<(Option<String>, Option<String>)>| {
            asked
                .as_ref()
                .is_some_and(|(c, d)| (c.as_deref(), d.as_deref()) == (chosen, desktop))
        };
        if same(&self.asked.lock().unwrap_or_else(PoisonError::into_inner)) {
            return false;
        }
        let languages = self.catalog.languages();
        let codes: Vec<&str> = languages.iter().map(|l| l.code.as_str()).collect();
        let changed = self.use_language(&prostir_lang::choose_language(chosen, desktop, &codes));
        *self.asked.lock().unwrap_or_else(PoisonError::into_inner) =
            Some((chosen.map(str::to_owned), desktop.map(str::to_owned)));
        changed
    }

    /// The code of the language shown.
    pub fn code(&self) -> &'static str {
        &self.now().code
    }

    /// The text of message `id` that has no placeholders. A lookup that allocates
    /// nothing; an id no file has, or one with placeholders (those go through
    /// [`Texts::f`]), shows as itself.
    pub fn t(&self, id: &'static str) -> &'static str {
        self.now().plain.get(id).copied().unwrap_or(id)
    }

    /// The text of message `id` with its placeholders (`{ $name }`) filled in.
    pub fn f(&self, id: &str, args: &[(&str, Arg)]) -> String {
        self.now().strings.f(id, args)
    }
}

fn texts() -> &'static Texts {
    static TEXTS: OnceLock<Texts> = OnceLock::new();
    TEXTS.get_or_init(|| Texts::new(Catalog::new(DOMAIN, prostir_lang::BUILTIN)))
}

/// From now on the language chosen in the settings window (`chosen`, from the PC's
/// settings: none until a choice is made), else the desktop's, else English. Whether
/// that changed the language: a tray then builds its menu anew.
pub fn follow_window(chosen: Option<&str>) -> bool {
    texts().follow(chosen, None)
}

/// The code of the language now, which the PC tells the headset as its own: it takes
/// the codes it knows and shows English for another.
pub fn code() -> &'static str {
    texts().code()
}

/// The text of message `id` that has no placeholders, in the language now. Every such
/// message of a language is formatted once, when the language is first used, so a call
/// is a lookup that allocates nothing; an id no file has, or one with placeholders (those
/// go through [`f`]), shows as itself.
pub fn t(id: &'static str) -> &'static str {
    texts().t(id)
}

/// The text of message `id` with its placeholders (`{ $name }`) filled in.
pub fn f(id: &str, args: &[(&str, Arg)]) -> String {
    texts().f(id, args)
}

/// Text `id` of `lang/*.ftl` with the count `n`, in the language now: its words in the
/// plural form `n` needs ("2 екрани", "5 екранів").
pub fn count(id: &str, n: usize) -> String {
    f(id, &[("n", n.into())])
}

#[cfg(test)]
mod tests {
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
}
