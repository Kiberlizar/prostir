//! How much of a language is translated, and whether it is ready to be built in.
//!
//! English is the reference. For one language this says how many messages are translated
//! and which are missing; which of the translated ones are *older than their English*
//! (English was changed after they were written); which are still English word for word;
//! and whether the language covers the menus a person sees first ([`READY`]).
//!
//! ## Which translations are older than their English
//!
//! Each translated message has a *stamp* in `crates/prostir-lang/stamps/<code>.txt`: a
//! fingerprint of the English text and one of the translation, as they were when the
//! stamp was made. A message is older than its English when the English fingerprint is no
//! longer the stamp's and the translation still is (nobody has touched it since): English
//! moved on and the translation did not. When the translation was edited after the stamp
//! and English changed too, the edit may have followed English or may have been something
//! else (a typo), and nothing here can tell which: it is reported as *to check*, until
//! whoever checks it runs `cargo lang stamp`, which records it.
//!
//! The stamps are kept apart from the language files on purpose: a translator edits one
//! `.ftl` file and nothing else, and does not need to know that stamps exist. Whoever
//! merges a translation (or changes English) runs `cargo lang stamp <code>`. A language
//! with no stamps yet is reported as such, not as stale.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use fluent_syntax::ast::{Entry, Message, Resource};

use crate::audit::{Finding, Rules, audit};
use crate::credit::translators;
use crate::{NAME_ID, TESTS_ONLY, strip_bom};

/// The menus a person sees first. A language is ready when it has every message of
/// these: the part of English's file (`### ...`) and the group in it (`## ...`) as English
/// names them, `"*"` for every group of the part. This is the one place the list is made;
/// a test checks that each entry still names something in `lang/en.ftl`.
pub const READY: &[(&str, &str)] = &[
    // The tray menu and the notices that pair a headset.
    ("PC app", "src/platform/linux/tray.rs"),
    ("PC app", "src/pairing.rs"),
    // The settings window: its pages, its status line, the pairing and the first run.
    ("Settings window", "*"),
    // The headset's menu: the welcome, pairing, monitors and the settings pages.
    ("Headset app", "Words used in many places"),
    ("Headset app", "The header and the tabs"),
    ("Headset app", "The palm menu"),
    ("Headset app", "Before a PC: the welcome and the PCs found"),
    ("Headset app", "Pairing"),
    ("Headset app", "Versions that cannot connect"),
    ("Headset app", "The first-run tips"),
    ("Headset app", "Quick"),
    ("Headset app", "Monitors"),
    ("Headset app", "Settings"),
    ("Headset app", "Settings: look"),
    ("Headset app", "Settings: controls"),
    ("Headset app", "Settings: sound"),
    ("Headset app", "Settings: language, time and date"),
    ("Headset app", "Settings: the PC"),
    ("Headset app", "Settings: help"),
    ("Headset app", "Messages"),
];

/// What the stamp of one message holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stamp {
    /// The fingerprint of the English message when the stamp was made.
    pub english: String,
    /// The fingerprint of the translation then.
    pub translation: String,
}

/// The stamps of one language, by message id.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stamps(pub BTreeMap<String, Stamp>);

impl Stamps {
    /// The stamps in `text`, the file `cargo lang stamp` writes: a line `id english
    /// translation` for each message. A line that is not one is left out.
    pub fn parse(text: &str) -> Self {
        let mut stamps = BTreeMap::new();
        for line in text.lines() {
            let mut parts = line.split_whitespace();
            if let (Some(id), Some(english), Some(translation), None) =
                (parts.next(), parts.next(), parts.next(), parts.next())
                && !id.starts_with('#')
            {
                stamps.insert(
                    id.to_owned(),
                    Stamp {
                        english: english.to_owned(),
                        translation: translation.to_owned(),
                    },
                );
            }
        }
        Self(stamps)
    }

    /// The file for these stamps of the language `code`.
    pub fn to_text(&self, code: &str) -> String {
        let mut out = format!(
            "# Written by `cargo lang stamp {code}`; do not edit by hand.\n\
             # For each translated message of {code}.ftl: its id, the fingerprint of the English text\n\
             # and the fingerprint of the translation, as they were when this was written. `cargo lang`\n\
             # reports a message as changed in English when English no longer has the first one and\n\
             # the translation still has the second, and as to check when both have changed.\n"
        );
        for (id, s) in &self.0 {
            let _ = writeln!(out, "{id} {} {}", s.english, s.translation);
        }
        out
    }

