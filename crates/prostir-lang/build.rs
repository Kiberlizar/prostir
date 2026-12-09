//! Builds the list of built-in languages from the files in `lang/` at the root of the
//! repository, so that adding a language is adding one file and no Rust.
//!
//! Each `lang/<code>.ftl` becomes one entry of `BUILTIN` (see `src/lib.rs`), English first
//! and the others in the order of their codes. The preview build of the headset adds the
//! texts of its "For development" part: `lang/dev/<code>.ftl`, if the language has one
//! (it need not: that menu is for the people who build the app, and English stands in).
//!
//! A file that cannot be a language stops the build with a message that says what to
//! rename, so that the mistake shows where it is made and not as a language that never
//! appears in a list.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// The language every other one falls back to; it comes first in the list.
const FALLBACK: &str = "en";

// What a language code may be, shared with the tests (`src/code.rs`).
#[path = "src/code.rs"]
mod code;

fn main() -> Result<(), String> {
    let manifest = std::env::var_os("CARGO_MANIFEST_DIR")
        .map(PathBuf::from)
        .ok_or("CARGO_MANIFEST_DIR is not set")?;
    let out = std::env::var_os("OUT_DIR")
        .map(PathBuf::from)
        .ok_or("OUT_DIR is not set")?;
    let preview = std::env::var_os("CARGO_FEATURE_PREVIEW").is_some();

    // The folder itself: Cargo looks at every file below it, so a language added,
    // removed or edited builds the list again.
    println!("cargo:rerun-if-changed=../../lang");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/code.rs");

    let lang = manifest.join("../../lang");
    let base = codes_in(&lang)?;
    let dev = if preview {
        codes_in(&lang.join("dev"))?
    } else {
        Vec::new()
    };
    if !base.iter().any(|c| c == FALLBACK) {
        return Err(format!(
            "lang/{FALLBACK}.ftl is missing: English is the language every other one falls back to"
        ));
    }
    if let Some(code) = dev.iter().find(|c| !base.contains(c)) {
        return Err(format!(
            "lang/dev/{code}.ftl has no lang/{code}.ftl: the texts of the \"For development\" menu \
             go with a language, which needs its own file in lang/ first"
        ));
    }

    let mut ordered: Vec<&String> = base.iter().filter(|c| *c != FALLBACK).collect();
    ordered.sort();
    let english = base.iter().filter(|c| *c == FALLBACK);

    let mut list = String::new();
    for code in english.chain(ordered) {
        let path = |dir: &str| {
            let file = Path::new("../../lang")
                .join(dir)
                .join(format!("{code}.ftl"));
            format!(
                "concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/{}\")",
                slashes(&file)
            )
        };
        if dev.contains(code) {
            writeln!(
                list,
                "    (\"{code}\", concat!(include_str!({}), \"\\n\", include_str!({}))),",
                path(""),
                path("dev")
            )
            .map_err(|e| e.to_string())?;
        } else {
            writeln!(list, "    (\"{code}\", include_str!({})),", path(""))
                .map_err(|e| e.to_string())?;
        }
    }
    let text = format!(
        "/// The files built into every program: `lang/<code>.ftl` at the root of the repository,\n\
         /// one per language, English (complete, behind every other one) first and the others\n\
         /// in the order of their codes. The list is made by the build script from the files\n\
         /// there are, so a new language is a new file and nothing else. The PC app, the\n\
         /// settings window and the headset app share them; each uses the messages whose ids\n\
         /// start with its own name (`pc-`, `window-`, `headset-`). In the headset's preview\n\
         /// build a language also has its `lang/dev/<code>.ftl` after its own file (the texts\n\
         /// of the \"For development\" part), where it has one.\n\
         pub const BUILTIN: &[(&str, &str)] = &[\n{list}];\n"
    );
    std::fs::write(out.join("builtin.rs"), text).map_err(|e| format!("builtin.rs: {e}"))
}

/// The codes of the `<code>.ftl` files of `dir`, checked: each is a language code the
/// programs can use (`uk-old.ftl` is refused: it is no language, and would become one in
/// the lists). Other files (an editor's backup, a note), the hidden ones (`.#uk.ftl`, an
/// editor's lock, `._uk.ftl`) and folders are left alone.
fn codes_in(dir: &Path) -> Result<Vec<String>, String> {
    let shown = dir.file_name().and_then(|n| n.to_str()).unwrap_or("lang");
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut codes = Vec::new();
    for entry in entries {
        let path = entry.map_err(|e| e.to_string())?.path();
        let hidden = path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with('.'));
        if hidden || !path.is_file() || path.extension().is_none_or(|e| e != "ftl") {
            continue;
        }
        let Some(code) = path.file_stem().and_then(|s| s.to_str()) else {
            return Err(format!("{shown}/{}: the name is not text", path.display()));
        };
        if let Some(why) = code::problem(code) {
            return Err(format!(
                "{shown}/{code}.ftl: {why}; name the file after the language, like uk.ftl or pt-BR.ftl"
            ));
        }
        codes.push(code.to_owned());
    }
    codes.sort();
    Ok(codes)
}

/// `path` with `/` between its parts, as `include_str!` reads it on every system.
fn slashes(path: &Path) -> String {
    path.components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}
