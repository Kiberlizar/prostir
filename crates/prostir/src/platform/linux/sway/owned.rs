//! Which of Sway's outputs are Prostir's, in a file, for the clean-up after a crash:
//! Sway keeps the outputs `create_output` made after the program that asked is gone,
//! and names them as it names everyone's (`HEADLESS-N`). The file
//! (`$XDG_RUNTIME_DIR/prostir/sway-outputs`) has Sway's socket on its first line, then
//! one name per line. The socket's path has Sway's process id in it, so a file from
//! another run of Sway is seen at once and only removed: its names are no longer ours.

use std::io;
use std::path::{Path, PathBuf};

use log::warn;

/// The file, next to the other files of this user's Prostir.
pub fn path() -> PathBuf {
    crate::platform::linux::system::runtime_dir()
        .join("prostir")
        .join("sway-outputs")
}

/// Our outputs on the Sway at `socket`, as the file `text` says them; none when the
/// file is of another Sway or is no such file.
pub fn parse(text: &str, socket: &Path) -> Vec<String> {
    let mut lines = text.lines();
    match lines.next() {
        Some(first) if Path::new(first) == socket => lines
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    }
}

/// What the file says for the Sway at `socket` (see [`parse`]); nothing when there is
/// none.
pub fn read(file: &Path, socket: &Path) -> Vec<String> {
    std::fs::read_to_string(file)
        .map(|text| parse(&text, socket))
        .unwrap_or_default()
}

/// Writes the file anew: `names` are ours on the Sway at `socket`. No names: no file.
pub fn write(file: &Path, socket: &Path, names: &[String]) {
    let done = if names.is_empty() {
        match std::fs::remove_file(file) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    } else {
        write_all(file, socket, names)
    };
    if let Err(e) = done {
        warn!("cannot keep the list of Prostir's Sway outputs ({file:?}): {e}");
    }
}

fn write_all(file: &Path, socket: &Path, names: &[String]) -> io::Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    let mut text = format!("{}\n", socket.display());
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

    #[test]
    fn the_names_are_ours_only_on_the_same_sway() {
        let text = format!("{SOCKET}\nHEADLESS-2\n\nHEADLESS-5\n");
        assert_eq!(
            parse(&text, Path::new(SOCKET)),
            ["HEADLESS-2", "HEADLESS-5"]
        );
        let other = Path::new("/run/user/1000/sway-ipc.1000.777.sock");
        assert!(parse(&text, other).is_empty(), "another Sway");
        assert!(parse("", Path::new(SOCKET)).is_empty(), "empty");
        assert!(
            parse("HEADLESS-2\nHEADLESS-3\n", Path::new(SOCKET)).is_empty(),
            "spoilt: no socket first"
        );
    }

    #[test]
    fn the_file_is_written_read_and_removed() {
        let dir = std::env::temp_dir().join(format!("prostir-owned-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join("prostir").join("sway-outputs");
        let socket = Path::new(SOCKET);
        assert!(read(&file, socket).is_empty(), "none yet");
        write(&file, socket, &["HEADLESS-3".into(), "WL-2".into()]);
        assert_eq!(read(&file, socket), ["HEADLESS-3", "WL-2"]);
        write(&file, socket, &["WL-2".into()]);
        assert_eq!(read(&file, socket), ["WL-2"]);
        write(&file, socket, &[]);
        assert!(!file.exists());
        write(&file, socket, &[]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
