//! Which of Sway's outputs are Prostir's, in a file, for the clean-up after a crash:
//! Sway keeps the outputs `create_output` made after the program that asked is gone,
//! and names them as it names everyone's (`HEADLESS-N`). The file
//! (`$XDG_RUNTIME_DIR/prostir/sway-outputs`) says which Sway it is of (its socket on
//! the first line, when its process started on the second), then one name per line. A
//! file of another run of Sway (another socket, or the same process id reused by a
//! process that started at another time) is seen at once and only removed: its names
//! are no longer ours.

use std::io;
use std::path::{Path, PathBuf};

use log::warn;

/// The file, next to the other files of this user's Prostir.
pub fn path() -> PathBuf {
    crate::platform::linux::system::runtime_dir()
        .join("prostir")
        .join("sway-outputs")
}

/// A run of Sway: its socket, and when its process started (in clock ticks since
/// boot), where that could be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    pub socket: PathBuf,
    pub started: Option<u64>,
}

impl Run {
    /// The Sway at `socket` whose process is `pid`.
    pub fn of(socket: &Path, pid: Option<u32>) -> Self {
        Self {
            socket: socket.to_owned(),
            started: pid.and_then(process).map(|(_, started)| started),
        }
    }

    fn started_line(&self) -> String {
        match self.started {
            Some(t) => format!("started {t}"),
            None => "started -".to_owned(),
        }
    }
}

/// Process `pid`'s state (`R`, `S`, `Z`...) and when it started (`/proc/<pid>/stat`).
pub fn process(pid: u32) -> Option<(char, u64)> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    parse_stat(&stat)
}

/// See [`process`]: the fields after the command's name (which may hold anything, so
/// the last `)` ends it); the state is the 3rd field, the start time the 22nd.
fn parse_stat(stat: &str) -> Option<(char, u64)> {
    let rest = &stat[stat.rfind(')')? + 1..];
    let mut fields = rest.split_whitespace();
    let state = fields.next()?.chars().next()?;
    let started = fields.nth(18)?.parse().ok()?;
    Some((state, started))
}

/// Whether process `pid` runs, and is the one that started at `started` (not another
/// that took its number since).
pub fn alive(pid: u32, started: Option<u64>) -> bool {
    process(pid).is_some_and(|(state, at)| state != 'Z' && started.is_none_or(|s| s == at))
}

/// Our outputs on Sway `run`, as the file `text` says them; none when the file is of
/// another Sway or is no such file.
pub fn parse(text: &str, run: &Run) -> Vec<String> {
    let mut lines = text.lines();
    let same = lines.next().is_some_and(|l| Path::new(l) == run.socket)
        && lines.next() == Some(run.started_line().as_str());
    if !same {
        return Vec::new();
    }
    lines
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_owned)
        .collect()
}

/// What the file says for Sway `run` (see [`parse`]); nothing when there is none.
pub fn read(file: &Path, run: &Run) -> Vec<String> {
    std::fs::read_to_string(file)
        .map(|text| parse(&text, run))
        .unwrap_or_default()
}

/// Writes the file anew: `names` are ours on Sway `run`. No names: no file.
pub fn write(file: &Path, run: &Run, names: &[String]) {
    let done = if names.is_empty() {
        match std::fs::remove_file(file) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    } else {
        write_all(file, run, names)
    };
    if let Err(e) = done {
        warn!("cannot keep the list of Prostir's Sway outputs ({file:?}): {e}");
    }
}

fn write_all(file: &Path, run: &Run, names: &[String]) -> io::Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    let mut text = format!("{}\n{}\n", run.socket.display(), run.started_line());
    for n in names {
        text.push_str(n);
        text.push('\n');
    }
    // A new file put in place whole: a crash while writing leaves the old one.
    let fresh = file.with_extension("new");
    std::fs::write(&fresh, text)?;
    std::fs::rename(&fresh, file)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOCKET: &str = "/run/user/1000/sway-ipc.1000.4242.sock";

    fn run(started: Option<u64>) -> Run {
        Run {
            socket: SOCKET.into(),
            started,
        }
    }

    #[test]
    fn the_names_are_ours_only_on_the_same_sway() {
        let text = format!("{SOCKET}\nstarted 777\nHEADLESS-2\n\nHEADLESS-5\n");
        assert_eq!(parse(&text, &run(Some(777))), ["HEADLESS-2", "HEADLESS-5"]);
        let other = Run {
            socket: "/run/user/1000/sway-ipc.1000.777.sock".into(),
            started: Some(777),
        };
        assert!(parse(&text, &other).is_empty(), "another socket");
        assert!(
            parse(&text, &run(Some(778))).is_empty(),
            "the same process id, another process"
        );
        assert!(parse(&text, &run(None)).is_empty());
        let unknown = format!("{SOCKET}\nstarted -\nHEADLESS-2\n");
        assert_eq!(parse(&unknown, &run(None)), ["HEADLESS-2"]);
        assert!(parse("", &run(None)).is_empty(), "empty");
        assert!(
            parse("HEADLESS-2\nHEADLESS-3\n", &run(None)).is_empty(),
            "spoilt: no socket first"
        );
    }

    #[test]
    fn the_file_is_written_read_and_removed() {
        let dir = std::env::temp_dir().join(format!("prostir-owned-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join("prostir").join("sway-outputs");
        let r = run(Some(5));
        assert!(read(&file, &r).is_empty(), "none yet");
        write(&file, &r, &["HEADLESS-3".into(), "WL-2".into()]);
        assert_eq!(read(&file, &r), ["HEADLESS-3", "WL-2"]);
        write(&file, &r, &["WL-2".into()]);
        assert_eq!(read(&file, &r), ["WL-2"]);
        write(&file, &r, &[]);
        assert!(!file.exists());
        write(&file, &r, &[]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn reads_a_process_state_and_start() {
        let stat = "4242 (sway (my) build) S 1 4242 4242 0 -1 4194560 2717 0 0 0 31 9 0 0 \
                    20 0 3 0 123456 290381824 3337 18446744073709551615";
        assert_eq!(parse_stat(stat), Some(('S', 123_456)));
        assert_eq!(parse_stat("garbage"), None);
        let me = std::process::id();
        let (state, started) = process(me).unwrap();
        assert_ne!(state, 'Z');
        assert!(alive(me, Some(started)) && alive(me, None));
        assert!(
            !alive(me, Some(started + 1)),
            "another process with the number"
        );
    }
}
