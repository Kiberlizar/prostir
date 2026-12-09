# Windows

Status: in 0.2.0. Steps W1-W3 are done (CI for crates without a platform, a core without Unix, the skeleton `platform/windows/`); the rest is ahead.

## Decided

### Basis
- Windows is on an equal footing with Linux. A prototype on a real PC checked the monitor driver, capture and encoding (1.5-1.7 ms at 1080p).
- Own virtual monitor driver in Rust (IddCx, user mode): `windows-drivers-rs` with own IddCx bindings; each monitor on its own, serial number from `ScreenId`; monitors are removed in `EvtFileCleanup` when the Prostir process disappears. From virtual-display-rs (MIT, with attribution): the IddCx call macro, EDID and the swap chain loop.
- Driver interface: `VERSION`, `ADD {w,h,refresh,serial,name}`, `REMOVE`, `SET_RENDER_ADAPTER {luid}` (a laptop with two graphics cards), then frames and cursor. Access only for the interactive user and the system.
- The driver note is written now, before W6 (#161): the IOCTL format, the number of monitors (the limit as in "No limits", 10), modes, shared texture and keyed mutex, sleep and hibernation, fast user switching; each monitor on its own.
- EDID: own manufacturer PNP ID registered with the UEFI Forum (read the terms first); until then a temporary code that is not in the registry, never someone else's.
- The driver is full from the start: frames straight from the driver's swap chain (shared GPU textures with an NT handle and synchronisation, the same adapter) and the IddCx hardware cursor as a separate layer. Desktop Duplication for physical screens and as a fallback if the driver path does not work on some card or build (`Caps` says so honestly). A "driver versus DDA" measurement is mandatory. WGC is only a fallback.
- Encoding directly through Media Foundation (the encoder comes with the graphics card driver), without GStreamer; checked by measurement. Software fallback: Microsoft's H.264 MFT. MFT settings: `CODECAPI_AVLowLatencyMode`, CBR, no B-frames, GOP 0, IDR on request `CODECAPI_AVEncVideoForceKeyFrame`.
- Known low-latency techniques: DDA → `VideoProcessorBlt` BGRA→NV12 on the card → hardware MFT; pacing `CreateWaitableTimerEx(HIGH_RESOLUTION)`, MMCSS, `ES_DISPLAY_REQUIRED`, DSCP through qWAVE; the Wi-Fi mode "media streaming" for the length of the session.
- Repositories: the app, PC and protocol together (`prostir-app/prostir`); the site separately (`prostir-app/site`); the driver separately with its own versions (`prostir-app/prostir-display-driver`, the IOCTL crate in it).
- Before the beta a check on integrated graphics (Intel Quick Sync, AMD VCN, Qualcomm Adreno on ARM64) and laptops with two graphics cards is mandatory: monitors are drawn and encoded on one card (`SET_RENDER_ADAPTER` to the card with the better encoder), H.264 where there is no H.265. Where: the runner `windows-latest` (monitor creation only), `windows-11-arm`, real hardware with testers.
- A Windows probe, as for macOS (`macos.md`): a program started by double click checks the hardware (graphics cards and MF encoders, integrated and two cards, DDA, monitor creation, WASAPI sound, network, input, ARM64) and sends a report with consent through a temporary report channel (secrets only in CI build steps). Design note first.
- Sound: WASAPI loopback of an explicit device. The headset microphone only through VB-CABLE or another existing virtual cable (not in the package, only a link). There is no kernel sound driver of its own.
- Settings: the one settings directory is the roaming application data folder, `%APPDATA%\prostir\` (`store::config_dir`, a known-folder call): the key, `settings.txt`, `screens.txt`, `headsets.txt`, the sockets' watcher and the counter. Caches go to `%LOCALAPPDATA%\Prostir` once there are any. Files are written whole by `prostir-files`, without syncing the directory (Windows cannot open a directory as a file); CI runs the store's tests on Windows.
- Monitor scale: the undocumented `DisplayConfigSetDeviceInfo(-4)`; if it breaks, 100% stays with an explanation. Steps 100/125/150/175/200%.
- Minimum Windows: 11 22H2+ (x64, ARM64); Windows 10 "may work, not checked", without single-app sound. ARM64 is built and tested in CI, "experimental", until confirmed on Snapdragon; one codebase for `aarch64-pc-windows-msvc`; the driver does not work under x64 emulation.

### What Windows can and cannot do
- The same as Linux: virtual monitors, physical screens and first run, encoding on the graphics card without a copy, sound, cursor as a layer, input from the headset (`SendInput`), windows and panels, the sound source by window, tray, `prostir ctl`, MCP, autostart, consumes nothing when idle, USB through `adb reverse` (if `adb` is there), an installer with the driver and a firewall rule, full removal, `winget`.
- Honestly worse (and the person is told): microphone only with a virtual cable; sound may also stay in the speakers; no reading of PC notifications (needs MSIX package identity); windows run as administrator (UIPI) and the secure desktop (UAC, sign-in screen) do not accept input; `adb` is not in the package.
- Lock screen and UAC: `DisplayState::Paused` (`protocol.md`).
- Shared mouse: Windows as both target (`SendInput`) and source (low-level hooks), both mandatory in 0.2.0 (#287).
- Not in 0.2.0: a kernel sound driver, a Windows service (needed for frames over the lock screen and UAC), MSIX and Microsoft Store, Scoop and Chocolatey, AV1, Windows 10 as supported.

### Installer, CI, signing
- Inno Setup (ARM64 from 6.3): licence, privacy policy and the counter flag, a list of system changes; `Program Files\Prostir`; `prostir driver install|remove`; firewall rule for Private and Domain (Public only by a button with UAC); a `Run` entry. An update over an existing install stops Prostir and updates the driver. Removal removes the driver, hidden monitor nodes, GraphicsDrivers and PerMonitorSettings entries, the publisher certificate (only if the installer put it there), firewall rules, the shortcut, `%LOCALAPPDATA%\Prostir`, and `%APPDATA%\prostir` only with consent; after that `SetDisplayConfig(SDC_USE_DATABASE_CURRENT)`. Details: `packaging.md`.
- CI: job `windows` (`windows-latest`) and `windows-arm64` (`windows-11-arm`), job `driver` (x64 and arm64 build, a one-off test certificate on the runner VM, IOCTL tests), the installer test, `release.yml` with SignPath signing through manual approval.
- Signing: SignPath Foundation. Conditions: an OSI licence, a build from source in CI, MFA, a "Code signing policy" section on the site, a privacy policy with the ability to turn off the counter, the project already released in the form that is signed. The application comes after the first unsigned beta from CI (W11). Until approval, an unsigned beta in GitHub Releases, SmartScreen will warn; an unsigned driver is not installed on people's PCs, Prostir's own root certificate is not given to people (a beta without virtual monitors or for testers only). Fallbacks: an OV certificate, otherwise Windows without virtual monitors in 0.2.0 and with them in 0.2.n. Whether one SignPath project covers several repositories of one organisation is asked of SignPath by letter before the application; if one project is one repository, the driver is signed in the release workflow of the main repository (#179).
- Antivirus: the project's own release files (they are public anyway) are checked on VirusTotal automatically in `release.yml`; people's files are sent nowhere.

### Steps
W1 CI for crates without a platform (done) → W2 a core without Unix (done; `start_detached` and `on_quit_request` are still empty) → W3 platform skeleton (done) → W4 runner check (interactive session, video adapter, whether a UMDF driver loads) → W5 system parts, local API channel → W6 driver (driver note first) → W7 capture and encoders (MF directly) → W8 desktop CCD → W9 sound, tray, toasts, windows, `SendInput` → W10 installer → W11 unsigned beta and the SignPath application. Each step in its own PR.
Before the socket watcher on Windows a note on handing over sockets (`WSADuplicateSocket`) is needed.

## Open
- CI runner: an interactive session, a video adapter, whether IddCx loads on a VM without a real graphics card (W4). Open, decided by measurement: #158.
- The ADB driver for Quest on Windows 11; the default network profile in newer Windows builds. Open, decided by measurement: #357.
- AMD integrated graphics for AMF on typical Ryzen PCs. Open, needs hardware: #356.
