# Monitor controls in the headset

Status: design agreed, code in the branches `b2-curve`, `b2-menu`, `b2-handles`; the look of the handles in a separate note with a prototype.

## Decided

### Model
- A monitor is taken only by its handles: the bar under it moves it, the four corners resize it from the centre, the handle on the right bends it. A pinch or trigger on the picture is always a click. This holds in all builds. Other ways to take it (a fist, a middle-finger pinch with a hold, a hold, two hands on the picture) and the switch for the old controls are removed; the middle-finger pinch stays as a right click and scrolling.
- The handles act on the set that "Drag" moves (`Settings.drag`): `One` one monitor, `Row` the anchor's row, `All` the whole arrangement with one set of handles (the arrangement box: the bar under the middle of the bottom, corners at the corners, bend on the right; the anchor is the one nearest the centre). The anchor's handles act on the whole row (the row is highlighted), the handles of another monitor only on it. In `Locked` and cinema there are no handles.
- Detached windows: the same bar and corners, no bend; a pinch on the content is a click.
- Each monitor has its own bend: arc angle up to 120°, `World.bends: HashMap<DisplayKey, f32>`; without an entry the monitor follows the menu (`Settings.curve`: Flat, Gentle, Strong). The "Curve" menu: "Flat", "Gentle", "Strong" and the segment "Custom" (selected and not pressable when at least one monitor is bent with a handle); pressing the selected segment also works. A new monitor follows the menu.
- The bend follows the hand's movement relative to where it was grabbed, equally in both directions: from 120° to flat ≈ 18 cm; less than 4° snaps to flat with a short controller haptic; releasing and grabbing again continues. The number of degrees is not shown near the bend.
- Neighbours make room through the same `apart`; where they cannot, the bend stops at the largest clean one; monitors never intersect. The bend keeps the arc length (`space-and-clarity.md`).

### Mouse hand
- The "Mouse hand" setting: Left, Right, Both (Both by default). The other hand does not move the mouse and does not click on monitors, but takes handles, menus, the keyboard window; its ray over monitors is pale and short. The same for controllers.
- "Both" means an active hand with switching by click: one hand controls the mouse at a time; the ray of the other is pale. To hand the mouse over, click with the other hand (a pinch or trigger); this first click only switches the hand and does not reach the PC. Finger touch on the monitor and the handles works with both hands.
- A hand is resting when the palm faces down: no ray, no mouse, anywhere (above the keyboard, the mouse, the desk). Such a hand neither shows nor takes handles; finger touch works. A hand controls the mouse only when the palm is edge-on. The sign of resting: usually nothing; when a resting hand makes a pinch or trigger, a pale circle appears near the fingers for a moment. A tip in the tutorial (`tutorial.md`).

### Handles
- The corner of an "Auto" monitor changes the size in the headset, the text stays, with more or less content; on a fixed one the corner = magnification. During the move, near the handle there is a label with the upcoming resolution (for a fixed one, the magnification percentage) and ticks at the grid steps.
- States: rest (barely visible, only near the gaze or the ray) → hovered (a controller haptic once per entry) → holding → applying (a thin strip along the frame while the PC changes the mode; the handles of this monitor cannot be taken) → limit (90° flat, 120° arc, decoder limit, a neighbour with no room; the handle changes tone, one haptic).
- Start threshold: a press does not move anything until the hand has moved 2 cm or the ray has turned 3°; after that, with no jump. The numbers are in `Feel`.
- Zones between neighbours: a corner and the bend handle take up to half of the gap and do not lie over another picture; in a gap of up to 2 cm they extend onto their own edge. A forbidden strip of 0.5 cm between the corner's target and the picture, so that the corner does not take the "close" click in a window's corner. A release after a handle is never a click.
- Sizes: a corner target no smaller than 2° (ray tremor ≈ 0.5°), a visible mark 0.6-0.8°, lines no thinner than 2 headset pixels (0.08°).
- With a hand on the bar, the stick changes the distance.
- Resizing is done from the centre.
- Look: not little balls, but a coherent interface in the headset (handles, bar, corners, bend, hover and grab highlighting, states, limits of the set, menus and hints in one style). Before `b2-handles`, a separate note on the look with a throwaway prototype of several variants (#128), together with the input prototype (`cursor-and-input.md`), so that the `Feel` numbers are measured once; a branch `b2-look` is possible (own shaders, smoothing, thickness in pixels independent of distance).

### Where the state lives
| State | Where |
|---|---|
| own bend | `World.bends`, the line `bend <DisplayKey> <degrees>` in `layout.txt`, `bend <number> <degrees>` in `profiles.txt` |
| mouse hand | `Settings.mouse_hand`, the key `mouse-hand left/right/both` |
| handles | `interaction::handles::State` in `Hands`, geometry in `layout/outline.rs`, drawing in `view/fx.rs` |

- The protocol does not change; the file format stays 2. When the arrangement editor sends `Scene`, `Scene.curve` gets the value `OWN = 3`.
- Branches: `b2-curve` (bend, the arc rule), `b2-menu` (menu), `b2-handles` (handles, mouse hand; after the look note).
- After 0.2.0: vertical bend, bend from the PC and from the editor (a field at the end of `Curve`, `Spot`, `Place`).
- Deferred: a magnet only on slow movement (sticks below ~0.25 m/s after 80 ms, switches off above ~0.45 m/s), a manual bend radius, resizing two monitors by dragging the gap, "Lock size", a tap on the bar as a monitor menu, re-centring with a hold, the position of the bar (bottom, top, side), temporary enlargement with two hands, mouse only on touch, a hint near the hand on the first grab.
- p = 1 for the mouse, the controller by ray, 70° down for the hand: as they are for now, to be revisited after the check in the headset (#321).
- Not done: edges around a window for moving it, self-scaling when moved away, sticking to the room's walls, ray colour by button, eye gaze as a target on Quest 3.

## Open
- The look of the handles and the interface: choosing a variant in the headset. Open, decided by measurement: #128.
- Why in the prototype the handle could not unbend to flat (the test "bend, then away from you to flat" before `b2-handles` is merged). Open, decided by measurement: #131.
- "All together": the set of handles on an arrangement wider than 180° (parallax remains, `eye-and-pose.md`). Open, decided by measurement: #134.
- Check in the headset: the "Drag" modes, unbending, "Custom" in the menu, all four corners, curved monitors flush against each other, "Mouse hand", palm down, restart and profile, controllers. Open, decided by measurement: #321.
