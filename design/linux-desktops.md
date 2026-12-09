# Linux desktops

Status: KDE Plasma, Hyprland, Sway and GNOME work in `dev/0.2.0`; Wayfire and labwc in 0.2.0, one short design note for both is not written yet (#197, #198); niri, X11, mangowm after 0.2.0; river and dwl are not supported.

## Decided

### General rule
- A desktop module is possible only where the desktop itself can create virtual outputs. Prostir does not make its own compositor or driver on Linux.
- A Prostir monitor is a real compositor output: windows, panels and the mouse treat it as a connected screen.
- The `Desktop` platform contract (`platform/contract.rs`) is the same for all; what a desktop cannot do shows in `DesktopCaps` (grey switches with a reason in the headset).
- Desktop choice (`linux/desktop.rs`): Hyprland (if the socket answers), Sway (`SWAYSOCK` and a `GET_VERSION` reply), GNOME (the names `org.gnome.Mutter.ScreenCast` and `.DisplayConfig` are taken on the session bus), KDE last (some Sway sessions set `XDG_CURRENT_DESKTOP=KDE`). `XDG_CURRENT_DESKTOP` is for the log only.
- An unsupported desktop gets an honest message, not an attempt as KDE (`packaging.md`, "Environment check at startup").
- The documentation page "Desktops": what is supported, what is not and why, what the desktop lacks.
- A PC screen without EDID (nested Sway `WL-1`, projectors) stands wrongly in the headset; fixed in `size-world`: a screen that touches no others stands apart at its own size (#70).

### Support table
| Desktop | Status | Monitor creation | Arrangement | Capture | Cursor as a layer | Input | Windows and focus | Minimum |
|---|---|---|---|---|---|---|---|---|
| KDE Plasma | works | KWin virtual outputs | KScreen / `kde_output` | `zkde_screencast_unstable_v1` (PipeWire) | yes | RemoteDesktop portal (dialog once) | yes | Plasma 6.x; 6.0-6.7 need a shortcut |
| Hyprland | works | IPC `output create headless` | IPC (Lua rules or keyword) | `wlr-screencopy` | depends on version | wlroots virtual mouse and keyboard | yes (IPC, socket2) | old and new command forms are recognised |
| Sway | works | IPC `create_output` (`HEADLESS-N`) | IPC `output … position/scale` | `wlr-screencopy` | 1.11+ (`ext-image-copy-capture`); 1.10 in the frame | `zwlr_virtual_pointer`, `zwp_virtual_keyboard` | yes (`GET_TREE`, `[con_id=N]`) | 1.10+; 1.9 no guarantees |
| GNOME | works | Mutter D-Bus `ScreenCast.RecordVirtual` | `DisplayConfig.ApplyMonitorsConfig` (method 1) | PipeWire (the same consumer as KDE) | yes (`RecordMonitor`, `cursor-mode` 2) | libei via `RemoteDesktop.ConnectToEIS`, no dialog | no (needs a Shell extension) | Mutter 46+ (Ubuntu 24.04), Wayland only |
| Wayfire | in 0.2.0 | IPC `wayfire/create-headless-output` (0.9.0+) | `wlr-output-management` | `ext-image-copy-capture` (0.11.0+) or `wlr-screencopy` | as Sway | wlroots | not investigated | 0.9.0 |
| labwc | in 0.2.0 | action `VirtualOutputAdd/Remove` (0.7.0+) via a key binding | `wlr-output-management` | `ext-image-copy-capture` (0.9.0+) or `wlr-screencopy` | as Sway | wlroots | not investigated | 0.7.0 |
| niri | after niri-wm/niri#3800 merges and after Wayfire and labwc (#295) | IPC from PR #3800 | IPC from the PR | `ext-image-copy-capture` | | | | plain niri: an honest message with a link |
| X11 (i3, bspwm, XFCE, Cinnamon…) | after 0.2.0, as one module | xrandr; where the driver cannot, the evdi kernel module | xrandr | via the CPU | | | | |
| mangowm | candidate | `mmsg -d create_virtual_output` | | | | | | |
| river, dwl, COSMIC, driftwm | cannot create outputs | | | | | | | |

### KDE Plasma
- Up to and including 6.7, KWin gives `zkde_screencast_unstable_v1` only to a program whose `.desktop` shortcut in the ksycoca cache has a first `Exec` token equal to the process path (`/proc/<pid>/exe`) and the line `X-KDE-Wayland-Interfaces=zkde_screencast_unstable_v1`. From 6.8 this check is gone; only Flatpak, Snap and security-context are restricted.
- So the shortcut in every package lists the interface and names the real program (in Nix a hidden entry for the unwrapped program, not the wrapper). Build from source: `scripts/install-kde-shortcut.sh`. If KWin still refuses, the settings window, tray and headset say what to do.
- Virtual outputs in the `--virtual` test mode only from Plasma 6.5.
- A monitor's scale changes in place (100-200% in steps of 25).

### Hyprland
- The module speaks the Hyprland IPC; what is shared with wlroots (`screencopy.rs`, `pointer.rs`, `WlrOutput`, `Kept`, `Head`) lives in `linux/wlroots/`.
- Only the scales that give whole logical pixels (2560x1440: 125% or 200%, not 150%).
- Hyprland draws the cursor of a headless output in software, so a separate cursor layer depends on the version.
- Hyprland with aquamarine in a container needs a KMS device (`vkms`); old Hyprland on wlroots starts headless.

### Sway
- Structure: `linux/wlroots/` (shared), `linux/sway/` (`ipc.rs` its own i3-ipc client without the `swayipc` crate, `mod.rs`, `windows.rs`, `owned.rs`).
- New monitor: `create_output`, the new name is found as the difference of `GET_OUTPUTS` (polling 50 ms up to 1 s), the name is written at once to memory and to the file `$XDG_RUNTIME_DIR/prostir/sway-outputs` (a line with the `SWAYSOCK` path and the names). Then one command `output <name> mode … position … scale …` and a check through `GET_OUTPUTS` (a `success` reply does not yet mean applied).
- Arrangement: all changes in one `RUN_COMMAND` joined by `;`, positions checked for up to 500 ms. Cleanup: `output <name> unplug`; Sway moves the windows itself.
- `swaymsg reload` resets the output settings: the event stream sees `workspace` with `change: "reload"`, after 200 ms the rules from `Kept` are sent again.
- After a crash the next start removes its own outputs by the file (only for the same `SWAYSOCK`); foreign `HEADLESS-N` (wayvnc, Sunshine) are left alone.
- Sway exits (`shutdown`): Prostir ends the headset session with `Goodbye` and exits; the systemd socket starts it after the next login.
- Cursor as a layer only without `WLR_NO_HARDWARE_CURSORS=1` (otherwise two cursors).
- Sway has no main monitor and no "Where is the mouse" (`NotOnDisplays`). Arrangement through IPC, `wlr-output-management` together with Wayfire.
- Autostart: Sway does not run XDG autostart; the Sway variables are needed in the user's systemd (`50-systemd-user.conf` of distributions), otherwise a hint to add `exec prostir serve`.

### GNOME
- The private Mutter D-Bus APIs (`ScreenCast`, `RemoteDesktop`, `DisplayConfig`) are open to any ordinary (non-Flatpak) session program in Mutter 46-51; no extensions and no dialogs, but GNOME shows a screen-sharing icon in the panel.
- One D-Bus connection for the whole life of the desktop (a session belongs to the connection). Connection gone: Mutter itself removes all Prostir sessions.
- One ScreenCast session per monitor. The monitor appears only when the PipeWire consumer has negotiated a size: the size holder (`pipewire/hold.rs`) offers exactly `w x h`, otherwise Mutter gives 1280x720. The name `Meta-N` is found as the difference of `GetCurrentState`; waiting for the event with a 3 s timeout.
- Arrangement: a full configuration (all logical monitors) by method 1 (temporary), because method 2 writes Prostir monitors into `monitors.xml`. Mutter's rules (from (0, 0), no overlaps, each touches a neighbour, exactly one main) are checked in Rust before the call. A Prostir monitor is never omitted from the configuration: Mutter 49.8 crashes on that.
- Only the scales that Mutter gives for the mode (`scales_for`), applied in place. Prostir sets the main monitor; the GNOME panel follows it.
- The shared PipeWire consumer lives in `linux/pipewire/`.
- Screen lock closes all sessions: the headset shows the monitors paused (`Paused`, "PC locked"), after unlock they return to their places; windows stay on the physical screens.
- "Stop" in the GNOME panel is the person's will: the headset session ends with `Goodbye` and a reason, the monitors do not restore themselves. Logging out of the GNOME session: as Sway.
- Without a GNOME Shell extension there are no windows, focus, active monitor, mouse position (`Introspect` and `Screenshot` are open only to the portal). A screenshot is taken from the monitor's own stream.
- Mutter 46 closes every `RecordMonitor` session on each `ApplyMonitorsConfig`: Prostir records the physical screen again.
- The ScreenCast portal is not used for monitors (it asks the person, does not set a VIRTUAL size).
- GNOME 46: a still screen without a first frame (a frame without a buffer is dropped by Mutter without retry) is described in the README under "Known issues", on the site together with the rest of the documentation (#89).
- A GNOME Shell extension (windows, focus, mouse position) after 0.2.0; Mutter 50's `modes` mode and `PipeWireStreamAddedV2` remain extension points (#284).

### Wayfire and labwc
- A shared wlroots backend (`wlr-output-management`, capture, virtual mouse and keyboard, `wlroots/heads.rs`); only the monitor creation is its own. No changes in the projects themselves are needed.
- Wayfire: the request `{"method": "wayfire/create-headless-output", "data": {"width", "height"}}` to the socket `$WAYFIRE_SOCKET`, the reply carries the name `HEADLESS-N`; the request has no refresh rate, then the mode `WxH@Hz` through `wlr-output-management`. The plugins `ipc` and `ipc-rules` are not standard: a hint on how to enable them.
- labwc: there is no IPC and there will be none. Prostir offers a binding in `rc.xml` on a rare key (`XF86Launch5` for `VirtualOutputAdd output_name="Prostir-1"` and so on) and presses it with the virtual keyboard; bindings are looked up by symbol, not by code. The path is fragile, so labwc gets an "experimental" mark and is first checked by hand on two versions (0.20.3 and 0.9.x). Important for Raspberry Pi OS, where labwc is the default desktop.

### How it is checked
- podman containers (`tests/env-matrix/`, headless compositor, `prostir-probe`, x264): KWin 6.7.6 (Fedora 43) and 6.8.3 (Arch); Sway 1.10.1 (Debian 13), 1.11 (Fedora 43), 1.12 (Arch); Mutter 46, 48, 49.8, 51. KWin 6 needs a DRM node (`ENVMATRIX_RENDER_NODE=1`), software GL is enough.
- GNOME 46 in a VM (Ubuntu 24.04): 0 black monitors out of 81.
- By hand: nested Sway in a window, live Sway from a TTY before a release; headless Mutter on a separate D-Bus bus to check DMA-BUF and VA-API.
- Oldest system to build on: Ubuntu 24.04 (GStreamer 1.24); Debian 12 does not build (GStreamer 1.22).

## Open
- KDE Plasma 5.27 and 6.0-6.4 on a live session; the minimum Plasma version in the README. Open, decided by measurement: #200.
- GNOME: whether Mutter 50 and 51 crash when the person turns off a Prostir monitor in Settings (49.8 crashes); whether the panel icon is one for all sessions. Open, decided by measurement: #201.
- GNOME: DMA-BUF on NVIDIA. Open, needs hardware: #201.
- GNOME: physical arrangement mode on Mutter before 50 without fractional scale; Mutter's cursor image format. Open, decided by measurement: #282.
- Sway: the version in Ubuntu 24.04, `SWAYSOCK` in `50-systemd-user.conf`, kanshi with an extra output, keyboard focus on a new output, "Where is the mouse" from cursor sessions. Open, decided by measurement: #202.
