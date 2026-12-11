//! `headsets.txt`: the headsets this PC trusts, one record each, kept by the store
//! (the control loop owns it, the store's writer thread alone writes it).
//!
//! ```text
//! version 4
//! paired KEY NAME
//! access KEY main input mic
//! seen KEY SECONDS APP
//! owed KEY SECRET WHEN
//! ```
//!
//! KEY is the headset's whole key in hex. `paired` makes the headset trusted, named as
//! it was paired (the rest of the line); its other lines are optional: its role and
//! rights (no line: [`UNLISTED`]), when it last had a session and its app then, and the
//! find secret it still has when it is not the current one (WHEN grows with each new
//! secret, see [`Peers::renew`]). The records are in the order the headsets paired.
//!
//! - A line about a key without a `paired` line is left out: a headset that is not
//!   trusted has no rights, no time and no secret. So forgetting a headset is one
//!   write of one file, which a crash leaves done or not done, never half.
//! - An `access` line with a word that is no role or right makes that headset a guest
//!   with no rights, and stays as it was for the person to put right.
//! - Lines this version does not know are kept: one about a paired headset (`WORD KEY
//!   ...`) with that headset (and gone when it is forgotten), any other at the top.
//! - Before this file held everything (earlier builds of 0.2, and 0.1), the trusted
//!   headsets were in `paired_headsets` (`KEY NAME`), the secrets owed in
//!   `find_secret_owed` (`KEY SECRET WHEN`), the rights as `access` lines in
//!   `settings.txt` and this file had only `seen` lines and no version. Such a file is
//!   read with those (see [`load`]); the store writes it whole, then `settings.txt`
//!   without its `access` lines, then removes the old files.
//!
//! The setup of a connection and the answers to discovery queries run on threads of
//! their own: they read a [`TrustView`], a copy of who is trusted and which find
//! secrets are valid, that the store replaces whole on every change ([`Trust`]).

// The find secrets owed here are what discovery answers by (see `crate::find`): no
// index or slice that can panic, as there. The tests index freely.
#![cfg_attr(not(test), warn(clippy::indexing_slicing))]

use std::fmt::Write as _;
use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use anyhow::Result;
use log::{debug, warn};
use prostir_proto::discovery::FindSecret;
use prostir_proto::secure::{from_hex, low_order, to_hex};
use prostir_proto::state::{Access, perms, role};

use super::{Kept, Seen};
use crate::find::{STALE_KEPT, Secrets};

/// The file of the paired headsets, in the PC's settings directory.
pub const FILE: &str = "headsets.txt";
/// The files earlier builds kept the trusted headsets and the secrets owed in.
pub const OLD_TRUST: &str = "paired_headsets";
pub const OLD_OWED: &str = "find_secret_owed";

/// The role and rights of a paired headset without an `access` line: the main one,
/// with the microphone, changes and private things. Not the mouse and keyboard nor the
/// clipboard, which the person at the PC allows for each headset. Named one by one, so
/// a right added later is off for such a headset until someone decides otherwise.
pub const UNLISTED: Access = Access {
    role: role::MAIN,
    perms: perms::MIC | perms::CHANGES | perms::PRIVATE,
};

/// Rights a headset without a line does not have, as decided for each (the test that
/// every right is decided reads it).
#[cfg(test)]
pub const NOT_UNLISTED: u32 = perms::INPUT | perms::CLIPBOARD;

/// No right at all: a headset whose `access` line has a word that is no role or right.
const NO_RIGHTS: Access = Access {
    role: role::GUEST,
    perms: 0,
};

/// The words of rights in `access` lines.
const PERMS: [(&str, u32); 5] = [
    ("input", perms::INPUT),
    ("mic", perms::MIC),
    ("clipboard", perms::CLIPBOARD),
    ("changes", perms::CHANGES),
    ("private", perms::PRIVATE),
];

/// Words of rights there are no more (the camera, never used): still read in a line.
const RETIRED_PERM_WORDS: [&str; 1] = ["camera"];

