//! What the PC keeps between runs, with one owner: the settings (`settings.txt`), the
//! set of screens with the rows the headset shows them in (`screens.txt`), the
//! headsets it trusts with all it keeps of each (`headsets.txt`, see [`peers`]) and its
//! find secret (`find_secret`), all plain text in `~/.config/prostir/`.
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
//!   removed on the next start. The files are written in one order, `headsets.txt`
//!   first and `find_secret` last, and a write that fails stops the ones after it
//!   (they are tried again with the next change): `settings.txt` loses the `access`
//!   lines of an earlier build only once `headsets.txt` holds them, and a forgotten
//!   headset's secret changes only once it is forgotten on disk. Nothing of it is
//!   written on the control loop's thread (unless the writer thread could not be
//!   started).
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
use std::time::Duration;

use log::{info, warn};
use prostir_api::Counting;
use prostir_layout::desk::Entry;
use prostir_proto::Codec;
use prostir_proto::discovery::FindSecret;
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
/// How long quitting waits for the files to be written.
const CLOSE_WAIT: Duration = Duration::from_secs(2);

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

/// A file to write (`Some` text) or remove (`None`), and where it comes in the order
/// the files are written in (see the module's notes).
struct Write {
    rank: u8,
    path: PathBuf,
    text: Option<String>,
}

/// The order the files are written in: a file the others depend on first.
mod rank {
    pub const HEADSETS: u8 = 0;
    pub const SETTINGS: u8 = 1;
    pub const SCREENS: u8 = 2;
    pub const FIND_SECRET: u8 = 3;
    /// The files of earlier builds, once `headsets.txt` holds what they did.
    pub const OLD: u8 = 4;
}

/// The writes waiting for the writer thread, the latest of each file.
enum Job {
    Write(Vec<Write>),
    /// Says when everything before it is on disk.
    Sync(Sender<()>),
    /// Holds the writer until the sender is dropped: for the tests that look at what
    /// is on disk before it writes.
    #[cfg(test)]
    Hold(Receiver<()>),
    Stop,
}

/// Writes `text` to `path` so that it survives a crash or a power cut: a whole new
/// file or the old one, never half of either.
fn write_durably(path: &Path, text: &str) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(dir)?;
    prostir_files::write_atomic(path, text.as_bytes())?;
    // The rename itself is kept only once the directory is on disk.
    std::fs::File::open(dir)?.sync_all()
}

/// Removes the file at `path`, for good: gone is gone after a power cut too.
fn remove_durably(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(path) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    }
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    std::fs::File::open(dir)?.sync_all()
}

/// Adds `writes` to those waiting: the latest of each file, in the order of their
/// ranks.
fn merge(waiting: &mut Vec<Write>, writes: Vec<Write>) {
    for w in writes {
        match waiting.iter_mut().find(|o| o.path == w.path) {
            Some(old) => *old = w,
            None => waiting.push(w),
        }
    }
    waiting.sort_by_key(|w| w.rank);
}

/// Writes what waits, in order, up to the first write that fails: that one and those
/// after it keep waiting.
fn write_in_order(waiting: &mut Vec<Write>) {
    let done = waiting
        .iter()
        .take_while(|w| {
            let written = match &w.text {
                Some(text) => write_durably(&w.path, text),
                None => remove_durably(&w.path),
            };
            written
                .inspect_err(|e| warn!("cannot save {}: {e}", w.path.display()))
                .is_ok()
        })
        .count();
    waiting.drain(..done);
}

fn spawn_writer() -> Option<(Sender<Job>, Receiver<()>)> {
    let (tx, jobs) = mpsc::channel::<Job>();
    let (done_tx, done) = mpsc::channel();
    std::thread::Builder::new()
        .name("store-writer".into())
        .spawn(move || {
            let mut stop = false;
            // What is still to write, the latest of each file: a write that failed
            // stays, with those after it, and is tried again with the next job.
            let mut waiting: Vec<Write> = Vec::new();
            while !stop {
                let Ok(first) = jobs.recv() else { break };
                let mut synced = Vec::new();
                let mut next = Some(first);
                while let Some(job) = next.take().or_else(|| jobs.try_recv().ok()) {
                    match job {
                        Job::Write(writes) => merge(&mut waiting, writes),
                        Job::Sync(done) => synced.push(done),
                        #[cfg(test)]
                        Job::Hold(until) => {
                            let _ = until.recv();
                        }
                        Job::Stop => stop = true,
                    }
                }
                write_in_order(&mut waiting);
                for done in synced {
                    let _ = done.send(());
                }
            }
            let _ = done_tx.send(());
        })
        .inspect_err(|e| warn!("no thread to save settings in: {e}"))
        .ok()?;
    Some((tx, done))
}

