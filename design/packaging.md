# Packaging and distribution

Status: Linux packages (AUR, `.deb`, `.rpm`, OBS, Nix flake, archive) exist and are published from a tag. Void, the Windows installer, winget and signing are being prepared before 0.2.0. nixpkgs, macOS packages and auto-update after 0.2.0.

## Decided

### Channels
| System | Channel | Status |
|---|---|---|
| Arch (x86_64, aarch64) | AUR: `prostir-bin` (prebuilt) and `prostir` (from source), one replaces the other | exists, published from CI |
| Ubuntu, Debian, Fedora, openSUSE | `.deb`, `.rpm`; repositories with updates on the openSUSE Build Service (OBS) | exists |
| NixOS, Nix | flake (`nix run github:prostir-app/prostir`, NixOS module, `nix develop`); nixpkgs through a PR | flake exists, nixpkgs after 0.2.0 (#302) |
| Any Linux | a tar.gz archive with `install.sh` (`--autostart`, `--uninstall --purge`) | exists |
| Void Linux | xbps-src template (glibc and musl; for musl a build from source only, release binaries are glibc); udev rules for eudev; checked with elogind and runit | before 0.2.0 (#213) |
| Windows (x64, ARM64) | own installer (Inno Setup) with the monitor driver; winget (a PR to `winget-pkgs` for the signed installer) | in progress |
| macOS | `.app` first with an ad hoc signature, Developer ID and notarization on demand (`macos.md`); separate Apple Silicon and Intel builds; Homebrew through the `homebrew-tap` repository | after 0.2.0 |
| Quest headset | Meta Horizon Store | `../roadmap.md` |
| Other Android headsets | APK in GitHub Releases with instructions for each headset, "experimental" | `../research/stores.md` |
| Steam Frame, headsets for PC | Flatpak (Flathub) or AppImage or tar.gz from the site into the home folder; without Steam | after 0.2.0 |

- Everything from one tag through the release workflow; each release carries `THIRD-PARTY-LICENSES.txt` (`scripts/third-party-licenses.py`).
- For the PC program Prostir does not make Flatpak, AppImage, Snap (the sandbox gets in the way of working with KWin, PipeWire, D-Bus), Scoop, Chocolatey. Flatpak or AppImage only for a build for Steam Frame and a component for PC headsets, if the sandbox does not get in their way.
- The app id and D-Bus name: `io.github.prostir_app.Prostir` (an underscore, because a hyphen is forbidden in D-Bus). The shortcut and icon in `packaging/`.
- Linux aarch64 in the build matrix, AUR, OBS, Nix and archives: right after 0.2.0 or in it, if cheap.
- The binary and `.deb`/`.rpm` are built in a container of the oldest supported distribution (Ubuntu 24.04, glibc 2.39). The real glibc floor is lower (hard versions up to 2.35; a binary from 2.39 runs on Debian 12 with a warning), but encoding on GStreamer 1.22 is not checked.
- Fedora: software encoding `x264enc` only from RPM Fusion (`gstreamer1-plugins-ugly`).

### Packages and KWin
- KWin 6.0-6.7 gives capture only to a program with a shortcut (`linux-desktops.md`). So every package has a shortcut with `X-KDE-Wayland-Interfaces=zkde_screencast_unstable_v1` and `Exec` with an absolute path to the real program (`/usr/bin/prostir`; in Nix to the real file, not to the wrapper `.prostir-wrapped`).
- `nix run` without a shortcut gets no access on KWin before 6.8: a clear message "run the installed Prostir", the headset does not reconnect every 10 s with the same error. On KWin 6.8 `nix run` works.
- A session sees new icons only after logging in again, so the tray passes the picture itself (pixmap) and the window has a built-in icon; the icon is looked up in `XDG_DATA_HOME` and all `XDG_DATA_DIRS`.
- Packages are checked in containers: real `.deb` (Ubuntu, Debian), `.rpm` (Fedora, openSUSE), AUR (Arch) and Nix are installed the way a person will install them (dependencies, shortcut, icon, service), launch and removal without traces. A table "environment, version, result" in the README.

### Void Linux
- Prostir already works without systemd: XDG autostart and its own socket watcher instead of `prostir.socket` (`login.rs`, `wake.rs`, `door.rs`).
- PipeWire on Void is enabled by hand: a hint in the README. GStreamer and VA-API from the Void repositories. Checked in a Void container (glibc and musl).
- A contribution to void-packages by their rules, before 0.2.0; a PR to nixpkgs after 0.2.0.

### Firewall with one button
- Ports: TCP 47830 (incoming), UDP 47831 (discovery); only for the home zone, not for public networks.
- Linux: the button "Allow Prostir in the firewall" in the settings window: firewalld through D-Bus with polkit, ufw through `pkexec ufw allow Prostir`. Packages ship ready rule descriptions (a firewalld service, a ufw profile) but do not open ports silently.
- NixOS: the module option `openFirewall = true`.
- Prostir itself detects an enabled firewall with closed ports and shows the button with an explanation; the headset hint "the firewall blocks" leads to it.
- Windows: the rule is set by the installer for the Private and Domain profiles; Public only by a button with UAC and an explanation of how to mark the network private. macOS asks by itself.

### Environment check at startup
- At startup Prostir determines the desktop, Wayland or X11, the version and whether capture is available. If something is wrong, it explains clearly in the settings window and in the headset ("bspwm (X11) is not supported yet…", "KWin does not give access to the screen: here is what to do"), and the headset shows the reason instead of reconnecting every 10 s.
- The environment matrix: each desktop with its older versions in distributions (Plasma 5.27 and 6.0-6.8, Hyprland, Mutter 46-49+, Sway, Wayfire, labwc) and dependencies (PipeWire, GStreamer with the minimum versions of `vapostproc`, `vah264enc`, `cudaconvertscale`, Mesa VA-API, NVIDIA, glibc). Minimum versions stated honestly in the documentation and in the environment check.

### Different versions on the PC and the headset
- Incompatible `PROTOCOL_VERSION`: both sides say what to update; the "incompatible version" page on the headset always has "Change PC" and a list of other PCs, an incompatible PC does not block discovery. The PC shows a notification "the headset has an old version, update it".
- Versions are compared by one semver function in the code with a test (a beta is lower than a release). `versionCode` is derived from the version by a formula and is always larger than in 0.1.x. In the store, before the public release, a closed channel for testers (#318).
- The release build already rejects builds with the protocol revision `+pN` (`same_revision_as(None, ...)`, a unit test); before the first beta there are still e2e in both directions and the "what to update" text in the window and the headset (#95).
- Compatible versions, but the feature is on one side only: on each side one table "feature → the other side's `caps` bit → why it is missing"; the switch is grey with a reason. Two reasons: "not in this version" (update the PC or the headset, with version numbers) and "not on this system or without permission" (an explanation from the PC). Test: the table covers every `caps` bit.

### Windows: installer and CI
The Windows module: `windows.md`.
- Inno Setup (free licence, one `.exe`, silent switches, `x64compatible` and `arm64`): licence; privacy policy and the counter flag; a list of what is installed (the monitor driver, the firewall rule, autostart). It installs into `Program Files\Prostir`, a Start menu shortcut with `AppUserModelID`, calls `prostir driver install` (an own SetupAPI call, because `pnputil` does not create the device node), a `Run` entry unless the person cleared the checkbox. MSI (WiX) only on request; MSIX does not install a driver.
- An update over an existing install: stops Prostir (`Quit`), replaces files, updates the driver. Removal removes the driver, hidden monitor nodes, Windows entries about them, the certificate from `TrustedPublisher` (only if the installer put it there), firewall rules, `Run`, the shortcut, `%LOCALAPPDATA%\Prostir`; `%APPDATA%\prostir` (the settings, paired headsets and key) only with consent.
- VB-CABLE (microphone) is not put in the package, only a link.
- GStreamer does not go into the Windows package: encoding through Media Foundation.
- CI: jobs `windows` (`windows-latest`) and `windows-11-arm`, `driver` (WDK, a one-off test certificate on the runner VM), the installer test (silent install, check, silent removal without traces). `release.yml` from the same tag: `prostir.exe`, the driver, the installer, an archive.

### Signing
- Windows: SignPath Foundation (for open projects); several repositories of one organisation and the fallback OV certificate: `windows.md`. Conditions: an OSI licence for all parts (GPL-3.0 with an additional permission only for the headset build with the store SDK); a build from source in CI; roles; 2FA on GitHub and SignPath; a "Code signing policy" section on the site and in releases; a privacy policy in the installer with the ability to turn off the counter; a warning about system changes and full removal; identical `ProductName` and `ProductVersion` in `prostir.exe`, the driver and the installer. Every release: a build in CI, a `signpath/github-action-submit-signing-request` request, manual approval.
- The driver is Prostir's own, so the question of "modified third-party software" does not arise.
- SmartScreen builds reputation for each file separately, even with a signature.
- macOS: first an ad hoc signature without Developer ID; Developer ID and notarization on demand (`macos.md`).
- Android: the same release APK key for the store and for the APK from GitHub; a larger `versionCode` for the store.

### Auto-update (after 0.2.0)
- Only a build from the project's own installer updates itself. CI embeds in each build its channel: `installer`, `aur`, `obs`, `nix`, `winget`, `brew`; packages from repositories are updated by their own tools. Builds from stores do not update themselves.
- Design: check for new versions through GitHub Releases, a download with an ed25519 signature check (the key is in the program), replacement and restart from the settings window with the person's consent. Windows: updating the driver needs administrator rights. macOS: replacing the `.app`.
- An APK not from the store: Android `PackageInstaller` (permission `REQUEST_INSTALL_PACKAGES`, the person allows installing from this source once and confirms each update; the same signing key).

### Unsupported desktops
- A fallback mode (showing existing screens through the portal without new virtual ones) after 0.2.0 (#324); until then an honest message from the environment check (#218).

## Open
- An APK auto-update prototype: whether Horizon OS shows the `PackageInstaller` window without developer mode; a design note after it. Open, decided by measurement: #299, #301.
- The Windows runner: an interactive session, a video adapter, IddCx on a VM. Open, decided by measurement: #158.
- Why the shortcut did not help on a live NixOS (KWin 6.5.6) (logs `kwin_core`, `kbuildsycoca6 --noincremental`). Open, decided by measurement: #317.
