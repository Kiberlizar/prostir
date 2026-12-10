//! What the room keeps of the PCs and their streams: which PCs are in a session, the
//! displays each one lists, which streams show, and the desktop each PC is told.
//!
//! These are methods of [`World`]. The fields they work on are in `World` itself, in
//! the parent module.

use crate::ids::{DisplayKey, PcId, Thing};
use crate::layout::{DeskMap, Desktop, PixelSize};
use crate::persist::File;
use crate::settings::Settings;
use crate::{layout, physical};
use glam::Vec3;
use log::info;
use prostir_layout::desk::Spot;
use prostir_proto::state::{DisplayId, DisplayKind, DisplayState, Displays, ErrorCode, Row};
use std::ops::Bound;
use std::time::Instant;

use super::{ARRANGE_AFTER, Kind, Listed, PcView, World, here, listed, stream, streams, window};

impl World {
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

    pub(super) fn main(&self) -> Option<&PcView> {
        self.pcs.get(&self.pc()?)
    }

    fn main_mut(&mut self) -> Option<&mut PcView> {
        let pc = self.pc()?;
        self.pcs.get_mut(&pc)
    }

    /// PC `pc` is in a session and said its list in it.
    pub(super) fn has_list(&self, pc: PcId) -> bool {
        self.pcs.get(&pc).is_some_and(|v| v.has_list)
    }

    /// A window panel.
    pub fn is_window(&self, id: DisplayKey) -> bool {
        window(&self.screens, id)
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
        stream(&self.screens, id).is_some()
    }

    /// The streams of every PC together that show, and the monitor being added (once
    /// its stream shows, it is one of those): what the headset's limit of streams at
    /// once (`Caps::streams_max`) counts.
    pub fn streams_taken(&self) -> usize {
        let adding = self
            .adding
            .as_ref()
            .is_some_and(|a| a.id.is_none_or(|id| !self.streams(id)));
        streams(&self.screens).count() + usize::from(adding)
    }

