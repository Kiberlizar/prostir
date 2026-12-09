//! The language files in `lang/` at the root of the repository, one per language, shared
//! by the PC app, the settings window and the headset app: each file is readable, has
//! the messages of English and nothing else, with the same placeholders; every message
//! a program names exists, and every message of a program is named by it. The texts of
//! the headset's "For development" part, built in only for its preview build, are
//! `lang/dev/<code>.ftl` (a language may have one), and count with their language here.
//!
//! The checks of one language file are `prostir_lang::audit`'s: the same that
//! `cargo lang` runs for a translator. This file runs them over every file there is, and
//! tries each check on a broken sample, so that a check that stopped checking is noticed.
//! A new language is a new file in `lang/` and needs nothing here.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use fluent_syntax::ast::{
    CallArguments, Entry, Expression, InlineExpression, Pattern, PatternElement,
};
use prostir_lang::audit::{Rules, audit};
use prostir_lang::repo::LangFile;

/// A program's messages: the prefix of their ids and the folder of its code.
const PROGRAMS: &[(&str, &str)] = &[
    ("pc-", "crates/prostir"),
    ("window-", "crates/prostir-window"),
    ("headset-", "crates/prostir-client"),
];

/// Quoted strings in the code that start with a program's prefix but are not messages.
const NOT_MESSAGES: &[&str] = &[
    // The name of a file.
    "window-closed-note",
];

/// The language that has every message every other language falls back to.
const REFERENCE: &str = "en";

/// Languages that must have every message too; others may have some (the rest is English).
const COMPLETE: &[&str] = &["en", "uk"];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Every language of `lang/`, English first.
fn languages() -> Vec<LangFile> {
    prostir_lang::repo::languages(&root()).unwrap_or_else(|e| panic!("{e}"))
}

/// Every `lang/<code>.ftl` with its `lang/dev/<code>.ftl` after it, where it has one:
/// (code, text), as the preview build has them.
fn files() -> Vec<(String, String)> {
    languages()
        .into_iter()
        .map(|f| match f.dev {
            Some(dev) => (f.code, format!("{}\n{dev}", f.text)),
            None => (f.code, f.text),
        })
        .collect()
}

/// Every `<code>.ftl` of `folder` (from the root): (code, text). `lang/dev/` is not one.
fn in_folder(folder: &str) -> Vec<(String, String)> {
    let all = languages();
    match folder {
        "lang" => all.into_iter().map(|f| (f.code, f.text)).collect(),
        "lang/dev" => all
            .into_iter()
            .filter_map(|f| f.dev.map(|d| (f.code, d)))
            .collect(),
        other => panic!("{other}: not a folder of language files"),
    }
}

fn english() -> String {
    files()
        .into_iter()
        .find(|(code, _)| code == REFERENCE)
        .expect("lang/en.ftl")
        .1
}

/// The ids of a file's messages, each with the placeholders its text and attributes use.
fn variables(text: &str) -> BTreeMap<String, BTreeSet<String>> {
    let resource = fluent_syntax::parser::parse(text).unwrap_or_else(|(_, e)| panic!("{e:?}"));
    let mut out = BTreeMap::new();
    for entry in &resource.body {
        if let Entry::Message(m) = entry {
            let mut names = BTreeSet::new();
            if let Some(p) = &m.value {
                in_pattern(p, &mut names);
            }
            for a in &m.attributes {
                in_pattern(&a.value, &mut names);
            }
            out.insert(m.id.name.to_owned(), names);
        }
    }
    out
}

fn in_pattern(p: &Pattern<&str>, names: &mut BTreeSet<String>) {
    for element in &p.elements {
        if let PatternElement::Placeable { expression } = element {
            in_expression(expression, names);
        }
    }
}

fn in_expression(e: &Expression<&str>, names: &mut BTreeSet<String>) {
    match e {
        Expression::Select { selector, variants } => {
            in_inline(selector, names);
            for v in variants {
                in_pattern(&v.value, names);
            }
        }
        Expression::Inline(i) => in_inline(i, names),
    }
}

