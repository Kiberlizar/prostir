//! What a language code may be: the name of a file in `lang/` without `.ftl`.
//!
//! The build script (`build.rs`) includes this file to refuse a file that is not named
//! after a language, and the tests use it on the files there are, so that both say the
//! same thing. It depends on nothing of the crate.

use unic_langid::LanguageIdentifier;

/// The longest language code the headset keeps (`ca-ES-valencia`).
pub const CODE_MAX: usize = 15;

/// Why `code` cannot name a language, in words for whoever named the file; none if it
/// can. A code is a language identifier as the programs read it: a language of two or
/// three letters, then, when needed, a script (`Latn`), a region (`BR`) and a variant, each
/// after a hyphen, written in the usual case (`uk`, `pt-BR`, `sr-Latn`).
pub fn problem(code: &str) -> Option<String> {
    if code.len() > CODE_MAX {
        return Some(format!(
            "the language code is too long (at most {CODE_MAX} letters, digits and hyphens)"
        ));
    }
    if !code.starts_with(|c: char| c.is_ascii_alphabetic()) {
        return Some("a language code starts with a letter".to_owned());
    }
    if !code.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        return Some(
            "a language code has letters, digits and hyphens only (pt-BR, not pt_BR)".to_owned(),
        );
    }
    match code.parse::<LanguageIdentifier>() {
        Err(_) => Some(format!(
            "`{code}` is not a language code: a language of two or three letters, then a script \
             (four letters), a region (two letters or three digits) or a variant (five to eight \
             letters or digits), each after a hyphen, as in uk, pt-BR, sr-Latn"
        )),
        Ok(id) => {
            let canonical = id.to_string();
            (canonical != code).then(|| {
                format!(
                    "write the code as `{canonical}` (the language in lower case, a script with a \
                     capital first letter, a region in capitals)"
                )
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::problem;

    #[test]
    fn real_codes_pass() {
        for code in [
            "en",
            "uk",
            "pl",
            "pt-BR",
            "sr-Latn",
            "zh-Hant-TW",
            "ca-ES-valencia",
        ] {
            assert_eq!(problem(code), None, "{code}");
        }
    }

    #[test]
    fn a_name_that_is_not_a_code_is_refused_and_says_why() {
        let why = |code: &str| problem(code).unwrap_or_else(|| panic!("{code} passed"));
        assert!(
            why("uk-old").contains("`uk-old` is not a language code"),
            "{}",
            why("uk-old")
        );
        assert!(why("uk_UA").contains("pt-BR, not pt_BR"));
        assert!(why("pt-br").contains("write the code as `pt-BR`"));
        assert!(why("PL").contains("write the code as `pl`"));
        assert!(why("1uk").contains("starts with a letter"));
        assert!(why("ca-ES-valenciaaaa").contains("too long"));
        assert!(why("backup copy").contains("letters, digits and hyphens"));
    }
}
