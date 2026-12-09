//! The PC's desktop made of the rows the monitors are seen in (what `Arrange` carries).

use std::cell::{Ref, RefCell};
use std::collections::BTreeMap;

use glam::Vec3;
use prostir_layout::desk::{self, Spot};
use prostir_layout::view::Room;
use prostir_proto::state::{DisplayId, Placed, Row};

use super::arrange::{frame, placed, rows_seen};
use super::{Key, Placement};

/// Where the person wants the monitors on the PC's desktop: the rows they are seen in,
/// and the desktop the headset makes of them, in the pixels of the streams. What
/// `Arrange` carries; the PC lays its desktop out from it, and alone decides what the
/// desktop becomes (its `DeskRect`s, which the map shows once they answer the newest
/// `Arrange`). Until then the map shows this plan, a preview: the PC usually makes the
/// same, but nothing relies on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Desktop<K> {
    /// Top to bottom, each left to right.
    pub rows: Vec<Vec<K>>,
    pub plan: Vec<Spot<K>>,
}

impl<K: Key> Desktop<K> {
    /// The desktop for `monitors` as they stand in `placements`, seen from `center`,
    /// the `primary` monitor's row first. `rows_before`: the rows last sent (the
    /// person's own choice, kept as the headset's): they keep their monitors until one
    /// is clearly moved out. The plan is made afresh every time: a hand's tremor is the
    /// PC's to ignore (`prostir_layout::desk::settled`, where the desktop is laid out),
    /// never decided twice.
    pub fn of(
        placements: &BTreeMap<K, Placement>,
        monitors: &[(K, u32, u32)],
        center: (Vec3, f32),
        tilt: f32,
        primary: Option<K>,
        rows_before: &[Vec<K>],
    ) -> Self {
        let all = placed(placements, monitors);
        let room = Room::new(&frame(center, tilt), &all);
        let rows = rows_seen(&room, &all, rows_before);
        let size = |id: K| {
            let m = all.iter().find(|m| m.id == id)?;
            Some(desk::Size {
                w: i32::try_from(m.px.w).ok()?,
                h: i32::try_from(m.px.h).ok()?,
            })
        };
        let wanted = desk::Desk {
            rows: rows.clone(),
            main: primary,
            ..desk::Desk::default()
        };
        let plan = desk::plan(&wanted, size, &room);
        Self { rows, plan }
    }

    /// The desktop as last sent when only its `rows` are known (a session begun, a
    /// profile switched to keeps its rows, not its plan): their pairs of neighbours stay
    /// pairs until one is clearly moved away (see [`Desktop::of`]), and the plan is sent
    /// afresh. `None` for no rows: rows then start afresh too.
    pub fn history(rows: Vec<Vec<K>>) -> Option<Self> {
        (!rows.is_empty()).then(|| Self {
            rows,
            plan: Vec::new(),
        })
    }

    /// As `Arrange` carries it: the rows, and where each monitor's spot is centred
    /// (see `PROTOCOL.md`, "Layout"), of the monitors `number` gives a number on the
    /// PC it goes to (a PC hears of its own displays only).
    pub fn wire(&self, number: impl Fn(K) -> Option<DisplayId>) -> Vec<Row> {
        self.rows
            .iter()
            .map(|row| Row {
                entries: row
                    .iter()
                    .filter_map(|&k| {
                        let at = self.plan.iter().find(|s| s.id == k).map(Spot::wire);
                        Some(Placed {
                            id: number(k)?,
                            center: at.map(|a| a.0),
                            middle: at.map(|a| a.1),
                        })
                    })
                    .collect(),
            })
            .filter(|row| !row.entries.is_empty())
            .collect()
    }

    /// The monitors for the map in the menu, as this plan has them: centre and half
    /// size in pixels, up positive.
    pub fn spots(&self) -> BTreeMap<K, [f32; 4]> {
        self.plan.iter().map(|s| (s.id, map_spot(s))).collect()
    }

    /// Monitor `id` on the map in the menu as this plan has it (see
    /// [`Desktop::spots`]), looked up in place.
    pub fn spot(&self, id: K) -> Option<[f32; 4]> {
        self.plan.iter().find(|s| s.id == id).map(map_spot)
    }

    /// The rows of `sent`, the desktop as last sent (none: none yet).
    pub fn rows_of(sent: Option<&Self>) -> &[Vec<K>] {
        sent.map_or(&[], |d| &d.rows)
    }
}

/// The PC's desktop on the map in the menu.
pub enum DeskMap<'a, K> {
    /// As the PC says it is (each display's `DeskRect`, in logical pixels), once that
    /// answers the newest `Arrange` sent to it.
    Pc(&'a [Spot<K>]),
    /// The headset's own plan: a preview until the PC's answer comes.
    Preview(Ref<'a, Desktop<K>>),
}

impl<K: Key> DeskMap<'_, K> {
    /// Monitor `id` on the map: centre and half size, up positive (none: not on the
    /// desktop).
    pub fn spot(&self, id: K) -> Option<[f32; 4]> {
        match self {
            Self::Pc(spots) => spots.iter().find(|s| s.id == id).map(map_spot),
            Self::Preview(plan) => plan.spot(id),
        }
    }
}

