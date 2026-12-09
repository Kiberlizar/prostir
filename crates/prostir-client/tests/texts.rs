//! The headset's texts: no code uses a long dash, and the texts name no desktop, store or
//! headset. That both languages have every message with the same placeholders
//! and that the code names exactly the messages there are is checked for all programs
//! together by `prostir-lang`'s `tests/files.rs`.

#![expect(
    clippy::disallowed_methods,
    reason = "a test reads the crate's own sources"
)]

use std::path::{Path, PathBuf};

const EN: &str = prostir_lang::ENGLISH;

/// The folders whose code the dash check reads, from the crate's own: every `.rs` file
/// below them, so a new file is checked without being added to a list.
const CODE: &[&str] = &["src", "tests", "examples"];

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("a folder of the crate") {
        let path = entry.expect("a directory entry").path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn no_long_dashes_anywhere() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    for dir in CODE {
        rust_files(&root.join(dir), &mut files);
    }
    files.sort();
    // The crate has well over a hundred: a walk that found none looked in the wrong place.
    assert!(files.len() > 100, "{} files of code", files.len());
    for path in files {
        let name = path.strip_prefix(root).expect("below the crate").display();
        let text = std::fs::read_to_string(&path).expect("a file of the crate");
        for (n, line) in text.lines().enumerate() {
            assert!(
                !line.contains('\u{2014}') && !line.contains('\u{2013}'),
                "{name}:{}: a long dash: {line}",
                n + 1
            );
        }
    }
}

/// The texts name no desktop of the PC, no store, no headset: what the PC and the store
/// are called comes from them.
#[test]
fn the_texts_name_no_desktop_store_or_headset() {
    const NAMES: &[&str] = &[
        "kde",
        "plasma",
        "kwin",
        "kscreen",
        "hyprland",
        "gnome",
        "mutter",
        "sway",
        "pipewire",
        "pulseaudio",
        "meta",
        "oculus",
        "quest",
        "horizon",
        "pico",
        "vive",
        "htc",
    ];
    // The two languages the authors of the headset's code write. Another language is a
    // translation of these, and its own words (`meta`, `pico` and `vive` are common
    // ones) are not a name of a maker.
    let uk = prostir_lang::builtin("uk").expect("Ukrainian is built in");
    for (name, file) in [("en.ftl", EN), ("uk.ftl", uk)] {
        // The headset's messages are the last part of the shared file.
        let first = file
            .lines()
            .position(|l| l.starts_with("### Headset app"))
            .expect("the headset's part of the file");
        for (n, line) in file.lines().enumerate().skip(first) {
            let words: Vec<String> = line
                .split(|c: char| !c.is_alphanumeric())
                .map(str::to_lowercase)
                .collect();
            for word in NAMES {
                assert!(
                    !words.iter().any(|w| w == word),
                    "{name}:{}: names {word}: {line}",
                    n + 1
                );
            }
        }
    }
}
