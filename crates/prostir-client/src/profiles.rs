//! Profiles: saved arrangements, switched to with one press. A profile keeps which
//! monitors there are (their sizes and scales, the primary one, the PC's own displays
//! shown) and where they stand, nothing more: cinema, the background, the curve and
//! the preset are settings over whatever profile is on, and stay as they are when one
//! is switched to. A list of up to [`MAX_PROFILES`] in the order the menu shows them,
//! each with the name given it from the PC, or none (the menu then calls it by its
//! number, "Profile 2").

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use glam::Vec3;
use prostir_layout::space::Frame;
use prostir_proto::state::{MAX_DISPLAY_NAME, Mode};

use crate::ids::{DisplayKey, PcId};
use crate::layout::{self, Arrangement, Key, Placement};
use crate::persist::{self, File, LoadError, Skipped};

/// Profiles kept at most: more than a menu can list without getting in the way.
pub const MAX_PROFILES: usize = 20;
/// Monitors in a profile: more than any PC makes (it answers with its own limit).
const MAX_MONITORS: usize = 10;

/// The profiles, in the menu's order.
pub type Slots = Vec<Profile>;

/// No profile saved.
pub fn empty() -> Slots {
    Vec::new()
}

/// Characters that turn the direction of text around (bidi overrides, embeddings and
/// isolates): a name with them could show something other than what it says.
fn turns_text(c: char) -> bool {
    matches!(c, '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

/// Whether `name` is a number only: what names a profile by its place, never a name.
pub fn is_number(name: &str) -> bool {
    let name = name.trim();
    !name.is_empty() && name.bytes().all(|b| b.is_ascii_digit())
}

/// A name given to a profile, as it is kept: on one line, without characters that
/// turn the text around and without spaces around it, at most as long as the protocol
/// carries; none when nothing is left, or only a number (which names a profile by its
/// place).
pub fn clean_name(name: &str) -> Option<String> {
    let one_line: String = name
        .chars()
        .filter(|c| !turns_text(*c))
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let name = prostir_proto::state::clip(one_line.trim(), MAX_DISPLAY_NAME);
    let name = name.trim();
    (!name.is_empty() && !is_number(name)).then(|| name.to_owned())
}

/// How the built-in languages call profile number `n` (`Profile 2`, `Профіль 2`), from
/// their files.
fn builtin_names(n: usize) -> impl Iterator<Item = String> {
    crate::lang::BUILTIN.iter().filter_map(move |(_, ftl)| {
        let line = ftl
            .lines()
            .find_map(|l| l.strip_prefix("headset-profile-n = "))?;
        Some(line.replace("{ $n }", &n.to_string()))
    })
}

/// The profile a command names, its place in the list: a number only is its number
/// from 1; else the name it was given, exactly; else the number as a menu calls it
/// (`Profile 2`, `Профіль 2`, or `menu_name(2)`, the menu's own language).
pub fn find(profiles: &Slots, named: &str, menu_name: &dyn Fn(usize) -> String) -> Option<usize> {
    let named = named.trim();
    let number = |n: usize| (1..=profiles.len()).contains(&n).then(|| n - 1);
    if is_number(named) {
        return named.parse::<usize>().ok().and_then(number);
    }
    if let Some(i) = profiles
        .iter()
        .position(|p| p.name.as_deref() == Some(named))
    {
        return Some(i);
    }
    let n = named
        .split_whitespace()
        .next_back()?
        .parse::<usize>()
        .ok()?;
    let called = menu_name(n) == named || builtin_names(n).any(|m| m == named);
    called.then(|| number(n)).flatten()
}

#[derive(Debug, Clone, PartialEq)]
pub struct Profile {
    /// The name given to it (from the PC); none: called by its number.
    pub name: Option<String>,
    /// The monitors, left to right: their sizes and scales.
    pub monitors: Vec<Mode>,
    /// The monitors (by place in `monitors`) whose scale is Auto: the headset chooses
    /// it (their scale above is the one they had, which they are made at). Saved by
    /// versions before Auto: none.
    pub auto: Vec<usize>,
    /// Index into `monitors`.
    pub primary: u8,
    /// The displays of the PCs themselves that were shown (a laptop's panel, say).
    pub shown: Vec<DisplayKey>,
    /// Where each of `shown` stood, in the same frame as `places` (a display of the PC is
    /// the same display between runs, see `DisplayKey`): those that had a place, in the
    /// order of `shown`, and only with `places`, which they share the frame with. Saved
    /// before these were kept: none, and a switch leaves those displays where they are.
    pub shown_places: Vec<(DisplayKey, Placement)>,
    /// Where each monitor stood, by its place in `monitors`: all of them or none (saved
    /// before every monitor had a place: the preset lays them out). With a `frame`,
    /// in the profile's own frame; without one, in the room.
    pub places: Vec<Placement>,
    /// The frame `places` are in, and the circle they stand on.
    pub frame: Option<ProfileFrame>,
    /// The rows the PC had, top to bottom and each left to right, by place in
    /// `monitors` (the PC's own displays are not among them): which monitors stay
    /// neighbours while they are moved about (see `prostir_layout::rows`). Only with
    /// places.
    pub rows: Vec<Vec<usize>>,
    /// The lines of its section this version does not know (a newer version's), as
    /// they were read: written back after the others. The profile saved over from
    /// the current setup has none (a new snapshot, the old lines may be out of
    /// date), one renamed or moved in the list takes them along, one deleted takes
    /// them with it.
    pub extra: Vec<String>,
    /// What follows the words this version reads on a line of its section (a field a
    /// newer version added to the end of a place, a frame, a shown display), by the
    /// start of the line (`place 1`, `shown-place KEY`, `shown KEY`, `frame`): put
    /// back on that line when it is written. Goes the way `extra` does.
    pub tails: BTreeMap<String, String>,
}

/// The frame a profile's places are in: the eye at the origin, straight ahead -Z,
/// tilted up by `tilt` (lying down the arrangement is a band overhead, seen from
/// below), and the circle around it they stand on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProfileFrame {
    /// Radians.
    pub tilt: f32,
    pub radius: f32,
}

impl Profile {
    /// The setup as it stands: `monitors` (number, size and scale) left to right, the
    /// `primary` one, the PC's own displays `shown` (each with where it stands in the
    /// room, if it stands anywhere), the arrangement `live` with the `rows` the PC has
    /// (by number), seen from its center tilted up as it is. In cinema `desk` is the
    /// desk arrangement kept in memory before the cinema view replaced it, and that is
    /// what is saved (so `shown` says where those stand in it). Only what the file can
    /// say is kept: as many monitors as any PC makes, places that are places (else
    /// none), a center that is one (else the places as they are in the room), the
    /// displays' places only with the monitors', whose frame they share.
    pub fn of<K: Key>(
        monitors: &[(K, Mode)],
        primary: Option<K>,
        shown: Vec<(DisplayKey, Option<Placement>)>,
        live: &Arrangement<K>,
        desk: Option<&Arrangement<K>>,
        rows: &[Vec<K>],
    ) -> Self {
        let monitors = monitors.get(..MAX_MONITORS).unwrap_or(monitors);
        let arrangement = desk.unwrap_or(live);
        let center = arrangement
            .center
            .filter(|(eye, yaw)| eye.is_finite() && yaw.is_finite());
        let tilt = layout::upright(arrangement.tilt);
        let frame = center.map(|(eye, yaw)| Frame::tilted(eye, yaw, tilt));
        let places: Option<Vec<Placement>> = monitors
            .iter()
            .map(|m| {
                let p = *arrangement.placements.get(&m.0)?;
                let p = frame.map_or(p, |f| f.unplace(p));
                layout::placed_well(&p).then_some(p)
            })
            .collect();
        let index = |id: &K| monitors.iter().position(|m| m.0 == *id);
        let rows = match places {
            Some(_) => rows
                .iter()
                .map(|r| r.iter().filter_map(index).collect::<Vec<usize>>())
                .filter(|r| !r.is_empty())
                .collect(),
            None => Vec::new(),
        };
        let radius = arrangement
            .radius
            .filter(|r| r.is_finite() && *r > 0.1)
            .unwrap_or(layout::RADIUS);
        // The PC's own displays stand in the same frame as the monitors: one snapshot,
        // so what stood clear of each other still does when it is put back.
        let shown_places = match places {
            Some(_) => shown
                .iter()
                .filter_map(|&(k, p)| {
                    let p = p?;
                    let p = frame.map_or(p, |f| f.unplace(p));
                    layout::placed_well(&p).then_some((k, p))
                })
                .collect(),
            None => Vec::new(),
        };
        Self {
            name: None,
            auto: Vec::new(),
            primary: primary
                .and_then(|p| index(&p))
                .and_then(|i| u8::try_from(i).ok())
                .unwrap_or(0),
            monitors: monitors
                .iter()
                .map(|m| Mode {
                    w: m.1.w.max(1),
                    h: m.1.h.max(1),
                    scale: m.1.scale.max(1),
                })
                .collect(),
            shown: shown.into_iter().map(|s| s.0).collect(),
            shown_places,
            frame: center
                .filter(|_| places.is_some())
                .map(|_| ProfileFrame { tilt, radius }),
            places: places.unwrap_or_default(),
            rows,
            extra: Vec::new(),
            tails: BTreeMap::new(),
        }
    }

    /// The profile's section of `profiles.txt` (after its `[slot]` line), added to
    /// `out`.
    fn write_text(&self, out: &mut String) {
        use std::fmt::Write as _;
        if let Some(name) = &self.name {
            let _ = writeln!(out, "name {name}");
        }
        out.push_str("monitors");
        for (i, m) in self.monitors.iter().enumerate() {
            let star = if i == usize::from(self.primary) {
                "*"
            } else {
                ""
            };
            let _ = write!(out, " {star}{}x{}", m.w, m.h);
            if m.scale != 100 {
                let _ = write!(out, "@{}", m.scale);
            }
        }
        out.push('\n');
        // A line of its own: a version before Auto passes it over.
        if !self.auto.is_empty() {
            out.push_str("auto");
            for i in &self.auto {
                let _ = write!(out, " {i}");
            }
            out.push('\n');
        }
        for k in &self.shown {
            let _ = writeln!(out, "shown {k}");
            self.tail_of(out, || format!("shown {k}"));
        }
        for (i, p) in self.places.iter().enumerate() {
            let _ = write!(out, "place {i}");
            layout::write_place(out, p, None);
            self.tail_of(out, || format!("place {i}"));
        }
        // Lines of their own, by the display's key as `shown` has it: a version before
        // these passes them over, and one with them reads a profile without them. Only
        // with the monitors' places, whose `frame` they are in.
        if !self.places.is_empty() {
            for (k, p) in &self.shown_places {
                let _ = write!(out, "shown-place {k}");
                layout::write_place(out, p, None);
                self.tail_of(out, || format!("shown-place {k}"));
            }
        }
        if let Some(f) = self.frame.filter(|_| !self.places.is_empty()) {
            let _ = writeln!(out, "frame {} {}", f.tilt, f.radius);
            self.tail_of(out, || "frame".to_owned());
        }
        if !self.rows.is_empty() {
            out.push_str("rows ");
            for (n, row) in self.rows.iter().enumerate() {
                if n > 0 {
                    out.push_str(" / ");
                }
                for (k, i) in row.iter().enumerate() {
                    let space = if k > 0 { " " } else { "" };
                    let _ = write!(out, "{space}{i}");
                }
            }
            out.push('\n');
        }
        for line in &self.extra {
            out.push_str(line);
            out.push('\n');
        }
    }

    /// What followed the line that starts with `start()` when it was read, put back on
    /// it: it is the last line of `out`.
    fn tail_of(&self, out: &mut String, start: impl FnOnce() -> String) {
        if self.tails.is_empty() {
            return;
        }
        if let Some(tail) = self.tails.get(&start()) {
            out.pop();
            out.push(' ');
            out.push_str(tail);
            out.push('\n');
        }
    }
}

/// PC `pc` was forgotten: no profile shows its displays any more. True when one did,
/// and `profiles.txt` is to be written.
pub fn forget_pc(profiles: &mut Slots, pc: PcId) -> bool {
    let mut changed = false;
    for p in profiles.iter_mut() {
        let before = (p.shown.len(), p.shown_places.len());
        p.shown.retain(|k| k.pc != pc);
        p.shown_places.retain(|(k, _)| k.pc != pc);
        changed |= (p.shown.len(), p.shown_places.len()) != before;
    }
    changed
}

/// How a line of a profile's section was taken.
enum Took {
    Yes,
    /// Not a line this version knows: kept in the profile.
    Unknown,
    /// A line it knows, with a value it cannot read (or a second one): the profile is
    /// not read.
    Bad,
}

/// A profile's lines as they are read, before they are checked together.
#[derive(Default)]
struct Draft {
    name: Option<String>,
    monitors: Option<(Vec<Mode>, u8)>,
    shown: Vec<DisplayKey>,
    shown_places: Vec<(DisplayKey, Placement)>,
    places: Vec<(usize, Placement)>,
    frame: Option<ProfileFrame>,
    rows: Option<Vec<Vec<usize>>>,
    auto: Option<Vec<usize>>,
    /// The lines it does not know, as they were.
    extra: Vec<String>,
    /// What follows the words it reads on a line, by the start of the line.
    tails: BTreeMap<String, String>,
    /// The section as it was read (its `[n]` line and the lines after it, without the
    /// empty ones), for one that is kept whole (see [`parse`]).
    raw: Vec<String>,
    /// A line it knows was not read: the profile is not read.
    bad: bool,
}

impl Draft {
    /// Takes one line of the section.
    fn line(&mut self, line: &str) -> Took {
        let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
        let read = match word {
            "name" => {
                self.name.is_none() && {
                    self.name = clean_name(rest);
                    self.name.is_some()
                }
            }
            "monitors" => {
                self.monitors.is_none() && {
                    self.monitors = parse_monitors(rest);
                    self.monitors.is_some()
                }
            }
            "shown" => {
                let (key, tail) = rest.split_once(' ').unwrap_or((rest, ""));
                match DisplayKey::parse(key).filter(|k| !self.shown.contains(k)) {
                    Some(key) => {
                        self.shown.push(key);
                        self.keep_tail(format!("shown {key}"), tail);
                        true
                    }
                    None => false,
                }
            }
            "shown-place" => {
                let read = rest.split_once(' ').and_then(|(k, p)| {
                    let (place, _, tail) = layout::parse_place(p, false)?;
                    Some((DisplayKey::parse(k)?, place, tail))
                });
                match read.filter(|(k, ..)| !self.shown_places.iter().any(|s| s.0 == *k)) {
                    Some((key, place, tail)) => {
                        self.shown_places.push((key, place));
                        self.keep_tail(format!("shown-place {key}"), tail);
                        true
                    }
                    None => false,
                }
            }
            "place" => {
                let read = rest.split_once(' ').and_then(|(i, p)| {
                    let (place, _, tail) = layout::parse_place(p, false)?;
                    Some((i.parse::<usize>().ok()?, place, tail))
                });
                match read.filter(|(i, ..)| !self.places.iter().any(|p| p.0 == *i)) {
                    Some((i, place, tail)) => {
                        self.places.push((i, place));
                        self.keep_tail(format!("place {i}"), tail);
                        true
                    }
                    None => false,
                }
            }
            "frame" => {
                self.frame.is_none() && {
                    let frame = parse_frame(rest);
                    self.frame = frame.map(|(frame, _)| frame);
                    if let Some((_, tail)) = frame {
                        self.keep_tail("frame".to_owned(), tail);
                    }
                    self.frame.is_some()
                }
            }
            "rows" => {
                self.rows.is_none() && {
                    self.rows = parse_rows(rest);
                    self.rows.is_some()
                }
            }
            "auto" => {
                self.auto.is_none() && {
                    self.auto = rest
                        .split(' ')
                        .map(|i| i.parse::<usize>().ok())
                        .collect::<Option<Vec<usize>>>();
                    self.auto.is_some()
                }
            }
            _ => return Took::Unknown,
        };
        if read { Took::Yes } else { Took::Bad }
    }

    /// What follows the words of the line that starts with `start`, kept to be put
    /// back on it.
    fn keep_tail(&mut self, start: String, tail: &str) {
        if !tail.is_empty() {
            self.tails.insert(start, tail.to_owned());
        }
    }

    /// The profile its lines make, if they make one: its monitors (rows of monitors it
    /// has, each once), and a place for each or none. A frame without places, or rows
    /// without them, say nothing and go; so do places of displays that are not shown,
    /// and those without the monitors' places (they have no frame then).
    fn profile(mut self) -> Option<Profile> {
        let (monitors, primary) = self.monitors.filter(|_| !self.bad)?;
        let n = monitors.len();
        self.places.sort_by_key(|p| p.0);
        if !self.places.iter().map(|p| p.0).eq(0..n) {
            self.places.clear();
        }
        let mut rows = self
            .rows
            .filter(|_| !self.places.is_empty())
            .unwrap_or_default();
        let mut seen: Vec<usize> = rows.iter().flatten().copied().collect();
        seen.sort_unstable();
        // Rows that name a monitor twice, or one it does not have, say nothing, as
        // places and Auto of such do: the profile is read without them.
        if seen.windows(2).any(|w| w[0] == w[1]) || seen.last().is_some_and(|&i| i >= n) {
            rows.clear();
        }
        // Monitors it does not have, or one twice, say nothing: none in Auto.
        let mut auto = self.auto.unwrap_or_default();
        auto.sort_unstable();
        auto.dedup();
        if auto.last().is_some_and(|&i| i >= n) {
            auto.clear();
        }
        // In the order of `shown`, each shown display once.
        let shown_places = self
            .shown
            .iter()
            .filter(|_| !self.places.is_empty())
            .filter_map(|k| self.shown_places.iter().find(|s| s.0 == *k).copied())
            .collect();
        Some(Profile {
            name: self.name,
            auto,
            monitors,
            primary,
            shown: self.shown,
            shown_places,
            frame: self.frame.filter(|_| !self.places.is_empty()),
            places: self.places.into_iter().map(|p| p.1).collect(),
            rows,
            extra: self.extra,
            tails: self.tails,
        })
    }
}

/// `2560x1440 *2560x1440@150 1440x2560`: the monitors left to right, the primary one
/// starred, a scale other than 100 % after `@`.
fn parse_monitors(text: &str) -> Option<(Vec<Mode>, u8)> {
    let mut monitors = Vec::new();
    let mut primary = None;
    for (i, m) in text.split(' ').enumerate() {
        let m = match m.strip_prefix('*') {
            Some(m) if primary.is_none() => {
                primary = Some(u8::try_from(i).ok()?);
                m
            }
            Some(_) => return None,
            None => m,
        };
        let (size, scale) = match m.split_once('@') {
            Some((size, scale)) => (size, scale.parse::<u16>().ok().filter(|s| *s > 0)?),
            None => (m, 100),
        };
        let (w, h) = size.split_once('x')?;
        monitors.push(Mode {
            w: w.parse().ok().filter(|w| *w > 0)?,
            h: h.parse().ok().filter(|h| *h > 0)?,
            scale,
        });
    }
    (monitors.len() <= MAX_MONITORS).then_some(())?;
    Some((monitors, primary?))
}

/// `tilt radius`: a tilt between straight down and straight up, a circle; and what
/// follows them, if anything.
fn parse_frame(text: &str) -> Option<(ProfileFrame, &str)> {
    let (tilt, rest) = text.split_once(' ')?;
    let (radius, tail) = rest.split_once(' ').unwrap_or((rest, ""));
    Some((
        ProfileFrame {
            tilt: layout::parse_tilt(tilt)?,
            radius: layout::parse_radius(radius)?,
        },
        tail,
    ))
}

/// `0 1 2 / 3 4`: rows of places in a profile's monitors.
fn parse_rows(text: &str) -> Option<Vec<Vec<usize>>> {
    text.split(" / ")
        .map(|r| {
            r.split(' ')
                .map(|i| i.parse().ok())
                .collect::<Option<Vec<usize>>>()
        })
        .collect()
}

/// A profile's monitors once the PC made them: `made` pairs the numbers the PC gave
/// them with the profile's places, in the order of its monitors. In the profile's
/// `frame`, each stands around the user's center `now` (eye and yaw), tilted as it
/// was, as it stood around the center it was saved with, so whatever is worked out as
/// seen from the eye (the rows the PC gets, "Line up", "In front", the magnet) sees
/// the profile as it was; without a frame, where it was in the room. And its `rows`
/// (by place in its monitors) by the PC's numbers.
pub fn standing<K: Key>(
    made: &[(K, Placement)],
    frame: Option<ProfileFrame>,
    rows: &[Vec<usize>],
    now: (Vec3, f32),
) -> (Vec<(K, Placement)>, Vec<Vec<K>>) {
    let placed = made
        .iter()
        .map(|(id, p)| (*id, stand(*p, frame, now)))
        .collect();
    let rows = rows
        .iter()
        .map(|r| r.iter().filter_map(|&i| made.get(i).map(|m| m.0)).collect())
        .filter(|r: &Vec<K>| !r.is_empty())
        .collect();
    (placed, rows)
}

/// A place of a profile, as it stands around the user's center `now` (see [`standing`]):
/// the same for a monitor and for one of the PC's own displays, which share a frame.
pub fn stand(place: Placement, frame: Option<ProfileFrame>, now: (Vec3, f32)) -> Placement {
    let mut p = frame.map_or(place, |f| Frame::tilted(now.0, now.1, f.tilt).place(place));
    p.rotation = p.rotation.normalize();
    p
}

/// The profiles `profiles.txt` holds, in order:
///
/// ```text
/// format 2
///
/// [0]
/// name Work
/// monitors 2560x1440 *2560x1440@150 1440x2560
/// shown 0123456789abcdef:100
/// place 0 -1.1 0 -0.9 0 0.38 0 0.92 0.77
/// place 1 0 0 -1.2 0 0 0 1 0.77
/// place 2 1 0 -0.95 0 -0.36 0 0.93 0.43
/// shown-place 0123456789abcdef:100 0 -0.8 -1 0 0 0 1 0.6
/// frame 0 1.3
/// rows 0 1 2
/// ```
///
/// The numbers of the sections give the order (files of the builds with three
/// slots may skip a number); sections of one number follow each other as they stand,
/// each a profile (the profiles are numbered anew when written). A file without the
/// format line is not read at all (a newer format's is left alone, see `persist`).
/// Within, a line of a profile whose first word this version does not know is kept in
/// the profile (see [`Profile::extra`]), and so is what follows the words it reads on a
/// line of fixed length (see [`Profile::tails`]). What is not a profile of this
/// version's is kept in what comes back, as it was, to be written again: lines before
/// the first section (after the format line), and whole sections (at the end, each
/// after an empty line, in their order): those past [`MAX_PROFILES`] (their number
/// never below `MAX_PROFILES`, so that they stay behind the profiles written before
/// them), one with a line it knows but cannot read, one whose number is not one. The
/// profiles read are the others; what was passed over comes back counted (a section
/// once, at its `[n]` line).
pub fn parse(text: &str) -> Result<(Slots, Skipped), LoadError> {
    let mut read = Vec::<Section>::new();
    let mut skipped = Skipped::default();
    // Sections kept whole, with the line each starts on.
    let mut whole: Vec<(usize, Vec<String>)> = Vec::new();
    // The section being read: its number (none: it is not a profile), the line it
    // starts on, and its lines.
    let mut current: Option<(Option<usize>, usize, Draft)> = None;
    for (n, line) in persist::body(File::Profiles, text)? {
        if line.is_empty() {
            continue;
        }
        if let Some(slot) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            finish(current.take(), &mut read, &mut whole, &mut skipped);
            let draft = Draft {
                raw: vec![line.to_string()],
                ..Draft::default()
            };
            current = Some((slot.parse::<usize>().ok(), n, draft));
            continue;
        }
        match &mut current {
            Some((slot, _, draft)) => {
                draft.raw.push(line.to_string());
                // The lines of a section that is no profile are not read.
                if slot.is_some() {
                    match draft.line(&line) {
                        Took::Yes => {}
                        Took::Unknown => draft.extra.push(line.to_string()),
                        Took::Bad => draft.bad = true,
                    }
                }
            }
            None => skipped.kept.head_line(&line),
        }
    }
    finish(current, &mut read, &mut whole, &mut skipped);
    // By number, and as they stand within one.
    read.sort_by_key(|(slot, n, ..)| (*slot, *n));
    let mut out = empty();
    for (slot, n, profile, mut raw) in read {
        if out.len() < MAX_PROFILES {
            out.push(profile);
        } else {
            if slot < MAX_PROFILES
                && let Some(header) = raw.first_mut()
            {
                *header = format!("[{MAX_PROFILES}]");
            }
            whole.push((n, raw));
        }
    }
    whole.sort_by_key(|(n, _)| *n);
    for (_, raw) in &whole {
        // As `write_text` puts a section: an empty line, then the section.
        skipped.kept.line("");
        for line in raw {
            skipped.kept.line(line);
        }
    }
    Ok((out, skipped))
}

