//! What the PC keeps between runs, with one owner: the settings (`settings.txt`), the
//! set of screens with the rows the headset shows them in (`screens.txt`), the
//! headsets it trusts with all it keeps of each (`headsets.txt`, see [`peers`]), its
//! find secret (`find_secret`) and its key (`identity`), all plain text in its
//! settings directory ([`config_dir`]: `~/.config/prostir/`, `%APPDATA%\prostir\`).
//! Without one (no home directory) nothing is kept: the key and the pairings hold for
//! that run only.
//!
//! - What is kept is what the person wants, not what came out of it: the codec chosen
//!   stays chosen when the graphics card made another one.
//! - Command-line options hold for this run only and are never written (see [`Run`]);
//!   a change made while running is.
//! - Lines this version does not know are kept and written back as they were, so a
//!   newer version run before loses nothing.
//! - A change only marks the file; [`Store::flush`], once a pass of the main loop,
//!   hands the text to a thread of its own that writes it (the latest of each file)
//!   atomically and durably. A crash loses at most that one pass; a half-written file
//!   is a temporary file beside the old one (`<file>.tmp.<process>.<number>`),
//!   removed on the next start. Where one file must not be on disk before another,
//!   it waits for it, and a write that fails holds back only what waits for it (tried
//!   again with the next change): `settings.txt` loses the `access` lines of an
//!   earlier build only once `headsets.txt` holds them, the files of earlier builds go
//!   only then, and a forgotten headset's new find secret is written only once it is
//!   forgotten on disk. A broken `headsets.txt` holds nothing else back. Nothing is
//!   written on the control loop's thread (unless the writer thread could not be
//!   started); it waits for the disk only where the person must hear that a change
//!   was not saved (forgetting a headset, turning its mouse and keyboard off) or a
//!   number must not be given twice.
//! - A change that takes trust away (a headset forgotten, every headset forgotten, a
//!   headset's mouse and keyboard turned off) is marked until `headsets.txt` and the
//!   find secret with it are seen on disk: until then a restart would trust as before.
//!   Quitting waits longer for such a change ([`SECURITY_WAIT`], while the desktop's
//!   worker puts the monitors back, and within a quit signal's time) and says, in the
//!   log and to whoever quits, when it may be lost.
//! - The first start of this version moves the settings of 0.1 over from
//!   `monitors.txt` (and the counter switch from `count`), which stay as they are for
//!   a downgrade to read; 0.1's `count-notice`, and `count` unless it is off, go once
//!   `settings.txt` is there.
//! - Screens are numbered from a counter that never goes back ([`Store::new_id`]):
//!   before the first number of each block of [`ID_BLOCK`] is given out, the end of the
//!   block is written and on disk, so a crash can leave numbers unused but never give
//!   one out twice.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use anyhow::Context as _;
use log::{info, warn};
use prostir_api::Counting;
use prostir_layout::desk::Entry;
use prostir_proto::Codec;
use prostir_proto::discovery::FindSecret;
use prostir_proto::secure::Identity;
use prostir_proto::state::Access;

use crate::displays::MONITORS_NO_LIMITS;
use crate::platform::MonitorSpec;
use crate::screen::ScreenId;

pub mod peers;
mod screens;
mod settings;

pub use peers::{Peers, Trust, TrustView, perm_words};
pub use screens::{LEGACY_LAPTOP, Physical, PhysicalKey, SavedScreens, startup_set};
use screens::{migrate, parse_screens, screens_text};
pub use settings::{Settings, is_word};
use settings::{parse_settings, settings_text};

/// The file format this version writes. 3: clearer text is written only when chosen;
/// 4: the quality too (see `settings::parse_settings`).
const VERSION: u32 = 4;
/// Numbers of screens are reserved this many at a time (see [`Store::new_id`]).
pub const ID_BLOCK: u32 = 16;
/// The first number the counter gives: above every number earlier builds gave out
/// (monitors from 0, window panels 10 to 12, the laptop screen 100), so a new screen
/// never takes a place the headset kept for an old one.
const FIRST_ID: u32 = 101;
/// How long quitting waits for the files to be written, and a change the person must
/// hear of for its file.
#[cfg(not(test))]
const CLOSE_WAIT: Duration = Duration::from_secs(2);
/// The tests wait longer, as they check what is written, not how soon: on a disk that
/// many tests write to at once (Windows CI's), one flush can take over a second, and a
/// file is flushed twice, so the writer can still be at work after two seconds and a
/// test would read the file before it is written.
#[cfg(test)]
const CLOSE_WAIT: Duration = Duration::from_secs(30);
/// How long quitting waits for `headsets.txt` while a change that takes trust away is
/// not seen on disk yet (see [`TrustTaken`]): longer than [`CLOSE_WAIT`], as a slow
/// disk can take seconds to flush, and about as long as the desktop's worker is waited
/// for at the same time (8 s, `main.rs`), so quitting takes hardly longer for it. After
/// a quit signal it ends sooner where the signal's time would run out first (see
/// [`Saving::wait`]).
#[cfg(not(test))]
const SECURITY_WAIT: Duration = Duration::from_secs(10);
/// The tests wait as long as for any other write (see [`CLOSE_WAIT`]); those of the
/// longer wait itself set their own times (`Store::waits`).
#[cfg(test)]
const SECURITY_WAIT: Duration = CLOSE_WAIT;
/// A write that failed is tried again after this, then after twice as long each time
/// up to [`RETRY_LONGEST`], until it is on disk: a full disk made room, a folder put
/// right, without anything else changing.
const RETRY_FIRST: Duration = Duration::from_secs(1);
const RETRY_LONGEST: Duration = Duration::from_secs(60);

