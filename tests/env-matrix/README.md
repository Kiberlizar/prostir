# Environment matrix

Runs a real compositor with no screen inside a rootless podman container, then
Prostir (real desktop backend, x264 encoder) and the fake headset from
`prostir-testkit`, and checks that a virtual monitor appears and an encoded
frame arrives. The results are in `plans/env-matrix-2026-11.md`.

Needs only `podman` (rootless) and a Rust toolchain in `~/.rustup` (mounted
read-only into the containers; the version comes from `rust-toolchain.toml`).
Nothing of the host session is shared: no Wayland or PipeWire socket, no GPU,
no network during a check. Each check starts its own D-Bus, PipeWire,
WirePlumber and compositor.

```sh
tests/env-matrix/run.sh image fedora43                  # build the image (images/*.Containerfile)
tests/env-matrix/run.sh build fedora43                  # release build inside it (own glibc)
tests/env-matrix/run.sh check fedora43 kwin             # KWin, desktop file in the cache (<= 6.7 rule)
tests/env-matrix/run.sh check fedora43 kwin none        # KWin, no desktop file
tests/env-matrix/run.sh check fedora43 kwin nocheck     # KWIN_WAYLAND_NO_PERMISSION_CHECKS=1
tests/env-matrix/run.sh check ubuntu2404 kwin desktopfile debian12   # run a binary built elsewhere (glibc floor)
```

