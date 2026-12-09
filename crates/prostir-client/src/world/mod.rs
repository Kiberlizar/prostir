//! The room: where everything the headset shows stands, and the rules it is arranged
//! by. The presets, "Line up", the magnet, "move all together", following the head,
//! cinema apart from the desk arrangement, the easing of what is drawn towards where
//! it goes, the placeholder of a monitor being added, and the places of the menu, its
//! button and the keyboard window; and what a ray points at, by what is drawn.
//!
//! It keeps two places of each display: where it goes (`placements`) and where it is
//! drawn now (`shown`), which eases after it. What a ray hits and what a hand takes is
//! what is drawn: a monitor still on its way is hit where the person sees it, and taken
//! from there (its place becomes the drawn one), so it never jumps under the hand.
//!
//! Only the app changes it, through these methods: with what the PC and the streams
//! say (the facts it keeps of them: which displays there are, what each is, which
//! stream shows), the menu's actions, the hands and the frame. The time comes in as a
//! parameter, and so does the head: nothing here is the person's, so more people in
//! the room would be more poses passed in. The geometry itself is [`crate::layout`].

#![forbid(unsafe_code)]

mod auto;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::ops::Bound;
use std::time::{Duration, Instant};

use glam::{Quat, Vec2, Vec3};
use log::info;
use prostir_layout::desk::Spot;
use prostir_layout::m;
use prostir_layout::space::{self, Face};
use prostir_proto::state::{
    DisplayId, DisplayKind, DisplayState, Displays, ErrorCode, Mode, ReqId, Row,
};

use crate::clarity::{self, Dev, Quality};
use crate::ids::{DisplayKey, PcId, Target, Thing};
use crate::layout::{
    self, Begin, Desk, DeskMap, Desktop, DesktopMemo, Hit, PixelSize, Placement, Ray, Role, Rule,
};
use crate::pending::{Made, ProfileSwitch};
use crate::persist::{Dirty, File};
use crate::profiles::{self, Profile};
use crate::settings::{Drag, Preset, Settings};
use crate::{physical, ui};

/// The menu's width in the room (see [`panel_width`]).
pub const PANEL_WIDTH: f32 = 0.62;
/// The round button that opens the menu: its size in the room.
pub const BUTTON_SIZE: f32 = 0.075;
/// The keyboard window's depth as a share of its width (a keyboard's shape).
pub const KEYBOARD_ASPECT: f32 = 0.44;
/// The "Attach" button under a pointed-at detached window: size in the room and in
/// pixels, and how far below the window.
pub const ATTACH_WIDTH: f32 = 0.11;
pub const ATTACH_PX: (u32, u32) = (352, 96);
const ATTACH_GAP: f32 = 0.03;
/// Width of the wrist menu in the room.
pub const WRIST_MENU_WIDTH: f32 = 0.13;
/// A placeholder that waited this long for its monitor goes (the monitor may not
/// start; it then stands failed in the list, and the menu says why).
pub const PLACEHOLDER_FOR: Duration = Duration::from_secs(15);
/// How long a changed desktop must hold before the PC is told it: monitors arriving
/// one by one or being laid out again pass through states the desktop should not be
/// shown.
pub const ARRANGE_AFTER: Duration = Duration::from_millis(800);
/// Focus mode: how bright a monitor without the mouse is.
const DIMMED: f32 = 0.4;
/// Two of a piece scaled as one that cut into each other when first looked at in a
/// hold: how deep, and how wide the one held was then (see `World::unbent_first`).
type FirstCuts = BTreeMap<(DisplayKey, DisplayKey), (f32, f32)>;

/// Two of a piece by their places in it, how deep they cut when first looked at, and
/// how wide the one held was then (see `World::unbent`).
type KnownCut = ((usize, usize), (f32, f32));

/// How far round the eye (radians, 2.3 degrees) a monitor resized in a hand is carried
/// on with no other size asked for, for [`CARRY_FOR`] running, before it moves as any
/// monitor does (see [`World::carry_on`]): well past a hand's drift as the stick rests
/// (a hundredth or two).
const CARRY_TURN: f32 = 0.04;
/// ... and for so long running (seconds): a hand's twitch is no carry.
const CARRY_FOR: f32 = 0.055;
/// A monitor with more than this share of it hidden behind another is hidden (1 %;
/// a seam seen at a slant hides less).
const HIDDEN: f64 = 0.01;

/// The menu's width in the room, larger with the "Large" menu setting.
pub fn panel_width(large: bool) -> f32 {
    let scale: f32 = if large { 1.3 } else { 1.0 };
    PANEL_WIDTH * scale
}

pub fn panel_height(large: bool) -> f32 {
    panel_width(large) * ui::HEIGHT as f32 / ui::WIDTH as f32
}

pub fn attach_height() -> f32 {
    ATTACH_WIDTH * ATTACH_PX.1 as f32 / ATTACH_PX.0 as f32
}

pub fn wrist_menu_height() -> f32 {
    WRIST_MENU_WIDTH * ui::WRIST_HEIGHT as f32 / ui::WRIST_WIDTH as f32
}

/// Lying flat (facing up) with its far edge pointing away from `head`, like a
/// keyboard on a desk.
pub fn lying_flat(position: Vec3, head: Vec3) -> Quat {
    let away = Vec3::new(position.x - head.x, 0.0, position.z - head.z).normalize_or(-Vec3::Z);
    Quat::from_rotation_y(m::atan2(-away.x, -away.z))
        * Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2)
}

/// What a display of the PC is, as far as the arrangement goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// A virtual monitor.
    Monitor,
    /// A window panel: placed on its own, never kept.
    Window,
    /// A display of the PC itself.
    Physical,
}

/// One display as the PC's list says.
#[derive(Debug, Clone, Copy)]
struct Listed {
    kind: Kind,
    /// Its picture's size, as the list says.
    size: PixelSize,
    /// It could not start.
    failed: bool,
    /// It sends no pictures for a while (the PC's lock screen, a UAC prompt), and why.
    paused: Option<ErrorCode>,
}

/// Two monitors that may not stay as they are, but one of which could not be moved when
/// the other was resized (the other hand held it, or it did not show): put apart once
/// both show and no hand holds either (see [`World::put_apart`]).
#[derive(Debug, Clone, Copy)]
struct Owed {
    /// The one resized, or moved out of its way.
    mine: DisplayKey,
    other: DisplayKey,
    /// How deep they were seen into each other before, as they may be.
    depth: f64,
}

/// How large a monitor being resized could get at a place (see [`World::grow`]).
#[derive(Debug, Clone, Copy)]
struct Full {
    at: Vec3,
    /// There was no room for it this wide.
    width: f32,
}

/// How many pairs of monitors one step of a resize may look at closely (see
/// `layout::Apart`), four steps a frame at most: more and it does not fit, so a desk
/// where everything is in each other's way takes no frame long. Of the steps that fit,
/// half take 33 and one in a thousand more than 160. A group scaled as one looks at
/// pairs of its own too, which the steps after it in the frame take out of theirs (see
/// [`World::kept_one_piece`]).
const STEP_WORK: usize = 450;

/// What the world keeps of one PC (step 7 note, 4.5: what belongs to each PC): whether
/// it is in a session, its list in that session, its monitors' order and its primary as
/// it says, its own display shown, and the desktop it was told and is to be told.
#[derive(Default)]
struct PcView {
    /// In a session with it.
    connected: bool,
    /// It said its list in this session.
    has_list: bool,
    /// Its monitors left to right, shared with its desktop.
    order: Vec<DisplayKey>,
    primary: Option<DisplayKey>,
    /// Its own displays shown, in its list's order, with where each is on its desktop
    /// (x, y, width, height, where known): placed as one group as they stand there.
    physical: Vec<(DisplayKey, Option<[i32; 4]>)>,
    /// Its monitors and its own displays shown that stream, left to right, with their
    /// stream sizes: what its desktop is made of (see `relist`).
    sizes: Vec<(DisplayKey, u32, u32)>,
    /// The desktop last sent to it.
    sent_layout: Option<Desktop<DisplayKey>>,
    /// The `seq` of the last `Arrange` sent to it in this session (0: none yet).
    arranged_sent: u32,
    /// The newest of them its desktop's layout answers, as it says
    /// (`Displays.arranged`).
    arranged_answered: u32,
    /// Where the monitors and its own displays shown are on its desktop, as it says (in
    /// its logical pixels).
    on_desk: Vec<Spot<DisplayKey>>,
    /// A changed desktop waiting to settle before it is sent.
    pending_layout: Option<(Desktop<DisplayKey>, Instant)>,
    /// The desktop for the arrangement now, kept while nothing moves.
    desktop_memo: DesktopMemo<DisplayKey>,
    /// The rows it is to be told, until the app sends them, with their `seq`.
    arrange: Option<(u32, Vec<Row>)>,
}

/// A monitor being added: where it will appear (shown at once as a placeholder), its
/// size, its request, and its number once the PC made it.
#[derive(Debug, Clone, Copy)]
pub struct Adding {
    pub req: ReqId,
    /// The PC it is asked of.
    pub pc: PcId,
    pub place: Placement,
    pub size: (u32, u32),
    pub id: Option<DisplayKey>,
    /// Its monitor goes into the main row, whose monitors make room only once it is
    /// there: `place` is only where it waits (see `World::waiting_place`).
    into_row: bool,
    since: Instant,
    /// Where the head looked when it was asked for: its place is near there.
    gaze: Vec3,
}

impl Adding {
    /// What it is in the room.
    pub fn thing(&self) -> Thing {
        Thing::Adding {
            pc: self.pc,
            req: self.req,
        }
    }

    /// Its height in the room.
    pub fn height(&self) -> f32 {
        self.place.width * self.size.1 as f32 / self.size.0.max(1) as f32
    }
}

/// A monitor a ray meets, as drawn: where, how high, on which cylinder (none: flat).
#[derive(Debug, Clone, Copy)]
struct Seen {
    id: DisplayKey,
    hit: Hit,
    place: Placement,
    height: f32,
    curve: Option<f32>,
}

/// How sharp a monitor's layer is shown (see [`World::layer_quality`]): worked out
/// again only when its place, its stream's width, the eye, its curve or the choices of
/// "For development" change.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Clear {
    /// What it was worked out for.
    made_for: (Placement, u32, Vec3, Option<f32>, Dev),
    /// Headset pixels per stream pixel at its middle (`None`: not known).
    scale: Option<f32>,
    quality: Quality,
}

/// The arrangement before a size of "For development" laid the monitors out again,
/// put back by its "Reset".
#[cfg(feature = "preview")]
#[derive(Debug, Clone)]
struct BeforeDev {
    placements: BTreeMap<DisplayKey, Placement>,
    /// The stream size each was made for (see [`World::placed_for`]).
    sizes: BTreeMap<DisplayKey, PixelSize>,
    radius: f32,
    tilt: f32,
    sized: layout::Sizes,
}

/// What a ray may point at besides what always stands: the menu while it is open, and
/// the "Attach" button of a detached window while it shows.
#[derive(Debug, Clone, Copy, Default)]
pub struct Pickable {
    pub menu: bool,
    pub attach: Option<DisplayKey>,
}

/// Everything that stands in the room and how it is arranged (see the module).
pub struct World {
    // What there is, as the PCs and the streams say.
    /// Each PC's own (see [`PcView`]).
    pcs: BTreeMap<PcId, PcView>,
    /// The PC of the last session that began: the main one while none is connected
    /// (see [`World::pc`]).
    last: Option<PcId>,
    /// Cinema: one screen shown, the desk arrangement kept aside (see `set_cinema`).
    cinema: bool,
    /// The PCs' displays as their lists last said (none of a PC outside its session).
    listed: BTreeMap<DisplayKey, Listed>,
    /// Every stream shown, and its size in pixels.
    streams: BTreeMap<DisplayKey, PixelSize>,
    /// The runtime draws curved layers.
    curve_supported: bool,
    /// The monitors left to right (each PC's order first, by PC, those no order has
    /// after, by number), and the same with the main PC's laptop screen: made again
    /// whenever what they are made of changes, read every frame.
    lineup: Vec<(DisplayKey, u32, u32)>,
    sizes: Vec<(DisplayKey, u32, u32)>,

    // The arrangement.
    placements: BTreeMap<DisplayKey, Placement>,
    /// Where each display is drawn: follows `placements`, easing into new spots.
    shown: BTreeMap<DisplayKey, Placement>,
    /// How far each monitor has faded in (0 to 1) since it appeared.
    appear: BTreeMap<DisplayKey, f32>,
    /// Current brightness of each monitor, easing towards 1 or the dimmed level.
    brightness: BTreeMap<DisplayKey, f32>,
    /// Where layouts are centred and which way they face (head position, yaw).
    center: (Vec3, f32),
    /// The circle around the head the arrangement stands on (it grows for many
    /// monitors, see `layout::preset_radius`).
    radius: f32,
    /// The headset's pixels per degree, where its model is known (see
    /// `clarity::pixels_per_degree`): monitors are made "1:1" by them.
    ppd: Option<f32>,
    /// How large new monitors are made: as the last preset made them (see
    /// `clarity::preset_sizes`), or as those standing are when the arrangement came
    /// from the file or a profile (see `World::sized_from_places`).
    sized: layout::Sizes,
    /// The choices of "For development" (see `clarity::Dev`).
    dev: Dev,
    /// The arrangement before a size of "For development" laid it out again.
    #[cfg(feature = "preview")]
    before_dev: Option<BeforeDev>,
    /// How sharp each monitor's layer is (see [`World::layer_quality`]).
    clear: BTreeMap<DisplayKey, Clear>,
    /// How far up the arrangement's frame is tilted (see `layout::frame`): lying down,
    /// a band overhead seen from below. The arrangement's own, as a profile keeps it:
    /// a preset sets it when it lays the monitors out.
    tilt: f32,
    /// The stream size each desk placement was made for (see `fit_to_stream`). Not
    /// kept for the cinema view.
    placed_for: BTreeMap<DisplayKey, PixelSize>,
    /// The desk arrangement as last kept, in memory (`layout.txt` follows it and is
    /// never read again); see `save_layout`. In cinema it waits here under the view.
    desk: Desk,
    /// The monitors far to near as drawn this frame and the frame before (see
    /// `layout::draw_order`), kept to be filled again rather than made anew.
    draw_order: Vec<(f32, DisplayKey)>,
    drawn: Vec<DisplayKey>,
    /// What moves with the hands this frame (see `moving_now`), kept likewise.
    moving: Vec<DisplayKey>,
    /// Follow mode is moving the monitors right now.
    following: bool,
    /// Follow mode waits for the head to come back first: a monitor was just placed
    /// with the head turned, and the arrangement must not swing after it.
    follow_hold: bool,
    /// A monitor being added, shown as a placeholder where it will appear.
    adding: Option<Adding>,
    /// A profile being switched to, until its monitors stand where it says.
    switch: Option<ProfileSwitch>,
    /// The PC its request went to: its answers are known by that PC and the number.
    switch_pc: Option<PcId>,

    // The person's things.
    menu: Placement,
    button: Option<Placement>,
    /// Where the keyboard window lies (set the first time it is shown).
    keyboard: Option<Placement>,
    /// The window is where the headset tracks the keyboard (step 8.7): a hand does not
    /// take it, and a ray goes through it.
    keyboard_tracked: bool,
    /// The palm menu, while the palm is turned to the face.
    wrist: Option<Placement>,

    /// What the hands hold (two at most).
    held: [Option<Thing>; 2],
    /// What goes along with the monitor each hand holds: the rest of the group glued
    /// to it, when it is the group's anchor (see [`World::hold`]); none otherwise.
    groups: [Vec<DisplayKey>; 2],
    /// Where the monitor each hand holds stood when taken, and whether it was resized
    /// since (with both hands, or a controller's stick): the magnet gives it its
    /// neighbour's size only when the hand moved it and did not resize it.
    taken: [Option<(Placement, bool)>; 2],
    /// Where the hand put the monitor it holds in the last frame that resized it, and
    /// where it stood then, while that resize goes on: carried on further than
    /// [`CARRY_TURN`] from there with no other size asked for, it moves as any monitor
    /// does (see [`World::carry_on`]); none then, and before it is resized. Whether it
    /// is that far now, and for how long it has been (seconds, counted by the frames).
    sized_at: [Option<(Vec3, Placement)>; 2],
    /// Two of a piece scaled as one (see [`World::unbent`]) that cut into each other
    /// when first looked at in the hands' hold, how deep, and how wide the one held was
    /// then: no deeper while they hold it, frame after frame, than that as the piece is
    /// scaled.
    unbent_first: std::cell::RefCell<FirstCuts>,
    carrying: [bool; 2],
    carried_for: [f32; 2],
    /// Carried on so after a resize: the resize waits, the others' homes kept, until
    /// the hand resizes it again or lets go (see [`World::in_resize`]).
    paused: [bool; 2],
    /// The monitors whose size the magnet never gives the one each hand holds: those
    /// glued to it when it was taken, and the PC's own displays.
    same_size: [Vec<DisplayKey>; 2],
    /// The monitor resized with both hands.
    resizing: Option<DisplayKey>,
    /// The room the others make for a monitor resized in a hand (with both, or by a
    /// controller's stick), from where everything stood when that began until it is let
    /// go (see [`World::resize_to`]).
    apart: layout::Apart<DisplayKey>,
    /// Where and at what size there was no more room for it.
    full: Option<Full>,
    /// How wide both hands ask it to be.
    wanted: Option<f32>,
    /// Those to be put apart later.
    owed: Vec<Owed>,
    /// Monitors that came back larger during a resize: the others make room after it.
    grown: Vec<DisplayKey>,
    /// The arrangement is to be kept once the resize is over.
    unsaved: bool,
    /// A display in a hand moved, or the one resized changed size, since it was taken.
    dragged: bool,
    /// The arrangement was changed by hand since the app last asked: a display moved
    /// or resized, "Line up", two swapped, a layout chosen (see
    /// [`World::take_rearranged`]).
    rearranged: bool,

    /// Where a monitor in a hand may stand (see `layout::limit`), and the floor's
    /// height where it is known.
    bounds: layout::Bounds,
    floor: Option<f32>,
    /// Something happened that may have covered the PC's own displays: they are put
    /// clear of the monitors once nothing is in a hand (see `clear_pc_group`).
    pc_clear_due: bool,
    /// The radius of the cylinder the monitors were last put apart for as drawn, and
    /// the displays they were then (see [`World::apart_as_curved`]).
    curved_for: Option<f32>,
    curved_among: Vec<DisplayKey>,
    /// The pairs (one of the PC's own displays, a monitor) that may stay seen into each
    /// other this deep (radians): the group put so by hand, or with no room for it.
    pc_base: Vec<layout::Allowed<DisplayKey>>,
    /// Where the search may take the PC's displays (the rule; others only measured by
    /// the tests).
    pc_limits: layout::Limits,
    /// A hand put the group where it stands: one of it shown later stays where the
    /// group puts it, and the group with it.
    pc_by_hand: bool,

    /// The magnet's memory (see `stick_of`), asked every frame of a drag.
    stick: layout::StickScratch<DisplayKey>,
    /// Displays the last list no longer has (see [`World::listed`]), and streams it
    /// placed: kept to be filled again.
    gone: Vec<DisplayKey>,
    waiting: Vec<DisplayKey>,
    /// The files this changed since the app last took them.
    saves: Dirty,
}

/// The floor's height in the room's space as the runtime found it (`y`, metres from
/// the room's origin, which is at the eyes), where it can be one: 0.5 to 2.2 m under
/// the origin (plans/pc-display-placement.md, section 7). Else not known.
pub fn floor_height(y: f32) -> Option<f32> {
    (-2.2..=-0.5).contains(&y).then_some(y)
}

/// A window panel, as `listed` says.
fn window(listed: &BTreeMap<DisplayKey, Listed>, id: DisplayKey) -> bool {
    listed.get(&id).is_some_and(|l| l.kind == Kind::Window)
}

/// How much of a monitor outside a group carried one of the group may hide, or be seen
/// behind, before the group stops (2 %: a seam seen at a slant).
const GROUP_SLIVER: f64 = 0.02;

/// The turn round `eye` that takes the way to `from` to the way to `to`, upright (no
/// roll): a group carried with its anchor turns so round the eye, and the eye sees it
/// as it saw it.
fn turn_about(eye: Vec3, from: Vec3, to: Vec3) -> Quat {
    let way = |d: Vec3| {
        let d = d.normalize_or(Vec3::NEG_Z);
        Quat::from_rotation_y(m::atan2(-d.x, -d.z))
            * Quat::from_rotation_x(m::asin(d.y.clamp(-1.0, 1.0)))
    };
    (way(to - eye) * way(from - eye).inverse()).normalize()
}

/// Where the anchor of a group, at `was`, goes when a hand puts it at `p`, seen from
/// `eye`: where the hand puts it, turned round the eye as far as it went (so the group
/// it carries is seen as it was), on a wall as the hand turns it (parallel to it).
fn anchor_at(was: &Placement, p: Placement, eye: Vec3, wall: bool) -> Placement {
    if wall {
        return p;
    }
    Placement {
        rotation: (turn_about(eye, was.position, p.position) * was.rotation).normalize(),
        ..p
    }
}

/// `p` moved as a monitor went from `before` to `after`: turned and carried with it,
/// `scale` times as large, as far from it.
fn moved_along(p: &Placement, before: &Placement, after: &Placement, scale: f32) -> Placement {
    let turn = after.rotation * before.rotation.inverse();
    Placement {
        position: after.position + turn * (p.position - before.position) * scale,
        rotation: (turn * p.rotation).normalize(),
        width: p.width * scale,
    }
}

/// `after`, where a monitor goes from `before`, no larger or smaller than lets every
/// one of `placements` that goes `along` with it, one piece, stay within the size
/// limits (one outside them goes no further out): one scale for all, its own too, or
/// they would go into each other as it alone went on growing.
fn one_scale(
    placements: &BTreeMap<DisplayKey, Placement>,
    along: impl Fn(DisplayKey) -> bool,
    before: &Placement,
    after: Placement,
) -> Placement {
    let width = before.width.max(1e-3);
    let mut scale = after.width / width;
    for (other, p) in placements {
        if along(*other) {
            let w = p.width.max(1e-3);
            scale = scale.clamp(0.2f32.min(w) / w, 8.0f32.max(w) / w);
        }
    }
    // As it was asked to the bit where nothing stops it.
    if scale == after.width / width {
        return after;
    }
    Placement {
        width: width * scale,
        ..after
    }
}

/// Every one of `placements` that goes `along` moves as a monitor went from `before`
/// to `after` (see [`one_scale`]), one piece: moved, turned and scaled with it.
fn carry_along(
    placements: &mut BTreeMap<DisplayKey, Placement>,
    along: impl Fn(DisplayKey) -> bool,
    before: &Placement,
    after: &Placement,
) {
    let scale = after.width / before.width.max(1e-3);
    for (other, p) in placements.iter_mut() {
        if along(*other) {
            *p = moved_along(p, before, after, scale);
        }
    }
}

