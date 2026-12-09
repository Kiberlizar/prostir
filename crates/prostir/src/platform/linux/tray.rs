//! System tray icon (StatusNotifierItem): connection status, video quality,
//! start with the session, quit.

use crate::i18n::t;
use std::path::PathBuf;
use std::sync::LazyLock;

use ksni::blocking::TrayMethods;
use ksni::menu::{CheckmarkItem, RadioGroup, RadioItem, StandardItem, SubMenu};
use ksni::{MenuItem, ToolTip};
use log::warn;

use crate::events::EventSink;
use crate::platform::linux::autostart;
use crate::platform::linux::system::DataDirs;
use crate::platform::{TrayCommand as Command, TrayStatus as Status};
use prostir_proto::request::{Asked, Command as HeadsetCommand};

/// Asks the headset to do `command`, from the tray.
fn ask(tray: &Tray, command: HeadsetCommand) {
    tray.commands.tray(Command::Headset(Asked::Known(command)));
}

/// Video quality presets offered in the menu, Mbit/s per monitor.
const QUALITIES: [(u32, &str); 3] = [
    (15, "pc-tray-quality-economy"),
    (30, "pc-tray-quality-normal"),
    (50, "pc-tray-quality-high"),
];

/// The items of the quality menu, and the one checked: a quality none of them has
/// (chosen in the headset, or with `prostir ctl`) is an item of its own, so the menu
/// never shows another one; none is checked before the quality is known (0).
fn qualities(bitrate: u32) -> (usize, Vec<String>) {
    let mut labels: Vec<String> = QUALITIES.iter().map(|(_, id)| t(id).into()).collect();
    let selected = match QUALITIES.iter().position(|(m, _)| *m == bitrate) {
        Some(i) => i,
        None if bitrate == 0 => labels.len(),
        None => {
            labels.push(crate::i18n::count("pc-quality-custom", bitrate as usize));
            labels.len() - 1
        }
    };
    (selected, labels)
}

pub struct Tray {
    status: Status,
    /// Code to type in the headset, while pairing.
    pairing_code: Option<String>,
    /// The settings shown (the main loop says when they change).
    bitrate: u32,
    sharp: bool,
    counting: bool,
    /// The headset's battery: percent, charging.
    battery: Option<(u8, bool)>,
    /// The `icons` directory the app's icon was found under when the tray started
    /// (see [`icons_dir`]).
    icons: Option<PathBuf>,
    commands: EventSink,
}

pub type Handle = ksni::blocking::Handle<Tray>;

/// Shows the tray icon; `None` when the desktop has no tray.
pub fn spawn(commands: EventSink) -> Option<Handle> {
    // Rewritten on each start, so it names this install's program even after an
    // upgrade moved it (a Nix store path, say).
    autostart::refresh();
    let tray = Tray {
        status: Status::default(),
        pairing_code: None,
        bitrate: 0,
        sharp: false,
        counting: false,
        battery: None,
        icons: icons_dir(&DataDirs::here()),
        commands,
    };
    tray.spawn()
        .inspect_err(|e| warn!("no system tray, running without an icon: {e}"))
        .ok()
}

/// Updates what the tray shows.
pub fn set_status(handle: Option<&Handle>, status: Status) {
    if let Some(h) = handle {
        h.update(|t| t.status = status);
    }
}

/// The headset's battery as it last reported it (`None`: no headset).
pub fn set_battery(handle: Option<&Handle>, battery: Option<(u8, bool)>) {
    if let Some(h) = handle {
        h.update(|t| t.battery = battery);
    }
}

/// The settings to show: quality, the text preset, the counter.
pub fn set_settings(handle: Option<&Handle>, bitrate: u32, sharp: bool, counting: bool) {
    if let Some(h) = handle {
        h.update(|t| {
            t.bitrate = bitrate;
            t.sharp = sharp;
            t.counting = counting;
        });
    }
}

/// Shows (or hides) the pairing code in the tray.
pub fn set_pairing(handle: Option<&Handle>, code: Option<String>) {
    if let Some(h) = handle {
        h.update(|t| t.pairing_code = code);
    }
}

/// The label of an on/off item. Plasma draws a checkbox; GTK menus (Waybar's tray)
/// often draw nothing for an unchecked item, so there the state goes into the text.
fn with_state(label: &str, on: bool) -> String {
    let plasma = std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.contains("KDE"));
    if plasma {
        label.to_owned()
    } else {
        let state = if on { "on" } else { "off" };
        crate::i18n::f(
            "pc-tray-with-state",
            &[("label", label.into()), ("state", state.into())],
        )
    }
}

/// The line that shows the code to type in the headset.
fn pairing_code_line(code: &str) -> String {
    crate::i18n::f("pc-tray-pairing-code", &[("code", code.into())])
}

