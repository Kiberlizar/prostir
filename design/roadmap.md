# Roadmap

## Principle
- Release often, straight to the Meta Horizon Store; the first release, 0.2.0, must be whole, not intermediate.
- Everything that changes existing protocol messages is done before 0.2.0; after the release the protocol is frozen, and anything new goes only through capabilities (`caps`).
- There is no separate 0.1.4: the next release is 0.2.0.

## 0.2.0
Scope: Linux finished, Windows, two PCs on one headset. Prostir will be in the Meta Horizon Store.

### Already in `dev/0.2.0`
- Monitors on KDE Plasma, Hyprland, Sway, GNOME (`design/linux-desktops.md`).
- Cursor as a separate layer on KDE and wlroots (`design/cursor-and-input.md`).
- Physical PC screens in the headset, arrangement in rows, the PC desktop built from rows, "Line up", magnet, exact intersection of curved monitors (`design/layout-and-placement.md`).
- Arrangement profiles, cinema, PC sound, headset microphone.
- Key rotation and a hybrid post-quantum handshake; the pairing defined in `PROTOCOL.md` and pinned by test vectors (`design/transport-and-crypto.md`).
- The message layer as the protocol: order within a lane only, delivery classes, lanes shuffled in tests (`design/protocol.md`, `design/transport-and-crypto.md`).
- Protocol readers that never panic on foreign bytes, a bounded headset setup, fuzzing targets; `cargo-deny` in CI and Dependabot; the pairing code kept out of MCP (`design/local-api-and-mcp.md`).
- Virtual input on the PC and the "input" permission (`design/cursor-and-input.md`).
- Local API, `prostir ctl`, MCP, arranging from the PC through them (`design/local-api-and-mcp.md`).
- HEVC through VA-API in the "Sharper text" mode, early refinement, rate by gaze (`design/video-pipeline.md`).
- Windows: CI for platform-free crates, core without Unix, a skeleton of `platform/windows/` (`design/windows.md`).
- No sharpening of a monitor's layer in "Auto" (`design/space-and-clarity.md`).

