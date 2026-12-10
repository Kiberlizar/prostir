# Prostir designs

This directory holds the agreed designs: how each part of Prostir is built and why. The code and [ARCHITECTURE.md](../ARCHITECTURE.md) describe how things are; the designs describe how they should be. What is still open is decided by a measurement or a check on hardware; each such question is one line in the "Open" section with a link to an issue. Tasks for these designs are tracked in [issues](https://github.com/prostir-app/prostir/issues) with the milestones "0.2.0" and "After 0.2.0".

Before starting a large issue, read the design for its topic. If the design and the issue disagree, ask in the issue.

| File | About |
|---|---|
| [roadmap.md](roadmap.md) | what goes into 0.2.0, what comes after, in what order |
| [space-and-clarity.md](space-and-clarity.md) | Quest 3 physics, the monitor size and resolution model, text clarity from the desktop to the eye |
| [layout-and-placement.md](layout-and-placement.md) | arrangement of monitors and PC screens, magnet, no intersections, editor |
| [eye-and-pose.md](eye-and-pose.md) | arrangement by the person's pose, view from the eye, lower limit |
| [headset-controls.md](headset-controls.md) | controls in the headset: handles, bend, hands and controllers, mouse hand |
| [cursor-and-input.md](cursor-and-input.md) | cursor as a separate layer, input from the headset to the PC |
| [video-pipeline.md](video-pipeline.md) | capture, encoding, streams, bitrate |
| [protocol.md](protocol.md) | protocol between the PC and the headset: layers and order, wire rules, numbers, what changes before the freeze |
| [transport-and-crypto.md](transport-and-crypto.md) | transport, lanes and delivery classes, encryption, pairing, paired headsets on the PC |
| [linux-desktops.md](linux-desktops.md) | KDE, GNOME, Sway, Hyprland, Wayfire, labwc, niri |
| [windows.md](windows.md) | Windows: monitor driver, Media Foundation, installer, signing |
| [windows-driver.md](windows-driver.md) | Windows: the virtual monitor driver (IddCx), its control interface, EDID, failures |
| [macos.md](macos.md) | macOS |
| [multi-pc.md](multi-pc.md) | several PCs on one headset, shared mouse and keyboard, clipboard |
| [cinema.md](cinema.md) | cinema: hall, screen light |
| [webcams.md](webcams.md) | the headset as PC webcams |
| [error-reports.md](error-reports.md) | error reports with consent |
| [local-api-and-mcp.md](local-api-and-mcp.md) | local API and MCP |
| [packaging.md](packaging.md) | packages, installers, updates |
| [site.md](site.md) | website |
| [tutorial.md](tutorial.md) | interactive tutorial |
| [themes-profiles-later.md](themes-profiles-later.md) | profiles, themes, languages and translation, and what comes after 0.2.0 |
| [research/stores.md](research/stores.md) | headset families and stores |
