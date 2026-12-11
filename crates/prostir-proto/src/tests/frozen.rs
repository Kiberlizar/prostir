//! The frozen bytes, each kept as its SHA-256 in `frozen.txt` beside this file: every
//! sample of a saved file (`crates/<crate>/tests/samples/`), the file of ML-KEM
//! vectors, the vectors PROTOCOL.md shows, and the vectors the tests pin in code. The
//! test that uses a vector checks that the code still makes it; this one checks that
//! the vector itself is the same, so a change of the code and its vector together
//! fails too. A sample added without its line fails, and so does a line whose sample
//! or vector is gone. Samples are found by their folder; a new vector in code is a
//! constant named in `in_code`, and a new one in PROTOCOL.md a line of `IN_PROTOCOL`.
//! Of the samples a reader must refuse (`invalid.txt`, see `invalid.rs`) only what the
//! protocol fixes is kept: each one's reader, bytes and result without its texts. The
//! rule each quotes and the texts of errors are editorial, checked by its own test.
//!
//! Changing these bytes is a new protocol version (PROTOCOL.md, "Forward
//! compatibility"), not an edit. When such a change is agreed, or a sample is added,
//! this writes the file anew, and the review sees the difference:
//!
//! ```text
//! PROSTIR_BLESS=1 cargo test -p prostir-proto --lib tests::frozen
//! ```

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use sha2::{Digest as _, Sha256};

use crate::link::{kem, tcp};
use crate::secure::to_hex;
use crate::{handshake, secure, state};

/// The command that writes `frozen.txt` anew.
const BLESS: &str = "PROSTIR_BLESS=1 cargo test -p prostir-proto --lib tests::frozen";

/// Where the hashes are kept, from the workspace's root.
const MANIFEST: &str = "crates/prostir-proto/src/tests/frozen.txt";

/// Files of vectors, from the workspace's root.
const VECTOR_FILES: [&str; 1] = ["crates/prostir-proto/src/link/ml-kem-768.txt"];

/// The vectors PROTOCOL.md shows: the name each has here, the text right before it, and
/// whether it is a fenced block (or else a code span).
const IN_PROTOCOL: [(&str, &str, bool); 3] = [
    (
        "PROTOCOL.md: the pairing's test vectors",
        "**Test vectors.**",
        true,
    ),
    (
        "PROTOCOL.md: the example of Hello",
        "For example `Hello{version: 2, min: 2, app: \"0.2.0\"}` is",
        false,
    ),
    (
        "PROTOCOL.md: the example of Scene",
        "For example a `Scene` with one monitor of this PC",
        true,
    ),
];

/// The vectors the tests pin in code, each named by its file and constant.
fn in_code() -> Vec<(String, Vec<u8>)> {
    const PROTO: &str = "crates/prostir-proto/src";
    let at = |file: &str, name: &str| format!("{PROTO}/{file}: {name}");
    vec![
        (
            at("handshake.rs", "HELLO"),
            handshake::tests::HELLO.to_vec(),
        ),
        (
            at("link/kem.rs", "ACCUMULATED"),
            unhex(kem::tests::ACCUMULATED),
        ),
        (
            at("link/tcp.rs", "REKEY_OF_7"),
            unhex(tcp::tests::REKEY_OF_7),
        ),
        (
            at("link/tcp/suite_tests.rs", "PINNED_MESSAGES_SHA256"),
            unhex(tcp::suite_tests::PINNED_MESSAGES_SHA256),
        ),
        (
            at("link/tcp/suite_tests.rs", "PINNED_HANDSHAKE_HASH"),
            unhex(tcp::suite_tests::PINNED_HANDSHAKE_HASH),
        ),
        (
            at("link/tcp/suite_tests.rs", "PINNED_FIRST_RECORD"),
            unhex(tcp::suite_tests::PINNED_FIRST_RECORD),
        ),
        (at("secure.rs", "KEY_ID"), unhex(secure::tests::KEY_ID)),
        (
            at("secure.rs", "CONFIRMATION"),
            unhex(secure::tests::CONFIRMATION),
        ),
        (at("secure.rs", "PC_MSG"), unhex(secure::tests::PC_MSG)),
        (
            at("secure.rs", "HEADSET_MSG"),
            unhex(secure::tests::HEADSET_MSG),
        ),
        (at("secure.rs", "KEY"), unhex(secure::tests::KEY)),
        (
            at("secure.rs", "HEADSET_TAG"),
            unhex(secure::tests::HEADSET_TAG),
        ),
        (at("secure.rs", "PC_TAG"), unhex(secure::tests::PC_TAG)),
        (at("state.rs", "PART"), state::tests::PART.to_vec()),
        (at("tests.rs", "HELLO_1"), super::HELLO_1.to_vec()),
        (at("tests.rs", "PAIR_BEGIN_1"), super::PAIR_BEGIN_1.to_vec()),
        (at("tests.rs", "WELCOME"), super::WELCOME.to_vec()),
        (at("tests.rs", "INCOMPATIBLE"), super::INCOMPATIBLE.to_vec()),
        (at("tests.rs", "ERROR"), super::ERROR.to_vec()),
        (at("tests.rs", "KEYFRAME"), super::KEYFRAME.to_vec()),
        (at("tests.rs", "SCENE_EXAMPLE"), unhex(super::SCENE_EXAMPLE)),
        (
            at("tests/invalid.txt", "readers, bytes and results"),
            super::invalid::frozen_form(),
        ),
    ]
}

