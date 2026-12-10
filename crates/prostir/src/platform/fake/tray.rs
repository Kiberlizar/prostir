//! A tray without an icon: a test "clicks" its items by writing their names, one a
//! line, to `$XDG_RUNTIME_DIR/fake-tray` (`forget`, `recenter`, `settings`, `pair`,
//! `pair stop`, `autostart on`, `autostart off`, `quit`, `sharp on`, `sharp off`,
//! `quality 15`, `quality 50`, `allow input`; `activate`: a click on the icon itself), which is
//! read and removed once written.

use crate::events::EventSink;
use crate::platform::{TrayCommand, TrayStatus};

#[derive(Clone)]
pub struct Handle;

/// The key of the headset the tray asks about, as last shown (its item names it).
static ASKING: std::sync::Mutex<Option<[u8; 32]>> = std::sync::Mutex::new(None);

pub fn spawn(events: EventSink) -> Option<Handle> {
    super::watch_file("fake-tray", move |text| {
        for item in text.lines() {
            let command = match item.trim() {
                "forget" => TrayCommand::ForgetHeadsets,
                "recenter" => TrayCommand::Headset(prostir_proto::request::Asked::Known(
                    prostir_proto::request::Command::Recenter,
                )),
                "settings" => TrayCommand::ShowSettings,
                // A click on the icon itself.
                "activate" => TrayCommand::clicked(),
                "pair" => TrayCommand::PairNewHeadset,
                "pair stop" => TrayCommand::StopPairing,
                "quit" => TrayCommand::Quit,
                "autostart on" => TrayCommand::SetAutostart(true),
                "autostart off" => TrayCommand::SetAutostart(false),
                "sharp on" => TrayCommand::SetSharp(true),
                "sharp off" => TrayCommand::SetSharp(false),
                "quality 15" => TrayCommand::SetBitrate(15),
                "quality 50" => TrayCommand::SetBitrate(50),
                // The headset the tray asks about as it was last shown.
                "allow input" => {
                    let asking = *ASKING.lock().unwrap();
                    let Some(key) = asking else {
                        log::warn!("fake tray: no headset is asked about");
                        continue;
                    };
                    TrayCommand::AllowInput(key)
                }
                other => {
                    log::warn!("fake tray: no item {other:?}");
                    continue;
                }
            };
            log::info!("fake tray: {item}");
            if !events.tray(command) {
                return false;
            }
        }
        true
    })
    .then_some(Handle)
}

/// What the tray would show, in the log for the tests.
#[expect(
    clippy::needless_pass_by_value,
    reason = "the same signature as the real tray's, which keeps the status"
)]
pub fn set_status(_handle: Option<&Handle>, status: TrayStatus) {
    log::info!(
        "fake tray: {} other headset(s), microphone denied: {}, encoding: {}, desktop: {}",
        status.others,
        status.mic_denied,
        status.encoding.as_deref().unwrap_or("as it should"),
        if status.desktop_stuck {
            "not responding"
        } else {
            "fine"
        }
    );
    *ASKING.lock().unwrap() = status.input_ask.as_ref().map(|(key, _)| *key);
    if let Some((_, name)) = &status.input_ask {
        log::info!("fake tray: allow {name} the mouse and keyboard?");
    }
}

pub fn set_battery(_handle: Option<&Handle>, _battery: Option<(u8, bool)>) {}

pub fn set_settings(_handle: Option<&Handle>, _bitrate: u32, _sharp: bool, _counting: bool) {}

pub fn set_pairing(_handle: Option<&Handle>, _code: Option<String>) {}