    /// The displays of PC `pc` whose streams show.
    pub fn streams_of(&self, pc: PcId) -> impl Iterator<Item = DisplayKey> + '_ {
        streams(&self.screens)
            .map(|(id, _)| id)
            .filter(move |k| k.pc == pc)
    }

    /// The window panels whose streams show, with their sizes in pixels (by their keys).
    pub fn windows(&self) -> impl Iterator<Item = (DisplayKey, PixelSize)> + '_ {
        streams(&self.screens).filter(|(id, _)| self.is_window(*id))
    }

    /// The monitors left to right: in the PC's order, unknown ones at the end, with
    /// their stream sizes.
    pub fn monitors(&self) -> &[(DisplayKey, u32, u32)] {
        &self.lineup
    }

    /// Why display `id` sends no pictures for a while, as the PC says (`Paused`): it
    /// keeps its place and its last picture.
    pub fn paused(&self, id: DisplayKey) -> Option<ErrorCode> {
        listed(&self.screens, id).and_then(|l| l.paused)
    }

    /// The main PC's own displays shown, whether their streams show yet or not, with
    /// their sizes (the stream's, else the list's) and where each is on its desktop:
    /// the group they make is one whichever of their streams came first
    /// (plans/pc-display-placement.md, section 4).
    pub(super) fn physical_shown(&self) -> Vec<layout::Physical<DisplayKey>> {
        self.physical()
            .iter()
            .filter_map(|&(id, desk)| {
                let (w, h) = stream(&self.screens, id)
                    .or_else(|| listed(&self.screens, id).map(|l| l.size))?;
                Some((id, w, h, desk))
            })
            .collect()
    }

    /// Of the main PC's own displays shown, those whose streams do not show yet: they
    /// take their places in the group once they do.
    pub(super) fn physical_waiting(&self) -> impl Iterator<Item = DisplayKey> + '_ {
        self.physical()
            .iter()
            .map(|p| p.0)
            .filter(|id| !self.streams(*id))
    }

    /// The monitors and the PC's own displays kept left to right again, after what they
    /// are made of changed (nothing is allocated once their buffers are large enough).
    fn relist(&mut self) {
        self.lineup.clear();
        for view in self.pcs.values() {
            for &id in &view.order {
                if let Some((w, h)) = stream(&self.screens, id) {
                    self.lineup.push((id, w, h));
                }
            }
        }
        let known = self.lineup.len();
        for (id, (w, h)) in streams(&self.screens) {
            if listed(&self.screens, id).is_some_and(|l| l.kind == Kind::Monitor)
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
        let screens = &self.screens;
        if let Some(view) = main.and_then(|pc| self.pcs.get(&pc)) {
            for (id, _) in &view.physical {
                if let Some((w, h)) = stream(screens, *id) {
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
                if let Some((w, h)) = stream(screens, *id) {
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
        // Its list and its streams went with the connection (the app drops their
        // decoders): none of its displays is here.
        self.screens.retain(|k, _| k.pc != pc);
        self.switch = None;
        self.relist();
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
        for (k, screen) in &self.screens {
            let was = screen
                .listed
                .filter(|l| k.pc == pc && l.kind != Kind::Physical);
            if was.is_some() && displays.get(k.id).is_none() {
                self.gone.push(*k);
            }
        }
        // Listed anew: a display the list leaves out is here only while its stream
        // stays (see above).
        for (_, screen) in self.screens.iter_mut().filter(|(k, _)| k.pc == pc) {
            screen.listed = None;
        }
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
            here(&mut self.screens, &self.placements, key(d.id)).listed = Some(Listed {
                kind,
                size,
                failed,
                paused,
            });
        }
        self.screens.retain(|_, screen| !screen.gone());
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
            self.placed_for.remove(id);
            // What it was allowed to be seen into one of the PC's own displays.
            self.pc_base.retain(|a| a.0 != *id && a.1 != *id);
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
        // What a hand held of them is let go, with what it carried and how it took it;
        // what goes along with the other hand's is without them.
        let gone = &self.gone;
        for grab in &mut self.grabs {
            grab.group.retain(|f| !gone.contains(f));
            grab.same_size.retain(|f| !gone.contains(f));
        }
        for slot in 0..self.grabs.len() {
            let gone = |d: DisplayKey| self.gone.contains(&d);
            if self.grabs[slot]
                .held
                .and_then(Thing::display)
                .is_some_and(gone)
            {
                self.free_hand(slot);
            }
        }
        if self.resizing.is_some_and(|r| self.gone.contains(&r)) {
            self.resizing = None;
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
            streams(&self.screens)
                .map(|(id, _)| id)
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
        here(&mut self.screens, &self.placements, id).stream = Some(size);
        self.relist();
        self.stream_shown(id, s, head, now);
    }

    /// The stream of display `id` ended; the display keeps its place (only the list
    /// says it is gone).
    pub fn stream_ended(&mut self, id: DisplayKey) {
        let Some(screen) = self.screens.get_mut(&id) else {
            return;
        };
        if screen.stream.take().is_some() {
            if screen.gone() {
                self.screens.remove(&id);
            }
            self.relist();
        }
    }

    /// A stream of display `id` shows: it gets its place.
    fn stream_shown(&mut self, id: DisplayKey, s: &Settings, head: (Vec3, Vec3), now: Instant) {
        let Some(kind) = listed(&self.screens, id).map(|l| l.kind) else {
            return;
        };
        let size = stream(&self.screens, id);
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

    // ---- The desktop of the PC ----

    /// Tells the PC how the monitors stand around the user (rows, left to right), so
    /// the desktop's arrangement matches: the mouse leaves a monitor where the next
    /// one is, sideways, up or down. Only an arrangement that held for
    /// [`ARRANGE_AFTER`], and only when it changed (see [`World::take_arrange`]).
    pub(super) fn send_layout(&mut self, now: Instant) {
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
            screens,
            center,
            tilt,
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
        let shows = |id: &DisplayKey| stream(screens, *id).is_some();
        let due = |id: &DisplayKey| shows(id) || listed(screens, *id).is_some_and(|l| !l.failed);
        let complete = view.order.iter().any(shows)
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
                .filter(|id| listed(screens, *id).is_some_and(|l| l.kind == Kind::Monitor)),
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
        if curve.is_none() && self.curved_for.is_none() {
            // Flat, and put apart as flat: which displays there were is asked again only
            // once curved, which differs from this anyway.
            self.curved_among.clear();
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
    pub(super) fn carried(&self) -> bool {
        self.grabs
            .iter()
            .any(|g| g.held.is_some_and(|t| t.display().is_some()))
            || self.resizing.is_some()
    }

    /// The rows the main PC's desktop is laid out by, by id: those last sent, or those
    /// a profile switched to was saved with until its desktop is sent (see
    /// `rows_from`). Their neighbours stay neighbours until clearly moved apart
    /// (`rows::rows_of`).
    pub(super) fn sent_rows(&self) -> &[Vec<DisplayKey>] {
        self.main()
            .and_then(|v| v.sent_layout.as_ref())
            .map_or(&[], |d| &d.rows)
    }

    /// A profile switched to is another arrangement: its rows are those it was saved
    /// with (by the PC's numbers now), or, for a profile without them, start afresh
    /// (see `layout::Desktop::history`).
    pub(super) fn rows_from(&mut self, rows: Vec<Vec<DisplayKey>>) {
        if let Some(view) = self.main_mut() {
            view.sent_layout = Desktop::history(rows);
            view.pending_layout = None;
        }
    }
}
