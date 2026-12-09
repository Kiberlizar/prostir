//! The plural forms a language has for whole numbers, as Fluent's own rules give them.
//!
//! Fluent picks the variant of `{ $n -> [one] ... [few] ... }` by the language's plural
//! rules, so asking it is the way to know the forms without a table of our own that could
//! disagree: a message is made with each number and the form that was picked is read back.

use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentResource, FluentValue};
use unic_langid::LanguageIdentifier;

/// A message that says which form it was given.
const PROBE: &str = "f = { $n ->\n    [zero] zero\n    [one] one\n    [two] two\n    [few] few\n    [many] many\n   *[other] other\n}\n";

/// The forms of Fluent's plurals, in the order of the CLDR.
const FORMS: [&str; 6] = ["zero", "one", "two", "few", "many", "other"];

/// How far up the whole numbers are tried: the forms of every language repeat well
/// before it.
const UP_TO: u32 = 1000;

/// The plural forms a whole number can take in the language `code`, each with the
/// smallest number (1 or more, else 0) that takes it, in the order `zero`, `one`, `two`,
/// `few`, `many`, `other`. English gives `one` (1) and `other` (2), Ukrainian and Polish
/// `one` (1), `few` (2) and `many` (5); a language Fluent knows no rules for, `other`.
pub fn forms(code: &str) -> Vec<(&'static str, u32)> {
    let lang: LanguageIdentifier = code.parse().unwrap_or_default();
    let mut bundle = FluentBundle::new_concurrent(vec![lang]);
    bundle.set_use_isolating(false);
    let Ok(resource) = FluentResource::try_new(PROBE.to_owned()) else {
        return Vec::new();
    };
    if bundle.add_resource(resource).is_err() {
        return Vec::new();
    }
    let Some(pattern) = bundle.get_message("f").and_then(|m| m.value()) else {
        return Vec::new();
    };
    let mut first: [Option<u32>; 6] = [None; 6];
    for n in (1..=UP_TO).chain(std::iter::once(0)) {
        let mut args = FluentArgs::new();
        args.set("n", FluentValue::from(f64::from(n)));
        let mut errors = Vec::new();
        let form = bundle.format_pattern(pattern, Some(&args), &mut errors);
        if let Some(at) = FORMS.iter().position(|f| *f == form) {
            first[at].get_or_insert(n);
        }
    }
    FORMS
        .iter()
        .zip(first)
        .filter_map(|(form, n)| n.map(|n| (*form, n)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_language_has_the_forms_its_numbers_take() {
        assert_eq!(forms("en"), [("one", 1), ("other", 2)]);
        assert_eq!(forms("uk"), [("one", 1), ("few", 2), ("many", 5)]);
        assert_eq!(forms("pl"), [("one", 1), ("few", 2), ("many", 5)]);
        assert_eq!(forms("ru"), [("one", 1), ("few", 2), ("many", 5)]);
        assert_eq!(forms("ja"), [("other", 1)]);
        // 0 is a form of its own in Arabic, and only 0 takes it: found last, after 1 up.
        assert_eq!(
            forms("ar"),
            [
                ("zero", 0),
                ("one", 1),
                ("two", 2),
                ("few", 3),
                ("many", 11),
                ("other", 100)
            ]
        );
    }

    #[test]
    fn a_language_without_rules_still_has_forms() {
        // Fluent uses the rules of its default language for one it has none for.
        assert!(!forms("xx").is_empty());
        assert!(!forms("").is_empty());
    }
}
