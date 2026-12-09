# Video and encoding

Status: the main path works in `dev/0.2.0` (HEVC through VA-API, the "Sharper text" mode, early refinement, frame rate by gaze). 0.2.0 also gets adaptive bitrate and diagnostics; ROI, AV1, bitrate shares by gaze only by measurements after 0.2.0. Monitor size, scale, layer flags, 4:4:4 and the lossless lane: `space-and-clarity.md`.

## Decided

### Frame path
| Stage | How |
|---|---|
| Capture KDE | own PipeWire consumer instead of `pipewiresrc`: DMA-BUF without a copy, own frame repeat, recovery, cursor and damage metadata |
| Capture Hyprland, wlroots | `wlr-screencopy` with `copy_with_damage`, DMA-BUF with a modifier for VA-API, rate in caps 60/1 |
| Colour | `vapostproc` BGRx → NV12 4:2:0 on the GPU without scaling; NVENC and x264 convert on the CPU (`videoconvert`) |
| Encoder | `vah265enc rate-control=cbr key-int-max=1024 b-frames=0 ref-frames=1 target-usage=4`, `h265parse config-interval=-1` |
| Gate | before each encoder: frame rate by gaze; unchanged frames are not encoded |
| PC queue | lanes for control, sound, video served round-robin in 16 KB fragments; a frame older than 120 ms is dropped; `TCP_NOTSENT_LOWAT` 32 KB; pacing `SO_MAX_PACING_RATE` by RTT; `TCP_NODELAY` |
| Headset | MediaCodec with `low-latency` and Qualcomm keys, asynchronous decoder, shallow queue, fast reconnect; decoder output straight into the layer surface without a GL copy |
| Keyframe | the headset asks not more often than once per 300 ms (`KeyframeGate`); no losses over TCP, recovery only by request |

### Codecs
- HEVC through VA-API by default: best for text at the same bitrate (1080p dark, mode 4, 33 Mbit/s: switch/keyframe 51.5/53.0 dB; VA H.264 41.8/51.8; VA AV1 46.8/45.0; x264 superfast 45.4/46.5).
- H.264 remains an option (`ctl codec h264|hevc|auto [--cpu]`, MCP `set_codec`). x264 on the CPU is worse for text than VA HEVC and loads the processor.
- AV1 only as one more codec for PCs where measurements show it is better than HEVC (NVENC RTX 40/50, Intel Arc QSV, AMD RDNA3+ VA-API), not by default, chosen by the `clarity-bench` bench; in the protocol as a new value of the codec code. On Intel Arc, VA AV1 in low-latency mode is no higher than 46-47 dB; palette and intra block copy gave nothing.
- Quest 3 decoder (`media_codecs.xml`): H.264 and HEVC up to 8192x8192, AV1 Main 8/10 bit, VP9; `low_latency` declares 70 Mbit/s; 4:4:4 is absent from every codec, only YUV 4:2:0. There are no software H.264 and HEVC decoders.
- VA-API mode 4 ("Sharper text") is the default. The `sharp` setting: no line = 4 with a fallback to 6 after dropped frames; `sharp on` always 4; `sharp off` 6. On light 1440p, mode 6 trims the keyframe to ~720-780 KB (37 dB at any bitrate), mode 4 gives 53 dB and costs +1.2-2 ms of encoding.
- GOP at maximum, no periodic keyframes (VA 1024, NVENC `gop-size=-1`, x264 large `key-int-max`); a keyframe "in the quiet" after ~3 s without changes. This removes the spike of ~750 KB (21 times more than a P-frame) every 10 s of motion.
- Changing `bitrate`, `target-usage`, `qpp` on the fly in VA-API rebuilds the encoder and gives a keyframe; so on VA-API quality changes only where a keyframe would come anyway.
- Measured and left alone: `target-usage` 7 = 6 on Intel Arc; VCM is slower than CBR; `num-slices=4` is slower and gives the headset nothing.