/// The words of the rights in `perms`, as `access` lines write them.
pub fn perm_words(perms: u32) -> Vec<String> {
    PERMS
        .iter()
        .filter(|(_, bit)| perms & bit != 0)
        .map(|(word, _)| (*word).to_owned())
        .collect()
}

/// A key as the lines name it: 64 hex digits, either case. Not a key of low order
/// ([`low_order`]), which no headset has: a line with one is about no headset, and
/// such a key is never trusted.
fn key_of(word: &str) -> Option<[u8; 32]> {
    from_hex(word).filter(|key| !low_order(key))
}

/// The words of an `access` line after its key: the role and rights, or `None` for a
/// word that is no role or right (a typo), which gives that headset no rights at all,
/// never every right as a headset without a line has.
fn parse_rights<'a>(mut words: impl Iterator<Item = &'a str>) -> Option<Access> {
    let role = match words.next() {
        Some("main") => role::MAIN,
        Some("guest") => role::GUEST,
        _ => return None,
    };
    let mut perms = 0;
    for w in words {
        match PERMS.iter().find(|(name, _)| *name == w) {
            Some((_, bit)) => perms |= bit,
            // Lines written before the right went: read, giving nothing, and not
            // written again.
            None if RETIRED_PERM_WORDS.contains(&w) => {}
            None => return None,
        }
    }
    Some(Access { role, perms })
}

fn access_text(text: &mut String, key: &str, a: Access) {
    let role = if a.is_main() { "main" } else { "guest" };
    let _ = write!(text, "access {key} {role}");
    for (name, bit) in PERMS {
        if a.may(bit) {
            text.push(' ');
            text.push_str(name);
        }
    }
    text.push('\n');
}

/// A name as a line holds it: one line, no space around it.
fn clean_name(name: &str) -> String {
    name.replace(['\n', '\r'], " ").trim().to_owned()
}

/// One paired headset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Peer {
    pub key: [u8; 32],
    /// As it was paired (empty: none given).
    pub name: String,
    /// Its `access` line, if it has one.
    access: Option<Access>,
    /// Its `access` lines with a word that is no role or right, as they were: while
    /// there is one, it has no rights.
    mistyped: Vec<String>,
    seen: Option<Seen>,
    /// The find secret it still has, not the current one, and when that stopped being
    /// current.
    owed: Option<(FindSecret, u64)>,
    /// Lines about it of a newer version, as they were.
    newer: Vec<String>,
}

impl Peer {
    fn new(key: [u8; 32], name: &str) -> Self {
        Self {
            key,
            name: clean_name(name),
            access: None,
            mistyped: Vec::new(),
            seen: None,
            owed: None,
            newer: Vec::new(),
        }
    }

    /// Its role and rights.
    fn access(&self) -> Access {
        if self.mistyped.is_empty() {
            self.access.unwrap_or(UNLISTED)
        } else {
            NO_RIGHTS
        }
    }

    /// Takes in a line about it (not `paired`): the line was known, or kept as a
    /// newer version's.
    fn take(&mut self, word: &str, line: &str, mut rest: std::str::SplitWhitespace<'_>) {
        match word {
            "access" => match parse_rights(rest) {
                Some(a) => self.access = Some(a),
                None => {
                    warn!(
                        "{FILE}: \"{line}\" has a word that is no role or right: that \
                         headset gets no rights until it is put right"
                    );
                    self.mistyped.push(line.to_owned());
                }
            },
            "seen" => {
                // A line that does not read is left out.
                let at = rest.next().and_then(|at| at.parse().ok());
                if let Some(at) = at {
                    let app = rest.next().unwrap_or_default().to_owned();
                    self.seen = Some(Seen { at, app });
                }
            }
            "owed" => {
                // Read leniently: a line that does not read is left out (that headset
                // then finds the PC by its last address until its next session).
                if let Some(secret) = rest.next().and_then(from_hex::<32>) {
                    let made = rest.next().and_then(|m| m.parse().ok()).unwrap_or(0);
                    self.owed = Some((secret, made));
                }
            }
            _ => self.newer.push(line.to_owned()),
        }
    }

