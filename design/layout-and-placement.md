# Arrangement of monitors and places of PC screens

Status: rows, the PC desktop, "Line up", magnet, exact intersection of curved monitors, and the places of PC screens are merged into `dev/0.2.0`. Still coming in 0.2.0: presets by angle (`rows-by-angle`), pose and "partly covered" (`eye-pose`), the arrangement editor in the PC window.

Related: size, resolution, "Text size" in `space-and-clarity.md`; handles, own bend, "Mouse hand" in `headset-controls.md`; home, tilt, desk from the keyboard, "partly covered", height hint in `eye-and-pose.md`.

## Decided

### Who owns what
| State | Where | Who changes it |
|---|---|---|
| Monitor places, mode, bend, following, cinema, lock | headset: `World`, `Settings`, `layout.txt` | hands, menu, presets, PC requests through the same functions |
| Arrangement profiles | headset: `profiles.txt` | headset; a change from the PC or by hand clears the "active" mark |
| Rows (who is in which row, offsets as seen) | computed by the headset, a copy on the PC in `screens.txt` | `Arrange` from the headset |
| PC desktop (rectangles of the outputs) | PC, the pure function `desk::plan` from the rows | computed each time, not stored |
| The set of screens and their numbers | PC: `screens.txt` (the `DisplayId` counter never repeats) | headset, tray, window, `ctl` |
| Resolution and scale | PC: `Display.mode` | `space-and-clarity.md` |

The geometry is shared: the crate `prostir-layout` (only `glam` and `libm`), the same code in the headset and on the PC (`Room` in the headset, `Boxes` on the PC, both implement `View`), so the rows and the desktop do not diverge.

### General rules
- Hands do the arranging. Automation only on request: a preset, first launch, "Reset", "Line up". Places from `layout.txt` are taken as they are after a restart, a reconnect, taking the headset off.
- New monitor (`place_new`): the others do not move (P1), the new one covers nothing as seen (P2). Place: beside in the row if it fits by angle, otherwise a row above, a third row; otherwise the monitor is not shown (`Spot.flags` bit 1), and in "Monitors" there is a line "Did not fit" with the actions "Shrink all by 10%" and "Arrange again". Existing monitors do not shrink or change resolution because of the new one.
- A removed monitor: the rest stay, the gap is closed by "Line up" on request.
- Everything that decides about size and "covers" is computed from the home eye (`center.0`) in angles; the radius is only eye comfort. Head movement, "In front of me", "Follow my head", "Radius" do not change places relative to the eye.
- "Reset" (`ResetArrangement`): a preset in front of the person in the current pose; each monitor at the size at which its mode appears at k*.

### Presets
- "Around me" (arc): a row fits if the sum of the monitor angles with gaps is ≤ `ARC` 210°; otherwise rows, up to `MAX_ROWS` 3. The main row is at eye level (tops on a line with the main monitor, `EYE_DROP` 0.08), the rest above it within `VIEW_CONE` 40°; each higher row is raised until it no longer shows up over the row below (`clear_of`). Each monitor keeps its own angle; the radius stays what it is. Three "Large" (3 × 68° = 204°) in one row, the fourth above. `largest_scale` is removed.
- "Wall": the same rows; a row on the wall within ±40° of straight ahead, wider is split into rows (oblique view: p = p_straight · √cos φ).
- "Lying down" does not exist separately: `Preset 2` and `overhead` are read as "Around me" with home tilt (`eye-and-pose.md`).
- Tests: the typical three 2560 with any main monitor, curve and laptop; six monitors (474° at 1.1 m) do not overlap.

### Rows (`rows::rows_of`)
- A row is a chain of nearest mutual neighbours at the side: the left edge shares with the neighbour's right edge at least half of the shorter one (`JOIN` 0.5); a pair are side neighbours only when they are apart sideways by no less than vertically (a laptop under a monitor is not a neighbour).
- Hysteresis: a pair from the rows last sent to the PC stays a pair while it shares a quarter (`KEEP` 0.25); hand tremor does not change the rows.
- Invariants R1-R6: partition; independent of order and of rotation of everything; a portrait beside a landscape monitor in the same row (R4); rows do not merge across a bridge (R5).