    /// These stamps brought up to date with the files, for `cargo lang stamp`: a message
    /// with no stamp, or whose translation was edited since its stamp, is stamped with
    /// what is in the files now; one whose English changed and whose translation did not
    /// keeps its stamp, so that it stays reported; a message the language no longer has
    /// loses its stamp. With `all`, every message is stamped as it is now: the English
    /// changes since were not ones that a translation needs to follow.
    pub fn updated(&self, english: &str, text: &str, all: bool) -> Self {
        let en = fingerprints(english);
        let tr = fingerprints(text);
        let mut out = BTreeMap::new();
        for (id, translation) in tr {
            let Some(english) = en.get(&id) else { continue };
            let now = Stamp {
                english: english.clone(),
                translation: translation.clone(),
            };
            let kept = match self.0.get(&id) {
                Some(old) if !all && old.translation == translation => old.clone(),
                _ => now,
            };
            out.insert(id, kept);
        }
        Self(out)
    }
}

/// A short, stable fingerprint of `text`: FNV-1a, 64 bits, in 16 hex digits. It is not
/// secret and not for security: only to tell a changed text from an unchanged one.
pub fn fingerprint(text: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.bytes() {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// The fingerprint of each message of `text` by id. The message as Fluent writes it back
/// (so that spacing and line breaks that mean nothing do not count) and without the
/// comment above it (a note for translators may change without the text changing).
pub fn fingerprints(text: &str) -> BTreeMap<String, String> {
    let resource = match fluent_syntax::parser::parse(strip_bom(text)) {
        Ok(r) => r,
        Err((r, _)) => r,
    };
    resource
        .body
        .iter()
        .filter_map(|e| match e {
            Entry::Message(m) => Some((m.id.name.to_owned(), fingerprint_of(m))),
            _ => None,
        })
        .collect()
}

fn fingerprint_of(m: &Message<&str>) -> String {
    let bare = Message {
        id: m.id.clone(),
        value: m.value.clone(),
        attributes: m.attributes.clone(),
        comment: None,
    };
    let one = Resource {
        body: vec![Entry::Message(bare)],
    };
    fingerprint(&fluent_syntax::serializer::serialize(&one))
}

/// A group of messages of English's file: where the person sees them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    /// The part of the file: the text of the `### ...` line before it (`Headset app`).
    pub section: String,
    /// The group: the text of the `## ...` line before it, empty before the first.
    pub name: String,
    /// The ids of its messages.
    pub ids: Vec<String>,
}

/// The groups of `english`, in the order of the file.
pub fn groups(english: &str) -> Vec<Group> {
    let resource = match fluent_syntax::parser::parse(strip_bom(english)) {
        Ok(r) => r,
        Err((r, _)) => r,
    };
    let mut out: Vec<Group> = Vec::new();
    let (mut section, mut name) = (String::new(), String::new());
    for e in &resource.body {
        match e {
            Entry::ResourceComment(c) => {
                c.content.join(" ").trim().clone_into(&mut section);
                name.clear();
            }
            Entry::GroupComment(c) => c.content.join(" ").trim().clone_into(&mut name),
            Entry::Message(m) => {
                let at = out
                    .iter()
                    .position(|g| g.section == section && g.name == name);
                let group = match at {
                    Some(at) => &mut out[at],
                    None => {
                        out.push(Group {
                            section: section.clone(),
                            name: name.clone(),
                            ids: Vec::new(),
                        });
                        let last = out.len() - 1;
                        &mut out[last]
                    }
                };
                group.ids.push(m.id.name.to_owned());
            }
            _ => {}
        }
    }
    out
}

/// What [`status`] found out about one language.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    /// What the language calls itself, or its code when the file does not say.
    pub name: String,
    /// The messages English has, not counting those only the tests show.
    pub total: usize,
    /// How many of them the file has.
    pub translated: usize,
    /// The ids the file lacks (shown in English).
    pub missing: Vec<String>,
    /// The ids whose text is English word for word: not translated yet, or a word that
    /// is the same in the language.
    pub same_as_english: Vec<String>,
    /// The ids whose English changed after they were translated; see the module's text.
    pub stale: Vec<String>,
    /// The ids whose translation was edited since the stamp and whose English changed
    /// too: the edit may not have followed English, so someone looks, then stamps.
    pub to_check: Vec<String>,
    /// Whether there is a record of when each was translated (the stamps).
    pub stamped: bool,
    /// How many translated messages the stamps do not know yet.
    pub unrecorded: usize,
    /// Per group of [`READY`], the ids of it the file lacks; none when it has them all.
    pub lacking_first_menus: Vec<(String, Vec<String>)>,
    /// What is wrong in the file ([`audit`]).
    pub problems: Vec<Finding>,
    /// The translators the file names.
    pub translators: Vec<String>,
}

