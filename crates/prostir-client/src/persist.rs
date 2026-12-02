//! The headset's own files: which there are, and which of them a pass of the main loop
//! changed.
//!
//! The model in memory is what counts from the start on. The files are read once, at
//! the start ([`start`]), and after that only written, off the frame, by the
//! [`Saver`] on a thread of its own; nothing reads them back, so a write that lands
//! later breaks nothing. A pass of the loop only marks what changed ([`Dirty`]); after
//! it each marked file's text is written once into the saver's buffers and handed over
//! (the newest text of a file replaces one still waiting). The texts are written by
//! the parts they belong to: `Settings::write_text`, `layout::Desk::write_text`,
//! `profiles::write_text`, `layout::write_keyboard`.
//!
//! A new format always reads the old one, and an old version never spoils a newer
//! one's file. Every file but `settings.txt` starts with `format N` ([`FORMAT_NOW`] is
//! this version's N, [`FORMAT_OLDEST`] the oldest it reads):
//!
//! - New lines do not change the format: a reader passes over a line it does not know
//!   and keeps it ([`Kept`]), written back after the lines it writes itself. The
//!   format grows only when a line it knows changes its meaning or its writing so that
//!   an older reader would read it wrong.
//! - A file of an older format (from [`FORMAT_OLDEST`] on) has its lines rewritten, one
//!   step from each format to the next ([`Step`]), and is then read as this version's
//!   own. What is written next is in [`FORMAT_NOW`].
//! - A file of a newer format is not read, set aside or written in this start
//!   ([`LoadError::Newer`]): the app starts without it, and whoever goes back to the
//!   newer version finds everything.
//! - A file with no format line, one that is not text, or one of a format below
//!   [`FORMAT_OLDEST`] (0.1's) is set aside as `*.old`, and the app starts without it.

#![forbid(unsafe_code)]

mod disk;
#[cfg(test)]
mod samples;

use std::borrow::Cow;
use std::fmt;

pub use disk::{Loaded, PersistEvent, Saver, start, write_now};

/// The format this version writes: the number in the first line, `format 2`.
pub const FORMAT_NOW: u32 = 2;
/// The oldest format this version reads. Files before it (0.1's) are set aside.
pub const FORMAT_OLDEST: u32 = 2;
const _: () = assert!(FORMAT_OLDEST <= FORMAT_NOW);

/// How the lines of a file go from one format to the next: for each line, the lines
/// that replace it are pushed to the second argument (none: the line goes; itself:
/// it stays). One for each file and each pair of formats.
pub type Step = fn(&str, &mut Vec<String>);

/// The lines of a file after its `format` line, each with its number in the file as
/// it was read (the first is 2; lines a step made carry the number of the line they
/// came from).
pub type Lines<'a> = Vec<(usize, Cow<'a, str>)>;

/// The formats a file is read in: the oldest and the newest, and the steps between
/// them, `steps[i]` going from `oldest + i` to the next.
#[derive(Debug, Clone, Copy)]
pub struct Formats<'a> {
    pub oldest: u32,
    pub now: u32,
    pub steps: &'a [Step],
}

/// Why a file is not read at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadError {
    /// There is no `format N` line (`N` in digits only, as the file's first line), or
    /// its number is below [`FORMAT_OLDEST`]: an older version's file, an empty one,
    /// one cut short, one that is not text. Set aside as `*.old`.
    Format,
    /// The number is above [`FORMAT_NOW`]: a newer version's file, which this
    /// version must neither misread nor spoil. Left as it is.
    Newer(u32),
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Format => write!(
                f,
                "not \"format N\" with N from {FORMAT_OLDEST} to {FORMAT_NOW}"
            ),
            Self::Newer(n) => write!(f, "format {n}, newer than {FORMAT_NOW}"),
        }
    }
}

/// Lines of a file this version does not know (a newer version's), as they were read:
/// written back after the lines it writes itself, so that going back to the newer
/// version loses nothing.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Kept(String);

impl Kept {
    /// Keeps `line`, as a line of its own.
    pub fn line(&mut self, line: &str) {
        self.0.push_str(line);
        self.0.push('\n');
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// What is kept, each line ending in `\n`: the text to write after the file's own.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Adds what is kept to `out`, the text a part wrote of a file: after it. A file
    /// the part wrote nothing of is none, and stays so (the format line is what makes
    /// a file one).
    pub fn append_to(&self, out: &mut String) {
        if !out.is_empty() {
            out.push_str(&self.0);
        }
    }
}

/// What a read of a file passed over: lines it knows by their first word but could
/// not read (a value edited by hand, or a second one), counted for one line in the
/// log; and lines whose first word it does not know, kept to be written back.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Skipped {
    pub count: usize,
    pub first: Option<usize>,
    pub kept: Kept,
}

