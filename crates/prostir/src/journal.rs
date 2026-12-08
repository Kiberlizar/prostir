//! The priority of each line of the log, where it goes to systemd's journal.
//!
//! The journal takes what a service writes to stderr as lines of priority info, unless a
//! line starts with `<N>` (syslog's numbers: 3 error, 4 warning, 6 info, 7 debug), which
//! it reads by default (`SyslogLevelPrefix=yes`). So when stderr is the journal,
//! [`journal_format`] writes that prefix, and `journalctl -p warning` finds the warnings
//! and the errors (a panic is logged at error level, see `panic_log`).

use std::io::{self, Write};

use env_logger::fmt::Formatter;
use log::{Level, Record};

/// The journal's priority for a line of this level.
const fn syslog_priority(level: Level) -> u8 {
    match level {
        Level::Error => 3,
        Level::Warn => 4,
        Level::Info => 6,
        Level::Debug | Level::Trace => 7,
    }
}

/// `env_logger`'s own line (`[time LEVEL target] text`, the lines after the first
/// indented by 4) with `<N>` in front of every line of it: the journal reads each line of
/// a service's stderr on its own, so a message of several lines (a panic's backtrace)
/// keeps its priority on all of them.
pub fn journal_format(out: &mut Formatter, record: &Record<'_>) -> io::Result<()> {
    let text = format!(
        "[{} {:<5} {}] {}",
        out.timestamp_millis(),
        record.level(),
        record.target(),
        record.args()
    );
    let priority = syslog_priority(record.level());
    for (n, line) in text.lines().enumerate() {
        let indent = if n == 0 { "" } else { "    " };
        writeln!(out, "<{priority}>{indent}{line}")?;
    }
    Ok(())
}

/// Whether this program's stderr is the journal: systemd names the stream of a service
/// whose output goes there in `JOURNAL_STREAM` (`device:inode`). The variable alone is
/// not enough: a program that the service starts keeps it, and may have its stderr in a
/// file or a terminal, where `<3>` would be noise.
#[cfg(unix)]
pub fn stderr_is_journal() -> bool {
    use std::os::fd::AsFd;
    use std::os::unix::fs::MetadataExt;

    let Some(stream) = std::env::var_os("JOURNAL_STREAM") else {
        return false;
    };
    let Ok(stderr) = io::stderr().as_fd().try_clone_to_owned() else {
        return false;
    };
    let Ok(meta) = std::fs::File::from(stderr).metadata() else {
        return false;
    };
    names_stream(&stream.to_string_lossy(), meta.dev(), meta.ino())
}

/// Windows has no journal.
#[cfg(not(unix))]
pub fn stderr_is_journal() -> bool {
    false
}

/// Whether `JOURNAL_STREAM`'s text names the stream with this device and inode.
#[cfg(unix)]
fn names_stream(variable: &str, device: u64, inode: u64) -> bool {
    variable
        .split_once(':')
        .is_some_and(|(d, i)| d.parse() == Ok(device) && i.parse() == Ok(inode))
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use env_logger::Target;
    use log::{LevelFilter, Log};

    use super::*;

    /// What a logger that writes with [`journal_format`] writes for these records.
    fn journal_lines(records: &[(Level, &str)]) -> Vec<String> {
        struct Out(Arc<Mutex<Vec<u8>>>);
        impl Write for Out {
            fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(bytes);
                Ok(bytes.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let written = Arc::new(Mutex::new(Vec::new()));
        let logger = env_logger::Builder::new()
            .filter_level(LevelFilter::Trace)
            .format(journal_format)
            .target(Target::Pipe(Box::new(Out(written.clone()))))
            .build();
        for &(level, text) in records {
            logger.log(
                &Record::builder()
                    .level(level)
                    .target("prostir::session")
                    .args(format_args!("{text}"))
                    .build(),
            );
        }
        let bytes = written.lock().unwrap().clone();
        String::from_utf8(bytes)
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    /// `journalctl -p warning` shows what the journal read as error or warning: each line
    /// starts with the number of its level, then the line as `env_logger` writes it.
    #[test]
    fn a_line_starts_with_the_priority_of_its_level() {
        let lines = journal_lines(&[
            (Level::Error, "gone"),
            (Level::Warn, "slow"),
            (Level::Info, "up"),
            (Level::Debug, "detail"),
            (Level::Trace, "more detail"),
        ]);
        assert_eq!(lines.len(), 5, "{lines:?}");
        for (line, (priority, level, text)) in lines.iter().zip([
            ("<3>", "ERROR", "gone"),
            ("<4>", "WARN ", "slow"),
            ("<6>", "INFO ", "up"),
            ("<7>", "DEBUG", "detail"),
            ("<7>", "TRACE", "more detail"),
        ]) {
            let rest = line
                .strip_prefix(priority)
                .unwrap_or_else(|| panic!("{line}"));
            // `[2026-12-08T14:23:23.123Z ERROR prostir::session] gone`
            assert!(rest.starts_with("[20"), "{line}");
            assert!(
                rest.ends_with(&format!(" {level} prostir::session] {text}")),
                "{line}"
            );
        }
    }

    /// The journal reads a line at a time: a message with more lines keeps its priority
    /// on each, and the next message starts its own.
    #[test]
    fn every_line_of_a_message_has_the_priority() {
        let lines = journal_lines(&[
            (Level::Error, "thread 'x' panicked\n   0: a\n   1: b"),
            (Level::Info, "next"),
        ]);
        assert_eq!(lines.len(), 4, "{lines:?}");
        assert!(lines[0].starts_with("<3>[") && lines[0].ends_with("] thread 'x' panicked"));
        assert_eq!(lines[1], "<3>       0: a");
        assert_eq!(lines[2], "<3>       1: b");
        assert!(lines[3].starts_with("<6>[") && lines[3].ends_with("] next"));
    }

    #[cfg(unix)]
    #[test]
    fn journal_stream_names_a_device_and_an_inode() {
        assert!(names_stream("8:1234", 8, 1234));
        assert!(names_stream("0:0", 0, 0));
        assert!(!names_stream("8:1235", 8, 1234));
        assert!(!names_stream("9:1234", 8, 1234));
        assert!(!names_stream("8", 8, 1234));
        assert!(!names_stream("", 0, 0));
        assert!(!names_stream("8:1234:5", 8, 1234));
        assert!(!names_stream("a:b", 8, 1234));
    }
}
