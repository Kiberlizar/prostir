//! The arrangement as its files keep it: `layout.txt` (the desk) and `keyboard.txt`.

use std::collections::BTreeMap;

use glam::{Quat, Vec3};

use super::{Key, Placement};
use crate::ids::{DisplayKey, PcId};
use crate::persist::{self, File, LoadError, Skipped};

/// The desk arrangement: where the user put the monitors and the PCs' own displays.
/// Read from `layout.txt` once at the start and held in memory from then on (the file
/// follows it and is never read again). Cinema mode shows its own one-screen view
/// instead, and that view never takes the desk arrangement's place here.
#[derive(Default)]
pub struct Desk {
    pub(super) saved: Arrangement,
    /// The screen cinema shows (see [`cinema_choice`]): one picked in the menu.
    cinema: Option<DisplayKey>,
    /// The rows each PC's desktop was last laid out by, top to bottom and each left to
    /// right: its monitors stay neighbours until clearly moved apart, after a restart
    /// too (see `layout::Desktop::history`).
    rows: BTreeMap<PcId, Vec<Vec<DisplayKey>>>,
    /// The PC's own displays put where they stand by hand (see `World::clear_pc_group`),
    /// and how deep each may stay seen into a monitor, from the eye and leaning.
    pc_by_hand: bool,
    pc_allowed: Vec<(DisplayKey, DisplayKey, f64, f64)>,
}

/// A stream's size in pixels, width then height.
pub type PixelSize = (u32, u32);

/// An arrangement as `layout.txt` keeps the desk one, of the displays of every PC.
#[derive(Clone)]
pub struct Arrangement<K = DisplayKey> {
    pub placements: BTreeMap<K, Placement>,
    /// The stream size each placement was made for.
    pub sizes: BTreeMap<K, PixelSize>,
    /// The eye and the yaw the arrangement was laid out around.
    pub center: Option<(Vec3, f32)>,
    /// The circle it stands on.
    pub radius: Option<f32>,
    /// How far its frame is tilted up (see [`frame`]): the arrangement's, not the
    /// preset's, so a profile laid out lying down is seen so whatever the preset.
    pub tilt: f32,
}

impl<K> Default for Arrangement<K> {
    fn default() -> Self {
        Self {
            placements: BTreeMap::new(),
            sizes: BTreeMap::new(),
            center: None,
            radius: None,
            tilt: 0.0,
        }
    }
}

