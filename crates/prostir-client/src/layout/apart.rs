//! Room made for a monitor while it is resized: the others out of its way, at every
//! step and as little as it takes, so no two ever cut into each other.
//!
//! Each step is worked out from where everything stood when the resize began, not from
//! the step before: the others stand where they stood until the resized one reaches
//! them, and go back as it gets smaller again, with no drift. Only which way one gives
//! way to another is kept from step to step (a [`Contact`]): across the edge they met
//! at, as long as they touch. Chosen anew each step, or from how they stood at first, it
//! could turn as they grow, or go along the edge they met at, and a hair's overlap would
//! take a whole width to clear: a jump.
//!
//! (`make_room` is for one change at once: a monitor put into a row. It moves by whole
//! rules, over or under a row and further away, which would jump as a hand resizes.)

#![forbid(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

use glam::{DVec3, Vec3};
use prostir_layout::m;
use prostir_layout::space::{
    CUT_SLACK, Face, Frame, PixelSize, azimuth, cut, cut_depth, seen_over, unwrap,
};

use super::arrange::{along_row, lifted};
use super::{Key, Placement};

/// How much deeper two may come to be seen into each other than they were (radians):
/// half a millimetre a metre away, as [`CUT_SLACK`] in the room, and less than a pixel
/// of the headset (0.0007 at 25 pixels a degree). By depth, not by area: a corner over
/// a corner is a small area however deep it is.
pub const SEEN_SLACK: f64 = 0.0005;

/// Two seen into each other no deeper than this when the resize began (radians, three
/// degrees) met at an edge or a corner: what is seen of both gets no wider either (see
/// [`Look::shared`]). Deeper, one was put in front of the other: as wide as the smaller
/// of the two then, it could only be made no wider by a jump to its edge.
const CORNER: f64 = 0.05;

/// How close to the least it takes a monitor is pushed (metres on a wall or up and
/// down, radians round the eye).
const NEAR: f32 = 5e-5;

/// The furthest one push may go up, down or along a wall (metres).
const FAR: f32 = 20.0;

/// How many pushes from the resized monitor one is that was not pushed.
const STANDS: u32 = u32::MAX;

/// Where those that make room begin a step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Begin {
    /// At their homes.
    Home,
    /// Where the last step that fitted left them; then each goes back towards its home
    /// as far as it can (see [`Apart::back_home`]). For a monitor made smaller, where a
    /// step from the homes finds no way (one pushed both ways by two): it gets smaller
    /// all the same, and none of the others gets further from home.
    Now,
}

/// Which ways one goes back towards where it goes (see [`Apart::back_home`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ways {
    Both,
    Across,
    Up,
}

/// What a monitor does in a step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Role {
    /// Makes room.
    Free,
    /// Goes there: the one resized, and what goes along with it.
    Goes(Placement),
    /// In the other hand: stays there, whatever comes. `sized`: resized in that hand,
    /// so the others make room for it too.
    Held { sized: bool },
}

/// What may stay as it is in a step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    /// What was so when the resize began, no worse: two that cut into each other then no
    /// deeper, two seen into each other no deeper. They neither jump apart nor keep it
    /// from going on.
    NoWorse,
    /// The same, but none may cut into another: as it is let go.
    NoneCut,
    /// None may cut into another, whatever is seen over what: where the magnet puts one,
    /// which has its own rules for that.
    Magnet,
}

/// A face as the eye sees it: the ways to its corners, and the planes through the eye
/// and each edge (their normals point out of the face), all of length 1.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Look {
    corners: [DVec3; 4],
    edges: [DVec3; 4],
    /// The way to its middle, and how far from it its furthest corner is (radians).
    middle: DVec3,
    reach: f64,
}

impl Look {
    pub(super) fn new(p: &Placement, height: f32, eye: Vec3) -> Self {
        let eye = eye.as_dvec3();
        let corners = p
            .corners(height)
            .map(|c| (c.as_dvec3() - eye).normalize_or_zero());
        let middle = (p.position.as_dvec3() - eye).normalize_or_zero();
        let edges = [0, 1, 2, 3].map(|i| {
            let n = corners[i].cross(corners[(i + 1) % 4]).normalize_or_zero();
            if n.dot(middle) > 0.0 { -n } else { n }
        });
        let reach = corners
            .iter()
            .map(|c| m::acos(c.dot(middle).clamp(-1.0, 1.0)))
            .fold(0.0, f64::max);
        Self {
            corners,
            edges,
            middle,
            reach,
        }
    }

    /// Whether this and `other` are plainly apart as seen (and so in the room: two that
    /// cut are seen over each other where they do): the circles round their corners are.
    /// Only where each is less than a quarter of a turn wide: an edge of a larger one,
    /// near the eye and seen at a slant, goes further out than its corners.
    fn apart(&self, other: &Look) -> bool {
        const WIDEST: f64 = std::f64::consts::FRAC_PI_2 - 0.01;
        let reach = self.reach + other.reach + 0.01;
        self.reach < WIDEST
            && other.reach < WIDEST
            && reach < std::f64::consts::PI
            && self.middle.dot(other.middle) < m::cos(reach)
    }

