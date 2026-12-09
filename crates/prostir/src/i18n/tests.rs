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

/// Each language has no text of its own that English lacks, and English and Ukrainian
/// have every text (the others may lack some: English stands in for them), and the
/// count picks the form.
#[test]
fn counts_take_their_plural_forms() {
    for (code, text) in prostir_lang::BUILTIN {
        let report = prostir_lang::check(prostir_lang::ENGLISH, text);
        assert!(
            report.errors.is_empty() && report.extra.is_empty(),
            "{code}: {report:?}"
        );
        if matches!(*code, "en" | "uk") {
            assert!(report.missing.is_empty(), "{code}: {report:?}");
        }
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
    // A language no file of the repository has, so that one added there changes nothing here.
    std::fs::write(
        dir.join("nl.ftl"),
        "language-name = Nederlands\npc-ctl-done = Klaar\n",
    )
    .unwrap();
    let texts = texts_with(vec![dir.clone()]);
    texts.use_language("uk");
    assert_eq!(texts.t("pc-ctl-done"), "Зроблено");
    assert_eq!(texts.t("pc-ctl-yes"), "авжеж");
    // What the file leaves out stays as it was.
    assert_eq!(texts.t("pc-ctl-no"), "ні");
    assert!(texts.follow(Some("nl"), None));
    assert_eq!(texts.code(), "nl");
    assert_eq!(texts.t("pc-ctl-done"), "Klaar");
    assert_eq!(texts.t("pc-ctl-no"), "no", "English behind it");
    std::fs::remove_dir_all(&dir).unwrap();
}

// ---- the texts of every language, as a person reads them

use std::collections::BTreeSet;

use unicode_segmentation::UnicodeSegmentation;

const EN: &str = prostir_lang::BUILTIN[0].1;

/// The ids of the PC's messages in `ftl`, each with its source text: the first line and
/// the lines that go on (indented, or the `}` that closes a selector).
fn sources(ftl: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for line in ftl.lines() {
        if let Some((id, rest)) = line.split_once(" =")
            && id.starts_with(PREFIX)
            && id
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        {
            out.push((id.to_owned(), rest.to_owned()));
        } else if line.starts_with([' ', '}'])
            && let Some((_, source)) = out.last_mut()
        {
            source.push('\n');
            source.push_str(line);
        } else if !line.starts_with(' ') {
            // A comment, a heading or a blank line ends a message.
            if let Some((_, source)) = out.last_mut() {
                source.push('\u{0}');
            }
        }
    }
    out
}

/// The placeholders (`$name`) of a message's source.
fn variables(source: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let mut rest = source;
    while let Some(at) = rest.find('$') {
        rest = &rest[at + 1..];
        let name: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        names.insert(name);
    }
    names
}

/// Values for a message's placeholders, as realistic as they come: numbers where the
/// message counts or measures, a headset's name where it names one, a word else.
fn sample(name: &str) -> Arg {
    match name {
        "n" | "max" | "percent" | "port" | "pid" | "w" | "h" | "scale" | "id" | "number" => {
            Arg::Number(12.0)
        }
        "name" | "headset" | "pc" => "Olena's Quest 3".into(),
        "label" => "Count this PC among users".into(),
        "state" => "running".into(),
        "what" => "preset".into(),
        "given" => "yes".into(),
        "via" => "Wi-Fi".into(),
        _ => "Sample".into(),
    }
}

/// Message `id` of `texts`' language with `sample` values, and what Fluent says went
/// wrong with it.
fn rendered(texts: &Texts, id: &str, source: &str) -> (String, Vec<String>) {
    let args: Vec<(String, Arg)> = variables(source)
        .into_iter()
        .map(|v| {
            let value = sample(&v);
            (v, value)
        })
        .collect();
    let args: Vec<(&str, Arg)> = args.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
    (texts.f(id, &args), texts.now().strings.errors(id, &args))
}

/// The language files as `Texts`: every built-in language (English first), and the
/// pseudo-language that is two fifths longer.
fn languages() -> Vec<(&'static str, Texts)> {
    let one = |code: &str| {
        let texts = texts_with(Vec::new());
        texts.use_language(code);
        texts
    };
    let mut all: Vec<(&'static str, Texts)> = prostir_lang::BUILTIN
        .iter()
        .map(|(code, _)| (*code, one(code)))
        .collect();
    all.push(("pseudo", pseudo::texts()));
    all
}

/// English and Ukrainian: the two languages the authors of the code write, for the rules
/// of how a text is written that a translation is not held to.
fn written_by_the_authors() -> Vec<(&'static str, Texts)> {
    languages()
        .into_iter()
        .filter(|(name, _)| matches!(*name, "en" | "uk"))
        .collect()
}

fn letters(text: &str) -> usize {
    text.graphemes(true).count()
}

/// Every message comes out whole in every language, with realistic values: nothing
/// Fluent could not fill in, and no message that shows as its own id.
#[test]
fn every_message_renders_whole_in_every_language() {
    let all = sources(EN);
    assert!(all.len() > 200, "{} messages", all.len());
    for (name, texts) in languages() {
        for (id, source) in &all {
            let (text, errors) = rendered(&texts, id, source);
            assert!(errors.is_empty(), "{name} {id}: {errors:?}");
            assert!(!text.is_empty() && text != *id, "{name} {id}: {text:?}");
        }
    }
}

/// Words that stand alone in `ctl`'s output, or a clause that follows a name and a
/// colon: these may start in lower case. Anything else that starts so, or with a
/// comma, is a piece of a sentence that the code joins to others, which a language
/// cannot reorder. Each with why.
const CLAUSES: &[(&str, &str)] = &[
    // What `ctl count status` and `ctl autostart status` say, and the cells of the lists
    // `ctl monitor list` prints (a script may read them).
    ("pc-ctl-yes", "a word a script reads"),
    ("pc-ctl-no", "a word a script reads"),
    ("pc-ctl-not-asked-yet", "a word a script reads"),
    ("pc-ctl-unknown", "a word a script reads"),
    ("pc-ctl-not-available", "a word a script reads"),
    ("pc-ctl-on", "a word a script reads"),
    ("pc-ctl-off", "a word a script reads"),
    ("pc-ctl-monitor", "a cell of the list of displays"),
    ("pc-ctl-pc-display", "a cell of the list of displays"),
    ("pc-ctl-window", "a cell of the list of displays"),
    ("pc-ctl-display-state", "a cell of the list of displays"),
    ("pc-ctl-headset-state", "a cell of the list of headsets"),
    // The description beside a command in the help of `ctl`.
    ("pc-ctl-help-status", "beside a command, in a column"),
    ("pc-ctl-help-watch", "beside a command, in a column"),
    ("pc-ctl-help-profile", "beside a command, in a column"),
    (
        "pc-ctl-help-profile-rename",
        "beside a command, in a column",
    ),
    ("pc-ctl-help-curve", "beside a command, in a column"),
    ("pc-ctl-help-distance", "beside a command, in a column"),
    ("pc-ctl-help-place", "beside a command, in a column"),
    ("pc-ctl-help-screenshot", "beside a command, in a column"),
    ("pc-ctl-help-input", "beside a command, in a column"),
    ("pc-ctl-help-count", "beside a command, in a column"),
    // What an encoder or a display says for itself after its name and a colon.
    (
        "pc-encoder-cannot-turn-over",
        "why an encoder did not start",
    ),
    (
        "pc-worker-run-encoders-did-not-respond-times",
        "after an encoder's name and a colon",
    ),
    (
        "pc-worker-run-encoders-the-source-of-the-frames-fails",
        "why an encoder did not start",
    ),
    (
        "pc-worker-run-encoders-no-encoder-for-this-output",
        "why a display did not start",
    ),
    (
        "pc-worker-run-encoders-kept",
        "what a display's encoding says for itself",
    ),
    (
        "pc-worker-run-outputs-its-output-on-the-desktop-is",
        "why a display did not start",
    ),
    (
        "pc-worker-run-tests-kept-h-264-hevc-did-not",
        "what a display's encoding says for itself",
    ),
    (
        "pc-displays-parts-more-streams-than-the-headset-takes",
        "why a display does not stream",
    ),
];

/// No message is a piece of a sentence: none starts in lower case or with a comma,
/// but the few that are words or clauses by design (listed, each with why, and each
/// still needed: one that starts in capitals is not on the list).
#[test]
fn no_message_is_a_piece_of_a_sentence() {
    let all = sources(EN);
    for (name, texts) in &written_by_the_authors() {
        for (id, source) in &all {
            let (text, _) = rendered(texts, id, source);
            let first = text.chars().next().expect("a text");
            let piece = first.is_lowercase() || matches!(first, ',' | ';' | '.');
            let listed = CLAUSES.iter().any(|(c, _)| c == id);
            assert!(!piece || listed, "{name} {id} starts as a piece: {text:?}");
        }
    }
    // A listed message that starts in capitals in both languages is no clause: off the list.
    for (listed, why) in CLAUSES {
        let source = all
            .iter()
            .find(|(id, _)| id == listed)
            .unwrap_or_else(|| panic!("{listed} ({why}) is no message"));
        let pieces = written_by_the_authors().iter().any(|(_, texts)| {
            let (text, _) = rendered(texts, &source.0, &source.1);
            text.chars().next().is_some_and(char::is_lowercase)
        });
        assert!(pieces, "{listed} starts in capitals: off the list");
    }
}

/// The lines of `ctl status` and `ctl watch`.
const STATUS_LINES: &[&str] = &[
    "pc-ctl-connected",
    "pc-ctl-connected-taken-off",
    "pc-ctl-waiting-for-the-headset-monitors",
    "pc-ctl-waiting-for-a-headset",
    "pc-ctl-waiting-for-the-headset-asleep",
    "pc-ctl-port-taken",
    "pc-ctl-not-running",
    "pc-ctl-headset-connected",
    "pc-ctl-headset-disconnected",
    "pc-ctl-headset-put-on",
    "pc-ctl-headset-taken-off",
    "pc-ctl-prostir-is-running",
    "pc-ctl-prostir-is-not-running-waiting",
    "pc-ctl-pairing-is-open-for",
    "pc-ctl-added-id",
];

/// The messages shown as notices: a title or a body.
const NOTICES: &[&str] = &[
    "pc-pairing-wrong-pairing-codes",
    "pc-pairing-someone-typed-wrong-codes-several",
    "pc-pairing-headset-paired",
    "pc-pairing-can-connect-now",
    "pc-pairing-pairing-a-headset",
    "pc-pairing-type-this-code-in-the-headset",
    "pc-pairing-the-headset-app-is-newer",
    "pc-pairing-the-headset-app-is-older",
    "pc-pairing-the-headset-app-is-older-unknown",
    "pc-pairing-the-headset-has",
    "pc-session-headset-battery",
    "pc-session-the-headset-battery-is-low",
    "pc-input-ask",
    "pc-input-ask-plain",
    "pc-wake-new-headset-nearby",
    "pc-wake-pair-it",
    "pc-wake-to-pair-it-choose-pair-a",
    "pc-worker-run-encoders-another-program-keeps-changing-the",
    "pc-worker-run-outputs-a-screen-sharing-program-changed-the",
    "pc-main-prostir-is-not-running",
    "pc-main-port-taken",
    "pc-local-prostir-is-already-running",
    "pc-local-prostir-is-already-running-pid",
];

/// The widest each kind of text goes, in the letters a person sees: a line of `ctl status`
/// fits a terminal, an item of the tray stays short, a notice stays short enough to
/// read. The pseudo-language, two fifths longer than English, is allowed two fifths
/// more of the widths of the tray and the notices (the desktop wraps those), but not
/// of a line of the terminal: that one has to fit.
#[test]
fn nothing_overflows() {
    let all = sources(EN);
    let source = |id: &str| {
        all.iter()
            .find(|(i, _)| i == id)
            .unwrap_or_else(|| panic!("{id}"))
    };
    let mut too_wide = Vec::new();
    for (name, texts) in languages() {
        let room = |limit: usize| {
            if name == "pseudo" {
                limit * 7 / 5
            } else {
                limit
            }
        };
        // A line of `ctl status` fits the terminal.
        for id in STATUS_LINES {
            let (text, _) = rendered(&texts, id, &source(id).1);
            if letters(&text) > 80 {
                too_wide.push(format!("{name} {id}: {} letters: {text}", letters(&text)));
            }
        }
        // An item of the tray: the messages of the tray, and the three items that say
        // on or off in a tray that draws no check mark.
        let mut items: Vec<String> = all
            .iter()
            .filter(|(id, _)| id.starts_with("pc-tray-") && id != "pc-tray-with-state")
            .map(|(id, source)| rendered(&texts, id, source).0)
            .collect();
        for label in [
            "pc-tray-no-limits",
            "pc-tray-sharper-text-about-2-ms-more",
            "pc-tray-count-this-pc-among-users",
        ] {
            for state in ["on", "off"] {
                items.push(texts.f(
                    "pc-tray-with-state",
                    &[("label", texts.t(label).into()), ("state", state.into())],
                ));
            }
        }
        for item in items {
            if letters(&item) > room(60) {
                too_wide.push(format!("{name} tray: {} letters: {item}", letters(&item)));
            }
        }
        // A notice.
        for id in NOTICES {
            let (text, _) = rendered(&texts, id, &source(id).1);
            if letters(&text) > room(200) {
                too_wide.push(format!("{name} {id}: {} letters", letters(&text)));
            }
        }
    }
    assert!(too_wide.is_empty(), "{}", too_wide.join("\n"));
}