/// The bytes of hex digits, with or without spaces between the bytes.
fn unhex(text: &str) -> Vec<u8> {
    let digits: Vec<u8> = text.bytes().filter(|b| *b != b' ').collect();
    assert!(
        digits.len().is_multiple_of(2),
        "{text:?}: an odd number of digits"
    );
    digits
        .chunks(2)
        .map(|pair| {
            let pair = std::str::from_utf8(pair).unwrap();
            u8::from_str_radix(pair, 16).unwrap_or_else(|_| panic!("{text:?}: not hex"))
        })
        .collect()
}

fn sha256(bytes: &[u8]) -> String {
    to_hex(&Sha256::digest(bytes))
}

/// The workspace's root.
fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// `path` from the workspace's root, with `/` between its parts on every system.
fn from_root(root: &Path, path: &Path) -> String {
    let parts: Vec<String> = path
        .strip_prefix(root)
        .unwrap()
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    parts.join("/")
}

/// Every file under `dir`, at any depth.
fn files_under(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files_under(&path, found);
        } else {
            found.push(path);
        }
    }
}

/// Every sample: each file under `crates/<crate>/tests/samples/`, from the root.
fn samples(root: &Path) -> Vec<String> {
    let mut found = Vec::new();
    for krate in std::fs::read_dir(root.join("crates")).unwrap() {
        let dir = krate.unwrap().path().join("tests").join("samples");
        if dir.is_dir() {
            files_under(&dir, &mut found);
        }
    }
    found.iter().map(|path| from_root(root, path)).collect()
}

/// The vector of PROTOCOL.md that follows `before`: the fenced block after it, or the
/// code span.
fn in_protocol(text: &str, before: &str, fenced: bool) -> String {
    let at = text.find(before).unwrap_or_else(|| {
        panic!(
            "PROTOCOL.md no longer has {before:?}: if its vector moved, point \
             `IN_PROTOCOL` in {} at the text before it",
            file!()
        )
    });
    let after = &text[at + before.len()..];
    let mark = if fenced { "```" } else { "`" };
    let open = after.find(mark).expect("the vector after its text") + mark.len();
    let rest = &after[open..];
    let close = rest.find(mark).expect("the end of the vector");
    rest[..close].to_owned()
}

/// What every frozen sample and vector hashes to now, by name.
fn seen() -> BTreeMap<String, String> {
    let root = root();
    let mut seen = BTreeMap::new();
    let mut add = |name: String, bytes: &[u8]| {
        let hash = sha256(bytes);
        assert!(seen.insert(name, hash).is_none(), "a name twice");
    };
    for name in samples(&root)
        .into_iter()
        .chain(VECTOR_FILES.map(String::from))
    {
        let bytes = std::fs::read(root.join(&name)).unwrap_or_else(|e| panic!("{name}: {e}"));
        add(name, &bytes);
    }
    let protocol = std::fs::read_to_string(root.join("PROTOCOL.md")).unwrap();
    for (name, before, fenced) in IN_PROTOCOL {
        add(
            name.to_owned(),
            in_protocol(&protocol, before, fenced).as_bytes(),
        );
    }
    for (name, bytes) in in_code() {
        add(name, &bytes);
    }
    seen
}

/// No sample or vector changed, came or went without its line in `frozen.txt`.
#[test]
fn frozen_bytes_stay_as_they_are() {
    let seen = seen();
    let path = root().join(MANIFEST);
    if std::env::var_os("PROSTIR_BLESS").is_some_and(|v| v != "0" && !v.is_empty()) {
        let mut text = format!(
            "# SHA-256 of every frozen sample and vector (see frozen.rs in this folder).\n\
             # Written by `{BLESS}`.\n"
        );
        for (name, hash) in &seen {
            writeln!(text, "{hash}  {name}").unwrap();
        }
        std::fs::write(&path, text).unwrap();
        return;
    }
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{MANIFEST}: {e} (`{BLESS}` writes it)"));
    let kept: BTreeMap<&str, &str> = text
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
        .map(|l| {
            let (hash, name) = l.split_once("  ").expect("a hash, two spaces, a name");
            (name, hash)
        })
        .collect();
    let mut wrong = String::new();
    for (name, now) in &seen {
        match kept.get(name.as_str()) {
            Some(was) if was == now => {}
            Some(was) => writeln!(
                wrong,
                "{name} changed:\n  expected sha256 {was}\n  actual   sha256 {now}"
            )
            .unwrap(),
            None => writeln!(wrong, "{name} is new, with no line in {MANIFEST}").unwrap(),
        }
    }
    for name in kept.keys().filter(|name| !seen.contains_key(**name)) {
        writeln!(wrong, "{name} is in {MANIFEST}, but no longer there").unwrap();
    }
    assert!(
        wrong.is_empty(),
        "{wrong}\nThe samples of saved files and the protocol's vectors are frozen: \
         changing one is a new protocol version (PROTOCOL.md, \"Forward compatibility\"), \
         not an edit, so put its bytes back. A new sample, or a change agreed with a new \
         protocol version, goes into {MANIFEST} with `{BLESS}`, and the review sees the \
         difference."
    );
}
