//! The desktop Prostir adds monitors to, picked once when a session starts: KDE Plasma
//! (KWin streams its outputs itself, see `kde/`), GNOME (Mutter streams them, see
//! `gnome/`), Hyprland or Sway (headless outputs captured with wlr-screencopy, see
//! `hyprland/`, `sway/` and `wlroots/`).
//!
//! Hyprland and Sway are asked first: some sessions of Sway say they are KDE
//! (`XDG_CURRENT_DESKTOP=KDE`). GNOME is found by Mutter's names on the session bus
//! (Ubuntu says `ubuntu:GNOME`), and KDE is what is tried when nothing else is found.
//! Wayfire and labwc are told apart, to say they are not supported yet.

use anyhow::Result;
use log::info;

use super::gnome::{self, Gnome};
use super::hyprland::{self, Hyprland};
use super::kde::Kde;
use super::sway::{self, Sway};
use crate::i18n;
use crate::platform::{Desktop, GpuDevices, Unusable};

/// Connects to the desktop this session runs in (and clears what a crashed run left
/// on it); its outputs share the graphics devices of `gpu`.
pub fn connect(gpu: &GpuDevices) -> Result<Box<dyn Desktop>> {
    if hyprland::running() {
        info!("desktop: Hyprland");
        Ok(Box::new(Hyprland::connect(gpu.clone())))
    } else if sway::running() {
        info!("desktop: Sway");
        Ok(Box::new(Sway::connect(gpu.clone())?))
    } else if gnome::running() {
        info!(
            "desktop: GNOME ({})",
            std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default()
        );
        Ok(Box::new(Gnome::connect(gpu.clone())?))
    } else if let Some(desktop) = not_yet(
        &std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default(),
        std::env::var_os("WAYFIRE_SOCKET").is_some(),
        std::env::var_os("LABWC_PID").is_some(),
    ) {
        info!("desktop: {desktop}, not supported yet");
        Err(anyhow::Error::new(Unusable(i18n::f(
            "pc-desktop-not-supported-yet",
            &[("desktop", desktop.into())],
        ))))
    } else {
        Ok(Box::new(Kde::connect(gpu.clone())?))
    }
}

/// A wlroots desktop Prostir does not support yet (Wayfire, labwc), as its session says
/// it (`XDG_CURRENT_DESKTOP`, or the variable it gives its programs): said plainly,
/// rather than trying KDE's way.
fn not_yet(desktops: &str, wayfire: bool, labwc: bool) -> Option<&'static str> {
    let named = |n: &str| desktops.split(':').any(|d| d.eq_ignore_ascii_case(n));
    if wayfire || named("Wayfire") {
        Some("Wayfire")
    } else if labwc || named("labwc") {
        Some("labwc")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wayfire_and_labwc_are_named_not_tried_as_kde() {
        assert_eq!(not_yet("Wayfire", false, false), Some("Wayfire"));
        assert_eq!(not_yet("labwc:wlroots", false, false), Some("labwc"));
        assert_eq!(not_yet("", true, false), Some("Wayfire"));
        assert_eq!(not_yet("", false, true), Some("labwc"));
        assert_eq!(not_yet("KDE", false, false), None);
        assert_eq!(not_yet("sway", false, false), None);
    }
}
