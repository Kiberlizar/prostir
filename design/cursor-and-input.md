# Cursor, headset input, media and sound

Status: cursor as a layer (KDE, wlroots), virtual input on the PC and the "input" permission work in `dev/0.2.0`. Touch, ray as mouse, keyboard tile and shared mouse between PCs are in 0.2.0. Media from the headset and VR apps from the PC are after 0.2.0. Monitor handles: `headset-controls.md`; several PCs: `multi-pc.md`.

## Decided

### Cursor as a separate layer
The PC does not paint the cursor into the video, but sends its shape and position; the headset draws the cursor as a layer over the monitor in each of its own frames. Gain: mouse latency without the codec and the channel, mouse movement over a still screen produces no frames and no bits, a basis for one mouse across several PCs. Cost: when a window is dragged, the cursor leads the window by the video latency.

- The position is owned by the PC on whose desktop the pointer is; the headset only draws from `CursorAt`.
- Contract `CursorSource`: `Shape` RGBA with a hot spot, `Moved { output, x, y }`, `Hidden`. A desktop without it: the cursor is in the frame.

| Desktop | How | Status |
|---|---|---|
| KDE | `zkde_screencast` with the pointer mode metadata, `SPA_META_Cursor` in its own PipeWire consumer (a cursor-only buffer does not go to the encoder) | works |
| Sway 1.11+, wlroots | frames without the cursor, cursor session of `ext-image-copy-capture-v1` | works |
| Hyprland | the same wlroots code, but the cursor is in the frame until Hyprland provides cursor pictures (gate `POINTER_PICTURES_SINCE`) | cursor in the frame |
| Sway 1.10 | no `ext_image_copy_capture`: cursor in the frame | stays that way |
| GNOME, Windows | Mutter `cursor-mode` metadata; Desktop Duplication `GetFramePointerShape` | after 0.2.0 |