impl Skipped {
    /// Line `n` (from 1) is passed over.
    pub fn line(&mut self, n: usize) {
        self.count += 1;
        self.first.get_or_insert(n);
    }

    /// No line was passed over for a value it could not read (what is kept is not).
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }
}

/// The number of a `format N` line: digits only.
fn format_number(line: Option<&str>) -> Result<u32, LoadError> {
    let digits = line
        .and_then(|l| l.strip_prefix("format "))
        .filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        .ok_or(LoadError::Format)?;
    // Too many digits for a number: no version's, and not this one's to read.
    Ok(digits.parse().unwrap_or(u32::MAX))
}

/// The lines of `text` after its `format` line, brought to the newest format of
/// `formats` by its steps. An error when the line is not a format of the file (see
/// [`LoadError`]). Within, lines end with `\n` or `\r\n`, and the last one may have
/// no end. The header is strict, the contents are not: a reader keeps a line it does
/// not know, so a change an older reader would misread is a new format.
pub fn lift<'a>(text: &'a str, formats: Formats<'_>) -> Result<Lines<'a>, LoadError> {
    let mut lines = text.lines();
    let found = format_number(lines.next())?;
    if found > formats.now {
        return Err(LoadError::Newer(found));
    }
    if found < formats.oldest {
        return Err(LoadError::Format);
    }
    let mut body: Lines<'a> = lines
        .enumerate()
        .map(|(i, line)| (i + 2, Cow::Borrowed(line)))
        .collect();
    let mut out = Vec::new();
    for from in found..formats.now {
        let step = usize::try_from(from - formats.oldest)
            .ok()
            .and_then(|i| formats.steps.get(i))
            .ok_or(LoadError::Format)?;
        let mut next = Vec::with_capacity(body.len());
        for (n, line) in &body {
            out.clear();
            step(line, &mut out);
            next.extend(out.drain(..).map(|l| (*n, Cow::Owned(l))));
        }
        body = next;
    }
    Ok(body)
}

/// The lines of `text`, a file of this version or an older one, after its format line:
/// see [`lift`].
pub fn body(file: File, text: &str) -> Result<Lines<'_>, LoadError> {
    lift(text, file.formats())
}

/// The format line, added to `out`: the first of a file.
pub fn write_format(out: &mut String) {
    use std::fmt::Write as _;
    let _ = writeln!(out, "format {FORMAT_NOW}");
}

/// A file the headset keeps in its own folder, in the order they are written when
/// several wait: what is hardest to make again first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum File {
    /// `layout.txt`: the desk arrangement.
    Desk,
    /// `profiles.txt`: the saved setups.
    Profiles,
    /// `keyboard.txt`: where the keyboard window lies.
    Keyboard,
    /// `settings.txt`: what is chosen in the menu.
    Settings,
}

impl File {
    pub const ALL: [File; 4] = [File::Desk, File::Profiles, File::Keyboard, File::Settings];

    /// Its name in the app's folder.
    pub fn name(self) -> &'static str {
        match self {
            File::Settings => "settings.txt",
            File::Desk => "layout.txt",
            File::Profiles => "profiles.txt",
            File::Keyboard => "keyboard.txt",
        }
    }

    /// The formats this version reads the file in: [`FORMAT_OLDEST`] to [`FORMAT_NOW`],
    /// and the steps between them. `settings.txt` has no format line: its `key value`
    /// lines are the same in every version, and what a version adds is a new key.
    pub fn formats(self) -> Formats<'static> {
        Formats {
            oldest: FORMAT_OLDEST,
            now: FORMAT_NOW,
            steps: self.steps(),
        }
    }

    /// The steps of the file's formats, `steps()[i]` from `FORMAT_OLDEST + i` to the
    /// next: none while there is one format to read. A format that grows adds a step
    /// here for each file that has a format line (a step that leaves the lines as they
    /// are says so), and the test `every_format_has_its_steps` says which is missing.
    fn steps(self) -> &'static [Step] {
        match self {
            File::Desk | File::Profiles | File::Keyboard => &[],
            // No format line.
            File::Settings => &[],
        }
    }

    fn index(self) -> usize {
        self as usize
    }

    fn bit(self) -> u8 {
        1 << self.index()
    }
}

/// Files, each at most once: those to be written after this pass, however often each
/// changed in it.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Dirty(u8);

impl Dirty {
    pub fn mark(&mut self, file: File) {
        self.0 |= file.bit();
    }

