//! Reading the language files from a checkout of the repository, for `cargo lang` and
//! the tests: the files of `lang/` (and `lang/dev/`), the font the headset draws with,
//! and the stamps. The programs themselves never do this: they have the files built in
//! ([`crate::BUILTIN`]) and the folders of dropped files ([`crate::Catalog`]).
//!
//! The root of the checkout is a parameter: no path of the build machine is kept in the
//! library, which is part of every program.

use std::path::{Path, PathBuf};

use fluent_syntax::ast::Entry;

use crate::FALLBACK;
use crate::audit::{Finding, Rules, audit, message_lines};
use crate::font::Coverage;
use crate::status::Stamps;

/// The font the headset's menu is drawn with, from the root of the repository.
pub const FONT: &str = "crates/prostir-client/assets/NotoSans-Regular.ttf";

/// The ids of the headset's "For development" texts start with this.
const DEV_PREFIX: &str = "headset-";

/// One language of `lang/`.
#[derive(Clone, Debug)]
pub struct LangFile {
    /// The name of the file without `.ftl`.
    pub code: String,
    /// `lang/<code>.ftl`.
    pub text: String,
    /// `lang/dev/<code>.ftl`, if the language has one.
    pub dev: Option<String>,
}

/// Every language in `lang/` of the checkout at `root`, English first, the others by
/// code. Files that are not `<code>.ftl` are left alone, as the build leaves them.
pub fn languages(root: &Path) -> Result<Vec<LangFile>, String> {
    let lang = root.join("lang");
    let mut out = Vec::new();
    for (code, text) in ftl_files(&lang)? {
        let dev_path = lang.join("dev").join(format!("{code}.ftl"));
        let dev = dev_path.is_file().then(|| read(&dev_path)).transpose()?;
        out.push(LangFile { code, text, dev });
    }
    out.sort_by(|a, b| (a.code != FALLBACK, &a.code).cmp(&(b.code != FALLBACK, &b.code)));
    Ok(out)
}

/// The codes of `lang/dev/` that have no file in `lang/`: the build refuses them.
pub fn dev_without_a_language(root: &Path) -> Result<Vec<String>, String> {
    let base: Vec<String> = ftl_files(&root.join("lang"))?
        .into_iter()
        .map(|(c, _)| c)
        .collect();
    Ok(ftl_files(&root.join("lang/dev"))?
        .into_iter()
        .map(|(c, _)| c)
        .filter(|c| !base.contains(c))
        .collect())
}

fn ftl_files(dir: &Path) -> Result<Vec<(String, String)>, String> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut out = Vec::new();
    for entry in entries {
        let path = entry.map_err(|e| e.to_string())?.path();
        if !path.is_file() || path.extension().is_none_or(|e| e != "ftl") {
            continue;
        }
        if let Some(code) = path.file_stem().and_then(|s| s.to_str()) {
            out.push((code.to_owned(), read(&path)?));
        }
    }
    out.sort();
    Ok(out)
}

fn read(path: &Path) -> Result<String, String> {
    let bytes = crate::read_capped(path, crate::FILE_MAX)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    String::from_utf8(bytes)
        .map(|text| crate::strip_bom(&text).to_owned())
        .map_err(|_| format!("{}: not UTF-8 text", path.display()))
}

/// The characters of the headset's font, read from the checkout at `root`.
pub fn font(root: &Path) -> Result<Coverage, String> {
    let path = root.join(FONT);
    let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    Coverage::from_font(&bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// Where the stamps of the language `code` are kept in the checkout at `root`.
pub fn stamps_path(root: &Path, code: &str) -> PathBuf {
    root.join("crates/prostir-lang/stamps")
        .join(format!("{code}.txt"))
}

/// The stamps of `code`, if the language has any.
pub fn stamps(root: &Path, code: &str) -> Option<Stamps> {
    std::fs::read_to_string(stamps_path(root, code))
        .ok()
        .map(|text| Stamps::parse(&text))
}

/// What is wrong in the "For development" texts of `file` (`lang/dev/<code>.ftl`): the
/// checks of any file, with the reference of English's own, and that each message is the
/// headset's and not also one of the language's main file.
pub fn dev_findings(
    english: &LangFile,
    file: &LangFile,
    covers: &dyn Fn(char) -> bool,
) -> Vec<Finding> {
    let Some(dev) = &file.dev else {
        return Vec::new();
    };
    let rules = Rules {
        code: &file.code,
        covers: Some(covers),
        names_itself: false,
    };
    let mut found = audit(english.dev.as_deref().unwrap_or(""), dev, &rules);
    let main = message_lines(&file.text);
    let resource = match fluent_syntax::parser::parse(dev.as_str()) {
        Ok(r) => r,
        Err((r, _)) => r,
    };
    let lines = message_lines(dev);
    for entry in &resource.body {
        let Entry::Message(m) = entry else { continue };
        let id = m.id.name;
        let at = lines.get(id).and_then(|l| l.first()).copied();
        if !id.starts_with(DEV_PREFIX) {
            found.push(Finding {
                line: at,
                id: Some(id.to_owned()),
                what: format!("the \"For development\" texts are the headset's own: the id starts with {DEV_PREFIX}"),
            });
        }
        if main.contains_key(id) {
            found.push(Finding {
                line: at,
                id: Some(id.to_owned()),
                what: format!(
                    "is in {}.ftl as well: a message is in one of the two files",
                    file.code
                ),
            });
        }
    }
    found
}
