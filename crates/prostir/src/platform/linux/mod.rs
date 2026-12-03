//! Linux: KDE Plasma, GNOME, Hyprland or Sway, picked at run time.

pub mod audio;
pub mod autostart;
mod desktop;
pub mod dialogs;
mod gnome;
mod hyprland;
mod input;
mod kde;
pub mod notifications;
mod pipewire;
mod screenshot;
pub mod sound_source;
mod sway;
mod system;
pub mod tray;
mod usb;
mod wlroots;

pub use desktop::connect;
pub use screenshot::{has_picture, screenshot_dir, screenshot_path};
pub use system::{cache_home, encoder_drivers};
pub use system::{
    clean_up_after_crash, config_home, give_memory_back, hostname, import_session_environment,
    local_addresses, notice_mark, run, run_until, serving, single_instance, watcher,
};
pub use usb::{drop_adb_reverse, keep_adb_reverse, usb_waiting};

/// Whether a connector is a laptop's own panel.
fn is_panel(connector: &str) -> bool {
    ["eDP", "LVDS", "DSI"]
        .iter()
        .any(|p| connector.starts_with(p))
}

/// Whether output `name` is virtual (Prostir's on KDE or Hyprland, or KWin's for
/// another program), not a display of the PC.
fn named_virtual(name: &str) -> bool {
    name.starts_with("Virtual-") || name.starts_with(hyprland::PREFIX)
}

/// Premultiplied RGBA made straight, in place (a clear pixel stays all 0).
fn straighten(rgba: &mut [u8]) {
    for p in rgba.as_chunks_mut::<4>().0 {
        let a = u16::from(p[3]);
        for c in &mut p[..3] {
            *c = (u16::from(*c) * 255 + a / 2)
                .checked_div(a)
                .map_or(0, |v| v.min(255) as u8);
        }
    }
}