impl Status {
    /// Whether the language may be built in: it covers the menus a person sees first and
    /// has nothing wrong in it.
    pub fn ready(&self) -> bool {
        self.lacking_first_menus.is_empty() && self.problems.is_empty()
    }
}

/// The status of the language file `text` against `english`. `stamps`: what is known of
/// when each message was translated; none if the language has no stamps yet.
pub fn status(english: &str, text: &str, rules: &Rules<'_>, stamps: Option<&Stamps>) -> Status {
    let en = fingerprints(english);
    let tr = fingerprints(text);
    let counted = |id: &&String| !id.contains(TESTS_ONLY);
    let mut missing = Vec::new();
    let mut same = Vec::new();
    let mut stale = Vec::new();
    let mut to_check = Vec::new();
    let mut unrecorded = 0;
    let mut translated = 0;
    let mut total = 0;
    for (id, now_en) in en.iter().filter(|(id, _)| counted(id)) {
        total += 1;
        let Some(now_tr) = tr.get(id) else {
            missing.push(id.clone());
            continue;
        };
        translated += 1;
        if now_tr == now_en && id != NAME_ID {
            same.push(id.clone());
        }
        if let Some(stamps) = stamps {
            match stamps.0.get(id) {
                None => unrecorded += 1,
                // English is as it was: nothing to follow.
                Some(s) if s.english == *now_en => {}
                // English moved on and nobody touched the translation.
                Some(s) if s.translation == *now_tr => stale.push(id.clone()),
                // English moved on and the translation was edited since the stamp.
                Some(_) => to_check.push(id.clone()),
            }
        }
    }
    let lacking = groups(english)
        .into_iter()
        .filter(|g| {
            READY
                .iter()
                .any(|(s, n)| *s == g.section && (*n == "*" || *n == g.name))
        })
        .filter_map(|g| {
            let ids: Vec<String> = g
                .ids
                .into_iter()
                .filter(|id| !id.contains(TESTS_ONLY) && !tr.contains_key(id))
                .collect();
            (!ids.is_empty()).then(|| {
                let label = if g.name.is_empty() {
                    g.section
                } else {
                    format!("{}: {}", g.section, g.name)
                };
                (label, ids)
            })
        })
        .collect();
    let name = crate::messages(text)
        .0
        .remove(NAME_ID)
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_default();
    Status {
        name,
        total,
        translated,
        missing,
        same_as_english: same,
        stale,
        to_check,
        stamped: stamps.is_some(),
        unrecorded,
        lacking_first_menus: lacking,
        problems: audit(english, text, rules),
        translators: translators(text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EN: &str = "language-name = English\n\n### Headset app\n\n## Pairing\n\n\
        pair-title = Pair\n# A note\npair-code = Code { $code }\n\n## Other\n\nrare = Rare\n\
        run-tests-only = Only for tests\n";

    fn rules() -> Rules<'static> {
        Rules {
            code: "pl",
            covers: None,
            names_itself: true,
        }
    }

    #[test]
    fn fingerprints_change_with_the_text_and_not_with_the_comment_or_spacing() {
        let a = fingerprints("x = Hello\n");
        assert_eq!(a, fingerprints("# A comment\nx = Hello\n"));
        assert_eq!(a, fingerprints("x =   Hello\n"));
        assert_ne!(a, fingerprints("x = Hello!\n"));
        assert_eq!(fingerprint("a").len(), 16);
        assert_eq!(fingerprint("a"), fingerprint("a"));
        assert_ne!(fingerprint("a"), fingerprint("b"));
    }

    #[test]
    fn the_status_counts_what_is_translated_and_what_is_missing() {
        let pl = "language-name = Polski\npair-title = Paruj\nrare = Rare\n";
        let s = status(EN, pl, &rules(), None);
        // The message only the tests show is not counted.
        assert_eq!((s.total, s.translated), (4, 3));
        assert_eq!(s.missing, ["pair-code"]);
        assert_eq!(s.same_as_english, ["rare"]);
        assert!(!s.stamped && s.stale.is_empty());
    }

    #[test]
    fn a_language_is_ready_when_it_has_the_first_menus() {
        let ready = READY
            .iter()
            .any(|(s, n)| *s == "Headset app" && *n == "Pairing");
        assert!(ready, "the example relies on Pairing being in the list");
        let one = "language-name = Polski\npair-title = Paruj\n";
        let s = status(EN, one, &rules(), None);
        assert_eq!(
            s.lacking_first_menus,
            [(
                "Headset app: Pairing".to_owned(),
                vec!["pair-code".to_owned()]
            )]
        );
        assert!(!s.ready());
        let both = "language-name = Polski\npair-title = Paruj\npair-code = Kod { $code }\n";
        let s = status(EN, both, &rules(), None);
        assert!(s.lacking_first_menus.is_empty() && s.ready(), "{s:?}");
        // Complete, but with something wrong in it: not ready.
        let wrong = "language-name = Polski\npair-title = Paruj\npair-code = Kod\n";
        let s = status(EN, wrong, &rules(), None);
        assert!(s.lacking_first_menus.is_empty() && !s.ready());
    }

    #[test]
    fn a_translation_older_than_its_english_is_reported() {
        let pl = "language-name = Polski\npair-title = Paruj\npair-code = Kod { $code }\n";
        let stamps = Stamps::default().updated(EN, pl, false);
        assert_eq!(stamps.0.len(), 3);
        // Nothing changed: nothing is old.
        let s = status(EN, pl, &rules(), Some(&stamps));
        assert!(
            s.stale.is_empty() && s.unrecorded == 0 && s.stamped,
            "{s:?}"
        );
        // English changes one message: its translation is older than it.
        let en2 = EN.replace("pair-title = Pair\n", "pair-title = Pair this PC\n");
        let s = status(&en2, pl, &rules(), Some(&stamps));
        assert_eq!(s.stale, ["pair-title"]);
        // The translator updates it: no longer old, but it is not taken as up to date either:
        // the edit may not have followed English. It is for someone to check; stamping then
        // records it.
        let pl2 = pl.replace("Paruj", "Paruj ten komputer");
        let s = status(&en2, &pl2, &rules(), Some(&stamps));
        assert!(s.stale.is_empty(), "{s:?}");
        assert_eq!(s.to_check, ["pair-title"]);
        let again = stamps.updated(&en2, &pl2, false);
        let s = status(&en2, &pl2, &rules(), Some(&again));
        assert!(s.stale.is_empty() && s.to_check.is_empty(), "{s:?}");
        // Stamping while the translation is still the old one leaves it reported.
        let kept = stamps.updated(&en2, pl, false);
        assert_eq!(
            status(&en2, pl, &rules(), Some(&kept)).stale,
            ["pair-title"]
        );
        // A change that needs no new translation is accepted for all at once.
        let all = stamps.updated(&en2, pl, true);
        assert!(status(&en2, pl, &rules(), Some(&all)).stale.is_empty());
    }

    #[test]
    fn an_edit_while_english_changed_is_to_check_and_an_edit_alone_is_not() {
        let pl = "language-name = Polski\npair-title = Paruj\npair-code = Kod { $code }\n";
        let stamps = Stamps::default().updated(EN, pl, false);
        // A typo mended while English is as it was: nothing to check, nothing old.
        let typo = pl.replace("Paruj", "Parouj");
        let s = status(EN, &typo, &rules(), Some(&stamps));
        assert!(s.stale.is_empty() && s.to_check.is_empty(), "{s:?}");
        // The same edit when English changed in the meantime: someone looks.
        let en2 = EN.replace("pair-title = Pair\n", "pair-title = Pair this PC\n");
        let s = status(&en2, &typo, &rules(), Some(&stamps));
        assert!(s.stale.is_empty(), "{s:?}");
        assert_eq!(s.to_check, ["pair-title"]);
        // Only the message that changed is listed; the other is as it was.
        assert_eq!(s.unrecorded, 0);
        // Stamping, once looked at, records it.
        let looked_at = stamps.updated(&en2, &typo, false);
        let s = status(&en2, &typo, &rules(), Some(&looked_at));
        assert!(s.stale.is_empty() && s.to_check.is_empty(), "{s:?}");
    }

    #[test]
    fn a_message_the_stamps_do_not_know_is_counted_not_stale() {
        let pl = "language-name = Polski\npair-title = Paruj\n";
        let s = status(EN, pl, &rules(), Some(&Stamps::default()));
        assert_eq!((s.unrecorded, s.stale.len()), (2, 0));
    }

    #[test]
    fn stamps_are_written_and_read_back() {
        let pl = "language-name = Polski\npair-title = Paruj\n";
        let stamps = Stamps::default().updated(EN, pl, false);
        let text = stamps.to_text("pl");
        assert!(text.starts_with("# Written by `cargo lang stamp pl`"));
        assert_eq!(Stamps::parse(&text), stamps);
        assert_eq!(Stamps::parse("garbage\n# c a b\nx y\n"), Stamps::default());
    }

    #[test]
    fn groups_follow_the_comments_of_the_file() {
        let g = groups(EN);
        let names: Vec<(&str, &str, usize)> = g
            .iter()
            .map(|g| (g.section.as_str(), g.name.as_str(), g.ids.len()))
            .collect();
        assert_eq!(
            names,
            [
                ("", "", 1),
                ("Headset app", "Pairing", 2),
                ("Headset app", "Other", 2),
            ]
        );
    }
}