/// `~/.config/prostir`, where `questmon` was before the rename.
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
    writer: Option<(Sender<Job>, Receiver<()>)>,
}

impl Store {
    /// The store of `dir` (moving the settings of 0.1 over, and the paired headsets of
    /// earlier builds into `headsets.txt`), with what holds for this run only. An
    /// error when the paired headsets or the find secret are there but cannot be read
    /// (see [`peers::load`]).
    pub fn open(dir: Option<PathBuf>, run: Run) -> anyhow::Result<Self> {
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
            writer: None,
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
        }
        self.publish_trust();
        Ok(())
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
    /// used up.
    pub fn new_id(&mut self) -> ScreenId {
        if self.next >= self.reserved {
            self.reserved = self.next + ID_BLOCK;
            self.screens_changed = true;
            self.flush_and_wait();
        }
        let id = ScreenId::saved(self.next);
        self.next += 1;
        id
    }

    /// Writes what changed and waits until it is on disk.
    fn flush_and_wait(&mut self) {
        self.flush();
        if let Some((tx, _)) = &self.writer {
            let (done_tx, done) = mpsc::channel();
            if tx.send(Job::Sync(done_tx)).is_ok() && done.recv_timeout(CLOSE_WAIT).is_err() {
                warn!(
                    "the screens' numbers not saved within {} s",
                    CLOSE_WAIT.as_secs()
                );
            }
        }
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
        Some(changed)
    }

    /// Headset `key` paired, named `name` (none given: `headset`): trusted from now on.
    pub fn pair(&mut self, key: [u8; 32], name: &str) {
        let name = if name.is_empty() { "headset" } else { name };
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
        self.peers.renew(self.find, |k| !in_session(k));
        Some(self.new_find_secret())
    }

    /// Forgets every paired headset; no old find secret stays valid. The new secret.
    pub fn forget_all(&mut self) -> FindSecret {
        info!("forgetting {} paired headset(s)", self.peers.len());
        self.peers.forget_all();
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
        let mut writes = Vec::new();
        let mut write = |rank, name: &str, text: Option<String>| {
            if let Some(dir) = &self.dir {
                writes.push(Write {
                    rank,
                    path: dir.join(name),
                    text,
                });
            }
        };
        if std::mem::take(&mut self.peers_changed) {
            write(rank::HEADSETS, peers::FILE, Some(self.peers.text()));
            for old in std::mem::take(&mut self.old_files) {
                write(rank::OLD, old, None);
            }
        }
        if std::mem::take(&mut self.settings_changed) {
            let text = settings_text(&self.settings, &self.settings_kept);
            write(rank::SETTINGS, "settings.txt", Some(text));
        }
        if std::mem::take(&mut self.screens_changed) {
            let text = screens_text(&self.screens, &self.screens_kept, self.reserved);
            write(rank::SCREENS, "screens.txt", Some(text));
        }
        if std::mem::take(&mut self.find_changed) {
            let text = peers::find_secret_text(&self.find);
            write(rank::FIND_SECRET, peers::FIND_SECRET, Some(text));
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
                let mut waiting = Vec::new();
                merge(&mut waiting, writes);
                write_in_order(&mut waiting);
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

    /// Writes what is left and waits for it (at most [`CLOSE_WAIT`]).
    pub fn close(mut self) {
        self.flush();
        if let Some((tx, done)) = self.writer.take() {
            let _ = tx.send(Job::Stop);
            if done.recv_timeout(CLOSE_WAIT).is_err() {
                warn!("settings not saved within {} s", CLOSE_WAIT.as_secs());
            }
        }
    }
}

#[cfg(test)]
mod tests;
