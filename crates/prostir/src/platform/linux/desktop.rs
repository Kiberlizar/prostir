//! The desktop Prostir adds monitors to, picked once when a session starts: KDE Plasma
//! (KWin streams its outputs itself, see `kde/`), GNOME (Mutter streams them, see
//! `gnome/`), Hyprland or Sway (headless outputs captured with wlr-screencopy, see
//! `hyprland/`, `sway/` and `wlroots/`).
//!
//! Hyprland and Sway are asked first: some sessions of Sway say they are KDE
//! (`XDG_CURRENT_DESKTOP=KDE`). GNOME is the session that says so
//! (`XDG_CURRENT_DESKTOP`, Ubuntu's `ubuntu:GNOME` too) with Mutter on its bus, or one
//! that names no desktop with Mutter there: a session that names another (KDE on a bus
//! a GNOME session shares) is not taken for GNOME. KDE is what is tried when nothing
//! else is found.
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
    } else if is_gnome(
        &std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default(),
        gnome::running,
    ) {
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

/// Whether the session is GNOME's: it says so, or names no desktop; and Mutter is on
/// the session bus (`mutter_on_bus`, asked only then).
fn is_gnome(desktops: &str, mutter_on_bus: impl FnOnce() -> bool) -> bool {
    let named: Vec<&str> = desktops.split(':').filter(|d| !d.is_empty()).collect();
    let says = named.is_empty() || named.iter().any(|d| d.eq_ignore_ascii_case("GNOME"));
    says && mutter_on_bus()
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
    fn gnome_is_the_session_that_says_so() {
        assert!(is_gnome("GNOME", || true));
        assert!(is_gnome("ubuntu:GNOME", || true));
        assert!(
            is_gnome("", || true),
            "no desktop named: Mutter on the bus decides"
        );
        assert!(!is_gnome("GNOME", || false));
        assert!(
            !is_gnome("KDE", || panic!("not asked")),
            "a KDE session on a bus GNOME shares"
        );
        assert!(!is_gnome("sway", || panic!("not asked")));
    }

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
