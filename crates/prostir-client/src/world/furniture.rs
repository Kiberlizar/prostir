//! The person's things in the room: the menu, the button that opens it, the keyboard
//! window and the palm menu, and where each of them is put.
//!
//! These are methods of [`World`]. The fields they work on are in `World` itself, in
//! the parent module.

use crate::ids::{DisplayKey, Thing};
use crate::layout;
use crate::layout::Placement;
use crate::settings::Settings;
use glam::Vec3;

use super::{ATTACH_GAP, ATTACH_WIDTH, BUTTON_SIZE, World, lying_flat, panel_width};

impl World {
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
