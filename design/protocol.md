# Protocol 2: rules, numbers, what is added before the freeze

Status: protocol 2 is not released yet; development builds carry the revision `PROTO_REVISION`, and every change of bytes that an older development build cannot skip raises it by 1. The protocol is frozen before the first release. Everything that changes existing messages is done before the freeze; after the release, new things come only through capabilities (`caps`), and an incompatible change is a new `PROTOCOL_VERSION` with a refusal to old ones and a clear message about what to update. Wire description: `PROTOCOL.md` in the root.

## Decided

### Layers and order
- The messages (tags, payloads, parts, requests and commands, capabilities, stream generations, lanes) are the protocol; packets and records are how they travel over TCP, and another transport carries the same messages with a version or suite of its own (`PROTOCOL.md`, "Layers"; `transport-and-crypto.md`).
- Order is promised within a lane only, never between lanes; each order a receiver relies on is in one lane (control, sound, one lane per stream) or is cause and effect between the two directions, and `PROTOCOL.md` lists the pairs of lanes a receiver takes in either order and how. A new message goes in the lane of what it must follow (`Glow` in its stream's lane).
- Delivery classes `Reliable`, `Latest(kind)`, `Droppable` say only whether a message may be missing, never loosen a lane's order, and are not on the wire. A new message names its class; one of the `Latest` kind gets its own kind in its lane, so the newest of one display or pointer never replaces another's.
- Over TCP a packet out of place ends the connection as an attack or a bug; that is a rule of the TCP mapping, not of the messages.
- The pairing's SPAKE2 is defined in `PROTOCOL.md` with test vectors; bytes that differ from them are a protocol change (`transport-and-crypto.md`).

### General wire rules
- C1 tail of unknown fields: the reader skips bytes after the last known field (except messages ending in `str*` or `bytes*`; the frozen `Hello`, `Welcome`, `Incompatible`, `Error` and the media `Frame`, `Audio`, `Up`, `CursorShape` have no tail). An unknown kind of `Request` or `Command`: reply `UNSUPPORTED`.
- C2 `Frame.flags:u8` instead of `keyframe` (bit 0 is keyframe, bits 1..7 are skipped; the bytes of existing frames do not change).
- C3 `Audio (seq:u32, at:u64, pcm)` and `Up (up, seq:u32, at:u64, data)`: `seq` counts dropped chunks too, `at` is the number of the first sample (48 kHz) and grows in silence; `Audio.pcm` 4..19200 B, a multiple of 4, `Up.data` 2..19200, a multiple of 2. For the adaptive buffer and datagram sound.
- C4 and C6 limits: a headset message in a session 1 MiB (4 MiB total; before a session 64 KiB), language 35, profiles on the wire 255 (the headset keeps 20), path 4096; C5 a part up to 64 KiB, big data in separate messages.
- C7 a release build rejects `Hello` with revision `+pN` ("update"), a test in both directions; betas must have a revision.
- C8 the unused camera and poses (`UpKind::Camera/Poses`, `UpFormat::Video/Poses`, permission `CAMERA`) are removed from the code, numbers are reserved (PC 63, 64; headset 62, 63; permission 131072; `UpKind` 1, 2). Do not add new messages without a ready function.
- C9 test "every enum value → capability → fallback"; C10 `HostCaps` may change in a session, `HeadsetCaps` may not; C12 tags 100 and 255 are reserved for a `u16` extension; C13 the Noise suite is frozen together with `Hello` (hybrid ML-KEM-768, `transport-and-crypto.md`); C14 retired and reserved numbers are never reused after the release; C15 the `UNLISTED` permissions are listed explicitly.
- `DisplayState::Paused { error }`: Windows lock screen, UAC, lock on GNOME; errors `LOCKED`, `SECURE_DESKTOP`; returns to `Running` without a new `StreamStart`.
- Profiles belong to the headset. In 0.2.0 the PC keeps no backup of its part, so `Profiles` and `Profile` do not change; a copy can be added later through `caps`.

### Number blocks
Four frozen messages are unchanged: `Welcome` 1, `Error` 6, `Incompatible` 17 (PC), `Hello` 101 (headset). The headset tag = the PC tag of the same area + 100.

| Area | PC tags | Headset tags | Requests and commands | Error codes | Capabilities |
|---|---|---|---|---|---|
| Session and handshake | 1..19 | 101..119 | | 0..99 | 1..19 |
| Displays and video | 20..39 | 120..139 | 1..19 | 100..199 | 20..39 |
| Input and pointer | 40..49 | 140..149 | 20..39 | 200..299 | 40..59 |
| Sound and microphone | 50..59 | 150..159 | 40..49 | 300..399 | 60..79 |
| Arrangement and editor | 60..69 | 160..169 | 50..79 | 400..499 | 80..99 |
| Windows and desktop | 70..79 | 170..179 | 80..99 | 500..599 | 100..119 |
| Several PCs and clipboard | 80..94 | 180..194 | 100..129 | 600..699 | 120..139 |
| Diagnostics | 95..99 | 195..199 | 130..149 | 700..799 | 140..159 |

- Permissions (`perms`): a byte per area (general 0..7, input 8..15, sound 16..23, several PCs 24..31; `CLIPBOARD` = 16777216). The permission words of the `access` lines in `headsets.txt` and of the local API do not change.
- Examples: `Snapshot` 2, `Command` 8, `Displays` 20, `StreamStart` 24, `Frame` 25, `Audio` 50, `Notice` 70; headset `Open` 102, `Gaze` 140, `Arrange` 160, `Profiles` 161, `Scene` 162; requests `SetScale` 6, `AutoScale` 7, `Screenshot` 10; commands `Recenter` 50, `Place` 59, `Curve` 60, `Radius` 61, `Shape` 62; codes `BUSY` 401, `STALE` 402.

### What is added before the freeze
Everything is additive, except what is marked "changes existing".
- Arrangement editor (changes existing): `Preset`, `LineUp`, `Recenter`, `Follow`, `Cinema` stay as kinds of `Command` with new numbers; a new headset part `Scene`; `Place`, `Curve`, `Radius`, `Shape`; `BUSY`, `STALE` and `seen`; monitors of other PCs in `Scene`; a "preliminary" flag in the tail of `Place`. The cinema refuses `Place`. Details: `layout-and-placement.md`.
- Several PCs, shared mouse, clipboard: PC `InputOut` 80, `InputEvents` 81, `InputStop` 82, `InputBack` 83, `ClipOffer` 84, `ClipData` 85, `ClipWant` 86, `ClipNone` 87; headset `Share` 180, `Borders` 181, `InputIn` 182, `InputEvents` 183, `InputEnd` 184, `InputReturn` 185, `ClipOffer` 186, `ClipAsk` 187, `ClipPiece` 188, `ClipNone` 189; PC capabilities 120..123, headset 120, 121. `Share { streams_max }` splits decoders between PCs. Details: `multi-pc.md`.
- Greyed-out switches with a reason, and diagnostics (bitrate, latency, lost frames in both directions); `Feature` "virtual monitors are present" (Windows without the driver).
- Datagrams: PC `Datagrams` 18, headset `DatagramsReady` 118, `DatagramsOff` 119; PC capability 2 and headset capability 2; a separate UDP format with its own version byte (`transport-and-crypto.md`). It does not block the freeze.
- Monitor size in place (changes existing): PC capability 25 "changes size in place"; request 11 `SetMode { id, mode }` (`Done`; `BAD_SIZE`, `UNKNOWN_DISPLAY`, `BAD_ARGUMENT` for a PC screen or a panel); request 7 `AutoScale` becomes `AutoMode { changes: list<Change>(≤32) }`, `Change { id, mode }`; part 23 `ScaleAuto` gets `fit: list<DisplayId>(≤32)` at the end, request 8 `SetScaleAuto` gets `fit: opt<bool>` at the end; `SetDisplays` on a PC with 25 changes sizes in place. A rule in `PROTOCOL.md`: `StreamStart.w/h` may be smaller than `Display.mode`, `u`, `v` and `Gaze` are fractions of the picture, `Arrange` is counted in pixels of `Display.mode`, not of the stream (the headset currently takes the stream size for the desktop plan: fix before the freeze). Wording of `ResetArrangement` ("each at the size where its mode is shown at k*"), `Scene.curve`, `Spot.width` (chord, the picture lies on an arc). Details: `space-and-clarity.md`.
- The webcam view (#236, #305, `webcams.md`) is in 0.2.0: its poses go upward on the already reserved numbers (C8: PC 63, 64; headset 62, 63; `UpKind` 1, 2; permission 131072), and its design note settles the messages before the freeze. Camera, file and theme transfer are not added before the freeze by anything except those numbers; they come later additively through `caps`.
- Time in `Ping` is added together with the function: `Ping` has a tail, so the field is appended at the end by C1.
- After 0.2.0 through `caps`, the cinema: headset part 123 `Cinema { display: opt<DisplayId>, glow: bool }`; PC message 27 `Glow { id, generation, pts_us, cols, rows, rgb }` (a grid of up to 64 cells, now 8x4, sRGB) in the stream lane; PC capability 26 "reports the picture colours, film profile", headset capability 22 "reports `Cinema`, takes `Glow`". A PC without 26 skips the part, a headset without 22 does not send it. Details: `cinema.md`.
- After 0.2.0 through `caps`, media control: capability "media", part "now playing", cover as a separate message (part body ≤ 65535 B), requests play, next, previous, seek; permission `INPUT`. Details: `cursor-and-input.md`.
- After 0.2.0 through `caps`: several headsets per PC (`Access.role`, main, `VolumeAsk` only to the main one), skins and file transfer, profile exchange (`.prostir`, a separate archive format), a window onto another PC's physical monitor, Handoff, "Play in VR" (a new `Goodbye` reason), PCVR, a phone as a monitor, the Opus audio codec, intra refresh, AV1, HDR, time in `Ping`, monitor roll (an angle field at the end of `Place` and `Scene`), vertical bend (a field at the end of `Spot`, `Curve`, a second number in `bend`), camera upward (`webcams.md`).

### Headset files
- `format N` only in `layout.txt`, `profiles.txt`, `keyboard.txt` (each has its own `now` and `oldest`); `settings.txt` has no format.
- New lines do not change the format; an old reader skips and keeps unknown lines and line ends in the same place (profile sections, end of file); the format grows only when an existing line changes meaning so that an old reader would read it wrongly.
- An older format is rewritten by a chain `k → k+1 → NOW`; a newer file is not read and not touched (log, one message on an attempt to save); a damaged file or a 0.1 file → `*.old`. The reader tolerates references to vanished displays.
- Samples `tests/samples/0.2.0/*` get new lines before the freeze and are frozen with the release. New lines of this cycle: `bend`, `mouse-hand`, `text-size`, `fit`.
- PC: `screens.txt`, the word `fit` in the `screen` line; `headsets.txt` (`version 4`, one record per paired headset, `transport-and-crypto.md`), and `settings.txt` without `access` lines.

## Open
- Datagrams in 0.2.0 or 0.3.0 (`transport-and-crypto.md`). Open, decided by measurement: #96.
