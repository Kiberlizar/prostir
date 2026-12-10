# Windows: the virtual monitor driver

Status: agreed on 2026-12-10 (#161), before the driver's code (W6: #162, #163). The rest of Windows (capture, encoding, the installer, signing, CI of the program) is in [windows.md](windows.md).

Once merged, `ARCHITECTURE.md` and `INTERFACE.md` in [prostir-app/windows-drivers](https://github.com/prostir-app/windows-drivers) are the source for how the driver works and for the exact interface; this note keeps the decisions and their reasons.

## Decided

### What and where
- Prostir Display: a user-mode driver (UMDF 2) on IddCx, the indirect display class extension. Device Manager shows it as "Prostir Display"; the crate is `prostir-display` and the DLL `prostir_display.dll` (Cargo puts no hyphen in a library's file name).
- Its own repository with its own versions, [prostir-app/windows-drivers](https://github.com/prostir-app/windows-drivers) (GPL-3.0). A Cargo workspace: each driver is its own crate under `drivers/` (this one in `drivers/display/`), and `interface/` holds the control interface the drivers share with the program. No second driver is planned now.
- Windows 11 22H2 and later, x64 and ARM64. ARM64 is the same code built natively; the driver does not run under x64 emulation.

### Language: Rust only
- Rust, and no C++ in the project, not even as a fallback. The IOCTL types live in one `no_std` crate that both the driver and `prostir` compile, so they cannot drift; one language for the team and the reviews.
- Base: Microsoft's `windows-drivers-rs` (`wdk` 0.5.0, `wdk-sys` 0.5.2, `wdk-build` 0.6.0, released 2026-10-26; the owner's PC already built a UMDF 2.33 sample with `cargo wdk`). It has no IddCx, so we generate our own IddCx bindings with bindgen from the WDK headers, the way `windows-drivers-rs` does for WDF, and call IddCx through its function table as the inline functions of `IddCx.h` do.
- Known costs: `windows-drivers-rs` still calls itself early and not for production; much `unsafe`; LLVM 18 breaks ARM64 bindings (use 17, or 19 and later); `cargo-wdk` is a preview.
- The first W6 step is a spike: the adapter, one monitor, its swap chain drained, on x64 and ARM64. If something turns out impossible on IddCx from Rust there, the work stops and the design is decided again.
- IddCx versions: 22H2 has 1.9; 23H2 and 24H2 have 1.10 (HDR10, wide colour); 1.11 is the newest (D3D12, descriptors in DisplayID only). One binary built against newer headers runs down to 1.9 with runtime checks (`IddCxGetVersion`, `IDD_IS_FUNCTION_AVAILABLE`, from 1.11 `IddCxCheckOsFeatureSupport`). The WDK 10.0.26100 has the 1.10 headers; 1.11 needs the WDK 10.0.28000.

### Who owns what
- The driver: one root-enumerated adapter; monitors made and removed one at a time on request (`IddCxMonitorCreate`, `IddCxMonitorDeparture`); the one mode each monitor offers; the EDID; draining every swap chain; the hardware cursor; frames into shared textures. It keeps nothing on disk: a monitor lives exactly as long as the handle that asked for it.
- The program: which monitors exist, their size, rate, name and serial number (from `ScreenId`), the choice of render adapter, layout and scale (CCD, as in W8), encoding, all policy and limits.
- A size change uses `IddCxMonitorUpdateModes`, which keeps the monitor, so windows stay where they are (see Open).

### Frames and cursor
- The driver always drains the swap chain on its own thread and never waits for the program: a stalled swap chain stalls the desktop. Per monitor it keeps a ring of 3 textures shared with an NT handle and a keyed mutex, on the adapter the swap chain renders on. Each new frame is copied on the GPU into a free texture; if the program holds all three, the frame is dropped (the newest wins).
- The driver host runs as LocalService, so handles cannot be duplicated into the user's process. The textures get named NT handles, made by the driver with a DACL for the requesting user only (`WdfRequestImpersonate`), and the program opens them with `OpenSharedResourceByName` (see Open).
- Frame and cursor events reach the program by completing IOCTLs it keeps pending: no polling, and they end with the handle. Cursor: `IddCxMonitorSetupHardwareCursor`, then `QueryHardwareCursor2` (or `3` with HDR); the position with every event, the shape only when it changed, fetched by id. Windows then leaves the cursor out of the frames, and the headset draws it as a layer.
- Desktop Duplication stays the fallback and the path for physical screens (`Caps` says which one runs). Measuring the driver against Desktop Duplication stays mandatory (#473).

### Control interface and versions
- A device interface GUID, `DeviceIoControl`, `METHOD_BUFFERED` (out-direct for cursor shapes). The INF's SDDL lets in SYSTEM and interactive users only. A handle sees and removes only its own monitors.
- Session gate: the driver records each handle's session (`WdfRequestGetRequestorProcessId`, then `ProcessIdToSessionId`). It refuses `ADD` unless that session is `WTSGetActiveConsoleSessionId()`, and gives no frames to a handle whose session is away, so another user's desktop never reaches the program even if the program misses the switch.
- Calls: `VERSION` gives the interface major and minor, the driver version, the IddCx version, the most monitors and feature bits; `ADD {serial, w, h, refresh_mhz, name, flags}` gives `{monitor, adapter_luid, target_id}`; `UPDATE_MODE`; `REMOVE {monitor}`; `SET_RENDER_ADAPTER {luid}`; `WAIT_EVENT` gives `Frame {monitor, slot, number, qpc}`, `Cursor`, `Textures {monitor, generation, names, format, adapter_luid}` or `Gone {monitor, reason}`; `CURSOR_SHAPE {monitor, id}`.
- Every structure starts with its size, and fields are only appended; a reader takes what it knows and fills the rest with zeros (the protocol's append rule). New calls and flags are added beside the old ones. `VERSION` takes the app's `{interface_major, interface_minor}`, so each side knows which one is newer and the message says what to update: the driver, or the app. Another major version means the program runs on physical screens only until then. An older installer never downgrades a newer driver. The interface crate's tests run on Linux CI too.

### Limits
The driver reports up to 16 monitors. `MaxMonitorsSupported` is fixed when the adapter starts, so raising it later needs a driver update. The program keeps its own limits, as on the other systems: 6, or 10 with "No limits". The real limit is the GPU and the headset's decoder, which the program already handles.

### EDID
- Manufacturer code `PSR`, from ProStiR, kept as one named constant in the code. It is a code in no registry: the UEFI Forum stopped issuing three-letter PNP IDs at the end of 2024 (the way now is `CID` with a paid IEEE company ID, which we do not take). `PSR` is not in the official UEFI PNP ID list, checked on 2026-12-10 against uefi.org's export, whose last entry is from 2025-01-28; since no new codes are issued, no company will get it.
- A fixed product code; the serial number from `ScreenId`, so Windows remembers each monitor's place; one detailed timing. Sizes over 4095 px (and pixel clocks over 655.35 MHz) go into a DisplayID extension.

### Install and signing
- Beta (owner, 2026-12-08): the installer makes a one-off certificate for each PC, signs the driver catalog, adds the certificate to Root and TrustedPublisher and destroys the private key at once; an update makes a new one and removes the old; uninstalling removes all. A user-mode driver signed this way installed with no prompt on the owner's PC with Secure Boot and HVCI on (prototype).
- Later: SignPath Foundation signs the DLL and the catalog, and the installer adds the publisher to TrustedPublisher. The fallback is an OV certificate. No Microsoft attestation: it needs an EV certificate and a Partner Center account, and Microsoft describes it as being for testing.
- What uninstalling removes: [windows.md](windows.md) and [packaging.md](packaging.md).

### Updates
A driver update can ship without a new Prostir (#591).
- The driver has its own versions and releases in prostir-app/windows-drivers. The app's signed update feed lists the app and the driver separately.
- A driver release names the control interface version it speaks (`IOCTL_VERSION`). The app installs it only if it supports that version, and otherwise waits for the app update that does. An incompatible interface change is a new interface major version and ships together with the app that speaks it.
- The installer carries the newest driver, so a fresh install needs no download.
- Updates and the repair button (#681) both go through the same elevated helper.
- A failed update rolls back to the previous driver package, kept in the driver store.

### Failures
- The program crashes: its handle closes, `EvtFileCleanup` removes its monitors (if IddCx swallows `EvtFileCleanup`, the driver forwards `WAIT_EVENT` into a manual queue of its own, and the cancellation of those requests when the handle closes signals the loss); at the next start the program restores the physical modes (`SDC_USE_DATABASE_CURRENT`).
- The driver host crashes: UMDF restarts it a limited number of times. The program sees its handle fail, waits for the interface to come back (`CM_Register_Notification`) and adds its monitors back one by one; if it does not come back, physical screens only, and the program says why.
- Sleep, hibernation, Modern Standby: the swap chains are unassigned and the streams pause. On resume the adapter may start again; the driver then makes the monitors of open handles again with the same serial numbers and sends `Textures`.
- GPU reset or GPU driver update: the device is lost; the driver makes new textures (a new generation, maybe a new LUID), and the program opens them again and restarts the encoder with a keyframe. Forced on purpose with `dxcap -forcetdr`.
- Fast user switching: frames of another user's desktop must never reach the program. The program removes its monitors while its session is away from the console and adds them back on return; the driver gives a monitor's frames only to its own handle.

### Tests
- Any OS, in CI: the IOCTL layout, the EDID (checksums, serial number, timing), the monitor table and handle ownership behind a fake IddCx trait.
- `windows-latest` and `windows-11-arm`: build x64 and ARM64. If #158 shows that IddCx loads on the runner: install with a throwaway certificate, then add, update, remove, close the handle, and check that CCD sees the targets; frames only if the runner's basic render adapter gives a swap chain.
- A real PC: frames, cursor, sleep and hibernation, GPU reset, user switching, a laptop with two GPUs, integrated graphics, Snapdragon, and uninstalling compared with a snapshot, as in the prototype.

### Extension points
ARM64 (the same code, built natively); HDR (1.10: the FP16 flag and the `2` DDIs; `ADD.flags` and `Textures.format` exist now); more monitors (raise 16 with a driver update); the cursor in the frame (an `ADD` flag); D3D12 (1.11), only if measured faster; a session-0 service for the lock screen later (named textures already allow it); more drivers in the same repository, each its own crate.

## Open
- Whether IddCx loads on a CI runner without a real GPU. Open, decided by measurement: #158.
- On the owner's PC, with the first driver: whether Windows takes a mode outside the EDID's list through `IddCxMonitorUpdateModes` (if not, remove and add with the same serial number); UMDF's rule for restarting a crashed driver host; whether the monitors come back after sleep and hibernation as above; whether IddCx keeps the driver's own file object callbacks (`EvtFileCleanup`). Open, needs hardware: prostir-app/windows-drivers#3.
- Whether named textures with a DACL for the user open in the user's process with `OpenSharedResourceByName`; it decides the frame path. Open, needs hardware: #472, prostir-app/windows-drivers#4.
- Whether the driver installs with no prompt on a PC with Smart App Control on. Open, needs hardware: #471.