    fn write(&self, text: &mut String) {
        let key = to_hex(&self.key);
        if self.name.is_empty() {
            let _ = writeln!(text, "paired {key}");
        } else {
            let _ = writeln!(text, "paired {key} {}", self.name);
        }
        if let Some(a) = self.access {
            access_text(text, &key, a);
        }
        for line in &self.mistyped {
            text.push_str(line);
            text.push('\n');
        }
        if let Some(seen) = &self.seen {
            let app: String = seen.app.chars().filter(|c| !c.is_whitespace()).collect();
            if app.is_empty() {
                let _ = writeln!(text, "seen {key} {}", seen.at);
            } else {
                let _ = writeln!(text, "seen {key} {} {app}", seen.at);
            }
        }
        if let Some((secret, made)) = &self.owed {
            let _ = writeln!(text, "owed {key} {} {made}", to_hex(secret));
        }
        for line in &self.newer {
            text.push_str(line);
            text.push('\n');
        }
    }
}

/// The paired headsets, in the order they paired, and what else the file held.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Peers {
    list: Vec<Peer>,
    kept: Kept,
}

/// The lines of a file, sorted: those that make a headset trusted, those about one,
/// and the rest.
#[derive(Default)]
struct Lines {
    kept: Kept,
    paired: Vec<([u8; 32], String)>,
    about: Vec<String>,
}

impl Lines {
    fn read(text: &str) -> Self {
        let mut lines = Self::default();
        for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
            let mut words = line.split_whitespace();
            let word = words.next().unwrap_or_default();
            let key = words.next().and_then(key_of);
            match (word, key) {
                ("version", _) => {
                    let value = line.split_once(' ').map_or("", |(_, v)| v.trim());
                    match value.parse() {
                        Ok(v) => lines.kept.version = v,
                        Err(_) => lines.kept.unknown.push(line.to_owned()),
                    }
                }
                ("paired", Some(key)) => {
                    // The name is the rest of the line, spaces and all.
                    let name = line
                        .split_once(' ')
                        .and_then(|(_, rest)| rest.trim_start().split_once(' '))
                        .map_or("", |(_, name)| name);
                    lines.paired.push((key, name.to_owned()));
                }
                (_, Some(_)) => lines.about.push(line.to_owned()),
                (_, None) => lines.kept.unknown.push(line.to_owned()),
            }
        }
        lines
    }

    /// The headsets of the lines. A later `paired` line for a key renames it.
    fn peers(self) -> Peers {
        let mut peers = Peers {
            list: Vec::new(),
            kept: self.kept,
        };
        for (key, name) in &self.paired {
            peers.pair(*key, name);
        }
        for line in &self.about {
            peers.take(line);
        }
        peers
    }
}

impl Peers {
    /// The headsets `text` holds.
    pub fn parse(text: &str) -> Self {
        Lines::read(text).peers()
    }

    /// The file's text.
    pub fn text(&self) -> String {
        let mut text = self.kept.head();
        for peer in &self.list {
            peer.write(&mut text);
        }
        text
    }

    /// Takes in a line about a headset: left out when it is not paired.
    fn take(&mut self, line: &str) -> bool {
        let mut words = line.split_whitespace();
        let word = words.next().unwrap_or_default();
        let Some(peer) = words.next().and_then(key_of).and_then(|k| self.get_mut(&k)) else {
            debug!("{FILE}: \"{line}\" is about a headset that is not paired: left out");
            return false;
        };
        peer.take(word, line, words);
        true
    }

    fn get(&self, key: &[u8; 32]) -> Option<&Peer> {
        self.list.iter().find(|p| p.key == *key)
    }

    fn get_mut(&mut self, key: &[u8; 32]) -> Option<&mut Peer> {
        self.list.iter_mut().find(|p| p.key == *key)
    }

    /// Whether headset `key` is paired.
    pub fn contains(&self, key: &[u8; 32]) -> bool {
        self.get(key).is_some()
    }

    /// The paired headsets, in the order they paired.
    pub fn iter(&self) -> impl Iterator<Item = &Peer> {
        self.list.iter()
    }

