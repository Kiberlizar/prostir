# Headset families and stores

Confidence marks: [O] official source, [S] secondary, [L] low. Check against the official pages before publishing.

## Decided
- Quest: Meta Horizon Store; 0.2.0 ships as an update of the same app (a larger `versionCode`, the same release key).
- Other stores after 0.2.0, with a short note giving the order (Google Play for Android XR, Pico Store, VIVEPORT): for each, the requirements, upload from CI, the purchase check (an own implementation next to `MetaStore` and `NoStore`, a separate build flag), a check on a real headset.
- SideQuest is not used.
- Steam is not used: headsets for PC and Steam Frame get the program from the site.
- Google Play not yet: APK from GitHub and the site. Play will become necessary together with the phone app.
- Apple App Store and Microsoft Store are not used (App Store because of the GPL terms, Microsoft Store not in 0.2.0), so their upload from CI is not checked until it gets to them.
- Open testing of Android headsets: GitHub Releases with installation instructions for each headset, reports in Discussions with a template (headset, system, what works); in 0.2.0 other Android headsets are "experimental".
- Android XR is put into the manifest right away (`android.software.xr.api.openxr`, room mode through `xrEnumerateEnvironmentBlendModes`).

## Headset families
| Family | OS and runtime | OpenXR APK | Stores | Room (passthrough) | Conf. |
|---|---|---|---|---|---|
| Meta Quest 3, 3S | Horizon OS (Android), OpenXR | yes | Horizon Store, sideload | colour, `XR_FB_passthrough`, OPAQUE, a layer under the projection | O |
| Quest 2, Quest Pro | Horizon OS | yes | the same | Quest 2 black and white, Pro colour | S |
| Pico 4, 4 Ultra, Neo 3 | Pico OS (Android), OpenXR 1.1 | yes | Pico Store (global and Chinese), sideload | colour; `XR_FB_passthrough` or `ALPHA_BLEND` (they conflict, choose one) | S |
| Pico Project Swan, Pico OS 6 | OpenXR, WebXR, Android | announced | Pico Store | not found | S |
| HTC Vive Focus 3, XR Elite, Focus Vision | Wave OS (Android), OpenXR | yes | VIVEPORT ("Mobile") | colour, `XR_HTC_passthrough` | S |
| Samsung Galaxy XR | Android XR, OpenXR 1.1 + `XR_ANDROID_*` | yes | Google Play (Android XR track); APK from the browser | `ALPHA_BLEND`, `XR_ANDROID_passthrough_camera_state` | O |
| XREAL Aura | Android XR, wired glasses | announced | Google Play | optical glass, ADDITIVE (black is transparent) | O |
| Apple Vision Pro | visionOS | no (not OpenXR) | App Store | through the visionOS API | M; not supported |
| Valve Steam Frame | SteamOS (ARM64, Snapdragon 8 Gen 3); Android through the Lepton layer | own Linux ARM build | Steam; sideload APK in Desktop mode | exists, method not found | S |
| Valve Index, PSVR2 (adapter), Bigscreen Beyond 2, Varjo, Pimax | SteamVR or own runtimes on the PC | OpenXR on the PC | Steam | Index, PSVR2, Beyond: none or not found; Varjo has it | S-L |
| Lynx R1 | Lynx OS (Android 10), OpenXR | yes | sideload only | colour | S |
| Play For Dream MR | Dream OS (Android) | probably | its own store | not found | S |

## Stores
| Store | Upload from CI | Test channels | Notes |
|---|---|---|---|
| Meta Horizon Store | `ovr-platform-util upload-quest-build` (Linux experimental) | release channels alpha and beta up to 200 (up to 2500) people | VRC check; APK up to 1 GB, OBB 4 GB |
| Google Play | Developer API v3 (a service account) | a new personal account: closed testing with 12 people for 14 days in a row | Android XR track |
| Pico Store | not found (web console) | Pico Lab by link, validity not confirmed | routes China and global; an agreement for launch |
| VIVEPORT | CLI in the console [L] | Test Users (beta) [S] | |
| Steam | `steamcmd`, an account with Steam Guard | | not used |
| Apple App Store | not checked; macOS is needed | | App Store terms conflict with the GPL (the FSF position) |
| Microsoft Store | not checked | | only for the PC program |
| itch.io | `butler` | | `.apk` is sometimes stored as `.zip` |
| F-Droid | no: a build from source on their side through fdroiddata | | only free software and a free toolchain |

## Conclusions
- Google Play is not mandatory for Android XR: Galaxy XR installs an APK from the browser without developer mode [O]. There are still few Android XR devices.
- A Play account is needed when one of these conditions arises: demand from people with Galaxy XR or Aura; Google's developer verification spreads to XR; automatic delivery of updates is needed. Closed testing with 12 people for 14 days must be started in advance.
- The risk for "APK in GitHub Releases only": Google is introducing developer verification on certified Android devices, first in a few countries, then everywhere. A limited account allows up to 20 devices; ADB remains. Whether this applies to XR and Pico OS is unknown.
- A common testing channel: APK in GitHub Releases with instructions per headset: Quest (the Meta store), Pico (developer mode and adb), Vive Focus Vision ("Allow unknown apps" and a file manager), Galaxy XR (browser).
- Pico: no official private test channel found; until Pico answers, sideload only.
- Room mode on any headset: `xrEnumerateEnvironmentBlendModes` → ADDITIVE (optical glass, black background) → `ALPHA_BLEND` (alpha 0, on Android XR wait for the camera) → `XR_FB_passthrough` (OPAQUE, a layer under the projection) → `XR_HTC_passthrough` → a neutral background.

## Open
- Pico Lab, the terms of the Pico agreement regarding the GPL, the VIVEPORT guide, the blend modes on Pico and Galaxy XR, the effect of Google's developer verification on sideload on XR and Pico OS 6. Open, needs hardware: #298.
- Steam Frame: the OpenXR runtime and its extensions, programs not from Steam, the decoder on Linux ARM, a Quest APK through Lepton. Open, needs hardware: #303.
