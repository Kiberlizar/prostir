//! The checks of a language file: what must be true of any translation before it is
//! built in. They run in the tests for every file in `lang/`, and `cargo lang` runs them
//! on the files a translator is working on, so that both say the same thing.
//!
//! A translation need not be complete: a message it lacks is shown in English. What it
//! must not do is be wrong where it is: a line that does not parse, a message English
//! does not have, a placeholder that is not English's, a plural form its language needs
//! and the text lacks, a character the headset's font cannot draw, a long dash. Each
//! finding says where (the line, the message) and what to change, in words a translator
//! can act on without reading the code.
//!
//! What is *not* here because it needs the programs: whether the texts fit where they are
//! shown. The headset's layout tests do that for every built-in language
//! (`crates/prostir-client/src/ui/tests/overflow.rs`).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentResource, FluentValue};
use fluent_syntax::ast::{
    CallArguments, Entry, Expression, InlineExpression, Message, Pattern, PatternElement,
    VariantKey,
};
use unic_langid::LanguageIdentifier;

use crate::credit::translators;
use crate::{NAME_ID, strip_bom};

/// The forms of a plural, as Fluent and the CLDR name them.
const FORMS: [&str; 6] = ["zero", "one", "two", "few", "many", "other"];

/// One thing wrong in a file, with where it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    /// The line (from 1) of the message or of the text itself, where there is one.
    pub line: Option<usize>,
    /// The message the finding is about, if it is about one.
    pub id: Option<String>,
    /// What is wrong, and what to change.
    pub what: String,
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(line) = self.line {
            write!(f, "line {line}: ")?;
        }
        if let Some(id) = &self.id {
            write!(f, "{id}: ")?;
        }
        f.write_str(&self.what)
    }
}

/// What a file is checked against.
pub struct Rules<'a> {
    /// The language's code (`pl`, `pt-BR`): its plural forms are the ones its messages
    /// must have.
    pub code: &'a str,
    /// Whether a character has a glyph in the font the headset draws with; none: not
    /// checked.
    pub covers: Option<&'a dyn Fn(char) -> bool>,
    /// The file must name its language (`language-name`). The texts of the headset's
    /// "For development" part are a second file of a language and need not.
    pub names_itself: bool,
}

