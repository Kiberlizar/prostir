# Cinema

Status: after 0.2.0; the design is agreed, the look of the hall is chosen from a prototype; the code is not written. Everything here is additive through `caps`, so nothing is needed before the protocol freeze. The simple cinema mode, already in `dev/0.2.0`, stays in 0.2.0.

## Decided
- Goal: a hall with a floor, screen light falls on the surroundings (the floor and walls glow with the colours of the film), as in YouTube VR. The video stays a compositor layer (clarity is not lost), the hall is drawn in the eye buffer behind it.
- The look of the hall is chosen from a throwaway prototype of two variants: (a) a void with a floor that shows glints from the screen; (b) a real hall as a 3D scene. The `cinema-look` prototype is not merged, then `cinema-room`.
- Screen: distance 4 m (convergence 0.9°, divergence −0.5 D). Seats: back row 45° (3.3 m, p 0.62 for 1080p), middle 56° (4.25 m, p 0.79; default), first row 68° (5.4 m, p 1.01). Layer smoothing by the rule p < 0.9. The monitor mode in the cinema does not change (video is not text). The monitor's own bend applies here too. Lying down: home tilt (`eye-and-pose.md`). There are no handles or other monitors in the cinema; `Place` is refused in the cinema.
- Hall: floor, two walls, ceiling, back wall, 12×6×16 m, the screen on the front wall, its bottom edge 1.2 m above the floor; rows of dark chair silhouettes below the line of sight for scale. Surroundings: "Hall" (default), "Dark" (on the Quest 3 LCD black is grey), "Room" (cameras, dimmed, like `RoomDim`).
- Screen light: the headset does not see the pixels of the frame (video goes straight into the layer), so the PC computes an 8×4 grid of average frame colours (sRGB, 96 bytes; a second branch after capture, `vapostproc` down to 16×8 and averaging on the CPU) 15 times a second only for the display in the cinema. The `Glow` message goes in the stream lane with the frame's `pts_us`, so the light does not run ahead of the picture; the headset smooths it in time (150 ms).
- Headset: the screen as an area source of 32 cells; the cell weights for the hall's vertices (~3000) are computed once when the hall is built (form factor, no shadows); each frame the vertex colour = weight matrix × 32 colours (< 0.1 ms, no allocations); the floor also has a blurred mirror reflection (Fresnel). Light intensity: slider 0-100, default 60. Dithering (blue noise ±1 least significant bit) is mandatory: banding in dark gradients is the main flaw of VR cinema halls. Without `Glow` (an old PC) the hall has constant dim light.
- Frames: a 24 fps film on a 90 Hz display judders (3-4-4-4). The headset measures the `pts_us` intervals and on a match with 24, 25, 30, 50, 60 sets the display rate 72 (24), 90 (30), 120 (24, 30, 60; for 25 and 50 also 120) through `XR_FB_display_refresh_rate` and restores the old one on exit; frames are shown evenly with a reserve of one frame, sound is delayed by the same amount. 120 Hz heats more and drains the battery; 72 is enough for 24 fps.
- The PC's virtual output is 60 Hz, so on the `Cinema` part the PC sets an output rate that is a multiple of 24 and 30, where the desktop can (120 Hz: Sway, Hyprland, own Windows driver; KWin and Mutter: #146, #212).
- Film profile in the encoder: B-frames 2, reference frames 3, `target-usage` 2-4, GOP 2 s, bitrate as chosen; for 1080p24 25-40 Mbit/s is enough; expected quality like a 30-40% higher bitrate (measurement #145); latency does not matter here.
- Settings in `settings.txt`: `cinema-seat back|middle|front`, `cinema-room hall|dark|room`, `cinema-glow 0..100`. Protocol: headset part `Cinema { display, glow }`, PC message `Glow` (`protocol.md`).
- Player control from the headset, a player window to full screen automatically, sleep prevention: in media control (`cursor-and-input.md`).
- Branches: `cinema-pc` (`Glow`, film profile, output rate, part `Cinema`; can start after `proto-size`), `cinema-look` (prototype), `cinema-room` (hall, per-vertex light, reflection, dithering, seats, display rate, settings).
- After 0.2.0: avatars for shared viewing, when there are several headsets per PC.
- Stereo 3D for the cinema and panels is not in 0.2.0; later side-by-side or top-bottom stereo as a display property through `caps` (#322).

## Open
- Look of the hall: variant a, b or a hybrid. Open, decided by measurement: #147.
- Check I in the headset: light intensity, banding in the dark, the light does not run ahead of the picture. Open, decided by measurement: #149.
- 120 Hz of the virtual output in KWin and Mutter; the gain from the film profile. Open, decided by measurement: #145, #146, #212.
