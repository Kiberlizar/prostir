//! The PC app's code holds no text for a person: what a notice, the tray, a reply to
//! `ctl` or a terminal says is a message of `lang/*.ftl` (see `src/i18n.rs`), so every
//! language has it and none has it in pieces. This reads the code for a text given to
//! those places as a string, not as `t("pc-...")`.
//!
//! The few that stay (a name of a program, an error for programs and not for people) are
//! lines of `texts-allow.txt`, each with its reason, so a new one shows in review. A line
//! nothing needs any more fails too, so the list stays the true one.
//!
//! What counts as a text is a string with a word of three letters or more in it once
//! the placeholders (`{...}`) and the names of the program's own parts are taken out.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// The calls whose text goes to a person or is the answer to a command: the notices, a
/// reply to a request, what a terminal prints.
const CALLS: &[&str] = &[
    "notify(",
    "notify_and_wait(",
    "notice(",
    "CtlReply::failed(",
    "Failure::new(",
    "unsupported(",
    "eprintln!(",
    "label:",
];

/// The calls that make an error. Elsewhere an error is for the log or for a program and
/// stays in English, but the errors of the Windows part, while it is not there yet,
/// reach a person (`prostir serve` ends with one, the headset hears why its sound did
/// not start), so there they are read for a text as the calls above are.
const WINDOWS_CALLS: &[&str] = &["bail!(", "anyhow!(", "ensure!("];

/// The calls to read in the file `rel`, its path below the crate with `/` between the
/// folders.
fn calls(rel: &str) -> Vec<&'static str> {
    let mut calls = CALLS.to_vec();
    if rel.starts_with("src/platform/windows/") {
        calls.extend(WINDOWS_CALLS);
    }
    calls
}

/// Words that are no text: the program's own parts, which are named so in every language.
const NAMES: &[&str] = &["prostir", "window", "ctl", "mcp"];

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("a folder of the crate") {
        let path = entry.expect("a directory entry").path();
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        // Tests and what only a person developing the program runs.
        if path.is_dir() {
            if !matches!(name, "tests" | "fake") {
                rust_files(&path, out);
            }
        } else if path.extension().is_some_and(|e| e == "rs")
            && !matches!(name, "tests.rs" | "live.rs")
        {
            out.push(path);
        }
    }
}

/// `source` without its test module (the code from `#[cfg(test)]` before a `mod`, to the end).
fn without_tests(source: &str) -> &str {
    let mut from = 0;
    while let Some(at) = source[from..].find("#[cfg(test)]") {
        let start = from + at;
        // Past the attributes that follow, to the item.
        let mut item = source[start + "#[cfg(test)]".len()..].trim_start();
        while item.starts_with("#[") {
            item = item[item.find('\n').unwrap_or(item.len())..].trim_start();
        }
        if ["mod ", "pub mod ", "pub(crate) mod "]
            .iter()
            .any(|m| item.starts_with(m))
        {
            return &source[..start];
        }
        from = start + 1;
    }
    source
}

/// What a scan of a source found: the string literals, with where they stand.
#[derive(Debug, PartialEq)]
enum Token {
    Open,
    Close,
    /// A string literal's text, between its quotes.
    Text(String),
    /// A word, a number or a sign, as it stands.
    Other(String),
}

