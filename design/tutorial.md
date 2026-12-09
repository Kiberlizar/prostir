# Tutorial on first run

Status: in 0.2.0, nearer the end. The design note is written when the features it teaches are ready (the new controls in the headset, eye and pose, space and clarity), then code.

## Decided
- An interactive tutorial on first run: short steps, each one the person tries alone: aim with the palm edge-on (mouse hand), click with a pinch, pass the mouse to the other hand with a click, lay the palm down and see that the ray is gone, take a monitor by the bar, resize by a corner, bend it. A step counts when the action succeeded; it can be skipped; "Take the tutorial again" in the settings. Interactive only: a line in the help is easy to skip.
- The tip "Mouse by hand": "Palm edge-on, as if holding a mug: the hand controls the mouse. Palm down: the hand rests, no ray appears."
- `build_intro` ("Move a monitor") is rewritten for the bar and corners and the active mouse hand.
- The hint near the hand during the first grabs ("corners: size, right: bend") belongs here.
- Steps as above; a step counts when the action succeeded once. Texts uk and en in `.ftl`; a design note when the new controls in the headset and the pose are ready (#151, #152, #153).
- "Skip" on each step, "Take the tutorial again" in the headset settings; a finished tutorial is a line in `settings.txt` (a new line does not change the format).
