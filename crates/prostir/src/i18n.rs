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
pub(crate) mod pseudo;
#[cfg(test)]
mod tests;
