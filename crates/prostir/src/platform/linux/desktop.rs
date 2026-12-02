//! The desktop Prostir adds monitors to, picked once when a session starts: KDE Plasma
//! (KWin streams its outputs itself, see `kde/`), Hyprland or Sway (headless outputs
//! captured with wlr-screencopy, see `hyprland/`, `sway/` and `wlroots/`).
//!
//! Hyprland and Sway are asked first: some sessions of Sway say they are KDE
//! (`XDG_CURRENT_DESKTOP=KDE`), and KDE is what is tried when nothing else is found.

use anyhow::Result;
use log::info;

use super::hyprland::{self, Hyprland};
use super::kde::Kde;
use super::sway::{self, Sway};
use crate::platform::{Desktop, GpuDevices};

/// Connects to the desktop this session runs in (and clears what a crashed run left
/// on it); its outputs share the graphics devices of `gpu`.
pub fn connect(gpu: &GpuDevices) -> Result<Box<dyn Desktop>> {
    if hyprland::running() {
        info!("desktop: Hyprland");
        Ok(Box::new(Hyprland::connect(gpu.clone())))
    } else if sway::running() {
        info!("desktop: Sway");
        Ok(Box::new(Sway::connect(gpu.clone())?))
    } else {
        Ok(Box::new(Kde::connect(gpu.clone())?))
    }
}