/// A section read: its number, the line it starts on, the profile, its lines.
type Section = (usize, usize, Profile, Vec<String>);

/// The end of a section: a profile, or a section to be kept whole (and counted).
fn finish(
    section: Option<(Option<usize>, usize, Draft)>,
    read: &mut Vec<Section>,
    whole: &mut Vec<(usize, Vec<String>)>,
    skipped: &mut Skipped,
) {
    let Some((slot, n, mut draft)) = section else {
        return;
    };
    let raw = std::mem::take(&mut draft.raw);
    match slot.and_then(|slot| Some((slot, draft.profile()?))) {
        Some((slot, profile)) => read.push((slot, n, profile, raw)),
        None => {
            skipped.line(n);
            whole.push((n, raw));
        }
    }
}

/// The text of `profiles.txt` (see [`parse`]), added to `out` (a buffer kept between
/// saves).
pub fn write_text(out: &mut String, profiles: &Slots) {
    use std::fmt::Write as _;
    persist::write_format(File::Profiles, out);
    for (i, p) in profiles.iter().enumerate() {
        let _ = writeln!(out, "\n[{i}]");
        p.write_text(out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Quat;
    use prostir_proto::state::DisplayId;

    fn text_of(profiles: &Slots) -> String {
        let mut text = String::new();
        write_text(&mut text, profiles);
        text
    }

    /// `text` read, with nothing passed over.
    fn read(text: &str) -> Slots {
        let (slots, skipped) = parse(text).unwrap();
        assert!(skipped.is_empty(), "{skipped:?} in {text:?}");
        slots
    }

    fn place(x: f32) -> Placement {
        Placement {
            position: Vec3::new(x, 0.5, -1.25),
            rotation: Quat::IDENTITY,
            width: 1.2,
        }
    }

    fn sample() -> Profile {
        let laptop = DisplayKey::new(PcId([0xab; 8]), DisplayId(100));
        Profile {
            name: None,
            auto: Vec::new(),
            monitors: vec![
                Mode::new(2560, 1440),
                Mode {
                    scale: 150,
                    ..Mode::new(2560, 1440)
                },
                Mode::new(1440, 2560),
            ],
            primary: 1,
            shown: vec![laptop],
            shown_places: vec![(laptop, place(0.25))],
            places: vec![place(-1.0), place(0.0), place(1.0)],
            frame: Some(ProfileFrame {
                tilt: 0.0,
                radius: 1.3,
            }),
            rows: vec![vec![0, 1], vec![2]],
            extra: Vec::new(),
            tails: BTreeMap::new(),
        }
    }

    /// Monitors in Auto go on a line of their own and read back; a profile without
    /// the line (saved before Auto) has none; one naming a monitor it does not have
    /// keeps its monitors, none in Auto; a line that is not numbers is not read.
    #[test]
    fn auto_reads_back() {
        let p = Profile {
            auto: vec![0, 2],
            ..sample()
        };
        let text = text_of(&vec![p.clone()]);
        assert!(text.contains("\nauto 0 2\n"), "{text}");
        assert_eq!(read(&text), vec![p]);
        assert!(!text_of(&vec![sample()]).contains("auto"));
        let far = text.replace("auto 0 2", "auto 0 7");
        assert_eq!(read(&far)[0].auto, Vec::<usize>::new());
        let (slots, _) = parse(&text.replace("auto 0 2", "auto x")).unwrap();
        assert!(slots.is_empty(), "{slots:?}");
    }

    /// The text of the file: the format line, then each profile in order after an
    /// empty line, its name first where it has one.
    #[test]
    fn the_text_of_the_file() {
        let mut profiles = empty();
        assert_eq!(text_of(&profiles), "format 2\n");
        profiles.push(Profile {
            name: Some("Робота вдома".into()),
            auto: Vec::new(),
            ..sample()
        });
        let place = "-1 0.5 -1.25 0 0 0 1 1.2";
        assert_eq!(
            text_of(&profiles),
            format!(
                "format 2\n\n[0]\nname Робота вдома\nmonitors 2560x1440 *2560x1440@150 1440x2560\n\
                 shown abababababababab:100\n\
                 place 0 {place}\nplace 1 0 0.5 -1.25 0 0 0 1 1.2\nplace 2 1 0.5 -1.25 0 0 0 1 1.2\n\
                 shown-place abababababababab:100 0.25 0.5 -1.25 0 0 0 1 1.2\n\
                 frame 0 1.3\nrows 0 1 / 2\n"
            )
        );
    }

    /// A name is kept on one line, without spaces around it, as long as the protocol
    /// carries; an empty one is none.
    #[test]
    fn names_are_kept_clean() {
        assert_eq!(clean_name("  Робота\nвдома\t"), Some("Робота вдома".into()));
        assert_eq!(clean_name(" \n "), None);
        let long = clean_name(&"ї".repeat(100)).unwrap();
        assert_eq!(long.len(), MAX_DISPLAY_NAME);
        // Turning the text around, or a number only: not kept.
        assert_eq!(clean_name("\u{202E}krow\u{202C}"), Some("krow".into()));
        assert_eq!(clean_name(" 12 "), None);
        assert_eq!(clean_name("Room 12"), Some("Room 12".into()));
    }

    /// The files of the builds with three slots, numbers skipped, read in their order;
    /// more than [`MAX_PROFILES`]: the last ones are not profiles here, but kept whole.
    #[test]
    fn slots_become_a_list() {
        let good = "monitors *2560x1440\n";
        let read_back = read(&format!("format 2\n\n[2]\nname Ігри\n{good}\n[0]\n{good}"));
        assert_eq!(read_back.len(), 2);
        assert_eq!(read_back[0].name, None);
        assert_eq!(read_back[1].name.as_deref(), Some("Ігри"));
        let many = (0..MAX_PROFILES + 2).fold(String::new(), |mut all, i| {
            all.push('[');
            all.push_str(&i.to_string());
            all.push_str("]\n");
            all.push_str(good);
            all
        });
        let (profiles, skipped) = parse(&format!("format 2\n{many}")).unwrap();
        assert_eq!(profiles.len(), MAX_PROFILES);
        assert_eq!(skipped.count, 0);
        assert_eq!(
            skipped.kept.as_str(),
            format!("\n[20]\n{good}\n[21]\n{good}")
        );
    }

    #[test]
    fn roundtrip() {
        let mut profiles = empty();
        profiles.push(sample());
        profiles.push(Profile {
            name: Some("Кіно".into()),
            auto: Vec::new(),
            monitors: vec![Mode::new(1920, 1080)],
            primary: 0,
            shown: Vec::new(),
            shown_places: Vec::new(),
            places: vec![Placement {
                position: Vec3::new(0.0, 0.5, -1.0),
                rotation: Quat::from_rotation_y(0.25),
                width: 1.2,
            }],
            frame: Some(ProfileFrame {
                tilt: layout::OVERHEAD_PITCH,
                radius: 1.35,
            }),
            rows: Vec::new(),
            extra: Vec::new(),
            tails: BTreeMap::new(),
        });
        let back = read(&text_of(&profiles));
        assert_eq!(back[0], profiles[0]);
        let (a, b) = (&back[1], &profiles[1]);
        assert_eq!(a.name, b.name);
        assert!(a.places[0].rotation.angle_between(b.places[0].rotation) < 1e-4);
        assert_eq!(a.frame, b.frame);
        // A profile saved before its monitors had places: none, no frame, no rows, and
        // none for its displays, which share the frame.
        let mut unplaced = sample();
        unplaced.places.clear();
        unplaced.shown_places.clear();
        unplaced.rows.clear();
        unplaced.frame = None;
        let text = text_of(&vec![unplaced.clone()]);
        assert!(!text.contains("frame"));
        assert_eq!(read(&text)[0], unplaced);
        // Places without a frame: where they were in the room.
        let mut in_room = sample();
        in_room.frame = None;
        let text = text_of(&vec![sample(), in_room.clone()]);
        assert_eq!(read(&text)[1], in_room);
    }

    /// The places of the PC's own displays shown go on lines of their own, by the key
    /// `shown` has, and read back; a profile saved before them has none, so a switch
    /// leaves those displays where they are; a version before them passes the lines
    /// over (each starts with a word no earlier line has), and a profile whose
    /// displays have no places is written as it was.
    #[test]
    fn the_places_of_shown_displays_read_back() {
        let p = sample();
        let text = text_of(&vec![p.clone()]);
        assert!(
            text.contains("\nshown-place abababababababab:100 0.25 0.5 -1.25 0 0 0 1 1.2\n"),
            "{text}"
        );
        assert_eq!(read(&text), vec![p.clone()]);
        // What an older version knows: none of the new lines starts with its words.
        let known = [
            "name", "monitors", "auto", "shown", "place", "frame", "rows",
        ];
        for line in text.lines().filter(|l| l.starts_with("shown-")) {
            assert!(!known.contains(&line.split(' ').next().unwrap()), "{line}");
        }
        // The same profile without the lines (an older file): no places for them.
        let old: String = text
            .lines()
            .filter(|l| !l.starts_with("shown-place"))
            .fold(String::new(), |all, l| all + l + "\n");
        let back = read(&old);
        assert_eq!(back[0].shown, p.shown);
        assert!(back[0].shown_places.is_empty());
        assert_eq!(back[0].places, p.places);
        // And written back as that profile is, there are none either.
        assert!(!text_of(&back).contains("shown-place"));
        // A display with no place saved: the others keep theirs, in the order of
        // `shown`.
        let (a, b) = (
            DisplayKey::new(PcId([1; 8]), DisplayId(5)),
            DisplayKey::new(PcId([1; 8]), DisplayId(6)),
        );
        let two = Profile {
            shown: vec![b, a, p.shown[0]],
            shown_places: vec![(b, place(-0.5)), (p.shown[0], place(0.5))],
            ..p.clone()
        };
        assert_eq!(read(&text_of(&vec![two.clone()])), vec![two]);
        // A place of a display that is not shown, or without the monitors' places
        // (which have the frame), says nothing and goes; one that cannot be read, or
        // one display twice, is not a profile.
        let elsewhere = text.replace(
            "shown-place abababababababab:100",
            "shown-place 0000000000000001:7",
        );
        assert!(read(&elsewhere)[0].shown_places.is_empty());
        let without: String = text
            .lines()
            .filter(|l| {
                !l.starts_with("place ") && !l.starts_with("frame") && !l.starts_with("rows")
            })
            .fold(String::new(), |all, l| all + l + "\n");
        let back = read(&without);
        assert!(back[0].places.is_empty() && back[0].shown_places.is_empty());
        let line = "shown-place abababababababab:100 0.25 0.5 -1.25 0 0 0 1 1.2\n";
        for bad in [
            format!("{text}{line}"),
            text.replace("0.25 0.5 -1.25 0 0 0 1 1.2", "x 0.5 -1.25 0 0 0 1 1.2"),
            text.replace("0.25 0.5 -1.25 0 0 0 1 1.2", "0.25 0.5 -1.25 0 0 0 1 0"),
            text.replace("shown-place abababababababab:100", "shown-place abab:100"),
        ] {
            let (slots, skipped) = parse(&bad).unwrap();
            assert!(slots.is_empty() && !skipped.is_empty(), "{bad}");
        }
    }

    /// A profile of a PC that was forgotten loses the places of its displays too.
    #[test]
    fn a_forgotten_pc_takes_the_places_of_its_displays() {
        let mut profiles = vec![sample()];
        assert!(forget_pc(&mut profiles, PcId([0xab; 8])));
        assert!(profiles[0].shown.is_empty() && profiles[0].shown_places.is_empty());
        // A profile whose place for a display went alone (none of `shown`) counts too.
        let mut profiles = vec![sample()];
        profiles[0].shown.clear();
        assert!(forget_pc(&mut profiles, PcId([0xab; 8])));
        assert!(profiles[0].shown_places.is_empty());
    }

    /// Saved with the monitors, a display of the PC stands in the same frame: as seen
    /// from the center it was saved around, it comes back around wherever the user is
    /// then, like the monitors; in cinema it is the desk's place that is saved; a
    /// display with no place, or a place that is not one, has none saved; and with
    /// no places for the monitors there are none for the displays (no frame).
    #[test]
    fn a_shown_display_is_saved_in_the_monitors_frame() {
        let saved_at = (Vec3::new(0.2, 1.2, -0.1), 0.4);
        let later = (Vec3::new(-0.5, 1.0, 0.3), -1.1);
        let monitors = [(7_u32, Mode::new(2560, 1440))];
        let key = |n: u32| DisplayKey::new(PcId([9; 8]), DisplayId(n));
        let mirror = Placement {
            position: Vec3::new(0.1, -0.2, -1.0),
            ..place(0.0)
        };
        let live = Arrangement {
            placements: std::iter::once((7, place(0.0))).collect(),
            sizes: std::collections::HashMap::new(),
            center: Some(saved_at),
            radius: Some(1.4),
            tilt: 0.0,
        };
        let shown = vec![
            (key(1), Some(mirror)),
            (key(2), None),
            (
                key(3),
                Some(Placement {
                    width: f32::NAN,
                    ..mirror
                }),
            ),
        ];
        let p = Profile::of(&monitors, Some(7), shown.clone(), &live, None, &[]);
        assert_eq!(p.shown, [key(1), key(2), key(3)]);
        assert_eq!(p.shown_places.len(), 1);
        assert_eq!(p.shown_places[0].0, key(1));
        // Back as it was where the profile was saved, and as seen from the eye
        // wherever the user is now, with the monitor.
        let at = |q: &Placement, around: (Vec3, f32)| {
            Frame::upright(around.0, around.1).unplace(*q).position
        };
        let back = stand(p.shown_places[0].1, p.frame, saved_at);
        assert!(back.position.distance(mirror.position) < 1e-5);
        let moved = stand(p.shown_places[0].1, p.frame, later);
        assert!(at(&moved, later).distance(at(&mirror, saved_at)) < 1e-5);
        let monitor = stand(p.places[0], p.frame, later);
        assert!(
            at(&monitor, later).distance(at(&place(0.0), saved_at)) < 1e-5,
            "the monitor moves the same way"
        );
        // In cinema: the desk's place, not the cinema view's.
        let view = Arrangement {
            placements: std::iter::once((7, place(0.3))).collect(),
            ..live.clone()
        };
        let p = Profile::of(&monitors, None, shown.clone(), &view, Some(&live), &[]);
        assert_eq!(p.shown_places.len(), 1);
        // No place for the monitor: none for the display, no frame.
        let nowhere = Arrangement {
            placements: std::collections::HashMap::new(),
            ..live
        };
        let p = Profile::of(&monitors, None, shown, &nowhere, None, &[]);
        assert!(p.places.is_empty() && p.shown_places.is_empty() && p.frame.is_none());
        assert_eq!(p.shown.len(), 3, "still shown");
    }

    /// Files of 0.1 and of the builds before this format are not read at all, one of
    /// a newer format is none of this version's to read. Within one, a line this
    /// version does not know is kept in its profile and the rest read as without it;
    /// a profile with a line it knows but cannot read is not read, and the others
    /// are; lines before any slot and a slot that is not a number are no profiles, and
    /// kept. A file of another system's line ends reads the same.
    #[test]
    fn what_is_not_read() {
        let old = "[0]\nmonitors 2560x1440 *1440x2560\nmirror on\npreset wall\n";
        assert_eq!(parse(old).err(), Some(LoadError::Format));
        assert_eq!(parse("").err(), Some(LoadError::Format));
        assert_eq!(parse("format 3\n[0]\n").err(), Some(LoadError::Newer(3)));
        let place = "0 0 -1 0 0 0 1 1.2";
        let two = format!("monitors 2560x1440 *2560x1440\nplace 0 {place}\nplace 1 {place}\n");
        let good = format!("{two}frame 0 1.3\n");
        let profile = read(&format!("format 2\n[0]\n{good}"))[0].clone();
        // Unknown lines: kept in the profile, which is read as without them.
        for extra in ["preset wall\n", "mirror on\n", "lens 2\n"] {
            let (slots, skipped) = parse(&format!("format 2\n[0]\n{good}{extra}")).unwrap();
            let kept = Profile {
                extra: vec![extra.trim_end().to_owned()],
                ..profile.clone()
            };
            assert_eq!(slots.first(), Some(&kept), "{extra:?}");
            assert!(skipped.is_empty(), "{extra:?}");
        }
        let crlf = format!("format 2\n[0]\n{good}").replace('\n', "\r\n");
        assert_eq!(read(crlf.trim_end()).first(), Some(&profile));
        // Places that are not all there: none, laid out by the preset.
        let one = read(&format!(
            "format 2\n[0]\nmonitors 2560x1440 *2560x1440\nplace 0 {place}\nframe 0 1.3\n"
        ));
        let one = &one[0];
        assert!(one.places.is_empty() && one.frame.is_none());
        // Rows of a monitor it does not have, or one that names a monitor twice, say
        // nothing: the profile is read.
        for rows in ["rows 0 2\n", "rows 0 / 0 1\n"] {
            let (slots, _) = parse(&format!("format 2\n[0]\n{good}{rows}")).unwrap();
            assert_eq!(slots.first(), Some(&profile), "{rows}");
        }
        // A value it cannot read: that profile only.
        let many = ["1920x1080"; 11].join(" ");
        for bad in [
            "monitors 2560x1440 2560x1440\n".to_owned(),
            "monitors *2560x1440 *2560x1440\n".to_owned(),
            format!("monitors *{many}\n"),
            "monitors *2560x1440@0\n".to_owned(),
            "monitors *0x1440\n".to_owned(),
            "monitors *2560x1440\nshown 3\n".to_owned(),
            format!("monitors 2560x1440 *2560x1440\nplace 0 {place}\nplace 0 {place}\n"),
            format!("monitors *2560x1440\nplace x {place}\n"),
            format!("{good}rows 0 x\n"),
            format!("{good}frame 0 1.3\n"),
            format!("{two}frame 2 1.3\n"),
            "shown 0123456789abcdef:3\n".to_owned(),
            "name a\nname b\nmonitors *2560x1440\n".to_owned(),
        ] {
            let text = format!("format 2\n[0]\n{bad}\n[2]\n{good}");
            let (slots, skipped) = parse(&text).unwrap();
            assert_eq!(
                slots,
                std::slice::from_ref(&profile),
                "{bad:?}: only the other one"
            );
            assert_eq!(skipped.first, Some(2), "{bad:?}");
        }
        // Lines before any section and a section that is not a number are no
        // profiles, and kept as they were; a section of a number twice is a profile.
        let (slots, skipped) = parse(&format!(
            "format 2\n{good}[0]\n{good}[0]\n{good}[x]\n{good}"
        ))
        .unwrap();
        assert_eq!(slots, [profile.clone(), profile]);
        assert_eq!((skipped.count, skipped.first), (1, Some(16)));
        assert_eq!(skipped.kept.head_str(), good);
        assert_eq!(skipped.kept.as_str(), format!("\n[x]\n{good}"));
    }

    /// Sections of one number are all profiles, in the order they stand, and the file
    /// is the same from the first write on: the profiles are numbered anew, so a kept
    /// section never takes the number of one that is gone (`[0]` `[5]` `[5]` `[5]` was
    /// 2, 3, then 4 profiles over restarts). Sections kept whole stay so; those past the
    /// limit stay behind, whatever their number.
    #[test]
    fn sections_of_one_number_are_all_profiles() {
        let section = |name: &str| format!("\n[5]\nname {name}\nmonitors *2560x1440\n");
        let text = format!(
            "format 2\n\n[0]\nname a\nmonitors *2560x1440\n{}{}{}",
            section("b"),
            section("c"),
            section("d")
        );
        let names = |slots: &Slots| -> Vec<String> {
            slots.iter().map(|p| p.name.clone().unwrap()).collect()
        };
        let mut text = text;
        let mut first = None;
        for restart in 0..4 {
            let (slots, skipped) = parse(&text).unwrap();
            assert_eq!(names(&slots), ["a", "b", "c", "d"], "restart {restart}");
            assert!(skipped.is_empty() && skipped.kept.is_empty());
            let again = text_of(&slots);
            assert_eq!(
                *first.get_or_insert_with(|| again.clone()),
                again,
                "restart {restart}"
            );
            text = again;
        }
        // The same number past the limit: the profiles first, in order; the others
        // kept whole, behind them, with a number from the limit up.
        let many = (0..MAX_PROFILES + 2).fold(String::from("format 2\n"), |all, i| {
            all + &format!("\n[0]\nname n{i}\nmonitors *2560x1440\n")
        });
        let mut text = many;
        for restart in 0..3 {
            let (slots, skipped) = parse(&text).unwrap();
            assert_eq!(slots.len(), MAX_PROFILES, "restart {restart}");
            for (i, p) in slots.iter().enumerate() {
                assert_eq!(p.name.as_deref(), Some(format!("n{i}").as_str()));
            }
            let kept = format!(
                "\n[{MAX_PROFILES}]\nname n{}\nmonitors *2560x1440\n\n[{MAX_PROFILES}]\nname n{}\nmonitors *2560x1440\n",
                MAX_PROFILES,
                MAX_PROFILES + 1
            );
            assert_eq!(skipped.kept.as_str(), kept, "restart {restart}");
            let mut written = text_of(&slots);
            let mut k = skipped.kept;
            k.apply(&mut written);
            text = written;
        }
    }

    /// What is no profile of this version's is kept as it was, and comes back when the
    /// file is written: lines before the first section (right after the format line),
    /// and sections whole at the end (each after an empty line, in their order) that are
    /// of a number that is not one, or with a line it knows but cannot read. Written and
    /// read again, it is the same, and a profile next to them is read as without them.
    #[test]
    fn what_is_no_profile_is_kept_whole() {
        let good = "monitors *2560x1440\n";
        let bad = "monitors *2560x1440\nmonitors *1x1\nlens 2\n";
        let text = format!(
            "format 2\nfirst 1\nsecond 2\n[0]\n{good}\n[x]\nlens 3\n{good}\n[1]\n{bad}\
             \n[2]\n{good}bend 4\n"
        );
        let (slots, skipped) = parse(&text).unwrap();
        assert_eq!(slots.len(), 2);
        assert_eq!(slots[1].extra, ["bend 4"]);
        // The two sections, once each, at their `[n]` lines.
        assert_eq!((skipped.count, skipped.first), (2, Some(7)));
        assert_eq!(skipped.kept.head_str(), "first 1\nsecond 2\n");
        let whole = format!("\n[x]\nlens 3\n{good}\n[1]\n{bad}");
        assert_eq!(skipped.kept.as_str(), whole);
        let mut written = text_of(&slots);
        let mut kept = skipped.kept;
        kept.apply(&mut written);
        assert_eq!(
            written,
            format!("format 2\nfirst 1\nsecond 2\n\n[0]\n{good}\n[1]\n{good}bend 4\n{whole}")
        );
        // Again: the same profiles, the same lines kept, the same text.
        let (again, skipped) = parse(&written).unwrap();
        assert_eq!(again, slots);
        assert_eq!(skipped.kept.head_str(), "first 1\nsecond 2\n");
        assert_eq!(skipped.kept.as_str(), whole);
        let mut twice = text_of(&again);
        let mut kept = skipped.kept;
        kept.apply(&mut twice);
        assert_eq!(twice, written);
    }

    /// What a newer version put after the words of a line of fixed length (`place`,
    /// `shown-place`, `shown`, `frame`) is kept with the profile and put back on that
    /// line, whatever the profile is called; a profile saved anew from the setup has
    /// none. The profile is read whole, nothing is passed over.
    #[test]
    fn a_field_added_to_a_line_stays_on_it() {
        let text = "format 2\n\n[0]\nname Work\nmonitors *2560x1440 1440x2560\n\
                    shown 0123456789abcdef:100 hidden\n\
                    place 0 -1 0 -0.9 0 0 0 1 0.77 roll 0.1\n\
                    place 1 1 0 -0.9 0 0 0 1 0.43 a b c\n\
                    shown-place 0123456789abcdef:100 0 -0.8 -1 0 0 0 1 0.6 note\n\
                    frame 0 1.3 soft edge\n\
                    rows 0 1\nbend 4\n";
        let (mut slots, skipped) = parse(text).unwrap();
        assert!(skipped.is_empty() && skipped.kept.is_empty());
        let p = &slots[0];
        assert_eq!(p.tails.len(), 5);
        assert_eq!(p.tails["place 0"], "roll 0.1");
        assert_eq!(p.tails["frame"], "soft edge");
        assert_eq!(
            (p.places.len(), p.shown.len(), p.shown_places.len()),
            (2, 1, 1)
        );
        assert_eq!(text_of(&slots), text);
        // Named anew, it is still there; a second profile has none of it.
        slots[0].name = Some("Home".into());
        assert_eq!(text_of(&slots), text.replace("name Work", "name Home"));
        // A place that is not one (a width of nothing) is still no place: the profile
        // is not read, and is kept whole, with what follows its words.
        let bad = text.replace("0.77 roll 0.1", "0 roll 0.1");
        let (read, skipped) = parse(&bad).unwrap();
        assert!(read.is_empty());
        assert_eq!((skipped.count, skipped.first), (1, Some(3)));
        assert!(
            skipped
                .kept
                .as_str()
                .contains("place 0 -1 0 -0.9 0 0 0 1 0 roll 0.1\n")
        );
        // Nothing of it with the current setup saved over it.
        let live = Arrangement {
            placements: std::iter::once((7, place(0.0))).collect(),
            sizes: std::collections::HashMap::new(),
            center: Some((Vec3::ZERO, 0.0)),
            radius: Some(1.3),
            tilt: 0.0,
        };
        let saved = Profile::of(
            &[(7_u32, Mode::new(2560, 1440))],
            Some(7),
            Vec::new(),
            &live,
            None,
            &[],
        );
        assert!(saved.tails.is_empty() && saved.extra.is_empty());
    }

    /// A PC forgotten leaves the profiles that showed its displays, and only its own.
    #[test]
    fn a_forgotten_pc_leaves_the_profiles() {
        let mut profiles = empty();
        let mut p = sample();
        let other = DisplayKey::new(PcId([1; 8]), DisplayId(100));
        p.shown.push(other);
        profiles.push(sample());
        profiles.push(p);
        assert!(forget_pc(&mut profiles, PcId([0xab; 8])));
        assert_eq!(profiles[1].shown, [other]);
        assert!(profiles[0].shown.is_empty());
        assert!(!forget_pc(&mut profiles, PcId([0xab; 8])));
    }

    /// Saved in its own frame, a profile comes back around wherever the user is
    /// then as it stood around them when it was saved, tilted or not; in cinema the
    /// desk arrangement is saved, not the cinema view.
    #[test]
    fn a_profile_stands_around_the_user_as_saved() {
        let saved_at = (Vec3::new(0.2, 1.2, -0.1), 0.4);
        let later = (Vec3::new(-0.5, 1.0, 0.3), -1.1);
        let monitors = [(7_u32, Mode::new(2560, 1440)), (9, Mode::new(1440, 2560))];
        let room = [(7, place(-0.4)), (9, place(0.6))];
        let live = Arrangement {
            placements: room.into_iter().collect(),
            sizes: std::collections::HashMap::new(),
            center: Some(saved_at),
            radius: Some(1.4),
            tilt: 0.0,
        };
        for tilt in [0.0, layout::OVERHEAD_PITCH] {
            let p = Profile::of(
                &monitors,
                Some(9),
                Vec::new(),
                &Arrangement {
                    tilt,
                    ..live.clone()
                },
                None,
                &[vec![7, 9]],
            );
            assert_eq!(p.primary, 1);
            assert_eq!(p.frame, Some(ProfileFrame { tilt, radius: 1.4 }));
            assert_eq!(p.rows, vec![vec![0, 1]]);
            let made: Vec<(u32, Placement)> = [7, 9].into_iter().zip(p.places.clone()).collect();
            let (back, rows) = standing(&made, p.frame, &p.rows, saved_at);
            assert_eq!(rows, vec![vec![7, 9]]);
            for ((_, b), (_, r)) in back.iter().zip(&room) {
                assert!(b.position.distance(r.position) < 1e-5, "{tilt}");
                assert!(b.rotation.angle_between(r.rotation) < 1e-4);
            }
            // Elsewhere: the same as seen from the eye.
            let (moved, _) = standing(&made, p.frame, &p.rows, later);
            let seen =
                |q: &Placement, at: (Vec3, f32)| Frame::upright(at.0, at.1).unplace(*q).position;
            for ((_, m), (_, r)) in moved.iter().zip(&room) {
                assert!(seen(m, later).distance(seen(r, saved_at)) < 1e-5);
            }
        }
        // Without a frame: where they were in the room, wherever the user is.
        let made: Vec<(u32, Placement)> = room.to_vec();
        let (back, _) = standing(&made, None, &[], later);
        assert_eq!(back, made);
        // In cinema: the desk.
        let view = Arrangement {
            placements: std::iter::once((7, place(0.0))).collect(),
            ..live.clone()
        };
        let p = Profile::of(&monitors, None, Vec::new(), &view, Some(&live), &[]);
        assert_eq!((p.places.len(), p.primary), (2, 0));
        // Not every monitor placed: no places, no rows, no frame.
        let p = Profile::of(&monitors, None, Vec::new(), &view, None, &[vec![7]]);
        assert!(p.places.is_empty() && p.rows.is_empty() && p.frame.is_none());
    }

    /// Whatever the setup (any number of monitors, places that went wrong, a center
    /// that is not one), what is saved is read back whole: nothing passed over.
    #[test]
    fn any_profile_saved_reads_back() {
        struct Rng(u64);
        impl Rng {
            fn next(&mut self) -> u64 {
                self.0 = self
                    .0
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                self.0 >> 33
            }
            fn float(&mut self) -> f32 {
                match self.next() % 12 {
                    0 => f32::NAN,
                    1 => f32::INFINITY,
                    _ => (self.next() % 4000) as f32 / 1000.0 - 2.0,
                }
            }
        }
        let mut rng = Rng(7);
        for case in 0..500 {
            let n = 1 + rng.next() as usize % 15;
            let monitors: Vec<(u32, Mode)> = (0..n as u32)
                .map(|i| {
                    let w = 1 + rng.next() as u32 % 8000;
                    let h = 1 + rng.next() as u32 % 8000;
                    let scale = [100, 125, 150, 200][rng.next() as usize % 4];
                    (i, Mode { w, h, scale })
                })
                .collect();
            let mut placements = std::collections::HashMap::new();
            for m in &monitors {
                if rng.next().is_multiple_of(20) {
                    continue;
                }
                let p = Placement {
                    position: Vec3::new(rng.float(), rng.float(), rng.float()),
                    rotation: Quat::from_rotation_y(rng.float()),
                    width: rng.float().abs(),
                };
                placements.insert(m.0, p);
            }
            let live = Arrangement {
                placements,
                sizes: std::collections::HashMap::new(),
                center: Some((Vec3::new(rng.float(), 1.0, 0.0), rng.float())),
                radius: Some(rng.float()),
                tilt: rng.float(),
            };
            let rows = vec![(0..n as u32).collect()];
            let p = Profile::of(&monitors, Some(0), Vec::new(), &live, None, &rows);
            assert!(p.monitors.len() <= MAX_MONITORS);
            let text = text_of(&vec![p.clone()]);
            let (back, skipped) = parse(&text).unwrap();
            assert!(skipped.is_empty(), "case {case}: {skipped:?}\n{text}");
            let back = &back[0];
            assert_eq!(back.monitors, p.monitors, "case {case}");
            assert_eq!(back.places.len(), p.places.len(), "case {case}");
        }
    }
}