/// The `icons` directory under which the app's icon is installed (see
/// `scripts/install.sh`), the first of the XDG data directories `dirs` that has it
/// (the Nix package puts it under its own `share`, which only `XDG_DATA_DIRS` names).
fn icons_dir(dirs: &DataDirs) -> Option<PathBuf> {
    dirs.all()
        .map(|d| d.join("icons"))
        .find(|icons| icons.join("hicolor/scalable/apps/prostir.svg").exists())
}

/// The app's icon itself, for a panel that cannot find it by its name (not installed,
/// or installed after the session started, which reads the icon themes once): the
/// pictures `packaging/prostir.svg` gives at 32 and 64 pixels, as ARGB in network
/// byte order (straight alpha). Made again, for N of 32 and 64, with
/// `rsvg-convert -w N -h N packaging/prostir.svg | magick png:- -depth 8 rgba:- |
/// python3 -c 'import sys; d = sys.stdin.buffer.read(); sys.stdout.buffer.write(bytes(b
/// for i in range(0, len(d), 4) for b in (d[i + 3], *d[i:i + 3])))' >
/// crates/prostir/assets/prostir-N.argb`.
///
/// Made once: ksni asks for them on every update of the tray, to see whether they
/// changed. Its trait gives them by value, so each update still copies them (20 KiB).
static ICON_PIXMAP: LazyLock<Vec<ksni::Icon>> = LazyLock::new(|| {
    [
        (32, &include_bytes!("../../../assets/prostir-32.argb")[..]),
        (64, &include_bytes!("../../../assets/prostir-64.argb")[..]),
    ]
    .into_iter()
    .map(|(side, data)| ksni::Icon {
        width: side,
        height: side,
        data: data.to_vec(),
    })
    .collect()
});

impl Tray {
    fn status_line(&self) -> String {
        match self.status.connected {
            Some(_) if self.status.paused => t("pc-tray-headset-taken-off-streaming-paused").into(),
            Some(via) => crate::i18n::f("pc-tray-headset-connected", &[("via", via.into())]),
            None => t("pc-tray-waiting-for-the-headset").into(),
        }
    }

    fn monitors_line(&self) -> String {
        let id = if self.status.mirror {
            "pc-tray-virtual-monitors-mirror"
        } else {
            "pc-tray-virtual-monitors"
        };
        match self.status.monitors {
            0 => t("pc-tray-no-virtual-monitors").into(),
            n => crate::i18n::f(id, &[("n", n.into())]),
        }
    }
}

impl ksni::Tray for Tray {
    fn id(&self) -> String {
        "prostir".into()
    }

    fn title(&self) -> String {
        "Prostir".into()
    }

    /// The app icon's name when it is installed; otherwise none, and the panel shows
    /// the picture sent with it ([`ICON_PIXMAP`]).
    fn icon_name(&self) -> String {
        if self.icons.is_some() {
            "prostir".into()
        } else {
            String::new()
        }
    }

    /// Where the icon was found, so a panel whose own search does not reach there
    /// (it read the icon themes before the icon was installed, or it runs with
    /// another `XDG_DATA_DIRS`, as Prostir started by the user's systemd may) still
    /// finds it by its name.
    fn icon_theme_path(&self) -> String {
        self.icons
            .as_deref()
            .and_then(|d| d.to_str())
            .unwrap_or_default()
            .to_owned()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        ICON_PIXMAP.clone()
    }

    /// A click on the icon (a double click where the panel says so): the settings
    /// window opens or comes forward; the menu keeps its own item too.
    fn activate(&mut self, _x: i32, _y: i32) {
        self.commands.tray(Command::clicked());
    }

    fn status(&self) -> ksni::Status {
        // Always visible (a passive icon hides in Plasma's overflow, and a fresh install
        // would show no sign of running at all); a code to read asks for attention.
        if self.pairing_code.is_some() {
            ksni::Status::NeedsAttention
        } else {
            ksni::Status::Active
        }
    }