    /// How deep this and `other` are seen into each other (radians, its sine; below 0
    /// apart): how far one has to go, as seen, for an edge of one to lie between them.
    /// And that edge.
    fn meet(&self, other: &Look) -> (f64, Between) {
        let mut best = (f64::INFINITY, Between::default());
        for (of, to, sign) in [(self, other, 1.0), (other, self, -1.0)] {
            for (i, n) in of.edges.iter().enumerate() {
                if *n == DVec3::ZERO {
                    continue;
                }
                let inside = -to
                    .corners
                    .iter()
                    .map(|c| n.dot(*c))
                    .fold(f64::INFINITY, f64::min);
                if inside < best.0 {
                    let middle = of.corners[i] + of.corners[(i + 1) % 4];
                    let across = *n * sign;
                    best = (inside, Between { across, middle });
                }
            }
        }
        best
    }

    /// How wide what is seen of this and `other` over each other is: the radius of the
    /// largest circle in it (radians, its sine; 0: apart). Unlike [`Look::depth`] it
    /// grows with a sliver that gets longer. Its middle is as far from each of three
    /// edges (`y / |y|` with `n . y = -1` for each, `1 / |y|` from them), or from two
    /// between which it is widest, and no edge is nearer.
    fn shared(&self, other: &Look) -> f64 {
        let edges = [self.edges, other.edges];
        let edges = edges.as_flattened();
        let mut best = 0.0f64;
        let mut at = |way: DVec3| {
            let x = way.normalize_or_zero();
            let inside = edges
                .iter()
                .filter(|n| **n != DVec3::ZERO)
                .map(|n| -n.dot(x))
                .fold(f64::INFINITY, f64::min);
            if inside.is_finite() && x != DVec3::ZERO {
                best = best.max(inside);
            }
        };
        for i in 0..edges.len() {
            for j in i + 1..edges.len() {
                at(-(edges[i] + edges[j]));
                for k in j + 1..edges.len() {
                    // Of the three planes, the way as far inside each.
                    let (a, b, c) = (edges[i], edges[j], edges[k]);
                    let way = b.cross(c) + c.cross(a) + a.cross(b);
                    at(way);
                    at(-way);
                }
            }
        }
        best
    }

    /// [`Look::meet`] without the edge.
    pub(super) fn depth(&self, other: &Look) -> f64 {
        self.meet(other).0
    }

    /// Whether this and `other` are seen further apart than `margin` (radians): the
    /// circles round their corners are. For two rectangles seen nearly square on, an
    /// edge of one lies between them with about `margin / 1.4` to spare (across a
    /// corner, the diagonal's way). Only where each is less than a quarter of a turn
    /// wide, as [`Look::apart`].
    pub(super) fn apart_by(&self, other: &Look, margin: f64) -> bool {
        const WIDEST: f64 = std::f64::consts::FRAC_PI_2 - 0.01;
        let reach = self.reach + other.reach + margin;
        self.reach < WIDEST
            && other.reach < WIDEST
            && reach < std::f64::consts::PI
            && self.middle.dot(other.middle) < m::cos(reach)
    }
}

/// The edge between two monitors as seen: the way across it, from one to the other, and
/// the way to its middle.
#[derive(Debug, Clone, Copy, Default)]
struct Between {
    across: DVec3,
    middle: DVec3,
}

/// How deep two flat monitors (place, height) are seen into each other from `eye`
/// (radians; 0 or less: apart): how far one has to go, as seen, for an edge of one to
/// lie between them. Takes no memory.
pub fn seen_depth(a: (&Placement, f32), b: (&Placement, f32), eye: Vec3) -> f64 {
    Look::new(a.0, a.1, eye).depth(&Look::new(b.0, b.1, eye))
}

/// How wide what is seen of both is, for the tests (see [`Look::shared`]).
#[cfg(test)]
pub fn seen_shared(a: (&Placement, f32), b: (&Placement, f32), eye: Vec3) -> f64 {
    Look::new(a.0, a.1, eye).shared(&Look::new(b.0, b.1, eye))
}

/// A monitor of the arrangement.
#[derive(Debug, Clone, Copy)]
struct Part<K> {
    id: K,
    px: PixelSize,
    /// The radius of the cylinder it is drawn on, times nothing (see
    /// `space::Face::shown`); none flat.
    curve: Option<f32>,
    /// Where it stood when the resize began, as seen there: two may stay as deep in each
    /// other as they were then.
    first: Placement,
    first_look: Look,
    /// Where it goes back to when nothing reaches it.
    home: Placement,
    /// Where the last step that fitted left it.
    now: Placement,
    /// Where the step being worked out puts it, as seen there.
    at: Placement,
    look: Look,
    goes: bool,
    held: bool,
    /// How many pushes from the resized monitor it is (0: that one, what goes along
    /// with it, and what the other hand holds; [`STANDS`]: not pushed). The one further
    /// on gives way.
    depth: u32,
    /// How far round the eye it went from its home (radians, positive to the right).
    turned: f64,
    /// Which way it was pushed in this step across and up or down (-1 or 1; 0: not).
    pushed: [f32; 2],
    /// One of those moved as one piece (the PC's own displays).
    piece: bool,
    /// What it reaches into is to be looked at.
    check: bool,
    /// A step moved it since the resize began.
    moved: bool,
    /// Among those that stand now (see [`Apart::sync`]).
    here: bool,
    /// Where it stood before it was tried nearer home (see [`Apart::back_home`]).
    back: Placement,
}

