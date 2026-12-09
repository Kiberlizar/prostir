# Eye and pose: home, desk, "covers", "no room"

Status: design agreed, code not yet written; branches `eye-pose`, `eye-apart`, `eye-menu`.

## Decided

### Home
- "Home" is the eye, the turn and the tilt of the gaze, not the floor. `layout.txt` already has `center` (eye and turn) and `tilt`. "Reset" and "In front of me" (called "Center" in the menu) take the tilt from the gaze.
- `pose::home_pitch(forward)`: from −20° to 20° the tilt is 0 (sitting and standing); outside this range the real angle is taken, both upward (up to 90°) and downward (down to −90°). The lower limit (desk or angle) is computed from the tilted home.
- "Reset": `center = (head, yaw)`, `tilt = home_pitch`, then the layout in this frame.
- "In front of me": everything is carried from the frame of the old home into the frame `(head, yaw, home_pitch)`, the main monitor ends up in front of the eyes; a monitor deliberately placed above the eye stays higher. When lying down, one press tilts the whole arrangement to follow the gaze.
- There is no separate "Lying down" mode: the preset is removed from the menu (`eye-menu`); `Preset 2` in the protocol and `overhead` in `settings.txt` are read as "Around me" with home tilt.
- A profile applied in a different pose is placed into the current home, not into the profile's `frame.tilt`.

### Lower limit: the desk
- `pose::Desk` takes the top of the tracked keyboard: level (≤ 10° from horizontal), 0.25-0.9 m below the home eye, stationary (≤ 3 cm in 2 s). The lowest point of the group is no lower than `desk` (at home tilt 0).
- The keyboard is not visible: the last accepted height, as long as it is within 0.25-0.9 m below the eye; otherwise an angle: 60° below the eye for the middle of the group, floor 1.5 m below the eyes. A new height is accepted after 2 s of rest and moves nothing by itself.
- `LOCAL_FLOOR` is only for the hands, not for the arrangement.
- The keyboard is polled once per second, even without its window, if the runtime tracks it.
- The desk is tighter than 60° (the bottom of the group no lower than −23° at 1.1 m); the harness will show how often PC screens go to the second row or become smaller.

### "Covers" and a displaced head
- Depth from the home eye (`seen_depth` from `center.0`), margin `GAP` 0.01 rad; overlaps in space are removed.
- The "partly covered" state in the menu is computed only from the home eye, so it does not flicker with head movement. Parallax far from home is physics; the hint fixes the height, "In front of me" the rest.

### No room
Order for a group of PC screens:
1. Down to the limit at full size.
2. Up into a second row above the monitors (the middle no higher than `VIEW_CONE` 40°).
3. Size 0.9, then 0.8.
4. `Cleared::Covered`: the group stays, the menu says "partly covered" with an "Arrange" button (the standard place under the main monitor, `pc_base` and `pc_by_hand` are cleared; the monitors do not move).

Monitors never intersect (exception: leaving an existing intersection, `OUT_TURN`).

### When clearing happens automatically
- `pc_clear_due`, run in `settle` when the hands are free: a new PC screen, a profile switch, leaving cinema, a preset, "Reset", "Line up", `swap`, the end of a resize, a released monitor, `bend_end`, "Arrange".
- These do not set it: "In front of me", the height hint, "Follow my head", a desk change, "Radius".
- "All together": nothing is cleared after the move; the overlap from the eye caused by parallax stays, there is no intersection in space.

### Height hint
- `pose::Height`: only at home tilt 0, without cinema, the head is tracked, the hands are empty.
- `|head.y − center.y| > 0.20 m` continuously for 60 s → a quiet hint "Raise the monitors to eye level?" or "Lower…" by direction; no repeats while the height stays the same.
- The notification with a button changes only the height, not the whole "In front of me". There is no "To eye level" tile in the quick menu.

### Known remaining problems with arrangement
- 28 of 3840 jumps of up to 0.64 m in pairs that were already inside each other at the start: the farther one goes farther, the nearer one nearer, both look the same.
- The magnet on a wall with PC screens (1 of 300 desks): move the released monitor off the PC screen that the hand placed (the test `the_magnet_on_a_wall_...` has `ignore` removed).

The protocol and the file format do not change; `PROTOCOL.md` describes `tilt` as the home tilt.

## Open
- Check in the headset: sitting and standing, lying down (70°), "All together" closer and farther, enlarging a monitor in front of another. Open, decided by measurement: #320.
- 3-4 intersections out of 152 after a profile change (probably a flaw in the check itself). Open, decided by measurement: #86.
- How many PC screens will actually go into the second row (harness on 200 desks; if over ~10%, revisit the 60° limit). Open, decided by measurement: #138.