fn tokens(source: &str) -> Vec<(usize, Token)> {
    let chars: Vec<(usize, char)> = source.char_indices().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let (at, c) = chars[i];
        let next = chars.get(i + 1).map(|(_, c)| *c);
        match c {
            '/' if next == Some('/') => {
                while i < chars.len() && chars[i].1 != '\n' {
                    i += 1;
                }
            }
            '/' if next == Some('*') => {
                let mut depth = 0;
                while i < chars.len() {
                    if chars[i].1 == '/' && chars.get(i + 1).map(|(_, c)| *c) == Some('*') {
                        depth += 1;
                        i += 1;
                    } else if chars[i].1 == '*' && chars.get(i + 1).map(|(_, c)| *c) == Some('/') {
                        depth -= 1;
                        i += 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    i += 1;
                }
                i += 1;
            }
            '"' => {
                let mut text = String::new();
                i += 1;
                while i < chars.len() && chars[i].1 != '"' {
                    if chars[i].1 == '\\' {
                        // A backslash at the end of a line takes the line break and the
                        // indentation with it; any other escape counts as the letter.
                        i += 1;
                        if chars.get(i).map(|(_, c)| *c) == Some('\n') {
                            while chars.get(i).is_some_and(|(_, c)| c.is_whitespace()) {
                                i += 1;
                            }
                            continue;
                        }
                    }
                    text.push(chars[i].1);
                    i += 1;
                }
                out.push((at, Token::Text(text)));
                i += 1;
            }
            'r' if matches!(next, Some('"' | '#'))
                && !(i > 0 && (chars[i - 1].1.is_alphanumeric() || chars[i - 1].1 == '_')) =>
            {
                // A raw string: its quotes and hashes close it.
                let mut j = i + 1;
                let mut hashes = 0;
                while chars.get(j).is_some_and(|(_, c)| *c == '#') {
                    hashes += 1;
                    j += 1;
                }
                if chars.get(j).map(|(_, c)| *c) == Some('"') {
                    j += 1;
                    let mut text = String::new();
                    while j < chars.len() {
                        let closes = chars[j].1 == '"'
                            && (1..=hashes).all(|k| chars.get(j + k).map(|(_, c)| *c) == Some('#'));
                        if closes {
                            break;
                        }
                        text.push(chars[j].1);
                        j += 1;
                    }
                    out.push((at, Token::Text(text)));
                    i = j + 1 + hashes;
                } else {
                    out.push((at, Token::Other("r".into())));
                    i += 1;
                }
            }
            '\'' => {
                // A character, or a lifetime (which has no closing quote).
                let literal = matches!(
                    (next, chars.get(i + 2).map(|(_, c)| *c)),
                    (Some('\\'), _) | (Some(_), Some('\''))
                );
                if literal {
                    i += 1;
                    while i < chars.len() && chars[i].1 != '\'' {
                        i += if chars[i].1 == '\\' { 2 } else { 1 };
                    }
                }
                i += 1;
            }
            '(' => {
                out.push((at, Token::Open));
                i += 1;
            }
            ')' => {
                out.push((at, Token::Close));
                i += 1;
            }
            c if c.is_whitespace() => i += 1,
            c if c.is_alphanumeric() || c == '_' || c == ':' || c == '!' => {
                let mut word = String::new();
                while i < chars.len()
                    && (chars[i].1.is_alphanumeric() || matches!(chars[i].1, '_' | ':' | '!'))
                {
                    word.push(chars[i].1);
                    i += 1;
                }
                out.push((at, Token::Other(word)));
            }
            c => {
                out.push((at, Token::Other(c.to_string())));
                i += 1;
            }
        }
    }
    out
}

/// The strings given to the call that starts at token `start` (the one just before its
/// `(`): those that stand among its arguments, and the format of a `format!` among them.
fn given(tokens: &[(usize, Token)], start: usize) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    let mut depth = 1;
    // The depths of the `format!(` calls whose format is still to come.
    let mut formats: Vec<usize> = Vec::new();
    let mut i = start + 1;
    while i < tokens.len() {
        match &tokens[i].1 {
            Token::Open => {
                depth += 1;
                if matches!(&tokens[i - 1].1, Token::Other(w) if w == "format!") {
                    formats.push(depth);
                }
            }
            Token::Close => {
                formats.retain(|d| *d != depth);
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            Token::Text(text) => {
                if depth == 1 {
                    found.push((tokens[i].0, text.clone()));
                } else if formats.last() == Some(&depth) {
                    found.push((tokens[i].0, text.clone()));
                    formats.pop();
                }
            }
            Token::Other(_) => {}
        }
        i += 1;
    }
    found
}

/// The strings after a `label:` field, as far as the comma.
fn label(tokens: &[(usize, Token)], start: usize) -> Vec<(usize, String)> {
    match tokens.get(start + 1) {
        Some((at, Token::Text(text))) => vec![(*at, text.clone())],
        _ => Vec::new(),
    }
}

/// Whether `text` has a word of a language in it.
fn is_text(text: &str) -> bool {
    let mut plain = String::new();
    let mut depth = 0;
    for c in text.chars() {
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            _ if depth == 0 => plain.push(c),
            _ => {}
        }
    }
    plain
        .split(|c: char| !c.is_alphabetic())
        .filter(|w| w.chars().count() >= 3)
        .any(|w| !NAMES.contains(&w.to_lowercase().as_str()))
}

fn allowed(root: &Path) -> Vec<(String, String)> {
    let text = std::fs::read_to_string(root.join("texts-allow.txt")).expect("texts-allow.txt");
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = line.splitn(3, " | ").collect();
        let [path, literal, why] = parts[..] else {
            panic!("texts-allow.txt:{}: not `<path> | <text> | <why>`", n + 1);
        };
        assert!(
            !why.trim().is_empty(),
            "texts-allow.txt:{}: no reason",
            n + 1
        );
        out.push((path.trim().to_owned(), literal.to_owned()));
    }
    out
}