impl<K> Part<K> {
    fn look_at(&self, p: &Placement, eye: Vec3) -> Look {
        Look::new(p, p.height(self.px), eye)
    }

    /// Its face at `p`, as drawn.
    fn face(&self, p: &Placement) -> Face {
        Face::shown(*p, p.height(self.px), self.curve)
    }

    fn put(&mut self, at: Placement, eye: Vec3) {
        self.at = at;
        self.look = self.look_at(&at, eye);
    }
}

/// The way one gives way to another: round the eye (on a wall along it) to the right or
/// the left, or up or down.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Way {
    Across(f32),
    Up(f32),
}

/// One pushed by another across the edge they met at, remembered as long as they touch.
#[derive(Debug, Clone, Copy)]
struct Contact {
    by: usize,
    gives: usize,
    way: Way,
    /// It pushed in this step.
    used: bool,
}

/// The arrangement as a resize began, and as its steps leave it. Takes no memory once
/// large enough.
#[derive(Debug, Clone)]
pub struct Apart<K> {
    /// A resize is on: what is kept counts.
    on: bool,
    parts: Vec<Part<K>>,
    contacts: Vec<Contact>,
    frame: Frame,
    wall: bool,
    /// Two that may be seen only so deep into each other, whatever they were.
    strict: Option<(K, K, f64)>,
    /// Pairs looked at closely since [`Apart::allow`], and how many may be.
    work: Cell<usize>,
    allowed: usize,
    /// And before that.
    before: usize,
    /// How deep two cut into each other where they stood when the resize began, and
    /// where the last step left them (see [`Apart::may_cut`]), by their places in the
    /// list, as worked out: the same until those places change.
    deep: RefCell<Deep>,
    /// Pairs looked at closely elsewhere that the next step takes out of its own (see
    /// [`Apart::owe`]).
    owed: usize,
    /// Pairs looked at closely elsewhere, ever (see [`Apart::counted`]).
    elsewhere: usize,
}

/// How deep pairs cut into each other (see [`Apart::deep`]). Lists searched from the
/// start, not maps: clearing one keeps its room, so a resize that fills them again every
/// frame allocates nothing (a map frees its nodes when cleared), and a resize has a few
/// pairs.
#[derive(Debug, Default, Clone)]
struct Deep {
    first: Vec<((usize, usize), f32)>,
    now: Vec<((usize, usize), f32)>,
}

impl<K> Default for Apart<K> {
    fn default() -> Self {
        Self {
            on: false,
            parts: Vec::new(),
            contacts: Vec::new(),
            frame: Frame::upright(Vec3::ZERO, 0.0),
            wall: false,
            strict: None,
            work: Cell::new(0),
            allowed: 0,
            before: 0,
            deep: RefCell::default(),
            owed: 0,
            elsewhere: 0,
        }
    }
}

impl<K: Key> Apart<K> {
    /// Whether a resize is on.
    pub fn on(&self) -> bool {
        self.on
    }

    /// The resize is over: the next one begins from how everything stands then.
    pub fn end(&mut self) {
        self.on = false;
        self.parts.clear();
        self.contacts.clear();
        self.strict = None;
        self.owed = 0;
        self.forget_depths();
    }

    /// How deep pairs cut is to be worked out again.
    fn forget_depths(&mut self) {
        let deep = self.deep.get_mut();
        deep.first.clear();
        deep.now.clear();
    }

    /// The steps from now on may look at so many pairs closely between them: one that
    /// needs more does not fit.
    /// What is owed (see [`Apart::owe`]) comes out of it.
    pub fn allow(&mut self, pairs: usize) {
        self.before = self.before.wrapping_add(self.work.replace(0));
        let owed = self.owed.min(pairs);
        self.owed -= owed;
        self.allowed = pairs - owed;
    }

    /// So many pairs were looked at closely elsewhere (see `World::unbent`): counted
    /// with these.
    pub fn counted(&mut self, pairs: usize) {
        self.before = self.before.wrapping_add(pairs);
        self.elsewhere = self.elsewhere.wrapping_add(pairs);
    }

    /// The steps from now on look at `pairs` fewer between them, for those looked at
    /// elsewhere in the same frame: what a frame looks at stays within what its steps
    /// may. Nothing is owed once they are done (0).
    pub fn owe(&mut self, pairs: usize) {
        self.owed = pairs;
    }

    /// How many pairs were ever looked at closely elsewhere (see [`Apart::counted`]).
    #[cfg(test)]
    pub fn elsewhere(&self) -> usize {
        self.elsewhere
    }