    pub fn len(&self) -> usize {
        self.list.len()
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// The name headset `key` paired with.
    pub fn name(&self, key: &[u8; 32]) -> Option<&str> {
        self.get(key).map(|p| p.name.as_str())
    }

    /// Headset `key` is trusted from now on, named `name`; one paired already keeps
    /// its rights and the rest, under the new name. Whether anything changed. A key of
    /// low order ([`low_order`]) is never trusted: nothing changes.
    pub fn pair(&mut self, key: [u8; 32], name: &str) -> bool {
        if low_order(&key) {
            return false;
        }
        match self.get_mut(&key) {
            Some(peer) => {
                let name = clean_name(name);
                let changed = peer.name != name;
                peer.name = name;
                changed
            }
            None => {
                self.list.push(Peer::new(key, name));
                true
            }
        }
    }

    /// Headset `key` is trusted no more, and nothing of it is kept. Whether it was
    /// paired.
    pub fn forget(&mut self, key: &[u8; 32]) -> bool {
        let before = self.list.len();
        self.list.retain(|p| p.key != *key);
        self.list.len() != before
    }

    /// No headset is trusted any more.
    pub fn forget_all(&mut self) {
        self.list.clear();
    }

    /// The role and rights of headset `key` (one not paired: as without a line).
    pub fn access_of(&self, key: &[u8; 32]) -> Access {
        self.get(key).map_or(UNLISTED, Peer::access)
    }

    /// Gives paired headset `key` the input right or takes it: its line then has its
    /// other rights as they were (those of [`UNLISTED`] without a line). `None` for a
    /// headset not paired or one whose line is mistyped, which stays as it was for
    /// the person to put right; else whether it changed.
    pub fn set_input(&mut self, key: &[u8; 32], on: bool) -> Option<bool> {
        let peer = self.get_mut(key).filter(|p| p.mistyped.is_empty())?;
        let mut a = peer.access();
        if a.may(perms::INPUT) == on {
            return Some(false);
        }
        a.perms ^= perms::INPUT;
        peer.access = Some(a);
        Some(true)
    }

    /// The `access` line of an earlier build's `settings.txt`, for a paired headset
    /// that has none here. Whether it was taken.
    pub fn take_old_access(&mut self, line: &str) -> bool {
        let mut words = line.split_whitespace();
        let has_one = words
            .nth(1)
            .and_then(key_of)
            .and_then(|k| self.get(&k))
            .is_some_and(|p| p.access.is_some() || !p.mistyped.is_empty());
        !has_one && self.take(line)
    }

    /// Paired headset `key` has a session now, or its session ended: seen at `at`,
    /// with its app (`app`, from its hello; none keeps the one known). Whether it is
    /// paired.
    pub fn seen(&mut self, key: &[u8; 32], at: u64, app: Option<&str>) -> bool {
        let Some(peer) = self.get_mut(key) else {
            return false;
        };
        let seen = peer.seen.get_or_insert_with(Seen::default);
        seen.at = at;
        if let Some(app) = app.filter(|a| !a.is_empty()) {
            app.clone_into(&mut seen.app);
        }
        true
    }

    /// When headset `key` last had a session, and its app then, if known.
    pub fn last_seen(&self, key: &[u8; 32]) -> Option<&Seen> {
        self.get(key)?.seen.as_ref()
    }

    /// The current find secret changes from `old`: each paired headset that `off`
    /// says is not in a session (so it does not get the new one now) keeps the one it
    /// has valid.
    pub fn renew(&mut self, old: FindSecret, off: impl Fn(&[u8; 32]) -> bool) {
        let made = self
            .list
            .iter()
            .filter_map(|p| p.owed.map(|(_, m)| m + 1))
            .max()
            .unwrap_or(1);
        for peer in &mut self.list {
            if off(&peer.key) {
                peer.owed.get_or_insert((old, made));
            }
        }
    }

    /// Headset `key` got the current find secret: the older one it had is valid no
    /// more. Whether it had one.
    pub fn gave_find_secret(&mut self, key: &[u8; 32]) -> bool {
        self.get_mut(key).and_then(|p| p.owed.take()).is_some()
    }

    /// What a query may be answered by: `current` and the secrets still owed, the
    /// newest [`STALE_KEPT`] of them (a headset that has an older one reaches the PC by
    /// its last address).
    pub fn secrets(&self, current: FindSecret) -> Secrets {
        let mut owed: Vec<(FindSecret, u64)> = self.list.iter().filter_map(|p| p.owed).collect();
        owed.sort_by_key(|(_, made)| std::cmp::Reverse(*made));
        let mut newest = [[0u8; 32]; STALE_KEPT];
        let mut n = 0;
        for (secret, _) in owed {
            let taken = newest.get(..n).unwrap_or_default();
            if secret == current || taken.contains(&secret) {
                continue;
            }
            let Some(slot) = newest.get_mut(n) else {
                break;
            };
            *slot = secret;
            n += 1;
        }
        Secrets::with_stale(current, newest.get(..n).unwrap_or_default())
    }

    /// The version of the file read: 0 for one from before this format.
    pub fn version(&self) -> u32 {
        self.kept.version
    }
}

/// Who is trusted and which find secrets are valid, as the store last said: what the
/// threads that set connections up and answer discovery queries go by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustView {
    keys: Vec<[u8; 32]>,
    secrets: Secrets,
}