impl World {
    /// The room at the start: the desk arrangement and the keyboard window's place as
    /// the files kept them. In cinema the view is built once the PC's monitors are here
    /// (see `build_cinema_view_if_due`) and the desk arrangement waits until cinema
    /// ends. `ppd`: the headset's pixels per degree, where its model is known.
    pub fn new(
        desk: Desk,
        keyboard: Option<Placement>,
        curve_supported: bool,
        ppd: Option<f32>,
        s: &Settings,
    ) -> Self {
        let dev = Dev::default();
        let mut world = Self {
            pcs: BTreeMap::new(),
            last: None,
            cinema: s.cinema,
            listed: BTreeMap::new(),
            streams: BTreeMap::new(),
            curve_supported,
            lineup: Vec::new(),
            sizes: Vec::new(),
            placements: BTreeMap::new(),
            shown: BTreeMap::new(),
            appear: BTreeMap::new(),
            brightness: BTreeMap::new(),
            center: (Vec3::ZERO, 0.0),
            radius: layout::RADIUS,
            ppd,
            sized: clarity::start_sizes(ppd, dev.size),
            dev,
            #[cfg(feature = "preview")]
            before_dev: None,
            clear: BTreeMap::new(),
            tilt: layout::tilt(s.preset),
            placed_for: BTreeMap::new(),
            desk,
            draw_order: Vec::new(),
            drawn: Vec::new(),
            moving: Vec::new(),
            following: false,
            follow_hold: false,
            adding: None,
            switch: None,
            switch_pc: None,
            menu: Placement {
                position: Vec3::new(0.0, -0.12, -0.7),
                rotation: Quat::IDENTITY,
                width: panel_width(s.large_menu),
            },
            button: None,
            keyboard,
            keyboard_tracked: false,
            wrist: None,
            held: [None, None],
            groups: [Vec::new(), Vec::new()],
            taken: [None, None],
            sized_at: [None, None],
            unbent_first: std::cell::RefCell::default(),
            carrying: [false, false],
            carried_for: [0.0, 0.0],
            paused: [false, false],
            same_size: [Vec::new(), Vec::new()],
            resizing: None,
            apart: layout::Apart::default(),
            full: None,
            wanted: None,
            owed: Vec::new(),
            grown: Vec::new(),
            unsaved: false,
            dragged: false,
            rearranged: false,
            bounds: layout::Bounds::default(),
            floor: None,
            pc_clear_due: false,
            curved_for: None,
            curved_among: Vec::new(),
            pc_base: Vec::new(),
            pc_limits: layout::Limits::default(),
            pc_by_hand: false,
            stick: layout::StickScratch::default(),
            gone: Vec::new(),
            waiting: Vec::new(),
            saves: Dirty::default(),
        };
        if !world.cinema {
            let saved = world.desk.arrangement().clone();
            world.adopt_desk(saved);
        }
        let (by_hand, allowed) = world.desk.pc_allowed();
        world.pc_by_hand = by_hand;
        world.pc_base = allowed.to_vec();
        world
    }

    // ---- What there is ----

    /// The main PC: the first one in a session, else the one of the last session.
    /// Its primary and its own display shown are those the presets lay out around.
    pub fn pc(&self) -> Option<PcId> {
        self.pcs
            .iter()
            .find(|(_, v)| v.connected)
            .map(|(pc, _)| *pc)
            .or(self.last)
    }

    fn main(&self) -> Option<&PcView> {
        self.pcs.get(&self.pc()?)
    }

    fn main_mut(&mut self) -> Option<&mut PcView> {
        let pc = self.pc()?;
        self.pcs.get_mut(&pc)
    }

    /// PC `pc` is in a session and said its list in it.
    fn has_list(&self, pc: PcId) -> bool {
        self.pcs.get(&pc).is_some_and(|v| v.has_list)
    }

    /// A window panel.
    pub fn is_window(&self, id: DisplayKey) -> bool {
        window(&self.listed, id)
    }

    /// The main PC's own displays shown in the headset, in its list's order, with
    /// where each is on its desktop.
    pub fn physical(&self) -> &[(DisplayKey, Option<[i32; 4]>)] {
        self.main().map_or(&[], |v| v.physical.as_slice())
    }

    /// The main PC's primary display, as it says.
    pub fn primary(&self) -> Option<DisplayKey> {
        self.main()?.primary
    }

    /// A stream of display `id` shows.
    pub fn streams(&self, id: DisplayKey) -> bool {
        self.streams.contains_key(&id)
    }

    /// The streams of every PC together that show, and the monitor being added (once
    /// its stream shows, it is one of those): what the headset's limit of streams at
    /// once (`Caps::streams_max`) counts.
    pub fn streams_taken(&self) -> usize {
        let adding = self
            .adding
            .as_ref()
            .is_some_and(|a| a.id.is_none_or(|id| !self.streams.contains_key(&id)));
        self.streams.len() + usize::from(adding)
    }

