//! What a check found, and the report made of all of them.

use std::fmt::Write as _;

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

#[derive(Debug)]
pub struct Line {
    pub what: String,
    pub status: Status,
    pub detail: String,
}

/// One check's lines, and what they mean for Prostir in a sentence or two.
#[derive(Default, Debug)]
pub struct Outcome {
    pub lines: Vec<Line>,
    pub meaning: Vec<String>,
}

impl Outcome {
    pub fn line(&mut self, what: impl Into<String>, status: Status, detail: impl Into<String>) {
        self.lines.push(Line {
            what: what.into(),
            status,
            detail: detail.into(),
        });
    }

    pub fn yes(&mut self, what: impl Into<String>, detail: impl Into<String>) {
        self.line(what, Status::Yes, detail);
    }

    pub fn no(&mut self, what: impl Into<String>, detail: impl Into<String>) {
        self.line(what, Status::No, detail);
    }

    pub fn error(&mut self, what: impl Into<String>, detail: impl Into<String>) {
        self.line(what, Status::Error, detail);
    }

    pub fn info(&mut self, what: impl Into<String>, detail: impl Into<String>) {
        self.line(what, Status::Info, detail);
    }

    /// Yes or no by `ok`, with the same detail either way.
    pub fn check(&mut self, what: impl Into<String>, ok: bool, detail: impl Into<String>) {
        self.line(what, if ok { Status::Yes } else { Status::No }, detail);
    }

    pub fn mean(&mut self, text: impl Into<String>) {
        self.meaning.push(text.into());
    }

    /// Whether any line is an error or a no.
    pub fn any_failed(&self) -> bool {
        self.lines
            .iter()
            .any(|l| matches!(l.status, Status::No | Status::Error))
    }
}

/// The whole report: a header, each check's lines, then what it all means.
pub fn render(sections: &[(&str, Outcome)], save_video: bool) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "Prostir macOS probe {} ({})",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::ARCH
    );
    out.push_str(
        "This report names neither the computer nor its user, and nothing was sent anywhere.\n",
    );
    if save_video {
        out.push_str("Started with --save-video.\n");
    }
    let width = sections
        .iter()
        .flat_map(|(_, o)| o.lines.iter())
        .map(|l| l.what.chars().count())
        .max()
        .unwrap_or(0)
        .min(48);
    for (i, (title, outcome)) in sections.iter().enumerate() {
        let _ = writeln!(out, "\n{}. {title}", i + 1);
        for line in &outcome.lines {
            let _ = writeln!(
                out,
                "  {:<width$}  {:<5}  {}",
                line.what,
                line.status.word(),
                line.detail
            );
        }
    }
    out.push_str("\nWhat this means for Prostir\n");
    for (title, outcome) in sections {
        for text in &outcome.meaning {
            let _ = writeln!(out, "- {title}: {text}");
        }
    }
    out
}
