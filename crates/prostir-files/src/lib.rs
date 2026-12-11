//! How Prostir writes a file so that a crash or a power cut leaves the old one or the
//! new one, never half of either; its key, which is never replaced without a word; and
//! the file of the devices it trusts. The PC, the headset's shell (its files' writer,
//! its network thread and its start) and the test tools use it; the headset's core
//! touches no file.
//!
//! The text formats themselves are `prostir_proto::secure`'s.
//!
//! No unsafe code, but for the one system call on Windows (`windows`).
#![deny(unsafe_code)]
#![warn(clippy::unwrap_used, clippy::expect_used, clippy::clone_on_ref_ptr)]

use std::fmt::Write as _;
use std::io::{self, Write};
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use prostir_proto::secure::{Identity, TrustStore};

/// Numbers the temporary files of this process: two writes of one file at the same
/// time (two threads, or one an earlier start of the headset app in the same process
/// left running) never share a temporary file.
static TEMPORARY: AtomicU64 = AtomicU64::new(0);

/// Replaces a file in one step: written next to it, to a temporary file of its own
/// (`<file>.tmp.<process>.<number>`), synced, then renamed over it. A crash or a full
/// disk mid-write leaves the old file, never a cut-off one, and once this returns a
/// power cut does not bring the old one back: on Unix the directory is synced after
/// the rename (see [`sync_dir`]); on Windows the file is flushed again after the
/// rename, which writes the file system's record of it to the disk ("to store any
/// metadata changes to disk, the file must either be flushed or be opened with
/// FILE_FLAG_WRITE_THROUGH", File Caching, Microsoft Learn). A reader that has the
/// file open meanwhile keeps reading the old one, and its next open gets the new one.
/// The file is readable by its owner only on Unix (keys, trusted devices, settings);
/// on Windows it has the folder's permissions, which are the user's own in the
/// application data folder.
pub fn write_atomic(path: &Path, data: &[u8]) -> io::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    let n = TEMPORARY.fetch_add(1, Ordering::Relaxed);
    let _ = write!(tmp, ".tmp.{}.{n}", std::process::id());
    let tmp = PathBuf::from(tmp);
    let written = write_and_rename(&tmp, path, data);
    if written.is_err() {
        // A write that failed leaves nothing behind.
        let _ = std::fs::remove_file(&tmp);
    }
    written
}

/// Writes `data` to `tmp`, synced, and renames it over `path`, kept by the disk once
/// this returns.
#[cfg(unix)]
fn write_and_rename(tmp: &Path, path: &Path, data: &[u8]) -> io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true).mode(0o600);
    let mut f = options.open(tmp)?;
    f.write_all(data)?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(tmp, path)?;
    sync_dir(path)
}

/// Writes `data` to `tmp`, synced, and renames it over `path` through the same handle,
/// then flushes that handle again: the rename is the file's metadata, and only a flush
/// (or a file opened to write through) puts it on the disk.
#[cfg(windows)]
fn write_and_rename(tmp: &Path, path: &Path, data: &[u8]) -> io::Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    let mut options = std::fs::OpenOptions::new();
    // Writing (and flushing, which needs it) and renaming, which needs DELETE.
    options
        .write(true)
        .create(true)
        .truncate(true)
        .access_mode(windows::WRITE_AND_RENAME);
    let mut f = options.open(tmp)?;
    f.write_all(data)?;
    f.sync_all()?;
    windows::rename_over(&f, path)?;
    f.sync_all()
}

/// Elsewhere: whole or not at all, but nothing is forced to the disk.
#[cfg(not(any(unix, windows)))]
fn write_and_rename(tmp: &Path, path: &Path, data: &[u8]) -> io::Result<()> {
    let mut f = std::fs::File::create(tmp)?;
    f.write_all(data)?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(tmp, path)
}

/// Makes the last removal of a file at `path` (or a rename to it) durable on Unix,
/// where the directory holding it is synced: without that a power cut can undo it.
/// Windows has no such call for a directory (one cannot be opened as a file), so there
/// this does nothing: a removal there reaches the disk with the file system's next
/// flush, and a power cut before that can bring the file back. A rename there is made
/// durable by [`write_atomic`] itself.
pub fn sync_dir(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        let dir = match path.parent() {
            Some(dir) if !dir.as_os_str().is_empty() => dir,
            _ => Path::new("."),
        };
        std::fs::File::open(dir)?.sync_all()?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

/// The system calls of Windows: a rename through an open handle.
#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "renaming through a handle has no safe wrapper in the standard library"
)]
mod windows {
    use std::fs::File;
    use std::io;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::AsRawHandle;
    use std::path::Path;

