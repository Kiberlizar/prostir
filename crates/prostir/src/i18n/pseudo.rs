//! A longer pseudo-language for the tests of the PC app's texts: every text two fifths
//! longer than English, its letters with accents, the placeholders as they are. A text
//! that fits in it has room for a language that needs more words (the headset app's
//! menu is checked the same way, with half again).

use prostir_lang::{Catalog, NAME_ID};

use super::Texts;

/// The code of the pseudo-language.
pub const CODE: &str = "qps";

/// `english` (an `.ftl` text) in the pseudo-language.
pub fn pseudo(english: &str) -> String {
    let mut out = String::with_capacity(english.len() * 2);
    for line in english.lines() {
        let trimmed = line.trim_start();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            out.push_str(line);
        } else if line.starts_with(NAME_ID) {
            out.push_str("language-name = Pseudo");
        } else if let Some((head, text)) = split_text(line) {
            out.push_str(head);
            out.push_str(&longer(text));
        } else {
            out.push_str(line);
        }
        out.push('\n');
    }
    out
}

/// The texts of the PC app in the pseudo-language, shown from the start.
pub fn texts() -> Texts {
    let qps: &'static str =
        Box::leak(pseudo(prostir_lang::BUILTIN[0].1).into_boxed_str());
    let texts = Texts::new(Catalog::with_dirs(
        &[prostir_lang::BUILTIN[0], (CODE, qps)],
        Vec::new(),
    ));
    texts.use_language(CODE);
    texts
}

/// A line's text after `id = ` or a variant's `[key] `; none for a line that only
/// opens or closes a selector.
fn split_text(line: &str) -> Option<(&str, &str)> {
    let at = if line.starts_with(|c: char| c.is_ascii_lowercase()) {
        line.find(" = ")? + 3
    } else if let Some(open) = line
        .find('[')
        .filter(|_| line.trim_start().starts_with(['[', '*']))
    {
        open + line[open..].find(']')? + 2
    } else {
        0
    };
    let text = line.get(at..)?;
    let bare = text.trim();
    if bare.is_empty() || bare == "}" || bare.ends_with("->") {
        return None;
    }
    Some((&line[..at], text))
}

/// `text` with accents on its letters and two fifths of its own length added, outside
/// the `{ ... }` placeholders.
fn longer(text: &str) -> String {
    let accent = |c: char| match c {
        'a' => 'á',
        'e' => 'é',
        'i' => 'í',
        'o' => 'ó',
        'u' => 'ú',
        'y' => 'ý',
        'n' => 'ñ',
        'c' => 'ç',
        's' => 'š',
        'z' => 'ž',
        'A' => 'Á',
        'E' => 'É',
        'I' => 'Í',
        'O' => 'Ó',
        'U' => 'Ú',
        'S' => 'Š',
        c => c,
    };
    let mut plain = String::new();
    let mut out = String::new();
    let mut depth = 0;
    for c in text.chars() {
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            _ => {}
        }
        if depth == 0 && c != '}' {
            let c = accent(c);
            out.push(c);
            plain.push(c);
        } else {
            out.push(c);
        }
    }
    // Two fifths as many characters again, from its own letters, in words of five (a file
    // trims a text's end, so it never ends in a space).
    let extra = (plain.chars().count() * 2).div_ceil(5);
    let mut letters = plain.chars().filter(|c| c.is_alphanumeric()).cycle();
    for i in 0..extra {
        let c = if i % 6 == 5 {
            Some(' ')
        } else {
            letters.next()
        };
        out.push(if i == 0 { ' ' } else { c.unwrap_or('x') });
    }
    if out.ends_with(' ') {
        out.push(letters.next().unwrap_or('x'));
    }
    out
}
