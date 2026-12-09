# Profiles, setups, themes, languages, notes, phone, other headsets, PCVR

Status: in 0.2.0 only profiles as saved arrangements and languages as `.ftl` files; everything else here is after 0.2.0. Themes, setups and profile exchange need a design note.

## Decided

### What is in 0.2.0 and what comes after
| Topic | 0.2.0 | After 0.2.0 |
|---|---|---|
| Arrangement profiles | in the headset: a list, "Save as profile", renaming from the PC | profile exchange, a library on the PC |
| Languages | one folder `lang/<code>.ftl`; a new language is one file, with checks, a status report and a guide for translators (#361) | "Add a language…" from the PC into the headset, Weblate, scripts beyond Latin, Cyrillic and Greek |
| Skins (hands, background, room, sounds, decorations, a palette from a file) | no; menu colours are gathered in one place, if cheap | yes |
| Setups `.prostir`, a component library | no | yes |
| Sticky notes | no | yes; drawing in the air later |
| Phone as a monitor | no (several PCs per headset as the basis) | an Android app |
| Rooms together over the internet | no | postponed indefinitely |
| Other Android headsets | APK from GitHub Releases, "experimental" | manufacturer modules, stores |
| Steam Frame, headsets for PC, VR Box | no | in separate steps |
| "Play in VR", own PCVR | no | yes; own PCVR most likely 0.4+ |

### Profiles
- A profile is a saved arrangement: which monitors (sizes, scale, main, which PC screens are shown) and where they stand. There are no ready-made profiles; cinema, background, curve and layouts stay separate settings on top of a profile.
- A list without fixed slots (limit 20), "New profile", deletion with confirmation, the feedback "Saved to '<name>'", highlight of the active one. Renaming from the PC with the command `RenameProfile`; in the headset together with the virtual keyboard.
- They live in the headset (`profiles.txt`); the shown PC displays as `DisplayKey` (PcId + DisplayId). Each shown PC display has its own place. A display of another or a vanished PC is not shown, but its place stays; a profile for several devices applies what is present and does not take the places of absent ones; joined rows within one PC. In place of an absent PC nothing is drawn in the space (the place stays empty); in the profile menu a line "<PC> not connected" (#184).
- There is no backup of profiles on the PC in 0.2.0: the headset owns the profiles, `Profiles` and `Profile` do not change; a backup can be added later through `caps`.
- An unreadable headset file is set aside as `*.old` (one copy); 0.1 data is not migrated.

### Setups and library
- A setup as one archive: a zip with the extension `.prostir`, inside `manifest.toml` (kind, format version, components) and component folders: arrangement, hands theme, background, room, menu look. A separate component is the same archive with one part.
- Export: checkboxes for what to include; the archive is self-contained. Import: a view of what is inside, a choice of what to apply; components are unpacked into the library as separate objects (those identical in content are stored once), the setup in the config refers to them.
- Security: data only, no code and no plugins; a strict format with limits (size, number and size of textures and models, number of monitors); no `../` and no symbolic links, content by hash; pictures and models through safe decoders in Rust with re-encoding into its own format; shaders of procedural backgrounds are not included in distributed profiles or are limited to a set of parameters; import only through the PC, parsing in a separate process without network and without access to the person's files; fuzzing with corrupted and malicious files.
- The archive format is separate from `profiles.txt` and does not touch the protocol.
- The setups note is after 0.2.0 (#294). Direction: a profile is only an arrangement; someone else's arrangement on another PC is matched by monitor sizes; the room photo is not exported by default. The description for the gallery (name, author, preview, version) and the archive size limit for the headset's memory are decided in the note.

### Themes
- A theme is a folder or a zip: `theme.toml` + `hands.glb` + `background.jpg` or `.frag`; hands, background or room, and menu look can be separate. It is added by dragging into the settings window on the PC (which passes it to the headset in chunks with the lowest priority) or by opening the file in the headset. A PR with a theme into the repository's themes folder with a correctness test.
- Hands: glTF 2.0 (`.glb`), a skeleton of the 26 OpenXR joints with the same names, a `.blend` template; without modelling: colour, transparency, fingertips only. Controller input profiles separately, as data.
- Background: a 360° panorama (2:1, mono or stereo top-bottom) as a `XR_KHR_composition_layer_equirect2` layer, a `yaw` turn; a 3D room `.glb` with light baked into textures (`KHR_materials_unlit`), on the real floor; the monitors stay compositor layers over the scene.
- Live room: spatial sounds at points (fields as in `KHR_audio_emitter` or `[[sound]]` in `theme.toml`), random one-shot sounds, variants (`[variant.night]`), seats (`[[seat]]`), the room light follows the average colour of the monitors.
- Background sound (a loop plus random one-shots) and sound effects of hands and controllers in the hands theme: short OGG or WAV up to ~1 s, a rate limit, own volume, paused in the cinema and when the PC sound is loud; together with vibration; hands without vibration get sound as feedback.
- Procedural background: a GLSL ES shader, draws into the panorama texture at a low rate, a still one is not redrawn.
- Check on loading: a corrupted file, a glTF without a skeleton or a shader that does not compile give the standard theme and an explanation. The budgets (triangles, textures, shader) are soft: over a budget Prostir says what is too big and what it risks, and offers "No limits" (one setting for all budgets, owned by the headset).
- The menu look in a theme is only a palette (accent, background colour and transparency, text, possibly rounding); fonts and placement are not; a contrast test rejects the unreadable; a light palette for AR glasses.
- Decorations: a nine-slice menu frame outside the menu's working area; the monitor frames are all in one background layer behind the monitors (the number of layers is limited). A frame only along the outer edge of a joined group, so that seams stay exact; after 0.2.0 (#292). Furniture and brackets later.
- A theme gallery on the project site.

### Languages as data
- Fluent (`.ftl`, the `fluent` crate): plurals and gender. One folder `lang/<code>.ftl` for the headset, the window and the PC program, identifiers with the program's prefix (`headset-`, `window-`, `pc-`), a test that the file has everything each program needs.
- English is complete and the reference for every other language; Ukrainian is built in too. What is untranslated is shown in English, message by message. `lang/dev/<code>.ftl` holds the headset's "For development" texts.
- Adding a language takes one file and no Rust (#361): `prostir-lang` builds `BUILTIN` from the files in `lang/` (a build script), so a new `lang/<code>.ftl` appears in the language lists of all three programs.
- A dropped-in file adds or overrides a language without a rebuild: `~/.local/share/prostir/lang/<domain>/<code>.ftl` on the PC (`$XDG_DATA_HOME`, then `$XDG_DATA_DIRS`), `Android/data/dev.prostir.client/files/lang/` in the headset. "Add a language…" from the PC after 0.2.0 together with themes.
- Checks for every language file in the normal test run, with messages a translator can act on: it parses and has `language-name`; every message exists in English and uses the same variables and terms; every character is in the headset's font; the texts fit where they are shown (the menu's layout tests run for each language); the text rules of English (no em or en dashes). A partial file passes; a broken or ill-fitting one fails with a clear message.
- A status command prints for each language how many messages are translated, which are missing, and which changed in English since they were translated, and whether the language is ready: a language ships once it covers the menus a person sees first (pairing, monitors, settings). `prostir ctl lang check FILE.ftl` runs the same checks on one file.
- `TRANSLATING.md`: starting a language (copy `en.ftl`, translate, run one command), Fluent plurals and variables, the tone (neutral, written for the person using the app), a short glossary (monitor, headset, PC, pairing, profile), trying it without a rebuild, sending it; CONTRIBUTING.md and AGENTS.md point to it. Translators are named in a comment of their file and on the About page.
- Translations come as pull requests with `.ftl` files, or a file attached to the translation issue (#362), and become built in. A hosted Weblate project (it reads and writes Fluent and opens pull requests) comes when the first translator without git asks.
- The headset draws Noto Sans (Latin, Cyrillic, Greek) without shaping. Arabic, Hebrew, Devanagari, Chinese, Japanese, Korean and Thai need a font and text shaping of their own, after 0.2.0; until then the checks refuse such a language with a clear message instead of empty boxes.
- Controller profiles, keyboard layouts and size sets for "Add a monitor" will also be data.

### Notes and drawing
- Sticky notes: a panel like the menu (tiny-skia, fontdue), on the wall, next to a monitor or on a monitor; text from a physical keyboard, the clipboard, the virtual keyboard; they go into the setup; many notes in one layer.
- Drawing in the air: lines as a 3D mesh in the projection layer, colours, thickness, an eraser, "undo", in the setup.

### Phone as a monitor
- An Android phone as one more source with the role of the PC program: the same protocol, pairing and arrangement; MediaProjection, MediaCodec, the phone's sound, touches and "Back"/"Home" through the accessibility service.
- Several sources at once = several PCs per headset. The protocol is only added to: a new `os` value, "Back" and "Home" as keys, `Touch` already exists.
- iPhone not directly; only through "iPhone Mirroring" on a Mac, when macOS is available.

### Rooms together over the internet (postponed)
- Prostir does not make public hubs. If this is taken up again: rooms by invitation, P2P with end-to-end encryption (the invitation code as SPAKE2), a server only for meeting, which one can run oneself. The state and session model is already built for several participants; in the headset's scene do not build in "one person".

### Headsets from other manufacturers
- The architecture is neutral to the platform: a headset is any OpenXR headset, Quest is only the first implementation; the core decides only by `Caps`, manufacturer names only in the `platform/` modules; the headset core builds without Android.
- All families except Apple Vision Pro, as native as possible: one Android shell with a module per manufacturer (`pico`, `htc`, `android_xr`, like `meta`), a table of controller profiles, an own build and purchase check per store; generic OpenXR as a fallback.
- CI builds an APK for each headset that works in theory (Quest 2/3/3S/Pro, Pico 4+, Vive Focus 3 and XR Elite, Android XR), for checking by the community; the site shows "checked / not checked". In 0.2.0 they are "experimental", testing through GitHub Releases and Discussions.
- Order: the room (passthrough) on all headsets with cameras (`xrEnumerateEnvironmentBlendModes`, then `XR_FB_passthrough`, then `XR_HTC_passthrough`; on Pico do not mix `ALPHA_BLEND` and `XR_FB_passthrough`), modules by prevalence (Pico, Android XR, Vive, Play For Dream), the "OpenXR on PC" shell and Steam Frame, stores.
- Android XR: an APK from the site (Galaxy XR installs from the browser), the Android XR manifest right away. AR glasses with Android XR: a "glasses mode" via ADDITIVE (lighter panels, without "Room" backgrounds). Display glasses without a system of their own are not supported.
- Steam Frame: an own build for Linux ARM64 + OpenXR (not an APK), the same shell as for headsets for PC; Flatpak through Flathub or an archive from the site, without Steam.
- Headsets for PC (Index, Vive Pro, Bigscreen Beyond, Pimax, Reverb, PS VR2, Varjo): a component of the PC program, a separate process `prostir-vr` (an OpenXR app with the headset core), frames from the service through shared graphics card memory (DMA-BUF, D3D11 shared textures), control by the same protocol locally; a separate process, because VR runtimes crash. The switch "Headsets connected to the PC" is off by default.
- Quest on a cable stays with encoding (USB ~5 Gbit/s against ~20 Gbit/s of raw picture).
- VR Box and Cardboard: only a one-off prototype for text readability, a separate app on the same core.

### PCVR
- "Play in VR": Prostir hands the headset to a ready-made program (Linux: WiVRn or ALVR, it finds, configures it and starts the client in the headset by itself; Windows: SteamVR Link, ALVR) and takes it back; for the length of the game the PC frees the encoder and monitors. A `Handoff` module with an interface per program; starting another app in the headset through `platform/`. The protocol is only added to (a new request, a soft `Goodbye` reason).
- Own PCVR: Prostir as an OpenXR runtime based on Monado (BSL-1.0), in one piece with an automatic switch to VR when a VR app starts on the PC; most likely 0.4+, research and a note first.

### Who owns what
| What | Where | Who changes it |
|---|---|---|
| Arrangement profiles | headset (`profiles.txt`) | headset menu, PC commands (`Profile`, `RenameProfile`) |
| Geometry while running (magnet, no intersections) | headset | hands, the editor on the PC through requests |
| Library of themes and setups | PC (each has its own) | settings window, `.prostir` import |
| Working copy of the arrangement and theme | headset | headset (needed before connecting) |
| "No limits" (theme budgets) | headset (`Prefs.no_limits`) | menu, command `NoLimits` |
| Language files | repository (`lang/`) and the person's data folder (`lang/<domain>/`) | PR, the person |

## Open
- Steam Frame: the OpenXR runtime and its extensions, how to install programs not from Steam, the decoder on Linux ARM, the room method. Open, needs hardware: #303.
- Pico: whether Pico Lab works, the terms regarding GPL and CI (the terms can be read without a device). Open, needs hardware: #298.
- The room (passthrough) on all headsets: works on Quest 3, "experimental" on the others until a tester confirms. Open, needs hardware: #298.
