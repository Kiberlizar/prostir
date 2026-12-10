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
mod catalog;
mod grabs;
mod motion;
mod screens;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use glam::{Quat, Vec3};
use prostir_layout::desk::Spot;
use prostir_layout::m;
use prostir_layout::space::Face;
use prostir_proto::state::{ErrorCode, ReqId, Row};

use crate::clarity::{self, Dev, Quality};
use crate::ids::{DisplayKey, PcId, Thing};
use crate::layout::{self, Desk, Desktop, DesktopMemo, Hit, PixelSize, Placement};
use crate::pending::ProfileSwitch;
use crate::persist::Dirty;
use crate::settings::Settings;
use crate::ui;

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
/// Two of a piece scaled as one that cut into each other when first looked at in a
/// hold: how deep, and how wide the one held was then (see `World::unbent_first`).
type FirstCuts = BTreeMap<(DisplayKey, DisplayKey), (f32, f32)>;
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
}