    use windows_sys::Win32::Foundation::{
        ERROR_INVALID_PARAMETER, ERROR_NOT_SUPPORTED, GENERIC_WRITE,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        DELETE, FILE_RENAME_INFO, FILE_RENAME_INFO_0, FileRenameInfo, FileRenameInfoEx,
        SetFileInformationByHandle,
    };
    use windows_sys::Win32::System::WindowsProgramming::{
        FILE_RENAME_FLAG_POSIX_SEMANTICS, FILE_RENAME_FLAG_REPLACE_IF_EXISTS,
    };

    /// What the temporary file is opened for: writing and flushing (`GENERIC_WRITE`,
    /// which `FlushFileBuffers` needs) and renaming (`DELETE`).
    pub(super) const WRITE_AND_RENAME: u32 = GENERIC_WRITE | DELETE;

    /// Renames the file open as `file` to `to`, replacing what is there. With POSIX
    /// semantics a file at `to` is replaced even while others have it open (readers,
    /// another write's rename): their handles go on reading the replaced file. A file
    /// system without them (FAT) is asked for the plain replacing rename, which fails
    /// while the file at `to` is open.
    pub(super) fn rename_over(file: &File, to: &Path) -> io::Result<()> {
        let name: Vec<u16> = to.as_os_str().encode_wide().collect();
        if name.contains(&0) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "a path with a 0 in it",
            ));
        }
        let posix = rename(
            file,
            &name,
            FileRenameInfoEx,
            FILE_RENAME_FLAG_POSIX_SEMANTICS,
        );
        match posix {
            Err(e)
                if e.raw_os_error().is_some_and(|code| {
                    [ERROR_INVALID_PARAMETER, ERROR_NOT_SUPPORTED]
                        .iter()
                        .any(|&not_here| i64::from(code) == i64::from(not_here))
                }) =>
            {
                rename(file, &name, FileRenameInfo, 0)
            }
            other => other,
        }
    }

    /// One `SetFileInformationByHandle` rename of `file` to `name` (UTF-16, no 0 in
    /// it), replacing, with `flags` besides.
    fn rename(file: &File, name: &[u16], class: i32, flags: u32) -> io::Result<()> {
        let header = std::mem::offset_of!(FILE_RENAME_INFO, FileName);
        // The name with a 0 after it, in place of the one-unit array at the end.
        let name_size = size_of_val(name);
        let size = header + name_size + size_of::<u16>();
        let bytes = u32::try_from(size).map_err(|_| io::ErrorKind::InvalidInput)?;
        let name_bytes = u32::try_from(name_size).map_err(|_| io::ErrorKind::InvalidInput)?;
        // A buffer of the structure's alignment (8 at most: a handle), all zeros.
        let mut buffer = vec![0u64; size.div_ceil(size_of::<u64>())];
        let info = buffer.as_mut_ptr().cast::<FILE_RENAME_INFO>();
        // SAFETY: `buffer` is aligned for FILE_RENAME_INFO (8 bytes) and holds `size`
        // bytes, the structure's header and the name with its 0; the writes stay in
        // it. The call only reads it, for `bytes` bytes, and `file` is an open handle
        // with DELETE access.
        let renamed = unsafe {
            (&raw mut (*info).Anonymous).write(FILE_RENAME_INFO_0 {
                Flags: FILE_RENAME_FLAG_REPLACE_IF_EXISTS | flags,
            });
            (&raw mut (*info).RootDirectory).write(std::ptr::null_mut());
            (&raw mut (*info).FileNameLength).write(name_bytes);
            let to = (&raw mut (*info).FileName).cast::<u16>();
            name.as_ptr().copy_to_nonoverlapping(to, name.len());
            to.add(name.len()).write(0);
            SetFileInformationByHandle(file.as_raw_handle(), class, info.cast(), bytes)
        };
        if renamed == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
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
/// replacing it would make every paired device a stranger without a word.
pub fn identity(path: &Path) -> io::Result<Identity> {
    match std::fs::read_to_string(path).map(zeroize::Zeroizing::new) {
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

/// The devices trusted and the file that keeps them (a line `key label` each, see
/// [`TrustStore`]): every change is written at once.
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

    /// The store in `path`, empty when there is no file yet; an error when the file is
    /// there but cannot be read (so that what is written next does not lose it).
    pub fn try_load(path: &Path) -> io::Result<Self> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
            Err(e) => {
                return Err(io::Error::new(
                    e.kind(),
                    format!("cannot read {}: {e}", path.display()),
                ));
            }
        };
        Ok(Self {
            path: path.to_owned(),
            store: TrustStore::parse(&text),
        })
    }

    /// Trusts `key`, labelled `label`, as the newest entry: in memory even when the
    /// file cannot be written. A key of low order ([`prostir_proto::secure::low_order`])
    /// is an error, and nothing changes: no device has one.
    pub fn add(&mut self, key: [u8; 32], label: &str) -> io::Result<()> {
        if !self.store.add(key, label) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "a key of low order is never trusted",
            ));
        }
        self.write(&self.store)
    }

    /// Stops trusting `key`, once its file says so: if it cannot be written, nothing
    /// changes (the device stays trusted, as the file has it).
    pub fn remove(&mut self, key: &[u8; 32]) -> io::Result<()> {
        let mut kept = self.store.clone();
        kept.remove(key);
        self.write(&kept)?;
        self.store = kept;
        Ok(())
    }

    /// Trusts nobody, once its file says so.
    pub fn clear(&mut self) -> io::Result<()> {
        let none = TrustStore::default();
        self.write(&none)?;
        self.store = none;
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
        let dir = std::env::temp_dir().join(format!("prostir-files-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A key is made once and kept; one that is there but does not read is an error,
    /// never a new key, and stays as it was, with nothing else written.
    #[test]
    fn a_key_is_made_once_and_never_replaced() {
        let dir = temp_dir("key");
        let key = dir.join("app/identity");
        let made = identity(&key).unwrap();
        assert_eq!(identity(&key).unwrap().public, made.public, "kept");
        // A directory where the file should be cannot be read as one.
        assert!(identity(&dir).is_err());
        std::fs::write(&key, "broken\n").unwrap();
        assert!(identity(&key).is_err());
        assert_eq!(std::fs::read_to_string(&key).unwrap(), "broken\n", "kept");
        let garbled = [0xff, 0xfe, 0x00, 0x80];
        std::fs::write(&key, garbled).unwrap();
        assert!(identity(&key).is_err());
        assert_eq!(std::fs::read(&key).unwrap(), garbled, "kept as it was");
        let mut names: Vec<_> = std::fs::read_dir(dir.join("app"))
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        names.sort();
        assert_eq!(names, ["identity"], "nothing else written");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Every change is on disk at once; a removal that cannot be written changes
    /// nothing: the store keeps what its file keeps.
    #[test]
    fn the_trusted_devices_are_on_disk() {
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
        assert!(t.clear().is_err());
        assert_eq!(t.len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
        t.clear().unwrap();
        assert!(t.is_empty() && TrustFile::load(&path).is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A file a reader has open is replaced all the same (the PC reads `headsets.txt`
    /// and `settings.txt` while the writer replaces them): the reader goes on reading
    /// the old file, and the next open reads the new one.
    #[test]
    fn a_file_open_for_reading_is_replaced() {
        use std::io::Read;
        let dir = temp_dir("open-reader");
        let path = dir.join("headsets.txt");
        write_atomic(&path, b"old\n").unwrap();
        let mut reader = std::fs::File::open(&path).unwrap();
        write_atomic(&path, b"new\n").unwrap();
        write_atomic(&path, b"newer\n").unwrap();
        let mut held = String::new();
        reader.read_to_string(&mut held).unwrap();
        assert_eq!(held, "old\n");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "newer\n");
        drop(reader);
        let names: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, ["headsets.txt"]);
        let _ = std::fs::remove_dir_all(dir);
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
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.ends_with('\n') && text.len() == 2, "{text:?}");
        // A directory in the way: the write fails, and leaves no temporary file.
        std::fs::create_dir(dir.join("busy")).unwrap();
        assert!(write_atomic(&dir.join("busy"), b"x").is_err());
        assert_eq!(names(), ["busy", "settings.txt"]);
        std::fs::remove_dir(dir.join("busy")).unwrap();

        for leftover in [
            "settings.txt.tmp",
            "settings.txt.tmp.12.0",
            "settings.txt.tmp.7.3",
        ] {
            std::fs::write(dir.join(leftover), "half a fi").unwrap();
        }
        // This process's own may be a write under way.
        let own = format!("settings.txt.tmp.{}.5", std::process::id());
        for kept in [
            "settings.txt.tmpx",
            "settings.txt.tmp.12",
            "settings.txt.tmp.x.1",
            "settings.txt.tmp.12.0.bak",
            "other.txt.tmp",
            "settings.txt.old",
            &own,
        ] {
            std::fs::write(dir.join(kept), "").unwrap();
        }
        remove_leftovers(&path);
        let mut kept = vec![
            "other.txt.tmp".to_owned(),
            "settings.txt".into(),
            "settings.txt.old".into(),
            "settings.txt.tmp.12".into(),
            "settings.txt.tmp.12.0.bak".into(),
            "settings.txt.tmp.x.1".into(),
            "settings.txt.tmpx".into(),
            own,
        ];
        kept.sort();
        assert_eq!(names(), kept);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
