//! How the headset's files are written where it matters that a crash or a power cut
//! leaves the old file or the new one, never half of either; the headset's key, never
//! replaced without a word; and the file of the PCs it trusts. Used by the shell only
//! (the files' writer, the network thread and the start): the core touches no file.

#![expect(
    clippy::disallowed_methods,
    reason = "the shell's file access, for the files' writer, the network thread and the start"
)]

use std::fmt::Write as _;
use std::io::{self, Write};
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use prostir_proto::secure::{Identity, TrustStore};

/// Numbers the temporary files of this process: two writes of one file at the same
/// time (two threads, or one an earlier start of the app in the same process left
/// running) never share a temporary file.
static TEMPORARY: AtomicU64 = AtomicU64::new(0);

/// Replaces a file in one step: written next to it, to a temporary file of its own
/// (`<file>.tmp.<process>.<number>`), synced, then renamed over it. A crash or a full
/// disk mid-write leaves the old file, never a cut-off one. The file is readable by
/// its owner only (keys, trusted devices, settings).
pub fn write_atomic(path: &Path, data: &[u8]) -> io::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    let n = TEMPORARY.fetch_add(1, Ordering::Relaxed);
    let _ = write!(tmp, ".tmp.{}.{n}", std::process::id());
    let tmp = PathBuf::from(tmp);
    let written = write_synced(&tmp, data).and_then(|()| std::fs::rename(&tmp, path));
    if written.is_err() {
        // A write that failed leaves nothing behind.
        let _ = std::fs::remove_file(&tmp);
    }
    written
}

fn write_synced(path: &Path, data: &[u8]) -> io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut f = options.open(path)?;
    f.write_all(data)?;
    f.sync_all()
}

/// Removes the temporary files that writes of `path` cut short (a crash or power cut
/// between writing and renaming) left next to it: `<file>.tmp.<process>.<number>` of
/// [`write_atomic`], and `<file>.tmp` of older versions. Those of this process stay:
/// a write of it may be under way (a thread an earlier start in the same process left
/// running), and none of them can be left over from a crash. Call it at a start,
/// before the first write of `path`.
pub fn remove_leftovers(path: &Path) {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name().and_then(|n| n.to_str())) else {
        return;
    };
    let dir = if dir.as_os_str().is_empty() {
        Path::new(".")
    } else {
        dir
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let own = std::process::id().to_string();
    for entry in entries.flatten() {
        let file = entry.file_name();
        let leftover = file
            .to_str()
            .and_then(|f| f.strip_prefix(name))
            .and_then(|rest| rest.strip_prefix(".tmp"))
            .is_some_and(|rest| match rest.strip_prefix('.') {
                None => rest.is_empty(),
                Some(numbers) => numbers.split_once('.').is_some_and(|(process, number)| {
                    digits(process) && digits(number) && process != own
                }),
            });
        if leftover {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// The key pair kept in `path`, made (readable by its owner only) on first use. A file
/// that is there but cannot be read, or does not read as a key pair, is an error:
/// replacing it would make every paired PC a stranger without a word.
pub fn identity(path: &Path) -> io::Result<Identity> {
    match std::fs::read_to_string(path) {
        Ok(text) => {
            return Identity::from_text(&text).ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "{} is no key pair (move it away to make a new key, and pair again)",
                        path.display()
                    ),
                )
            });
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => {
            return Err(io::Error::new(
                e.kind(),
                format!("cannot read the key in {}: {e}", path.display()),
            ));
        }
    }
    let identity = Identity::generate()?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    write_atomic(path, identity.to_text().as_bytes())?;
    Ok(identity)
}

/// The PCs the headset trusts and the file that keeps them (`paired_hosts`): every
/// change is written at once.
#[derive(Debug)]
pub struct TrustFile {
    path: PathBuf,
    store: TrustStore,
}

impl Deref for TrustFile {
    type Target = TrustStore;

    fn deref(&self) -> &TrustStore {
        &self.store
    }
}

impl TrustFile {
    /// The store in `path`, empty when there is no file yet or it cannot be read.
    pub fn load(path: &Path) -> Self {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        Self {
            path: path.to_owned(),
            store: TrustStore::parse(&text),
        }
    }