    /// How many pairs were ever looked at closely.
    #[cfg(test)]
    pub fn work(&self) -> usize {
        self.before.wrapping_add(self.work.get())
    }

    /// The placed ones of `standing` (id, pixel size) stand where `placements` says,
    /// seen from `frame`, on a wall or round the eye. The first time, a resize begins
    /// with them. Later, one that stands elsewhere than the last step left it was moved
    /// by something else, and is at home there now; one more joins, one gone leaves; the
    /// others keep their homes. Those `piece` says move as one; those `held` says are in
    /// the other hand; each curved as `curve` says (the radius of the cylinder it is
    /// drawn on, see `space::Face::shown`), a new curve as a new size. Whether anything
    /// changed.
    pub fn sync(
        &mut self,
        placements: &BTreeMap<K, Placement>,
        standing: impl Iterator<Item = (K, u32, u32)>,
        (frame, wall): (Frame, bool),
        piece: impl Fn(K) -> bool,
        held: impl Fn(K) -> bool,
        curve: impl Fn(K) -> Option<f32>,
    ) -> bool {
        if !self.on || self.frame != frame || self.wall != wall {
            self.end();
            (self.on, self.frame, self.wall) = (true, frame, wall);
        }
        let eye = frame.eye;
        let (mut changed, mut joined) = (false, false);
        self.forget_depths();
        for a in &mut self.parts {
            a.here = false;
        }
        for (id, w, h) in standing {
            let Some(&p) = placements.get(&id) else {
                continue;
            };
            let px = PixelSize::new(w, h);
            let (held, curve) = (held(id), curve(id));
            let Some(a) = self.parts.iter_mut().find(|a| a.id == id) else {
                let look = Look::new(&p, p.height(px), eye);
                self.parts.push(Part {
                    id,
                    px,
                    curve,
                    first: p,
                    first_look: look,
                    home: p,
                    now: p,
                    at: p,
                    look,
                    goes: false,
                    held,
                    depth: STANDS,
                    turned: 0.0,
                    pushed: [0.0; 2],
                    piece: piece(id),
                    check: false,
                    moved: false,
                    here: true,
                    back: p,
                });
                joined = true;
                continue;
            };
            changed |= a.held != held || a.now != p || a.px != px || a.curve != curve;
            if a.px != px || a.curve != curve || (a.now != p && !held) {
                (a.px, a.curve) = (px, curve);
                a.first = p;
                a.first_look = a.look_at(&p, eye);
            }
            if a.now != p {
                (a.home, a.now, a.moved) = (p, p, false);
            }
            (a.here, a.held, a.piece) = (true, held, piece(id));
        }
        let before = self.parts.len();
        self.parts.retain(|a| a.here);
        if joined || self.parts.len() != before {
            changed = true;
            self.parts.sort_unstable_by_key(|a| a.id);
            // By their places in the list, which are others now; two that touch meet at
            // the edge they touch at all the same.
            self.contacts.clear();
        }
        changed
    }

    /// Where monitor `id` goes back to.
    pub fn home(&self, id: K) -> Option<Placement> {
        self.part(id).map(|a| a.home)
    }

    /// Where monitor `id` stood when the resize began.
    pub fn first(&self, id: K) -> Option<Placement> {
        self.part(id).map(|a| a.first)
    }