impl Desk {
    /// The arrangement `layout.txt` holds (of monitors and the PCs' own displays:
    /// window panels are placed afresh when they appear, and never saved):
    ///
    /// ```text
    /// format 2
    /// center 0 1.6 0 0.25
    /// radius 1.3
    /// tilt 0
    /// cinema 0123456789abcdef:3
    /// rows 0123456789abcdef:3 0123456789abcdef:1 / 0123456789abcdef:2
    /// 0123456789abcdef:3 -0.6 1.6 -1.2 0 0.2 0 0.98 0.77 2560x1440
    /// ```
    ///
    /// A `rows` line is the rows one PC's desktop was last laid out by, top to bottom
    /// (`/` between them), each left to right. `by-hand` says a hand put the PC's own
    /// displays where they stand, and `allowed` the pairs (one of them, a monitor, how
    /// deep from the eye and leaning; `/` between them) that may stay seen into each
    /// other so.
    ///
    /// A file without the format line is not read at all (a newer format's is left
    /// alone, see `persist`). Within, a line whose first word this version does not
    /// know is kept (in what comes back) to be written after the file's own lines; so
    /// is what follows the words it reads on a line of fixed length (the size of a
    /// place, `center`, `radius`, `tilt`, `cinema`), to be put back on that line; one
    /// whose value it cannot read is passed over (and counted): a display without its
    /// line is placed afresh, the center and the circle without theirs are the usual
    /// ones.
    pub fn parse(text: &str) -> Result<(Self, Skipped), LoadError> {
        let mut saved = Arrangement::default();
        let mut cinema = None;
        let mut rows = BTreeMap::new();
        let mut tilt_read = false;
        let (mut pc_by_hand, mut pc_allowed) = (false, Vec::new());
        let mut skipped = Skipped::default();
        // The first word of each line with more on it than is read, and that more.
        let mut pending: Vec<(String, String)> = Vec::new();
        for (n, line) in persist::body(File::Desk, text)? {
            if line.is_empty() {
                continue;
            }
            let (word, rest) = line.split_once(' ').unwrap_or((&line, ""));
            // The line as this version writes it starts with `head`; what a newer
            // version added to its end is `Some(tail)`. None: the line is not read.
            let mut head = word.to_owned();
            let read: Option<&str> = match word {
                "center" => {
                    let (own, tail) = split_after(rest, 4);
                    let read = saved.center.is_none() && {
                        saved.center = parse_center(own);
                        saved.center.is_some()
                    };
                    read.then_some(tail)
                }
                "radius" => {
                    let (own, tail) = split_after(rest, 1);
                    let read = saved.radius.is_none() && {
                        saved.radius = parse_radius(own);
                        saved.radius.is_some()
                    };
                    read.then_some(tail)
                }
                "tilt" => {
                    let (own, tail) = split_after(rest, 1);
                    let read = !tilt_read && {
                        tilt_read = true;
                        parse_tilt(own).map(|t| saved.tilt = t).is_some()
                    };
                    read.then_some(tail)
                }
                "cinema" => {
                    let (own, tail) = split_after(rest, 1);
                    let read = cinema.is_none() && {
                        cinema = DisplayKey::parse(own);
                        cinema.is_some()
                    };
                    read.then_some(tail)
                }
                "by-hand" => {
                    pc_by_hand = true;
                    Some(rest)
                }
                "allowed" => pc_allowed
                    .is_empty()
                    .then(|| parse_allowed(rest))
                    .flatten()
                    .map(|a| pc_allowed = a)
                    .map(|()| ""),
                "rows" => parse_rows(rest)
                    .filter(|(pc, _)| !rows.contains_key(pc))
                    .map(|(pc, r)| rows.insert(pc, r))
                    .map(|_| ""),
                // Not a display either: a line of a newer version.
                _ if DisplayKey::parse(word).is_none() => {
                    skipped.kept.line(&line);
                    continue;
                }
                _ => DisplayKey::parse(word)
                    .filter(|key| !saved.placements.contains_key(key))
                    .zip(parse_place(rest, true))
                    .map(|(key, (p, size, tail))| {
                        saved.placements.insert(key, p);
                        if let Some(size) = size {
                            saved.sizes.insert(key, size);
                        }
                        head = key.to_string();
                        tail
                    }),
            };
            match read {
                Some("") => {}
                Some(tail) => pending.push((head, tail.to_owned())),
                None => skipped.line(n),
            }
        }
        let desk = Self {
            saved,
            cinema,
            rows,
            pc_by_hand,
            pc_allowed,
        };
        if !pending.is_empty() {
            let mut written = String::new();
            desk.write_text(&mut written);
            skipped.kept.line_tails(&pending, &written);
        }
        Ok((desk, skipped))
    }

    /// Whether a hand put the PC's own displays where they stand, and the pairs that
    /// may stay seen into each other (see `World::clear_pc_group`).
    pub fn pc_allowed(&self) -> (bool, &[(DisplayKey, DisplayKey, f64, f64)]) {
        (self.pc_by_hand, &self.pc_allowed)
    }

    /// Keeps them (see [`Desk::pc_allowed`]): whether that changed.
    pub fn keep_pc_allowed(
        &mut self,
        by_hand: bool,
        allowed: &[(DisplayKey, DisplayKey, f64, f64)],
    ) -> bool {
        if self.pc_allowed() == (by_hand, allowed) {
            return false;
        }
        self.pc_by_hand = by_hand;
        self.pc_allowed.clear();
        self.pc_allowed.extend_from_slice(allowed);
        true
    }

    /// The desk arrangement as last kept.
    pub fn arrangement(&self) -> &Arrangement {
        &self.saved
    }

    /// Keeps `placements` (made for the stream `sizes`, around `center` with its frame
    /// tilted up by `tilt`, on the circle of `radius`) as the desk arrangement, unless
    /// they are the cinema view; true when
    /// kept, and `layout.txt` is to be written. What is kept is what the file says:
    /// a size only for a placement. Its maps keep their memory from one time to the
    /// next.
    pub fn keep(
        &mut self,
        placements: impl IntoIterator<Item = (DisplayKey, Placement)>,
        sizes: &BTreeMap<DisplayKey, PixelSize>,
        (center, radius, tilt): ((Vec3, f32), f32, f32),
        cinema: bool,
    ) -> bool {
        if cinema {
            return false;
        }
        let saved = &mut self.saved;
        saved.placements.clear();
        // Only what the file can say: a place that is not one (a float gone wrong) is
        // left out, and the display is placed afresh next time.
        saved
            .placements
            .extend(placements.into_iter().filter(|(_, p)| placed_well(p)));
        saved.sizes.clear();
        saved.sizes.extend(
            sizes
                .iter()
                .filter(|(id, size)| saved.placements.contains_key(id) && size.0 > 0 && size.1 > 0)
                .map(|(id, size)| (*id, *size)),
        );
        saved.center = Some(center).filter(|(eye, yaw)| eye.is_finite() && yaw.is_finite());
        saved.radius = Some(radius).filter(|r| r.is_finite() && *r > 0.1);
        saved.tilt = upright(tilt);
        true
    }

