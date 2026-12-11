# Space, size and clarity

Status: design agreed, code not yet written. The main model of size, resolution and clarity for 0.2.0.

## Decided

### Quest 3 physics
- 25 pixels per degree in the centre (1 pixel = 2.4′), ≈20 on average across the field, down to 12 at 50° from the lens centre; reading happens in the ±20° zone (density ≥ 92% of the peak; measured by moiré, #98). Visual acuity is 1′, so the headset is 2.4 times coarser. Quest 3S and Quest 2: 20 pixels per degree.
- The shortage is not in pixels but in angle: 1° holds 25 logical pixels of readable text, whatever stream is sent. The person chooses the monitor size in the headset (the angle) and the text size; resolution, desktop scale and the amount of content follow from these.
- A flat monitor turned toward the eye: a pixel at angle φ is seen as cos²φ of the central one (the edge of a flat 68° monitor ≈ 0.69, 90° ≈ 0.5). Monitors wider than ~70° must be curved. The "Strong" curve (radius = distance) gives equal p across the whole width.
- The layer is sampled into the display grid with a single bilinear sample; a stable "pixel for pixel" does not exist at any resolution (the head trembles 0.05-0.2°). `QUALITY_SUPER_SAMPLING` is needed at p < ~0.9; `QUALITY_SHARPENING` produces halos and a light circle and is not turned on.
- Lens focus ≈ 1.3 m (check F, #121); the no-fatigue zone is 0.8-3.7 m, the best 1.0-1.9 m. `RADIUS` defaults to 1.1 m; 1.3 m becomes the default only after check F.

### Monitor model
- Quantities: θ monitor angle from the home eye (the headset owns it), N stream resolution (PC), s desktop scale (PC), p = headset pixels per stream pixel, k = p·s/100, k* the "Text size" target.
- "Text size": "Smaller" k* 0.85, "Normal" 1.0 (default), "Larger" 1.2; key `text-size smaller|normal|larger` in `settings.txt`. A 10 pt capital letter at k = 1 is 0.38°, a lowercase letter ~7 headset pixels. The number 1.0 is final after check D.
- "Resolution: Auto" (the default for new virtual monitors): s = 100%, N = the grid size nearest to W/k*, where W is the monitor width in headset pixels. There is no fractional scale, there are half as many stream pixels, twice as many bits per pixel, and layer smoothing is not needed.
- "Exact resolution…" (games, screen recording): angle = magnification; the scale "Auto" stays available.
- Grid: sides are multiples of 8, the shape is exact (16:9 step 128x72, 16:10 128x80, 9:16 72x128, 32:9 256x72, 4:3 64x48, other: width a multiple of 64). The switch happens when the target has passed the middle of the step by a further quarter step; a change of less than ~5% changes nothing. Limits: `Limits`, the decoder, `PixelBudget`; flat "Auto" up to 90° (`WIDEST`), wider only curved up to 120° (`MOST_ARC`).
- Example (Quest 3, `RADIUS` 1.1): the side monitors 69x42° 2560x1440 at 150% become 1920x1080 at 100% (p 1.03); the medium vertical 37x62° becomes 936x1664. Stream pixels: 5.7 million instead of 11.1 million; the arrangement does not move.
- Classes at creation (Quest 3, "Normal"): Small 48° 1280x720; Medium 58° 1536x864; Large 68° 1920x1080 (default); Wide 100° curved 2560x1080; Vertical 38x62° 936x1664. In the "Add" menu the class used last time is preselected. "Wide" is created curved; for a flat monitor wider than 70° there is a quiet hint "A wide monitor is sharper when curved", and the monitor itself is not curved.
- The "Auto" resolution is changed by: the angle (handle), the bar together with the stick for depth, "Text size", another main headset. It is not changed by: "Radius", "In front of me", "Follow my head", head movement, bend, home tilt.
- When it changes: only after release and 0.8 s of rest (`ARRANGE_AFTER`), no more than once per 3 s per monitor; a refused size is not requested again until the angle changes. During the move p drifts; near the handle there is a label with the upcoming resolution ("1792 × 1008") and ticks at every grid step (stronger at 720p, 1080p, 1440p).
- An "Auto" monitor moved farther away loses content, not text size; whoever wants "farther and smaller" makes the monitor "Exact".
- In-place mode change: the output stays, the windows stay, the stream starts a new generation (`StreamStart` with new `w`, `h`), the headset keeps the old picture until the first frame of the new one and swaps the swapchain in the same frame; expected 0.2-0.5 s (check H, #112). Desktops: KDE (#103), GNOME (#105), Sway `output … mode --custom`, Hyprland monitor rule, Windows `IddCxMonitorUpdateModes` + `ChangeDisplaySettingsEx`. The probe of [#97](https://github.com/prostir-app/prostir/issues/97) found that every desktop it tested resizes a virtual output in place, keeping the output (and its windows, except on Mutter, where they were not checked) and needing no reconnect of the stream (the first frame at the new size came in 36 to 213 ms): KWin 6.8, where the consumer offers only the new size on the same stream and KWin changes the output's mode (offering a size range sends the output back to its first size, and a KScreen custom mode alone resizes the output but not the stream); KWin 6.7, with a KScreen custom mode (`kscreen-doctor` `addCustomMode`, then `mode`), the stream renegotiating by itself (a consumer that offers another size stalls it); Mutter 49 (`RecordVirtual`, the same stream offering only the new size); Sway 1.12 and Hyprland 0.41 with the commands above. On both KWin versions a mode that is not in the output's list is ignored with exit code 0, so the size is checked after applying. Where the desktop cannot do it: resolution by size only at creation and with the "Fit resolution" button (with a warning about windows).
- `SetDisplays` on a PC with capability 25 resizes the existing monitors in place, in order: windows survive a profile switch.
- Existing monitors and profiles become fixed; once, a line "Sharper text: resolution by monitor size" appears with the buttons "Turn on for all" and "Not now". A profile stores the line `fit <numbers>`.
- Physical PC screens: resolution and scale are never touched, only the angle is free. Default size: k = k* by logical pixels, but not wider than 50°. At k < 0.85 the status line "Text is small: enlarge the screen or the scale on the PC". A screen whose desktop rectangle does not touch the others is placed on its own, at its own size.

### Arrangement in this model
- Everything that decides about size is computed from the home eye in angles. The radius is eye comfort, not size.
- Presets arrange by angle and do not shrink monitors silently: a row fits if the sum of angles with gaps is ≤ `ARC` 210° (on the wall ±40°); otherwise rows (up to `MAX_ROWS` 3, up to `VIEW_CONE` 40°). Three "Large" (204°) in one row, the fourth above.
- New monitor: beside → row above → third row → "Did not fit" with the buttons "Shrink all by 10%" and "Arrange again". Existing monitors never shrink on their own.
- Oblique view on the wall: p = p_straight · √cos φ for choosing the resolution, the smaller of the two axes for smoothing.
- "Row" and "All together": the corners scale the set around the anchor, all "Auto" monitors of the set get new sizes in one `AutoMode` request.
- PC screens are "slightly smaller" down to 80% (k not below 0.6, then "partly covered"). `MATCH_SIZE` 15% and the grid give equal heights and an exact seam.
- Arrangement rules in detail: `layout-and-placement.md`.

### The bend keeps the arc length
A monitor's width in the model is the arc length (the picture width); chord = arc · sin(a/2)/(a/2). The middle of the picture stays, the edges move toward the eye and inward, p in the middle does not change, the bend does not push neighbours sideways and does not stretch the picture. `Spot.width` stays the chord; the place line in `layout.txt` carries the picture width (the same for flat monitors).

### Clarity along the whole path
| Stage | 0.2.0 |
|---|---|
| Raster on the PC | 100% for "Auto"; fixed ones as they are; 200% ("2×") only as a choice, if check C shows a difference |
| PC fonts | a tip in the help and `doctor`: grey smoothing, no subpixels, 10-11 pt, not below 9 |
| Colour | explicit BT.709, limited range in VUI (#74) |
| Codec | HEVC CBR 60 Mbit/s, `target-usage` 4; bits per pixel grow on their own (0.27 → 0.48) |
| Layer sharpening | never in "Auto" |
| Layer smoothing | p < 0.9 in the middle or the smaller axis at the edge < 0.75 (the edge threshold by check B); at p < 0.6 the high-quality one |
| Deferred | lossless lane for still content (own texture in the headset, a new protocol lane), AV1 A/B, 10 bit and HDR, bitrate by pixels (target 0.5 bit per pixel) |

- Weak point: 4:2:0 and coloured text (colour has half the resolution of a logical pixel); remedy: "2×" or a lossless lane (#266, after 0.2.0). The Quest 3 decoder has no 4:4:4 in any codec (`video-pipeline.md`).
- Budget: 4K at 100% at 25 pixels per degree is 107° flat or 154° as an arc; that is not readable, and the person must be told so.
- Headsets denser than 25 pixels per degree (Galaxy XR): extension point k = k_step · max(1, ppd/25); not active in 0.2.0 (#269).

### Branches
- `clarity-auto`: explicit BT.709, the scale "Auto" line from k* (sharpening is already off in "Auto"; only "For development" turns it on).
- `bench-tools`: the "Gauge" page with moiré, `lens.py`, `resample.py`.
- `spike-mode`: a probe of resizing an output in place in KWin; not merged; `pc-mode` depends on it.
- `proto-size`, `size-core` (new files `fit.rs` in `prostir-layout` and `prostir-client`), `pc-mode`, `size-ui`, `size-world`, `rows-by-angle`; the arc rule in `b2-curve`. Order: `roadmap.md`.

### Scale "Auto" as a fallback path
`autoscale.rs` stays for fixed monitors and desktops without capability 25: a line from k* (0.85 / 1.0 / 1.2), one percentage for the whole glued row.

## Checks in the headset
- A: 1080p at 100% versus 1440p at 150% (#118).
- B: smoothing at the edge of a flat 68° monitor (#119).
- C: 3840x2160 at 200%, shrunk to 68°, versus A on coloured code (#120).
- D: k 0.85 / 1.0 / 1.2 over an hour (#118).
- E: moiré gauge in the centre, at 15° and 30° (#119).
- F: radius 1.3 m over an hour (#121).
- G: 90° bend with circles before and after the arc rule.
- H: after `size-world`, one change per ~1 s without a black frame (#112).
- I: cinema (#149).

## Open
- Resizing an output in place on a real screen and in Prostir itself: DMA-BUF and modifiers while the stream renegotiates, Hyprland on aquamarine, KWin before 6.7, other Mutter versions, windows on Mutter, the encoder restart and the headset's new stream generation. Open, decided by measurement: #102, #103, #104, #105, #438, #439, #440.
- Objective measurements: the "Gauge" page (moiré, the number of bands 125·|1/p − 1| per 10°), `XR_META_recommended_layer_resolution` for quad and cylinder, a capture through the lens (`scripts/clarity-bench/lens.py`), a model on the PC (`resample.py`). Open, decided by measurement: #98, #99.
- Checks A and D (1080p@100 versus 1440p@150, k* over an hour). Open, decided by measurement: #118.
- Checks B and E (smoothing at the 68° edge, moiré at 0, 15, 30°). Open, decided by measurement: #119.
- Check C (4K@200% versus 1080p on coloured code). Open, decided by measurement: #120.
- Check F (lens focus 1.3 m and the default distance). Open, decided by measurement: #121.
- Check H (mode change without a black frame in 0.2-0.5 s). Open, decided by measurement: #112.
- Colour: whether Android takes BT.601 for narrow pictures (vertical 936x1664). Open, decided by measurement: #74.