    /// Trusts `key`, labelled `label`, as the newest entry: in memory even when the
    /// file cannot be written.
    pub fn add(&mut self, key: [u8; 32], label: &str) -> io::Result<()> {
        self.store.add(key, label);
        self.write(&self.store)
    }

    /// Stops trusting `key`, once its file says so: if it cannot be written, nothing
    /// changes (the PC stays trusted, as the file has it).
    pub fn remove(&mut self, key: &[u8; 32]) -> io::Result<()> {
        let mut kept = self.store.clone();
        kept.remove(key);
        self.write(&kept)?;
        self.store = kept;
        Ok(())
    }

    fn write(&self, store: &TrustStore) -> io::Result<()> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        write_atomic(&self.path, store.to_text().as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("prostir-headset-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A key is made once and kept; one that is there but does not read is an error,
    /// never a new key, and stays as it was.
    #[test]
    fn a_key_is_made_once_and_never_replaced() {
        let dir = temp_dir("key");
        let key = dir.join("data/identity");
        let made = identity(&key).unwrap();
        assert_eq!(identity(&key).unwrap().public, made.public, "kept");
        assert!(identity(&dir).is_err(), "a directory in the way");
        let garbled = [0xff, 0xfe, 0x00, 0x80];
        std::fs::write(&key, garbled).unwrap();
        assert!(identity(&key).is_err());
        assert_eq!(std::fs::read(&key).unwrap(), garbled, "kept as it was");
        std::fs::write(&key, "broken\n").unwrap();
        assert!(identity(&key).is_err());
        assert_eq!(std::fs::read_to_string(&key).unwrap(), "broken\n", "kept");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Every change is on disk at once; a removal that cannot be written changes
    /// nothing: the store keeps what its file keeps.
    #[test]
    fn the_trusted_pcs_are_on_disk() {
        let dir = temp_dir("trust");
        let path = dir.join("paired_hosts");
        let mut t = TrustFile::load(&path);
        assert!(t.is_empty());
        t.add([7; 32], "PC").unwrap();
        t.add([8; 32], "Other").unwrap();
        assert_eq!(TrustFile::load(&path).entries(), t.entries());
        assert_eq!(TrustFile::load(&path).label(&[7; 32]), Some("PC"));
        t.remove(&[8; 32]).unwrap();
        assert!(!TrustFile::load(&path).contains(&[8; 32]));
        // A folder in the file's place: it cannot be written.
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir_all(path.join("in-the-way")).unwrap();
        assert!(t.remove(&[7; 32]).is_err());
        assert!(t.contains(&[7; 32]), "still trusted");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Each write has a temporary file of its own, and none stays behind; leftovers of
    /// writes cut short, old style and new, are removed, and nothing else.
    #[test]
    fn temporary_files() {
        let dir = temp_dir("atomic");
        let path = dir.join("settings.txt");
        let names = || {
            let mut names: Vec<String> = std::fs::read_dir(&dir)
                .unwrap()
                .map(|e| e.unwrap().file_name().into_string().unwrap())
                .collect();
            names.sort();
            names
        };
        std::thread::scope(|s| {
            for i in 0..8 {
                let path = &path;
                s.spawn(move || write_atomic(path, format!("{i}\n").as_bytes()).unwrap());
            }
        });
        assert_eq!(names(), ["settings.txt"]);
        // A directory in the way: the write fails, and leaves no temporary file.
        std::fs::create_dir(dir.join("busy")).unwrap();
        assert!(write_atomic(&dir.join("busy"), b"x").is_err());
        assert_eq!(names(), ["busy", "settings.txt"]);
        std::fs::remove_dir(dir.join("busy")).unwrap();
        for leftover in ["settings.txt.tmp", "settings.txt.tmp.12.0"] {
            std::fs::write(dir.join(leftover), "half a fi").unwrap();
        }
        let own = format!("settings.txt.tmp.{}.5", std::process::id());
        for kept in ["settings.txt.tmpx", "settings.txt.tmp.12", &own] {
            std::fs::write(dir.join(kept), "").unwrap();
        }
        remove_leftovers(&path);
        let mut kept = vec![
            "settings.txt".to_owned(),
            "settings.txt.tmp.12".into(),
            "settings.txt.tmpx".into(),
            own,
        ];
        kept.sort();
        assert_eq!(names(), kept);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