    /// The screen cinema shows, as picked in the menu.
    pub fn cinema(&self) -> Option<DisplayKey> {
        self.cinema
    }

    /// Cinema shows `screen` from now on; true when that is a change, and
    /// `layout.txt` is to be written.
    pub fn pick_cinema(&mut self, screen: Option<DisplayKey>) -> bool {
        std::mem::replace(&mut self.cinema, screen) != screen
    }

    /// Forgets the places of the displays `gone`, the cinema's pick if it is one of
    /// them, and how deep they were allowed to be seen into the PC's own displays, and
    /// takes them out of their rows; true when it had one of them, and `layout.txt` is to
    /// be written.
    pub fn forget(&mut self, gone: &[DisplayKey]) -> bool {
        let saved = &mut self.saved;
        let before = saved.placements.len();
        saved.placements.retain(|k, _| !gone.contains(k));
        saved.sizes.retain(|k, _| !gone.contains(k));
        let picked = self.cinema.is_some_and(|k| gone.contains(&k));
        if picked {
            self.cinema = None;
        }
        let mut in_rows = false;
        for rows in self.rows.values_mut() {
            for row in rows.iter_mut() {
                let had = row.len();
                row.retain(|k| !gone.contains(k));
                in_rows |= row.len() != had;
            }
            rows.retain(|r| !r.is_empty());
        }
        self.rows.retain(|_, r| !r.is_empty());
        let allowed = self.pc_allowed.len();
        self.pc_allowed
            .retain(|a| !gone.contains(&a.0) && !gone.contains(&a.1));
        saved.placements.len() != before || picked || in_rows || self.pc_allowed.len() != allowed
    }

    /// The rows PC `pc`'s desktop was last laid out by (empty: none kept).
    pub fn rows(&self, pc: PcId) -> &[Vec<DisplayKey>] {
        self.rows.get(&pc).map_or(&[], Vec::as_slice)
    }

    /// PC `pc`'s desktop is laid out by `rows` now; true when that is a change, and
    /// `layout.txt` is to be written.
    pub fn keep_rows(&mut self, pc: PcId, rows: &[Vec<DisplayKey>]) -> bool {
        let rows = rows.iter().filter(|r| !r.is_empty());
        let same = self.rows(pc).iter().eq(rows.clone());
        if !same {
            let kept = self.rows.entry(pc).or_default();
            kept.clear();
            kept.extend(rows.cloned());
            if kept.is_empty() {
                self.rows.remove(&pc);
            }
        }
        !same
    }

    /// The text of `layout.txt` (see [`Desk::parse`]), added to `out` (a buffer kept
    /// between saves).
    pub fn write_text(&self, out: &mut String) {
        use std::fmt::Write as _;
        let saved = &self.saved;
        persist::write_format(File::Desk, out);
        if let Some((eye, yaw)) = saved.center {
            let _ = writeln!(out, "center {} {} {} {yaw}", eye.x, eye.y, eye.z);
        }
        if let Some(radius) = saved.radius {
            let _ = writeln!(out, "radius {radius}");
        }
        if saved.center.is_some() {
            let _ = writeln!(out, "tilt {}", saved.tilt);
        }
        if let Some(screen) = self.cinema {
            let _ = writeln!(out, "cinema {screen}");
        }
        for rows in self.rows.values() {
            out.push_str("rows");
            for (i, row) in rows.iter().enumerate() {
                if i > 0 {
                    out.push_str(" /");
                }
                for key in row {
                    let _ = write!(out, " {key}");
                }
            }
            out.push('\n');
        }
        if self.pc_by_hand {
            out.push_str("by-hand\n");
        }
        if !self.pc_allowed.is_empty() {
            out.push_str("allowed");
            for (i, (a, b, eye, lean)) in self.pc_allowed.iter().enumerate() {
                let _ = write!(
                    out,
                    "{} {a} {b} {eye} {lean}",
                    if i > 0 { " /" } else { "" }
                );
            }
            out.push('\n');
        }
        for key in ascending(&saved.placements) {
            if let Some(p) = saved.placements.get(&key) {
                let _ = write!(out, "{key}");
                write_place(out, p, saved.sizes.get(&key).copied());
            }
        }
    }
}

