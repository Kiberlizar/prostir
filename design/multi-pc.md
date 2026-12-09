# Several PCs on one headset, shared mouse and keyboard, clipboard

Status: in 0.2.0, after Windows (checked with a Linux + Windows pair). The design below is agreed. The code already has `PcId` and `DisplayKey` everywhere, a separate `Link` per PC, `MAX_PCS = 1`.

## Decided
- The "input" permission is off by default for every headset (a request on the PC at the first attempt plus a switch in the window); `clipboard` is off too. KDE through the RemoteDesktop portal.
- Crossing between PCs (being the source) on Hyprland uses the same code as on KDE: the InputCapture portal (xdg-desktop-portal-hyprland) + EIS (`reis`); there is no own layer-shell path.
- A monitor created in the headset has a "PC" switch at creation and afterwards. Moving to another PC uses existing messages, without a separate command: remove the output on the old one, create it on the new one with the `pc` field; the headset keeps the place and size. Before the freeze a test checks that a new `DisplayKey` takes the place of the old one without a new field (#183).
- Monitors of other PCs can be moved from one PC (the arrangement editor).
- The target of a mouse crossing can also be a window panel of another PC.

## Design
- The headset is in charge (it knows where everything stands): only it decides where input and clipboard go; PCs execute and report. PCs do not know each other and do not connect among themselves; each pairs with the headset separately and separately grants the `INPUT` and `CLIPBOARD` permissions (off by default).
- Up to 4 PCs at once (`MAX_PCS = 4`); automatic connection to every trusted PC with the switch "Connect automatically" (in `settings.txt` by `PcId`); discovery by broadcast only, once per 10 s while a session exists (so as not to wake sleeping PCs); a cable only with one PC. "Change PC" becomes "Disconnect" and "Add a PC".
- A new PC without saved places puts its monitors at the end of the main row on the right. The PC name next to a monitor on hover. The main PC is chosen in the menu (by default the first one connected in this run).
- The sound of all PCs is mixed, one volume (the headset's); the microphone goes to every PC that asks for it and has the permission.
- The headset splits decoders with the part `Share { streams_max }` equally, with redistribution; the excess gets `Failed{LIMIT}`. A failure of one PC does not affect the others.
- Shared mouse and keyboard: roles Source (PC A: capture of its physical mouse and keyboard, the InputCapture portal with barriers), Target (PC B) and the headset as router. The map of edges `Crossings` is built from the places in `World` (neighbour by order in the row, the gap does not matter; the edge segment is proportional to the room's metres). The route state machine `Idle`/`Leading` per source.
- Movement is relative (1/256 of a logical pixel); the headset recalculates it so that the angular speed on both monitors is the same. Only physical key codes (evdev), the receiver applies the layout; the state of the lock keys is each PC's own.
- Returning the mouse by a combination (left Ctrl+Alt+Shift+Meta); crossing with a button held is forbidden; menu items "Mouse on this PC only" and "Return the mouse". Nothing sticks (orphaned releases, receiver disconnect, `InputReturn`).
- Indicator on B: a thin frame, the caption "Keyboard and mouse: <name of PC A>", in the tray "Controlled by <PC A> through the headset" with "Stop".
- Monitors interleaved (A1, B1, A2): A's own mouse skips over B1, the foreign pointer moves correctly.
- Desktops: target KDE 6.1+, Hyprland, Sway and wlroots, Windows (`SendInput`); source KDE, GNOME 45+, Hyprland through the portal, Windows through hooks (mandatory in 0.2.0, #287). Sway and wlroots without a portal as source are not in 0.2.0. The Windows secure desktop (UAC) does not accept input: B says so and returns the mouse.
- Clipboard: text `text/plain;charset=utf-8` up to 1 MiB; `InputEvent` carries its own length. Before the freeze, `Share` and `InputEvent` with a length are what matter. The offer (`ClipOffer`: types and sizes) goes right after copying, the content only on paste (`ClipWant` → `ClipAsk` → `ClipData` → `ClipPiece`); the cache in the headset is only in memory; the last copied wins; a hash cuts off the echo; anything marked by a password manager never goes (on Windows the corresponding formats); content and hash are not written to the log; a request without a reply for 5 s → `ClipNone`. One `CLIPBOARD` permission for both directions. Implementation: `ext-data-control-v1`/`zwlr_data_control_v1` (KDE, Hyprland, Sway), GNOME through RemoteDesktop `Clipboard` (#189), Windows `AddClipboardFormatListener` and delayed rendering.
- A window of PC A on top of PC B's screens is drawn by the headset (PC A sends it anyway); input over such a window goes to A, outside it to B. Only if time remains, after the shared mouse is ready.
- Order of work: several PCs without the mouse → messages and the state machine with `FakePc` → target B → source A → clipboard → full e2e.
- Protocol: tags 80-94 PC, 180-194 headset, permissions, `Share` (`protocol.md`).
- Profiles with monitors of two PCs: one `World::switch_pc`, the request is split across PCs; a PC that is absent gets its part when it connects, and its place stays (#184).
- Convenient unpinning of windows on one PC (a gesture prototype): only if time remains (#279).

## Not in 0.2.0
Images and HTML in the clipboard (later without changing messages, `image/png` up to 16 MiB) and files in the clipboard, dragging files across the edge, primary selection, the headset's keyboard (Bluetooth, on-screen) as a source, crossing by gaze, edge resistance, a speed multiplier per PC, a desktop with gaps, Sway and wlroots as a source, a bitrate share per PC, a direct PC-to-PC link, a window onto another PC's physical monitor, Handoff of apps.

## Open
- Whether the InputCapture portal on KDE remembers the permission or asks for every new session (the portal ends the session when zones change, barriers are set again). Open, decided by measurement: #187.
- Clipboard on GNOME through RemoteDesktop `Clipboard` on Mutter 46 and 51. Open, decided by measurement: #189.