/// Everything wrong in `text`, a language's file, against `english`, the reference. A
/// message `text` lacks is not wrong (it is shown in English); see [`crate::status`] for
/// what is lacking.
pub fn audit(english: &str, text: &str, rules: &Rules<'_>) -> Vec<Finding> {
    let (english, text) = (strip_bom(english), strip_bom(text));
    let mut found = Vec::new();
    let (resource, errors) = match fluent_syntax::parser::parse(text) {
        Ok(r) => (r, Vec::new()),
        Err((r, errors)) => (r, errors),
    };
    for e in &errors {
        // Where the unreadable part starts (the error itself may be at its end).
        let from = e.slice.as_ref().map_or(e.pos.start, |s| s.start);
        let start = from
            + text
                .get(from..)
                .map_or(0, |t| t.len() - t.trim_start().len());
        let line = line_at(text, start);
        found.push(Finding {
            line: Some(line),
            id: None,
            what: format!(
                "this does not read as Fluent ({}): {:?}. Check the message for a missing `=` or `}}`, a text that starts at the beginning of a line without an id, or a `{{` that is not closed",
                e.kind,
                text.lines().nth(line - 1).unwrap_or("").trim()
            ),
        });
    }
    let reference = reference_messages(english);
    let lines = message_lines(text);
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let ours: Vec<&Message<&str>> = resource
        .body
        .iter()
        .filter_map(|e| match e {
            Entry::Message(m) => Some(m),
            _ => None,
        })
        .collect();

    if rules.names_itself {
        let named = ours
            .iter()
            .find(|m| m.id.name == NAME_ID)
            .and_then(|m| m.value.as_ref())
            .is_some_and(|v| !facts_of_pattern(v).text.trim().is_empty());
        if !named {
            found.push(Finding {
                line: None,
                id: Some(NAME_ID.to_owned()),
                what: format!(
                    "the file does not name its language: add a line `{NAME_ID} = ...` with the name of the language in that language (`{NAME_ID} = Polski`), as the language lists show it"
                ),
            });
        }
    }

    let forms = crate::plural::forms(rules.code);
    let bundle = bundle_of(rules.code, text);
    let mut written: BTreeMap<&str, usize> = BTreeMap::new();
    for m in ours {
        let id = m.id.name;
        // A message written twice has a line for each time.
        let nth = written.entry(id).or_insert(0);
        let line = lines.get(id).and_then(|l| l.get(*nth)).copied();
        *nth += 1;
        let at = |what: String| Finding {
            line,
            id: Some(id.to_owned()),
            what,
        };
        if !seen.insert(id) {
            let all = lines.get(id).map_or_else(String::new, |l| {
                l.iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(" and ")
            });
            found.push(at(format!(
                "the message is written twice (lines {all}): the second replaces the first, delete one of them"
            )));
        }
        let Some(en) = reference.get(id) else {
            found.push(at(
                "is not a message of English. Check the id for a typo, or the message was removed from English: delete it from this file, or rename it".to_owned(),
            ));
            continue;
        };
        let facts = facts_of(m);
        if let Some(what) = differ("variable", &facts.variables, &en.variables, |v| {
            format!("{{ ${v} }}")
        }) {
            found.push(at(format!(
                "{what}. A placeholder keeps its name whatever the language: only the words around it are translated"
            )));
        }
        if let Some(what) = differ("reference", &facts.references, &en.references, Clone::clone) {
            found.push(at(format!(
                "{what}. A term or message in braces (`{{ -name }}`) stays as in English"
            )));
        }
        if let Some(what) = differ("attribute", &facts.attributes, &en.attributes, |a| {
            format!(".{a}")
        }) {
            found.push(at(format!(
                "{what}. Keep each `.attribute =` line of English, with the same name"
            )));
        }
        for what in selector_problems(rules.code, &forms, &facts.selectors, &en.selectors) {
            found.push(at(what));
        }
        if let Some(covers) = rules.covers {
            let missing = missing_glyphs(&facts.text, covers);
            if !missing.is_empty() {
                found.push(at(format!(
                    "the headset's font has no glyph for {}, so the menu would draw empty boxes. The font has Latin, Cyrillic and Greek letters; another script (Arabic, Hebrew, Devanagari, Chinese, Japanese, Korean, Thai) needs a font and text shaping that Prostir does not have yet",
                    list_chars(&missing)
                )));
            }
        }
        for what in cannot_be_shown(&bundle, id, &facts.variables) {
            found.push(at(format!("this text cannot be shown: {what}")));
        }
    }

    if let Some(covers) = rules.covers {
        for name in translators(text) {
            let missing = missing_glyphs(&name, covers);
            if !missing.is_empty() {
                found.push(Finding {
                    line: translator_line(text),
                    id: None,
                    what: format!(
                        "the name {name:?} has {} that the headset's font cannot draw, and names are shown there: write the name in Latin letters",
                        list_chars(&missing)
                    ),
                });
            }
        }
    }

    for (n, line) in text.lines().enumerate() {
        if line.contains('\u{2014}') || line.contains('\u{2013}') {
            found.push(Finding {
                line: Some(n + 1),
                id: None,
                what: "a long dash (U+2014 or U+2013): Prostir's texts use a comma, a colon, a full stop or a hyphen instead".to_owned(),
            });
        }
    }
    found.sort_by_key(|f| f.line.unwrap_or(0));
    found
}

/// The one-line description of how `have` differs from `want` (`variable { $n } is missing`),
/// or none when they are the same set. `show` writes a name the way the file does.
fn differ(
    what: &str,
    have: &BTreeSet<String>,
    want: &BTreeSet<String>,
    show: impl Fn(&String) -> String,
) -> Option<String> {
    let list = |names: Vec<&String>| names.into_iter().map(&show).collect::<Vec<_>>().join(", ");
    let lacks: Vec<&String> = want.difference(have).collect();
    let extra: Vec<&String> = have.difference(want).collect();
    let mut parts = Vec::new();
    if !lacks.is_empty() {
        parts.push(format!(
            "English has the {what} {} that this text lacks",
            list(lacks)
        ));
    }
    if !extra.is_empty() {
        parts.push(format!(
            "this text has the {what} {} that English does not have",
            list(extra)
        ));
    }
    (!parts.is_empty()).then(|| parts.join("; "))
}