fn in_inline(i: &InlineExpression<&str>, names: &mut BTreeSet<String>) {
    match i {
        InlineExpression::VariableReference { id } => {
            names.insert(id.name.to_owned());
        }
        InlineExpression::FunctionReference { arguments, .. } => in_arguments(arguments, names),
        InlineExpression::TermReference {
            arguments: Some(arguments),
            ..
        } => in_arguments(arguments, names),
        InlineExpression::Placeable { expression } => in_expression(expression, names),
        _ => {}
    }
}

fn in_arguments(a: &CallArguments<&str>, names: &mut BTreeSet<String>) {
    for p in &a.positional {
        in_inline(p, names);
    }
    for n in &a.named {
        in_inline(&n.value, names);
    }
}

fn program_of(id: &str) -> Option<&'static str> {
    PROGRAMS
        .iter()
        .find(|(prefix, _)| id.starts_with(prefix))
        .map(|(prefix, _)| *prefix)
}

/// The programs list the languages from the files of `lang/` (a build script makes the
/// list), English first, with nothing added by hand.
#[test]
fn every_file_is_a_language_built_into_the_programs() {
    let on_disk: Vec<String> = languages().into_iter().map(|f| f.code).collect();
    let built_in: Vec<&str> = prostir_lang::BUILTIN
        .iter()
        .map(|(code, _)| *code)
        .collect();
    assert_eq!(
        on_disk, built_in,
        "lang/ and prostir_lang::BUILTIN list different languages: the build script makes the list from lang/"
    );
    assert_eq!(built_in.first(), Some(&REFERENCE), "English comes first");
    // Built in: lang/<code>.ftl, and in the preview build lang/dev/<code>.ftl after it.
    let built = if cfg!(feature = "preview") {
        files()
    } else {
        in_folder("lang")
    };
    for (code, text) in built {
        let embedded = prostir_lang::BUILTIN.iter().find(|(c, _)| *c == code);
        assert_eq!(embedded.map(|(_, t)| *t), Some(text.as_str()), "{code}");
    }
}

/// A file in `lang/dev/` that has no file in `lang/` would be built into nothing.
#[test]
fn every_development_file_belongs_to_a_language() {
    let alone = prostir_lang::repo::dev_without_a_language(&root()).expect("the folders");
    assert!(
        alone.is_empty(),
        "lang/dev/ has files for languages that have no file in lang/: {alone:?}"
    );
}