    /// Every monitor with its size in pixels, where it stood when the resize began and
    /// where the last step that fitted left it.
    pub fn all(&self) -> impl Iterator<Item = (K, PixelSize, Placement, Placement)> + '_ {
        self.parts.iter().map(|a| (a.id, a.px, a.first, a.now))
    }

    /// The monitors a step moved since the resize began, also where the last one put
    /// them back.
    pub fn moved(&self) -> impl Iterator<Item = K> + '_ {
        self.parts.iter().filter(|a| a.moved).map(|a| a.id)
    }

    /// Everything is at home where it stands now.
    pub fn settle(&mut self) {
        for a in &mut self.parts {
            (a.home, a.moved) = (a.now, false);
        }
        self.contacts.clear();
    }

    /// `a` and `b` may be seen no deeper into each other than `depth`, whatever they
    /// were when the resize began.
    pub fn keep_apart(&mut self, a: K, b: K, depth: f64) {
        self.strict = Some((a, b, depth));
    }

    fn part(&self, id: K) -> Option<&Part<K>> {
        self.parts.iter().find(|a| a.id == id)
    }

    /// One step: each monitor does what `role` says (by its home). Each of the free ones
    /// that the ones resized, or one moved by this, cut into, or are seen deeper into
    /// than they were, is pushed just clear of it, and so on for what that one then
    /// reaches: across the edge the two met at, along the row or up or down. Those moved
    /// as one piece go together, but when one of them is resized itself or held. What may
    /// stay as it is, `rule` says. Whether all that fits, each one pushed where `fits`
    /// (its home, where it goes, its height over its width, whether it is drawn curved)
    /// lets it stand, with no more work than allowed; where not, nothing changed. Where those that make room begin,
    /// `begin` says.
    pub fn step(
        &mut self,
        rule: Rule,
        role: impl Fn(K, &Placement) -> Role,
        fits: impl Fn(&Placement, &Placement, f32, bool) -> bool,
        begin: Begin,
    ) -> bool {
        let known = self.contacts.len();
        let done = self.work_out(rule, &role, &fits, begin);
        if done {
            for a in &mut self.parts {
                a.now = a.at;
                a.moved |= !a.goes && !a.held && a.now != a.home;
            }
            self.deep.get_mut().now.clear();
            self.contacts.retain(|c| c.used);
        } else {
            self.contacts.truncate(known);
        }
        for c in &mut self.contacts {
            c.used = false;
        }
        done
    }

    fn work_out(
        &mut self,
        rule: Rule,
        role: &impl Fn(K, &Placement) -> Role,
        fits: &impl Fn(&Placement, &Placement, f32, bool) -> bool,
        begin: Begin,
    ) -> bool {
        let (eye, mut pieces) = (self.frame.eye, true);
        let mut holding = false;
        for a in &mut self.parts {
            let role = role(a.id, &a.home);
            let to = match role {
                Role::Free if begin == Begin::Now => a.now,
                Role::Free => a.home,
                Role::Goes(to) => to,
                Role::Held { .. } => a.now,
            };
            a.put(to, eye);
            a.goes = matches!(role, Role::Goes(_));
            a.held = matches!(role, Role::Held { .. });
            a.depth = if role == Role::Free { STANDS } else { 0 };
            a.check = a.goes || role == Role::Held { sized: true };
            a.pushed = [0.0; 2];
            pieces &= !(a.piece && role != Role::Free);
            holding |= a.held;
            let az = |p: &Placement| azimuth(self.frame.to_local(p.position).as_dvec3());
            a.turned = unwrap(az(&a.at) - az(&a.home), 0.0);
        }
        if holding {
            // One on its way home may meet what the other hand holds.
            for a in &mut self.parts {
                a.check |= a.moved;
            }
        }
        for c in &mut self.contacts {
            c.used = false;
        }
        // Each push goes further away from the resized one: a bound against two that
        // would keep pushing each other.
        let mut left = 4 * self.parts.len();
        loop {
            // Those that touched in the step before first, in the order they met, each
            // the way it went then.
            let mut again = false;
            for c in 0..self.contacts.len() {
                let Contact { by, gives, way, .. } = self.contacts[c];
                if self.parts[by].depth < self.parts[gives].depth
                    && self.trouble(by, gives, rule, false)
                {
                    if left == 0 || !self.push(by, gives, way, pieces, rule, fits) {
                        return false;
                    }
                    left -= 1;
                    self.contacts[c].used = true;
                    again = true;
                }
            }
            if again {
                continue;
            }
            let Some((by, gives)) = self.found(pieces, rule) else {
                if self.work.get() > self.allowed {
                    return false;
                }
                // It fits: what follows only takes them nearer home, within the work.
                if begin == Begin::Now {
                    self.back_home(pieces, rule, fits);
                }
                return true;
            };
            // Neither of two that stay where the hands have them gives way.
            if left == 0 || self.parts[gives].depth == 0 {
                return false;
            }
            left -= 1;
            let way = self.way(by, gives);
            if !self.push(by, gives, way, pieces, rule, fits) {
                return false;
            }
            self.contacts.push(Contact {
                by,
                gives,
                way,
                used: true,
            });
        }
    }

    /// Those that make room and stand away from their homes go back towards them as a
    /// push would (round the eye, on a wall along it, and up or down): all of them
    /// together, all the way, half of it, a quarter or an eighth; where none of those
    /// fits, each with the piece it is of, the same, both ways at once, else only across
    /// or only up or down. The first of those that puts none into anything it may not be
    /// in and each within where it may stand. A try the work left cannot cover is not
    /// begun.
    fn back_home(
        &mut self,
        pieces: bool,
        rule: Rule,
        fits: &impl Fn(&Placement, &Placement, f32, bool) -> bool,
    ) {
        let n = self.parts.len();
        let free = |a: &Part<K>| !a.goes && !a.held;
        if self.back_by(|parts, j| free(&parts[j]), rule, &[Ways::Both], fits) {
            return;
        }
        for i in 0..n {
            let a = &self.parts[i];
            let piece = pieces && a.piece;
            // A piece goes as one, with the first of it.
            if !free(a) || (piece && self.parts[..i].iter().any(|b| b.piece)) {
                continue;
            }
            let of = |parts: &[Part<K>], j: usize| j == i || (piece && parts[j].piece);
            self.back_by(of, rule, &[Ways::Both, Ways::Across, Ways::Up], fits);
        }
    }

    /// Those `of` says go back home together (see [`Apart::back_home`]), the ways
    /// `ways` says. Whether they went.
    fn back_by(
        &mut self,
        of: impl Fn(&[Part<K>], usize) -> bool,
        rule: Rule,
        ways: &[Ways],
        fits: &impl Fn(&Placement, &Placement, f32, bool) -> bool,
    ) -> bool {
        let (eye, n) = (self.frame.eye, self.parts.len());
        let members = (0..n).filter(|&j| of(&self.parts, j)).count();
        let away = |a: &Part<K>| a.at != a.home;
        if !(0..n).any(|j| of(&self.parts, j) && away(&self.parts[j])) {
            return false;
        }
        // Each pair they are looked at with, and what is seen of both.
        let cost = members * n * 5;
        for t in [1.0, 0.5, 0.25, 0.125] {
            for &ways in ways {
                if self.work.get() + cost > self.allowed {
                    return false;
                }
                for j in 0..n {
                    if of(&self.parts, j) {
                        let (at, home) = (self.parts[j].at, self.parts[j].home);
                        self.parts[j].back = at;
                        let to = self.toward(at, home, t, ways);
                        self.parts[j].put(to, eye);
                    }
                }
                let fine = (0..n).filter(|&j| of(&self.parts, j)).all(|j| {
                    let a = &self.parts[j];
                    fits(&a.home, &a.at, a.px.aspect(), a.curve.is_some())
                        && (0..n).all(|o| o == j || !self.trouble(j, o, rule, false))
                });
                if fine {
                    return true;
                }
                for j in 0..n {
                    if of(&self.parts, j) {
                        let back = self.parts[j].back;
                        self.parts[j].put(back, eye);
                    }
                }
            }
        }
        false
    }

    /// `p` moved `t` of the way to `to` as pushes move one, the ways `ways` says: round
    /// the eye (on a wall along it), and up or down; all the way both ways, just there.
    fn toward(&self, p: Placement, to: Placement, t: f32, ways: Ways) -> Placement {
        if t >= 1.0 && ways == Ways::Both {
            return to;
        }
        let (a, b) = (
            self.frame.to_local(p.position),
            self.frame.to_local(to.position),
        );
        let across = if ways == Ways::Up {
            0.0
        } else if self.wall {
            b.x - a.x
        } else {
            unwrap(azimuth(b.as_dvec3()) - azimuth(a.as_dvec3()), 0.0) as f32
        };
        let up = if ways == Ways::Across { 0.0 } else { b.y - a.y };
        let p = along_row(p, &self.frame, self.wall, across * t, across * t);
        lifted(p, &self.frame, up * t)
    }

    /// Two in each other's way, the one that gives way second: looked for from those
    /// that moved, the nearest to the resized one first.
    fn found(&mut self, pieces: bool, rule: Rule) -> Option<(usize, usize)> {
        let n = self.parts.len();
        while let Some(m) = (0..n)
            .filter(|&i| self.parts[i].check)
            .min_by_key(|&i| self.parts[i].depth)
        {
            for o in 0..n {
                if o != m
                    && (!self.together(m, o, pieces) || self.bend_apart(m, o))
                    && self.trouble(m, o, rule, false)
                {
                    return Some(if self.parts[m].depth > self.parts[o].depth {
                        (o, m)
                    } else {
                        (m, o)
                    });
                }
            }
            self.parts[m].check = false;
        }
        None
    }

    /// Whether `a` and `b` both go where they are put, one of them curved: resized as
    /// one piece ("All together"), they grow about the eye but the cylinders they are
    /// drawn on do not, so their bows may come to cut into each other. Neither gives way
    /// to the other: there the step does not fit, and the resize stops short of it.
    fn bend_apart(&self, a: usize, b: usize) -> bool {
        let (a, b) = (&self.parts[a], &self.parts[b]);
        a.goes && b.goes && (a.curve.is_some() || b.curve.is_some())
    }

    /// Whether `a` and `b` move as one, or are both held.
    fn together(&self, a: usize, b: usize, pieces: bool) -> bool {
        let (a, b) = (&self.parts[a], &self.parts[b]);
        (a.goes && b.goes) || (a.held && b.held) || (pieces && a.piece && b.piece)
    }

    /// Whether two monitors, as they stand in this step, cut into each other, or are
    /// seen deeper into each other than they may: by more than the slack, or with
    /// `clear` (one is pushed clear of the other) at all. Seen from the eye, a curved
    /// one is its flat chord; in the room it is as drawn, and its bow goes out of what
    /// is seen of the chord, so for a pair with a curved one what is seen decides only
    /// what is seen. A pair is one piece of work, flat or curved, once it is looked at
    /// closely.
    fn trouble(&self, a: usize, b: usize, rule: Rule, clear: bool) -> bool {
        // Two edges this far apart as seen (radians) neither cut nor fold.
        const APART: f64 = -0.03;
        let (pa, pb) = (&self.parts[a], &self.parts[b]);
        let curved = pa.curve.is_some() || pb.curve.is_some();
        let seen = !pa.look.apart(&pb.look);
        if seen {
            self.work.set(self.work.get() + 1);
            let depth = pa.look.depth(&pb.look);
            if depth < APART {
                if !curved {
                    return false;
                }
            } else {
                let slack = if clear { 1e-6 } else { SEEN_SLACK };
                if rule != Rule::Magnet && depth > slack {
                    let may = self.may_be(a, b);
                    if depth > may + slack || (may > 0.0 && self.more_shared(a, b, clear)) {
                        return true;
                    }
                }
            }
        } else if !curved {
            return false;
        }
        // Clear by the slack too: edge to edge, not into it by that much (a group made
        // larger as one piece would make that larger).
        let more = if clear { CUT_SLACK } else { 0.0 };
        let (p, q) = (pa.face(&pa.at).grown(more), pb.face(&pb.at).grown(more));
        if curved {
            let ((cp, rp), (cq, rq)) = (p.ball(), q.ball());
            if cp.distance(cq) > rp + rq {
                return false;
            }
            if !seen {
                self.work.set(self.work.get() + 1);
            }
        }
        cut(&p, &q) && !self.may_cut(a, b, rule)
    }

    /// How deep `a` and `b` cut into each other where they stood when the resize began
    /// (`first`), or where the last step left them: worked out once.
    fn deep_at(&self, a: usize, b: usize, first: bool) -> f32 {
        let (pa, pb) = (&self.parts[a], &self.parts[b]);
        let mut deep = self.deep.borrow_mut();
        let (known, p, q) = if first {
            (&mut deep.first, &pa.first, &pb.first)
        } else {
            (&mut deep.now, &pa.now, &pb.now)
        };
        if let Some(&(_, depth)) = known.iter().find(|(pair, _)| *pair == (a, b)) {
            return depth;
        }
        let depth = cut_depth(&pa.face(p), &pb.face(q));
        known.push(((a, b), depth));
        depth
    }

    /// How deep `a` and `b` may be seen into each other: as deep as they were when the
    /// resize began, and where a hand holds one of them, as deep as it has put it.
    fn may_be(&self, a: usize, b: usize) -> f64 {
        let (pa, pb) = (&self.parts[a], &self.parts[b]);
        if let Some((x, y, depth)) = self.strict
            && ((x, y) == (pa.id, pb.id) || (y, x) == (pa.id, pb.id))
        {
            return depth;
        }
        let first = pa.first_look.depth(&pb.first_look).max(0.0);
        if pa.held || pb.held {
            return first.max(self.met(a, b).0);
        }
        first
    }

    /// Whether `a` and `b`, seen into each other at an edge or a corner when the resize
    /// began (or where a hand put one of them), are so more widely now, or more of
    /// either's face is.
    fn more_shared(&self, a: usize, b: usize, clear: bool) -> bool {
        /// How much more of a face (as the magnet's).
        const FACE: f64 = 0.0003;
        let (pa, pb) = (&self.parts[a], &self.parts[b]);
        let eye = self.frame.eye;
        let over = |p: &Placement, q: &Placement| {
            let (ph, qh) = (p.height(pa.px), q.height(pb.px));
            seen_over(p, ph, q, qh, eye).max(seen_over(q, qh, p, ph, eye))
        };
        let by_hand = pa.held || pb.held;
        let mut face = over(&pa.first, &pb.first);
        if by_hand {
            face = face.max(over(&pa.now, &pb.now));
        }
        if over(&pa.at, &pb.at) > face + if clear { 1e-6 } else { FACE } {
            return true;
        }
        if by_hand || pa.first_look.depth(&pb.first_look) > CORNER {
            return false;
        }
        // A quarter of the slack: the radius of what is seen of both is half as wide, and
        // half of it is for the depth.
        let slack = if clear { 1e-6 } else { SEEN_SLACK / 4.0 };
        self.work.set(self.work.get() + 4);
        pa.look.shared(&pb.look) > pa.first_look.shared(&pb.first_look) + slack
    }

    /// Whether `a` and `b` may cut into each other as deep as they do: no deeper than a
    /// hand put one of them, or (by [`Rule::NoWorse`]) than they did when the resize
    /// began.
    fn may_cut(&self, a: usize, b: usize, rule: Rule) -> bool {
        let (pa, pb) = (&self.parts[a], &self.parts[b]);
        let by_hand = if pa.held || pb.held {
            self.deep_at(a, b, false)
        } else {
            0.0
        };
        let before = if rule == Rule::NoWorse {
            self.deep_at(a, b, true)
        } else {
            0.0
        };
        let may = by_hand.max(before);
        may > 0.0 && cut_depth(&pa.face(&pa.at), &pb.face(&pb.at)) <= may + CUT_SLACK / 2.0
    }

    /// How deep `a` and `b` are seen into each other where the last step left them, and
    /// the edge between them.
    fn met(&self, a: usize, b: usize) -> (f64, Between) {
        let (pa, pb) = (&self.parts[a], &self.parts[b]);
        let eye = self.frame.eye;
        pa.look_at(&pa.now, eye).meet(&pb.look_at(&pb.now, eye))
    }

    /// The way `gives` goes out of the way of `by`: across the edge that was between
    /// them in the step before, where they just met (or is the least deep one now, where
    /// they were in each other already).
    fn way(&self, by: usize, gives: usize) -> Way {
        // Right and up as seen at that edge: at the middle of a wide flat monitor they
        // are turned from there by half its width, and its side would pass for its top.
        let edge = self.met(by, gives).1;
        let turn = self.frame.turn.inverse().as_dquat();
        let (across, m) = (turn * edge.across, (turn * edge.middle).normalize_or_zero());
        let right = DVec3::new(-m.z, 0.0, m.x).normalize_or(DVec3::X);
        let side = across.dot(right);
        if side.abs() > std::f64::consts::FRAC_1_SQRT_2 {
            Way::Across(side.signum() as f32)
        } else {
            Way::Up((across.dot(DVec3::Y - m * m.y)).signum() as f32)
        }
    }

    /// `p` pushed `t` further the way `way`.
    fn pushed(&self, p: Placement, way: Way, t: f32) -> Placement {
        match way {
            Way::Across(side) => along_row(p, &self.frame, self.wall, side * t, side * t),
            Way::Up(up) => lifted(p, &self.frame, up * t),
        }
    }

    /// `gives`, and the piece it is of, pushed the way `way` until it is just clear of
    /// `by`. Whether that fits.
    fn push(
        &mut self,
        by: usize,
        gives: usize,
        way: Way,
        pieces: bool,
        rule: Rule,
        fits: &impl Fn(&Placement, &Placement, f32, bool) -> bool,
    ) -> bool {
        let (axis, sign) = match way {
            Way::Across(side) => (0, side),
            Way::Up(up) => (1, up),
        };
        // Pushed back the way it came from: there is no room between the two.
        if self.parts[gives].pushed[axis] * sign < 0.0 {
            return false;
        }
        let (eye, round) = (self.frame.eye, axis == 0 && !self.wall);
        if round {
            // Past the point behind the user it would come round to the other side.
            let (a, b) = (&self.parts[by], &self.parts[gives]);
            let az = |p: &Placement| azimuth(self.frame.to_local(p.position).as_dvec3());
            let stood = unwrap(az(&b.home) - az(&a.home), 0.0);
            if f64::from(sign) * (stood + b.turned - a.turned) > std::f64::consts::PI {
                return false;
            }
        }
        let from = self.parts[gives].at;
        // About how far: as deep as they are.
        let deep = self.parts[by].look.depth(&self.parts[gives].look) as f32;
        let far = if round {
            1.0
        } else {
            from.position.distance(eye)
        };
        let most = if round { std::f32::consts::PI } else { FAR };
        let (mut lo, mut hi) = (0.0, (1.1 * deep * far).max(0.0005));
        loop {
            let at = self.pushed(from, way, hi);
            self.parts[gives].put(at, eye);
            if !self.trouble(by, gives, rule, true) {
                break;
            }
            lo = hi;
            hi *= 2.0;
            if hi > most || self.work.get() > self.allowed {
                return false;
            }
        }
        while hi - lo > NEAR {
            let mid = (lo + hi) / 2.0;
            let at = self.pushed(from, way, mid);
            self.parts[gives].put(at, eye);
            if self.trouble(by, gives, rule, true) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        self.parts[gives].put(from, eye);
        let depth = self.parts[by].depth.saturating_add(1);
        for i in 0..self.parts.len() {
            if i != gives && !(self.together(gives, i, pieces) && i != by) {
                continue;
            }
            let at = self.pushed(self.parts[i].at, way, hi);
            let a = &mut self.parts[i];
            a.put(at, eye);
            a.pushed[axis] = sign;
            if round {
                a.turned += f64::from(sign * hi);
            }
            // Those not pushed yet, and one that gave way to one as far on.
            if a.depth == STANDS || a.depth < depth {
                a.depth = depth;
            }
            a.check = true;
            if !fits(&a.home, &a.at, a.px.aspect(), a.curve.is_some()) {
                return false;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use glam::Quat;

    use super::*;

    /// A large monitor near the eye, seen at a slant: its edge goes further out than its
    /// corners (111 degrees from its middle, they 95), and into a small one there, which
    /// the circle round its corners does not reach.
    #[test]
    fn an_edge_further_out_than_its_corners_is_not_passed_over() {
        let small = Placement {
            position: Vec3::new(-0.858_139_2, 0.569_144_1, -0.381_391_26),
            rotation: Quat::from_array([0.225_619, 0.524_817_9, -0.146_624_33, 0.807_566_4]),
            width: 1.116_168_4,
        };
        let large = Placement {
            position: Vec3::new(0.675_334_2, -0.428_002, -0.533_069_73),
            rotation: Quat::from_array([0.294_888_05, -0.412_048_64, 0.142_918_08, 0.850_194_9]),
            width: 4.621_533_4,
        };
        let (sh, lh) = (0.627_844_7, 2.599_612_5);
        assert!(cut(&Face::flat(small, sh), &Face::flat(large, lh)));
        let look = |p: &Placement, h| Look::new(p, h, Vec3::ZERO);
        assert!(!look(&small, sh).apart(&look(&large, lh)));
        assert!(seen_depth((&small, sh), (&large, lh), Vec3::ZERO) > 0.04);
    }
}
