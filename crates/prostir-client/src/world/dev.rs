//! The choices of "For development": what the headset's pixels per degree are where its
//! model is known, and the size new monitors are made at. Another size lays the monitors
//! out again, and "Reset" puts them back where they stood.
//!
//! These are methods of [`World`]. The fields they work on are in `World` itself, in
//! the parent module.

use crate::clarity::Dev;
#[cfg(feature = "preview")]
use crate::ids::DisplayKey;
#[cfg(feature = "preview")]
use crate::settings::{Preset, Settings};
#[cfg(feature = "preview")]
use crate::{clarity, layout};
#[cfg(feature = "preview")]
use glam::Vec3;
#[cfg(feature = "preview")]
use std::time::Instant;

#[cfg(feature = "preview")]
use super::BeforeDev;
use super::World;

impl World {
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
}