/// The checks of `prostir_lang::audit` pass for every file of `lang/` and `lang/dev/`: it
/// parses, names its language, has only messages English has with English's placeholders,
/// terms and attributes, has the plural forms its language needs, nothing the headset's
/// font cannot draw, no long dash, and every text can be made. Each finding says where
/// and what to change.
#[test]
fn every_language_passes_the_checks() {
    let languages = languages();
    let font = prostir_lang::repo::font(&root()).unwrap_or_else(|e| panic!("{e}"));
    let covers = |c: char| font.covers(c);
    let english = languages
        .iter()
        .find(|f| f.code == REFERENCE)
        .expect("lang/en.ftl");
    let mut wrong = Vec::new();
    for file in &languages {
        let rules = Rules {
            code: &file.code,
            covers: Some(&covers),
            names_itself: true,
        };
        for f in audit(&english.text, &file.text, &rules) {
            wrong.push(format!("lang/{}.ftl: {f}", file.code));
        }
        for f in prostir_lang::repo::dev_findings(english, file, &covers) {
            wrong.push(format!("lang/dev/{}.ftl: {f}", file.code));
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

/// Some languages are complete; the others may lack messages, which are shown in English.
#[test]
fn the_complete_languages_have_every_message() {
    let en = english();
    for (code, text) in files() {
        let r = prostir_lang::check(&en, &text);
        assert!(r.errors.is_empty(), "{code}.ftl: {:?}", r.errors);
        assert!(
            r.extra.is_empty(),
            "{code}.ftl: not in English: {:?}",
            r.extra
        );
        if COMPLETE.contains(&code.as_str()) {
            assert!(r.missing.is_empty(), "{code}.ftl lacks {:?}", r.missing);
        }
    }
}

/// The menus a person sees first, which make a language ready, are named once, in
/// `prostir_lang::status::READY`: each name still finds messages in English.
#[test]
fn the_list_of_the_first_menus_names_what_english_has() {
    let groups = prostir_lang::status::groups(&english());
    for (section, name) in prostir_lang::status::READY {
        let found = groups
            .iter()
            .filter(|g| g.section == *section && (*name == "*" || g.name == *name))
            .any(|g| !g.ids.is_empty());
        assert!(
            found,
            "READY names \"{section}\" / \"{name}\", which lang/en.ftl does not have: a group was renamed (`### ...` is the part, `## ...` the group)"
        );
    }
}

/// Stamps are for languages that exist, and every line of one is a stamp.
#[test]
fn the_stamps_belong_to_languages() {
    let dir = root().join("crates/prostir-lang/stamps");
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return;
    };
    let codes: Vec<String> = languages().into_iter().map(|f| f.code).collect();
    for entry in entries.flatten() {
        let path = entry.path();
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let code = name.strip_suffix(".txt").unwrap_or(name);
        assert!(
            codes.iter().any(|c| c == code) && code != REFERENCE,
            "stamps/{name}: there is no lang/{code}.ftl, or it is English (the reference has none)"
        );
        let text = std::fs::read_to_string(&path).expect("a stamps file");
        let stamps = prostir_lang::status::Stamps::parse(&text);
        let lines = text
            .lines()
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
            .count();
        assert_eq!(
            stamps.0.len(),
            lines,
            "stamps/{name}: a line is not a stamp"
        );
    }
}

#[test]
fn every_id_belongs_to_a_program() {
    for (code, text) in files() {
        for id in variables(&text).keys() {
            assert!(
                id == prostir_lang::NAME_ID || program_of(id).is_some(),
                "{code}.ftl: {id} starts with no program's prefix ({:?})",
                PROGRAMS.iter().map(|(p, _)| *p).collect::<Vec<_>>()
            );
        }
        assert!(
            variables(&text).contains_key(prostir_lang::NAME_ID),
            "{code}.ftl does not name its language ({})",
            prostir_lang::NAME_ID
        );
    }
}

#[test]
fn placeholders_are_the_same_in_every_language() {
    let en = variables(&english());
    for (code, text) in files() {
        for (id, names) in variables(&text) {
            assert_eq!(
                Some(&names),
                en.get(&id),
                "{code}.ftl {id}: placeholders differ"
            );
        }
    }
}

#[test]
fn no_long_dashes_in_the_texts() {
    for (code, text) in files() {
        for (n, line) in text.lines().enumerate() {
            assert!(
                !line.contains('\u{2014}') && !line.contains('\u{2013}'),
                "{code}.ftl:{}: a long dash: {line}",
                n + 1
            );
        }
    }
}

/// Every `.rs` file of a program's `src/`, with its text; the tests (`tests.rs`,
/// `tests/`) and the `examples/` only if `with_tests`.
fn code_of(dir: &str, with_tests: bool) -> Vec<(PathBuf, String)> {
    fn walk(dir: &Path, with_tests: bool, out: &mut Vec<(PathBuf, String)>) {
        let mut entries: Vec<_> = std::fs::read_dir(dir)
            .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
            .flatten()
            .map(|e| e.path())
            .collect();
        entries.sort();
        for path in entries {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if path.is_dir() {
                if with_tests || name != "tests" {
                    walk(&path, with_tests, out);
                }
            } else if name.ends_with(".rs") && (with_tests || name != "tests.rs") {
                let text = std::fs::read_to_string(&path).expect("a source file");
                out.push((path, text));
            }
        }
    }
    let mut out = Vec::new();
    walk(&root().join(dir).join("src"), with_tests, &mut out);
    let examples = root().join(dir).join("examples");
    if with_tests && examples.is_dir() {
        walk(&examples, with_tests, &mut out);
    }
    out
}

/// `text` without its comments (`//`, `/* */`), so a message named only in a comment
/// is not counted as shown. Quoted strings and character literals are kept whole.
fn without_comments(text: &str) -> String {
    let c: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < c.len() {
        match c[i] {
            '"' => {
                out.push('"');
                i += 1;
                while i < c.len() && c[i] != '"' {
                    if c[i] == '\\' && i + 1 < c.len() {
                        out.push(c[i]);
                        i += 1;
                    }
                    out.push(c[i]);
                    i += 1;
                }
                if i < c.len() {
                    out.push('"');
                    i += 1;
                }
            }
            '\'' => {
                // A character literal ('"', '\'', '\n'), or the start of a lifetime.
                let len = if c.get(i + 1) == Some(&'\\') {
                    (i + 2..c.len().min(i + 12))
                        .find(|&j| c[j] == '\'')
                        .map_or(1, |j| j + 1 - i)
                } else if c.get(i + 2) == Some(&'\'') {
                    3
                } else {
                    1
                };
                out.extend(&c[i..i + len]);
                i += len;
            }
            '/' if c.get(i + 1) == Some(&'/') => {
                while i < c.len() && c[i] != '\n' {
                    i += 1;
                }
            }
            '/' if c.get(i + 1) == Some(&'*') => {
                i += 2;
                while i < c.len() && !(c[i] == '*' && c.get(i + 1) == Some(&'/')) {
                    i += 1;
                }
                i += 2;
            }
            ch => {
                out.push(ch);
                i += 1;
            }
        }
    }
    out
}

/// The ids with `prefix` the code names: each `"prefix-word"` literal, and the stem of
/// each `"prefix-word-{..}"` literal (a family of messages numbered by the code).
fn named(sources: &[(PathBuf, String)], prefix: &str) -> (BTreeSet<String>, Vec<String>) {
    let mut ids = BTreeSet::new();
    let mut stems = Vec::new();
    for (_, text) in sources {
        let text = without_comments(text);
        let mut rest = text.as_str();
        while let Some(at) = rest.find(&format!("\"{prefix}")) {
            rest = &rest[at + 1..];
            let Some(end) = rest.find('"') else { break };
            let literal = &rest[..end];
            let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
            if literal.ends_with('-') || NOT_MESSAGES.contains(&literal) {
                // A prefix, as the code compares ids with.
            } else if literal.chars().all(plain) {
                ids.insert(literal.to_owned());
            } else if let Some((stem, tail)) = literal.split_once('{')
                && tail.ends_with('}')
                && stem.chars().all(plain)
            {
                stems.push(stem.to_owned());
            }
            rest = &rest[end..];
        }
    }
    (ids, stems)
}

/// A message only the tests show has `-tests-` in its id (`pc-worker-run-tests-...`).
const TESTS_ONLY: &str = "-tests-";

#[test]
fn the_code_and_the_messages_match() {
    let en = variables(&english());
    for (prefix, dir) in PROGRAMS {
        let sources = code_of(dir, false);
        assert!(!sources.is_empty(), "{dir}: no code found");
        let (shown, stems) = named(&sources, prefix);
        let (in_tests, test_stems) = named(&code_of(dir, true), prefix);
        let numbered = |id: &str, stems: &[String]| {
            stems.iter().any(|stem| {
                id.strip_prefix(stem.as_str())
                    .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
            })
        };
        let missing: Vec<_> = in_tests
            .iter()
            .filter(|id| !en.contains_key(*id) && !numbered(id, &test_stems))
            .collect();
        assert!(
            missing.is_empty(),
            "{dir} names messages that lang/en.ftl lacks: {missing:?}"
        );
        let unused: Vec<_> = en
            .keys()
            .filter(|id| id.starts_with(prefix) && !id.contains(TESTS_ONLY))
            .filter(|id| !shown.contains(*id) && !numbered(id, &stems))
            .collect();
        assert!(
            unused.is_empty(),
            "lang/en.ftl has messages {dir} never shows: {unused:?}"
        );
        let test_only_unused: Vec<_> = en
            .keys()
            .filter(|id| id.starts_with(prefix) && id.contains(TESTS_ONLY))
            .filter(|id| !in_tests.contains(*id))
            .collect();
        assert!(
            test_only_unused.is_empty(),
            "lang/en.ftl has messages for the tests of {dir} that no test names: {test_only_unused:?}"
        );
        let hidden: Vec<_> = in_tests
            .iter()
            .filter(|id| !shown.contains(*id) && !id.contains(TESTS_ONLY))
            .filter(|id| !numbered(id, &stems))
            .collect();
        assert!(
            hidden.is_empty(),
            "only the tests of {dir} name these messages (a message only the tests show has \"{TESTS_ONLY}\" in its id): {hidden:?}"
        );
    }
}

/// A call that shows a message by a literal id: `t("id")`, `.f("id", &[("key", ..)])`,
/// `count("id", n)`.
struct Call {
    file: PathBuf,
    id: String,
    /// The placeholders the call fills in, when the code spells them out.
    keys: Option<BTreeSet<String>>,
}

/// The string literal starting at `c[i]` (a `"`): its text and the index after it.
fn literal_at(c: &[char], i: usize) -> Option<(String, usize)> {
    if c.get(i) != Some(&'"') {
        return None;
    }
    let mut out = String::new();
    let mut j = i + 1;
    while j < c.len() && c[j] != '"' {
        if c[j] == '\\' {
            j += 1;
        }
        out.extend(c.get(j));
        j += 1;
    }
    (j < c.len()).then(|| (out, j + 1))
}

fn skip_space(c: &[char], mut i: usize) -> usize {
    while c.get(i).is_some_and(|ch| ch.is_whitespace()) {
        i += 1;
    }
    i
}

/// The keys of `&[("key", value), ..]` starting at `c[i]`, if that is how the arguments
/// are written.
fn keys_at(c: &[char], i: usize) -> Option<BTreeSet<String>> {
    let i = skip_space(c, i);
    if c.get(i) != Some(&'&') || c.get(skip_space(c, i + 1)) != Some(&'[') {
        return None;
    }
    let mut j = skip_space(c, i + 1) + 1;
    let mut depth = 1;
    let mut keys = BTreeSet::new();
    while depth > 0 {
        match *c.get(j)? {
            '"' => {
                j = literal_at(c, j)?.1;
                continue;
            }
            '(' if depth == 1 => {
                let (key, _) = literal_at(c, skip_space(c, j + 1))?;
                keys.insert(key);
                depth += 1;
            }
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            // An item that is not a written-out pair (`&[key]`): the keys are unknown.
            ch if depth == 1 && ch != ',' && !ch.is_whitespace() => return None,
            _ => {}
        }
        j += 1;
    }
    Some(keys)
}

/// Every `t("id"`, `f("id"` and `count("id"` call in `sources` (also as a method or a
/// path), outside comments.
fn calls(sources: &[(PathBuf, String)]) -> Vec<Call> {
    let mut out = Vec::new();
    for (file, text) in sources {
        let c: Vec<char> = without_comments(text).chars().collect();
        for name in ["t", "f", "count"] {
            let name: Vec<char> = name.chars().collect();
            let len = name.len();
            for at in 0..c.len() {
                let word_start = at == 0 || !(c[at - 1].is_alphanumeric() || c[at - 1] == '_');
                if !word_start || c.len() < at + len + 1 || c[at..at + len] != name[..] {
                    continue;
                }
                if c[at + len] != '(' {
                    continue;
                }
                let Some((id, end)) = literal_at(&c, skip_space(&c, at + len + 1)) else {
                    continue;
                };
                let after = skip_space(&c, end);
                let keys = match (len, c.get(after)) {
                    // `count(id, n)` fills in `n`.
                    (5, Some(',')) => Some(BTreeSet::from(["n".to_owned()])),
                    (1, Some(')')) => Some(BTreeSet::new()),
                    (1, Some(',')) => keys_at(&c, after + 1),
                    _ => None,
                };
                out.push(Call {
                    file: file.clone(),
                    id,
                    keys,
                });
            }
        }
    }
    out
}

/// Ids the code shows that are not messages of a program: a missing message shows as
/// its own id, and a test checks that.
const NOT_PROGRAM_IDS: &[&str] = &["no-such-message", "no-such-text"];

#[test]
fn every_message_a_program_shows_has_its_prefix() {
    for (prefix, dir) in PROGRAMS {
        for call in calls(&code_of(dir, true)) {
            assert!(
                call.id.starts_with(prefix)
                    || call.id == prostir_lang::NAME_ID
                    || NOT_PROGRAM_IDS.contains(&call.id.as_str()),
                "{}: shows \"{}\", an id that does not start with \"{prefix}\"",
                call.file.display(),
                call.id
            );
        }
    }
}

/// The calls with their placeholders spelled out must fill in exactly the ones the text
/// has. The tests are left out, also a `mod tests` at the end of a file: they show a
/// message without its placeholders on purpose.
#[test]
fn the_code_fills_in_the_placeholders_of_each_message() {
    let en = variables(&english());
    for (_, dir) in PROGRAMS {
        let sources: Vec<_> = code_of(dir, false)
            .into_iter()
            .map(|(file, text)| {
                let end = text
                    .find("\n#[cfg(test)]\nmod tests {")
                    .unwrap_or(text.len());
                (file, text[..end].to_owned())
            })
            .collect();
        for call in calls(&sources) {
            let (Some(keys), Some(wanted)) = (&call.keys, en.get(&call.id)) else {
                continue;
            };
            assert_eq!(
                keys,
                wanted,
                "{}: {} is shown with other placeholders than its text has",
                call.file.display(),
                call.id
            );
        }
    }
}

// ---- a broken file fails the checks, with a message a translator can act on

/// The findings for a language file `text` of the language `code`, one line each.
fn findings(code: &str, text: &str) -> Vec<String> {
    let font = prostir_lang::repo::font(&root()).unwrap_or_else(|e| panic!("{e}"));
    let covers = |c: char| font.covers(c);
    let rules = Rules {
        code,
        covers: Some(&covers),
        names_itself: true,
    };
    audit(&english(), text, &rules)
        .into_iter()
        .map(|f| f.to_string())
        .collect()
}

const POLISH: &str = "language-name = Polski\n";

/// The one finding of a file that has exactly one.
fn the_finding(code: &str, text: &str) -> String {
    let mut all = findings(code, text);
    assert_eq!(all.len(), 1, "{all:#?}");
    all.remove(0)
}

#[test]
fn a_partial_file_passes_and_falls_back_to_english() {
    let pl = format!(
        "# Translators: Anna Kowalska, Jan Nowak\n\n{POLISH}window-nav-overview = Przegląd\n\
         pc-limit-monitors = Najwyżej {{ $n }} {{ $n ->\n    [one] monitor\n    [few] monitory\n   *[many] monitorów\n}}\n"
    );
    assert_eq!(findings("pl", &pl), Vec::<String>::new());
    // Strings it lacks are English, message by message, and the credit is read.
    let catalog = prostir_lang::Catalog::with_dirs(
        &[
            ("en", prostir_lang::ENGLISH),
            ("pl", Box::leak(pl.clone().into_boxed_str())),
        ],
        Vec::new(),
    );
    let strings = catalog.load("pl");
    assert_eq!(strings.code(), "pl");
    assert_eq!(strings.t("window-nav-overview"), "Przegląd");
    assert_eq!(strings.t("window-nav-monitors"), "Monitors");
    assert_eq!(strings.translators(), ["Anna Kowalska", "Jan Nowak"]);
    // And the status says how far it is.
    let font = prostir_lang::repo::font(&root()).expect("the font");
    let covers = |c: char| font.covers(c);
    let rules = Rules {
        code: "pl",
        covers: Some(&covers),
        names_itself: true,
    };
    let s = prostir_lang::status::status(prostir_lang::ENGLISH, &pl, &rules, None);
    assert_eq!(s.translated, 3);
    assert!(
        s.total > 800 && s.missing.len() == s.total - 3,
        "{} messages",
        s.total
    );
    assert!(!s.ready(), "three messages are not the first menus");
    assert_eq!(s.name, "Polski");
}

#[test]
fn a_polish_plural_with_the_forms_of_english_fails() {
    let two = format!(
        "{POLISH}pc-limit-monitors = Najwyżej {{ $n }} {{ $n ->\n    [one] monitor\n   *[other] monitorów\n}}\n"
    );
    let found = the_finding("pl", &two);
    assert!(
        found.starts_with(
            "line 2: pc-limit-monitors: the plural lacks [few] (as for 2) and [many] (as for 5)"
        ),
        "{found}"
    );
    // Ukrainian and Polish agree on the three forms; Russian and Czech too would.
    let ok = format!(
        "{POLISH}pc-limit-monitors = Najwyżej {{ $n }} {{ $n ->\n    [one] monitor\n    [few] monitory\n   *[many] monitorów\n}}\n"
    );
    assert!(findings("pl", &ok).is_empty());
}

#[test]
fn a_file_that_does_not_parse_fails_at_its_line() {
    let found = the_finding(
        "pl",
        &format!("{POLISH}window-nav-overview = Przegląd {{ $\n"),
    );
    assert!(
        found.starts_with("line 2: this does not read as Fluent"),
        "{found}"
    );
}

#[test]
fn a_file_without_its_language_name_fails() {
    let found = the_finding("pl", "window-nav-overview = Przegląd\n");
    assert!(
        found.contains("language-name: the file does not name its language"),
        "{found}"
    );
}

#[test]
fn a_message_english_does_not_have_fails() {
    let found = the_finding("pl", &format!("{POLISH}window-nav-overwiew = Przegląd\n"));
    assert!(
        found.starts_with("line 2: window-nav-overwiew: is not a message of English"),
        "{found}"
    );
}

#[test]
fn a_changed_placeholder_fails() {
    let found = the_finding(
        "pl",
        &format!("{POLISH}pc-quality-custom = Własna: {{ $liczba }} Mb/s\n"),
    );
    assert!(
        found.contains("English has the variable { $n } that this text lacks")
            && found.contains("{ $liczba }"),
        "{found}"
    );
}

#[test]
fn a_character_the_headsets_font_lacks_fails() {
    let found = the_finding("ar", "language-name = العربية\n");
    assert!(
        found.contains("the headset's font has no glyph for") && found.contains("U+0627"),
        "{found}"
    );
    // Latin with accents, Cyrillic and Greek are in the font.
    assert!(
        findings(
            "pl",
            &format!("{POLISH}window-nav-overview = Zażółć gęślą jaźń ĄĆĘŁŃÓŚŹŻ ğüşıİ äöüß éèêë ñ ç ă ț ő Ελληνικά Ёё Ґґ Її\n")
        )
        .is_empty()
    );
}

#[test]
fn a_long_dash_fails_on_its_line() {
    let found = the_finding(
        "pl",
        &format!("{POLISH}window-nav-overview = Przegląd \u{2014} wszystko\n"),
    );
    assert!(found.starts_with("line 2: a long dash"), "{found}");
}

#[test]
fn the_font_covers_what_the_built_in_languages_write() {
    let font = prostir_lang::repo::font(&root()).expect("the font");
    for c in ['A', 'я', 'ї', 'ł', 'ñ', '…', '“', '”', '×', '″', '\u{a0}'] {
        assert!(font.covers(c), "{c:?}");
    }
    for c in ['ا', '中', 'א', 'ह'] {
        assert!(!font.covers(c), "{c:?}");
    }
}

/// The messages of the real English that pick between words the program passes in:
/// a key of English that is written another way is never picked.
#[test]
fn a_word_key_that_is_not_english_fails() {
    let text = format!(
        "{POLISH}pc-ctl-display-state = {{ $state ->\n    [running] działa\n    [paused] wstrzymany\n   *[other] {{ \"\" }}\n}}{{ $shown ->\n    [tak] , widoczny\n   *[none] {{ \"\" }}\n}}{{ $primary ->\n   *[no] {{ \"\" }}\n}}\n"
    );
    let found = the_finding("pl", &text);
    assert!(
        found.starts_with(
            "line 2: pc-ctl-display-state: the choice on { $shown } has the key [tak], which English's choice does not have ([yes], [no], [none])"
        ),
        "{found}"
    );
    // The keys of English, some of them left out, are right.
    let ok = format!(
        "{POLISH}pc-ctl-display-state = {{ $state ->\n    [running] działa\n   *[other] {{ \"\" }}\n}}{{ $shown ->\n    [yes] , widoczny\n   *[none] {{ \"\" }}\n}}{{ $primary ->\n   *[no] {{ \"\" }}\n}}\n"
    );
    assert!(findings("pl", &ok).is_empty());
}

/// A plural that English has is not dropped, nor kept as `*[other]` alone, nor written with
/// keys that are no plural forms, in a language that has more than one form.
#[test]
fn a_plural_of_english_is_kept_in_a_language_that_needs_forms() {
    let dropped = format!("{POLISH}window-ago-minutes = {{ $n }} min temu\n");
    let found = the_finding("pl", &dropped);
    assert!(
        found.starts_with(
            "line 2: window-ago-minutes: English picks the form by the number { $n } and this text does not"
        ) && found.contains("[one] (1), [few] (2), [many] (5)"),
        "{found}"
    );
    let only_other =
        format!("{POLISH}window-ago-minutes = {{ $n ->\n   *[other] {{ $n }} min temu\n}}\n");
    let found = the_finding("pl", &only_other);
    assert!(
        found.contains("the plural lacks [one] (as for 1), [few] (as for 2) and [many] (as for 5)"),
        "{found}"
    );
    let words = format!(
        "{POLISH}window-ago-minutes = {{ $n ->\n    [uno] {{ $n }} minuta\n   *[other] {{ $n }} minut\n}}\n"
    );
    let found = the_finding("pl", &words);
    assert!(found.contains("[uno] is not a plural form"), "{found}");
    // The three forms written alike, as for an abbreviation: right.
    let alike = format!(
        "{POLISH}window-ago-minutes = {{ $n ->\n    [one] {{ $n }} min temu\n    [few] {{ $n }} min temu\n   *[many] {{ $n }} min temu\n}}\n"
    );
    assert!(findings("pl", &alike).is_empty());
    // A language with one form has nothing to choose between.
    assert!(findings("ja", &format!("{POLISH}window-ago-minutes = {{ $n }}\n")).is_empty());
}

/// An editor that saves a UTF-8 mark at the start of the file does not change what the file
/// says or where its lines are.
#[test]
fn a_file_with_a_byte_order_mark_is_the_same_file() {
    let with = format!("\u{feff}# Translators: Anna\n{POLISH}pc-ctl-window = okno\n");
    assert!(findings("pl", &with).is_empty());
    assert_eq!(prostir_lang::translators(&with), ["Anna"]);
}

/// The names of the files of `lang/` are language codes the programs read as written.
#[test]
fn every_file_is_named_after_a_language_code() {
    for file in files() {
        assert_eq!(
            prostir_lang::code::problem(&file.0),
            None,
            "lang/{}.ftl",
            file.0
        );
    }
}
