//! The golden test: what the menu draws and answers, kept as hashes in a file beside
//! the tests (`hashes.txt`, and `hashes-preview.txt` for the preview build, whose
//! pages are more). It stands guard over changes that must not change the menu's
//! look or behaviour (moving code between files, naming colours): they leave the
//! file as it is. A change of the look on purpose writes it anew:
//!
//! ```text
//! PROSTIR_BLESS=1 cargo test -p prostir-client --lib golden
//! PROSTIR_BLESS=1 cargo test -p prostir-client --lib --features preview golden
//! ```
//!
//! The hashes depend on tiny-skia, fontdue and the processor's float arithmetic
//! (CI is x86_64, so is the file).

use super::*;

mod groups;
mod states;

use groups::{golden_images, golden_pages, golden_pointing, golden_wrist};

/// A 64-bit hash that is the same on every run and every Rust (the standard hasher
/// promises neither), in which every byte counts.
struct Hash(u64);

impl Hash {
    fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }

    fn word(&mut self, w: u64) {
        self.0 = (self.0 ^ w).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        self.0 ^= self.0 >> 29;
    }

    fn bytes(&mut self, bytes: &[u8]) {
        let (words, rest) = bytes.as_chunks::<8>();
        for w in words {
            self.word(u64::from_le_bytes(*w));
        }
        let mut last = [0u8; 8];
        last[..rest.len()].copy_from_slice(rest);
        self.word(u64::from_le_bytes(last));
        self.word(bytes.len() as u64);
    }

    /// What `value` says of itself with `{:?}`.
    fn debug(&mut self, value: &impl std::fmt::Debug) {
        self.bytes(format!("{value:?}").as_bytes());
    }

    fn done(&self) -> String {
        format!("{:016x}", self.0)
    }
}

/// The hash of a picture's bytes.
fn pixels_hash(bytes: &[u8]) -> String {
    let mut h = Hash::new();
    h.bytes(bytes);
    h.done()
}

/// The hash of what `value` says of itself with `{:?}`.
fn debug_hash(value: &impl std::fmt::Debug) -> String {
    let mut h = Hash::new();
    h.debug(value);
    h.done()
}

/// The hash of `area` of a picture `width` pixels wide (the whole of it for `None`).
fn part_hash(pixels: &[u8], width: u32, area: Option<Area>) -> String {
    let Some(a) = area else {
        return pixels_hash(pixels);
    };
    let mut h = Hash::new();
    h.debug(&a);
    let row = width as usize * 4;
    for y in a.y as usize..(a.y + a.h) as usize {
        let at = y * row + a.x as usize * 4;
        h.bytes(&pixels[at..at + a.w as usize * 4]);
    }
    h.done()
}

/// What a group of the golden test saw: a line for each picture or page.
#[derive(Default)]
struct Seen(Vec<(String, String)>);

impl Seen {
    fn add(&mut self, name: &str, what: String) {
        assert!(!name.contains(' '), "{name:?} has a space");
        self.0.push((name.to_owned(), what));
    }
}

/// The file of hashes: the preview build has pages more, so a file of its own.
fn golden_file() -> std::path::PathBuf {
    let name = if cfg!(feature = "preview") {
        "hashes-preview.txt"
    } else {
        "hashes.txt"
    };
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/ui/tests/golden")
        .join(name)
}

/// `seen` against the file (or, with `PROSTIR_BLESS=1`, written to it).
#[expect(
    clippy::disallowed_methods,
    reason = "a test reads and writes its file of hashes"
)]
fn check_golden(seen: &[(String, String)]) {
    use std::fmt::Write as _;
    let path = golden_file();
    if std::env::var_os("PROSTIR_BLESS").is_some_and(|v| v != "0" && !v.is_empty()) {
        let command = if cfg!(feature = "preview") {
            "PROSTIR_BLESS=1 cargo test -p prostir-client --features preview --lib golden"
        } else {
            "PROSTIR_BLESS=1 cargo test -p prostir-client --lib golden"
        };
        let mut text = format!(
            "# What the menu draws and answers, as hashes (see mod.rs in this folder).\n\
             # Written by `{command}`.\n"
        );
        for (name, what) in seen {
            writeln!(text, "{name} {what}").expect("a string");
        }
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("the folder");
        std::fs::write(&path, text).expect("the file of hashes");
        return;
    }
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{}: {e} (PROSTIR_BLESS=1 writes it)", path.display()));
    let kept: std::collections::BTreeMap<&str, &str> = text
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
        .map(|l| l.split_once(' ').expect("a name and its hashes"))
        .collect();
    let mut problems = Vec::new();
    for (name, what) in seen {
        match kept.get(name.as_str()) {
            Some(was) if was == what => {}
            Some(was) => problems.push(format!("{name}: was {was}, now {what}")),
            None => problems.push(format!("{name}: new")),
        }
    }
    let now: std::collections::BTreeSet<&str> = seen.iter().map(|(n, _)| n.as_str()).collect();
    for name in kept.keys().filter(|n| !now.contains(**n)) {
        problems.push(format!("{name}: gone"));
    }
    let more = problems.len().saturating_sub(30);
    problems.truncate(30);
    assert!(
        problems.is_empty(),
        "the menu is not as it was drawn ({} more not shown); if it changed on purpose, \
         PROSTIR_BLESS=1 writes the file again:\n{}",
        more,
        problems.join("\n")
    );
}

/// Every kind of thing the golden states draw: the kinds of buttons, the kinds of
/// notes, the kinds of shapes, and what is drawn pointed at. A page that stopped showing one of them would
/// leave its drawing unwatched.
fn assert_golden_covers(styles: &std::collections::BTreeSet<String>) {
    let wanted = [
        "Normal",
        "Selected",
        "TabOn",
        "TabOff",
        "Danger",
        "Armed",
        "Disabled",
        "Panel",
        "Box",
        "Dot",
        "Text",
        "note Done",
        "note Waiting",
        "note Failed",
        "note Info",
        "hover Normal",
        "hover TabOff",
        "hover Danger",
        "hover Wedge",
        "hover Note",
        "hover Tip",
    ];
    for w in wanted {
        assert!(styles.contains(w), "no state of the golden test draws {w}");
    }
}

#[test]
fn golden_pictures_of_the_menu() {
    // Three parts at once, each with the panels of its own; the lines in the same order
    // always.
    let (pages, wrist_and_images, pointing) = std::thread::scope(|scope| {
        let pages = scope.spawn(|| {
            let mut seen = Seen::default();
            let kinds = golden_pages(&mut seen);
            (seen, kinds)
        });
        let wrist_and_images = scope.spawn(|| {
            let mut seen = Seen::default();
            let kinds = golden_wrist(&mut seen);
            golden_images(&mut seen);
            (seen, kinds)
        });
        let mut seen = Seen::default();
        let kinds = golden_pointing(&mut seen);
        (
            pages.join().expect("the pages"),
            wrist_and_images
                .join()
                .expect("the wrist menu and the images"),
            (seen, kinds),
        )
    });
    let (mut all, mut kinds) = pages;
    let (pointing, pointed) = pointing;
    kinds.extend(pointed);
    kinds.extend(wrist_and_images.1);
    assert_golden_covers(&kinds);
    all.0.extend(wrist_and_images.0.0);
    all.0.extend(pointing.0);
    check_golden(&all.0);
}