#[test]
fn no_text_for_a_person_is_written_in_the_code() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let allowed = allowed(root);
    let mut files = Vec::new();
    rust_files(&root.join("src"), &mut files);
    files.sort();
    // The program has well over a hundred files of code: a walk that found none looked in
    // the wrong place.
    assert!(files.len() > 100, "{} files of code", files.len());
    let mut used = BTreeSet::new();
    let mut found = Vec::new();
    let mut windows_files = 0;
    for path in files {
        let rel = path
            .strip_prefix(root)
            .expect("below the crate")
            .to_string_lossy()
            .replace('\\', "/");
        let source = std::fs::read_to_string(&path).expect("a file of the crate");
        let source = without_tests(&source);
        let tokens = tokens(source);
        let calls = calls(&rel);
        windows_files += usize::from(rel.starts_with("src/platform/windows/"));
        for (i, (at, token)) in tokens.iter().enumerate() {
            let Token::Other(word) = token else {
                continue;
            };
            // `notify(` is the word `notify` and the token `(`; `label:` is one word.
            let opens = matches!(tokens.get(i + 1), Some((_, Token::Open)));
            let strings = match calls.iter().find(|c| {
                let name = c.trim_end_matches('(');
                (word == name || word.ends_with(&format!("::{name}"))) && c.ends_with('(') == opens
            }) {
                Some(c) if c.ends_with('(') => given(&tokens, i + 1),
                Some(_) => label(&tokens, i),
                None => continue,
            };
            // A function's own signature (`fn notify(title: &str)`) holds no text.
            if i > 0 && matches!(&tokens[i - 1].1, Token::Other(w) if w == "fn") {
                continue;
            }
            for (_, text) in strings.into_iter().filter(|(_, t)| is_text(t)) {
                let line = source[..*at].matches('\n').count() + 1;
                match allowed.iter().position(|(p, l)| *p == rel && *l == text) {
                    Some(n) => {
                        used.insert(n);
                    }
                    None => found.push(format!("{rel}:{line}: {word} {text:?}")),
                }
            }
        }
    }
    // The Windows part is a handful of files: a walk that found fewer looked in the wrong
    // place, and its errors would go unread.
    assert!(
        windows_files >= 5,
        "{windows_files} files of the Windows part"
    );
    assert!(
        found.is_empty(),
        "text written in the code (a message of lang/*.ftl, or a line with the reason in \
         texts-allow.txt):\n{}",
        found.join("\n")
    );
    let stale: Vec<String> = allowed
        .iter()
        .enumerate()
        .filter(|(n, _)| !used.contains(n))
        .map(|(_, (p, l))| format!("{p}: {l:?}"))
        .collect();
    assert!(
        stale.is_empty(),
        "lines of texts-allow.txt that nothing needs:\n{}",
        stale.join("\n")
    );
}

/// The reader finds what it should: a text in a notice, a reply, a label and a
/// format, and leaves a message id, a placeholder, a program's name and a test alone.
#[test]
fn the_scan_finds_a_text_and_only_a_text() {
    let find = |source: &str| -> Vec<String> {
        let source = without_tests(source);
        let tokens = tokens(source);
        let mut out = Vec::new();
        for (i, (_, token)) in tokens.iter().enumerate() {
            if let Token::Other(w) = token {
                let strings = match w.as_str() {
                    "notify" | "bail!" | "anyhow!" | "ensure!" => given(&tokens, i + 1),
                    "label:" => label(&tokens, i),
                    _ => continue,
                };
                out.extend(strings.into_iter().map(|(_, t)| t).filter(|t| is_text(t)));
            }
        }
        out
    };
    assert_eq!(find(r#"notify("A title", &body);"#), ["A title"]);
    assert_eq!(
        find(r#"notify(t("pc-id"), &f("pc-id", &[]));"#),
        Vec::<String>::new()
    );
    assert_eq!(
        find(r#"notify("Prostir", &format!("Port {} is taken", port));"#),
        ["Port {} is taken"]
    );
    assert_eq!(
        find(r#"notify("Prostir", &format!("{}: {why}", t("pc-id")));"#).len(),
        0
    );
    assert_eq!(find(r#"x { label: "Quit".into(), enabled }"#), ["Quit"]);
    assert_eq!(find(r#"x { label: t("pc-tray-quit").into() }"#).len(), 0);
    // A quote in a character, a comment and a test module are not strings.
    assert_eq!(find("notify(a, '\"'); // notify(\"x y z\")").len(), 0);
    assert_eq!(
        find("fn a() {}\n#[cfg(test)]\nmod tests {\n    fn t() { notify(\"Some words\"); }\n}\n")
            .len(),
        0
    );
    // A string that goes on over lines is one text.
    assert_eq!(find("notify(\"Some \\\n    words\", b)"), ["Some words"]);
    // The errors of the Windows part: a text in one is found, a message id is not.
    assert_eq!(find(r#"bail!("Not there yet")"#), ["Not there yet"]);
    assert_eq!(
        find(r#"return Err(anyhow!("Not there yet"))"#),
        ["Not there yet"]
    );
    assert_eq!(find(r#"ensure!(ok, "Not there yet")"#), ["Not there yet"]);
    assert_eq!(
        find(r#"bail!("{}", t("pc-windows-not-there-yet"))"#).len(),
        0
    );
}

/// Errors are read for texts in the Windows part only: elsewhere they are for the log.
#[test]
fn only_the_windows_part_has_its_errors_read() {
    for call in WINDOWS_CALLS {
        assert!(calls("src/platform/windows/system.rs").contains(call));
        assert!(!calls("src/platform/lock.rs").contains(call));
    }
    assert!(calls("src/platform/windows/system.rs").contains(&"notify("));
    assert!(calls("src/platform/lock.rs").contains(&"notify("));
}