/// `k k eye lean / k k eye lean`: the pairs of the PC's own displays and monitors that
/// may stay seen into each other so deep (see [`Desk::parse`]).
fn parse_allowed(text: &str) -> Option<Vec<(DisplayKey, DisplayKey, f64, f64)>> {
    text.split(" / ")
        .map(|pair| {
            let mut words = pair.split(' ');
            let a = DisplayKey::parse(words.next()?)?;
            let b = DisplayKey::parse(words.next()?)?;
            let eye: f64 = words.next()?.parse().ok()?;
            let lean: f64 = words.next()?.parse().ok()?;
            let fine = |d: f64| d.is_finite() && (0.0..=2.0).contains(&d);
            (words.next().is_none() && fine(eye) && fine(lean)).then_some((a, b, eye, lean))
        })
        .collect()
}

/// `k k / k`: the rows of one PC's desktop (see [`Desk::parse`]), each display once,
/// all of that PC.
fn parse_rows(text: &str) -> Option<(PcId, Vec<Vec<DisplayKey>>)> {
    let rows: Vec<Vec<DisplayKey>> = text
        .split(" / ")
        .map(|row| {
            row.split(' ')
                .map(DisplayKey::parse)
                .collect::<Option<Vec<_>>>()
        })
        .collect::<Option<_>>()?;
    let pc = rows.first()?.first()?.pc;
    let mut seen: Vec<DisplayKey> = rows.iter().flatten().copied().collect();
    let count = seen.len();
    seen.sort_unstable();
    seen.dedup();
    let one_pc = seen.iter().all(|k| k.pc == pc);
    (one_pc && seen.len() == count && rows.iter().all(|r| !r.is_empty())).then_some((pc, rows))
}

/// Where the keyboard window lies, as `keyboard.txt` keeps it (none: placed in front
/// of the user when it shows); a line that is not the keyboard's is a newer version's
/// and is kept (in what comes back), and so is what follows the width on the keyboard's:
///
/// ```text
/// format 2
/// keyboard 0 0.8 -0.4 -0.71 0 0 0.71 0.42
/// ```
pub fn parse_keyboard(text: &str) -> Result<(Option<Placement>, Skipped), LoadError> {
    let mut place = None;
    let mut pending = Vec::new();
    let mut skipped = Skipped::default();
    for (n, line) in persist::body(File::Keyboard, text)? {
        if line.is_empty() {
            continue;
        }
        let (word, rest) = line.split_once(' ').unwrap_or((&line, ""));
        if word != "keyboard" {
            skipped.kept.line(&line);
            continue;
        }
        let p = parse_place(rest, false).filter(|_| place.is_none());
        match p {
            Some((p, _, tail)) => {
                place = Some(p);
                if !tail.is_empty() {
                    pending.push(("keyboard".to_owned(), tail.to_owned()));
                }
            }
            None => skipped.line(n),
        }
    }
    if let Some(place) = place.filter(|_| !pending.is_empty()) {
        let mut written = String::new();
        write_keyboard(&mut written, &place);
        skipped.kept.line_tails(&pending, &written);
    }
    Ok((place, skipped))
}

/// The text of `keyboard.txt` for the window at `place` (see [`parse_keyboard`]),
/// added to `out`.
pub fn write_keyboard(out: &mut String, place: &Placement) {
    persist::write_format(File::Keyboard, out);
    out.push_str("keyboard");
    write_place(out, place, None);
}

/// The keys of `map` from the smallest up, without a copy (a `BTreeMap` walks its keys
/// in order, so what depends on the walk gives the same result in every run).
pub(super) fn ascending<K: Key, V>(map: &BTreeMap<K, V>) -> impl Iterator<Item = K> + '_ {
    map.keys().copied()
}

