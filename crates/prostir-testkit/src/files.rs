//! The keys and the trusted devices of the fakes and of the tools, in their files, as
//! the apps keep them: `identity` (`private public` in hex) and a trust store (a
//! line `key label` each). The apps write theirs atomically; a test's files need not
//! survive a power cut.

use std::io;
use std::ops::Deref;
use std::path::{Path, PathBuf};

use prostir_proto::secure::{Identity, TrustStore};

/// The key pair kept in `path`, made on first use. A file that is there but does not
/// read as a key pair is an error, as in the apps.
pub fn identity(path: &Path) -> io::Result<Identity> {
    match std::fs::read_to_string(path) {
        Ok(text) => Identity::from_text(&text).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("{} is no key pair", path.display()),
            )
        }),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let identity = Identity::generate()?;
            write(path, &identity.to_text())?;
            Ok(identity)
        }
        Err(e) => Err(e),
    }
}

/// Writes `text` to `path`, readable by its owner only, making its directory.
pub fn write(path: &Path, text: &str) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    io::Write::write_all(&mut options.open(path)?, text.as_bytes())
}

/// The devices a fake trusts and the file that keeps them: every change is written at
/// once.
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

    /// Trusts `key`, labelled `label`, as the newest entry.
    pub fn add(&mut self, key: [u8; 32], label: &str) -> io::Result<()> {
        self.store.add(key, label);
        write(&self.path, &self.store.to_text())
    }

    /// Trusts nobody.
    pub fn clear(&mut self) -> io::Result<()> {
        self.store.clear();
        write(&self.path, "")
    }
}
