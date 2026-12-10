# macOS

Status: after 0.2.0. The probe on real Macs showed that everything needed works without drivers. Before code a design note for the module is needed; it is written after 0.2.0 (#308).

## Decided

### Probe (`prostir-mac-probe`, one-off, the code does not become the product)
- The program `Prostir Probe.app`, double click, without an Apple signature (macOS 15 blocks a downloaded unsigned program: "Open Anyway").
- 16 checks, each on its own with its own timeout: system (version, model, processor, monitors), virtual monitors (`CGVirtualDisplay`, a private API: 1080p@60 HiDPI, several, 4K, 90/120 Hz modes, vertical 1440x2560, changing a live mode, arrangement), permissions (screen recording, Accessibility), ScreenCaptureKit capture, VideoToolbox encoding (HEVC and H.264, time per frame), sound of the system and of one app (macOS 13+), network (TCP and the UDP discovery port; needs the "Local Network" permission and `NSLocalNetworkUsageDescription`), mouse, control of the probe's own test window through the AX API (moving between monitors, size, full screen).
- A `.txt` report and a test video (its own test picture, hardware HEVC); the report is sent only with the person's consent through a temporary report channel (secrets only in CI secrets). Built by a separate workflow on `macos-latest`, universal.
- Results (M1 and M2, macOS 26 and 27): virtual monitors, HiDPI, 90/120 Hz, resizing, arrangement, a separate cursor, network work; window control through AX works from the main thread; video from the M1 (HEVC Main, 5.1, 1080p60, 5.3 Mbit/s, 8 ms per frame in the encoder) plays smoothly on the Quest 3 (files for the Quest player are to be opened only through MediaStore, not `file://`).
- Failed or not checked: a virtual 3840x2160 without HiDPI does not appear (HiDPI seems mandatory from 2560 on the longer side); clicks and keys were not sent (the test window did not land on the virtual monitor, a safeguard fired); `MaxFrameDelayCount` and `PrioritizeEncodingSpeedOverQuality` are not supported on M1 and M2 (−12900); the 4K measurement of ~100 ms from submission to output looks like a queue or a measurement artefact.
- Known platform facts: HEVC without `EnableLowLatencyRateControl` can be twice as fast; there is no AV1 encoder in VideoToolbox; Mac Wi-Fi stalls for 40-80 ms every second; an ad hoc signature resets permissions after every update.
- What moves into the module is knowledge (which calls, parameters, permissions), not code: the `CGVirtualDisplay` wrapper, the ScreenCaptureKit stream delegate, the VideoToolbox session settings. The module has a different shape: the `Desktop` platform contract, long-running streams, frames without copies, recovery, tests.

### Module parameters
- Two separate builds, Apple Silicon and Intel (not universal: few people have Intel, the size doubles).
- Oldest macOS 14 (Sonoma).
- First without a Developer ID key; signing and notarization are decided by demand from people (#312). Until then an ad hoc signature: Gatekeeper asks for "Open Anyway", and the screen recording and accessibility permissions are asked again after every update. This is honestly described on the site and in the README.
- Checking without a headset: the fake headset `prostir-probe` on the Mac (saves each monitor's video and the sound), the video is played on the Quest; `PROBE_SEND` is extended (clicks, wheel, touch, keys, changing monitors). At the end at least one check with a real headset.
- The headset microphone on Mac needs a driver, a virtual camera is a CoreMediaIO extension (`webcams.md`): both after the first version of the module.
- Packaging: `.app` and Homebrew through a separate repository `homebrew-tap` (`packaging.md`).
- The settings window (eframe) uses the `wgpu` renderer (Metal) on macOS, because Apple's OpenGL is deprecated and frozen at 4.1. Linux and Windows stay on `glow` (faster start, smaller binary). It is one target-specific line in `crates/prostir-window/Cargo.toml`, with no change to the window code. Nothing else in Prostir needs wgpu: capture and encoding use ScreenCaptureKit and VideoToolbox, and the headset has its own renderer.

## Open
- How to check input (clicks, keys) on a virtual monitor on Mac. Open, needs hardware: #311.
- 4K without HiDPI, choice of modes (HiDPI from 2560). Open, needs hardware: #309.