    fn tool_tip(&self) -> ToolTip {
        ToolTip {
            title: format!("Prostir {}", env!("CARGO_PKG_VERSION")),
            description: match &self.pairing_code {
                Some(code) => pairing_code_line(code),
                None => format!("{}\n{}", self.status_line(), self.monitors_line()),
            },
            ..Default::default()
        }
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let (selected, qualities) = qualities(self.bitrate);
        // The quality of large monitors over USB, while it is not chosen.
        let usb_large = self.status.usb_large.map(|mbit| {
            StandardItem {
                label: crate::i18n::count("pc-tray-quality-usb-large", mbit as usize),
                enabled: false,
                ..Default::default()
            }
            .into()
        });
        let mut items: Vec<MenuItem<Self>> = Vec::new();
        if let Some(code) = &self.pairing_code {
            items.push(
                StandardItem {
                    label: pairing_code_line(code),
                    enabled: false,
                    ..Default::default()
                }
                .into(),
            );
            items.push(MenuItem::Separator);
        }
        if let Some((key, name)) = &self.status.input_ask {
            let key = *key;
            items.push(
                StandardItem {
                    label: crate::i18n::f("pc-tray-allow-input", &[("name", name.as_str().into())]),
                    activate: Box::new(move |tray: &mut Self| {
                        tray.commands.tray(Command::AllowInput(key));
                    }),
                    ..Default::default()
                }
                .into(),
            );
            items.push(MenuItem::Separator);
        }
        items.extend([
            StandardItem {
                label: self.status_line(),
                enabled: false,
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: self.monitors_line(),
                enabled: false,
                ..Default::default()
            }
            .into(),
        ]);
        if self.status.others > 0 {
            items.push(
                StandardItem {
                    label: crate::i18n::f(
                        "pc-tray-other-headsets",
                        &[("n", self.status.others.into())],
                    ),
                    enabled: false,
                    ..Default::default()
                }
                .into(),
            );
        }
        if self.status.desktop_stuck {
            items.push(
                StandardItem {
                    label: t("pc-tray-the-desktop-does-not-respond").into(),
                    enabled: false,
                    ..Default::default()
                }
                .into(),
            );
        }
        if self.status.desktop_unusable {
            items.push(
                StandardItem {
                    label: t("pc-tray-no-access-to-the-desktop").into(),
                    enabled: false,
                    ..Default::default()
                }
                .into(),
            );
        }
        if let Some(encoding) = &self.status.encoding {
            items.push(
                StandardItem {
                    label: encoding.clone(),
                    enabled: false,
                    ..Default::default()
                }
                .into(),
            );
        }
        if self.status.mic_denied {
            items.push(
                StandardItem {
                    label: t("pc-tray-headset-microphone-no-permission").into(),
                    enabled: false,
                    ..Default::default()
                }
                .into(),
            );
        }
        if let Some((percent, charging)) = self.battery {
            items.push(
                StandardItem {
                    label: crate::i18n::f(
                        if charging {
                            "pc-tray-headset-battery-charging"
                        } else {
                            "pc-tray-headset-battery"
                        },
                        &[("percent", percent.into())],
                    ),
                    enabled: false,
                    ..Default::default()
                }
                .into(),
            );
        }
        if self.status.connected.is_some() {
            items.push(
                StandardItem {
                    label: t("pc-tray-bring-the-monitors-in-front").into(),
                    activate: Box::new(|tray: &mut Self| ask(tray, HeadsetCommand::Recenter)),
                    ..Default::default()
                }
                .into(),
            );
        }
        // The headset owns "No limits": without one connected there is nothing to
        // switch.
        let no_limits = self.status.no_limits;
        items.push(
            CheckmarkItem {
                label: with_state(t("pc-tray-no-limits"), no_limits == Some(true)),
                checked: no_limits == Some(true),
                enabled: no_limits.is_some(),
                activate: Box::new(|tray: &mut Self| {
                    if let Some(on) = tray.status.no_limits {
                        ask(tray, HeadsetCommand::NoLimits { on: !on });
                    }
                }),
                ..Default::default()
            }
            .into(),
        );
        items.extend([
            MenuItem::Separator,
            SubMenu {
                label: t("pc-tray-video-quality").into(),
                submenu: std::iter::once(
                    RadioGroup {
                        selected,
                        // The item of a quality of its own changes nothing.
                        select: Box::new(|tray: &mut Self, i| {
                            if let Some((mbps, _)) = QUALITIES.get(i) {
                                tray.commands.tray(Command::SetBitrate(*mbps));
                            }
                        }),
                        options: qualities
                            .into_iter()
                            .map(|label| RadioItem {
                                label,
                                ..Default::default()
                            })
                            .collect(),
                    }
                    .into(),
                )
                .chain(usb_large)
                .collect(),
                ..Default::default()
            }
            .into(),
            CheckmarkItem {
                label: with_state(t("pc-tray-sharper-text-about-2-ms-more"), self.sharp),
                checked: self.sharp,
                activate: Box::new(|tray: &mut Self| {
                    tray.commands.tray(Command::SetSharp(!tray.sharp));
                }),
                ..Default::default()
            }
            .into(),
            CheckmarkItem {
                label: with_state(t("pc-tray-count-this-pc-among-users"), self.counting),
                checked: self.counting,
                visible: crate::usage::possible(),
                activate: Box::new(|tray: &mut Self| {
                    tray.commands.tray(Command::SetCounting(!tray.counting));
                }),
                ..Default::default()
            }
            .into(),
            CheckmarkItem {
                label: t("pc-tray-start-with-the-system").into(),
                checked: autostart::enabled(),
                // Hyprland (without uwsm) and Sway ignore XDG autostart: their own config
                // starts Prostir (on Sway the socket too, where systemd has the session).
                visible: autostart::available(),
                // The control loop sets it and keeps the choice (never turned on again).
                activate: Box::new(|tray: &mut Self| {
                    tray.commands
                        .tray(Command::SetAutostart(!autostart::enabled()));
                }),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: t("pc-tray-settings").into(),
                icon_name: "configure".into(),
                activate: Box::new(|tray: &mut Self| {
                    tray.commands.tray(Command::ShowSettings);
                }),
                ..Default::default()
            }
            .into(),
            if self.status.pairing {
                StandardItem {
                    label: t("pc-tray-stop-pairing").into(),
                    activate: Box::new(|tray: &mut Self| {
                        tray.commands.tray(Command::StopPairing);
                    }),
                    ..Default::default()
                }
            } else {
                StandardItem {
                    label: t("pc-tray-pair-a-new-headset").into(),
                    activate: Box::new(|tray: &mut Self| {
                        tray.commands.tray(Command::PairNewHeadset);
                    }),
                    ..Default::default()
                }
            }
            .into(),
            StandardItem {
                label: t("pc-tray-forget-paired-headsets").into(),
                activate: Box::new(|tray: &mut Self| {
                    tray.commands.tray(Command::ForgetHeadsets);
                }),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: format!("Prostir {}", env!("CARGO_PKG_VERSION")),
                enabled: false,
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: t("pc-tray-quit").into(),
                icon_name: "application-exit".into(),
                activate: Box::new(|tray: &mut Self| {
                    tray.commands.tray(Command::Quit);
                }),
                ..Default::default()
            }
            .into(),
        ]);
        items
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The icon is found under `XDG_DATA_HOME` and under every entry of
    /// `XDG_DATA_DIRS` (the Nix package puts it under its own `share`), and not where
    /// it is not.
    #[test]
    fn the_icon_is_found_in_every_xdg_data_directory() {
        let root = std::env::temp_dir().join(format!("prostir-tray-icon-{}", std::process::id()));
        let (first, second, home) = (root.join("first"), root.join("second"), root.join("home"));
        for d in [&first, &second, &home] {
            std::fs::create_dir_all(d).unwrap();
        }
        let apps = second.join("icons/hicolor/scalable/apps");
        std::fs::create_dir_all(&apps).unwrap();
        std::fs::write(apps.join("prostir.svg"), "<svg/>").unwrap();
        let dirs = std::env::join_paths([&first, &second]).unwrap();
        let empty = std::env::join_paths([&first]).unwrap();

        let found = icons_dir(&DataDirs::of(Some(home.as_os_str()), None, Some(&dirs)));
        let own = icons_dir(&DataDirs::of(
            Some(home.as_os_str()),
            Some(second.as_os_str()),
            Some(&empty),
        ));
        let nowhere = icons_dir(&DataDirs::of(
            Some(home.as_os_str()),
            Some(first.as_os_str()),
            Some(&empty),
        ));
        std::fs::remove_dir_all(&root).unwrap();
        let icons = Some(second.join("icons"));
        assert_eq!(found, icons, "in the second of XDG_DATA_DIRS");
        assert_eq!(own, icons, "in XDG_DATA_HOME");
        assert_eq!(nowhere, None);
    }

    /// The pictures sent with the icon are whole: a side's square of four bytes a pixel,
    /// and not all of them clear.
    #[test]
    fn the_icon_s_pictures_are_whole() {
        assert_eq!(ICON_PIXMAP.len(), 2);
        for i in ICON_PIXMAP.iter() {
            assert_eq!(i.width, i.height);
            assert_eq!(i.data.len(), (i.width * i.height * 4) as usize);
            assert_eq!(i.data[..4], [0, 0, 0, 0], "{}: a clear corner", i.width);
            // The icon's dark ground, opaque: alpha first.
            let ground = [0xff, 0x16, 0x1a, 0x22];
            assert!(i.data.chunks(4).any(|p| p == ground), "{}: ARGB", i.width);
        }
    }

    /// A quality none of the items has (set from the local API or the headset's
    /// menu) is checked as an item of its own, never as another quality.
    #[test]
    fn a_quality_of_no_item_has_its_own() {
        let (selected, labels) = qualities(30);
        assert_eq!((selected, labels.len()), (1, QUALITIES.len()));
        let (selected, labels) = qualities(20);
        assert_eq!(labels.len(), QUALITIES.len() + 1, "{labels:?}");
        assert_eq!(selected, QUALITIES.len());
        assert!(labels[selected].contains("20"), "{labels:?}");
    }
}
