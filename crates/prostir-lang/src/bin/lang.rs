//! `cargo lang`: what a translator and a maintainer run to see where a language stands.
//!
//! ```text
//! cargo lang                  every language in lang/: translated, missing, changed in English, ready
//! cargo lang pl               one language in full: what is wrong, what is missing, what changed
//! cargo lang path/to/pl.ftl   the same for a file that is not in lang/ (yet)
//! cargo lang stamp [pl]       record the English text each translation was made from
//! ```
//!
//! It reads the files from the checkout (not the ones built into the program), so a file
//! just saved is what it checks, with the same checks as the tests (`prostir_lang::audit`).
//! The exit status is 0 when nothing is wrong in any file it looked at, 1 when something
//! is, and 2 when it could not do what was asked.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use prostir_lang::FALLBACK;
use prostir_lang::audit::{Finding, Rules};
use prostir_lang::repo::{self, LangFile};
use prostir_lang::status::{Status, status};

/// How many ids of a long list are shown without `--all`.
const SHOWN: usize = 25;

/// `println!` that stops quietly when what reads the output has gone (`cargo lang | head`)
/// instead of panicking.
macro_rules! say {
    ($($arg:tt)*) => {{
        use std::io::Write as _;
        if writeln!(std::io::stdout(), $($arg)*).is_err() {
            std::process::exit(0);
        }
    }};
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(2)
        }
    }
}

/// The root of the checkout this was built from.
fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Whether nothing is wrong in what was looked at.
fn run(args: &[String]) -> Result<bool, String> {
    let all = args.iter().any(|a| a == "--all");
    let words: Vec<&str> = args
        .iter()
        .map(String::as_str)
        .filter(|a| *a != "--all")
        .collect();
    if words.iter().any(|a| matches!(*a, "help" | "--help" | "-h")) {
        say!("{}", HELP.trim_end());
        return Ok(true);
    }
    let root = root();
    let files = repo::languages(&root)?;
    let english = files
        .iter()
        .find(|f| f.code == FALLBACK)
        .ok_or("lang/en.ftl is missing")?;
    let font = repo::font(&root)?;
    let covers = |c: char| font.covers(c);
    match words.as_slice() {
        ["stamp", rest @ ..] => stamp(&root, english, &files, rest, all),
        [] => Ok(overview(&root, english, &files, &covers)),
        targets => {
            let mut clean = true;
            for target in targets {
                let file = if target.ends_with(".ftl") {
                    outside(target)?
                } else {
                    files
                        .iter()
                        .find(|f| f.code == *target)
                        .cloned()
                        .ok_or_else(|| format!("lang/{target}.ftl does not exist (`cargo lang` lists the languages)"))?
                };
                clean &= detail(&root, english, &file, &covers, all);
            }
            Ok(clean)
        }
    }
}

/// A language file given by its path, which need not be in `lang/`.
fn outside(path: &str) -> Result<LangFile, String> {
    let path = Path::new(path);
    let code = path
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or("the file has no name")?
        .to_owned();
    let bytes = prostir_lang::read_capped(path, prostir_lang::FILE_MAX)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let text =
        String::from_utf8(bytes).map_err(|_| format!("{}: not UTF-8 text", path.display()))?;
    Ok(LangFile {
        code,
        text,
        dev: None,
    })
}

fn rules<'a>(code: &'a str, covers: &'a dyn Fn(char) -> bool) -> Rules<'a> {
    Rules {
        code,
        covers: Some(covers),
        names_itself: true,
    }
}

/// The status of `file`, with what is wrong in its "For development" texts as well.
fn full_status(
    root: &Path,
    english: &LangFile,
    file: &LangFile,
    covers: &dyn Fn(char) -> bool,
) -> (Status, Vec<Finding>) {
    let stamps = repo::stamps(root, &file.code);
    let s = status(
        &english.text,
        &file.text,
        &rules(&file.code, covers),
        stamps.as_ref(),
    );
    let dev = repo::dev_findings(english, file, covers);
    (s, dev)
}

fn overview(
    root: &Path,
    english: &LangFile,
    files: &[LangFile],
    covers: &dyn Fn(char) -> bool,
) -> bool {
    say!(
        "{:<8} {:<20} {:>12} {:>8} {:>8} {:>8} {:>6} {:>6}  ready",
        "code",
        "language",
        "translated",
        "missing",
        "english",
        "changed",
        "check",
        "new"
    );
    let mut clean = true;
    let mut details = Vec::new();
    for file in files.iter().filter(|f| f.code != FALLBACK) {
        let (s, dev) = full_status(root, english, file, covers);
        // What the stamps say; none yet: not known.
        let known = |n: usize| {
            if s.stamped {
                n.to_string()
            } else {
                "?".to_owned()
            }
        };
        let (changed, check, new) = (
            known(s.stale.len()),
            known(s.to_check.len()),
            known(s.unrecorded),
        );
        let ready = if s.ready() && dev.is_empty() {
            "yes".to_owned()
        } else if !s.problems.is_empty() || !dev.is_empty() {
            format!("no, {} problems", s.problems.len() + dev.len())
        } else {
            "no, lacks the first menus".to_owned()
        };
        say!(
            "{:<8} {:<20} {:>12} {:>8} {:>8} {:>8} {:>6} {:>6}  {ready}",
            file.code,
            if s.name.is_empty() {
                "(unnamed)"
            } else {
                s.name.as_str()
            },
            format!("{} of {}", s.translated, s.total),
            s.missing.len(),
            s.same_as_english.len(),
            changed,
            check,
            new
        );
        if !s.problems.is_empty() || !dev.is_empty() {
            clean = false;
            details.push((file.code.clone(), s.problems, dev));
        }
    }
    say!(
        "\nmissing: shown in English. english: the same as English (not translated yet, or the same word). \
         changed: translated before English was last changed. check: edited since stamped, and English changed too, \
         so look at it and run `cargo lang stamp CODE`. new: translated messages the stamps do not know yet \
         (? : no stamps yet, see TRANSLATING.md).\n`cargo lang CODE` says which."
    );
    for (code, problems, dev) in details {
        say!("\n{code}: what is wrong");
        print_findings(&format!("{code}.ftl"), &problems);
        print_findings(&format!("dev/{code}.ftl"), &dev);
    }
    clean
}