/// ` x y z qx qy qz qw width`, then the stream size it was placed for (` 2560x1440`)
/// when known, and the end of the line, added to `out`.
pub(crate) fn write_place(out: &mut String, p: &Placement, size: Option<PixelSize>) {
    use std::fmt::Write as _;
    let (pos, q) = (p.position, p.rotation);
    let _ = write!(
        out,
        " {} {} {} {} {} {} {} {}",
        pos.x, pos.y, pos.z, q.x, q.y, q.z, q.w, p.width
    );
    if let Some((w, h)) = size {
        let _ = write!(out, " {w}x{h}");
    }
    out.push('\n');
}

/// `x y z qx qy qz qw width`, then (when `sized`) the stream size it was placed for
/// if there is one (`2560x1440`), as [`write_place`] writes them: a position and a
/// turn that are numbers, a width above nothing; and what follows (the words a newer
/// version added at the end of the line, as they were, or none). A size that is
/// written as one (`digits x digits`) but is nothing, or too big, is no place.
pub(crate) fn parse_place(text: &str, sized: bool) -> Option<(Placement, Option<PixelSize>, &str)> {
    let (own, rest) = split_after(text, 8);
    let n = numbers::<8>(&mut own.split(' '))?;
    let (size, tail) = if sized {
        let (first, after) = rest.split_once(' ').unwrap_or((rest, ""));
        match size_word(first) {
            Some(size) => (Some(size?), after),
            None => (None, rest),
        }
    } else {
        (None, rest)
    };
    let p = Placement {
        position: Vec3::new(n[0], n[1], n[2]),
        rotation: Quat::from_xyzw(n[3], n[4], n[5], n[6]).normalize(),
        width: n[7],
    };
    placed_well(&p).then_some((p, size, tail))
}

/// `2560x1440`: `None` for a word that is not written as a size, `Some(None)` for one
/// that is but is nothing or too big.
fn size_word(word: &str) -> Option<Option<PixelSize>> {
    let (w, h) = word.split_once('x')?;
    let digits = |d: &str| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit());
    if !(digits(w) && digits(h)) {
        return None;
    }
    let size = w.parse().ok().zip(h.parse().ok());
    Some(size.filter(|s: &PixelSize| s.0 > 0 && s.1 > 0))
}

/// `text` after its first `n` words: those words, and what follows them (none: an
/// empty string).
fn split_after(text: &str, n: usize) -> (&str, &str) {
    let mut seen = 0;
    for (i, c) in text.char_indices() {
        if c == ' ' {
            seen += 1;
            if seen == n {
                return (&text[..i], &text[i + 1..]);
            }
        }
    }
    (text, "")
}

/// A place the files can keep: a position and a turn that are numbers, a width above
/// nothing.
pub(crate) fn placed_well(p: &Placement) -> bool {
    p.position.is_finite()
        && p.rotation.is_finite()
        && p.rotation.length_squared() > 1e-6
        && p.width.is_finite()
        && p.width > 0.0
}

/// The next `N` words as numbers, if they are.
fn numbers<'a, const N: usize>(words: &mut impl Iterator<Item = &'a str>) -> Option<[f32; N]> {
    let mut out = [0.0; N];
    for n in &mut out {
        *n = words.next()?.parse().ok()?;
    }
    Some(out)
}

/// `x y z yaw`: where the arrangement was laid out around.
pub(crate) fn parse_center(text: &str) -> Option<(Vec3, f32)> {
    let mut words = text.split(' ');
    let [x, y, z, yaw] = numbers::<4>(&mut words)?;
    let eye = Vec3::new(x, y, z);
    (words.next().is_none() && eye.is_finite() && yaw.is_finite()).then_some((eye, yaw))
}

/// A tilt up of a frame, in radians: from straight down to straight up.
pub(crate) fn parse_tilt(text: &str) -> Option<f32> {
    let tilt: f32 = text.parse().ok()?;
    (-std::f32::consts::FRAC_PI_2..=std::f32::consts::FRAC_PI_2)
        .contains(&tilt)
        .then_some(tilt)
}

/// `tilt` as a frame can be tilted: a number from straight down to straight up (none
/// at all is no tilt).
pub(crate) fn upright(tilt: f32) -> f32 {
    let up = std::f32::consts::FRAC_PI_2;
    if tilt.is_finite() {
        tilt.clamp(-up, up)
    } else {
        0.0
    }
}

/// A circle's radius: a number over 10 cm.
pub(crate) fn parse_radius(text: &str) -> Option<f32> {
    text.parse::<f32>()
        .ok()
        .filter(|r| r.is_finite() && *r > 0.1)
}