/// What is wrong with the forms `keys` of one plural, in the language whose whole numbers
/// need `forms`.
fn plural_problem(code: &str, forms: &[(&'static str, u32)], keys: &[String]) -> Option<String> {
    let unknown: Vec<&String> = keys
        .iter()
        .filter(|k| !FORMS.contains(&k.as_str()))
        .collect();
    if let Some(k) = unknown.first() {
        return Some(format!(
            "[{k}] is not a plural form: the forms are {}",
            FORMS.map(|f| format!("[{f}]")).join(", ")
        ));
    }
    let lacking: Vec<String> = forms
        .iter()
        .filter(|(form, _)| !keys.iter().any(|k| k == form))
        .map(|(form, example)| format!("[{form}] (as for {example})"))
        .collect();
    if lacking.is_empty() {
        return None;
    }
    let needs: Vec<String> = forms
        .iter()
        .map(|(form, example)| format!("[{form}] ({example})"))
        .collect();
    Some(format!(
        "the plural lacks {}: the language {code} has the forms {} for whole numbers. Add a line for each form, and mark the one for the other numbers with `*`; where two forms read the same in the language, write the same text on both lines",
        and_list(&lacking),
        needs.join(", ")
    ))
}

/// The characters of `text` that `covers` does not, each once, in the order they come.
/// A newline and a plain space are no glyphs.
fn missing_glyphs(text: &str, covers: &dyn Fn(char) -> bool) -> Vec<char> {
    let mut out = Vec::new();
    for c in text.chars() {
        if c != '\n' && c != ' ' && !covers(c) && !out.contains(&c) {
            out.push(c);
        }
    }
    out
}

fn list_chars(chars: &[char]) -> String {
    let mut parts: Vec<String> = chars
        .iter()
        .take(6)
        .map(|c| format!("{c:?} (U+{:04X})", u32::from(*c)))
        .collect();
    if chars.len() > 6 {
        parts.push(format!("and {} more", chars.len() - 6));
    }
    parts.join(", ")
}

/// The messages of `text` as Fluent reads them in the language `code`.
fn bundle_of(code: &str, text: &str) -> FluentBundle<FluentResource> {
    let lang: LanguageIdentifier = code.parse().unwrap_or_default();
    let mut bundle = FluentBundle::new_concurrent(vec![lang]);
    bundle.set_use_isolating(false);
    if let Err(errors) = bundle.add_builtins() {
        log::warn!("Fluent's built-in functions: {errors}");
    }
    let resource = match FluentResource::try_new(text.to_owned()) {
        Ok(r) => r,
        Err((r, _)) => r,
    };
    bundle.add_resource_overriding(resource);
    bundle
}

/// What Fluent reports when message `id` of `bundle` is made into text with each of its
/// `variables` filled in: a reference to a message or term that is not there, a function
/// used wrongly.
fn cannot_be_shown(
    bundle: &FluentBundle<FluentResource>,
    id: &str,
    variables: &BTreeSet<String>,
) -> Vec<String> {
    let Some(message) = bundle.get_message(id) else {
        return Vec::new();
    };
    let mut args = FluentArgs::new();
    for name in variables {
        args.set(name.as_str(), FluentValue::from(2.0));
    }
    let mut errors = Vec::new();
    for pattern in message
        .value()
        .into_iter()
        .chain(message.attributes().map(|a| a.value()))
    {
        let _ = bundle.format_pattern(pattern, Some(&args), &mut errors);
    }
    let mut out: Vec<String> = errors.iter().map(ToString::to_string).collect();
    out.dedup();
    out
}

/// The line (from 1) of byte `at` in `text`.
fn line_at(text: &str, at: usize) -> usize {
    let end = at.min(text.len());
    text.as_bytes()[..end]
        .iter()
        .filter(|b| **b == b'\n')
        .count()
        + 1
}

/// The line of the translators' comment, if the file has one.
fn translator_line(text: &str) -> Option<usize> {
    text.lines()
        .position(|l| {
            l.trim_start_matches('#')
                .trim_start()
                .to_ascii_lowercase()
                .starts_with("translators:")
        })
        .map(|n| n + 1)
}

/// The line each message starts on: every line that begins with an id and `=`.
pub fn message_lines(text: &str) -> BTreeMap<String, Vec<usize>> {
    let mut out: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (n, line) in text.lines().enumerate() {
        let id: String = line
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        let starts_alpha = id.starts_with(|c: char| c.is_ascii_alphabetic());
        if starts_alpha && line[id.len()..].trim_start().starts_with('=') {
            out.entry(id).or_default().push(n + 1);
        }
    }
    out
}

/// What the reference says of each of its messages.
fn reference_messages(english: &str) -> BTreeMap<String, Facts> {
    let resource = match fluent_syntax::parser::parse(english) {
        Ok(r) => r,
        Err((r, _)) => r,
    };
    resource
        .body
        .iter()
        .filter_map(|e| match e {
            Entry::Message(m) => Some((m.id.name.to_owned(), facts_of(m))),
            _ => None,
        })
        .collect()
}

/// What a message contains that the checks look at.
#[derive(Default)]
struct Facts {
    /// `$name` placeholders, in the text and in every attribute.
    variables: BTreeSet<String>,
    /// Terms (`-name`) and messages (`name`) the text refers to.
    references: BTreeSet<String>,
    /// The names of the attributes.
    attributes: BTreeSet<String>,
    /// Each choice (`{ $n -> [one] ... *[other] ... }`) of the text, in the order they come.
    selectors: Vec<Selector>,
    /// The text itself, with what is chosen between and the literal strings in braces.
    text: String,
}

/// A choice in a text: what it is made on and the words it chooses between.
struct Selector {
    /// What is chosen on: `$n` for a placeholder (also inside `NUMBER($n)`), `-term.attr` for
    /// an attribute of a term. Empty when it is a literal.
    on: String,
    /// The identifier keys (`one`, `few`, `video`); the number keys (`[0]`) are not held to
    /// anything.
    keys: Vec<String>,
}

impl Selector {
    /// Whether it picks a form of a plural: a key that is one of the CLDR forms other than
    /// `other`. `[other]` alone says nothing: every choice has a default. One that picks
    /// between words (`[video]` and a default `*[other]`) is not a plural.
    fn is_plural(&self) -> bool {
        self.keys
            .iter()
            .any(|k| k != "other" && FORMS.contains(&k.as_str()))
    }
}

/// What a choice is made on, as the file writes it.
fn selected_on(i: &InlineExpression<&str>) -> String {
    match i {
        InlineExpression::VariableReference { id } => format!("${}", id.name),
        InlineExpression::FunctionReference { arguments, .. } => arguments
            .positional
            .first()
            .map_or_else(String::new, selected_on),
        InlineExpression::TermReference { id, attribute, .. } => match attribute {
            Some(a) => format!("-{}.{}", id.name, a.name),
            None => format!("-{}", id.name),
        },
        InlineExpression::MessageReference { id, attribute } => match attribute {
            Some(a) => format!("{}.{}", id.name, a.name),
            None => id.name.to_owned(),
        },
        InlineExpression::Placeable { expression } => match &**expression {
            Expression::Inline(inner) => selected_on(inner),
            Expression::Select { selector, .. } => selected_on(selector),
        },
        InlineExpression::StringLiteral { .. } | InlineExpression::NumberLiteral { .. } => {
            String::new()
        }
    }
}

/// `a`, `a and b`, `a, b and c`.
fn and_list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [only] => only.clone(),
        [head @ .., last] => format!("{} and {last}", head.join(", ")),
    }
}