### PC desktop (`desk::plan`)
- Hard rules D1-D12: no overlaps, minimum x and y are 0, rows from top to bottom, neighbours in a row share at least `min(200 px, shorter edge)`, rows as blocks flush against each other, everything connected by contacts, deterministic, whole pixels, fixed point, stability.
- A step in a row up to `STEP` 10% of the shorter edge is removed, a larger one is deliberate; between rows the tolerance is `NOISE` 3%; a deliberate offset never gives a contact at a corner only (C2). On a seam the middle of the shared segment is aligned (different pixel density does not give accuracy along the whole seam).
- Rows with a deliberate offset on flat monitors cannot be continuous on every seam (up to ~400 px); curved ones at an equal distance would have equal density. The interface gives no hints about this; one line on the website page about layouts (`site.md`).
- `Arrange` is sent only when nothing is held and the rows have not changed for 0.8 s (`ARRANGE_AFTER`).
- The desktop plan is computed in `Display.mode` pixels, not in the stream size.

### "Line up" (`tidy::line_up`)
- Removes only crookedness (roll, the tilt of a single monitor, gaps, steps); each row stays where it was (the mean of the azimuths, the height of the line of tops, middles or bottoms); the main row does not move along the axis; the tilt and turn of the whole row are kept. Rules L1-L10.
- Glued rows cover seams, as seen; overlap limit `OVERLAP_MAX` 12% of the height.
- Draw order from farthest to nearest with hysteresis `DRAW_HOLD` 5 cm; the monitor in the hand last.
- A laptop is not lined up; it is lowered if a lined-up monitor covers it.
- A row that would close around the person is spread apart.

### Magnet and groups
- Magnet grid: the places are visible during the move, soft sticking, size matched to the neighbour by up to 15% (`stick::MATCH_SIZE`), groups with an anchor, unsticks at 10 cm. The magnet works from the eye, including from PC screens on the wall, in the plane of the wall.
- With the size grid, equal heights give equal resolutions, the seam is exact.

### "Drag" and the lock
- "Drag": One, Row (a group with the main monitor), All together, Locked. The handles act on the same set; in "Locked" and cinema there are no handles.
- "Row" carries the whole group of PC screens when one of them is taken.
- "All together": the overlap from the eye caused by parallax stays; there is no intersection in space.
- In "Row" and "All together" the corners scale the set around the anchor; the "Auto" monitors of the set get new sizes in one request.
- `Lock` from the PC: the PC can still move locked monitors.