impl TrustView {
    pub fn of(peers: &Peers, current: FindSecret) -> Self {
        Self {
            keys: peers.iter().map(|p| p.key).collect(),
            secrets: peers.secrets(current),
        }
    }

    /// Whether headset `key` is trusted.
    pub fn trusts(&self, key: &[u8; 32]) -> bool {
        self.keys.contains(key)
    }

    /// Whether any headset is.
    pub fn paired(&self) -> bool {
        !self.keys.is_empty()
    }

    /// What a discovery query may be answered by.
    pub fn secrets(&self) -> Secrets {
        self.secrets
    }
}

/// The latest [`TrustView`], replaced whole by the store and read by other threads:
/// the lock is held only to take or put the pointer, never while the view is looked
/// at. A connection that paired a headset adds it at once ([`Trust::paired`]), so
/// that its next connection is trusted before the control loop has taken the pairing
/// in; the store's next view keeps it until it has.
#[derive(Debug)]
pub struct Trust(Mutex<Latest>);

/// The view now, and the headsets paired on a connection that the store has not
/// taken in yet.
#[derive(Debug)]
struct Latest {
    view: Arc<TrustView>,
    just_paired: Vec<[u8; 32]>,
}

impl Trust {
    pub fn new(view: TrustView) -> Self {
        Self(Mutex::new(Latest {
            view: Arc::new(view),
            just_paired: Vec::new(),
        }))
    }

    fn latest(&self) -> MutexGuard<'_, Latest> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The view now.
    pub fn now(&self) -> Arc<TrustView> {
        Arc::clone(&self.latest().view)
    }

    /// The store's view, replacing the one before whole; a headset paired on a
    /// connection and not in it yet (the control loop has not taken the pairing in)
    /// stays trusted.
    pub(crate) fn replace(&self, mut view: TrustView) {
        let mut latest = self.latest();
        latest.just_paired.retain(|key| !view.trusts(key));
        view.keys.extend_from_slice(&latest.just_paired);
        let old = std::mem::replace(&mut latest.view, Arc::new(view));
        drop(latest);
        // The old view is dropped after the lock is let go.
        drop(old);
    }

    /// Headset `key` paired on a connection: trusted from now on, by every connection
    /// (its own next one too), before the control loop, told so, keeps it.
    pub fn paired(&self, key: [u8; 32]) {
        let mut latest = self.latest();
        if latest.view.trusts(&key) {
            return;
        }
        latest.just_paired.push(key);
        let mut view = TrustView::clone(&latest.view);
        view.keys.push(key);
        let old = std::mem::replace(&mut latest.view, Arc::new(view));
        drop(latest);
        drop(old);
    }
}

/// What [`load`] found besides the headsets: the files of earlier builds it read,
/// which go once the headsets are written in this format.
#[derive(Debug, Default)]
pub struct Loaded {
    pub peers: Peers,
    /// The file is to be written: it was of an earlier format, or there was none and
    /// the old files had something.
    pub write: bool,
    /// Old files to remove once it is written.
    pub old_files: Vec<&'static str>,
}