/// What a choice is made on, as a translator reads it: `{ $n }`.
fn show_on(on: &str) -> String {
    if on.is_empty() {
        "a fixed value".to_owned()
    } else {
        format!("{{ {on} }}")
    }
}

/// What is wrong with the choices of a text, against those of the English one. Each choice
/// is matched with the English one made on the same placeholder (the first with the first).
///
/// - A plural of English is a plural here too, with the forms the language needs: one that
///   keeps only `[other]`, or is left out, is found where the language has more than one
///   form; a key that is not a form (`[uno]`) is found.
/// - A choice between words keeps English's words as keys: the program picks by them, so
///   `[sí]` for `[yes]` would never be picked and the default would always show.
/// - A plural English does not have is checked the same way (a language may need one where
///   English has none).
fn selector_problems(
    code: &str,
    forms: &[(&'static str, u32)],
    ours: &[Selector],
    english: &[Selector],
) -> Vec<String> {
    let mut found = Vec::new();
    let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
    for s in ours {
        let n = seen.entry(s.on.as_str()).or_insert(0);
        let en = english.iter().filter(|e| e.on == s.on).nth(*n);
        *n += 1;
        match en {
            Some(e) if e.is_plural() => found.extend(plural_problem(code, forms, &s.keys)),
            Some(e) => {
                let wrong: Vec<String> = s
                    .keys
                    .iter()
                    .filter(|k| !e.keys.contains(k))
                    .map(|k| format!("[{k}]"))
                    .collect();
                if !wrong.is_empty() {
                    found.push(format!(
                        "the choice on {} has the {} {}, which English's choice does not have ({}): the program picks by the words of English, so keep them as they are and translate only the text after each",
                        show_on(&s.on),
                        if wrong.len() == 1 { "key" } else { "keys" },
                        wrong.join(", "),
                        e.keys
                            .iter()
                            .map(|k| format!("[{k}]"))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ));
                }
            }
            None if s.is_plural() => found.extend(plural_problem(code, forms, &s.keys)),
            None => {}
        }
    }
    if forms.len() > 1 {
        for (on, count) in english.iter().filter(|e| e.is_plural()).fold(
            BTreeMap::<&str, usize>::new(),
            |mut m, e| {
                *m.entry(e.on.as_str()).or_default() += 1;
                m
            },
        ) {
            let have = ours.iter().filter(|s| s.on == on).count();
            if have < count {
                found.push(format!(
                    "English picks the form by the number {} and this text does not: the language {code} has the forms {} for whole numbers. Write a line for each form (the same text on two of them where the language reads them alike), and mark the one for the other numbers with `*`",
                    show_on(on),
                    forms
                        .iter()
                        .map(|(form, example)| format!("[{form}] ({example})"))
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
        }
    }
    found
}

fn facts_of(m: &Message<&str>) -> Facts {
    let mut facts = Facts::default();
    if let Some(p) = &m.value {
        visit_pattern(p, &mut facts);
    }
    for a in &m.attributes {
        facts.attributes.insert(a.id.name.to_owned());
        visit_pattern(&a.value, &mut facts);
    }
    facts
}

fn facts_of_pattern(p: &Pattern<&str>) -> Facts {
    let mut facts = Facts::default();
    visit_pattern(p, &mut facts);
    facts
}

fn visit_pattern(p: &Pattern<&str>, facts: &mut Facts) {
    for element in &p.elements {
        match element {
            PatternElement::TextElement { value } => {
                facts.text.push_str(value);
                facts.text.push('\n');
            }
            PatternElement::Placeable { expression } => visit_expression(expression, facts),
        }
    }
}

fn visit_expression(e: &Expression<&str>, facts: &mut Facts) {
    match e {
        Expression::Inline(i) => visit_inline(i, facts),
        Expression::Select { selector, variants } => {
            visit_inline(selector, facts);
            let keys: Vec<String> = variants
                .iter()
                .filter_map(|v| match &v.key {
                    VariantKey::Identifier { name } => Some((*name).to_owned()),
                    VariantKey::NumberLiteral { .. } => None,
                })
                .collect();
            facts.selectors.push(Selector {
                on: selected_on(selector),
                keys,
            });
            for v in variants {
                visit_pattern(&v.value, facts);
            }
        }
    }
}

fn visit_inline(i: &InlineExpression<&str>, facts: &mut Facts) {
    let arguments = |a: &CallArguments<&str>, facts: &mut Facts| {
        for p in &a.positional {
            visit_inline(p, facts);
        }
        for n in &a.named {
            visit_inline(&n.value, facts);
        }
    };
    match i {
        InlineExpression::VariableReference { id } => {
            facts.variables.insert(id.name.to_owned());
        }
        InlineExpression::StringLiteral { value } => facts.text.push_str(value),
        InlineExpression::NumberLiteral { .. } => {}
        InlineExpression::MessageReference { id, attribute } => {
            facts.references.insert(match attribute {
                Some(a) => format!("{}.{}", id.name, a.name),
                None => id.name.to_owned(),
            });
        }
        InlineExpression::TermReference {
            id,
            attribute,
            arguments: args,
        } => {
            facts.references.insert(match attribute {
                Some(a) => format!("-{}.{}", id.name, a.name),
                None => format!("-{}", id.name),
            });
            if let Some(a) = args {
                arguments(a, facts);
            }
        }
        InlineExpression::FunctionReference { arguments: a, .. } => arguments(a, facts),
        InlineExpression::Placeable { expression } => visit_expression(expression, facts),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EN: &str = "language-name = English\n\
        hello = Hello, { $name }\n\
        files = { $n ->\n    [one] { $n } file\n   *[other] { $n } files\n}\n\
        tip = Tip\n    .hint = A hint\n\
        brand = { -app } is running\n";

    /// A font of the Latin letters (with the accents of the languages of Europe) and
    /// Cyrillic only, as a test double.
    fn latin_and_cyrillic(c: char) -> bool {
        c.is_ascii()
            || ('\u{c0}'..='\u{24f}').contains(&c)
            || ('\u{400}'..='\u{4ff}').contains(&c)
            || ('\u{2000}'..='\u{206f}').contains(&c)
    }

    fn rules(code: &str) -> Rules<'_> {
        Rules {
            code,
            covers: Some(&latin_and_cyrillic),
            names_itself: true,
        }
    }

    fn problems(code: &str, text: &str) -> Vec<String> {
        audit(EN, text, &rules(code))
            .into_iter()
            .map(|f| f.to_string())
            .collect()
    }

    fn one(code: &str, text: &str) -> String {
        let all = problems(code, text);
        assert_eq!(all.len(), 1, "{all:#?}");
        all.into_iter().next().unwrap()
    }

    #[test]
    fn a_good_partial_file_has_no_findings() {
        // Most messages are lacking: English stands in for them.
        assert_eq!(
            problems("pl", "language-name = Polski\nhello = Cześć, { $name }\n"),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_line_that_does_not_parse_is_named_with_its_line() {
        let found = one("pl", "language-name = Polski\nhello = Cześć, { $name\n");
        assert!(
            found.starts_with("line 2: this does not read as Fluent"),
            "{found}"
        );
        assert!(found.contains("Cześć"), "{found}");
    }

    #[test]
    fn the_file_must_name_its_language() {
        let found = one("pl", "hello = Cześć, { $name }\n");
        assert!(
            found.contains("language-name: the file does not name its language"),
            "{found}"
        );
        assert!(found.contains("language-name = Polski"), "{found}");
        // The texts of the "For development" part do not name a language.
        let dev = Rules {
            names_itself: false,
            ..rules("pl")
        };
        assert!(audit(EN, "hello = Cześć, { $name }\n", &dev).is_empty());
    }

    #[test]
    fn a_byte_order_mark_at_the_start_is_not_a_finding() {
        // The first line, the one the mark sits on, is read as it is without it.
        let with = "\u{feff}language-name = Polski\nhello = Cześć, { $name }\n";
        assert_eq!(problems("pl", with), Vec::<String>::new());
        // And the lines are still those of the file.
        let found = one("pl", "\u{feff}language-name = Polski\nhelo = Cześć\n");
        assert!(found.starts_with("line 2: helo: "), "{found}");
    }

    #[test]
    fn a_message_english_does_not_have_is_found() {
        let found = one("pl", "language-name = Polski\nhelo = Cześć\n");
        assert!(
            found.starts_with("line 2: helo: is not a message of English"),
            "{found}"
        );
    }

    #[test]
    fn a_message_written_twice_is_found() {
        let found = one(
            "pl",
            "language-name = Polski\nhello = A { $name }\nhello = B { $name }\n",
        );
        assert!(
            found.starts_with("line 3: hello: the message is written twice (lines 2 and 3)"),
            "{found}"
        );
    }

    #[test]
    fn placeholders_must_be_those_of_english() {
        let found = one("pl", "language-name = Polski\nhello = Cześć, { $imie }\n");
        assert!(found.starts_with("line 2: hello: "), "{found}");
        assert!(
            found.contains("English has the variable { $name } that this text lacks")
                && found
                    .contains("this text has the variable { $imie } that English does not have"),
            "{found}"
        );
        let none = one("pl", "language-name = Polski\nhello = Cześć\n");
        assert!(
            none.contains("English has the variable { $name } that this text lacks"),
            "{none}"
        );
    }

    #[test]
    fn terms_and_attributes_must_be_those_of_english() {
        let found = one("pl", "language-name = Polski\nbrand = Działa\n");
        assert!(
            found.contains("English has the reference -app that this text lacks"),
            "{found}"
        );
        let found = one(
            "pl",
            "language-name = Polski\ntip = Wskazówka\n    .podpowiedz = Tekst\n",
        );
        assert!(
            found.contains(".hint") && found.contains(".podpowiedz"),
            "{found}"
        );
    }

    #[test]
    fn a_polish_plural_needs_its_four_forms() {
        let two = "language-name = Polski\nfiles = { $n ->\n    [one] { $n } plik\n   *[other] { $n } plików\n}\n";
        let found = one("pl", two);
        assert!(
            found.starts_with(
                "line 2: files: the plural lacks [few] (as for 2) and [many] (as for 5)"
            ),
            "{found}"
        );
        assert!(
            found.contains("[one] (1), [few] (2), [many] (5)"),
            "{found}"
        );
        // The three forms Polish needs for whole numbers: nothing to say.
        let good = "language-name = Polski\nfiles = { $n ->\n    [one] { $n } plik\n    [few] { $n } pliki\n   *[many] { $n } plików\n}\n";
        assert_eq!(problems("pl", good), Vec::<String>::new());
        // The same two forms are right for English.
        assert_eq!(problems("en", two), Vec::<String>::new());
    }

    #[test]
    fn a_form_that_is_not_one_is_found() {
        let found = one(
            "en",
            "language-name = English\nfiles = { $n ->\n    [one] { $n } file\n   *[more] { $n } files\n}\n",
        );
        assert!(found.contains("[more] is not a plural form"), "{found}");
    }

    #[test]
    fn a_choice_between_words_is_not_a_plural() {
        let en = "kind = { $what ->\n    [video] A video\n   *[other] Something\n}\n";
        let pl = "kind = { $what ->\n    [video] Film\n   *[other] Coś\n}\n";
        let rules = Rules {
            names_itself: false,
            ..rules("pl")
        };
        // `[other]` alone is a form every language has.
        assert!(audit(en, pl, &rules).is_empty());
    }

    /// English with a choice between words, as `kind` and `files` are in the real file.
    const EN_CHOICES: &str = "language-name = English\n\
        saved = { $answer ->\n    [yes] Saved\n    [no] Not saved\n   *[other] Unknown\n}\n\
        files = { $n ->\n    [one] { $n } file\n   *[other] { $n } files\n}\n";

    fn choices(code: &str, text: &str) -> Vec<String> {
        audit(EN_CHOICES, text, &rules(code))
            .into_iter()
            .map(|f| f.to_string())
            .collect()
    }

    #[test]
    fn a_word_key_that_english_does_not_have_is_found() {
        // `[si]` for `[yes]` is never picked: the default would always show.
        let all = choices(
            "es",
            "language-name = Español\n\
             saved = { $answer ->\n    [si] Guardado\n    [no] No guardado\n   *[other] Desconocido\n}\n",
        );
        assert_eq!(all.len(), 1, "{all:#?}");
        assert!(
            all[0].starts_with("line 2: saved: the choice on { $answer } has the key [si]"),
            "{all:#?}"
        );
        assert!(all[0].contains("([yes], [no], [other])"), "{all:#?}");
        // A key with an accent is no Fluent identifier at all: the line is refused as such.
        let accent = choices(
            "es",
            "language-name = Español\nsaved = { $answer ->\n    [sí] Guardado\n   *[other] Desconocido\n}\n",
        );
        assert!(
            accent.iter().any(|f| f.contains("does not read as Fluent")),
            "{accent:#?}"
        );
        // The keys of English, with fewer of them, are fine.
        assert!(
            choices(
                "es",
                "language-name = Español\nsaved = { $answer ->\n    [yes] Guardado\n   *[other] Desconocido\n}\n"
            )
            .is_empty()
        );
    }

    #[test]
    fn a_plural_with_keys_that_are_not_forms_is_found() {
        // `[uno]` is no plural form, whatever the language calls it.
        let all = choices(
            "es",
            "language-name = Español\nfiles = { $n ->\n    [uno] { $n } archivo\n   *[other] { $n } archivos\n}\n",
        );
        assert_eq!(all.len(), 1, "{all:#?}");
        assert!(all[0].contains("[uno] is not a plural form"), "{all:#?}");
        assert!(
            all[0].contains("[zero], [one], [two], [few], [many], [other]"),
            "{all:#?}"
        );
    }

    #[test]
    fn a_plural_english_has_is_kept_with_the_languages_forms() {
        // Only the default: right for a language with one form, wrong for one with more.
        let only_other = "language-name = X\nfiles = { $n ->\n   *[other] { $n } plików\n}\n";
        let all = choices("pl", only_other);
        assert_eq!(all.len(), 1, "{all:#?}");
        assert!(
            all[0].contains(
                "the plural lacks [one] (as for 1), [few] (as for 2) and [many] (as for 5)"
            ),
            "{all:#?}"
        );
        assert!(choices("ja", only_other.replace("plików", "files").as_str()).is_empty());
        // The choice left out altogether.
        let left_out = "language-name = X\nfiles = { $n } plików\n";
        let all = choices("pl", left_out);
        assert_eq!(all.len(), 1, "{all:#?}");
        assert!(
            all[0].starts_with(
                "line 2: files: English picks the form by the number { $n } and this text does not"
            ) && all[0].contains("[one] (1), [few] (2), [many] (5)"),
            "{all:#?}"
        );
        assert!(
            choices("ja", left_out).is_empty(),
            "one form: no choice to make"
        );
    }

    #[test]
    fn a_plural_may_be_written_where_english_has_none() {
        let en = "language-name = English\nfiles = { $n } files\n";
        let pl = "language-name = Polski\nfiles = { $n ->\n    [one] { $n } plik\n   *[other] { $n } plików\n}\n";
        let all: Vec<String> = audit(en, pl, &rules("pl"))
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(all.len(), 1, "{all:#?}");
        assert!(
            all[0].contains("the plural lacks [few] (as for 2) and [many] (as for 5)"),
            "{all:#?}"
        );
    }

    #[test]
    fn a_character_the_font_lacks_is_found_with_its_code() {
        let found = one("ar", "language-name = العربية\n");
        assert!(
            found.contains("language-name: the headset's font has no glyph for 'ا' (U+0627)"),
            "{found}"
        );
        assert!(found.contains("Arabic"), "{found}");
    }

    #[test]
    fn a_translators_name_the_font_cannot_draw_is_found() {
        let text = "# Translators: Anna, 李雷\n\nlanguage-name = Polski\n";
        let found = one("pl", text);
        assert!(found.starts_with("line 1: the name \"李雷\""), "{found}");
    }

    #[test]
    fn a_text_that_cannot_be_made_is_found() {
        let all = problems(
            "pl",
            "language-name = Polski\nhello = Cześć { missing }, { $name }\n",
        );
        let found = all
            .iter()
            .find(|f| f.contains("this text cannot be shown"))
            .unwrap_or_else(|| panic!("{all:#?}"));
        assert!(found.starts_with("line 2: hello: "), "{found}");
        assert!(found.contains("missing"), "{found}");
    }

    #[test]
    fn a_long_dash_is_found_on_its_line() {
        let found = one(
            "pl",
            "language-name = Polski\nhello = Cześć \u{2014} { $name }\n",
        );
        assert!(
            found.starts_with("line 2: a long dash (U+2014 or U+2013)"),
            "{found}"
        );
        assert!(!problems("pl", "language-name = Polski\n# a \u{2013} b\n").is_empty());
    }

    #[test]
    fn message_lines_find_each_message() {
        let lines = message_lines("# c\na = 1\nb=2\n  x = no\nc-d =\n    text\n");
        assert_eq!(lines["a"], [2]);
        assert_eq!(lines["b"], [3]);
        assert_eq!(lines["c-d"], [5]);
        assert!(!lines.contains_key("x"));
    }
}