### Still to do
- One record per paired headset in `headsets.txt`, written off the control loop, forgetting that waits for the disk, one settings directory (`%APPDATA%\prostir` on Windows) (#360, `design/transport-and-crypto.md`).
- `spake2` 0.5 once 0.5.0 is stable (#45, `design/transport-and-crypto.md`).
- Adding a language takes one file: checks, a status report, `TRANSLATING.md` (#361); translations into more languages (#362) (`design/themes-profiles-later.md`).
- New controls in the headset: handles, own bend, "Mouse hand", active mouse hand (`design/headset-controls.md`).
- Space, size and clarity: resolution by angle at 100%, "Text size", bend that keeps the arc, presets by angle (`design/space-and-clarity.md`).
- Eye and pose: home with tilt, desk as a limit, "Arrange", height hint (`design/eye-and-pose.md`).
- Arrangement editor in the PC settings window (`design/layout-and-placement.md`).
- Wayfire and labwc (`design/linux-desktops.md`).
- Windows in full: monitor driver, Media Foundation, sound, input, installer, signing (`design/windows.md`).
- The local API on Windows through a named pipe, so the settings window on Windows talks to the service (#160, #651, `design/local-api-and-mcp.md`).
- Two PCs on one headset: shared mouse and keyboard (Windows as both target and source), clipboard, with their protocol messages before the protocol freeze (#180, `design/multi-pc.md`).
- Headset as a PC webcam: first the "as in the headset" view without a camera (#236, #305, `design/webcams.md`).
- Greyed-out switches with a reason when the feature is missing on the other side (`design/packaging.md`).
- Adaptive bitrate and diagnostics, including traffic per monitor in `ctl status` (`design/video-pipeline.md`).
- Quick fixes: latency by stage, self-recovery of a frozen picture, "Save log" in the headset, KDE output refresh rate (`design/video-pipeline.md`).
- "Copy report", "Copy report for AI" and an issue template; the error reports themselves after 0.2.0 (`design/error-reports.md`).
- Convenient detaching of windows on one PC: a gesture prototype, only if time is left.
- Interactive tutorial on first launch (`design/tutorial.md`).
- New website (`design/site.md`).
- Packages: AUR, OBS, Nix, Void (xbps-src), winget (`design/packaging.md`).
- Split `world/mod.rs` into modules by moving code only, before the new controls.
- At the end: protocol freeze, full code review, documentation, release (`design/protocol.md`).

### Order of work
1. Probe `spike-mode` (resizing an output in place in KWin) and `clarity-auto`, then `bench-tools`.
2. `b2-curve` together with `proto-size`; then `b2-menu` together with `size-core`.
3. `eye-pose` together with `b2-handles`; `pc-mode` (PC files only).
4. `eye-apart` together with `size-ui` (after `b2-menu`).
5. `size-world` (after `eye-apart`, `size-core`, `proto-size`) together with `eye-menu` (after `size-ui`).
6. `rows-by-angle` (after `size-world`).
7. Windows in steps W4..W11, then two PCs on one headset (checked with a Linux + Windows pair).
8. Tutorial, website, packages, protocol freeze, code review, release.

- Chain on `world/mod.rs`: `b2-curve` → `eye-pose` → `eye-apart` → `size-world` → `rows-by-angle`.
- Chain of menu and texts: `b2-menu` → `size-ui` → `eye-menu`.
- The PC branches (`proto-size`, `pc-mode`) run in parallel with both chains.
- Before 0.2.0, old bugs of unknown state are checked.

### Open for 0.2.0
- Datagram video (UDP) in 0.2.0 or in 0.3.0 (`design/transport-and-crypto.md`). Open, decided by measurement: #96.
- Blocks the release: the independent review of the hybrid handshake, with a written security argument in `PROTOCOL.md`; an AI reviewer (Claude Opus or similar) reads the handshake against `PROTOCOL.md` and the test vectors (#46, `design/transport-and-crypto.md`).

## Versions
- 0.2.0 for everyone → fixes in 0.2.n (protocol and formats compatible) → new things in 0.3.0, 0.4.0 → 1.0.0.
- Branches after 0.2.0: `release/0.2` for fixes, `dev/0.3.0` for new work; each fix is merged into `dev` too.
- The promise of a stable protocol starts with 1.0.0. If a bug is found in the 0.2 protocol, 0.3.0 ships with a new `PROTOCOL_VERSION`.
- Conditions for 1.0.0: no known serious bugs, stable settings and profile formats, tested on different PCs, Wi-Fi and graphics cards (Windows too), review of all the code, documentation and website; an `rc` comes before it.
- The release build already rejects builds with a protocol revision (`+pN`); before the first beta there is still e2e in both directions and a "what to update" text (#95).

## After 0.2.0
- macOS: separate builds for Apple Silicon and Intel, minimum macOS 14; ad hoc signing first, Developer ID and notarization on demand (`design/macos.md`).
- The headset's own camera as a separate webcam, with its own permission and a visible indicator; the "as in the headset" view is in 0.2.0 (`design/webcams.md`).
- Cinema in full, through `caps`: the hall, screen light, display refresh rate matched to the film frames, the cinema look prototype and the encoder profile for films; the simple cinema mode stays in 0.2.0 (`design/cinema.md`, #143 to #150, #458 to #462).
- Media control and now-playing from the headset, through `caps`: MPRIS on Linux, a Now playing row or a wrist panel, the player full screen, no sleep while playing (`design/cursor-and-input.md`, #154 to #157, #463 to #466).
- Error reports with consent (`design/error-reports.md`).
- Auto-update for builds from Prostir's own installer and for APKs not from a store (`design/packaging.md`).
- Monitor roll: any angle, a real and a rotated vertical monitor.
- Vertical bend, bend of each monitor from the PC editor, tilt and turn of each monitor from the PC.
- Several headsets on one PC, roles; avatars for shared viewing in the cinema.
- Skins and themes: hands, panoramas, rooms, sounds, frames, a gallery of themes (`design/themes-profiles-later.md`).
- Exchange of profiles and setups as `.prostir`.
- A window of PC A over the screens of PC B, a window onto a physical screen of another PC, app Handoff.
- An Android phone as a monitor.
- VR games from the PC: "Play in VR" and an own OpenXR runtime (`design/cursor-and-input.md`, `design/themes-profiles-later.md`).
- Datagram video, if it does not make it into 0.2.0 (`design/transport-and-crypto.md`).
- Other headsets and stores: Pico, Android XR, Vive, Steam Frame, headsets for PC (`design/research/stores.md`).
- Other desktops: niri (after virtual outputs are merged), X11, COSMIC, Linux aarch64 (`design/linux-desktops.md`).
- Video: a lossless lane for still text, AV1, ROI, shares of the bitrate by gaze, 10 bit and HDR, only based on measurements (`design/video-pipeline.md`, `design/space-and-clarity.md`).
- Cursor and input: cursor as a layer on GNOME and Windows, two-finger multitouch, on-screen keyboard, a photo of the keyboard and layout, dragging files between PCs (`design/cursor-and-input.md`).
- GNOME Shell extension for windows and focus (`design/linux-desktops.md`).
- Packaging: nixpkgs, Homebrew, Flatpak or AppImage for Steam Frame (`design/packaging.md`).
- MCP: resources and subscriptions (`design/local-api-and-mcp.md`).
- Sticky notes in space; drawing in the air.
- CI only on PRs, `merge_group` and push to `main`, with cancellation of stale runs; a rule for the branch `dev/0.2.0` with required checks and a merge queue (#219).
- Code cleanup, planned and not dropped: the code cleaned crate by crate of `unwrap`, `expect`, `lock().unwrap()` and implicit `Arc` clones, then the lints `clippy::unwrap_used`, `clippy::expect_used`, `clippy::clone_on_ref_ptr` across the whole workspace (#69); broader code refactoring.