/// The video quality the PC offers, Mbit/s per monitor: a quality out of it (written
/// into `settings.txt` by hand, `--bitrate`) holds at its nearest end.
pub const BITRATES: std::ops::RangeInclusive<u32> = 5..=100;

/// Mbit/s for each monitor of 2560x1440 or more over USB while the person did not
/// choose the quality: text on a large monitor stays sharp through a big change (from
/// 34 to 50 dB of the text's PSNR on the first frame of a new 2560x1440 picture against
/// 33 Mbit/s). A cable carries it; more would add little (51 dB at 100), and CBR fills
/// every frame up to its share, while the headset's low-latency decoder says it takes
/// up to 70 Mbit/s.
pub const USB_LARGE: u32 = 60;

/// `mbps` in [`BITRATES`].
pub fn bitrate_in_range(mbps: u32) -> u32 {
    mbps.clamp(*BITRATES.start(), *BITRATES.end())
}

/// What holds for this run only, from the command line: never written.
#[derive(Debug, Clone, Default)]
pub struct Run {
    pub bitrate: Option<u32>,
    pub codec: Option<Codec>,
    pub software: Option<bool>,
    /// Monitors from `-m`: the set until the person changes it in the headset.
    pub screens: Option<SavedScreens>,
}

/// A file's version and the lines this version does not know.
#[derive(Debug, Clone, Default, PartialEq)]
struct Kept {
    version: u32,
    unknown: Vec<String>,
    /// The `access` lines of an earlier build's `settings.txt`, for `headsets.txt`.
    old_access: Vec<String>,
}

impl Kept {
    /// The head of the file: the version (never lower than one that wrote it) and the
    /// unknown lines.
    fn head(&self) -> String {
        let mut text = format!("version {}\n", self.version.max(VERSION));
        for line in &self.unknown {
            text.push_str(line);
            text.push('\n');
        }
        text
    }
}

/// When a paired headset last had a session, and its app then.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Seen {
    /// Seconds since 1970.
    pub at: u64,
    /// The headset app's version (`0.2.0-dev+p6`), as its hello said.
    pub app: String,
}

/// A change that takes trust away from a headset, kept until its files
/// ([`TRUST_FILES`]) are seen on disk: lost, the next start would trust the headset as
/// before (a stolen headset forgotten could connect again).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TrustTaken {
    Forgot([u8; 32]),
    ForgotAll,
    InputOff([u8; 32]),
}

impl std::fmt::Display for TrustTaken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let fingerprint = prostir_proto::secure::fingerprint;
        match self {
            Self::Forgot(key) => write!(f, "forgetting headset {}", fingerprint(key)),
            Self::ForgotAll => f.write_str("forgetting every paired headset"),
            Self::InputOff(key) => write!(
                f,
                "turning the mouse and keyboard off for headset {}",
                fingerprint(key)
            ),
        }
    }
}

/// How long the store waits for the writer thread; kept in the store so that a test
/// can make the waits short and tell them apart.
#[derive(Debug, Clone, Copy)]
struct Waits {
    /// For a file whose change the person must hear of, and at quit ([`CLOSE_WAIT`]).
    change: Duration,
    /// At quit while a change that takes trust away is not seen on disk
    /// ([`SECURITY_WAIT`]).
    security: Duration,
}

/// The files a change that takes trust away is in: `headsets.txt`, and the find secret
/// made anew on forgetting (lost, a forgotten headset could still find the PC, though
/// not connect).
const TRUST_FILES: &[&str] = &[peers::FILE, peers::FIND_SECRET];