KWin 6 needs a DRM render node even with no screen (without one it composes with QPainter
and refuses screencasts), so give it one: `ENVMATRIX_RENDER_NODE=1` passes the host's
`/dev/dri/renderD128` into the check container, and `EM_SOFTWARE_GL=1` makes Mesa draw in
software on it (the host GPU does no drawing). Other knobs: `ENVMATRIX_SRC` (build another
source tree, mounted at `/src`), `ENVMATRIX_TARGET` (another target directory name for a
build). Compositors: `kwin`, `kwin-nested` (KWin inside a KWin, for versions whose `--virtual`
cannot make outputs on request), `hyprland`, `mutter`, `sway`; for Mutter the check
records RecordVirtual (Prostir's GNOME desktop is checked by `scripts/check-gnome.sh`). Only Debian 13 has Sway in its image (1.10.1);
`scripts/check-sway.sh` installs it into another image (Arch by default, it needs the
network) and runs the check there with binaries built on the host. On Sway the check also
reloads Sway's config mid-stream (the monitor keeps its place and scale), kills Prostir
and starts it again (its outputs go, another program's stays), and ends Sway with a
headset connected (Prostir tells it and quits).

A check writes `report.txt` (key=value lines: versions, registry, `RESULT=pass|fail`)
and the logs of every process into `~/.cache/prostir-build/envmatrix-out/NAME-COMPOSITOR-MODE/`.
Build output goes to `~/.cache/prostir-build/target-envmatrix/NAME` (delete it
when done); `ENVMATRIX_CACHE` moves both.

`inside/` holds what runs in the container: `build.sh`, `check.sh`, `cursor.sh`.

The pointer apart from the frames on wlroots desktops (`cursor.sh`): the PC app's unit
tests, built on the host (`cargo test -p prostir --bin prostir --no-run` prints where),
run the pointer session against a compositor in the container; Sway is installed for
the check (it needs the network) and copied, as Arch gives it file capabilities a
rootless container cannot run:

```sh
podman run --rm --security-opt label=disable -v "$PWD/tests/env-matrix/inside:/inside:ro" \
    -v DIR_WITH_prostir-test:/t:ro localhost/prostir-em-fedora43 bash -c \
    'dnf install -y -q sway wayland-utils && cp "$(command -v sway)" /usr/local/bin/ && bash /inside/cursor.sh sway'
```

2026-11-26: Sway 1.10.1 (Debian 13) has no pointer sessions (the pointer stays in the
frames); Sway 1.11 (Fedora 43) and 1.12 (Arch) have them, and the sessions tell the
look (24x24 and 10x16) and every move, over the edge of two outputs in order (on the
next one, then off the last). Hyprland 0.57.2 does not start in a container (no KMS
device), so it is not checked here.

2026-12-02: `scripts/check-sway.sh` passes on Sway 1.12 (Arch): the monitor is made
(`create_output`, `HEADLESS-2`), frames arrive, a reload keeps it, a crashed run's
output goes at the next start, Prostir quits with Sway (Sway ended before it sent its
`shutdown` event: Prostir saw its events stop and its socket gone). Replies of Sway
1.10.1, 1.11 and 1.12 to the requests Prostir makes are in
`crates/prostir/src/platform/linux/sway/fixtures/`.

2026-12-03: `scripts/check-gnome.sh` (the GNOME desktop of the unit tests, `a_real_mutter`,
against a headless Mutter: monitors made, placed, scaled in place, frames at their
size, the pointer apart and drawn in, libei input, a display shown; `gnome.sh` and
`mutter_record.py` inside) passes on Mutter 46.2 (Ubuntu 24.04, physical layout mode),
48.7 (Debian 13), 49.8 (Fedora 43) and 51.2 (Arch, on the host). Mutter's replies are in
`crates/prostir/src/platform/linux/gnome/fixtures/`. None of these crashed on a
configuration without a monitor of RecordVirtual (headless, its stream not read).
After the review fixes: 48.7, 49.8 and 51.2 pass; 46.2 passed in 4 of 6 runs. When it
fails, the monitor's own stream (the pointer in its metadata) never sends a first picture
on the still headless screen, not even after its stream starts over.

2026-12-09: AMD with Mutter is untested for padded rows. The container checks draw in
software (`EM_SOFTWARE_GL`), so no GPU lays out the rows there; `scripts/check-gnome.sh`
on the host (2026-12-03) checks the frames' size, not their pixels. BGRx rows of 1280,
1920 and 2560 pixels (5120, 7680 and 10240 bytes) are multiples of 256 already, so no
row is padded at those widths: a future AMD check should use a width such as 1366
(5464 bytes) to see any padding at all. The PipeWire reader takes each plane's stride
and offset from its chunk; the unit test `a_padded_buffer_reads_by_its_own_stride_and_offset`
gives it a buffer whose rows are longer than its pixels and whose picture starts past
the start of its memory.

2026-12-12 (#346): which multi-plane formats (NV12, I420) a producer sends to the PipeWire
reader is not known from a run; what is known says none, but it is not verified.
Prostir reads PipeWire only on KWin (`zkde_screencast_unstable_v1`) and Mutter
(`RecordVirtual`, `RecordMonitor`); Hyprland, Sway, Wayfire and labwc go through
screencopy, and no portal is used, so only KWin and Mutter choose a format. Prostir offers
what the converter before the encoder takes (`pipewire/format.rs`): with VA-API, GPU
buffers first, `vapostproc`'s list, NV12 before the RGB formats (GStreamer 1.28.9 on AMD:
NV12, YV12, YU12, P010, ..., AR24, XB24, XR24, AR30), then the same in plain memory; with
x264 or NVENC (and in the container checks), `videoconvert`'s formats in plain memory,
NV12 and I420 among them. The size holder of GNOME (`pipewire/hold.rs`) offers BGRx only.
So the producer decides. KWin: a README of a third-party OBS plugin says KWin 6.7 "publishes
only 8-bit (BGRx/BGRA) screencast formats"
([kwin-screen-capture](https://codeberg.org/marvin1099/kwin-screen-capture)), a post on
Plasma 6.5.5 says the screencast lists "only 8-bit DRM formats"
([discuss.kde.org](https://discuss.kde.org/t/kwin-hdr-10-bit-screencast-support-how-to-debug-a-plugin/43983)),
and OBS logs in KDE bugs show BGRA ([bug 488560](https://bugs.kde.org/show_bug.cgi?id=488560));
no KWin release note or merge request found adds a YUV format to screen casting (the bug
on NV12, [502844](https://bugs.kde.org/show_bug.cgi?id=502844), is about buffers clients
give KWin). Mutter: the merge requests "screen-cast-stream-src: Always advertise support for
BGRA" ([!3617](https://gitlab.gnome.org/GNOME/mutter/-/merge_requests/3617)) and
"Alpha-composited window screencasts" ([!3175](https://gitlab.gnome.org/GNOME/mutter/-/merge_requests/3175),
monitor and virtual casts keep opaque formats) speak of BGRx and BGRA only; their pages
were read through search summaries, not in full. Inferred: KWin and Mutter send BGRx or
BGRA (8 bit, one plane), so the multi-plane path of `Slots::frame` is not reached today.
Unverified: KWin 6.8 (no screencast node existed on the 6.8.3 host to look at with
`pw-dump`), Mutter 46 to 51, and NVIDIA. The KWin check in the container logs the format
agreed (`RUST_LOG` has `prostir=debug`): the line `the stream sends` in Prostir's log there,
and the same line from `scripts/check-gnome.sh host` run with `RUST_LOG=prostir=debug`
(its container runs do not pass `RUST_LOG` in), answer it.
If a producer ever sends NV12 or I420, #346's test of padded rows for each plane is due.

2026-12-12 (#533): where the minimum versions in the README's table of desktops come from.
KDE Plasma: README "Requirements" and "Troubleshooting and FAQ"; 6.8 is the only version
tried, and #200 is open for the rest. Hyprland 0.57: README "Requirements". GNOME: the
Mutter checks of 2026-12-03 above (46.2 passed 4 of 6 runs), and #201. Sway: the checks of
2026-11-26 and 2026-12-02 above, and `design/linux-desktops.md`. Wayfire, labwc and X11:
`crates/prostir/src/platform/linux/desktop.rs` detects Hyprland, Sway and GNOME and
otherwise tries KDE, which works only on Wayland.