    /// The displays of PC `pc` whose streams show.
    pub fn streams_of(&self, pc: PcId) -> impl Iterator<Item = DisplayKey> + '_ {
        self.streams.keys().copied().filter(move |k| k.pc == pc)
    }

    /// The window panels whose streams show, with their sizes in pixels (by their keys).
    pub fn windows(&self) -> impl Iterator<Item = (DisplayKey, PixelSize)> + '_ {
        self.streams
            .iter()
            .filter(|(id, _)| self.is_window(**id))
            .map(|(id, size)| (*id, *size))
    }

    /// The monitors left to right: in the PC's order, unknown ones at the end, with
    /// their stream sizes.
    pub fn monitors(&self) -> &[(DisplayKey, u32, u32)] {
        &self.lineup
    }

    /// Why display `id` sends no pictures for a while, as the PC says (`Paused`): it
    /// keeps its place and its last picture.
    pub fn paused(&self, id: DisplayKey) -> Option<ErrorCode> {
        self.listed.get(&id).and_then(|l| l.paused)
    }

    /// The main PC's own displays shown, whether their streams show yet or not, with
    /// their sizes (the stream's, else the list's) and where each is on its desktop:
    /// the group they make is one whichever of their streams came first
    /// (plans/pc-display-placement.md, section 4).
    fn physical_shown(&self) -> Vec<layout::Physical<DisplayKey>> {
        self.physical()
            .iter()
            .filter_map(|&(id, desk)| {
                let (w, h) = self
                    .streams
                    .get(&id)
                    .copied()
                    .or_else(|| self.listed.get(&id).map(|l| l.size))?;
                Some((id, w, h, desk))
            })
            .collect()
    }

    /// Of the main PC's own displays shown, those whose streams do not show yet: they
    /// take their places in the group once they do.
    fn physical_waiting(&self) -> impl Iterator<Item = DisplayKey> + '_ {
        self.physical()
            .iter()
            .map(|p| p.0)
            .filter(|id| !self.streams.contains_key(id))
    }

    /// The monitors and the PC's own displays kept left to right again, after what they
    /// are made of changed (nothing is allocated once their buffers are large enough).
    fn relist(&mut self) {
        self.lineup.clear();
        for view in self.pcs.values() {
            for &id in &view.order {
                if let Some(&(w, h)) = self.streams.get(&id) {
                    self.lineup.push((id, w, h));
                }
            }
        }
        let known = self.lineup.len();
        for (&id, &(w, h)) in &self.streams {
            if self
                .listed
                .get(&id)
                .is_some_and(|l| l.kind == Kind::Monitor)
                && !self.pcs.get(&id.pc).is_some_and(|v| v.order.contains(&id))
            {
                self.lineup.push((id, w, h));
            }
        }
        if let Some(rest) = self.lineup.get_mut(known..) {
            rest.sort_unstable();
        }
        self.sizes.clear();
        self.sizes.extend_from_slice(&self.lineup);
        let main = self.pc();
        let streams = &self.streams;
        if let Some(view) = main.and_then(|pc| self.pcs.get(&pc)) {
            for (id, _) in &view.physical {
                if let Some(&(w, h)) = streams.get(id) {
                    self.sizes.push((*id, w, h));
                }
            }
        }
        // Each PC's desktop is made of its own displays.
        for (pc, view) in &mut self.pcs {
            view.sizes.clear();
            view.sizes
                .extend(self.lineup.iter().filter(|m| m.0.pc == *pc).copied());
            for (id, _) in &view.physical {
                if let Some(&(w, h)) = streams.get(id) {
                    view.sizes.push((*id, w, h));
                }
            }
        }
    }

    /// A session with PC `pc` began: its desktop is told afresh, by the rows it had (the
    /// last session's, or after a start those `layout.txt` keeps): nothing moved, the
    /// same rows, so its desktop is not rearranged.
    pub fn connected(&mut self, pc: PcId) {
        let kept = self.desk.rows(pc);
        let view = self.pcs.entry(pc).or_default();
        view.connected = true;
        let rows = view
            .sent_layout
            .take()
            .map_or_else(|| kept.to_vec(), |d| d.rows);
        view.sent_layout = Desktop::history(rows);
        view.pending_layout = None;
        view.arranged_sent = 0;
        view.arranged_answered = 0;
        view.on_desk.clear();
        self.last = Some(pc);
    }

    /// The session with PC `pc` ended. The places stay (the same PC comes back with
    /// the same numbers); its next session's list is news, not displays removed, and a
    /// profile being switched to is not any more.
    pub fn disconnected(&mut self, pc: PcId) {
        if let Some(view) = self.pcs.get_mut(&pc) {
            view.connected = false;
            view.order.clear();
            view.has_list = false;
            view.physical.clear();
            view.pending_layout = None;
            view.arrange = None;
            view.on_desk.clear();
        }
        self.listed.retain(|k, _| k.pc != pc);
        // Its streams went with the connection (the app drops their decoders).
        self.streams.retain(|k, _| k.pc != pc);
        self.switch = None;
        self.relist();
    }

    /// The PC listed its displays anew: the one source of which there are. Within a
    /// session, a display that left the list is gone, and its place goes with it (a
    /// display of the PC itself keeps its place: it comes back where it was), from the
    /// desk arrangement too, which cinema keeps aside; what a hand held of it is let
    /// go. Streams that came before the list said what they are are placed now, and
    /// monitors without a place get one. `head`: where it is and where it looks. The
    /// displays gone. Their streams stay until each one's end comes: the list and the
    /// streams come in lanes of their own, so a list that left a display out may come
    /// after the display came back and its stream started anew, and only the stream's
    /// own lane says when it is over.
    pub fn listed(
        &mut self,
        pc: PcId,
        displays: &Displays,
        s: &Settings,
        head: (Vec3, Vec3),
        now: Instant,
    ) -> &[DisplayKey] {
        self.gone.clear();
        if !self.pcs.get(&pc).is_some_and(|v| v.connected) {
            return &self.gone;
        }
        let key = |id: DisplayId| DisplayKey::new(pc, id);
        for (k, l) in &self.listed {
            if k.pc == pc && l.kind != Kind::Physical && displays.get(k.id).is_none() {
                self.gone.push(*k);
            }
        }
        self.listed.retain(|k, _| k.pc != pc);
        for d in &displays.displays {
            let kind = match &d.kind {
                DisplayKind::Virtual => Kind::Monitor,
                DisplayKind::Window { .. } => Kind::Window,
                DisplayKind::Physical { .. } => Kind::Physical,
            };
            let failed = matches!(d.state, DisplayState::Failed { .. });
            let paused = match d.state {
                DisplayState::Paused { error } => Some(error),
                _ => None,
            };
            let size = (d.mode.w, d.mode.h);
            self.listed.insert(
                key(d.id),
                Listed {
                    kind,
                    size,
                    failed,
                    paused,
                },
            );
        }
        let view = self.pcs.entry(pc).or_default();
        // Shown only now, within the session: of the group as it stands, not where it
        // stood when last shown (plans/pc-display-placement.md, section 4).
        let was_shown: Option<Vec<DisplayKey>> = view
            .has_list
            .then(|| view.physical.iter().map(|p| p.0).collect());
        view.has_list = true;
        view.physical.clear();
        view.physical.extend(
            displays
                .displays
                .iter()
                .filter(|d| d.is_shown_physical())
                .map(|d| (key(d.id), d.desk.map(physical::desk_rect))),
        );
        view.order.clear();
        view.order.extend(
            displays
                .displays
                .iter()
                .filter(|d| d.is_virtual())
                .map(|d| key(d.id)),
        );
        view.arranged_answered = displays.arranged;
        view.on_desk.clear();
        view.on_desk.extend(
            displays
                .displays
                .iter()
                .filter(|d| d.is_virtual() || d.is_shown_physical())
                .filter_map(|d| {
                    let [x, y, w, h] = physical::desk_rect(d.desk?);
                    Some(Spot {
                        id: key(d.id),
                        x,
                        y,
                        w,
                        h,
                    })
                }),
        );
        if self.desk.forget(&self.gone) {
            self.saves.mark(File::Desk);
        }
        for id in &self.gone {
            self.placements.remove(id);
            for h in &mut self.held {
                if *h == Some(Thing::Display(*id)) {
                    *h = None;
                }
            }
        }
        let primary = displays.primary.map(key);
        if primary != view.primary {
            info!("primary display: {primary:?}");
            view.primary = primary;
        }
        let now_shown: Vec<DisplayKey> = view.physical.iter().map(|p| p.0).collect();
        if was_shown.as_ref().is_some_and(|was| *was != now_shown) {
            self.pc_clear_due = true;
        }
        if let Some(was) = was_shown
            && Some(pc) == self.pc()
        {
            let new: Vec<DisplayKey> = now_shown
                .iter()
                .filter(|id| !was.contains(id))
                .copied()
                .collect();
            let others_placed = now_shown
                .iter()
                .any(|id| !new.contains(id) && self.placements.contains_key(id));
            if others_placed {
                for id in &new {
                    self.placements.remove(id);
                }
            }
        }
        self.relist();
        if !self.gone.is_empty() {
            self.save_layout();
        }
        // A monitor of a profile being switched to that could not start.
        self.profile_streams(s, now);
        // Streams that came before the list said what they are.
        let mut waiting = std::mem::take(&mut self.waiting);
        waiting.clear();
        waiting.extend(
            self.streams
                .keys()
                .filter(|id| !self.placements.contains_key(id)),
        );
        // By number: the same list placed the same way every time.
        waiting.sort_unstable();
        for &id in &waiting {
            self.stream_shown(id, s, head, now);
        }
        self.waiting = waiting;
        self.place_missing(s, head.1, now);
        self.build_cinema_view_if_due(s, now);
        &self.gone
    }

    /// A stream of display `id` started, `size` pixels: it gets its place (a display
    /// not listed yet waits for the list, unseen).
    pub fn stream_started(
        &mut self,
        id: DisplayKey,
        size: PixelSize,
        s: &Settings,
        head: (Vec3, Vec3),
        now: Instant,
    ) {
        self.streams.insert(id, size);
        self.relist();
        self.stream_shown(id, s, head, now);
    }

    /// The stream of display `id` ended; the display keeps its place (only the list
    /// says it is gone).
    pub fn stream_ended(&mut self, id: DisplayKey) {
        if self.streams.remove(&id).is_some() {
            self.relist();
        }
    }

    /// A stream of display `id` shows: it gets its place.
    fn stream_shown(&mut self, id: DisplayKey, s: &Settings, head: (Vec3, Vec3), now: Instant) {
        let Some(kind) = self.listed.get(&id).map(|l| l.kind) else {
            return;
        };
        let size = self.streams.get(&id).copied();
        if let (Kind::Monitor, Some(size)) = (kind, size)
            && !self.cinema
            && self.fit_to_stream(id, size)
        {
            // Larger now: the neighbours it reaches into make room along the row (after
            // a resize that is on, which has them where they are only for now).
            if self.in_resize() {
                self.grown.push(id);
            } else {
                self.make_room_for(s, id);
            }
        }
        if kind == Kind::Physical {
            self.pc_clear_due = true;
        }
        match kind {
            Kind::Window => {
                if !self.placements.contains_key(&id) {
                    self.place_window_panel(id, head);
                }
            }
            _ if self.switching() => self.profile_streams(s, now),
            // A monitor the arrangement has no place for: next to the others, which
            // stay. One it knows stays where it is.
            _ if !self.placements.contains_key(&id) => self.place_missing(s, head.1, now),
            // It stood where a monitor resized meanwhile, or moved out of that one's way,
            // is now: out of the way, or with no room there as a new one.
            _ => {
                for other in self.put_apart(s) {
                    self.placements.remove(&other);
                    self.place_missing(s, head.1, now);
                }
            }
        }
        self.build_cinema_view_if_due(s, now);
    }

    // ---- What the app reads ----

    /// Where display `id` goes.
    pub fn placement(&self, id: DisplayKey) -> Option<&Placement> {
        self.placements.get(&id)
    }

    /// Where display `id` is drawn now.
    pub fn shown(&self, id: DisplayKey) -> Option<&Placement> {
        self.shown.get(&id)
    }

    /// How far monitor `id` has faded in, 0 to 1.
    pub fn appear(&self, id: DisplayKey) -> f32 {
        self.appear.get(&id).copied().unwrap_or(1.0)
    }

    /// How bright monitor `id` is now (focus mode), 0 to 1.
    pub fn brightness(&self, id: DisplayKey) -> f32 {
        self.brightness.get(&id).copied().unwrap_or(1.0)
    }

    /// The desk arrangement as kept, and the screen cinema shows.
    pub fn desk(&self) -> &Desk {
        &self.desk
    }

    /// The menu's place.
    pub fn menu(&self) -> Placement {
        self.menu
    }

    /// The menu button's place, if it shows.
    pub fn button(&self) -> Option<Placement> {
        self.button
    }

    /// The keyboard window's place, once it has one.
    pub fn keyboard(&self) -> Option<Placement> {
        self.keyboard
    }

    /// The palm menu's place, while it shows.
    pub fn wrist(&self) -> Option<Placement> {
        self.wrist
    }

    /// The monitor being added, shown as a placeholder.
    pub fn adding(&self) -> Option<&Adding> {
        self.adding.as_ref()
    }

    /// A hand holds `thing`.
    pub fn holds(&self, thing: Thing) -> bool {
        self.held.contains(&Some(thing))
    }

    /// A hand holds something.
    pub fn holding(&self) -> bool {
        self.held.iter().any(Option::is_some)
    }

    /// Follow mode is moving the monitors after the head right now.
    pub fn following(&self) -> bool {
        self.following
    }

    /// The monitor resized with both hands.
    pub fn resizing(&self) -> Option<DisplayKey> {
        self.resizing
    }

    /// Whether the arrangement was changed by hand since this was last asked: the
    /// profile it came from is not how it stands any more.
    pub fn take_rearranged(&mut self) -> bool {
        std::mem::take(&mut self.rearranged)
    }

    /// The files changed since this was last asked, to be written after this pass.
    pub fn take_saves(&mut self) -> Dirty {
        std::mem::take(&mut self.saves)
    }

    /// The rows a PC is to be told now (see [`World::settle`]), once: which PC, and
    /// the rows of its own displays.
    pub fn take_arrange(&mut self) -> Option<(PcId, u32, Vec<Row>)> {
        self.pcs
            .iter_mut()
            .find_map(|(pc, v)| v.arrange.take().map(|(seq, rows)| (*pc, seq, rows)))
    }

    /// The monitors in the order they are drawn this frame, far to near, as
    /// [`World::order_drawing`] made it.
    pub fn draw_list(&self) -> &[(f32, DisplayKey)] {
        &self.draw_order
    }

    /// The cylinder curved monitors are drawn on, times the arrangement's radius.
    pub fn curve_factor(&self, s: &Settings) -> Option<f32> {
        self.curve_supported
            .then(|| s.curve.radius_factor())
            .flatten()
    }

    /// The runtime draws curved layers.
    pub fn curve_supported(&self) -> bool {
        self.curve_supported
    }

    pub fn curve_radius(&self, s: &Settings) -> Option<f32> {
        self.curve_factor(s).map(|f| f * self.radius)
    }

    /// The height of display `id` where it goes.
    pub fn height_of(&self, id: DisplayKey) -> f32 {
        match (self.placements.get(&id), self.streams.get(&id)) {
            (Some(p), Some(&(w, h))) => p.width * (h as f32 / w as f32),
            _ => 0.0,
        }
    }

    /// The height of display `id` drawn at `p`.
    fn height_at(&self, id: DisplayKey, p: &Placement) -> Option<f32> {
        let &(w, h) = self.streams.get(&id)?;
        Some(p.width * (h as f32 / w as f32))
    }

    /// Display `id` at `p`, `height` high, as drawn: on the cylinder of the curve `s`
    /// says, but a window panel, which is flat. What the room's rule takes (see
    /// `space::cut`).
    fn face(&self, s: &Settings, id: DisplayKey, p: &Placement, height: f32) -> Face {
        let curve = self.curve_radius(s).filter(|_| !self.is_window(id));
        Face::shown(*p, height, curve)
    }

    // ---- The desktop of the PC ----

    /// Tells the PC how the monitors stand around the user (rows, left to right), so
    /// the desktop's arrangement matches: the mouse leaves a monitor where the next
    /// one is, sideways, up or down. Only an arrangement that held for
    /// [`ARRANGE_AFTER`], and only when it changed (see [`World::take_arrange`]).
    fn send_layout(&mut self, now: Instant) {
        if self.cinema {
            return;
        }
        // Each PC in a session in turn, by number (nothing allocated in the frame).
        let mut changed = false;
        let mut after = None;
        loop {
            let from = after.map_or(Bound::Unbounded, Bound::Excluded);
            let Some(pc) = self
                .pcs
                .range((from, Bound::Unbounded))
                .find(|(_, v)| v.connected)
                .map(|(pc, _)| *pc)
            else {
                break;
            };
            changed |= self.send_layout_of(pc, now);
            after = Some(pc);
        }
        if changed {
            self.relist();
        }
    }

    /// [`World::send_layout`] for PC `pc`, with its own displays: whether its order
    /// changed.
    fn send_layout_of(&mut self, pc: PcId, now: Instant) -> bool {
        let Self {
            pcs,
            placements,
            streams,
            center,
            tilt,
            listed,
            desk,
            saves,
            ..
        } = self;
        let Some(view) = pcs.get_mut(&pc) else {
            return false;
        };
        // Wait until every monitor the PC has is placed: a partial picture would make
        // the desktop rearrange (and blink) once per arriving monitor. One that could
        // not start does not hold the others up: it keeps its place if it had one, and
        // one that never had a place gets one only once it streams.
        let due =
            |id: &DisplayKey| streams.contains_key(id) || listed.get(id).is_some_and(|l| !l.failed);
        let complete = view.order.iter().any(|id| streams.contains_key(id))
            && view
                .order
                .iter()
                .filter(|id| due(id))
                .all(|id| placements.contains_key(id));
        if !complete {
            return false;
        }
        // The laptop screen too: the PC puts it where it stands here. Monitors stay in
        // the rows the PC has until clearly moved out of them, and its desktop stays
        // while it fits as well as a new one would.
        let desktop = {
            let desktop = view.desktop_memo.get_ref(
                placements,
                &view.sizes,
                *center,
                *tilt,
                view.primary,
                Desktop::rows_of(view.sent_layout.as_ref()),
            );
            if desktop.rows.is_empty() || view.sent_layout.as_ref() == Some(&*desktop) {
                view.pending_layout = None;
                return false;
            }
            // Only an arrangement that has held for a moment.
            match &view.pending_layout {
                Some((pending, since)) if *pending == *desktop => {
                    if now.saturating_duration_since(*since) < ARRANGE_AFTER {
                        return false;
                    }
                }
                _ => {
                    view.pending_layout = Some((desktop.clone(), now));
                    return false;
                }
            }
            desktop.clone()
        };
        view.pending_layout = None;
        let rows = desktop.wire(|k| (k.pc == pc).then_some(k.id));
        info!(
            "desktop arrangement of PC {pc}: {}",
            rows.iter()
                .map(|r| {
                    let ids: Vec<u32> = r.ids().map(|id| id.0).collect();
                    let centers: Vec<Option<i32>> = r.entries.iter().map(|e| e.center).collect();
                    format!("{ids:?}@{centers:?}")
                })
                .collect::<Vec<_>>()
                .join(" / ")
        );
        view.order.clear();
        view.order.extend(
            rows.iter()
                .flat_map(Row::ids)
                .map(|id| DisplayKey::new(pc, id))
                .filter(|id| listed.get(id).is_some_and(|l| l.kind == Kind::Monitor)),
        );
        // Kept for the next start too.
        if desk.keep_rows(pc, &desktop.rows) {
            saves.mark(File::Desk);
        }
        view.sent_layout = Some(desktop);
        // From 1, and after the largest 1 again (0 is none).
        view.arranged_sent = view.arranged_sent.wrapping_add(1).max(1);
        view.arrange = Some((view.arranged_sent, rows));
        true
    }

    /// Keeps the desktops' arrangements in step once nothing is being moved: no
    /// monitor in a hand, none resized, no profile being switched to.
    pub fn settle(&mut self, s: &Settings, now: Instant) {
        if self.apart.on() && !self.in_resize() {
            // What was resized is gone, so nothing let it go.
            self.end_resize(s);
        }
        let still = !self.holding() && !self.in_resize() && !self.cinema && !self.switching();
        // The curve changed (on, off, another cylinder), or, curved, other displays
        // show (an arrangement loaded comes before its displays do).
        let curve = self.curve_radius(s);
        let others = curve.is_some()
            && !self
                .sizes
                .iter()
                .map(|m| m.0)
                .eq(self.curved_among.iter().copied());
        if still && (curve != self.curved_for || others) {
            self.curved_for = curve;
            self.curved_among = self.sizes.iter().map(|m| m.0).collect();
            self.apart_as_curved(s);
        }
        if self.pc_clear_due && still {
            self.pc_clear_due = false;
            self.clear_pc_group(s);
        }
        // A group a hand put, and what is allowed where there was no room, stay so
        // after a restart.
        if !self.cinema && self.desk.keep_pc_allowed(self.pc_by_hand, &self.pc_base) {
            self.saves.mark(File::Desk);
        }
        if !self.carried() && !self.switching() {
            self.send_layout(now);
        }
    }

    /// The floor is this high in the room (none: not known): neither a hand nor the
    /// PC's own displays put clear of the monitors take a monitor into it.
    pub fn set_floor(&mut self, floor: Option<f32>) {
        if floor != self.floor {
            info!("floor: {floor:?}");
            self.floor = floor;
            self.pc_clear_due = true;
        }
    }

    /// The monitors on the map (look one up with `DeskMap::spot`): the main PC's
    /// desktop as it says, once that answers the newest `Arrange` sent to it and the
    /// arrangement is the one sent (in cinema mode, which leaves the desktop as it is,
    /// whatever is shown); else, and while the PC has none of them on its desktop, the
    /// headset's own plan of the arrangement as it stands, a preview (see
    /// `layout::Desktop`): also while it waits to be sent (not held long enough, a
    /// monitor not placed yet, a profile being switched to). While a monitor is in a
    /// hand or resized the map shows what it showed until the hand lets go (nothing is
    /// worked out, nor allocated, in the frames of a drag).
    pub fn map_spots(&self) -> Option<DeskMap<'_, DisplayKey>> {
        let view = self.main()?;
        let answered = view.arranged_answered == view.arranged_sent && !view.on_desk.is_empty();
        if answered && self.cinema {
            return Some(DeskMap::Pc(&view.on_desk));
        }
        // Not borrowed while it may be made anew.
        let kept = self.carried().then(|| view.desktop_memo.last()).flatten();
        let plan = match kept {
            Some(last) => last,
            None => view.desktop_memo.get_ref(
                &self.placements,
                &view.sizes,
                self.center,
                self.tilt,
                view.primary,
                Desktop::rows_of(view.sent_layout.as_ref()),
            ),
        };
        if answered && view.sent_layout.as_ref() == Some(&*plan) {
            return Some(DeskMap::Pc(&view.on_desk));
        }
        Some(DeskMap::Preview(plan))
    }

    /// This headset became the main one of PC `pc` (its `Access`): until now its
    /// arrangement was not the desktop's, so it is told again once it stands, by the
    /// same rows.
    pub fn arrange_again(&mut self, pc: PcId) {
        if let Some(view) = self.pcs.get_mut(&pc) {
            let rows = view.sent_layout.take().map(|d| d.rows).unwrap_or_default();
            view.sent_layout = Desktop::history(rows);
            view.pending_layout = None;
        }
    }

    /// A monitor is in a hand, or resized with both.
    fn carried(&self) -> bool {
        self.held.iter().flatten().any(|t| t.display().is_some()) || self.resizing.is_some()
    }

    /// The rows the main PC's desktop is laid out by, by id: those last sent, or those
    /// a profile switched to was saved with until its desktop is sent (see
    /// `rows_from`). Their neighbours stay neighbours until clearly moved apart
    /// (`rows::rows_of`).
    fn sent_rows(&self) -> &[Vec<DisplayKey>] {
        self.main()
            .and_then(|v| v.sent_layout.as_ref())
            .map_or(&[], |d| &d.rows)
    }

    /// A profile switched to is another arrangement: its rows are those it was saved
    /// with (by the PC's numbers now), or, for a profile without them, start afresh
    /// (see `layout::Desktop::history`).
    fn rows_from(&mut self, rows: Vec<Vec<DisplayKey>>) {
        if let Some(view) = self.main_mut() {
            view.sent_layout = Desktop::history(rows);
            view.pending_layout = None;
        }
    }

    // ---- Laying out ----

    /// Layouts are worked out around the origin facing -Z; this moves them to where
    /// the user sat and looked when they last asked to bring everything in front.
    fn around_user(
        &self,
        mut placements: BTreeMap<DisplayKey, Placement>,
    ) -> BTreeMap<DisplayKey, Placement> {
        for p in placements.values_mut() {
            *p = layout::carried(p, (Vec3::ZERO, 0.0), self.center);
        }
        placements
    }

    /// Puts the PC's own displays shown back under the primary monitor as one group
    /// (see `layout::arrange`), leaving the rest alone: all of them, as they stand to
    /// each other on the PC's desktop (one more of them shown changes the group).
    fn place_physical(&mut self, s: &Settings) {
        let laid = self.physical_laid(s);
        self.placements.extend(laid);
        self.drop_waiting_places();
        // Laid out anew: what was allowed where it stood is not.
        self.pc_clear_due = true;
        self.pc_base.clear();
        self.pc_by_hand = false;
    }

    /// Those of the PC's own displays shown whose streams do not show yet have no place:
    /// they take theirs in the group as it stands once they do.
    fn drop_waiting_places(&mut self) {
        let waiting: Vec<DisplayKey> = self.physical_waiting().collect();
        for id in waiting {
            self.placements.remove(&id);
        }
    }

    /// The PC's own displays shown, laid out as one group under the primary monitor
    /// (see `layout::arrange`): those whose streams do not show yet too, so the group is
    /// the same whichever came first.
    fn physical_laid(&self, s: &Settings) -> Vec<(DisplayKey, Placement)> {
        let physical = self.physical_shown();
        let laid = self.around_user(layout::arrange_sized(
            s.preset,
            &self.lineup,
            self.primary(),
            &physical,
            self.curve_factor(s),
            self.sized,
        ));
        physical
            .iter()
            .filter_map(|(id, ..)| Some((*id, *laid.get(id)?)))
            .collect()
    }

    /// Where each of the PC's own displays shown stands in the group, with its height:
    /// where it is placed, else where the group puts it next to one placed already,
    /// wherever the person moved that one, at its scale (see `layout::kept_to`: the
    /// group is laid out with every display shown, so one whose stream comes later is
    /// as large as it is in the group); where none is placed, as the preset lays the
    /// group out (see [`Self::physical_laid`]). The one the others stand by first.
    fn group_places(&self, s: &Settings) -> Vec<(DisplayKey, Placement, f32)> {
        let laid = self.physical_laid(s);
        // One that shows first: one without a stream may stand where it stood long ago.
        let anchor = laid
            .iter()
            .filter(|(id, _)| self.streams.contains_key(id))
            .chain(laid.iter())
            .find_map(|(id, at)| Some((*id, *at, *self.placements.get(id)?)));
        let mut out: Vec<(DisplayKey, Placement, f32)> = laid
            .iter()
            .map(|&(id, at)| {
                let p = match (self.placements.get(&id), anchor) {
                    (Some(p), _) => *p,
                    (None, Some((_, from, to))) => layout::kept_to(at, from, to),
                    (None, None) => at,
                };
                let (w, h) = self
                    .streams
                    .get(&id)
                    .copied()
                    .or_else(|| self.listed.get(&id).map(|l| l.size))
                    .unwrap_or((16, 9));
                (id, p, p.width * h as f32 / w.max(1) as f32)
            })
            .collect();
        if let Some(i) = anchor.and_then(|a| out.iter().position(|o| o.0 == a.0)) {
            out.swap(0, i);
        }
        out
    }

    /// The PC's own displays that show and have no place yet get one in the group (see
    /// [`Self::group_places`]); those placed stay where they are. Then the group is put
    /// clear of the monitors (see [`Self::clear_pc_group`]).
    fn place_new_physical(&mut self, s: &Settings) {
        let mut new = Vec::new();
        for (id, p, _) in self.group_places(s) {
            if !self.placements.contains_key(&id) && self.streams.contains_key(&id) {
                self.placements.insert(id, p);
                new.push(id);
            }
        }
        if self.pc_by_hand {
            // Where a hand put the group, the one shown now stays with it.
            let depths = self.pc_depths_now(s);
            self.pc_base
                .extend(depths.into_iter().filter(|d| new.contains(&d.0)));
        }
        self.pc_clear_due = true;
    }

    /// The PC's own displays turned down round the eye (or up), as one piece, out of
    /// the way of the monitors as the eye sees them, or made smaller where they must
    /// (see `layout::clear_group`, plans/pc-display-placement.md): once something may
    /// have covered them, when nothing is in a hand. Where there is no room, the least
    /// bad place, and how deep the group is seen into the monitors there is allowed
    /// from then on (said in the log).
    fn clear_pc_group(&mut self, s: &Settings) {
        let group = self.group_places(s);
        if !group.iter().any(|g| self.placements.contains_key(&g.0)) {
            return;
        }
        let others = self.pc_obstacles();
        let clear = layout::Clear {
            group: &group,
            others: &others,
            base: &self.pc_base,
            frame: layout::frame(self.center, self.tilt),
            floor: self.floor,
            bounds: self.bounds,
            limits: self.pc_limits,
            curve: self.curve_radius(s),
        };
        let mut work = 0;
        let cleared = layout::clear_group(&clear, &mut work);
        let turn = match cleared {
            layout::Cleared::Stays => return,
            layout::Cleared::Moved(t) => {
                self.pc_by_hand = false;
                Some(t)
            }
            layout::Cleared::Least(t, depths) => {
                log::warn!(
                    "no room for the PC's displays clear of the monitors ({work} looks): \
                     {} pairs seen into each other",
                    depths.len()
                );
                self.pc_base = depths;
                t
            }
        };
        if let Some(t) = turn {
            for (id, ..) in &group {
                if let Some(p) = self.placements.get_mut(id) {
                    *p = layout::turned(p, &t);
                }
            }
            self.save_layout();
        }
    }

    /// What the PC's own displays are put clear of: every monitor placed whose height
    /// is known, those of the main PC that will stream soon too (placed, not failed:
    /// after a switch). Not window panels, the menu nor the keyboard.
    fn pc_obstacles(&self) -> Vec<(DisplayKey, Placement, f32)> {
        let mut out: Vec<(DisplayKey, Placement, f32)> = self
            .lineup
            .iter()
            .filter_map(|m| {
                let p = *self.placements.get(&m.0)?;
                Some((m.0, p, p.width * m.2 as f32 / m.1.max(1) as f32))
            })
            .collect();
        let main = self.pc();
        for (id, l) in &self.listed {
            if Some(id.pc) == main
                && l.kind == Kind::Monitor
                && !l.failed
                && !self.streams.contains_key(id)
                && let Some(p) = self.placements.get(id)
            {
                out.push((*id, *p, p.width * l.size.1 as f32 / l.size.0.max(1) as f32));
            }
        }
        out.sort_unstable_by_key(|o| o.0);
        out
    }

    /// The pairs of the PC's own displays and monitors seen into each other as they
    /// stand: a group a hand put so may stay so (no deeper), until it is moved again or
    /// the arrangement is made anew.
    fn pc_depths_now(&self, s: &Settings) -> Vec<layout::Allowed<DisplayKey>> {
        let group = self.group_places(s);
        let others = self.pc_obstacles();
        layout::seen_depths(&layout::Clear {
            group: &group,
            others: &others,
            base: &[],
            frame: layout::frame(self.center, self.tilt),
            floor: self.floor,
            bounds: self.bounds,
            limits: self.pc_limits,
            curve: self.curve_radius(s),
        })
    }

    /// The main PC's own displays that show and have a place: the group they stand in,
    /// moved as one piece (see `layout::make_room`).
    fn placed_group(&self) -> Vec<DisplayKey> {
        self.physical()
            .iter()
            .map(|p| p.0)
            .filter(|id| self.streams.contains_key(id) && self.placements.contains_key(id))
            .collect()
    }

    /// Where each of `monitors` that has a place stands, and how high it is.
    fn placed_heights(&self, monitors: &[(DisplayKey, u32, u32)]) -> Vec<(Placement, f32)> {
        monitors
            .iter()
            .filter_map(|m| {
                let p = *self.placements.get(&m.0)?;
                Some((p, self.height_at(m.0, &p)?))
            })
            .collect()
    }

    /// Lays the monitors of this session's PC (and its own display shown) out by the
    /// chosen preset, or in cinema its one screen. Only the places it lays out change:
    /// window panels, another PC's displays and a display of this PC that shows
    /// nothing now (a closed laptop's panel) stay where they are. With nothing to lay
    /// out (no PC yet, or no monitor of it streams) nothing changes and nothing is
    /// saved, so the arrangement waiting for its PC is not lost. What the hands held
    /// is let go.
    pub fn arrange_all(&mut self, s: &Settings, now: Instant) {
        if self.cinema {
            // The view takes the place of the monitors here, which it does not show (the
            // desk keeps theirs).
            let view = self.around_user(layout::cinema(&self.lineup, self.desk.cinema()));
            let (listed, pc) = (&self.listed, self.pc());
            self.placements
                .retain(|k, _| window(listed, *k) || pc.is_some_and(|pc| pc != k.pc));
            self.placements.extend(view);
            self.drop_holds();
            return;
        }
        if self.lineup.is_empty() {
            return;
        }
        let physical = self.physical_shown();
        let (primary, curve) = (self.primary(), self.curve_factor(s));
        self.sized = clarity::preset_sizes(self.ppd, self.dev.size, |sized| {
            layout::largest_scale(s.preset, &self.lineup, primary, &physical, curve, sized)
        });
        self.radius = layout::preset_radius_sized(s.preset, &self.lineup, primary, self.sized);
        self.tilt = layout::tilt(s.preset);
        let laid = self.around_user(layout::arrange_sized(
            s.preset,
            &self.lineup,
            primary,
            &physical,
            curve,
            self.sized,
        ));
        self.placements.extend(laid);
        self.drop_waiting_places();
        self.pc_clear_due = true;
        self.pc_base.clear();
        self.pc_by_hand = false;
        self.drop_holds();
        self.save_layout();
        self.send_layout(now);
    }

    /// Another preset was chosen (`s` says which): the arrangement's tilt is its, and
    /// everything is laid out by it.
    pub fn preset_chosen(&mut self, s: &Settings, now: Instant) {
        self.rearranged = true;
        self.tilt = layout::tilt(s.preset);
        self.arrange_all(s, now);
    }

    /// Another curve was chosen: flat, the PC's own displays hang tilted, curved they
    /// continue the cylinder.
    pub fn curve_chosen(&mut self, s: &Settings) {
        if !self.cinema {
            self.place_physical(s);
        }
    }

    /// Monitors without a place get one: all by the preset when none has any (the
    /// first start), else each next to the others (see `layout::place_new`), which
    /// stay where they are. The laptop screen goes under the primary monitor. `gaze`:
    /// where the head looks.
    fn place_missing(&mut self, s: &Settings, gaze: Vec3, now: Instant) {
        if self.cinema || self.switching() {
            return;
        }
        if self.lineup.is_empty() {
            return;
        }
        if !self
            .lineup
            .iter()
            .any(|m| self.placements.contains_key(&m.0))
        {
            self.arrange_all(s, now);
            return;
        }
        let mut placed = false;
        for i in 0..self.lineup.len() {
            let Some(&m) = self.lineup.get(i) else {
                break;
            };
            if self.placements.contains_key(&m.0) {
                continue;
            }
            // Where its placeholder stood, for the monitor being added, while nothing
            // took that place meanwhile.
            let (at, push) = match &self.adding {
                Some(a)
                    if a.id == Some(m.0)
                        && !a.into_row
                        && !layout::covers_any(
                            &self.placements,
                            &self.sizes,
                            m.0,
                            (m.1, m.2),
                            &a.place,
                            ((self.center, self.tilt), self.curve_radius(s)),
                        ) =>
                {
                    (a.place, false)
                }
                _ => self.place_for_new(s, (m.1, m.2), gaze),
            };
            info!("monitor {} placed next to the others", m.0);
            self.placements.insert(m.0, at);
            if push {
                // Into the main row: its neighbours there make room along it. What
                // that lifts out of its way out of view (a row over them, out from
                // behind it), the whole further away brings back.
                self.make_room_for(s, m.0);
                self.further_into_view(s, &[]);
            }
            placed = true;
            // A placeholder still waiting (another monitor asked for meanwhile) moves
            // to where its monitor goes now, out of the way of this one.
            if let Some(a) = self.adding.filter(|a| a.id != Some(m.0)) {
                let (place, into_row) = self.waiting_place(s, a.size, a.gaze);
                if let Some(a) = &mut self.adding {
                    a.place = place;
                    a.into_row = into_row;
                }
            }
        }
        if self
            .physical()
            .iter()
            .any(|(id, _)| self.streams.contains_key(id) && !self.placements.contains_key(id))
        {
            self.place_new_physical(s);
            placed = true;
        }
        if placed {
            self.pc_clear_due = true;
            self.save_layout();
        }
    }

    /// Where a new monitor of `size` pixels goes next to the others (it has no place
    /// yet), near where the head looks (`gaze`), in view; `true` when that is in the
    /// main row and its neighbours there are to make room (see `layout::place_in_view`):
    /// any monitor, as over a row it may be out of view.
    fn place_for_new(&self, s: &Settings, size: (u32, u32), gaze: Vec3) -> (Placement, bool) {
        self.place_in_view(s, size, gaze, true)
    }

    /// Where the placeholder of a new monitor of `size` pixels waits for its picture:
    /// where the monitor goes (see [`Self::place_for_new`]); but where that is in the
    /// main row, whose monitors make room only once it comes, where it covers nothing
    /// (see `layout::place_waiting`), and then `true`.
    fn waiting_place(&self, s: &Settings, size: (u32, u32), gaze: Vec3) -> (Placement, bool) {
        let (place, into_row) = self.place_for_new(s, size, gaze);
        if !into_row {
            return (place, false);
        }
        let waits = layout::place_waiting(
            &self.placements,
            &self.sizes,
            size,
            self.center,
            self.tilt,
            gaze,
            self.sent_rows(),
            self.circle(s),
            place,
        );
        (waits, true)
    }

    /// [`Self::place_for_new`]; `any`: any monitor may go into the main row, not only
    /// one too wide for its circle.
    fn place_in_view(
        &self,
        s: &Settings,
        size: (u32, u32),
        gaze: Vec3,
        any: bool,
    ) -> (Placement, bool) {
        layout::place_in_view(
            &self.placements,
            &self.sizes,
            size,
            self.center,
            self.tilt,
            gaze,
            self.sent_rows(),
            self.circle(s),
            any,
        )
    }

    /// The circle new monitors go on, how large they are made, and the cylinder they
    /// are drawn on.
    fn circle(&self, s: &Settings) -> layout::Circle {
        layout::Circle {
            radius: self.radius,
            sizes: self.sized,
            curve: self.curve_radius(s),
        }
    }

    /// The monitors beside `id` in its row that it covers are pushed aside along the
    /// row, the PC's own displays as one piece, and those over or under the row that
    /// then go through one of them or are seen behind one are lifted clear (see
    /// `layout::make_room`).
    fn make_room_for(&mut self, s: &Settings, id: DisplayKey) {
        self.pc_clear_due = true;
        let group = self.placed_group();
        let curve = self.curve_radius(s);
        layout::make_room(
            &mut self.placements,
            &self.sizes,
            (self.center, self.tilt),
            s.preset == Preset::Wall,
            &group,
            id,
            curve,
        );
    }

    /// A new window panel: in front of the user, a little closer than the monitors and
    /// below eye level, beside panels already there. Flat, at the monitors' sharpness.
    fn place_window_panel(&mut self, id: DisplayKey, (head, forward): (Vec3, Vec3)) {
        let Some(&(width_px, _)) = self.streams.get(&id) else {
            return;
        };
        const DISTANCE: f32 = 0.8;
        let flat = Vec3::new(forward.x, 0.0, forward.z).normalize_or(-Vec3::Z);
        let right = Vec3::new(-flat.z, 0.0, flat.x);
        let others = self
            .placements
            .keys()
            .filter(|k| self.is_window(**k) && **k != id)
            .count();
        let per_pixel = self.sized.others.metres_per_pixel(width_px, self.radius);
        let width = (width_px as f32 * per_pixel * DISTANCE / self.radius).clamp(0.2, 1.2);
        let position = head + flat * DISTANCE - Vec3::Y * 0.12 + right * (0.15 * others as f32);
        self.placements.insert(
            id,
            Placement {
                position,
                rotation: layout::facing(position, Vec3::new(head.x, position.y, head.z)),
                width,
            },
        );
    }

    // ---- The desk and cinema ----

    /// Keeps the arrangement as the desk layout, and `layout.txt` is saved after this
    /// pass. In cinema mode `placements` is the cinema view, which is not kept: the
    /// desk layout stays as the user left it. Window panels are placed afresh when
    /// they appear, so they are not kept.
    pub fn save_layout(&mut self) {
        // The others may stand out of the way of a monitor being resized only for now:
        // kept once it is let go.
        if self.in_resize() {
            self.unsaved = true;
            return;
        }
        self.unsaved = false;
        let listed = &self.listed;
        let kept = self.desk.keep(
            self.placements
                .iter()
                .filter(|(id, _)| !window(listed, **id))
                .map(|(id, p)| (*id, *p)),
            &self.placed_for,
            (self.center, self.radius, self.tilt),
            self.cinema,
        );
        if kept {
            self.saves.mark(File::Desk);
        }
    }

    /// Takes `saved` as the desk arrangement. Window panels stay where they are; a
    /// monitor whose stream changed size since keeps the size of its pixels; layouts
    /// keep facing the way this one was laid out (from a file that does not say, the
    /// way its monitors face).
    fn adopt_desk(&mut self, saved: layout::Arrangement) {
        let listed = &self.listed;
        self.placements.retain(|id, _| window(listed, *id));
        self.placements.extend(saved.placements);
        self.placed_for = saved.sizes;
        self.radius = saved.radius.unwrap_or(layout::RADIUS);
        // A desk never kept (none saved yet) keeps the tilt of the preset.
        if saved.center.is_some() {
            self.tilt = saved.tilt;
        }
        for (&id, &size) in &self.streams {
            if !window(&self.listed, id) {
                if let (Some(p), Some(&was)) =
                    (self.placements.get_mut(&id), self.placed_for.get(&id))
                {
                    *p = layout::refit(*p, was, size);
                }
                self.placed_for.insert(id, size);
            }
        }
        self.center = saved.center.unwrap_or_else(|| {
            let desk: BTreeMap<DisplayKey, Placement> = self
                .placements
                .iter()
                .filter(|(id, _)| !self.is_window(**id))
                .map(|(id, p)| (*id, *p))
                .collect();
            (
                Vec3::ZERO,
                layout::facing_yaw(&desk, Vec3::ZERO).unwrap_or(0.0),
            )
        });
        self.sized = self.sized_from_places();
    }

    /// How large new monitors are made beside an arrangement that came from elsewhere
    /// (the file, a profile): the standard size where every monitor standing has it
    /// (or the headset's pixels are not known, or the standard size is chosen); else
    /// seen at the scale the middle one of them (by scale) is shown at, for all. With
    /// nothing standing, as at the start (1:1).
    fn sized_from_places(&self) -> layout::Sizes {
        let Some(ppd) = self
            .ppd
            .filter(|_| self.dev.size != clarity::MonitorSize::Standard)
        else {
            return layout::Sizes::default();
        };
        let eye = self.center.0;
        let standing: Vec<(f32, f32)> = self
            .placements
            .iter()
            .filter(|(id, _)| !self.is_window(**id))
            .filter_map(|(id, p)| {
                let (w, _) = self
                    .streams
                    .get(id)
                    .or_else(|| self.placed_for.get(id))
                    .copied()?;
                let per_pixel = p.width / w.max(1) as f32;
                Some((per_pixel, clarity::shown(p, w, eye, None, ppd)))
            })
            .collect();
        if standing.is_empty() {
            return clarity::start_sizes(self.ppd, self.dev.size);
        }
        let standard = layout::METRES_PER_PIXEL;
        if standing
            .iter()
            .all(|(m, _)| (m / standard - 1.0).abs() < 0.005)
        {
            return layout::Sizes::default();
        }
        let mut scales: Vec<f32> = standing.iter().map(|(_, s)| *s).collect();
        scales.sort_by(f32::total_cmp);
        layout::Sizes::all(layout::Size::Seen {
            ppd,
            scale: scales[scales.len() / 2],
        })
    }

    /// The desk placement of monitor `id` follows its stream, now `size` pixels: the
    /// same size of a pixel as before (see `layout::refit`). Whether its size changed.
    fn fit_to_stream(&mut self, id: DisplayKey, size: PixelSize) -> bool {
        let mut changed = false;
        if let (Some(p), Some(&was)) = (self.placements.get_mut(&id), self.placed_for.get(&id)) {
            let now = layout::refit(*p, was, size);
            changed = now != *p;
            *p = now;
        }
        self.placed_for.insert(id, size);
        self.pc_clear_due |= changed;
        changed
    }

    /// Turns cinema mode on or off (`s`: the settings, for the preset it lays out
    /// with). The one place that switches it: the
    /// desk layout is kept before the cinema view replaces it (follow mode may have
    /// moved it), and comes back after from memory (not from its file, which may not
    /// be written yet), window panels staying where they are.
    pub fn set_cinema(&mut self, s: &Settings, on: bool, gaze: Vec3, now: Instant) {
        if on == self.cinema {
            return;
        }
        if on {
            // What the hands held is let go: kept as it stands.
            self.drop_holds();
            self.save_layout();
            self.cinema = true;
            self.arrange_all(s, now);
            return;
        }
        self.cinema = false;
        let saved = self.desk.arrangement().clone();
        self.adopt_desk(saved);
        // Shown first in cinema, or covered meanwhile: cleared now.
        self.pc_clear_due = true;
        self.place_missing(s, gaze, now);
    }

    /// Cinema shows its one screen, the desk arrangement waiting under it.
    pub fn cinema(&self) -> bool {
        self.cinema
    }

    /// Cinema shows `screen` from now on (and now, in cinema).
    pub fn pick_cinema(&mut self, screen: DisplayKey, s: &Settings, now: Instant) {
        if self.desk.pick_cinema(Some(screen)) {
            self.saves.mark(File::Desk);
        }
        if self.cinema {
            self.arrange_all(s, now);
        }
    }

    /// Cinema mode with no view yet (started in cinema, or switched to a PC in it):
    /// built once every monitor the PC has is here, so the chosen screen is among
    /// them. A view that exists, moved by hand perhaps, is left alone.
    fn build_cinema_view_if_due(&mut self, s: &Settings, now: Instant) {
        let order = self.main().map_or(&[][..], |v| &v.order);
        let due = self.cinema
            && !order.is_empty()
            && order.iter().all(|id| self.streams.contains_key(id))
            && !order.iter().any(|id| self.placements.contains_key(id));
        if due {
            self.arrange_all(s, now);
        }
    }

    /// PC `pc` was forgotten: the places of its displays go (from the arrangement, and
    /// from the desk arrangement kept aside in cinema), so does the cinema's pick of
    /// one. Paired again later, its displays are laid out afresh.
    pub fn forget_pc(&mut self, pc: PcId) {
        let of_pc = |k: &DisplayKey| k.pc == pc;
        self.placements.retain(|k, _| !of_pc(k));
        self.placed_for.retain(|k, _| !of_pc(k));
        self.pcs.remove(&pc);
        if self.last == Some(pc) {
            self.last = None;
        }
        let gone: Vec<DisplayKey> = self
            .desk
            .arrangement()
            .placements
            .keys()
            .copied()
            .chain(self.desk.cinema())
            .chain(self.desk.rows(pc).iter().flatten().copied())
            .filter(of_pc)
            .collect();
        if self.desk.forget(&gone) {
            self.saves.mark(File::Desk);
        }
    }

    // ---- Profiles ----

    /// The setup as it is now (see `Profile::of`): the monitors left to right with
    /// their scales (`scale` of each, as the PC says), the primary, the PC's own
    /// displays `shown`, and where they stand (in cinema, the desk arrangement as kept
    /// before it).
    pub fn profile(&self, shown: Vec<DisplayKey>, scale: impl Fn(DisplayKey) -> u16) -> Profile {
        let live = layout::Arrangement {
            placements: self.placements.clone(),
            sizes: BTreeMap::new(),
            center: Some(self.center),
            radius: Some(self.radius),
            tilt: self.tilt,
        };
        let monitors: Vec<(DisplayKey, Mode)> = self
            .lineup
            .iter()
            .map(|&(k, w, h)| {
                (
                    k,
                    Mode {
                        w,
                        h,
                        scale: scale(k),
                    },
                )
            })
            .collect();
        let desk = self.cinema.then(|| self.desk.arrangement());
        // The PC's own displays stand in the same arrangement as the monitors.
        let kept = desk.unwrap_or(&live);
        let shown = shown
            .into_iter()
            .map(|k| (k, kept.placements.get(&k).copied()))
            .collect();
        Profile::of(
            &monitors,
            self.primary(),
            shown,
            &live,
            desk,
            self.sent_rows(),
        )
    }

    /// A profile is being switched to (`None`: none any more): the monitors are not
    /// laid out one by one, nor the desktop's arrangement sent, until it stands.
    /// `switch`: the PC asked, and how it stands.
    pub fn switch_to(&mut self, switch: Option<(PcId, ProfileSwitch)>) {
        let (pc, switch) = switch.unzip();
        self.switch = switch;
        self.switch_pc = pc;
    }

    /// The PC's own displays a profile put in their places (`shown`, as saved around its
    /// `frame`) that PC `pc` lists as its own now, around the center `at`. A display it
    /// does not have (unplugged for good, forgotten by the PC) is skipped: the profile
    /// keeps its place, the arrangement has none for it.
    fn displays_standing(
        &self,
        pc: Option<PcId>,
        shown: &[(DisplayKey, Placement)],
        frame: Option<profiles::ProfileFrame>,
        at: (Vec3, f32),
    ) -> Vec<(DisplayKey, Placement)> {
        shown
            .iter()
            .filter(|(k, _)| {
                Some(k.pc) == pc && self.listed.get(k).is_some_and(|l| l.kind == Kind::Physical)
            })
            .map(|&(k, p)| (k, profiles::stand(p, frame, at)))
            .collect()
    }

    /// A profile is being switched to.
    pub fn switching(&self) -> bool {
        self.switch.is_some()
    }

    /// The profile being switched to is the one of request `req` to PC `pc` (two
    /// PCs number their requests each on their own).
    pub fn switching_with(&self, pc: PcId, req: ReqId) -> bool {
        self.switch_pc == Some(pc) && self.switch.as_ref().is_some_and(|s| s.req == req)
    }

    /// The PC made a profile's monitors (`ids`, in the order of its monitors): they
    /// take the profile's places, and with them the PC's own displays the profile
    /// shows, at the places it kept for them (a display it did not keep one for stays
    /// where it is, and a display it has no place for any more is skipped). A profile
    /// without places gets the layout of the preset once all monitors stream. In
    /// cinema the profile's places become the desk arrangement under the cinema view,
    /// shown once cinema ends.
    pub fn profile_made(&mut self, ids: Vec<DisplayKey>, s: &Settings, gaze: Vec3, now: Instant) {
        let pc = self.switch_pc;
        let Some(switch) = &mut self.switch else {
            return;
        };
        let (frame, rows) = (switch.frame, switch.rows.clone());
        let shown = std::mem::take(&mut switch.shown_places);
        let radius = frame.map_or(layout::RADIUS, |f| f.radius);
        match switch.made(ids, now) {
            Made::Places(made) if self.cinema => {
                self.switch = None;
                let mut desk = self.desk.arrangement().clone();
                let at = desk.center.unwrap_or(self.center);
                let (placed, rows) = profiles::standing(&made, frame, &rows, at);
                for (id, p) in placed {
                    desk.placements.insert(id, p);
                    desk.sizes.remove(&id);
                }
                for (id, p) in self.displays_standing(pc, &shown, frame, at) {
                    desk.placements.insert(id, p);
                }
                let tilt = frame.map_or(desk.tilt, |f| f.tilt);
                self.desk
                    .keep(desk.placements, &desk.sizes, (at, radius, tilt), false);
                self.saves.mark(File::Desk);
                self.rows_from(rows);
            }
            Made::Places(made) => {
                // Seen from the user's eye now as they were from the eye they were
                // saved around. Worked out here, once the monitors are made: following
                // the head meanwhile moves the center.
                let (placed, rows) = profiles::standing(&made, frame, &rows, self.center);
                for (id, p) in placed {
                    self.placements.insert(id, p);
                    self.placed_for.remove(&id);
                }
                // The PC's own displays too, by the same center: one snapshot with the
                // monitors. One shown only now (its stream not started) takes its place
                // in the group once it does, where one of the group streams; where none
                // does, each keeps the profile's place until its stream starts.
                let standing = self.displays_standing(pc, &shown, frame, self.center);
                let streams = |id: &DisplayKey| self.streams.contains_key(id);
                let any_streams = standing.iter().any(|(id, _)| streams(id));
                let waiting: Vec<DisplayKey> = self.physical_waiting().collect();
                for (id, p) in standing {
                    if !any_streams || self.streams.contains_key(&id) {
                        self.placements.insert(id, p);
                    }
                }
                if any_streams {
                    for id in waiting {
                        self.placements.remove(&id);
                    }
                }
                self.pc_clear_due = true;
                self.pc_base.clear();
                self.pc_by_hand = false;
                self.radius = radius;
                // The profile's arrangement is seen as it was, whatever the preset.
                if let Some(f) = frame {
                    self.tilt = f.tilt;
                }
                self.sized = self.sized_from_places();
                self.switch = None;
                self.rows_from(rows);
                self.save_layout();
                self.place_missing(s, gaze, now);
            }
            Made::Wait => self.profile_streams(s, now),
        }
    }

    /// The request of the profile being switched to went without an answer: it is not
    /// switched to.
    pub fn switch_given_up(&mut self, pc: PcId, req: ReqId) {
        if self.switching_with(pc, req) {
            self.switch = None;
        }
    }

    /// A profile whose monitors the PC made, laid out by its preset once they stand
    /// (see `profile_streams`), also when no stream comes.
    pub fn switch_due(&mut self, s: &Settings, now: Instant) {
        if self.switch.as_ref().is_some_and(|s| s.ids.is_some()) {
            self.profile_streams(s, now);
        }
    }

    /// A profile laid out by its preset, once every monitor it made streams (or could
    /// not start: it keeps its place in the list), or once it waited long enough
    /// (`pending::PROFILE_STANDS_WITHIN`), with what streams then.
    fn profile_streams(&mut self, s: &Settings, now: Instant) {
        let settled = |k: DisplayKey| {
            self.streams.contains_key(&k)
                || (self.has_list(k.pc) && self.listed.get(&k).is_none_or(|l| l.failed))
        };
        let stands = self
            .switch
            .as_ref()
            .is_some_and(|sw| sw.stands(now, settled));
        if stands {
            self.switch = None;
            self.rows_from(Vec::new());
            self.arrange_all(s, now);
        }
    }

    // ---- A monitor being added ----

    /// Monitor `size` was asked for with request `req` (none: not asked): shown at once
    /// as a placeholder where it will appear, near where the head looks (`gaze`), and
    /// the monitor takes that place once its picture comes (not in cinema, where new
    /// monitors are not placed). One that goes into the main row, whose monitors make
    /// room for it only then, waits where it covers none of them.
    pub fn adding_started(
        &mut self,
        s: &Settings,
        req: Option<ReqId>,
        size: (u32, u32),
        gaze: Vec3,
        now: Instant,
    ) {
        self.adding = req.filter(|_| !self.cinema).and_then(|req| {
            let (place, into_row) = self.waiting_place(s, size, gaze);
            Some(Adding {
                req,
                pc: self.pc()?,
                place,
                size,
                id: None,
                into_row,
                since: now,
                gaze,
            })
        });
    }

    /// PC `pc` made the monitor of its request `req`: display `id`.
    pub fn adding_made(&mut self, pc: PcId, req: ReqId, id: Option<DisplayKey>) {
        if let Some(a) = &mut self.adding
            && a.pc == pc
            && a.req == req
        {
            a.id = id;
        }
    }

    /// The placeholder of a monitor being added goes once its picture is there, it
    /// failed, the connection ended, its request is not waited for (`waits`), or it
    /// waited too long.
    pub fn adding_due(&mut self, now: Instant, waits: bool) {
        let Some(a) = &self.adding else {
            return;
        };
        let failed = a
            .id
            .is_some_and(|k| self.has_list(k.pc) && self.listed.get(&k).is_none_or(|l| l.failed));
        let shown = a.id.is_some_and(|id| self.streams.contains_key(&id));
        let asked = waits || a.id.is_some();
        if shown
            || failed
            || !asked
            || !self.pcs.get(&a.pc).is_some_and(|v| v.connected)
            || now.saturating_duration_since(a.since) >= PLACEHOLDER_FOR
        {
            self.adding = None;
        }
    }

    // ---- Moving it all ----

    /// Follow mode: once the head has turned (or moved) well away from where the
    /// monitors face, the whole arrangement glides after it until it is in front again.
    /// Small head movements leave it still, so reading is not disturbed.
    pub fn follow_head(&mut self, s: &Settings, dt: f32, (head, forward): (Vec3, Vec3)) {
        const START_TURN: f32 = 0.35; // about 20°
        const START_MOVE: f32 = 0.25; // metres
        if !s.follow || self.placements.is_empty() || self.holding() {
            self.following = false;
            return;
        }
        let flat = Vec3::new(forward.x, 0.0, forward.z).normalize_or(-Vec3::Z);
        let yaw = m::atan2(-flat.x, -flat.z);
        let (pos, center_yaw) = self.center;
        let mut turn = yaw - center_yaw;
        turn =
            (turn + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
        let shift = Vec3::new(head.x - pos.x, 0.0, head.z - pos.z);
        if self.follow_hold {
            if turn.abs() < START_TURN && shift.length() < START_MOVE {
                self.follow_hold = false;
            }
            return;
        }
        if !self.following && (turn.abs() > START_TURN || shift.length() > START_MOVE) {
            self.following = true;
        }
        if !self.following {
            return;
        }
        // Ease towards the head: about a third of a second to catch up.
        let k = (dt * 3.0).min(1.0);
        let step_turn = turn * k;
        let step_shift = shift * k;
        let new_pos = pos + step_shift;
        for p in self.placements.values_mut() {
            // Its rotation unit after every step (see `layout::carried`): thousands of
            // steps of following must not leave one that the last bits of a float have
            // made other than a turn, nor a seam "Line up" closed no longer seen closed.
            *p = layout::carried(p, (pos, 0.0), (new_pos, step_turn));
        }
        self.center = (new_pos, center_yaw + step_turn);
        if turn.abs() < 0.02 && shift.length() < 0.02 {
            self.following = false;
            self.save_layout();
        }
    }

    /// Follow mode was switched (`s` says how): it starts without waiting, and the
    /// arrangement where following left it is kept.
    pub fn follow_chosen(&mut self, s: &Settings) {
        self.follow_hold = false;
        if !s.follow {
            self.save_layout();
        }
    }

    /// Turns the whole arrangement around the user so the primary monitor is straight
    /// ahead, keeping how the monitors stand to each other. In cinema, or with nothing
    /// placed, lays it all out in front.
    pub fn recenter(&mut self, s: &Settings, (head, forward): (Vec3, Vec3), now: Instant) {
        let flat = Vec3::new(forward.x, 0.0, forward.z).normalize_or(-Vec3::Z);
        let yaw = m::atan2(-flat.x, -flat.z);
        if self.cinema || self.placements.is_empty() {
            self.center = (head, yaw);
            self.arrange_all(s, now);
            return;
        }
        let (old_pos, _) = self.center;
        // Straight ahead goes the primary monitor (else the middle of the monitors).
        let ids: Vec<DisplayKey> = self.lineup.iter().map(|m| m.0).collect();
        let ahead =
            layout::ahead(&self.placements, &ids, self.primary(), old_pos).unwrap_or(self.center.1);
        for p in self.placements.values_mut() {
            *p = layout::carried(p, (old_pos, ahead), (head, yaw));
        }
        self.center = (head, yaw);
        self.save_layout();
        self.send_layout(now);
    }

    /// "Reset": the monitors as the chosen layout makes them, in front of the user
    /// where they look now (`head`, `forward`), at their standard size, and the
    /// layout's tilt; cinema makes its view anew. Window panels, another PC's
    /// displays and what the hands held stay out of it (what they held is let go).
    pub fn reset_arrangement(&mut self, s: &Settings, (head, forward): (Vec3, Vec3), now: Instant) {
        let flat = Vec3::new(forward.x, 0.0, forward.z).normalize_or(-Vec3::Z);
        self.center = (head, m::atan2(-flat.x, -flat.z));
        self.preset_chosen(s, now);
    }

    /// The A button: lines up what the user arranged by hand, row by row (see
    /// `layout::line_up`), instead of replacing it with the preset: every row keeps its
    /// place and the way it stands, tilted back or overhead too; but a monitor out of
    /// view is brought into view (see [`Self::bring_into_view`] and
    /// [`Self::further_into_view`]). Cinema rebuilds its own view. What the hands held
    /// is let go.
    pub fn tidy_up(&mut self, s: &Settings, now: Instant) {
        if self.cinema || self.placements.is_empty() {
            self.arrange_all(s, now);
            return;
        }
        let lined = self.line_up_rows(s);
        let glued = if self.bring_into_view(s) {
            self.line_up_rows(s)
        } else {
            lined
        };
        self.further_into_view(s, &glued);
        self.pc_clear_due = true;
        self.pc_base.clear();
        self.pc_by_hand = false;
        self.rearranged = true;
        self.drop_holds();
        self.save_layout();
        self.send_layout(now);
    }

    /// Every monitor alone in a row whose middle is out of view (right over the head,
    /// say) placed again as a new one would be, near where it was around the user: by
    /// another row, or into the main row with its neighbours making room (see
    /// `layout::place_in_view`). The PC's own displays stay with their group. Whether
    /// any moved.
    fn bring_into_view(&mut self, s: &Settings) -> bool {
        let group: Vec<DisplayKey> = self.physical().iter().map(|p| p.0).collect();
        let monitors: Vec<(DisplayKey, u32, u32)> = self
            .sizes
            .iter()
            .filter(|m| !group.contains(&m.0))
            .copied()
            .collect();
        let at = (self.center, self.tilt);
        let out = layout::alone_out_of_view(&self.placements, &monitors, at, self.sent_rows());
        let mut moved = false;
        for id in out {
            let (Some(was), Some(&(_, w, h))) = (
                self.placements.remove(&id),
                monitors.iter().find(|m| m.0 == id),
            ) else {
                continue;
            };
            let gaze = layout::level_towards(&was, at);
            let (p, push) = self.place_in_view(s, (w, h), gaze, true);
            // Only for a place in view: else it stays where the person left it.
            if !push && !layout::in_view(&p, at) {
                self.placements.insert(id, was);
                continue;
            }
            info!("monitor {id} out of view, placed again");
            self.placements.insert(id, p);
            if push {
                self.make_room_for(s, id);
            }
            moved = true;
        }
        moved
    }

    /// A monitor still out of view (rows of ordinary monitors stacked high, say): the
    /// whole arrangement further away, as a preset takes it (see
    /// `prostir_layout::circle`), each monitor where it was around the user and so seen
    /// nearer eye level (see `layout::further`), and lined up again, the rows glued as
    /// it stood kept glued (their seams, opened in the room by the carry, close again);
    /// the PC's own displays carried as one piece, window panels left where they are.
    /// At the least radius at which everything carried is in view (found by halving:
    /// carrying is cheap) and 2 cm more, for rows lining up pushes apart, lined up
    /// once: there if every monitor is in view, nothing goes through anything, none is
    /// seen behind another where it was not (but for a seam kept closed) and no seam
    /// seen closed before (to within a few pixels) is open; no further than
    /// `layout::VIEW_RADIUS`. Else everything stays as it was. `glued`: the pairs
    /// lining up kept glued as it stands now (see [`Self::line_up_rows`]), kept glued
    /// too.
    fn further_into_view(&mut self, s: &Settings, glued: &[(DisplayKey, DisplayKey)]) {
        /// Past the least radius in view as carried, how much further it is lined up
        /// again (lined up, rows pushed apart may come a little out of view again);
        /// once, as a lining up costs some milliseconds on the headset.
        const MORE: f32 = 0.02;
        /// How much a seam closed as seen may open, as seen (radians: half a millimetre
        /// a metre away).
        const OPEN: f32 = 5e-4;
        /// A seam seen closed to within this is kept closed (radians: about three pixels
        /// a metre away).
        const MEETING: f32 = 1.5e-3;
        let group = self.placed_group();
        let at = (self.center, self.tilt);
        let laid: Vec<(DisplayKey, u32, u32)> = self
            .sizes
            .iter()
            .filter(|m| self.placements.contains_key(&m.0))
            .copied()
            .collect();
        let unseen = |placements: &BTreeMap<DisplayKey, Placement>| {
            laid.iter().filter(|m| !group.contains(&m.0)).any(|m| {
                placements
                    .get(&m.0)
                    .is_some_and(|p| !layout::in_view(p, at))
            })
        };
        if !unseen(&self.placements) || self.radius <= 0.0 || self.radius >= layout::VIEW_RADIUS {
            return;
        }
        let frame = layout::frame(self.center, self.tilt);
        let wall = s.preset == Preset::Wall;
        let (was, was_radius) = (self.placements.clone(), self.radius);
        let lead = group.first().and_then(|id| was.get(id)).copied();
        // Every monitor of `was` carried as if its circle were `radius` (see above).
        let carry = |radius: f32, to: &mut BTreeMap<DisplayKey, Placement>| {
            let k = radius / was_radius;
            let lead_by = lead.map_or(Vec3::ZERO, |p| {
                layout::further(p, &frame, k, wall).position - p.position
            });
            for m in &laid {
                let (Some(from), Some(to)) = (was.get(&m.0), to.get_mut(&m.0)) else {
                    continue;
                };
                *to = if group.contains(&m.0) {
                    Placement {
                        position: from.position + lead_by,
                        ..*from
                    }
                } else {
                    layout::further(*from, &frame, k, wall)
                };
            }
        };
        // The least radius in view as carried, halved down to 5 mm: carried
        // further, every monitor is seen nearer eye level.
        let mut next = was.clone();
        carry(layout::VIEW_RADIUS, &mut next);
        if unseen(&next) {
            return;
        }
        let (mut lo, mut hi) = (was_radius, layout::VIEW_RADIUS);
        while hi - lo > 0.005 {
            let mid = (lo + hi) / 2.0;
            carry(mid, &mut next);
            if unseen(&next) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        // The seams to keep closed: those lining up keeps glued, and every other one
        // seen closed as it stands (a monitor over another that lining up does not take
        // for glued, a row resting on a row of other widths).
        let mut pairs = layout::meeting_pairs(&was, &laid, at, MEETING);
        for g in glued {
            if !pairs.contains(g) {
                pairs.push(*g);
            }
        }
        let gaps_was = layout::seam_gaps(&was, &laid, at, &pairs);
        let radius = (hi + MORE).min(layout::VIEW_RADIUS);
        carry(radius, &mut self.placements);
        self.line_up_keeping(s, &pairs);
        let gaps = layout::seam_gaps(&self.placements, &laid, at, &pairs);
        // Open, or no longer one over the other.
        let opened = gaps
            .iter()
            .zip(&gaps_was)
            .any(|(now, was)| match (now, was) {
                (Some(now), Some(was)) => now - was > OPEN,
                (None, Some(_)) => true,
                _ => false,
            });
        // Seen over or behind another where it was not, but for a seam kept closed (a
        // row glued over a row may overlap it a little, as "Line up" leaves it).
        let hidden_was = layout::hidden_pairs(&was, &laid, self.center.0, HIDDEN);
        let hides = layout::hidden_pairs(&self.placements, &laid, self.center.0, HIDDEN)
            .into_iter()
            .any(|(a, b)| {
                !hidden_was.contains(&(a, b))
                    && !pairs.contains(&(a, b))
                    && !pairs.contains(&(b, a))
            });
        if !opened
            && !hides
            && !unseen(&self.placements)
            && !layout::cut_any(&self.placements, &laid, self.curve_radius(s))
        {
            info!("out of view: the arrangement taken {radius:.2} m away");
            self.radius = radius;
            return;
        }
        self.placements = was;
    }

    /// The pairs of monitors "Line up" keeps glued as they stand (see
    /// `layout::glued_pairs`), with what it lines up (see [`Self::line_up_rows`]).
    #[cfg(test)]
    fn glued_now(&self) -> Vec<(DisplayKey, DisplayKey)> {
        let (lid, sizes) = self.lined_up_ones();
        layout::glued_pairs(
            &self.placements,
            &sizes,
            (self.center, self.tilt),
            self.primary(),
            self.sent_rows(),
            lid,
        )
    }

    /// What "Line up" lines up: the first display of the PC itself that shows, as a
    /// laptop's screen (see [`Self::line_up_rows`]), and the sizes of it and the
    /// monitors.
    fn lined_up_ones(&self) -> (Option<DisplayKey>, Vec<(DisplayKey, u32, u32)>) {
        let lid = self
            .physical()
            .iter()
            .map(|p| p.0)
            .find(|id| self.streams.contains_key(id) && self.placements.contains_key(id));
        let sizes = self
            .sizes
            .iter()
            .filter(|m| Some(m.0) == lid || !self.physical().iter().any(|p| p.0 == m.0))
            .copied()
            .collect();
        (lid, sizes)
    }

    /// Every row of the desk arrangement lined up (see `layout::line_up`), the PC's own
    /// displays with the first of them.
    fn line_up_rows(&mut self, s: &Settings) -> Vec<(DisplayKey, DisplayKey)> {
        self.line_up_keeping(s, &[])
    }

    /// [`Self::line_up_rows`], each of `glued` kept glued as well (see
    /// `layout::line_up_keeping`). The pairs it kept glued.
    fn line_up_keeping(
        &mut self,
        s: &Settings,
        glued: &[(DisplayKey, DisplayKey)],
    ) -> Vec<(DisplayKey, DisplayKey)> {
        let mut kept = Vec::new();
        let curve = self.curve_radius(s);
        // The first display of the PC itself that shows is lined up as a laptop's
        // screen; the others go with it, standing to it as they stood (they are not
        // lined up, and so cover no monitor the first one does not).
        let (lid, sizes) = self.lined_up_ones();
        let others: Vec<DisplayKey> = self
            .physical()
            .iter()
            .map(|p| p.0)
            .filter(|id| Some(*id) != lid)
            .collect();
        let lid_was = lid.and_then(|id| self.placements.get(&id).copied());
        let lined = layout::line_up_keeping(
            &self.placements,
            &sizes,
            self.center,
            self.tilt,
            self.primary(),
            self.sent_rows(),
            lid,
            glued,
            Some(&mut kept),
            curve,
        );
        // Window panels (and anything not laid out) stay as they are.
        self.placements.extend(lined);
        if let (Some(from), Some(to)) = (lid_was, lid.and_then(|id| self.placements.get(&id))) {
            let to = *to;
            for id in &others {
                if let Some(p) = self.placements.get_mut(id) {
                    *p = layout::kept_to(*p, from, to);
                }
            }
        }
        // Where one of them then goes through a monitor lined up next to it (a wide one
        // beside the group), the whole group goes down out of its way, as one piece.
        let group: Vec<DisplayKey> = lid.into_iter().chain(others).collect();
        let rest: Vec<(DisplayKey, u32, u32)> = self
            .sizes
            .iter()
            .filter(|m| !group.contains(&m.0))
            .copied()
            .collect();
        let rest = self.placed_heights(&rest);
        let frame = layout::frame(self.center, self.tilt);
        let down = group
            .iter()
            .filter_map(|id| {
                let p = *self.placements.get(id)?;
                let h = self.height_at(*id, &p)?;
                Some(layout::clear_along_up(p, h, (&rest, curve), &frame, -1.0))
            })
            .fold(0.0f32, f32::max);
        if down > 0.0 {
            for id in &group {
                if let Some(p) = self.placements.get_mut(id) {
                    *p = layout::lifted(*p, &frame, -down);
                }
            }
        }
        kept
    }

    /// Swaps the places of monitor `id` and its neighbour `delta` along in the order.
    /// Each takes the other's place at the size of its own pixels, the two edge to edge
    /// where the pair stood (the one going left from the left edge of the pair, the
    /// other from its right edge); neighbours either reaches into are pushed clear along
    /// the row (see `layout::make_room`), the others stay.
    pub fn swap(&mut self, s: &Settings, id: DisplayKey, delta: i32) {
        let Some(i) = self.lineup.iter().position(|m| m.0 == id) else {
            return;
        };
        let j = (i as i32 + delta).clamp(0, self.lineup.len() as i32 - 1) as usize;
        let (Some(&(_, aw, ah)), Some(&(other, bw, bh))) = (self.lineup.get(i), self.lineup.get(j))
        else {
            return;
        };
        if let (Some(a), Some(b)) = (
            self.placements.get(&id).copied(),
            self.placements.get(&other).copied(),
        ) {
            let (sa, sb) = ((aw, ah), (bw, bh));
            let frame = layout::frame(self.center, self.tilt);
            let wall = s.preset == Preset::Wall;
            // Into `b`'s place goes `id`, into `a`'s the other, each from the pair's
            // outer edge on its side.
            let side = if layout::left_of(&a, &b, &frame) {
                1.0
            } else {
                -1.0
            };
            let to_b = layout::edge_to(layout::refit(b, sb, sa), &b, side, &frame, wall);
            let to_a = layout::edge_to(layout::refit(a, sa, sb), &a, -side, &frame, wall);
            self.placements.insert(id, to_b);
            self.placements.insert(other, to_a);
            self.rearranged = true;
            let (group, curve) = (self.placed_group(), self.curve_radius(s));
            for moved in [other, id] {
                layout::make_room(
                    &mut self.placements,
                    &self.sizes,
                    (self.center, self.tilt),
                    wall,
                    &group,
                    moved,
                    curve,
                );
            }
            self.pc_clear_due = true;
            self.save_layout();
        }
    }

    // ---- Hands ----

    /// Whether the whole arrangement goes along with monitor `id` in a hand, as one
    /// piece ("All together": monitors and the laptop screen, not window panels).
    fn carries_all(&self, s: &Settings, id: DisplayKey) -> bool {
        s.drag == Drag::All && !self.cinema && !self.is_window(id) && self.streams.contains_key(&id)
    }

    /// `after`, where monitor `id` goes from `before` in a hand, at a size what goes
    /// along with it can keep up with (see [`one_scale`]). With "All together" nothing
    /// else is put apart in the frame (see [`World::makes_room`]), so the pairs a frame
    /// may look at closely are all for this; with a group, which the others then make
    /// room for, one step's, owed by the steps that follow (see [`layout::Apart::owe`]):
    /// a frame looks at no more than its steps may. The caller clears what is owed once
    /// they are done. A group of thirty or so nearly all near each other runs out of
    /// pairs before it knows a size clear, and does not get larger or smaller as one.
    fn kept_one_piece(
        &mut self,
        s: &Settings,
        id: DisplayKey,
        before: &Placement,
        after: Placement,
    ) -> Placement {
        let (p, spent) = if self.carries_all(s, id) {
            let along = |other| other != id && !window(&self.listed, other);
            let p = one_scale(&self.placements, along, before, after);
            self.unbent(s, id, (before, p), along, 4 * STEP_WORK)
        } else {
            let Some(slot) = self.slot_of(id) else {
                return after;
            };
            let group = &self.groups[slot];
            let p = one_scale(&self.placements, |k| group.contains(&k), before, after);
            let (p, spent) = self.unbent(s, id, (before, p), |k| group.contains(&k), STEP_WORK);
            self.apart.owe(spent);
            (p, spent)
        };
        self.apart.counted(spent);
        p
    }

    /// `after`, where monitor `id` goes from `before` with what goes `along` with it, one
    /// piece, at a size where none of them cuts into another as drawn that did not as
    /// they stand: everything grows or shrinks with it, but the cylinder curved ones are
    /// drawn on does not, so their bows may come to cut. Asked for a size where they
    /// would, as near it as they do not (to a millimetre of its width). And how many
    /// pairs it looked at closely: no more than `allowed`. Where that is not enough to
    /// know, it stops as large (or small) as it knows to be clear, as it stands where
    /// it knows nothing: never through a cut.
    fn unbent(
        &self,
        s: &Settings,
        id: DisplayKey,
        (before, after): (&Placement, Placement),
        along: impl Fn(DisplayKey) -> bool,
        allowed: usize,
    ) -> (Placement, usize) {
        /// Pairs whose balls may come this near are looked at closely too: two faces
        /// folded edge to edge may be a centimetre apart (`space::cut`).
        const BEYOND: f32 = 0.02;
        let curve = self.curve_radius(s);
        if curve.is_none() || after.width == before.width {
            return (after, 0);
        }
        let piece: Vec<(DisplayKey, Placement, f32)> = self
            .sizes
            .iter()
            .filter(|m| m.0 == id || along(m.0))
            .filter_map(|&(k, w, h)| {
                Some((k, *self.placements.get(&k)?, h as f32 / w.max(1) as f32))
            })
            .collect();
        // Each of them with it `width` wide.
        let faces = |width: f32| -> Vec<Face> {
            let to = Placement { width, ..after };
            let scale = width / before.width.max(1e-3);
            piece
                .iter()
                .map(|&(k, p, aspect)| {
                    let p = if k == id {
                        to
                    } else {
                        moved_along(&p, before, &to, scale)
                    };
                    self.face(s, k, &p, p.width * aspect)
                })
                .collect()
        };
        // Only pairs that may come near enough to cut at some size between the two are
        // looked at closely. At `t` times the size, the middles of their chords are `t`
        // times as far apart and their chords `t` times as large, their bows no deeper
        // than at the larger size: the balls round them (see `Face::ball`) stay apart
        // where `small * (apart - reach) > bows`.
        let (now, large) = (faces(before.width), faces(before.width.max(after.width)));
        let small = before.width.min(after.width) / before.width.max(1e-3);
        let reach = |f: &Face| Vec2::new(f.at.width, f.height).length() / 2.0;
        let mut near = Vec::new();
        for i in 0..now.len() {
            for j in i + 1..now.len() {
                let apart = now[i].at.position.distance(now[j].at.position);
                let bows = large[i].sagitta() + large[j].sagitta() + BEYOND;
                if small * (apart - reach(&now[i]) - reach(&now[j])) <= bows {
                    near.push((i, j));
                }
            }
        }
        let spent = std::cell::Cell::new(0);
        // The pairs that cut with it `width` wide, each but those of `known` (with how
        // deep they may) at all, or the first of them; `None` where the pairs allowed
        // ran out before that was known.
        let cutting = |width: f32, known: &[KnownCut], every: bool| {
            let faces = faces(width);
            let mut out = Vec::new();
            for &(i, j) in &near {
                if spent.get() >= allowed {
                    return None;
                }
                spent.set(spent.get() + 1);
                // As deep as at first, scaled as the piece is, and half the slack.
                let may = known.iter().find(|k| k.0 == (i, j)).map_or(0.0, |k| {
                    let (depth, first) = k.1;
                    depth * width / first.max(1e-3) + space::CUT_SLACK / 2.0
                });
                let (a, b) = (faces[i].grown(-may), faces[j].grown(-may));
                if space::cut(&a, &b) {
                    out.push(((i, j), (0.0, width)));
                    if !every {
                        break;
                    }
                }
            }
            Some(out)
        };
        // Rigidly moved, as large as it stands, it cuts as it does now: those that cut
        // may go on so, no deeper than when first looked at in this hold (as a resize
        // lets them, see `layout::Apart`; else each frame a little deeper).
        let Some(mut was) = cutting(before.width, &[], true) else {
            return (
                Placement {
                    width: before.width,
                    ..after
                },
                spent.get(),
            );
        };
        let mut first = self.unbent_first.borrow_mut();
        for ((i, j), may) in &mut was {
            let (a, b) = (piece[*i].0, piece[*j].0);
            let key = if a < b { (a, b) } else { (b, a) };
            *may = match first.get(&key) {
                Some(&first) => first,
                None => {
                    // A depth is found by halving: about fourteen looks at the pair.
                    if spent.get() + 14 > allowed {
                        let width = before.width;
                        return (Placement { width, ..after }, spent.get());
                    }
                    spent.set(spent.get() + 14);
                    let at = (space::cut_depth(&now[*i], &now[*j]), before.width);
                    first.insert(key, at);
                    at
                }
            };
        }
        drop(first);
        let fine = |width: f32| cutting(width, &was, false).is_some_and(|c| c.is_empty());
        if fine(after.width) {
            return (after, spent.get());
        }
        let (mut ok, mut no) = (before.width, after.width);
        while (no - ok).abs() > 1e-3 && spent.get() < allowed {
            let mid = (ok + no) / 2.0;
            if fine(mid) {
                ok = mid;
            } else {
                no = mid;
            }
        }
        (Placement { width: ok, ..after }, spent.get())
    }

    /// "Move all together": monitor `id` went from `before` to `after` in the user's
    /// hand, and the rest of the arrangement (monitors and the laptop screen, not
    /// window panels) goes along as one piece: moved, turned and scaled with it.
    fn carry_all(&mut self, s: &Settings, id: DisplayKey, before: &Placement, after: &Placement) {
        if !self.carries_all(s, id) {
            return;
        }
        let listed = &self.listed;
        carry_along(
            &mut self.placements,
            |other| other != id && !window(listed, other),
            before,
            after,
        );
    }

    /// The hands hold nothing now, and carry no group.
    fn drop_holds(&mut self) {
        self.apart.end();
        (self.full, self.wanted) = (None, None);
        self.held = [None, None];
        self.taken = [None, None];
        self.unbent_first.get_mut().clear();
        self.sized_at = [None, None];
        (self.carrying, self.carried_for) = ([false; 2], [0.0; 2]);
        self.paused = [false, false];
        for group in &mut self.groups {
            group.clear();
        }
    }

    /// The hand (0 or 1) that holds monitor `id`.
    fn slot_of(&self, id: DisplayKey) -> Option<usize> {
        self.held
            .iter()
            .position(|h| *h == Some(Thing::Display(id)))
    }

    /// The group carried with monitor `id`, its anchor, goes along as it went from
    /// `before` to `after` in a hand: moved, turned and scaled with it, one piece.
    fn carry_group(&mut self, id: DisplayKey, before: &Placement, after: &Placement) {
        let Some(slot) = self.slot_of(id) else {
            return;
        };
        let group = &self.groups[slot];
        carry_along(
            &mut self.placements,
            |other| group.contains(&other),
            before,
            after,
        );
    }

    /// Whether the group carried with monitor `id` stays within the bounds (see
    /// `layout::limit`) as it goes from `before` to `after`, seen from `head` (one that
    /// stood outside them goes no further out), and is seen as it was (none of it hides
    /// more of another, see `layout::seen_as_before`).
    fn group_within(
        &self,
        s: &Settings,
        id: DisplayKey,
        before: &Placement,
        after: &Placement,
        head: Vec3,
    ) -> bool {
        let Some(slot) = self.slot_of(id) else {
            return true;
        };
        let scale = after.width / before.width.max(1e-3);
        let group = &self.groups[slot];
        // Where the group stood when taken (it is one piece with the anchor): how it is
        // seen and what it may hide is as there, not a little more each frame.
        let taken = self.taken[slot].map_or(*before, |t| t.0);
        let back = taken.width / before.width.max(1e-3);
        let member = |i: usize, moved: bool| {
            let (k, at) = match i.checked_sub(1) {
                None => (id, *before),
                Some(j) => {
                    let k = group[j];
                    (k, self.placements.get(&k).copied().unwrap_or(*before))
                }
            };
            let p = match (moved, i) {
                (false, _) => moved_along(&at, before, &taken, back),
                (true, 0) => *after,
                (true, _) => moved_along(&at, before, after, scale),
            };
            (p, p.width * self.aspect_of(k))
        };
        let seen = layout::seen_as_before(
            group.len() + 1,
            |i| member(i, false),
            |i| member(i, true),
            head,
        );
        // Of the group or held: those go along or are the hand's.
        let along = |k: DisplayKey| k == id || group.contains(&k) || self.slot_of(k).is_some();
        let own = self.physical();
        seen && group.iter().all(|f| {
            let Some(was) = self.placements.get(f) else {
                return true;
            };
            let aspect = self.aspect_of(*f);
            let bounds = self.bounds.loosened_for(was, aspect, head);
            let p = moved_along(was, before, after, scale);
            let at_first = moved_along(was, before, &taken, back);
            // The PC's own displays go along as one piece however far away or wide they
            // look, as the hand could take the row back: one of them far out of reach
            // does not keep the row where it is. Not too near, nor too low, nor into
            // another or over one all the same.
            let bounds = if own.iter().any(|o| o.0 == *f) {
                layout::Bounds {
                    far_m: f32::INFINITY,
                    angle: std::f32::consts::PI,
                    ..bounds
                }
            } else {
                bounds
            };
            layout::within(&p, aspect, head, self.floor, &bounds)
                && !self.worse_for(s, *f, (&at_first, &p), aspect, head, along)
        })
    }

    /// Whether monitor `id`, carried from `was` to `p` (`aspect`), goes into a monitor
    /// not `along` it did not go into, or hides one or is hidden by one, seen from
    /// `eye`, more than it did (or than [`GROUP_SLIVER`]). Takes no memory.
    fn worse_for(
        &self,
        s: &Settings,
        id: DisplayKey,
        (was, p): (&Placement, &Placement),
        aspect: f32,
        eye: Vec3,
        along: impl Fn(DisplayKey) -> bool,
    ) -> bool {
        use prostir_layout::space::hidden_by;
        let (h0, h) = (was.width * aspect, p.width * aspect);
        self.sizes.iter().any(|&(other, w, oh)| {
            let Some(q) = self
                .placements
                .get(&other)
                .filter(|_| other != id && !along(other))
            else {
                return false;
            };
            let qh = q.width * oh as f32 / w.max(1) as f32;
            let more = |now: f64, then: f64| now > then.max(GROUP_SLIVER) + 1e-4;
            let cut = |a: &Placement, ah: f32| {
                space::cut(&self.face(s, id, a, ah), &self.face(s, other, q, qh))
            };
            (cut(p, h) && !cut(was, h0))
                || more(hidden_by(p, h, q, qh, eye), hidden_by(was, h0, q, qh, eye))
                || more(hidden_by(q, qh, p, h, eye), hidden_by(q, qh, was, h0, eye))
        })
    }

    /// The monitor of `group` that carries it (its anchor): the main display of the
    /// PC where it is one of them, else the one nearest the middle of the arrangement as
    /// the eye sees it.
    fn anchor_of(&self, group: &[DisplayKey]) -> Option<DisplayKey> {
        if let Some(primary) = self.primary().filter(|p| group.contains(p)) {
            return Some(primary);
        }
        let frame = layout::frame(self.center, 0.0);
        group
            .iter()
            .filter_map(|id| {
                let p = self.placements.get(id)?;
                let local = frame.to_local(p.position);
                Some((local.angle_between(Vec3::NEG_Z), *id))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
            .map(|(_, id)| id)
    }

    /// Hand `slot` takes monitor `id`. With "Row" the rest of the group glued to it goes
    /// along when it is the group's anchor (see [`World::anchor_of`]); another monitor
    /// of a group goes alone, and what the other hand carries is not of its group. With
    /// "One monitor" it is always alone: the group it is glued to is only worked out for
    /// what the magnet must not do to it (resize it to the size of a neighbour it came
    /// out of the row of), and none of it moves. Groups only with the magnet on, without
    /// "All together", not in cinema.
    fn take_group(&mut self, s: &Settings, id: DisplayKey, slot: usize) {
        let mut group = std::mem::take(&mut self.groups[slot]);
        group.clear();
        let mut same = std::mem::take(&mut self.same_size[slot]);
        same.clear();
        if s.magnet
            && s.drag != Drag::All
            && !self.cinema
            && !self.is_window(id)
            && self.streams(id)
        {
            layout::glued_group(
                &self.placements,
                &self.sizes,
                self.center.0,
                id,
                &mut self.stick,
                &mut group,
            );
            // Glued to it already: the magnet gives it none of their sizes.
            same.extend(group.iter().filter(|f| **f != id));
            let other = 1 - slot;
            let held = self.held[other].and_then(Thing::display);
            group.retain(|f| {
                Some(*f) != held
                    && !self.groups[other].contains(f)
                    && !window(&self.listed, *f)
                    && self.streams.contains_key(f)
            });
            if s.drag == Drag::Row && self.anchor_of(&group) == Some(id) {
                group.retain(|f| *f != id);
                // The PC's own displays go as one piece: one of them glued to the row
                // takes the others along, glued to it or not, and those whose picture
                // is away for now too (they come back where they stand).
                let own = self.physical();
                if group.iter().any(|f| own.iter().any(|p| p.0 == *f)) {
                    for &(p, _) in own {
                        if p != id
                            && !group.contains(&p)
                            && Some(p) != held
                            && !self.groups[other].contains(&p)
                        {
                            group.push(p);
                        }
                    }
                }
            } else {
                group.clear();
            }
        }
        // Nor the sizes of the PC's own displays, which are as the PC makes them.
        let listed = &self.listed;
        same.extend(
            listed
                .iter()
                .filter(|(_, l)| l.kind == Kind::Physical)
                .map(|(k, _)| *k),
        );
        self.groups[slot] = group;
        self.same_size[slot] = same;
    }

    /// Whether the magnet may give monitor `id`, held by hand `slot`, its neighbour's
    /// size: the hand moved it (a centimetre or more) and did not resize it, and it is
    /// a monitor (not one of the PC's own displays).
    fn may_resize(&self, id: DisplayKey, slot: Option<usize>) -> bool {
        let Some((taken, resized)) = slot.and_then(|i| self.taken[i]) else {
            return false;
        };
        !resized
            && self
                .listed
                .get(&id)
                .is_some_and(|l| l.kind == Kind::Monitor)
            && self
                .placements
                .get(&id)
                .is_some_and(|p| p.position.distance(taken.position) >= 0.01)
    }

    /// What moves with the hands now: the held monitors and the groups they carry, and
    /// with "move all together" every monitor that goes along (drawn where it is, not
    /// catching up, or the arrangement would tear apart while it moves).
    fn moving_now(&mut self, s: &Settings) {
        self.moving.clear();
        self.moving
            .extend(self.held.iter().flatten().filter_map(|t| t.display()));
        // A group goes with the hand that holds its anchor (none left over from a
        // hold that ended otherwise).
        let (held, groups) = (&self.held, &self.groups);
        self.moving.extend(
            groups
                .iter()
                .zip(held)
                .filter(|(_, h)| h.is_some_and(|t| t.display().is_some()))
                .flat_map(|(g, _)| g.iter().copied()),
        );
        // What makes room for a monitor being resized, or it would be drawn into them.
        if self.in_resize() {
            self.moving.extend(self.apart.moved());
        }
        let carrying = s.drag == Drag::All
            && !self.cinema
            && self
                .moving
                .iter()
                .chain(self.resizing.iter())
                .any(|id| self.streams.contains_key(id) && !window(&self.listed, *id));
        if carrying {
            let listed = &self.listed;
            self.moving
                .extend(self.placements.keys().filter(|id| !window(listed, **id)));
        }
    }

    /// The magnet: where monitor `id`, let go now, would stick, with the group it
    /// carries (on a wall in its plane; not for window panels). Takes no memory once
    /// the magnet's is large enough.
    pub fn stick_of(&mut self, s: &Settings, id: DisplayKey) -> Option<layout::Stick<DisplayKey>> {
        let slot = self.slot_of(id);
        self.stick_with(s, id, slot)
    }

    /// [`World::stick_of`] for monitor `id` in hand `slot`: the group it carries goes
    /// along, and it takes its neighbour's size only where [`World::may_resize`] says,
    /// from none it was glued to when taken nor from the PC's own displays.
    fn stick_with(
        &mut self,
        s: &Settings,
        id: DisplayKey,
        slot: Option<usize>,
    ) -> Option<layout::Stick<DisplayKey>> {
        let resize = self.may_resize(id, slot);
        let Some(i) = slot else {
            return self.stick_among(s, id, &[], None);
        };
        let (group, same) = (
            std::mem::take(&mut self.groups[i]),
            std::mem::take(&mut self.same_size[i]),
        );
        let stick = self.stick_among(s, id, &group, resize.then_some(&same[..]));
        (self.groups[i], self.same_size[i]) = (group, same);
        stick
    }

    /// The magnet for `id` with `followers` going along, its neighbour's size as
    /// `size_from` says (see `layout::stick_group`).
    fn stick_among(
        &mut self,
        s: &Settings,
        id: DisplayKey,
        followers: &[DisplayKey],
        size_from: Option<&[DisplayKey]>,
    ) -> Option<layout::Stick<DisplayKey>> {
        // Lying down the monitors are a tilted band the presets keep exact; window
        // panels float on their own.
        if self.cinema
            || !s.magnet
            || s.drag == Drag::All
            || self.tilt != 0.0
            || self.is_window(id)
            || !self.streams.contains_key(&id)
        {
            return None;
        }
        if s.preset == Preset::Wall {
            layout::stick_group_on_wall(
                &self.placements,
                &self.sizes,
                self.center,
                id,
                followers,
                size_from,
                &mut self.stick,
            )
        } else {
            layout::stick_group(
                &self.placements,
                (&self.sizes, self.curve_radius(s)),
                self.center,
                id,
                followers,
                size_from,
                &mut self.stick,
            )
        }
    }

    /// Where `thing` goes now, for a hand to move it from (the menu, the keyboard
    /// window, a display).
    pub fn place(&self, thing: Thing) -> Option<Placement> {
        match thing {
            Thing::Menu => Some(self.menu),
            Thing::Keyboard => self.keyboard,
            Thing::Display(id) => self.placements.get(&id).copied(),
            Thing::MenuButton | Thing::Wrist | Thing::Attach(_) | Thing::Adding { .. } => None,
        }
    }

    /// A hand takes `thing`, where it is drawn: a monitor still easing towards its
    /// place goes on from there (its place becomes the drawn one), so it does not jump
    /// under the hand. With "move all together" the same goes for every monitor that
    /// goes along with it (see `moving_now`), or they would jump to where they were
    /// going. The anchor of a group takes the group along (see [`World::take_group`]);
    /// a monitor of the group the other hand carries comes out of it. Where it is
    /// taken at; `None` for what cannot be taken, for what a hand holds already, while
    /// both hands hold something, and for a monitor while the arrangement is locked
    /// (`Settings::locked`: the menu and the keyboard window are taken still).
    pub fn hold(&mut self, thing: Thing, s: &Settings) -> Option<Placement> {
        if self.holds(thing) {
            return None;
        }
        let free = self.held.iter().position(Option::is_none)?;
        let at = match thing {
            Thing::Display(_) if s.locked => return None,
            Thing::Display(id) => {
                let carries = self.carries_all(s, id);
                self.placements.get(&id)?;
                for group in &mut self.groups {
                    group.retain(|f| *f != id);
                }
                self.take_group(s, id, free);
                let (shown, group) = (&self.shown, &self.groups[free]);
                for (other, p) in &mut self.placements {
                    if group.contains(other)
                        && let Some(drawn) = shown.get(other)
                    {
                        *p = *drawn;
                    }
                }
                let target = self.placements.get_mut(&id)?;
                if let Some(drawn) = self.shown.get(&id) {
                    *target = *drawn;
                }
                let at = *target;
                if carries {
                    let (listed, shown) = (&self.listed, &self.shown);
                    for (other, p) in &mut self.placements {
                        if !window(listed, *other)
                            && let Some(drawn) = shown.get(other)
                        {
                            *p = *drawn;
                        }
                    }
                }
                at
            }
            _ => {
                let at = self.place(thing)?;
                self.groups[free].clear();
                at
            }
        };
        self.taken[free] = thing.display().map(|_| (at, false));
        if self.held.iter().all(Option::is_none) {
            self.unbent_first.get_mut().clear();
        }
        (self.sized_at[free], self.paused[free]) = (None, false);
        (self.carrying[free], self.carried_for[free]) = (false, 0.0);
        *self.held.get_mut(free)? = Some(thing);
        Some(at)
    }

    /// Where a monitor in a hand may stand (from the numbers of how the hands feel).
    pub fn set_bounds(&mut self, bounds: layout::Bounds) {
        self.bounds = bounds;
    }

    /// Whether monitor `id` at `p` (`aspect`: its height over its width) would cut
    /// into another monitor, hide one or be hidden by one from `eye` (more than a
    /// sliver of a seam). Takes no memory.
    fn troubles(
        &self,
        s: &Settings,
        id: DisplayKey,
        p: &Placement,
        aspect: f32,
        eye: Vec3,
    ) -> bool {
        use prostir_layout::space::hidden_by;
        const SLIVER: f64 = 0.03;
        let h = p.width * aspect;
        self.sizes.iter().any(|&(other, w, oh)| {
            let Some(q) = self.placements.get(&other).filter(|_| other != id) else {
                return false;
            };
            let qh = q.width * oh as f32 / w.max(1) as f32;
            space::cut(&self.face(s, id, p, h), &self.face(s, other, q, qh))
                || hidden_by(p, h, q, qh, eye) > SLIVER
                || hidden_by(q, qh, p, h, eye) > SLIVER
        })
    }

    /// The height of display `id`'s picture over its width (none: not known yet).
    fn aspect_of(&self, id: DisplayKey) -> f32 {
        self.streams
            .get(&id)
            .or_else(|| self.placed_for.get(&id))
            .map_or(9.0 / 16.0, |&(w, h)| h as f32 / w.max(1) as f32)
    }

    /// `thing`, in a hand, is now at `p` (worked out from where it was, see
    /// [`World::place`]): the keyboard window stays flat, a monitor on a wall stays
    /// parallel to it, a monitor stays within the bounds (see `layout::limit`: further
    /// away rather than too near, nearer rather than too far, never too low; one the
    /// app made outside them goes no further out), and with
    /// "move all together" the rest goes along as one piece. `head`: where the head is.
    pub fn drag(&mut self, s: &Settings, thing: Thing, mut p: Placement, head: Vec3) {
        // A display no hand holds any more (let go of by "Line up", "Reset", another
        // layout or cinema while the hand still carried it) stays where that put it:
        // carried on, it would go through the others, and nothing would put it apart
        // as it is let go.
        if thing.display().is_some() && !self.holds(thing) {
            return;
        }
        let wall = s.preset == Preset::Wall && !self.cinema;
        if thing == Thing::Keyboard {
            // It follows the hand but stays flat, like the desk.
            p.rotation = lying_flat(p.position, head);
        } else if wall && thing != Thing::Menu {
            // On a wall, monitors stay parallel to it wherever they go.
            p.rotation = Quat::from_rotation_y(self.center.1);
        }
        // Resized in this hand and now carried on with no other size asked for, far
        // enough round the eye for long enough: a move as any. A frame that asks for
        // another size is where the hand put it as it resized it.
        let hand = p.position;
        if let Some(id) = thing.display()
            && let Some(slot) = self.slot_of(id)
            && let Some(was) = self.placements.get(&id)
            && let Some((at, _)) = &mut self.sized_at[slot]
        {
            let far = (hand - head).angle_between(*at - head) > CARRY_TURN;
            if (was.width - p.width).abs() > 1e-5 || self.resizing == Some(id) {
                *at = hand;
                (self.carrying[slot], self.carried_for[slot]) = (false, 0.0);
            } else if !far {
                (self.carrying[slot], self.carried_for[slot]) = (false, 0.0);
            } else if self.resizes_in(slot) {
                self.carrying[slot] = true;
                if self.carried_for[slot] >= CARRY_FOR {
                    self.carry_on(s, id, slot);
                }
            }
        }
        if let Some(id) = thing.display() {
            let aspect = self.aspect_of(id);
            let was = self.placements.get(&id).copied();
            let bounds = match &was {
                Some(was) => self.bounds_for(id, was, aspect, head),
                None => self.bounds,
            };
            let limited = layout::limit(p, aspect, head, self.floor, &bounds, layout::Keep::Size);
            // The bounds never put it into another monitor or over one: where they
            // would (and where the hand put it would not), it stays where it was. One
            // being resized goes there all the same: the others make room.
            p = match was {
                Some(was)
                    if limited != p
                        && !(self.sizing(id) && self.makes_room(s, id))
                        && self.troubles(s, id, &limited, aspect, head)
                        && !self.troubles(s, id, &p, aspect, head) =>
                {
                    was
                }
                _ => limited,
            };
            if let Some(was) = &was {
                p = self.kept_one_piece(s, id, was, p);
            }
            // A group it carries turns round the eye with it, and stays within them too:
            // where one of it would not, the group stays where it was.
            if let Some(was) = was
                && self.slot_of(id).is_some_and(|i| !self.groups[i].is_empty())
            {
                p = anchor_at(&was, p, head, wall);
                if !self.group_within(s, id, &was, &p, head) {
                    p = was;
                }
            }
        }
        if let Some(id) = thing.display() {
            let Some(before) = self.placements.get(&id).copied() else {
                return;
            };
            let resized = (before.width - p.width).abs() > 1e-5;
            if resized {
                self.resized(id);
            }
            // Resized once, it is moved so until it is let go or carried on with no other
            // size (see `carry_on`): a moment without the stick is no end of it, nor is
            // the hand's drift meanwhile, and as it gets smaller the others come back.
            let slot = self.slot_of(id);
            if self.sizing(id) && self.makes_room(s, id) {
                // `p` is within the bounds at its own size: at another, made smaller
                // where it has to be.
                let (aspect, floor) = (self.aspect_of(id), self.floor);
                let bounds = self.bounds_for(id, &before, aspect, head);
                let bounded = |width, from: Placement| {
                    let p = Placement { width, ..from };
                    layout::limit(p, aspect, head, floor, &bounds, layout::Keep::Place)
                };
                let both = self.resizing == Some(id);
                let wanted = self.wanted.filter(|_| both).unwrap_or(p.width);
                if resized && p.width < before.width && self.shrink_to(s, id, slot, p) {
                    self.full = None;
                } else if self.resize_to(s, id, slot, bounded(before.width, p)) {
                    // Moved, then as large as there is room for.
                    if resized && p.width > before.width {
                        let from = self.placements.get(&id).copied().unwrap_or(before);
                        self.grow(s, id, slot, &from, bounded(p.width, from));
                    }
                } else if wanted != before.width && self.resize_to(s, id, slot, bounded(wanted, p))
                {
                    // There is room there only at the size asked for: with each tried
                    // alone, it could get neither there nor to that size.
                    self.full = None;
                } else if resized && p.width > before.width {
                    // With no room there, it stays where it was.
                    self.grow(s, id, slot, &before, bounded(p.width, before));
                }
                self.apart.owe(0);
                self.dragged |= self.placements.get(&id) != Some(&before);
                if let Some(i) = slot
                    && (resized || self.resizing == Some(id))
                    && let Some(now) = self.placements.get(&id)
                {
                    self.sized_at[i] = Some((hand, *now));
                    (self.carrying[i], self.carried_for[i]) = (false, 0.0);
                    self.paused[i] = false;
                }
                return;
            }
        }
        self.apart.owe(0);
        let target = match thing {
            Thing::Menu => &mut self.menu,
            Thing::Keyboard => match &mut self.keyboard {
                Some(k) => k,
                None => return,
            },
            Thing::Display(id) => match self.placements.get_mut(&id) {
                Some(t) => t,
                None => return,
            },
            Thing::MenuButton | Thing::Wrist | Thing::Attach(_) | Thing::Adding { .. } => return,
        };
        let before = *target;
        *target = p;
        if let Some(id) = thing.display() {
            self.dragged |= before != p;
            self.carry_all(s, id, &before, &p);
            self.carry_group(id, &before, &p);
        }
    }

    /// Whether monitor `id` is being resized, or was in the hand that still holds it.
    fn sizing(&self, id: DisplayKey) -> bool {
        self.resizing == Some(id) || self.slot_of(id).is_some_and(|i| self.resizes_in(i))
    }

    /// The bounds for monitor `id` at `was`, seen from `head`: loosened as far as it
    /// stands outside them, and during a resize as far as it did when that began, so it
    /// can get back.
    fn bounds_for(
        &self,
        id: DisplayKey,
        was: &Placement,
        aspect: f32,
        head: Vec3,
    ) -> layout::Bounds {
        let bounds = self.bounds.loosened_for(was, aspect, head);
        match self.apart.first(id).filter(|_| self.sizing(id)) {
            Some(first) => bounds.loosened_for(&first, aspect, head),
            None => bounds,
        }
    }

    /// A monitor was resized in a hand that still holds it, or is being resized.
    fn in_resize(&self) -> bool {
        self.apart.on()
            && (self.resizing.is_some()
                || (0..2).any(|i| {
                    self.held[i].is_some_and(|h| h.display().is_some())
                        && (self.resizes_in(i) || self.paused[i])
                }))
    }

    /// Whether the monitor hand `slot` holds was resized in it, and is not carried on
    /// since as any monitor is (see [`World::carry_on`]).
    fn resizes_in(&self, slot: usize) -> bool {
        self.taken[slot].is_some_and(|t| t.1) && self.sized_at[slot].is_some()
    }

    /// Monitor `id`, resized in hand `slot` (not with both hands now), is carried on in
    /// it with no other size: from here it is moved as any monitor (it passes the others
    /// freely, and they make no room for it), as if let go and taken again where it
    /// stands. The others go back where they made room for it in the last frame that
    /// resized it (the frames before the carry was told from a drift moved it as a
    /// resize), and stay there; it keeps its size, also by the magnet. Their homes are
    /// kept (the resize waits, see `paused`): resized again in that hand, the resize goes
    /// on, and as it gets smaller they come back.
    fn carry_on(&mut self, s: &Settings, id: DisplayKey, slot: usize) {
        if let Some((_, back)) = self.sized_at[slot]
            && self.makes_room(s, id)
        {
            // How far the others stand from their homes, all together.
            let away = |w: &Self| -> f32 {
                w.apart
                    .all()
                    .filter(|a| a.0 != id)
                    .filter_map(|a| Some(w.placements.get(&a.0)?.position.distance(a.2.position)))
                    .sum()
            };
            self.look_round(s, Some(slot));
            let (placed, kept, far) = (self.placements.clone(), self.apart.clone(), away(self));
            self.apart.allow(STEP_WORK);
            // Nearer where they stood as it began as they were for it then, or as they
            // are now (it may have been carried back towards where they were).
            if !self.step(id, Some(slot), back, Rule::NoWorse) || away(self) >= far {
                (self.placements, self.apart) = (placed, kept);
            }
        }
        (self.sized_at[slot], self.paused[slot]) = (None, true);
        (self.carrying[slot], self.carried_for[slot]) = (false, 0.0);
        if let (Some(t), Some(at)) = (&mut self.taken[slot], self.placements.get(&id)) {
            t.0 = *at;
        }
    }

    /// Whether the others make room for monitor `id` as it is resized (see
    /// [`World::resize_to`]): not in cinema, for a window panel, nor where everything
    /// goes along with it.
    fn makes_room(&self, s: &Settings, id: DisplayKey) -> bool {
        !self.cinema
            && !self.carries_all(s, id)
            && self.standing().any(|m| m.0 == id)
            && self.placements.contains_key(&id)
    }

    /// The monitors and the main PC's own displays that show (as `sizes`), and those
    /// whose picture is away for now: the list has them, and they come back where they
    /// stand. Not one that could not start.
    fn standing(&self) -> impl Iterator<Item = (DisplayKey, u32, u32)> + '_ {
        let shown = |k: &DisplayKey, l: &Listed| match l.kind {
            Kind::Monitor => !l.failed,
            Kind::Physical => self.physical().iter().any(|p| p.0 == *k),
            Kind::Window => false,
        };
        let away = self
            .listed
            .iter()
            .filter(move |(k, l)| !self.streams.contains_key(k) && shown(k, l))
            .map(|(k, l)| {
                let (w, h) = self.placed_for.get(k).copied().unwrap_or(l.size);
                (*k, w, h)
            });
        self.sizes.iter().copied().chain(away)
    }

    /// The room is as everything stands now, for a step of a resize: from where it stood
    /// when the resize began, if one is on. What a hand other than `slot` holds, and the
    /// group it carries, is that hand's.
    fn look_round(&mut self, s: &Settings, slot: Option<usize>) {
        let mut apart = std::mem::take(&mut self.apart);
        let seen = (
            layout::frame(self.center, self.tilt),
            s.preset == Preset::Wall,
        );
        let own = |k| self.physical().iter().any(|p| p.0 == k);
        let held = |k| self.held_by_other(k, slot).is_some();
        let radius = self.curve_radius(s);
        let curve = |k| radius.filter(|_| !self.is_window(k));
        if apart.sync(&self.placements, self.standing(), seen, own, held, curve) {
            self.full = None;
        }
        self.apart = apart;
    }

    /// The hand other than `slot` that holds `k`, or carries it along.
    fn held_by_other(&self, k: DisplayKey, slot: Option<usize>) -> Option<usize> {
        (0..2).filter(|i| Some(*i) != slot).find(|&i| {
            self.held[i].is_some_and(|h| h == Thing::Display(k) || self.groups[i].contains(&k))
        })
    }

    /// One step of `apart`, as it is synced: monitor `id` goes to `to`, with the group
    /// of hand `slot`, and the others make room, each within the bounds a hand keeps to
    /// (or no further out of them than at home). `rule`: see `layout::Rule`.
    /// Whether it fits; where not, nothing moves.
    fn step(&mut self, id: DisplayKey, slot: Option<usize>, to: Placement, rule: Rule) -> bool {
        self.step_from(id, slot, to, rule, Begin::Home)
    }

    /// [`World::step`], the others beginning where `begin` says.
    fn step_from(
        &mut self,
        id: DisplayKey,
        slot: Option<usize>,
        to: Placement,
        rule: Rule,
        begin: Begin,
    ) -> bool {
        let mut apart = std::mem::take(&mut self.apart);
        let group = slot.map_or(&[][..], |i| &self.groups[i]);
        let eye = self.center.0;
        let fits = apart.home(id).is_some_and(|from| {
            let scale = to.width / from.width.max(1e-3);
            apart.step(
                rule,
                |k, home| {
                    if k == id {
                        Role::Goes(to)
                    } else if group.contains(&k) {
                        Role::Goes(moved_along(home, &from, &to, scale))
                    } else if let Some(i) = self.held_by_other(k, slot) {
                        let sized = self.resizes_in(i);
                        Role::Held { sized }
                    } else {
                        Role::Free
                    }
                },
                |home, p, aspect| {
                    let bounds = self.bounds.loosened_for(home, aspect, eye);
                    layout::within(p, aspect, eye, self.floor, &bounds)
                },
                begin,
            )
        });
        if fits {
            for (k, _, _, p) in apart.all() {
                if let Some(at) = self.placements.get_mut(&k) {
                    *at = p;
                }
            }
        }
        self.apart = apart;
        fits
    }

    /// Monitor `id`, resized and not let go yet, goes to `to`, with the group hand
    /// `slot` carries with it, and the others make room as far as it takes, from where
    /// they stood when the resize began: none is cut into, nor seen deeper into another
    /// than it was (see `layout::Apart`). What the other hand holds stays where that
    /// hand has it. Whether there is room; where there is not, nothing moves. Takes no
    /// memory once its own is large enough.
    fn resize_to(
        &mut self,
        s: &Settings,
        id: DisplayKey,
        slot: Option<usize>,
        to: Placement,
    ) -> bool {
        self.look_round(s, slot);
        self.apart.allow(STEP_WORK);
        self.step(id, slot, to, Rule::NoWorse)
    }

    /// [`World::resize_to`] `to`, smaller than it stands. Where the others find no way
    /// to that from their homes (one pushed both ways by two), they begin where they
    /// stand and go as far back home as they can: a monitor made smaller is never kept
    /// as large, and the others get no further from home. Two steps at most.
    fn shrink_to(
        &mut self,
        s: &Settings,
        id: DisplayKey,
        slot: Option<usize>,
        to: Placement,
    ) -> bool {
        if self.resize_to(s, id, slot, to) {
            return true;
        }
        self.apart.allow(STEP_WORK);
        self.step_from(id, slot, to, Rule::NoWorse, Begin::Now)
    }

    /// [`World::resize_to`] `to`, larger than `from` where it stands; where there is no
    /// room for all of it, half the way from there to the size there was no room for,
    /// and so on in the next frames, until it is as large as there is room for. At a
    /// place where that is known nothing is tried, until it is moved or something else
    /// is; two steps at most. Smaller than `from`, it is tried every time, as
    /// [`World::shrink_to`] does: what had no room once may have it as it gets smaller.
    fn grow(
        &mut self,
        s: &Settings,
        id: DisplayKey,
        slot: Option<usize>,
        from: &Placement,
        to: Placement,
    ) {
        /// A place this near is the same (the last bits of a float: edge to edge, a
        /// millimetre away there may be room), a size this near as large as it gets.
        const NEAR: f32 = 1e-5;
        const CLOSE: f32 = 0.0005;
        self.look_round(s, slot);
        if to.width < from.width {
            if self.shrink_to(s, id, slot, to) {
                self.full = None;
            }
            return;
        }
        let other = (0..2).any(|i| Some(i) != slot && self.held[i].is_some());
        let known = self.full.filter(|f| {
            !other
                && f.at.distance(from.position) < NEAR
                && (f.width - from.width) * (to.width - f.width) >= 0.0
        });
        if known.is_none() {
            if self.resize_to(s, id, slot, to) {
                self.full = None;
                return;
            }
            self.full = Some(Full {
                at: from.position,
                width: to.width,
            });
        }
        let Some(full) = self.full else {
            return;
        };
        let wide = to.width - from.width;
        if (full.width - from.width).abs() < CLOSE || wide == 0.0 {
            return;
        }
        let width = (from.width + full.width) / 2.0;
        let half = Placement {
            position: from.position.lerp(to.position, (width - from.width) / wide),
            width,
            ..to
        };
        if !self.resize_to(s, id, slot, half) {
            self.full = Some(Full { width, ..full });
        }
    }

    /// Monitor `id`, resized in hand `slot`, is let go, where it stands or where the
    /// magnet puts it (`stick`): the others stay where they made room for it. The hand
    /// may have put it into another since the last step (a tremor is enough, edge to
    /// edge): that one makes room; where it has none left, `id` gets as large as there
    /// is room for. Whether the magnet has it.
    fn release(
        &mut self,
        s: &Settings,
        id: DisplayKey,
        slot: Option<usize>,
        stick: Option<Placement>,
    ) -> bool {
        self.look_round(s, slot);
        self.apart.settle();
        let Some(at) = self.placements.get(&id).copied() else {
            return false;
        };
        self.apart.allow(STEP_WORK);
        // The magnet's own rules say what may be seen over what at its seams.
        let stuck = stick.is_some_and(|to| self.step(id, slot, to, Rule::Magnet));
        if !stuck {
            self.as_large_as_fits(id, slot, at);
        }
        self.apart.settle();
        self.owe(id, slot);
        stuck
    }

    /// Monitor `id` at `at`, or where there is no room for it as large as there is.
    fn as_large_as_fits(&mut self, id: DisplayKey, slot: Option<usize>, at: Placement) {
        // Two that cut into each other since before the resize and cannot be put apart
        // stay so: it does not get smaller for that.
        for rule in [Rule::NoneCut, Rule::NoWorse] {
            self.apart.allow(STEP_WORK);
            if self.step(id, slot, at, rule) {
                return;
            }
        }
        let (mut lo, mut hi) = (self.bounds.width_min_m.min(at.width), at.width);
        for _ in 0..12 {
            let width = (lo + hi) / 2.0;
            self.apart.allow(STEP_WORK);
            if self.step(id, slot, Placement { width, ..at }, Rule::NoneCut) {
                lo = width;
            } else {
                hi = width;
            }
        }
    }

    /// Notes what could not be put apart as monitor `id`, resized in hand `slot`, was
    /// let go (see [`Owed`]): what the other hand holds, which it may still put into
    /// `id`, and what does not show and is now where a monitor of the resize stands.
    fn owe(&mut self, id: DisplayKey, slot: Option<usize>) {
        let eye = self.center.0;
        let find = |k| self.apart.all().find(|a| a.0 == k);
        let mut owed = Vec::new();
        if let Some((_, px, first, _)) = find(id) {
            for (other, opx, ofirst, _) in self.apart.all() {
                if other != id && self.held_by_other(other, slot).is_some() {
                    let mine = (&first, first.height(px));
                    let depth = layout::seen_depth(mine, (&ofirst, ofirst.height(opx)), eye);
                    owed.push((id, other, depth));
                }
            }
        }
        for (other, p) in &self.placements {
            if self.is_window(*other) || find(*other).is_some() {
                continue;
            }
            let listed = || self.listed.get(other).map(|l| l.size);
            let (w, h) = self
                .placed_for
                .get(other)
                .copied()
                .or_else(listed)
                .unwrap_or((16, 9));
            let there = (p, p.width * h as f32 / w.max(1) as f32);
            for (mine, px, first, now) in self.apart.all().filter(|a| a.2 != a.3) {
                let depth = |m: &Placement| layout::seen_depth((m, m.height(px)), there, eye);
                let was = depth(&first).max(0.0);
                if depth(&now) > was + layout::SEEN_SLACK {
                    owed.push((mine, *other, was));
                }
            }
        }
        // The same every time, whatever the order of the map.
        owed.sort_unstable_by_key(|o| (o.0, o.1));
        for (mine, other, depth) in owed {
            let known = |o: &Owed| (o.mine, o.other) == (mine, other);
            if !self.owed.iter().any(known) {
                let depth = depth.max(0.0);
                self.owed.push(Owed { mine, other, depth });
            }
        }
    }

    /// Puts apart those owed (see [`Owed`]) that both show and are in no hand, once no
    /// resize is on: the other makes room, or where it has none the one it is in the way
    /// of. Those for which neither has room.
    fn put_apart(&mut self, s: &Settings) -> Vec<DisplayKey> {
        let mut stuck = Vec::new();
        if self.cinema || self.in_resize() || self.owed.is_empty() {
            return stuck;
        }
        self.apart.end();
        let owed = std::mem::take(&mut self.owed);
        for o in owed {
            let placed = |k| self.placements.get(&k).copied();
            let (Some(mine), Some(other)) = (placed(o.mine), placed(o.other)) else {
                continue;
            };
            let here = |k| self.streams.contains_key(&k) && self.held_by_other(k, None).is_none();
            if !here(o.mine) || !here(o.other) {
                self.owed.push(o);
                continue;
            }
            self.look_round(s, None);
            self.apart.keep_apart(o.mine, o.other, o.depth);
            self.apart.allow(4 * STEP_WORK);
            if !self.step(o.mine, None, mine, Rule::NoneCut) {
                self.apart.allow(4 * STEP_WORK);
                if !self.step(o.other, None, other, Rule::NoneCut) {
                    stuck.push(o.other);
                }
            }
            self.apart.end();
        }
        self.save_layout();
        stuck
    }

    /// The curve was turned on or off, or the cylinder it is drawn on changed: the bow
    /// behind each chord may now go into a monitor that stood clear of it, and a chord
    /// into one its arc missed. Or displays came, curved, that may have been laid out
    /// flat (or before this was checked). Each pair of the monitors and the PC's own
    /// displays that cuts into each other as drawn is put apart once, as after a resize
    /// (see [`World::put_apart`]): the narrower one (of two as wide, the later) makes
    /// room, as little as it takes, no deeper into anything as seen than it was. Window
    /// panels are not among them, as they are not in a resize: flat, they float nearer
    /// than the monitors, and a bow goes away from them, behind its chord.
    fn apart_as_curved(&mut self, s: &Settings) {
        let eye = self.center.0;
        let shown: Vec<(DisplayKey, Placement, f32)> = self
            .sizes
            .iter()
            .filter_map(|&(id, w, h)| {
                let p = *self.placements.get(&id)?;
                Some((id, p, p.width * h as f32 / w.max(1) as f32))
            })
            .collect();
        let mut owed = Vec::new();
        for (i, a) in shown.iter().enumerate() {
            for b in &shown[i + 1..] {
                if !space::cut(&self.face(s, a.0, &a.1, a.2), &self.face(s, b.0, &b.1, b.2)) {
                    continue;
                }
                let (mine, other) = if b.1.width > a.1.width {
                    (b.0, a.0)
                } else {
                    (a.0, b.0)
                };
                let depth = layout::seen_depth((&a.1, a.2), (&b.1, b.2), eye).max(0.0);
                owed.push(Owed { mine, other, depth });
            }
        }
        if owed.is_empty() {
            return;
        }
        info!(
            "curve {:?}: {} pairs cut into each other, put apart",
            self.curve_radius(s),
            owed.len()
        );
        self.owed.extend(owed);
        self.put_apart(s);
        self.pc_clear_due = true;
    }

    /// The hands let go of what they resized, unless one still holds such a monitor:
    /// what waited for that is done. With no room for two to be put apart, the one
    /// resized gets smaller.
    fn end_resize(&mut self, s: &Settings) {
        if self.in_resize() {
            return;
        }
        self.apart.end();
        (self.full, self.wanted) = (None, None);
        for id in std::mem::take(&mut self.grown) {
            self.make_room_for(s, id);
        }
        self.pc_clear_due = true;
        let owed = self.owed.clone();
        for other in self.put_apart(s) {
            let Some(o) = owed.iter().find(|o| o.other == other) else {
                continue;
            };
            let Some(at) = self.placements.get(&o.mine).copied() else {
                continue;
            };
            self.look_round(s, None);
            self.apart.keep_apart(o.mine, o.other, o.depth);
            self.as_large_as_fits(o.mine, None, at);
            self.apart.end();
        }
        if self.unsaved {
            self.save_layout();
        }
    }

    /// Monitor `id` was resized in a hand (both hands, a controller's stick): the
    /// magnet keeps its size when it is let go.
    fn resized(&mut self, id: DisplayKey) {
        let Some(i) = self.slot_of(id) else {
            return;
        };
        if let Some((_, resized)) = self.taken[i].as_mut() {
            *resized = true;
            if self.sized_at[i].is_none()
                && let Some(p) = self.placements.get(&id)
            {
                (self.sized_at[i], self.paused[i]) = (Some((p.position, *p)), false);
                (self.carrying[i], self.carried_for[i]) = (false, 0.0);
            }
        }
    }

    /// A hand let go of `thing`. A monitor put somewhere new stays there until the
    /// head comes back near where it was (the menu and the keyboard do not count);
    /// let go next to another monitor, it sticks to it, edge to edge (true then), and
    /// the desktop's arrangement follows what the eyes see. Resizing ends too. In
    /// cinema nothing is kept. The group it carries sticks with it, one piece.
    pub fn let_go(&mut self, thing: Thing, s: &Settings, now: Instant) -> bool {
        let slot = self.held.iter().position(|h| *h == Some(thing));
        let resized = slot.is_some_and(|i| self.resizes_in(i));
        if self.apart.on() {
            // What the other hand resizes goes by where this one stood last.
            self.look_round(s, None);
        }
        for h in &mut self.held {
            if *h == Some(thing) {
                *h = None;
            }
        }
        self.follow_hold = s.follow
            && thing
                .display()
                .is_some_and(|id| self.placements.contains_key(&id));
        self.resizing = None;
        let mut stuck = false;
        match thing {
            Thing::Keyboard => {
                if self.keyboard.is_some() {
                    self.saves.mark(File::Keyboard);
                }
            }
            Thing::Menu if !self.cinema => self.save_layout(),
            Thing::Display(id) if !self.cinema => {
                let mut moved = std::mem::take(&mut self.dragged);
                let stick = self.stick_with(s, id, slot);
                if resized && self.makes_room(s, id) {
                    moved = true;
                    stuck = self.release(s, id, slot, stick.map(|st| st.placement));
                } else if let Some(st) = stick {
                    // Stuck where it stood already (taken and let go): no change.
                    let was = self.placements.insert(id, st.placement);
                    moved |= was.is_none_or(|w| {
                        w.position.distance(st.placement.position) > 1e-4
                            || w.rotation.angle_between(st.placement.rotation) > 1e-4
                            || (w.width - st.placement.width).abs() > 1e-4
                    });
                    if let (Some(was), Some(i)) = (was, slot) {
                        let group = &self.groups[i];
                        carry_along(
                            &mut self.placements,
                            |other| group.contains(&other),
                            &was,
                            &st.placement,
                        );
                    }
                    stuck = true;
                }
                if let Some(i) = slot
                    && !resized
                    && !self.carries_all(s, id)
                    && !self.in_resize()
                    && let Some((taken, _)) = self.taken[i]
                {
                    moved |= self.clear_dropped(s, id, i, &taken);
                }
                if let Some(i) = slot {
                    self.groups[i].clear();
                    self.taken[i] = None;
                    (self.sized_at[i], self.paused[i], self.carrying[i]) = (None, false, false);
                }
                self.end_resize(s);
                if self.physical().iter().any(|p| p.0 == id) {
                    // The person put the group there: it stays, and what it is seen
                    // into may stay so (no deeper) until it is moved again.
                    self.pc_clear_due = false;
                    self.pc_base = self.pc_depths_now(s);
                    self.pc_by_hand = true;
                } else {
                    self.pc_clear_due = true;
                }
                self.rearranged |= moved;
                self.save_layout();
                self.send_layout(now);
            }
            Thing::Menu
            | Thing::Display(_)
            | Thing::MenuButton
            | Thing::Wrist
            | Thing::Attach(_)
            | Thing::Adding { .. } => {}
        }
        if let Some(i) = slot {
            self.groups[i].clear();
            self.taken[i] = None;
            (self.sized_at[i], self.paused[i], self.carrying[i]) = (None, false, false);
        }
        stuck
    }

    /// Monitor `id`, let go by hand `slot` (taken at `taken`) with the group it carries,
    /// where one of them cuts into a display not of it that it did not cut into there,
    /// the magnet having nowhere for it: monitors never cut into each other. Alone, it
    /// is pushed just clear of what it is in, the others staying where they are; else
    /// it goes back where it was taken, with its group, where nothing is in the way
    /// there; else the others make room for it, as for one resized. Whether it moved;
    /// where none of that can be, it stays cut (said in the log).
    fn clear_dropped(
        &mut self,
        s: &Settings,
        id: DisplayKey,
        slot: usize,
        taken: &Placement,
    ) -> bool {
        let Some(now) = self.placements.get(&id).copied() else {
            return false;
        };
        let group = self.groups[slot].clone();
        // Where one of it stands, and how high, with `id` at `at`.
        let member = |w: &Self, m: DisplayKey, at: &Placement| {
            let p = if m == id {
                *at
            } else {
                let scale = at.width / now.width.max(1e-3);
                moved_along(w.placements.get(&m)?, &now, at, scale)
            };
            Some((p, p.width * w.aspect_of(m)))
        };
        // Whether, with `id` at `at`, one of it cuts into a display not of it (with
        // `new`, one it did not cut into where taken).
        let cutting = |w: &Self, at: &Placement, new: bool| {
            w.sizes.iter().any(|&(other, pw, ph)| {
                let Some(q) = w.placements.get(&other) else {
                    return false;
                };
                if other == id || group.contains(&other) {
                    return false;
                }
                let qh = q.width * ph as f32 / pw.max(1) as f32;
                std::iter::once(id).chain(group.iter().copied()).any(|m| {
                    let (Some((p, h)), Some((t, th))) = (member(w, m, at), member(w, m, taken))
                    else {
                        return false;
                    };
                    let cut = |a: &Placement, ah: f32| {
                        space::cut(&w.face(s, m, a, ah), &w.face(s, other, q, qh))
                    };
                    cut(&p, h) && !(new && cut(&t, th))
                })
            })
        };
        if !cutting(self, &now, true) {
            return false;
        }
        self.apart.end();
        if group.is_empty() && self.pushed_clear(s, id) {
            return true;
        }
        if !cutting(self, taken, false) {
            for m in &group {
                if let Some((p, _)) = member(self, *m, taken) {
                    self.placements.insert(*m, p);
                }
            }
            self.placements.insert(id, *taken);
            return true;
        }
        self.look_round(s, Some(slot));
        self.apart.allow(4 * STEP_WORK);
        let room = self.step(id, Some(slot), now, Rule::NoneCut);
        self.apart.end();
        if !room {
            log::warn!("{id:?} let go cutting into another, with no room to put it apart");
        }
        room
    }

    /// Monitor `id` pushed just clear of what it cuts into, the others staying where
    /// they are (see [`World::clear_dropped`]). Whether it could be.
    fn pushed_clear(&mut self, s: &Settings, id: DisplayKey) -> bool {
        self.look_round(s, None);
        self.apart.allow(4 * STEP_WORK);
        let mut apart = std::mem::take(&mut self.apart);
        let eye = self.center.0;
        let clear = apart.step(
            Rule::NoneCut,
            |k, home| {
                if k == id {
                    Role::Free
                } else {
                    Role::Goes(*home)
                }
            },
            |home, p, aspect| {
                let bounds = self.bounds.loosened_for(home, aspect, eye);
                layout::within(p, aspect, eye, self.floor, &bounds)
            },
            Begin::Home,
        );
        if clear {
            for (k, _, _, p) in apart.all() {
                if let Some(at) = self.placements.get_mut(&k) {
                    *at = p;
                }
            }
        }
        apart.end();
        self.apart = apart;
        clear
    }

    /// Every monitor the hands hold is let go (see [`World::let_go`]): the hands then
    /// hold none, as when locked.
    pub fn let_go_monitors(&mut self, s: &Settings, now: Instant) {
        for thing in self.held {
            if let Some(thing @ Thing::Display(_)) = thing {
                self.let_go(thing, s, now);
            }
        }
    }

    /// The other hand took hold of monitor `id` too: both resize it. Its width then.
    pub fn resize_start(&mut self, id: DisplayKey) -> Option<f32> {
        let width = self.placements.get(&id)?.width;
        self.resizing = Some(id);
        self.resized(id);
        Some(width)
    }

    /// The monitor resized with both hands is `width` wide now, as wide as the bounds
    /// let it be where it stands, seen from `head` (the rest goes along with "move all
    /// together"). The others make room for it (see [`World::resize_to`]); where they
    /// cannot, it is as large as they can.
    pub fn resize(&mut self, s: &Settings, width: f32, head: Vec3) {
        let Some(id) = self.resizing else {
            return;
        };
        let (aspect, floor) = (self.aspect_of(id), self.floor);
        let Some(before) = self.placements.get(&id).copied() else {
            return;
        };
        self.wanted = Some(width);
        let bounds = self.bounds_for(id, &before, aspect, head);
        let after = Placement { width, ..before };
        let after = layout::limit(after, aspect, head, floor, &bounds, layout::Keep::Place);
        let after = self.kept_one_piece(s, id, &before, after);
        if self.makes_room(s, id) {
            let slot = self.slot_of(id);
            if after != before {
                self.grow(s, id, slot, &before, after);
            }
            // The hands put it where it stands (a carry is told from there on).
            if let Some(i) = slot
                && let Some(now) = self.placements.get(&id)
            {
                (self.sized_at[i], self.paused[i]) = (Some((now.position, *now)), false);
                (self.carrying[i], self.carried_for[i]) = (false, 0.0);
            }
            self.apart.owe(0);
            self.dragged |= self.placements.get(&id) != Some(&before);
            return;
        }
        self.apart.owe(0);
        self.placements.insert(id, after);
        self.dragged |= before != after;
        self.carry_all(s, id, &before, &after);
        self.carry_group(id, &before, &after);
    }

    /// The second hand let go: resizing ends, and the arrangement is kept once the
    /// first one lets go too (until then the others may still come back).
    pub fn resize_end(&mut self) {
        self.resizing = None;
        self.wanted = None;
        self.rearranged |= std::mem::take(&mut self.dragged);
        self.save_layout();
    }

    /// The hands are not the app's any more (the system menu over it): what they held
    /// is let go, and the arrangement is kept.
    pub fn cancel_holds(&mut self, s: &Settings) {
        // Saved only if something was held: nothing moved otherwise.
        let held = self.held.iter().any(Option::is_some) || self.resizing.is_some();
        if self.apart.on() {
            self.look_round(s, None);
        }
        // Both hands let go at once: neither's is in the other's way for good. One
        // carried as any monitor (also on after a resize) is put clear of what it was
        // carried into, as when a hand lets go of it.
        for (slot, thing) in std::mem::take(&mut self.held).into_iter().enumerate() {
            let Some(Thing::Display(id)) = thing else {
                continue;
            };
            if self.resizes_in(slot) {
                if self.makes_room(s, id) {
                    self.release(s, id, Some(slot), None);
                }
            } else if !self.carries_all(s, id)
                && !self.in_resize()
                && let Some((taken, _)) = self.taken[slot]
            {
                self.clear_dropped(s, id, slot, &taken);
            }
        }
        self.drop_holds();
        self.resizing = None;
        self.end_resize(s);
        if held {
            self.save_layout();
        }
    }

    // ---- The person's things ----

    /// Opens the menu in front of the user: within arm's reach, a little lower, when
    /// hands are in view (to `touch` it), further away for controllers.
    pub fn open_menu(&mut self, (head, forward): (Vec3, Vec3), touch: bool, s: &Settings) {
        let flat = Vec3::new(forward.x, 0.0, forward.z).normalize_or(-Vec3::Z);
        let position = if touch {
            head + flat * 0.5 - Vec3::Y * 0.22
        } else {
            head + flat * 0.7 - Vec3::Y * 0.12
        };
        self.menu = Placement {
            position,
            rotation: layout::facing(position, head),
            width: panel_width(s.large_menu),
        };
    }

    /// The menu, dragged by a fingertip, is at `position`, facing `head`.
    pub fn move_menu(&mut self, position: Vec3, head: Vec3) {
        self.menu.position = position;
        self.menu.rotation = layout::facing(position, head);
    }

    /// The menu is large or not.
    pub fn menu_size(&mut self, large: bool) {
        self.menu.width = panel_width(large);
    }

    /// Where the palm menu is (`None`: not shown).
    pub fn set_wrist(&mut self, place: Option<Placement>) {
        self.wrist = place;
    }

    /// The keyboard window is over the keyboard the headset tracks (or not). When the
    /// tracking starts, a hand moving the hand-placed window lets go of it where it is
    /// (the drag is cut short: the window's file is not written for it).
    pub fn set_keyboard_tracked(&mut self, on: bool) {
        if on && !self.keyboard_tracked {
            for held in &mut self.held {
                if *held == Some(Thing::Keyboard) {
                    *held = None;
                }
            }
        }
        self.keyboard_tracked = on;
    }

    /// Whether the keyboard window is over the keyboard the headset tracks.
    pub fn keyboard_tracked(&self) -> bool {
        self.keyboard_tracked
    }

    /// The keyboard window's place: in front of the user at desk height the first
    /// time, then wherever it was moved.
    pub fn keyboard_here(&mut self, (head, forward): (Vec3, Vec3)) -> Placement {
        *self.keyboard.get_or_insert_with(|| {
            let flat = Vec3::new(forward.x, 0.0, forward.z).normalize_or(-Vec3::Z);
            let position = head + flat * 0.42 - Vec3::Y * 0.42;
            Placement {
                position,
                rotation: lying_flat(position, head),
                width: 0.5,
            }
        })
    }

    /// Puts the menu button just under the primary monitor's bottom-left corner, and
    /// left of the laptop mirror hanging there so it never covers it. When the primary
    /// is not shown (cinema on another screen), under the first monitor that is: with
    /// hands, the button is the only way back to the menu. Hidden in the settings, the
    /// menu opens from the palm menu, the hand gesture or the controller.
    pub fn place_button(&mut self, s: &Settings) {
        if !s.menu_button {
            self.button = None;
            return;
        }
        let shown = |id: &DisplayKey| self.placements.contains_key(id);
        let anchor = self
            .primary()
            .filter(shown)
            .or_else(|| self.lineup.iter().map(|m| m.0).find(|id| shown(id)));
        let hanging = |id: &DisplayKey| {
            self.streams
                .contains_key(id)
                .then(|| Some((*self.placements.get(id)?, self.height_of(*id))))
                .flatten()
        };
        self.button = anchor.and_then(|id| {
            let p = self.placements.get(&id)?;
            let h = self.height_of(id);
            let mut x = -p.width / 2.0 + BUTTON_SIZE;
            for (m, mh) in self.physical().iter().filter_map(|(id, _)| hanging(id)) {
                let corner = m.position + m.rotation * Vec3::new(-m.width / 2.0, mh / 2.0, 0.0);
                let local = p.rotation.inverse() * (corner - p.position);
                // Only a display that actually hangs under this monitor.
                if local.y < -h / 2.0 + 0.05 && local.y > -h / 2.0 - 0.3 {
                    x = x.min(local.x - BUTTON_SIZE * 0.8);
                }
            }
            let offset = Vec3::new(x, -h / 2.0 - BUTTON_SIZE * 0.9, 0.02);
            Some(Placement {
                position: p.position + p.rotation * offset,
                rotation: p.rotation,
                width: BUTTON_SIZE,
            })
        });
    }

    /// Where the "Attach" button under detached window `id` is (as drawn, while it
    /// glides).
    pub fn attach_place(&self, id: DisplayKey) -> Option<Placement> {
        let p = self.shown.get(&id).or_else(|| self.placements.get(&id))?;
        let down = self.height_at(id, p)? / 2.0 + ATTACH_GAP;
        Some(Placement {
            position: p.position + p.rotation * Vec3::new(0.0, -down, 0.005),
            rotation: p.rotation,
            width: ATTACH_WIDTH,
        })
    }

    // ---- What is seen and pointed at ----

    /// What the ray points at, as drawn. The compositor stacks its layers with no
    /// depth of their own, so of the monitors the one on top is what the person sees
    /// where they overlap, even a little further away (one glued over a row and kept
    /// over it, see `layout::DRAW_HOLD`): the first hit from the top of the stack wins.
    /// Of the rest and that monitor the nearest hit wins, and of two as near the one
    /// higher in the stack: the palm menu, "Attach", the menu, its button, the
    /// placeholder, the keyboard window (over the monitors: where it is met, no
    /// monitor is, however near), the monitors (flat ones over curved ones, each far
    /// to near). A monitor is hit where it is drawn (see
    /// `shown`). `hidden`: monitors not shown (asked to go). Nothing is allocated.
    pub fn pick(
        &self,
        ray: Ray,
        s: &Settings,
        can: Pickable,
        hidden: impl Fn(DisplayKey) -> bool,
    ) -> Option<Target> {
        let mut best: Option<Target> = None;
        let mut consider = |thing: Thing, hit: Option<Hit>| {
            if let Some(hit) = hit
                && best.is_none_or(|b| hit.t < b.hit.t)
            {
                best = Some(Target { thing, hit });
            }
        };
        if let Some(w) = &self.wrist {
            consider(
                Thing::Wrist,
                layout::hit_surface(ray, w, wrist_menu_height(), None),
            );
        }
        if let Some(id) = can.attach
            && let Some(b) = self.attach_place(id)
        {
            consider(
                Thing::Attach(id),
                layout::hit_surface(ray, &b, attach_height(), None),
            );
        }
        if can.menu {
            consider(
                Thing::Menu,
                layout::hit_surface(ray, &self.menu, panel_height(s.large_menu), None),
            );
        }
        if let Some(b) = &self.button {
            consider(
                Thing::MenuButton,
                layout::hit_surface(ray, b, BUTTON_SIZE, None),
            );
        }
        if let Some(a) = &self.adding {
            consider(
                a.thing(),
                layout::hit_surface(ray, &a.place, a.height(), None),
            );
        }
        // The keyboard window is drawn over the monitors: where the ray meets it, it
        // covers any of them, even one nearer.
        let keys = (s.keyboard_window && !self.keyboard_tracked)
            .then_some(self.keyboard.as_ref())
            .flatten()
            .and_then(|k| layout::hit_surface(ray, k, k.width * KEYBOARD_ASPECT, None));
        if keys.is_some() {
            consider(Thing::Keyboard, keys);
        } else if let Some(m) = self.top_monitor(ray, s, &hidden) {
            consider(Thing::Display(m.id), Some(m.hit));
        }
        best
    }

    /// The monitor the ray meets highest in the compositor's stack: the flat ones (all
    /// of them, or the window panels when the monitors are curved) over the curved
    /// ones, each drawn far to near (see `order_drawing`), so walked from the last
    /// drawn. As drawn last (see `drawn_at`). Nothing is allocated.
    fn top_monitor(
        &self,
        ray: Ray,
        s: &Settings,
        hidden: impl Fn(DisplayKey) -> bool,
    ) -> Option<Seen> {
        let curve = self.curve_radius(s);
        let flat = |id: DisplayKey| curve.is_none() || self.is_window(id);
        [true, false].into_iter().find_map(|quads| {
            self.drawn
                .iter()
                .rev()
                .filter(|id| flat(**id) == quads)
                .find_map(|&id| {
                    let (p, height) = self.drawn_at(id, &hidden)?;
                    let curve = curve.filter(|_| !quads);
                    let hit = layout::hit_surface(ray, p, height, curve)?;
                    Some(Seen {
                        id,
                        hit,
                        place: *p,
                        height,
                        curve,
                    })
                })
        })
    }

    /// Monitor `id` as drawn last, if it still stands (streams, has a place, is not
    /// `hidden`): where, and how high.
    fn drawn_at(
        &self,
        id: DisplayKey,
        hidden: impl Fn(DisplayKey) -> bool,
    ) -> Option<(&Placement, f32)> {
        if hidden(id) || !self.placements.contains_key(&id) {
            return None;
        }
        let p = self.shown.get(&id)?;
        Some((p, self.height_at(id, p)?))
    }

    /// The monitor looked at along `ray` (the gaze), as drawn and stacked (see
    /// `top_monitor`), and the point looked at across its image (0..=1 from the top
    /// left); none when the open menu (`menu`) is in front of it. Nothing is
    /// allocated.
    pub fn looked_at(
        &self,
        ray: Ray,
        s: &Settings,
        menu: bool,
        hidden: impl Fn(DisplayKey) -> bool,
    ) -> Option<(DisplayKey, Vec2)> {
        let looked = self.top_monitor(ray, s, &hidden);
        // Looking at the menu, not past it.
        let at_menu = menu
            && layout::hit_surface(ray, &self.menu, panel_height(s.large_menu), None)
                .is_some_and(|m| looked.is_none_or(|l| m.t < l.hit.t));
        let m = looked.filter(|_| !at_menu)?;
        Some((
            m.id,
            layout::image_uv(&m.place, m.height, m.curve, m.hit.local),
        ))
    }

    /// The monitor most straight ahead of the head (not a window panel, nor one
    /// `hidden`); of two as straight ahead, the one of the smaller number.
    pub fn monitor_in_front(
        &self,
        (head, forward): (Vec3, Vec3),
        hidden: impl Fn(DisplayKey) -> bool,
    ) -> Option<DisplayKey> {
        self.placements
            .iter()
            .filter(|(id, _)| {
                !self.is_window(**id) && self.streams.contains_key(*id) && !hidden(**id)
            })
            .max_by(|a, b| {
                let score = |p: &Placement| (p.position - head).normalize_or_zero().dot(forward);
                score(a.1).total_cmp(&score(b.1)).then(b.0.cmp(a.0))
            })
            .map(|(id, _)| *id)
    }

    /// Where the map looks from, and how to turn the room so it looks straight ahead:
    /// the eyes (`eye`, else where the arrangement is centred), facing the
    /// arrangement; lying down, along the band tilted up overhead (seen from below,
    /// right over the head, left and right would make no sense), as the desktop does
    /// it.
    fn map_view(&self, eye: Option<Vec3>) -> (Vec3, Quat) {
        (
            eye.unwrap_or(self.center.0),
            Quat::from_rotation_x(-self.tilt) * Quat::from_rotation_y(-self.center.1),
        )
    }

    /// Where monitor `id` stands as seen from `eye`, for the menu.
    pub fn place_of(&self, id: DisplayKey, eye: Option<Vec3>) -> ui::Place {
        let Some(p) = self.placements.get(&id) else {
            return ui::Place::Unknown;
        };
        let (eye, unturn) = self.map_view(eye);
        let local = unturn * (p.position - eye);
        let side = m::atan2(local.x, -local.z);
        let up = m::atan2(local.y, Vec2::new(local.x, local.z).length());
        if up > 0.35 {
            ui::Place::Above
        } else if up < -0.35 {
            ui::Place::Below
        } else if side < -0.26 {
            ui::Place::Left
        } else if side > 0.26 {
            ui::Place::Right
        } else {
            ui::Place::Center
        }
    }

    // ---- A frame ----

    /// Moves the drawn monitors towards their places (held ones, and with "move all
    /// together" the ones going along, follow at once) and fades new ones in.
    pub fn animate(&mut self, s: &Settings, dt: f32) {
        for (time, on) in self.carried_for.iter_mut().zip(self.carrying) {
            if on {
                *time += dt;
            }
        }
        self.moving_now(s);
        // About a quarter of a second to settle.
        let k = 1.0 - m::exp(-dt * 12.0);
        for (id, target) in &self.placements {
            match self.shown.get_mut(id) {
                Some(drawn) if !self.moving.contains(id) => {
                    drawn.position = drawn.position.lerp(target.position, k);
                    drawn.rotation = drawn.rotation.slerp(target.rotation, k);
                    drawn.width += (target.width - drawn.width) * k;
                    if drawn.position.distance(target.position) < 0.0005 {
                        *drawn = *target;
                    }
                }
                Some(drawn) => *drawn = *target,
                None => {
                    self.shown.insert(*id, *target);
                }
            }
        }
        let placements = &self.placements;
        self.shown.retain(|id, _| placements.contains_key(id));
        for id in self.streams.keys() {
            let a = self.appear.entry(*id).or_insert(0.0);
            *a = (*a + dt / 0.3).min(1.0);
        }
        let streams = &self.streams;
        self.appear.retain(|id, _| streams.contains_key(id));
        self.clarify(s);
    }

    /// How sharp each monitor's layer is shown, worked out again for those whose place
    /// (where it goes, not where it is drawn on its way), stream width, curve, the eye
    /// or the choices of "For development" changed since (see [`Clear`]). Nothing is
    /// allocated once each monitor has its entry.
    fn clarify(&mut self, s: &Settings) {
        let curve = self.curve_radius(s);
        let (eye, ppd, dev) = (self.center.0, self.ppd, self.dev);
        let Self {
            placements,
            streams,
            listed,
            clear,
            ..
        } = self;
        for (id, at) in placements.iter() {
            let Some(&(width, _)) = streams.get(id) else {
                continue;
            };
            let curve = curve.filter(|_| !window(listed, *id));
            let made_for = (*at, width, eye, curve, dev);
            if clear.get(id).is_some_and(|c| c.made_for == made_for) {
                continue;
            }
            let scale = ppd.map(|ppd| clarity::shown(at, width, eye, curve, ppd));
            // Supersampled before by the scale, or not: it changes only well past the
            // line (see `clarity::quality`).
            let was = clear
                .get(id)
                .filter(|c| c.made_for.4.super_sampling == clarity::Filter::Auto)
                .map(|c| c.quality.super_sampling);
            let c = Clear {
                made_for,
                scale,
                quality: clarity::quality(scale, &dev, was),
            };
            match clear.get_mut(id) {
                Some(kept) => *kept = c,
                None => {
                    clear.insert(*id, c);
                }
            }
        }
        clear.retain(|id, _| placements.contains_key(id) && streams.contains_key(id));
    }

    /// The compositor's filters for monitor `id`'s layer, by the scale it is shown at
    /// (see `clarity::quality`); as for a scale not known until its place is known.
    pub fn layer_quality(&self, id: DisplayKey) -> Quality {
        self.clear
            .get(&id)
            .map_or_else(|| clarity::quality(None, &self.dev, None), |c| c.quality)
    }

    /// How many of the headset's pixels a pixel of monitor `id`'s stream takes at its
    /// middle, where it goes, seen from the arrangement's eye (where the head was when
    /// it was laid out or brought in front, not where it is now); `None`: not known.
    pub fn shown_scale(&self, id: DisplayKey) -> Option<f32> {
        self.clear.get(&id).and_then(|c| c.scale)
    }

    // ---- For development ----

    /// Whether a display other than `except`, as drawn, stands where a rectangle of
    /// `size` would, centred at `at` in the plane of `p` (x right, y up from its middle),
    /// seen square to that plane. Nothing is allocated.
    #[cfg(feature = "preview")]
    pub fn stands_at(&self, p: &Placement, at: Vec2, size: Vec2, except: DisplayKey) -> bool {
        let turn = p.rotation.inverse();
        let (lo, hi) = (at - size / 2.0, at + size / 2.0);
        self.streams
            .iter()
            .filter(|(id, _)| **id != except)
            .any(|(id, &(w, h))| {
                let Some(q) = self.shown.get(id) else {
                    return false;
                };
                let corners = q.corners(q.width * h as f32 / w.max(1) as f32);
                let (mut qlo, mut qhi) = (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN));
                for c in corners {
                    let l = (turn * (c - p.position)).truncate();
                    qlo = qlo.min(l);
                    qhi = qhi.max(l);
                }
                qlo.x < hi.x && lo.x < qhi.x && qlo.y < hi.y && lo.y < qhi.y
            })
    }

    /// The choices of "For development".
    pub fn dev(&self) -> &Dev {
        &self.dev
    }

    /// The headset's pixels per degree, where its model is known.
    pub fn pixels_per_degree(&self) -> Option<f32> {
        self.ppd
    }

    /// The choices of "For development" are `dev` from now on. Another size of the
    /// monitors lays them out again by the preset at once (as choosing a preset does);
    /// the arrangement before the first such change is kept for "Reset" (see
    /// [`Self::reset_size`]). The filters take effect with the next frame.
    #[cfg(feature = "preview")]
    pub fn set_dev(&mut self, s: &Settings, dev: Dev, now: Instant) {
        let resized = dev.size != self.dev.size;
        self.dev = dev;
        if !resized {
            return;
        }
        if self.cinema || self.lineup.is_empty() {
            self.sized = clarity::start_sizes(self.ppd, dev.size);
            return;
        }
        if self.before_dev.is_none() {
            self.before_dev = Some(BeforeDev {
                placements: self.placements.clone(),
                sizes: self.placed_for.clone(),
                radius: self.radius,
                tilt: self.tilt,
                sized: self.sized,
            });
        }
        self.rearranged = true;
        self.arrange_all(s, now);
    }

    /// Whether "Reset" of the monitors' size has something to put back.
    #[cfg(feature = "preview")]
    pub fn can_reset_size(&self) -> bool {
        self.before_dev.is_some() || self.dev.size != clarity::MonitorSize::default()
    }

    /// "Reset": the size of new monitors as by default, and the monitors back where
    /// they stood before the first size of "For development" laid them out again: those
    /// still here (one with another resolution since, at the size of its pixels then,
    /// its neighbours making room). A display added in between stays where it was put,
    /// unless one put back would go into it or be seen over it: then it is placed again
    /// as a new one. Nothing else moves. `gaze`: where the head looks.
    #[cfg(feature = "preview")]
    pub fn reset_size(&mut self, s: &Settings, gaze: Vec3, now: Instant) {
        self.dev.size = clarity::MonitorSize::default();
        // Cinema shows its own view: the desk arrangement is not the one to put back.
        let Some(before) = self.before_dev.take().filter(|_| !self.cinema) else {
            self.sized = clarity::start_sizes(self.ppd, self.dev.size);
            return;
        };
        let mut larger = Vec::new();
        for (&id, &p) in &before.placements {
            let Some(at) = self.placements.get_mut(&id) else {
                continue;
            };
            *at = p;
            if let (Some(&was), Some(&now)) = (before.sizes.get(&id), self.placed_for.get(&id)) {
                *at = layout::refit(p, was, now);
                if was != now {
                    larger.push(id);
                }
            }
        }
        self.radius = before.radius;
        self.tilt = before.tilt;
        self.sized = before.sized;
        self.drop_holds();
        // Those back first, then those added since, out of their way. In order, so the
        // same every time.
        let (back, added): (Vec<_>, Vec<_>) = self
            .sizes
            .iter()
            .filter(|m| self.placements.contains_key(&m.0))
            .copied()
            .partition(|m| before.placements.contains_key(&m.0));
        larger.sort_unstable();
        let group = self.placed_group();
        let at = (self.center, self.tilt);
        let (wall, curve) = (s.preset == Preset::Wall, self.curve_radius(s));
        for id in larger {
            layout::make_room(&mut self.placements, &back, at, wall, &group, id, curve);
        }
        let in_the_way: Vec<DisplayKey> = added
            .iter()
            .filter(|&&(id, w, h)| {
                self.placements.get(&id).is_some_and(|p| {
                    layout::covers_any(&self.placements, &back, id, (w, h), p, (at, curve))
                })
            })
            .map(|m| m.0)
            .collect();
        for id in &in_the_way {
            self.placements.remove(id);
        }
        if !in_the_way.is_empty() {
            self.place_missing(s, gaze, now);
        }
        self.pc_clear_due = true;
        self.rearranged = true;
        self.save_layout();
        self.send_layout(now);
    }

    /// The monitors in the order to draw them, far from `head` to near, two at about
    /// one distance (a monitor glued over a row and that row) in the order they had,
    /// so where they overlap never flickers; one in a hand last. `hidden`: not drawn
    /// (asked to go). Kept in memory from frame to frame.
    pub fn order_drawing(
        &mut self,
        head: Vec3,
        hidden: impl Fn(DisplayKey) -> bool,
    ) -> &[(f32, DisplayKey)] {
        let mut order = std::mem::take(&mut self.draw_order);
        order.clear();
        let held = self.held;
        order.extend(
            self.streams
                .keys()
                // Gone from view as soon as asked to go; back if the PC does not remove it.
                .filter(|id| !hidden(**id))
                .filter_map(|id| {
                    let d = self.shown.get(id)?.position.distance(head);
                    let in_hand = held.contains(&Some(Thing::Display(*id)));
                    Some((if in_hand { -1.0 } else { d }, *id))
                }),
        );
        layout::draw_order(&mut order, &self.drawn);
        self.drawn.clear();
        self.drawn.extend(order.iter().map(|o| o.1));
        self.draw_order = order;
        &self.draw_order
    }

    /// Focus mode: monitors without the mouse (on `focus`, as the PC says) fade to a
    /// dim level, the one in a hand never.
    pub fn brighten(&mut self, s: &Settings, dt: f32, focus: Option<DisplayKey>) {
        for id in self.streams.keys() {
            let in_hand = self.held.contains(&Some(Thing::Display(*id)));
            let target = match focus {
                Some(f) if s.focus && f != *id && !in_hand => DIMMED,
                _ => 1.0,
            };
            let b = self.brightness.entry(*id).or_insert(1.0);
            let step = dt * 5.0;
            *b = if *b < target {
                (*b + step).min(target)
            } else {
                (*b - step).max(target)
            };
        }
    }
}