### Limits
- Monitor: 0.35-6 m from the eye, width 0.2-8 m, the bottom no lower than the floor plus 5 cm, the bend does not close (`limit::within`).
- Width angle: one limit in `Feel` by shape, for everything the hand does: flat monitors up to 90°, curved up to 120° of arc; the handles have the same limits. The general limit of 140° (`Feel.bound_angle_deg`) is removed; `loosened_for` stays for what the program placed (#316).
- Bend: arc angle up to 120°, set by the person.

### Never intersect
- In the room: one entry point `space::cut(&Face, &Face)`; exact with curved ones (quadratic equations, sinusoids, a 4th-degree polynomial on a segment), surfaces narrowed by `CUT_SLACK` 0.5 mm, a touch (including by edges) is not an intersection; pairs with different radii are accounted for. The rejection steps (spheres, boxes) keep the cost at that of a flat pair. Curved intersections: 0 of 4432; target 0 pairs over 1 mm.
- From the eye: "does not cover from the home eye" = `seen_depth` from `center.0`, margin `GAP` 0.01 rad. What is visible from the eye for curved monitors is computed along the chord: the row seams on "Strong" diverge in the middle as seen from the eye by up to 61 mrad, by design.
- After a bend change (global or of one monitor) the pass `apart_as_curved` runs, as after a size change; a bend that cuts into a neighbour stops at the largest one that does not. The bend keeps the arc length: the picture is not stretched, neighbours are not pushed sideways, only the depth changes.
- Pairs that were already inside each other at the start: the farther one goes farther, the nearer one nearer.

### PC screens
- Any connected physical screen can be shown in the headset; several are placed as they stand in the PC's display settings (for example, HDMI above the laptop), a single one under the main monitor. On Hyprland by default the external one first, the panel of a closed laptop never.
- Group frame: one geometry from all the shown screens at one scale, regardless of whose streams have already arrived; a screen shown after the others (and after a profile switch) takes its place in the frame without changing the scale; it takes its own saved place only when none of the group is placed.
- Size: the resolution and scale of a PC screen are not touched, only the angle is free. By default k = k*, but not wider than 50°. The status line "Text is small: enlarge the screen or the scale on the PC" when k < 0.85.
- A screen whose desktop rectangle does not touch the other PC screens (a gap larger than its size) is not part of the common frame and is placed on its own, at its own size (`size-world`).
- Clearing from the eye (`clear_group`): when nothing is in the hand and no resize, cinema or switch is in progress, the group as a whole turns around the eye downward by the smallest angle at which no monitor overlaps any screen of the group as seen from the eye (`E0` and 6 eyes offset by 10 cm) and nothing intersects in the room. A step of 1° and bisection, hysteresis `Keep`/`Place`, work limit `CLEAR_WORK` 40 000. Pairs that meet along an edge have no margin. Window panels, menus and the keyboard are not obstacles. A group placed by hand is not moved by the automation (`pc_base`, `pc_by_hand`). Events that set `pc_clear_due`: `eye-and-pose.md`.
- Lower limit: the desk at the height of the tracked keyboard, if it is visible; otherwise the middle of the group no lower than 60° below the eyes, the floor 1.5 m below the eyes; computed from the tilted home. Lower only to get out of an existing intersection in the room: down to the hand's limits (70° or the floor), by the smallest turn, never under the floor; up only when down offers nothing.
- No room: do not move the group sideways along the row; the order is down, second row, 0.9 and 0.8, "partly covered" (`eye-and-pose.md`). Do not shrink below k 0.6.
- Measurements on 200 random desks: covered from the eye 35, median 14%, from the offset eyes 37; the rest are mostly desks where there are more monitors than can be seen around.

### "No limits"
| Limit | Normal | "No limits" |
|---|---|---|
| Virtual monitors | 6 | 10 |
| PC screens shown at once | 2 | 4 |
| Detached windows | 3 | more |

- PC screens obey the switch too; a warning about stutter and battery. The overall limit is set by the headset (`streams_max` from the decoders and layers), the PC refuses beyond it; under the switch there is the line "This headset can show at most N screens in total".
- The PC capability `NO_LIMITS` has number 23.

### Files
- `layout.txt` (headset, `format 2`): `center` (the eye and turn of home), `tilt` (home tilt, ±90°), `radius`, `cinema`, display place lines (width = picture width), `keyboard`, `bend`, `by-hand` and `allowed` (the group of PC screens placed by hand; "partly covered" after a restart).
- `profiles.txt` (headset, `format 2`, up to 20 profiles): `name`, `monitors WxH@scale` with `*` for the main one, `auto`, `shown PcId:DisplayId`, `place i …`, `shown-place`, `frame tilt radius`, `rows`, `bend`, `fit <numbers>` (monitors with resolution by size; a profile without the line: all fixed).
- A profile stores the places together with the frame (eye and turn), the circle and the rows; it is placed into the person's current home; the profile's rows become the row history. On a PC with capability 25 `SetDisplays` resizes existing monitors in place.
- File rule: new lines do not change the format; unknown lines and line endings are preserved; an older format is migrated through a chain; a newer one is neither read nor touched; a damaged one goes to `*.old` (`protocol.md`).
- PC, `screens.txt`: `row`, `screen <number> <size>[@scale] [at <center> <middle>] [primary]`, the counter `next`, `physical`, the word `fit`; the monitor number persists between launches (the places in the headset rest on it).

### Scale "Auto"
- The headset chooses the scale, the PC keeps the mark; only for fixed virtual Prostir monitors, never for the person's own displays. Scales 100/125/150/175/200%, changed in place without re-creating the output; recomputed only after release, when the arrangement has stood for 0.8 s, with hysteresis, no more than once per 3 s per monitor, a rejected value is not requested again; a guest does not send.
- A glued row has one percentage for the whole row; a manual scale next to "Auto" leaves a seam.
- A line from k* (0.85 / 1.0 / 1.2); for a monitor with "Resolution: Auto" the scale is always 100% (`space-and-clarity.md`).

### Arrangement editor in the PC settings window
- View "unrolled cylinder": the angle left-right from "straight ahead" and up-down from eye level, the same number of degrees per point. The headset is the main one: the PC only shows and asks, the headset applies the same rules as for the hand (limits, magnet, no intersections, groups), and says where it actually placed it. There is no grid of its own, only the compositor layers.
- `ctl` stays a wrapper; old commands are not kept for compatibility.
- Arrangement requests (kinds of `Command`): `Recenter` 50, `Profile` 51, `RenameProfile` 52, `Cinema` 53, `Preset` 54, `LineUp` 55, `Follow` 56, `ResetArrangement` 57, `Lock` 58, `Place` 59, `Curve` 60, `Radius` 61, `Shape` 62 (after 0.2.0); the headset part `Scene` 162; codes `BUSY` 401, `STALE` 402; the headset capability "arrangement from the PC" 80.
- First set: movement along the cylinder (arrows 1°, with Shift 5°), the distance and size of each monitor, the distance of the whole arrangement (`Radius`: scaling around the eye, the view stays the same), modes, the overall curve (`Curve`: flat, gentle, strong; without curved layers `UNSUPPORTED`), "Follow my head", "Cinema", "Locked", "Line up", "In front of me", "Reset" with confirmation.
- `Place { id, seen, at, distance, width }` takes the same path as the hand (`limit`, `troubles`, `stick_with`, `carry_along`, `release`); `distance` without `width` keeps the visible angle, `width` keeps the distance. The "preliminary" flag for live movement is appended to the end of `Place`; the live movement itself comes after 0.2.0 (each `Place` writes `layout.txt` and rebuilds the desktop).
- Simultaneous actions: the hand in the headset wins (`BUSY`: a monitor in the hand, in a group that is being held, a resize, cinema); a stale view is caught by `seen` (`STALE`); several `Place` requests in a row from the same PC do not cause `STALE`; the window has at most one `Place` in flight, the sliders send on release.
- General settings (mode, curve, distance, following, cinema) can be changed by any PC with a session. From one PC the monitors of other PCs can be moved too: `Scene` carries them with PC identifiers and names (`Scene.pcs`: PC number and name; `others` up to 128 places, `prostir-proto/src/state.rs`), `Place` accepts a monitor of any PC.
- A flat view (the PC desktop) when a headset is connected, without dragging, with a hint. Without a headset: the last `Scene` only from the service's memory, the view is pale, control is disabled.
- The mouse wheel over a monitor changes its distance: away from you moves it farther, toward you nearer; 5 cm a notch, 25 cm with Shift; the visible angle stays (as the "Distance" slider). Ctrl with the wheel changes its width: 2 % a notch, 10 % with Shift; the distance stays (as the "Size" slider). A touchpad's smooth scrolling adds up to whole steps. The monitor under the pointer becomes the selected one. Over empty space the wheel changes nothing. While the wheel turns the window shows a ghost with the new distance or size and sends one `Place` when the turning stops (about 150 ms), within the same limits and with the same answer as the sliders. Tested: several notches give one `Place` with their sum; Shift and Ctrl change the step and the quantity; empty space sends nothing.
- When resizing with a slider, the editor shows the upcoming resolution with the same label as near the handle in the headset ("1792 × 1008"), from the same pure function of `prostir-layout` (#136).
- Size in inches of the diagonal, distance in metres. In cinema `Place` gives `BUSY`, and the window turns off dragging, with a reason, even before the request.
- The bend of each monitor is set by the handles in the headset; the editor has only the general `Curve`. Tilt, turn and roll of each monitor from the PC come after 0.2.0 (an angle field at the end of `Place` and `Scene`).
- A vertical monitor is real: the PC provides a vertical resolution (936x1664, like the "Vertical" class). A rotated horizontal one only for physical screens. The "Make vertical" switch in the editor comes after 0.2.0 together with roll (#270).
- `Scene` carries `seq`, `ask` (the number of the command it answers), `mode`, `curve`, `flags` (following, cinema, lock, hand holding, curved layers), `radius`, `tilt`, the limits `near`, `far`, `width_min`, `width_max` (the PC sliders take their ends from here), the places `Spot` (angles in hundredths of a degree, lengths in mm, `turn`, `lean`, `bend`). Coordinates are in the arrangement frame, so "In front of me" and "Follow my head" do not change them. It is sent in `Open`, after every settled change, during a hand move no more than 5 times per second, and on a PC command always before `Reply`. `Spot.width` is the chord, the picture lies on the arc without stretching.
- An "Auto" monitor changes its resolution to follow the new angle after 0.8 s of rest, whoever changed it.
- There are no new files. Local API: `State.scene`, the requests `place`, `curve`, `distance`; `ctl curve|distance|place`.

## Open
- Whether the intersection check of a curved pair fits into the 8 ms frame on an idle machine (if not, compute it outside the frame in `settle`). Open, decided by measurement: #122.
- `LOCAL_FLOOR` (`xr::ReferenceSpaceType::LOCAL_FLOOR` from `XR_EXT_local_floor`, fallback `STAGE`): whether the extension exists on Quest. Open, decided by measurement: #352.
