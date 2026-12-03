//! What a check found, and the report made of all of them.

use std::fmt::Write as _;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::Ctx;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    Yes,
    No,
    Error,
    /// A number or a fact, neither good nor bad.
    Info,
}

impl Status {
    fn word(self) -> &'static str {
        match self {
            Self::Yes => "yes",
            Self::No => "no",
            Self::Error => "ERROR",
            Self::Info => "",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Line {
    pub what: String,
    pub status: Status,
    pub detail: String,
}

/// One check's lines, and what they mean for Prostir in a sentence or two.
#[derive(Clone, Default, Debug)]
pub struct Found {
    pub lines: Vec<Line>,
    pub meaning: Vec<String>,
}

/// Where a check writes what it finds, shared with the thread that waits for it: a
/// check that hangs or crashes still leaves the lines it wrote before.
#[derive(Clone, Default, Debug)]
pub struct Outcome(Arc<Mutex<Found>>);

impl Outcome {
    fn found(&self) -> MutexGuard<'_, Found> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What was written so far.
    pub fn snapshot(&self) -> Found {
        self.found().clone()
    }

    pub fn line(&self, what: impl Into<String>, status: Status, detail: impl Into<String>) {
        self.found().lines.push(Line {
            what: what.into(),
            status,
            detail: detail.into(),
        });
    }

    pub fn yes(&self, what: impl Into<String>, detail: impl Into<String>) {
        self.line(what, Status::Yes, detail);
    }

    pub fn no(&self, what: impl Into<String>, detail: impl Into<String>) {
        self.line(what, Status::No, detail);
    }

    pub fn error(&self, what: impl Into<String>, detail: impl Into<String>) {
        self.line(what, Status::Error, detail);
    }

    pub fn info(&self, what: impl Into<String>, detail: impl Into<String>) {
        self.line(what, Status::Info, detail);
    }

    /// Yes or no by `ok`, with the same detail either way.
    pub fn check(&self, what: impl Into<String>, ok: bool, detail: impl Into<String>) {
        self.line(what, if ok { Status::Yes } else { Status::No }, detail);
    }

    pub fn mean(&self, text: impl Into<String>) {
        self.found().meaning.push(text.into());
    }
}

/// The width of the first column: fixed, since sections are printed one by one as
/// their checks end.
const WHAT_WIDTH: usize = 46;

/// Which revision of the probe made a report, as reports of different ones differ.
pub const REVISION: &str = "probe 2";

/// The report's first lines.
pub fn header(ctx: &Ctx) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "Prostir macOS probe {}, {REVISION} ({})",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::ARCH
    );
    out.push_str(if super::send::enabled() {
        "The report names neither the computer nor its user. Only this report (and the\n\
         video, if one was recorded) is sent to the author of Prostir, and only after\n\
         pressing «Надіслати» (Send); besides, one Prostir discovery packet goes on the local network\n\
         (see Network).\n"
    } else {
        "The report names neither the computer nor its user. This build sends nothing; the\n\
         only thing that leaves this Mac is one Prostir discovery packet on the local\n\
         network (see Network).\n"
    });
    out.push_str(if ctx.app {
        "Started as the app (Prostir Probe.app): the permissions are the app's own.\n"
    } else {
        "Started from Terminal: the permissions are Terminal's.\n"
    });
    if !ctx.screen {
        out.push_str("Screen Recording was not granted: the checks that need it were skipped.\n");
    }
    if ctx.save_video {
        out.push_str("A video was asked for.\n");
    }
    if !ctx.input {
        out.push_str("The input check was not asked for.\n");
    }
    out
}

/// One check's section: its number, its title and its lines.
pub fn section(number: usize, title: &str, found: &Found) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "\n{number}. {title}");
    for line in &found.lines {
        let _ = writeln!(
            out,
            "  {:<WHAT_WIDTH$}  {:<5}  {}",
            line.what,
            line.status.word(),
            line.detail
        );
    }
    out
}

/// What it all means, from the checks that ended; `total` checks were planned.
pub fn meaning(sections: &[(&str, Found)], total: usize) -> String {
    let mut out = String::from("\nWhat this means for Prostir\n");
    for (title, found) in sections {
        for text in &found.meaning {
            let _ = writeln!(out, "- {title}: {text}");
        }
    }
    if sections.len() < total {
        let _ = writeln!(
            out,
            "\nThe probe stopped after {} of {total} checks; this is what it found until then.",
            sections.len()
        );
    }
    out
}

/// The whole report so far.
pub fn render(sections: &[(&str, Found)], total: usize, ctx: &Ctx) -> String {
    let mut out = header(ctx);
    for (i, (title, found)) in sections.iter().enumerate() {
        out.push_str(&section(i + 1, title, found));
    }
    out.push_str(&meaning(sections, total));
    out
}