fn print_findings(file: &str, found: &[Finding]) {
    for f in found {
        say!("  {file}: {f}");
    }
}

fn detail(
    root: &Path,
    english: &LangFile,
    file: &LangFile,
    covers: &dyn Fn(char) -> bool,
    all: bool,
) -> bool {
    let (s, dev) = full_status(root, english, file, covers);
    let name = if s.name.is_empty() {
        "(no language-name)"
    } else {
        s.name.as_str()
    };
    say!("{}: {name}", file.code);
    let percent = (100 * s.translated).checked_div(s.total).unwrap_or(0);
    say!("  translated: {} of {} ({percent}%)", s.translated, s.total);
    say!("  missing: {} (shown in English)", s.missing.len());
    say!(
        "  the same as English: {} (not translated yet, or the same word in the language)",
        s.same_as_english.len()
    );
    if s.stamped {
        say!("  changed in English since translated: {}", s.stale.len());
        say!(
            "  edited since stamped, and English changed too (check it, then `cargo lang stamp {}`): {}",
            file.code,
            s.to_check.len()
        );
        say!("  translated, not in the stamps yet: {}", s.unrecorded);
    } else {
        say!(
            "  changed in English since translated: not known, the language has no stamps yet (cargo lang stamp {})",
            file.code
        );
    }
    if s.translators.is_empty() {
        say!(
            "  translators: none named (a line `# Translators: Name, Name` at the top of the file)"
        );
    } else {
        say!("  translators: {}", s.translators.join(", "));
    }
    if s.ready() && dev.is_empty() {
        say!("  ready: yes");
    } else {
        say!("  ready: no");
        for (menu, ids) in &s.lacking_first_menus {
            say!(
                "    lacks {} messages of the first menus, {menu}",
                ids.len()
            );
        }
        if !s.problems.is_empty() || !dev.is_empty() {
            say!("    something is wrong in the file, see below");
        }
    }
    if !s.problems.is_empty() || !dev.is_empty() {
        say!("\nWhat is wrong:");
        print_findings(&format!("{}.ftl", file.code), &s.problems);
        print_findings(&format!("dev/{}.ftl", file.code), &dev);
    }
    list("Changed in English since translated", &s.stale, all);
    list("Edited, and English changed too: check", &s.to_check, all);
    list("Missing from the first menus", &first_menus(&s), all);
    list("Missing", &s.missing, all);
    list("The same as English", &s.same_as_english, all);
    s.problems.is_empty() && dev.is_empty()
}

fn first_menus(s: &Status) -> Vec<String> {
    s.lacking_first_menus
        .iter()
        .flat_map(|(_, ids)| ids.iter().cloned())
        .collect()
}

fn list(title: &str, ids: &[String], all: bool) {
    if ids.is_empty() {
        return;
    }
    say!("\n{title} ({}):", ids.len());
    let shown = if all { ids.len() } else { SHOWN };
    for id in ids.iter().take(shown) {
        say!("  {id}");
    }
    if ids.len() > shown {
        say!(
            "  ... and {} more (--all shows every one)",
            ids.len() - shown
        );
    }
}

/// Records, for each language named (every one but English if none is), the English text
/// its translations were made from.
fn stamp(
    root: &Path,
    english: &LangFile,
    files: &[LangFile],
    codes: &[&str],
    all: bool,
) -> Result<bool, String> {
    let chosen: Vec<&LangFile> = if codes.is_empty() {
        files.iter().filter(|f| f.code != FALLBACK).collect()
    } else {
        codes
            .iter()
            .map(|c| {
                files
                    .iter()
                    .find(|f| f.code == *c && f.code != FALLBACK)
                    .ok_or_else(|| format!("lang/{c}.ftl does not exist"))
            })
            .collect::<Result<_, _>>()?
    };
    for file in chosen {
        let before = repo::stamps(root, &file.code).unwrap_or_default();
        let after = before.updated(&english.text, &file.text, all);
        let path = repo::stamps_path(root, &file.code);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        std::fs::write(&path, after.to_text(&file.code))
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let changed = after
            .0
            .iter()
            .filter(|(id, s)| before.0.get(*id) != Some(*s))
            .count();
        say!(
            "{}: {} messages stamped ({changed} new or changed) in {}",
            file.code,
            after.0.len(),
            path.strip_prefix(root).unwrap_or(&path).display()
        );
    }
    Ok(true)
}

const HELP: &str = "\
cargo lang                   every language: translated, missing, changed in English, ready
cargo lang CODE              one language in full (CODE is the file's name in lang/: pl, pt-BR)
cargo lang PATH.ftl          the same for a file that is not in lang/ yet
cargo lang stamp [CODE]      record the English text each translation was made from (after a
                             translation is merged or English changed; --all: every message
                             is taken as up to date)
--all                        list every id, not the first few

Exit status: 0 nothing wrong, 1 something wrong in a file, 2 could not run.
See TRANSLATING.md.
";