### Bitrate
- One number per monitor; `SetQuality` 5-100 Mbit/s. Default 30 Mbit/s; over USB 60 for monitors of 1440p and larger.
- Above 60 Mbit/s text gains almost nothing: bitrate helps only the first frame after a sharp change (1440p mode 4: 34 dB at 33, 50 at 60, 51 at 100). Above 100 is not set: CBR pads frames with empty bytes (200 Mbit/s: every scroll frame is 407 KB instead of 74), and the decoder declares 70. Above 100 only VBR or a size limit, not CBR.
- KDE: the rate in caps is mandatory. With `0/1`, VA-API CBR 30 Mbit/s spent 55 Mbit/s, x264 held a frame for 43 ms; the rate is obtained by a probe.
- Bits per pixel: 0.27 (1440p, 60 Mbit/s, 60 fps); a side monitor at half rate 0.54.
- Adaptive bitrate in 0.2.0, a short design note (#203) with this decision: ceiling = chosen quality, minus 20% on losses, plus 5% after 2 s of calm, lower bound ~8 Mbit/s; bitrate by size and priority, TCP retransmits in the report. QVBR or ICQ mode with a ceiling and bitrate by Wi-Fi state only after a quality bench; later bitrate by queue latency and by pixels (`space-and-clarity.md`). The interface of signals from the transport settles before the freeze (#204).

### Refinement of a still picture
- A mode 4 keyframe in CBR is already at QP ~10 (53 dB): a separate lossless frame is not needed, only a faster keyframe.
- `STILL_EARLY` 650 ms after a large frame (larger than a few average P-frames), otherwise `STILL` 3 s; at most once per pause. The frame goes at once through the own repeat (KDE in the PipeWire consumer, Hyprland `picture_again`).
- Cost: a frame of 0.5 MB (1080p) or 1 MB (1440p), 120-250 ms of the channel at 33 Mbit/s; typing right after a pause waits behind it.
- The monitor under the gaze is refined first (~0.7 s); a side one waits 3 s, and if it was looked at, at once. Two refinements do not go together.

### Send only what changed
- Encoding is skipped when damage is empty (KDE through the PipeWire consumer, Hyprland through `copy_with_damage`). Keepalive repeats are not needed for the encoder: VA CBR computes the budget from the rate in caps.
- No ROI yet: GStreamer 1.28.9 does not pass `GstVideoRegionOfInterestMeta` to any encoder in use (`vah264enc`, `vah265enc`, `nvh26xenc`, `x264enc`); the iHD driver supports 16 regions and a QP delta in CBR. Path: a contribution to the `va` plugin after 0.2.0. FFmpeg instead of GStreamer is not used.
- ROI rules: grid 16 px (H.264) or 32 px (HEVC), up to 16 regions; no ROI for "motion" (changed in 6+ of 30 ticks) and when more than a quarter of the screen changed; delta −6..−12. Refinement by region: after ~0.7 s ROI −20..−30 on what changed by a P-frame (expected tens of KB instead of 0.5-1 MB); this is the only way to refine text when video plays at the side and there is no quiet.
- Not done: separate streams for pieces of the screen (headset decoder limits, seams); intra refresh (in VA only as rows across the whole frame, absent in GStreamer for VA) until `keyframe_max` and `encoded → shown` max show spikes from keyframes.
- The `roi-bench` bench (`scripts/clarity-bench/roi-run.sh`) is written, not yet run.

### Frame rate by gaze
`Gaze` on Quest 3 is the head direction, not the eyes, so side monitors soften moderately.

| Level | When | fps |
|---|---|---|
| Full | under the gaze; the monitor with the PC's active window (always); no gaze data | rate from the monitor setting (60, 90, 120; a hint when the encoder cannot keep up) |
| Side | the rest | half |
| Side in "Focus" | the rest, when "Focus" is turned on in the headset | 5 |

- Up fast (the next frame), down after 2 s; the headset sends `Gaze` after 150 ms of calm, not more often than 4 times a second. `None` (menu, room, another PC): after 2 s all the PC's monitors are side ones, except the monitor with the active window.
- The gate before the encoder passes a frame if `1/fps` has elapsed; the first frame after quiet goes at once; the last dropped frame is held and goes on a timer; keyframes are not requested and encoder properties are not touched, so it works the same on VA-API, NVENC, x264. It saves the PC's GPU and the headset's decoder.
- Several headsets on a PC: full if full for at least one worn headset; a headset without capability 14 or without `Gaze` sees everything; a headset taken off is not counted; "Focus" only when all have turned it on. Several PCs: each hears `None` on its own.
- Bitrate shares by gaze (for example, 2 parts under the gaze, 1 each for the rest, ceiling 60) only after measurements, together with adaptive bitrate; on VA-API bitrate changes only together with a keyframe and not more often than once per 10 s per monitor.
- The cursor as a separate layer removes mouse jerks on a side monitor (`cursor-and-input.md`).

### Latency and network
- Prostir does not change the network; the diagnostics say when the PC is on Wi-Fi with power saving, and how to turn it off. Best: the PC by cable or an access point on the PC.
- PC sound and microphone: `cursor-and-input.md`.

### Diagnostics
- Router line per monitor: `sent N frames (x/s), M Mbit/s`, `keyframes N (x/min), avg, max KB`, `encoded → shown`, `waited in outbox`; log `encoder avg/max`; line `pacing:`.
- Traffic per monitor (Mbit/s, frames per second, keyframes) in `ctl status` and the local API, in 0.2.0 (#206).
- Headset selftest: `first_frame_ms`, `decode_ms`, `net_to_decoder_ms`, `keyframe_asked_ms`, `decoder_recovered_ms`, `reconnect_ms`, `frame_cpu_ms`, `alloc_per_frame`, `frames_missed`.

### Measurements
Bench: Intel Meteor Lake (Arc), iHD 26.3.5, GStreamer 1.28.9, Linux; Quest 3, 90 Hz. NVENC not checked (#263).

| What | Number |
|---|---|
| VA H.265 1440p, CBR 30, encoding only | mode 6: p50 4.28 / p95 4.96 ms; mode 4: 5.50 / 6.57 |
| 1440p with conversion, 3 streams, 60 Mbit/s, quiet PC | mode 4: 60 fps, p95 17.1 ms, isolated ones up to 26 ms; mode 6: p95 14.5 (input is not DMA-BUF) |
| Keyframe 1440p / P-frame | 748-762 KB (mode 6, 30 Mbit/s; `cpb-size` does not limit it) / 35 KB |
| Still text 1440p light | mode 6: 37 dB at any bitrate; mode 4: 53 dB |
| `videoconvert` 1440p BGRx → NV12 | 7.0 ms in one thread; 1.9 ms with `n-threads=0` |
| 4:2:0 by itself (RGB on text) | ~27 dB; 4:4:4 would give +20 dB on coloured text at the cost of +50% keyframe size |
| Real 0.1.x sessions, 7 days, `encoded → shown` | 10-20 ms in 61% of windows, 20-40 in 18%, ≥ 80 in 12%, peaks 120-184 ms |
| Headset, selftest | first frame ~91-97 ms; `decode_ms` p50 7.5; `keyframe_asked_ms` 77-87; reconnect 3 ms, picture 65 ms; `frame_cpu_ms` p95 1.1 |

Scale "dB on text": 50+ lossless to the eye, 40-45 slight softness, below 35 dirt is visible near the letters.

## Open
- Bitrate on the fly: whether VA CBR bits are proportional to frames with gates (CPB may accumulate); whether x264 and NVENC change bitrate without a keyframe; the lower bound of keyframe legibility at the side (10, 15, 20 Mbit/s). Open, decided by measurement: #203.
- Whether the `low_latency` HEVC decoder holds 100 Mbit/s at 1440p without drops; AV1 tools for screen content. Open, decided by measurement: #261.
- NVENC (the "sharper" mode, low-latency presets, BGRx without CPU conversion) and ROI on radeonsi (`vainfo -a`). Open, needs hardware: #263.
- A 90 Hz headset display with 60 fps video (3:2 cadence): 120 Hz or the PC output at the headset's rate. Open, decided by measurement: #319.
- Measurements before public numbers: latency by timecode (32 cells of PC binary time) and by a 240 fps camera, by stage with clock synchronization, self-recovery of a frozen picture, `static_frames_per_s`, SSIM and VMAF, an hour-long run (battery, heat, p99), Wi-Fi with and without power saving, NVIDIA, AMD, Hyprland, Windows benches; in reports duration, network, hardware, median and p95. Open, decided by measurement: #207.
- Recovery after the headset is taken off on KDE and ~20% of a core per encoder thread. Open, decided by measurement: #88.