- Protocol: `CursorShape { shape:u32, w, h, hot_x, hot_y, rgba }` only for a new shape (up to 256x256, usually 4-9 KB, control lane); `CursorAt { display:opt<DisplayId>, u, v, shape }` in fractions of the display picture (like `MouseTo` and `Gaze`), only on change, not more often than the output rate; `display` none: the cursor is not on Prostir displays; `shape` 0: hidden. Delivery class `Latest` with one kind for the pointer (`packet::CURSOR_KIND`): a newer `CursorAt` replaces one still waiting, and the newest always arrives. After `Snapshot` the PC sends the current shape and position. Capabilities: PC 16, headset 10.
- A headset without cursor support in the session: the cursor is in the frame for all, `CursorAt { display: none }`. On KDE this is a new stream (new generation); on wlroots it costs nothing.
- Headset: layer `PcCursor` in the monitor's tangent plane; size from pixels (follows the desktop scale); cache of 64 shapes per PC, swapchain 256x256 sRGB, upload only when `shape` changes; `RESERVED_LAYERS` 8 (the cursor of one PC never displaces a monitor); zero allocations in a frame.
- Failures: the mouse moved on a Prostir display, but there is no `CursorAt` for 1 s: the display returns to the painted-in cursor. After a stall the cursor jumps to the right place (only the newest). Restarting the cursor stream does not affect it.
- The cursor on the mirror of the physical screen is visible in every view; the pointer is drawn above the cursors that the application draws.
- Hyprland (#76): issue hyprwm/Hyprland#15895 is closed as "not planned", nobody works on it. Paths: a discussion in Hyprland Discussions with a reproduction, or a fix contributed to Hyprland itself. Until then the cursor on Hyprland is in the frame; the gate `POINTER_PICTURES_SINCE` in `hyprland/mod.rs` is already there.

### One arrow: ray, touch and PC cursor
- While the headset itself moves the mouse (`MouseTo`), the arrow is drawn at once at the ray point (`OWN_FOR` 200 ms, until `CursorAt` catches up within 1%): the ray and the arrow do not diverge. There is then no ray dot on the monitor, the ray ends at the arrow.
- The ray is not a mouse (no permission, PC without capability 15, turned off, cinema): a dot. Real touch: the PC hides the cursor, the headset draws a ring under the finger.
- A still ray (less than 0.1°) sends nothing, so a real mouse on the desk wins. `MouseTo` not more often than once per frame and 100 times a second, only the newest.
- The mouse is controlled by the active hand; handing over to the other hand by a click (`headset-controls.md`).

### Input from the headset
The feel numbers live in the `Feel` struct.
- Touch: the monitor as a touchscreen. Hover closer than 6 cm in front, press by crossing the plane, the point is pinned until a 1-2 cm shift, release with recoil, the hand stops at the surface. On the PC, real touch events with slots (KDE, GNOME, Windows); where there is no touch, the PC makes a mouse: tap is a click, swipe is a scroll with inertia, 0.6 s is a right click. Multitouch: slots exist, two-finger gestures after 0.2.0. On wlroots touch is also done as a mouse; `uinput` is not used for touch.
- Far ray and pinch: an index-finger pinch is a click at the ray point, hold and move is a drag; from the press the point "freezes" for 300 ms or until 1.5°. Switching for each hand: with the fingertip closer than 15 cm to the surface, touch acts; farther than 20 cm, the ray returns; no switching in the middle of a press.
- The input prototype (the "grab" gesture, movement, touch numbers, switching, effects) is rebuilt on a fresh `dev/0.2.0` together with the handles look prototype (`headset-controls.md`, #128), so that the `Feel` numbers are measured once.
- Controller: trigger is a click and drag, B/Y is a right click, stick is a scroll (by frame time). The controller model comes from the system (`XR_FB_render_model`, `XR_MSFT_controller_model`, shared with the APK).
- An invisible margin of 2% of the width (at least 1.5 cm) clamps the cursor to the edge; one-euro direction smoothing for the mouse is separate from the drawn ray.
- "Hands: control" is off by default (hands over the keyboard); hand touch and ray only with it.
- PC: one virtual input module (motion, buttons, scroll v120, touch with slots, keys): KDE and GNOME through the RemoteDesktop portal with libei (one permission with a restore token), Hyprland and wlroots `zwlr_virtual_pointer_v1` and `zwp_virtual_keyboard_v1`, Windows `SendInput`, fallback `uinput` with a udev rule.
- Protocol: `MouseTo` for the ray as well; `MouseButton { id, u, v, button, down }` (carries the position), `MouseScroll { id, dx, dy }` (v120), `Touch { id, slot, u, v, phase }`; PC capability 15 only with the "input" permission; command `Lock`. Tag numbers: `PROTOCOL.md`.
- Safety: the PC releases everything the headset pressed at the end of a session, when the headset is taken off, and after 2 s of silence; something pressed twice is not duplicated. Keys are not written to the log, clicks and positions only at debug level.

### Permissions
- "Input" is off by default for every headset. Only a person at the PC turns it on: a request at the headset's first attempt (notification, tray, window), the switch "Mouse and keyboard" on the headsets page, `prostir ctl input on|off HEADSET`, D-Bus `SetInput`. The permission covers clicks, wheel, touch, mouse by gaze, moving a window to a monitor, keyboard, crossing between PCs (on both PCs) and media control.
- `clipboard` is off by default.
- Other permissions of the headset's `access` line in `headsets.txt` on the PC: `mic`, `changes`, `private`; roles `main`, `guest`. A headset without a line: `main` with `mic`, `changes`, `private`, without `input`.

### Mouse by gaze
- Gaze is the head direction. The mouse jumps to the monitor under the gaze; under the "input" permission. It stays silent while the ray or a finger acts on a monitor, and for 1 s after.
- On KDE and GNOME it works through the portal with libei.
- "Where is the mouse" (`ShowMouse`) and mouse by gaze can take the cursor position from the headset without a request to the PC.

### Keyboard
- On the wire there are evdev codes (`u16`), not characters; the layout is applied by the receiving PC (libei and the virtual keyboard with its layout; Windows by the evdev ↔ set 1 table). The layout is switched on the PC where the keyboard currently is. Key repeat is done by the receiving PC.
- A Bluetooth keyboard connected to the headset goes to the PC through virtual input.
- The keyboard tile in 0.2.0: the person touches two corners with a finger, the tile lies on the desk plane, the place is held by a spatial anchor (`XR_FB_spatial_entity`), hands on top through `XR_FB_passthrough_keyboard_hands` or a passthrough cutout; no photo and no camera, so it needs no camera permission in the store. The camera permission question will arise with the keyboard photo in 0.3.0 (#280). Own 3D scanning and camera tracking are not done.
- The keyboard window is drawn in front of the monitors.
- After 0.2.0: keyboard photo, "Theme", KLE/QMK layouts, split keyboards (each half a separate tile), key-press animation only for a keyboard connected to the headset; later Vial and native tracking. A virtual keyboard in the headset needs a design note (and a check of the Horizon OS system keyboard).

### Shared mouse and keyboard between PCs
Short; in full in `multi-pc.md`.
- The headset only forwards and draws; PC A captures, PC B injects; there is no direct PC-to-PC link. Which PC receives A's input is decided by the headset; the borders between monitors of different PCs are known only to the headset.
- Capture on A: the `InputCapture` portal + EIS (`reis`) on KDE 6.1+, GNOME 45+ and Hyprland with the same code; wlroots without the portal only as B. Windows: low-level hooks.
- Returning the mouse to A: left Ctrl+Alt+Shift+Meta. Crossing with a button held is forbidden. Movement in A's logical pixels without B's acceleration.
- The clipboard goes with the crossing; anything marked by a password manager never goes; files go to a temporary folder on B, limit 2 GB, ask when over the limit.
- Indicator on B: tray and a frame in the headset, no notification on every crossing. Order: input KDE, Hyprland, GNOME, Windows; crossing: KDE as A, KDE and Hyprland as B, then Windows as A and as B (both in 0.2.0, `multi-pc.md`).
- Latency goal: from a hand event on A to input on B 15 ms p95 over Wi-Fi, 5 ms over USB.

### Media control from the headset
After 0.2.0, in a simple form; the protocol part is additive through `caps`, so nothing is needed before the freeze.
- Linux: MPRIS over D-Bus (players, what is playing, title, artist, cover, duration, position; play/pause, next, previous, seek, player volume). Windows later: SMTC. Fallback without metadata: media keys through virtual input.
- Protocol is additive: PC capability "media"; state only on change (the headset counts the position itself), the cover once, scaled down (~256 px); the headset sends commands; several players: the MPRIS-active one plus a choice.
- Permission: the same "input".
- In the headset: a prototype of a panel on the right wrist (palm up or toward the person) and a "Now playing" line in the menu; in the cinema, minimal buttons. Also: a player window to full screen automatically with the correct aspect ratio, sleep prevention.

### Sound
- PC → headset: PCM 48 kHz stereo 16-bit in 10 ms chunks (1.5 Mbit/s); silence is not sent; `ctl sound headset|pc`. The Opus audio codec only by measurements (the traffic gain is small, the latency gain is none).
- Sound in the headset with a constant delay after a hitch is corrected in 0.2.0 by an adaptive buffer of 20-40 ms by `Audio.at`, which already exists (C3, #80).
- Sound from the screen's direction: the direction follows the window of the application that is playing (by pid and parents, otherwise by class). Non-minimized and fullscreen windows have preference, then higher in the stack (KDE `workspace.stackingOrder`, Hyprland smallest `focusHistoryID`). A window is chosen when the stream started playing and is held by id while it exists, is not minimized and plays; it is chosen anew when the chosen one is closed or minimized, or the application gets a new window, or another becomes fullscreen. Several applications: preference goes to the stream that started playing last, if it plays on two checks in a row (1.5 s each). This is a hint: two browser windows with video side by side can get mixed up.
- Headset microphone → PC: 10 ms chunks; preset `VOICE_COMMUNICATION` (echo suppression); the microphone permission is requested by a system window; `mic` permission. The headset send queue is at most 200 ms (`MAX_LOSSY` 20 in `outbox.rs`); the microphone on the PC goes from the reading thread past the control loop (`session/ups.rs`).

### VR apps from the PC
After 0.2.0, most likely 0.4+: the PC becomes an OpenXR runtime (own driver or a Monado build, BSL-1.0; GPL code of other runtimes is not taken), the app starts, the headset itself switches to VR from the PC, after exit the monitors return; OpenVR through OpenComposite. What not to close off now: a separate high-priority stream in the transport, a headset mode without monitors, poses upward.

## Open
- Absolute libei device with output regions in KWin and Mutter (for touch and `MouseTo`). Open, decided by measurement: #353.
- Whether the InputCapture portal remembers the permission on KDE. Open, decided by measurement: #187.
- Who releases the keys when the process on B crashed (KWin, Mutter, Hyprland). Open, decided by measurement: #186.
- The portal indicator on KDE and GNOME. Open, decided by measurement: #354.
- Media: a wrist panel or a menu line. Open, decided by measurement: #156.
- Microphone latency from mouth to ear. Open, decided by measurement: #315.
- Latency of `pacat`/`pw-loopback`; capturing sound directly from PipeWire. Open, decided by measurement: #240.
- Thumb micro-gestures for scrolling. Open, decided by measurement: #355.