    pub fn has(self, file: File) -> bool {
        self.0 & file.bit() != 0
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The files `other` marks are marked too.
    pub fn add(&mut self, other: Dirty) {
        self.0 |= other.0;
    }

    /// The marked files, in the order of [`File::ALL`]; none is marked after.
    pub fn take(&mut self) -> impl Iterator<Item = File> + use<> {
        let taken = std::mem::take(self);
        File::ALL.into_iter().filter(move |f| taken.has(*f))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A hundred changes of a pass are one write of each file changed.
    #[test]
    fn a_pass_writes_each_file_once() {
        let mut dirty = Dirty::default();
        assert!(dirty.is_empty());
        for i in 0..100 {
            dirty.mark(if i % 2 == 0 {
                File::Desk
            } else {
                File::Settings
            });
        }
        dirty.mark(File::Desk);
        assert!(dirty.has(File::Desk) && !dirty.has(File::Keyboard));
        assert_eq!(
            dirty.take().collect::<Vec<_>>(),
            [File::Desk, File::Settings]
        );
        assert!(dirty.is_empty());
        assert_eq!(dirty.take().count(), 0);
        // What another part changed in the pass is written with the rest, once.
        let mut world = Dirty::default();
        world.mark(File::Keyboard);
        world.mark(File::Desk);
        dirty.mark(File::Desk);
        dirty.add(world);
        assert_eq!(
            dirty.take().collect::<Vec<_>>(),
            [File::Desk, File::Keyboard]
        );
    }

    /// The lines of `text` as `(number, text)`, read in this version's own format.
    fn lines(text: &str) -> Result<Vec<(usize, String)>, LoadError> {
        let body = body(File::Desk, text)?;
        Ok(body.into_iter().map(|(n, l)| (n, l.into_owned())).collect())
    }

    /// A file of this format gives its lines after the first, numbered as an editor
    /// numbers them, whatever ends its lines; one of an older or no format gives none.
    /// A newer one is not a damaged one: it is left as it is.
    #[test]
    fn the_format_line() {
        let own = |n: usize, l: &str| (n, l.to_owned());
        assert_eq!(
            lines("format 2\na\n\nb\n").unwrap(),
            [own(2, "a"), own(3, ""), own(4, "b")]
        );
        assert_eq!(
            lines("format 2\r\na\r\nb").unwrap(),
            [own(2, "a"), own(3, "b")]
        );
        assert_eq!(lines("format 2\n").unwrap().len(), 0);
        assert_eq!(lines("format 2").unwrap().len(), 0);
        // Damaged: no line, not a number, not the number alone, below the oldest.
        for damaged in [
            "",
            "center 0 1 0 0\n",
            "\nformat 2\n",
            "format\n",
            "format \n",
            "format x\n",
            "format 2x\n",
            "format 2 \n",
            "format  2\n",
            "format +2\n",
            "format -2\n",
            "format 1\n",
            "format 0\n",
            "Format 2\n",
            " format 2\n",
        ] {
            assert_eq!(lines(damaged).err(), Some(LoadError::Format), "{damaged:?}");
        }
        // Newer: whatever it holds, which is not looked at.
        assert_eq!(lines("format 3\n").err(), Some(LoadError::Newer(3)));
        assert_eq!(lines("format 20\nx\n").err(), Some(LoadError::Newer(20)));
        assert_eq!(
            lines("format 99999999999999999999\n").err(),
            Some(LoadError::Newer(u32::MAX))
        );
        let mut out = String::from("old");
        out.clear();
        write_format(&mut out);
        assert_eq!(out, "format 2\n");
        let mut skipped = Skipped::default();
        assert!(skipped.is_empty());
        skipped.line(4);
        skipped.line(2);
        assert_eq!((skipped.count, skipped.first), (2, Some(4)));
        // What is kept is not counted as passed over.
        skipped.kept.line("bend 3 1.2");
        assert_eq!(skipped.kept.as_str(), "bend 3 1.2\n");
        assert_eq!(skipped.count, 2);
    }

    /// Every file that has a format has a step for each format it reads up to this
    /// version's: a format that grows without them fails here, not in a user's folder.
    #[test]
    fn every_format_has_its_steps() {
        for file in File::ALL.into_iter().filter(|f| *f != File::Settings) {
            let formats = file.formats();
            assert_eq!(
                formats.steps.len(),
                usize::try_from(FORMAT_NOW - FORMAT_OLDEST).unwrap(),
                "{file:?}"
            );
        }
    }

    /// Steps of a made-up table, formats 1 to 3: `1 -> 2` renames a word and splits a
    /// line in two, `2 -> 3` drops the lines of one word. A file is brought through the
    /// steps from its own format on, one after the other; the lines keep the number of
    /// the line they came from; one of the newest format is as it was; one newer, or
    /// older than the oldest, is no file of the table.
    #[test]
    fn a_chain_of_steps() {
        fn one_to_two(line: &str, out: &mut Vec<String>) {
            match line.split_once(' ') {
                Some(("size", rest)) => {
                    out.push(format!("width {rest}"));
                    out.push(format!("height {rest}"));
                }
                _ => out.push(line.to_owned()),
            }
        }
        fn two_to_three(line: &str, out: &mut Vec<String>) {
            if !line.starts_with("height ") {
                out.push(line.to_owned());
            }
        }
        let steps: [Step; 2] = [one_to_two, two_to_three];
        let formats = Formats {
            oldest: 1,
            now: 3,
            steps: &steps,
        };
        let read = |text: &str| -> Result<Vec<(usize, String)>, LoadError> {
            let lines = lift(text, formats)?;
            Ok(lines
                .into_iter()
                .map(|(n, l)| (n, l.into_owned()))
                .collect())
        };
        let own = |n: usize, l: &str| (n, l.to_owned());
        // From the oldest: both steps. The line that went has no line; the one that
        // split is two, of its number.
        assert_eq!(
            read("format 1\nname a\nsize 4\nmore\n").unwrap(),
            [own(2, "name a"), own(3, "width 4"), own(4, "more")]
        );
        // From the middle: only the last step.
        assert_eq!(
            read("format 2\nsize 4\nheight 5\nwidth 6\n").unwrap(),
            [own(2, "size 4"), own(4, "width 6")]
        );
        // The newest: as it is.
        assert_eq!(
            read("format 3\nsize 4\nheight 5\n").unwrap(),
            [own(2, "size 4"), own(3, "height 5")]
        );
        assert_eq!(read("format 4\n").err(), Some(LoadError::Newer(4)));
        assert_eq!(read("format 0\n").err(), Some(LoadError::Format));
        assert_eq!(read("size 4\n").err(), Some(LoadError::Format));
        // A table with a step missing is a mistake of the code: nothing is read.
        let short = Formats {
            steps: &steps[..1],
            ..formats
        };
        assert_eq!(lift("format 1\n", short).err(), Some(LoadError::Format));
        assert!(lift("format 2\n", short).is_err());
        assert!(lift("format 3\n", short).is_ok());
    }

    /// A format that grows when a line changes its writing: say 3 writes `radius` of
    /// `layout.txt` in centimetres, a whole number. The step `2 -> 3` makes `radius 1.3`
    /// into `radius 130` and leaves every other line as it is; a file of format 2 is
    /// brought to the lines format 3 reads, and then written as format 3; a file of
    /// format 3 is not touched by the step; and this version (2) leaves a file of
    /// format 3 alone.
    #[test]
    fn a_format_that_will_grow() {
        fn radius_in_centimetres(line: &str, out: &mut Vec<String>) {
            let centimetres = line
                .strip_prefix("radius ")
                .and_then(|m| m.parse::<f32>().ok())
                .map(|m| format!("radius {}", (m * 100.0).round()));
            out.push(centimetres.unwrap_or_else(|| line.to_owned()));
        }
        let steps: [Step; 1] = [radius_in_centimetres];
        let formats = Formats {
            oldest: 2,
            now: 3,
            steps: &steps,
        };
        // What a version with format 3 does with a file: reads its lines, writes them
        // after its own format line.
        let rewritten = |text: &str| -> Result<String, LoadError> {
            let mut out = format!("format {}\n", formats.now);
            for (_, line) in lift(text, formats)? {
                out.push_str(&line);
                out.push('\n');
            }
            Ok(out)
        };
        let two = "format 2\ncenter 0 1.6 0 0.25\nradius 1.3\ntilt 0\n\
                   0123456789abcdef:3 -0.6 1.6 -1.2 0 0.2 0 0.98 0.77 2560x1440\n";
        let three = "format 3\ncenter 0 1.6 0 0.25\nradius 130\ntilt 0\n\
                     0123456789abcdef:3 -0.6 1.6 -1.2 0 0.2 0 0.98 0.77 2560x1440\n";
        assert_eq!(rewritten(two).unwrap(), three);
        assert_eq!(rewritten(three).unwrap(), three);
        // This version, whose newest format is 2: the file is not for it.
        assert_eq!(lines(three).err(), Some(LoadError::Newer(3)));
    }

    #[test]
    fn names_are_those_of_before() {
        let names: Vec<&str> = File::ALL.iter().map(|f| f.name()).collect();
        assert_eq!(
            names,
            ["layout.txt", "profiles.txt", "keyboard.txt", "settings.txt"]
        );
    }
}
