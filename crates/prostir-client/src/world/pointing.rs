//! What is seen and pointed at: what a ray points at and what is looked at, as drawn (a
//! monitor still easing to its place is met where the person sees it), the monitor most
//! straight ahead of the head, and where a monitor stands as seen from the eye.
//!
//! These are methods of [`World`]. They only read the room; what the hands do with it is
//! in `grabs`.

use crate::ids::{DisplayKey, Target, Thing};
use crate::layout::{self, Hit, Placement, Ray};
use crate::settings::Settings;
use crate::ui;
use glam::{Quat, Vec2, Vec3};
use prostir_layout::m;

use super::{
    BUTTON_SIZE, KEYBOARD_ASPECT, Pickable, Seen, World, attach_height, panel_height, shown_at,
    wrist_menu_height,
};

impl World {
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
        let p = shown_at(&self.screens, id)?;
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
            .filter(|(id, _)| !self.is_window(**id) && self.streams(**id) && !hidden(**id))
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
}