/// A file to write (`Some` text) or remove (`None`), and the file it must not be
/// written before (see the module's notes): while that one still waits, this one
/// waits too.
struct Write {
    path: PathBuf,
    text: Option<String>,
    after: Option<PathBuf>,
}

/// The writes waiting for the writer thread, the latest of each file.
enum Job {
    Write(Vec<Write>),
    /// Says whether the files are on disk as last handed over (nothing of them still
    /// waits), once everything before this job was tried.
    Sync(Vec<PathBuf>, Sender<bool>),
    /// Holds the writer until the sender is dropped: for the tests that look at what
    /// is on disk before it writes.
    #[cfg(test)]
    Hold(Receiver<()>),
    Stop,
}

/// Writes `text` to `path` so that it survives a crash or a power cut: a whole new
/// file or the old one, never half of either.
fn write_durably(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    prostir_files::write_atomic(path, text.as_bytes())
}

/// Removes the file at `path`, for good: on Unix gone is gone after a power cut too
/// (on Windows see `prostir_files::sync_dir`).
fn remove_durably(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(path) {
        Ok(()) => prostir_files::sync_dir(path),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

/// Adds `writes` to those waiting: the latest text of each file. A file that had to
/// wait for another still does (its text written later is no more complete than the
/// one before: the `settings.txt` without the `access` lines of an earlier build).
fn merge(waiting: &mut Vec<Write>, writes: Vec<Write>) {
    for w in writes {
        match waiting.iter_mut().find(|o| o.path == w.path) {
            Some(old) => {
                let after = w.after.or_else(|| old.after.take());
                *old = Write { after, ..w };
            }
            None => waiting.push(w),
        }
    }
    // A file another waits for comes first (one only ever waits for a file that waits
    // for none).
    waiting.sort_by_key(|w| w.after.is_some());
}

/// Writes what waits: each file once the one it waits for is on disk. What fails, and
/// what waits for it, stays to be tried again with the next job.
fn write_waiting(waiting: &mut Vec<Write>) {
    let mut kept: Vec<PathBuf> = Vec::new();
    waiting.retain(|w| {
        let blocked = w.after.as_ref().is_some_and(|a| kept.contains(a));
        let written = !blocked
            && match &w.text {
                Some(text) => write_durably(&w.path, text),
                None => remove_durably(&w.path),
            }
            .inspect_err(|e| warn!("cannot save {}: {e}", w.path.display()))
            .is_ok();
        if !written {
            kept.push(w.path.clone());
        }
        !written
    });
}

/// Whether nothing of `paths` waits.
fn on_disk(waiting: &[Write], paths: &[PathBuf]) -> bool {
    !waiting.iter().any(|w| paths.contains(&w.path))
}

fn spawn_writer() -> Option<(Sender<Job>, Receiver<()>)> {
    let (tx, jobs) = mpsc::channel::<Job>();
    let (done_tx, done) = mpsc::channel();
    std::thread::Builder::new()
        .name("store-writer".into())
        .spawn(move || {
            let mut stop = false;
            // What is still to write, the latest of each file: a write that failed
            // stays, with those that wait for it, and is tried again with the next
            // job or after a pause that grows.
            let mut waiting: Vec<Write> = Vec::new();
            let mut retry = RETRY_FIRST;
            while !stop {
                let first = if waiting.is_empty() {
                    retry = RETRY_FIRST;
                    match jobs.recv() {
                        Ok(job) => Some(job),
                        Err(_) => break,
                    }
                } else {
                    match jobs.recv_timeout(retry) {
                        Ok(job) => Some(job),
                        Err(mpsc::RecvTimeoutError::Timeout) => {
                            retry = (retry * 2).min(RETRY_LONGEST);
                            None
                        }
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                };
                let mut synced = Vec::new();
                let mut next = first;
                while let Some(job) = next.take().or_else(|| jobs.try_recv().ok()) {
                    match job {
                        Job::Write(writes) => merge(&mut waiting, writes),
                        Job::Sync(paths, done) => synced.push((paths, done)),
                        #[cfg(test)]
                        Job::Hold(until) => {
                            let _ = until.recv();
                        }
                        Job::Stop => stop = true,
                    }
                }
                write_waiting(&mut waiting);
                for (paths, done) in synced {
                    let _ = done.send(on_disk(&waiting, &paths));
                }
            }
            let _ = done_tx.send(());
        })
        .inspect_err(|e| warn!("no thread to save settings in: {e}"))
        .ok()?;
    Some((tx, done))
}

/// The PC's settings directory, the one place for everything Prostir keeps of this
/// user: `prostir` in the platform's per-user settings (`~/.config/prostir`, where
/// `questmon` was before the rename; `%APPDATA%\prostir`). None without a home
/// directory.
pub fn config_dir() -> Option<PathBuf> {
    let base = crate::platform::config_home()?;
    let dir = base.join("prostir");
    let old = base.join("questmon");
    if !dir.exists() && old.exists() {
        let _ = std::fs::rename(&old, &dir);
    }
    Some(dir)
}

/// Prostir never ran for this user (nothing of it in `dir`, `~/.config/prostir`): not
/// its settings, its screens, the settings of 0.1, its key or a paired headset.
pub fn first_start(dir: &Path) -> bool {
    [
        "settings.txt",
        "screens.txt",
        "monitors.txt",
        "identity",
        peers::FILE,
        peers::OLD_TRUST,
    ]
    .iter()
    .all(|name| !dir.join(name).exists())
}

/// The settings, the set of screens and the paired headsets, owned by the main loop.
pub struct Store {
    /// `~/.config/prostir`; none: nothing is saved (no home directory).
    dir: Option<PathBuf>,
    settings: Settings,
    settings_kept: Kept,
    screens: SavedScreens,
    screens_kept: Kept,
    /// The next number to give, and the end of the block reserved on disk.
    next: u32,
    reserved: u32,
    run: Run,
    settings_changed: bool,
    screens_changed: bool,
    /// The headsets the PC trusts (`headsets.txt`).
    peers: Peers,
    peers_changed: bool,
    /// The files of earlier builds that `headsets.txt` takes the place of, removed
    /// once it is written.
    old_files: Vec<&'static str>,
    /// The PC's find secret (`find_secret`).
    find: FindSecret,
    find_changed: bool,
    /// Who is trusted and which find secrets are valid, for the threads that set
    /// connections up and answer queries: replaced on every change of either.
    trust: Arc<Trust>,
    /// The PC's key (`identity`), made on the first start and never replaced.
    identity: Arc<Identity>,
    /// `settings.txt` still has the `access` lines of an earlier build on disk: it is
    /// written without them only once `headsets.txt` holds them.
    settings_after_headsets: bool,
    writer: Option<(Sender<Job>, Receiver<()>)>,
    /// Without the writer thread (it could not be started): what is still to write,
    /// written here.
    waiting: Vec<Write>,
    /// The changes that take trust away and are not seen on disk yet, oldest first.
    trust_taken: Vec<TrustTaken>,
    waits: Waits,
}

impl Store {
    /// The store of `dir` (moving the settings of 0.1 over, and the paired headsets of
    /// earlier builds into `headsets.txt`), with what holds for this run only. An
    /// error when the paired headsets or the find secret are there but cannot be read
    /// (see [`peers::load`]).
    pub fn open(dir: Option<PathBuf>, run: Run) -> anyhow::Result<Self> {
        let identity = match &dir {
            Some(dir) => {
                let path = dir.join("identity");
                // A write cut short leaves its temporary file; the real one is whole.
                prostir_files::remove_leftovers(&path);
                prostir_files::identity(&path).context("cannot load the PC's key")?
            }
            None => Identity::generate().context("cannot make a key for the PC")?,
        };
        info!(
            "PC key {}",
            prostir_proto::secure::fingerprint(&identity.public)
        );
        let find = prostir_proto::discovery::new_secret();
        let mut store = Self {
            dir,
            settings: Settings::default(),
            settings_kept: Kept::default(),
            screens: SavedScreens::default(),
            screens_kept: Kept::default(),
            next: FIRST_ID,
            reserved: FIRST_ID,
            run,
            settings_changed: false,
            screens_changed: false,
            peers: Peers::default(),
            peers_changed: false,
            old_files: Vec::new(),
            find,
            find_changed: false,
            trust: Arc::new(Trust::new(TrustView::of(&Peers::default(), find))),
            identity: Arc::new(identity),
            settings_after_headsets: false,
            writer: None,
            waiting: Vec::new(),
            trust_taken: Vec::new(),
            waits: Waits {
                change: CLOSE_WAIT,
                security: SECURITY_WAIT,
            },
        };
        store.load();
        store.load_peers()?;
        store.writer = store.dir.as_ref().and_then(|_| spawn_writer());
        Ok(store)
    }

    /// The paired headsets and the find secret, with the `access` lines of an earlier
    /// build's `settings.txt` (gone from it once `headsets.txt` has them).
    fn load_peers(&mut self) -> anyhow::Result<()> {
        if let Some(dir) = self.dir.clone() {
            let loaded = peers::load(&dir)?;
            self.peers = loaded.peers;
            self.peers_changed = loaded.write;
            self.old_files = loaded.old_files;
            self.find = peers::load_find_secret(&dir.join(peers::FIND_SECRET))?;
        }
        let old_access = std::mem::take(&mut self.settings_kept.old_access);
        for line in &old_access {
            self.peers_changed |= self.peers.take_old_access(line);
        }
        if !old_access.is_empty() {
            info!("the rights of the paired headsets move from settings.txt to headsets.txt");
            self.settings_changed = true;
            self.settings_after_headsets = true;
        }
        self.publish_trust();
        Ok(())
    }

    /// The PC's key, for the threads that set connections up.
    pub fn identity(&self) -> Arc<Identity> {
        Arc::clone(&self.identity)
    }

    /// Who is trusted now, for the threads that set connections up and answer
    /// queries.
    pub fn trust(&self) -> Arc<Trust> {
        Arc::clone(&self.trust)
    }

    fn publish_trust(&self) {
        self.trust.replace(TrustView::of(&self.peers, self.find));
    }

    /// A number for a new screen, never given before: from the block reserved on disk,
    /// reserving the next block (and waiting until that is written) when this one is
    /// used up. A block that could not be written is reserved again for the next
    /// number: the numbers given meanwhile are the only ones a crash could give twice.
    pub fn new_id(&mut self) -> ScreenId {
        if self.next >= self.reserved {
            self.reserved = self.next + ID_BLOCK;
            self.screens_changed = true;
            if !self.saved(&["screens.txt"]) {
                warn!("the screens' numbers are not saved: tried again for the next one");
                self.reserved = self.next + 1;
            }
        }
        let id = ScreenId::saved(self.next);
        self.next += 1;
        id
    }

    /// Writes what changed and waits (at most [`CLOSE_WAIT`]) until the files `names`
    /// are on disk as they are now: whether they are. Without a directory there is
    /// nothing to write, and so nothing missing.
    fn saved(&mut self, names: &[&str]) -> bool {
        self.flush();
        let Some(dir) = &self.dir else {
            return true;
        };
        let paths: Vec<PathBuf> = names.iter().map(|n| dir.join(n)).collect();
        let saved = match &self.writer {
            None => on_disk(&self.waiting, &paths),
            Some((tx, _)) => {
                let (done_tx, done) = mpsc::channel();
                tx.send(Job::Sync(paths, done_tx)).is_ok()
                    && done.recv_timeout(self.waits.change).unwrap_or_else(|_| {
                        warn!(
                            "{} not saved within {} s",
                            names.join(", "),
                            self.waits.change.as_secs()
                        );
                        false
                    })
            }
        };
        // Everything changed so far was handed over just above: what took trust away
        // is on disk with it.
        if saved && names == TRUST_FILES {
            self.trust_taken.clear();
        }
        saved
    }

    /// Whether every change that took trust away is seen on disk (see [`TrustTaken`]),
    /// as the last wait for its files found it, without waiting again.
    pub fn trust_saved(&self) -> bool {
        self.trust_taken.is_empty()
    }

    /// Writes what changed and waits (at most [`CLOSE_WAIT`]) until `headsets.txt` and
    /// the find secret are on disk: whether they are. For a change the person must hear
    /// failed (a forgotten headset trusted again at the next start, or still able to
    /// find the PC with the old find secret; its mouse and keyboard on again).
    pub fn headsets_saved(&mut self) -> bool {
        self.saved(TRUST_FILES)
    }

    fn load(&mut self) {
        let Some(dir) = self.dir.clone() else { return };
        // A write cut short leaves its temporary file; the real one is whole.
        // 0.1 wrote `monitors.txt` the same way.
        for name in [
            "settings.txt",
            "screens.txt",
            peers::FILE,
            peers::FIND_SECRET,
            peers::OLD_TRUST,
            peers::OLD_OWED,
            "monitors.txt",
        ] {
            prostir_files::remove_leftovers(&dir.join(name));
        }
        let read = |name: &str| std::fs::read_to_string(dir.join(name)).ok();
        let (settings, screens) = (read("settings.txt"), read("screens.txt"));
        if settings.is_none() && screens.is_none() {
            // 0.1's counter switch had a file of its own, written only when the person
            // used it, and 0.1 counted until turned off: so on was no answer to the
            // question, and only an off stays (no, and not asked again), also where
            // 0.1 kept no monitors.
            let count = if read("count").is_some_and(|t| t.trim() == "off") {
                Counting::No
            } else {
                Counting::Unasked
            };
            // A first start: nothing to move over.
            let Some(old) = read("monitors.txt") else {
                self.settings.count = count;
                self.settings_changed = count == Counting::No;
                return;
            };
            (self.settings, self.screens) = migrate(&old);
            self.settings.count = count;
            info!("settings moved over from monitors.txt");
            self.settings_changed = true;
            self.screens_changed = !self.screens.specs.is_empty();
            self.start_counter(None);
            return;
        }
        if let Some(text) = settings {
            (self.settings, self.settings_kept) = parse_settings(&text);
            // The answer is in settings.txt now: 0.1's notice of the counter goes, and
            // its switch too, but for an off, kept so that a downgrade to 0.1 (which
            // counts until turned off) does not count again.
            let _ = std::fs::remove_file(dir.join("count-notice"));
            if read("count").is_some_and(|t| t.trim() != "off") {
                let _ = std::fs::remove_file(dir.join("count"));
            }
        }
        let mut next = None;
        if let Some(text) = screens {
            let (set, kept, counter) = parse_screens(&text);
            next = counter;
            if set.specs.is_empty() && counter.is_none() {
                // Nothing in it could be read: kept aside, so the next write does not
                // wipe out what went wrong.
                warn!("screens.txt has no monitor in it; kept as screens.txt.bad");
                let _ = std::fs::copy(dir.join("screens.txt"), dir.join("screens.txt.bad"));
            } else {
                (self.screens, self.screens_kept) = (set, kept);
            }
        }
        self.start_counter(next);
    }

    /// The counter goes on above every number saved and every number the file says may
    /// have been given out (`saved`), and never below [`FIRST_ID`].
    fn start_counter(&mut self, saved: Option<u32>) {
        let above = self.screens.highest().map_or(0, |n| n + 1);
        self.next = saved.unwrap_or(0).max(above).max(FIRST_ID);
        self.reserved = self.next;
    }

    /// The settings that hold now: as saved, but for what the command line says for
    /// this run.
    pub fn wanted(&self) -> Settings {
        Settings {
            bitrate: bitrate_in_range(self.run.bitrate.unwrap_or(self.settings.bitrate)),
            bitrate_chosen: self.settings.bitrate_chosen || self.run.bitrate.is_some(),
            codec: self.run.codec.unwrap_or(self.settings.codec),
            software: self.run.software.unwrap_or(self.settings.software),
            ..self.settings.clone()
        }
    }

    /// Changes settings the command line has no say in.
    pub fn change(&mut self, change: impl FnOnce(&mut Settings)) {
        let before = self.settings.clone();
        change(&mut self.settings);
        self.settings_changed |= self.settings != before;
    }

    /// The headsets the PC trusts.
    pub fn peers(&self) -> &Peers {
        &self.peers
    }

    /// The role and rights of the headset with key `key`.
    pub fn access_of(&self, key: &[u8; 32]) -> Access {
        self.peers.access_of(key)
    }

    /// The input right of paired headset `key`, as the person at the PC chose it:
    /// kept in its `access` line. `None` for a headset not paired or whose line is
    /// mistyped, which stays as it was for the person to put right; else whether it
    /// changed.
    pub fn set_input(&mut self, key: &[u8; 32], on: bool) -> Option<bool> {
        let changed = self.peers.set_input(key, on)?;
        self.peers_changed |= changed;
        match (changed, on) {
            // Turned on again, a restart that lost turning it off loses nothing.
            (true, true) => self
                .trust_taken
                .retain(|t| *t != TrustTaken::InputOff(*key)),
            (true, false) => self.trust_taken.push(TrustTaken::InputOff(*key)),
            // Asked again, a change still not on disk stays marked.
            (false, _) => {}
        }
        Some(changed)
    }

    /// Headset `key` paired, named `name` (none given: `headset`): trusted from now on.
    pub fn pair(&mut self, key: [u8; 32], name: &str) {
        let name = if name.is_empty() { "headset" } else { name };
        // A forget of it not on disk stays marked: a restart that lost both would bring
        // back its old line, with rights the person was not asked about again.
        if self.peers.pair(key, name) {
            self.peers_changed = true;
            self.publish_trust();
        }
    }

    /// Forgets paired headset `key`: trusted no more, and nothing of it kept. It can no
    /// longer find the PC either: the find secret is made anew, and the one before
    /// stays valid for each headset still trusted that `in_session` says has no
    /// session (the new one reaches those in a session now). The new secret; none
    /// when `key` was not paired.
    pub fn forget(
        &mut self,
        key: &[u8; 32],
        in_session: impl Fn(&[u8; 32]) -> bool,
    ) -> Option<FindSecret> {
        if !self.peers.forget(key) {
            return None;
        }
        info!("forgot headset {}", prostir_proto::secure::fingerprint(key));
        self.trust_taken.push(TrustTaken::Forgot(*key));
        self.peers.renew(self.find, |k| !in_session(k));
        Some(self.new_find_secret())
    }

    /// Forgets every paired headset; no old find secret stays valid. The new secret.
    pub fn forget_all(&mut self) -> FindSecret {
        info!("forgetting {} paired headset(s)", self.peers.len());
        self.peers.forget_all();
        self.trust_taken.push(TrustTaken::ForgotAll);
        self.new_find_secret()
    }

    fn new_find_secret(&mut self) -> FindSecret {
        self.find = prostir_proto::discovery::new_secret();
        self.peers_changed = true;
        self.find_changed = true;
        self.publish_trust();
        info!(
            "a new find secret: a forgotten headset can no longer find this PC ({} old \
             one(s) still valid for headsets not connected)",
            self.peers.secrets(self.find).stale().len()
        );
        self.find
    }

    /// The find secret now.
    pub fn find_secret(&self) -> FindSecret {
        self.find
    }

    /// Headset `key` got the current find secret in its session: the older one it had
    /// is valid no more.
    pub fn gave_find_secret(&mut self, key: &[u8; 32]) {
        if self.peers.gave_find_secret(key) {
            info!(
                "headset {} has the current find secret now",
                prostir_proto::secure::fingerprint(key)
            );
            self.peers_changed = true;
            self.publish_trust();
        }
    }

    /// Video quality chosen while running: from now on it holds, over the command line.
    pub fn set_bitrate(&mut self, mbps: u32) {
        self.run.bitrate = None;
        self.change(|s| {
            s.bitrate = mbps;
            s.bitrate_chosen = true;
        });
    }

    /// How to encode, chosen in the headset menu: it holds from now on, over the
    /// command line.
    pub fn set_encoding(&mut self, bitrate: u32, sharp: bool, codec: Codec, software: bool) {
        self.run.bitrate = None;
        self.run.codec = None;
        self.run.software = None;
        self.change(|s| {
            // Chosen when it changes: a headset that sends what it shows changes
            // nothing.
            if bitrate != s.bitrate {
                s.bitrate = bitrate;
                s.bitrate_chosen = true;
            }
            s.choose_clear_text(sharp);
            s.codec = codec;
            s.software = software;
        });
    }

    /// Starts this run with `monitors` from the command line, if any (see
    /// [`startup_set`]).
    pub fn start_with(&mut self, monitors: &[MonitorSpec]) {
        match startup_set(&self.screens, monitors) {
            Some(set) if !monitors.is_empty() => self.run.screens = Some(set),
            // The first one: kept once it changes.
            Some(set) => self.screens = set,
            None => {}
        }
    }

    /// The set of monitors this run: the saved one, or the one from the command line.
    pub fn screens(&self) -> &SavedScreens {
        self.run.screens.as_ref().unwrap_or(&self.screens)
    }

    /// The set as it is now. `chosen`: the person changed which monitors there are,
    /// so it is saved even when the run started with monitors from the command line;
    /// otherwise a change to a set from the command line stays in this run.
    pub fn set_screens(&mut self, set: SavedScreens, chosen: bool) {
        if chosen {
            self.run.screens = None;
        }
        match &mut self.run.screens {
            Some(run) => *run = set,
            None => {
                self.screens_changed |= self.screens != set;
                self.screens = set;
            }
        }
    }

    /// Paired headset `key` has a session now, or its session ended: seen now, with
    /// its app (`app`, from its hello; none keeps the one known). One not paired (it
    /// was forgotten meanwhile) is not kept.
    pub fn headset_seen(&mut self, key: &[u8; 32], at: u64, app: Option<&str>) {
        self.peers_changed |= self.peers.seen(key, at, app);
    }

    /// When headset `key` last had a session, and its app then, if known.
    pub fn last_seen(&self, key: &[u8; 32]) -> Option<&Seen> {
        self.peers.last_seen(key)
    }

    /// Hands what changed to the writer thread.
    pub fn flush(&mut self) {
        let Some(dir) = &self.dir else {
            // Nothing is kept between runs: nothing a restart could undo.
            self.trust_taken.clear();
            self.peers_changed = false;
            self.settings_changed = false;
            self.screens_changed = false;
            self.find_changed = false;
            return;
        };
        let headsets = dir.join(peers::FILE);
        let mut writes = Vec::new();
        let mut write = |name: &str, text: Option<String>, after: Option<&PathBuf>| {
            writes.push(Write {
                path: dir.join(name),
                text,
                after: after.cloned(),
            });
        };
        if std::mem::take(&mut self.peers_changed) {
            write(peers::FILE, Some(self.peers.text()), None);
        }
        // Only once `headsets.txt` holds what they did (it may be on disk already).
        for old in std::mem::take(&mut self.old_files) {
            write(old, None, Some(&headsets));
        }
        if std::mem::take(&mut self.settings_changed) {
            let text = settings_text(&self.settings, &self.settings_kept);
            let after = std::mem::take(&mut self.settings_after_headsets).then_some(&headsets);
            write("settings.txt", Some(text), after);
        }
        if std::mem::take(&mut self.screens_changed) {
            let text = screens_text(&self.screens, &self.screens_kept, self.reserved);
            write("screens.txt", Some(text), None);
        }
        // A new secret only once the headset it was made for is forgotten on disk.
        if std::mem::take(&mut self.find_changed) {
            let text = peers::find_secret_text(&self.find);
            write(peers::FIND_SECRET, Some(text), Some(&headsets));
        }
        if writes.is_empty() {
            return;
        }
        match &self.writer {
            Some((tx, _)) => {
                let _ = tx.send(Job::Write(writes));
            }
            // Without the thread, here and now.
            None => {
                merge(&mut self.waiting, writes);
                write_waiting(&mut self.waiting);
            }
        }
    }

    /// Holds the writer thread until the sender returned is dropped.
    #[cfg(test)]
    fn hold_writer(&self) -> Sender<()> {
        let (tx, rx) = mpsc::channel();
        if let Some((writer, _)) = &self.writer {
            let _ = writer.send(Job::Hold(rx));
        }
        tx
    }

    /// Writes what is left and waits for it (see [`Saving::wait`]): whether every
    /// change that took trust away is on disk.
    pub fn close(self) -> bool {
        self.closing().wait(None)
    }

    /// Hands what is left to the writer thread and tells it to end, without waiting:
    /// the caller waits with [`Saving::wait`], meanwhile doing what else quitting
    /// takes.
    pub fn closing(mut self) -> Saving {
        let started = Instant::now();
        self.flush();
        let files = self
            .dir
            .as_ref()
            .map(|d| TRUST_FILES.iter().map(|n| d.join(n)).collect::<Vec<_>>());
        let mut saving = Saving {
            done: None,
            headsets: None,
            trust_taken: std::mem::take(&mut self.trust_taken),
            started,
            waits: self.waits,
        };
        match (self.writer.take(), files) {
            (Some((tx, done)), Some(paths)) => {
                // Asked before the end, so the answer comes from the writer's last
                // pass.
                if !saving.trust_taken.is_empty() {
                    let (synced_tx, synced) = mpsc::channel();
                    if tx.send(Job::Sync(paths, synced_tx)).is_ok() {
                        saving.headsets = Some(synced);
                    }
                }
                let _ = tx.send(Job::Stop);
                saving.done = Some(done);
            }
            // Written here and now (no writer thread) or not at all (no directory).
            (_, paths) => {
                if paths.is_none_or(|p| on_disk(&self.waiting, &p)) {
                    saving.trust_taken.clear();
                }
            }
        }
        saving
    }
}

/// The store's last writes at quit, handed to the writer thread (see
/// [`Store::closing`]).
#[must_use = "quitting waits for the last writes"]
pub struct Saving {
    /// Says the writer thread has ended; none without one.
    done: Option<Receiver<()>>,
    /// Says whether `headsets.txt` and the find secret are on disk, asked for while a
    /// change that takes trust away is not seen there.
    headsets: Option<Receiver<bool>>,
    trust_taken: Vec<TrustTaken>,
    started: Instant,
    waits: Waits,
}

impl Saving {
    /// Waits until the writer thread has written what is left: at most
    /// [`CLOSE_WAIT`] from [`Store::closing`], or [`SECURITY_WAIT`] while a change
    /// that takes trust away is not seen on disk, and never past `by` (a quit signal's
    /// time is up then). Whether every such change is on disk; the log names each that
    /// may be lost, written out before this returns.
    pub fn wait(mut self, by: Option<Instant>) -> bool {
        let wait = if self.trust_taken.is_empty() {
            self.waits.change
        } else {
            self.waits.security
        };
        let until = by.map_or(self.started + wait, |by| by.min(self.started + wait));
        if let Some(synced) = self.headsets.take() {
            let left = until.saturating_duration_since(Instant::now());
            if synced.recv_timeout(left) == Ok(true) {
                self.trust_taken.clear();
            }
        }
        if let Some(done) = self.done.take() {
            let left = until.saturating_duration_since(Instant::now());
            if done.recv_timeout(left).is_err() {
                warn!("settings not saved within {} s", wait.as_secs());
            }
        }
        for change in &self.trust_taken {
            warn!("not saved, so a restart may undo it: {change}");
        }
        // Out before whatever may end the process next.
        log::logger().flush();
        self.trust_taken.is_empty()
    }
}

#[cfg(test)]
mod tests;
