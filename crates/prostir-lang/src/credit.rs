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

use unicode_segmentation::UnicodeSegmentation as _;

/// The longest a name may be, in letters as a person counts them (a letter with its
/// accents is one); a longer one is not a name and is left out.
pub const NAME_MAX: usize = 60;

/// The most characters one letter of a name may have (the letter and its marks): a pile
/// of combining marks on a letter is one letter to a person and a smear to everything
/// that draws it.
const LETTER_CHARS_MAX: usize = 6;

/// How many names are shown: more would not fit anywhere they are shown.
pub const NAMES_MAX: usize = 12;

/// Whether `c` is a character that draws nothing and changes how what is around it is
/// drawn or read: a control character, a direction mark or override (`U+202A` to `U+202E`,
/// `U+2066` to `U+2069`, `U+200E`, `U+200F`, `U+061C`), a zero-width character
/// (`U+200B` to `U+200D`, `U+2060` to `U+2064`, `U+FEFF`) or a line or paragraph separator.
/// None belongs in a name, and a direction override would turn the line around it.
fn is_invisible(c: char) -> bool {
    c.is_control()
        || matches!(c,
            '\u{ad}' | '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
}

/// The translators named in the comment at the top of `text`, a language file: the lines
/// `# Translators: Name, Name` (also `;` between names) before the first message. A
/// name too long to be one, or with a control or an invisible character in it, is left out.
pub fn translators(text: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for line in crate::strip_bom(text).lines() {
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
                && name.graphemes(true).count() <= NAME_MAX
                && name
                    .graphemes(true)
                    .all(|letter| letter.chars().count() <= LETTER_CHARS_MAX)
                && !name.chars().any(is_invisible);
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

    #[test]
    fn a_status_line_is_no_credit() {
        let text = "# Translation status: machine translation, not read yet\n\
                    # Translators: Anna\nlanguage-name = Polski\n";
        assert_eq!(translators(text), ["Anna"]);
        assert!(translators("# Translation status: machine translation\n").is_empty());
    }

    #[test]
    fn a_byte_order_mark_does_not_hide_the_line() {
        let text = "\u{feff}# Translators: Anna, Jan\nlanguage-name = Polski\n";
        assert_eq!(translators(text), ["Anna", "Jan"]);
    }

    #[test]
    fn invisible_characters_make_a_name_no_name() {
        // A direction override, a zero-width space, a mark and a separator hide in a name.
        for bad in [
            "An\u{202e}na",
            "An\u{200b}na",
            "An\u{2066}na",
            "An\u{200f}na",
            "\u{feff}Anna",
            "An\u{2028}na",
            "An\u{ad}na",
        ] {
            let text = format!("# Translators: {bad}, Jan\n");
            assert_eq!(translators(&text), ["Jan"], "{bad:?}");
        }
    }

    #[test]
    fn a_name_is_counted_in_letters_and_a_pile_of_marks_is_no_name() {
        // 60 letters, each with an accent as a mark of its own: sixty letters to a person.
        let accented = "e\u{301}".repeat(NAME_MAX);
        let text = format!("# Translators: {accented}\n");
        assert_eq!(translators(&text), [accented]);
        // One letter under fifty marks is no name.
        let piled = format!("a{}", "\u{301}".repeat(50));
        assert!(translators(&format!("# Translators: {piled}, Jan\n")) == ["Jan"]);
        // Sixty-one letters are too many, however they are written.
        let long = "e\u{301}".repeat(NAME_MAX + 1);
        assert!(translators(&format!("# Translators: {long}\n")).is_empty());
    }
}
