//! The credit of a translation: who wrote it, said in the file itself.
//!
//! A language file names its translators in a comment at the top, which a translator
//! writes without any tool and which stays with the file when it is copied:
//!
//! ```text
//! # Translators: Anna Kowalska, Jan Nowak
//! ```
//!
//! The programs read the line to show the names (the headset's Help page, the settings
//! window beside the choice of language).

/// The longest a name may be, in characters; a longer one is not a name and is left out.
pub const NAME_MAX: usize = 60;

/// How many names are shown: more would not fit anywhere they are shown.
pub const NAMES_MAX: usize = 12;

/// The translators named in the comment at the top of `text`, a language file: the lines
/// `# Translators: Name, Name` (also `;` between names) before the first message. A
/// name too long to be one, or with a control character in it, is left out.
pub fn translators(text: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        let Some(comment) = line.strip_prefix('#') else {
            if line.is_empty() {
                continue;
            }
            // The first message ends the comment at the top.
            break;
        };
        let comment = comment.trim_start_matches('#').trim();
        let Some((tag, list)) = comment.split_once(':') else {
            continue;
        };
        if !tag.trim().eq_ignore_ascii_case("translators")
            && !tag.trim().eq_ignore_ascii_case("translator")
        {
            continue;
        }
        for name in list.split([',', ';']) {
            let name = name.trim();
            let fit = !name.is_empty()
                && name.chars().count() <= NAME_MAX
                && !name.chars().any(char::is_control);
            if fit && !names.iter().any(|n| n == name) {
                names.push(name.to_owned());
            }
        }
    }
    names.truncate(NAMES_MAX);
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_come_from_the_comment_at_the_top() {
        let text = "# Polish texts of Prostir.\n# Translators: Anna Kowalska, Jan Nowak; Ewa\n\n\
                    language-name = Polski\n# Translators: Not Me\n";
        assert_eq!(translators(text), ["Anna Kowalska", "Jan Nowak", "Ewa"]);
    }

    #[test]
    fn a_file_without_the_line_names_nobody() {
        assert!(translators("# Texts.\n\nlanguage-name = Polski\n").is_empty());
        assert!(translators("").is_empty());
    }

    #[test]
    fn the_line_may_be_written_in_several_ways_and_lines() {
        let text = "#  translator :  Anna \n### Translators: Anna, Jan\nlanguage-name = Polski\n";
        assert_eq!(translators(text), ["Anna", "Jan"]);
    }

    #[test]
    fn what_is_no_name_is_left_out() {
        let long = "x".repeat(NAME_MAX + 1);
        let text = format!("# Translators: Anna, {long}, Jan\u{7}, ,Ewa\nlanguage-name = P\n");
        assert_eq!(translators(&text), ["Anna", "Ewa"]);
        let many: Vec<String> = (0..30).map(|n| format!("N{n}")).collect();
        let text = format!("# Translators: {}\n", many.join(", "));
        assert_eq!(translators(&text).len(), NAMES_MAX);
    }
}