/// A monitor of a desktop on the map: centre and half size in pixels, up positive.
fn map_spot<K>(s: &Spot<K>) -> [f32; 4] {
    let (w, h) = (s.w as f32, s.h as f32);
    let (x, y) = (s.x as f32 + w / 2.0, s.y as f32 + h / 2.0);
    [x, -y, w / 2.0, h / 2.0]
}

/// What a [`Desktop`] is made of.
#[derive(Debug, Clone, PartialEq)]
struct DesktopInputs<K> {
    /// None made yet: nothing is the same as this.
    made: bool,
    placed: Vec<(K, Placement, u32, u32)>,
    center: (Vec3, f32),
    tilt: f32,
    primary: Option<K>,
    rows_before: Vec<Vec<K>>,
}

impl<K: Key> DesktopInputs<K> {
    /// The desktop made of these is the one [`Desktop::of`] would make of those, looked
    /// at in place (nothing is allocated).
    fn same(
        &self,
        placements: &BTreeMap<K, Placement>,
        monitors: &[(K, u32, u32)],
        center: (Vec3, f32),
        tilt: f32,
        primary: Option<K>,
        rows_before: &[Vec<K>],
    ) -> bool {
        let mut known = self.placed.iter();
        let placed = monitors
            .iter()
            .filter_map(|&(id, w, h)| Some((id, *placements.get(&id)?, w, h)))
            .all(|m| known.next() == Some(&m));
        self.made
            && placed
            && known.next().is_none()
            && self.center == center
            && self.tilt == tilt
            && self.primary == primary
            && self.rows_before == rows_before
    }

    /// Now these, in the memory kept from before.
    fn keep(
        &mut self,
        placements: &BTreeMap<K, Placement>,
        monitors: &[(K, u32, u32)],
        center: (Vec3, f32),
        tilt: f32,
        primary: Option<K>,
        rows_before: &[Vec<K>],
    ) {
        self.made = true;
        self.placed.clear();
        self.placed.extend(
            monitors
                .iter()
                .filter_map(|&(id, w, h)| Some((id, *placements.get(&id)?, w, h))),
        );
        self.center = center;
        self.tilt = tilt;
        self.primary = primary;
        rows_before.clone_into(&mut self.rows_before);
    }
}

/// [`Desktop::of`], made again only when what it is made of changes: the headset asks
/// for it every frame, and planning takes about a millisecond for six monitors. While
/// nothing changes, asking allocates nothing.
#[derive(Debug)]
pub struct DesktopMemo<K>(RefCell<(DesktopInputs<K>, Desktop<K>)>);

impl<K> Default for DesktopMemo<K> {
    fn default() -> Self {
        Self(RefCell::new((
            DesktopInputs {
                made: false,
                placed: Vec::new(),
                center: (Vec3::ZERO, 0.0),
                tilt: 0.0,
                primary: None,
                rows_before: Vec::new(),
            },
            Desktop {
                rows: Vec::new(),
                plan: Vec::new(),
            },
        )))
    }
}

impl<K: Key> DesktopMemo<K> {
    /// The desktop as last made, if one was.
    pub fn last(&self) -> Option<Ref<'_, Desktop<K>>> {
        let memo = self.0.borrow();
        if memo.0.made {
            Some(Ref::map(memo, |m| &m.1))
        } else {
            None
        }
    }

    /// [`Desktop::of`] these.
    pub fn get(
        &self,
        placements: &BTreeMap<K, Placement>,
        monitors: &[(K, u32, u32)],
        center: (Vec3, f32),
        tilt: f32,
        primary: Option<K>,
        rows_before: &[Vec<K>],
    ) -> Desktop<K> {
        self.get_ref(placements, monitors, center, tilt, primary, rows_before)
            .clone()
    }

    /// [`Desktop::of`] these, as kept: a copy is made only when it changed.
    pub fn get_ref(
        &self,
        placements: &BTreeMap<K, Placement>,
        monitors: &[(K, u32, u32)],
        center: (Vec3, f32),
        tilt: f32,
        primary: Option<K>,
        rows_before: &[Vec<K>],
    ) -> Ref<'_, Desktop<K>> {
        let same = self
            .0
            .borrow()
            .0
            .same(placements, monitors, center, tilt, primary, rows_before);
        if !same {
            let desktop = Desktop::of(placements, monitors, center, tilt, primary, rows_before);
            let mut memo = self.0.borrow_mut();
            memo.0
                .keep(placements, monitors, center, tilt, primary, rows_before);
            memo.1 = desktop;
        }
        Ref::map(self.0.borrow(), |m| &m.1)
    }
}