/// A file's text; none when it is not there; an error when it is there but cannot be
/// read.
fn read(path: &Path) -> io::Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(io::Error::new(
            e.kind(),
            format!("cannot read {}: {e}", path.display()),
        )),
    }
}

/// The paired headsets kept in `dir`, with those of the files of earlier builds when
/// `headsets.txt` is of an earlier format (but the `access` lines of `settings.txt`,
/// which the store takes, see [`Peers::take_old_access`]). Writes nothing. A file that
/// is there but cannot be read is an error: read as no headset, it would make the PC
/// answer everyone and forget every headset's rights without a word.
pub fn load(dir: &Path) -> Result<Loaded> {
    let text = read(&dir.join(FILE))?;
    let mut lines = text.as_deref().map(Lines::read).unwrap_or_default();
    if lines.kept.version == 0 {
        // The trusted headsets came first in the old file, the order they paired.
        if let Some(old) = read(&dir.join(OLD_TRUST))? {
            let mut paired: Vec<([u8; 32], String)> = old
                .lines()
                .filter_map(|l| {
                    let (key, name) = l.split_once(' ').unwrap_or((l, ""));
                    Some((key_of(key.trim())?, name.trim().to_owned()))
                })
                .collect();
            paired.append(&mut lines.paired);
            lines.paired = paired;
        }
        // Lenient, as it was: a file that does not read owes nothing.
        match std::fs::read_to_string(dir.join(OLD_OWED)) {
            Ok(owed) => lines
                .about
                .extend(owed.lines().map(|l| format!("owed {}", l.trim()))),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => warn!("cannot read {OLD_OWED}: {e}"),
        }
    }
    // Gone once `headsets.txt` holds what they did, also when they outlived its first
    // write (a crash right after it): 0.1, run again, would trust what they say.
    let old_files: Vec<&'static str> = [OLD_TRUST, OLD_OWED]
        .into_iter()
        .filter(|name| dir.join(name).exists())
        .collect();
    let write = lines.kept.version == 0 && (text.is_some() || !old_files.is_empty());
    Ok(Loaded {
        peers: lines.peers(),
        write,
        old_files,
    })
}

/// The file of the find secret, in `dir`: the PC's own, not of a headset (made anew
/// when it forgets one).
pub const FIND_SECRET: &str = "find_secret";

/// The find secret kept in `path`, made (and written) on first use. A file that is
/// there but does not read is an error, as for the PC's key: a new one would leave
/// every headset unable to find the PC without a word.
pub fn load_find_secret(path: &Path) -> Result<FindSecret> {
    match read(path)? {
        Some(text) => from_hex::<32>(text.trim()).ok_or_else(|| {
            anyhow::anyhow!(
                "{} is no find secret (move it away to make a new one; headsets get it at \
                 their next session)",
                path.display()
            )
        }),
        None => {
            let secret = prostir_proto::discovery::new_secret();
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            prostir_files::write_atomic(path, find_secret_text(&secret).as_bytes())
                .map_err(|e| anyhow::anyhow!("cannot write {}: {e}", path.display()))?;
            Ok(secret)
        }
    }
}

/// The text of the find secret's file.
pub fn find_secret_text(secret: &FindSecret) -> String {
    format!("{}\n", to_hex(secret))
}

/// Who is trusted and which find secrets are valid, as the files in `dir` say: for
/// the sockets' watcher, which answers queries while the full program does not run.
/// Writes nothing.
pub fn read_trust(dir: &Path) -> Result<TrustView> {
    let peers = load(dir)?.peers;
    Ok(TrustView::of(&peers, read_find_secret(dir)?))
}

/// The find secret kept in `dir`. Writes nothing: none there is an error.
pub fn read_find_secret(dir: &Path) -> Result<FindSecret> {
    match read(&dir.join(FIND_SECRET))? {
        Some(text) => from_hex::<32>(text.trim())
            .ok_or_else(|| anyhow::anyhow!("{FIND_SECRET} is no find secret")),
        None => anyhow::bail!("no {FIND_SECRET} yet"),
    }
}

#[cfg(test)]
pub(super) mod tests;
