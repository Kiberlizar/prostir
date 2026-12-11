# Contributing to Prostir

Prostir turns a Meta Quest 3 or 3S into a workspace with several real virtual
monitors. A program on the PC makes the monitors as real outputs of the desktop (KDE
Plasma and Hyprland today; GNOME, Sway and Windows are being added on the `dev/0.2.0`
branch), encodes each one as its own video stream and sends the streams over an
encrypted connection to an app on the headset, which shows each stream as a layer of
the headset's compositor. The [README](README.md) says what it does for users. This
file is for people who change the code; [ARCHITECTURE.md](ARCHITECTURE.md) says how the
code is built and how to add to it the right way.

Everyone taking part follows the [Code of Conduct](CODE_OF_CONDUCT.md). Report a security
problem privately, as [SECURITY.md](SECURITY.md) says, not in an issue. Questions go to
[Discussions](https://github.com/prostir-app/prostir/discussions).

## The one rule: understand your change

Whoever opens a pull request must understand what they changed. This matters more than
the size of the change, the tools used or how fast it was done.

AI tools (chat assistants, code generators, agents, review bots, translators) are
allowed, on these conditions:

1. **Say how you used them.** The pull request description names the tool and says
   what it did: "wrote the first version of the retry loop", "suggested the test cases",
   "explained the PipeWire API to me", or "none". If the answer is none, say none.
2. **Understand every change.** You can say what each changed line does and why it is
   there rather than some other way. If a reviewer asks about a part and the answer is
   "the tool wrote it", the pull request waits until you can answer.
3. **Check it yourself.** You built it, ran the checks below, and tried the behaviour
   (in the app, with the fake headset, or in a test that fails without your change).
   A tool saying it works is not a check.
4. **Explain it in your own words.** The description says what changed and why, as you
   understand it. A tool may help with wording. It cannot supply the understanding.
5. **You answer for the licence.** A tool can reproduce code from other projects. If
   it does, the rules in [Licence and other people's code](#licence-and-other-peoples-code)
   still apply and the fault is the author's.

A pull request whose author cannot explain it will not be merged, whoever or whatever
wrote it. The author is a person, not a bot: nothing opens pull requests or posts
comments on its own.

### Pull request description

GitHub fills the description from `.github/pull_request_template.md` with these headings:

- **What changed:** what a reader of the diff will see, in a few sentences.
- **Why:** the problem, and why this is the way to solve it. What you tried or ruled out.
- **How it was tested:** the commands you ran, and what you did by hand (app, fake headset, a real headset).
- **AI tools:** which tool, which parts, and how you checked them. "None" if none.
- **What I am unsure about:** parts you did not fully check, guesses, questions for the reviewer. "Nothing" only if true.

Start it with "Fixes #<issue number>".

Keep it short: a reviewer reads it before the diff, so a few hundred words at most. Facts a
reader needs, not a diary of the work: no pasted logs, no arithmetic of how you found a
number, no list of what the reviewer should check by hand (that belongs in "What I am
unsure about", in a line each). "AI tools" says how you checked the tool's work, not who
asked for the change.

## Repository layout

All code is Rust, in a Cargo workspace (`crates/`):

| Crate | What it is |
|---|---|
| `prostir-proto` | The wire protocol and the encryption, shared by the PC and the headset. Described in [PROTOCOL.md](PROTOCOL.md). |
| `prostir-files` | Writing a file whole or not at all, the device's key and the file of trusted devices: used by the PC, the headset's shell and the test tools (standard library only). |
| `prostir-layout` | Where the monitors go: layout rules (vector maths only, no input or output, nothing tied to an operating system), shared by the PC and the headset. |
| `prostir-api` | The local API's types (requests, replies, events, state), shared by the PC program and its clients. Described in [LOCAL-API.md](LOCAL-API.md). |
| `prostir-lang` | The translation engine (Fluent) and the built-in language files. |
| `prostir` | The PC program: virtual outputs, capture, encoders, sound, tray, discovery, `prostir ctl` and `prostir mcp`. One folder per platform under `src/platform/` (`linux/`, `windows/`, and `fake/` for tests). |
| `prostir-window` | The PC settings window. A library of `prostir`, started as `prostir window`. |
| `prostir-client` | The headset app (OpenXR on Android): the core (model, rules, what the menu shows) builds and is tested on any system, the shell (`main_loop`, `platform`, decoders) is Android's. |
| `prostir-testkit` | A fake headset and a fake PC, and the `prostir-probe` and `prostir-trust` programs, for tests and for checking by hand. |
| `prostir-mac-probe` | A one-off check of which macOS APIs a macOS part would need. Not part of the product. |

Outside `crates/`:

- `lang/`: every text a person reads, one Fluent file per language (`en.ftl`, `uk.ftl`,
  and any language added since: a new `lang/<code>.ftl` is all a language needs, no Rust),
  plus `lang/dev/` for the headset's "For development" menu. To add or improve a
  language, read [TRANSLATING.md](TRANSLATING.md); `cargo lang` shows where each stands.
- `scripts/`: `build-apk.sh`, `install.sh`, `install-kde-shortcut.sh`,
  `package-release.sh`, `third-party-licenses.py`, `selftest-headset.sh`,
  `selftest-clips.sh`, `e2e-link.sh`, `check-gnome.sh`, `check-sway.sh`.
- `packaging/` (desktop entry, udev rules, systemd units, AUR, OBS, Nix), `docs/` (the
  website), `tests/env-matrix/` (real compositors in containers, see its README).
- `.github/workflows/`: CI. The checks below are copied from there.

## Taking an issue

To work on an issue, comment `/take` on it, on a line of its own, with roughly how long
you expect to need: `/take 3d`, `/take 2w`, `/take 10 days` or `/take 1 week` (a number
alone means days; at most 6 weeks). A bot assigns it to you, puts the plan on the board
("2w (until 2026-12-24)") and replies. `/take` with a new time later replaces the plan.
If it cannot assign, it says why: someone else holds the issue, it still needs a
decision (label `needs decision`), or it is split into sub-issues (the reply lists some
to take instead). `/drop` gives the issue back; a maintainer can also drop it for you.
An issue that waits for others (GitHub's "blocked by", or "Depends on: #N" and
"After #N" under "## Dependencies" in its text) can be taken once they are closed, and
until then stays out of Next; the reply names the open ones and which of them are free.

- Without write access to the repository you hold at most 5 open issues at a time, taken
  with `/take` or by a pull request. Claims of people with write access never expire.
- A claim lasts until the date of its plan. On that day the bot asks how it is going,
  and the issue becomes free 3 days later. A comment from you on the issue moves that to
  3 days after the comment. `/take` with a new time sets a new plan, and the bot asks
  again on its date. The reply to `/take` names both dates. There are always at least 3
  days between the question and the release.
- When a maintainer assigns you by hand, with no plan, the plan is 2 weeks from the
  assignment.
- An open pull request that says `Fixes #N`, a draft too, keeps the issue yours for as
  long as it is open. If it is closed without a merge and you have no plan, the bot asks
  on its next daily pass, and the issue becomes free 3 days later, or 3 days after your
  latest comment.
- For work known to take longer, a maintainer adds the label `long claim`, which keeps
  the claim until it is removed.
- People with write access may leave out the time and plan for longer.
- For a small fix you do not need to take the issue first: open a pull request that says
  `Fixes #N`. If the issue is free, that claims it under the same rules as `/take`, with
  no time needed (a pull request claims at most its first 5 issues); when it is merged,
  the bot closes the issue.

`/take` and `/drop` work the same way in the organisation's other repositories
([windows-drivers](https://github.com/prostir-app/windows-drivers) and
[site](https://github.com/prostir-app/site)), and their issues are on the same board.
Each repository counts on its own: the limit of 5 open issues and write access are those
of the repository the issue is in.

The [project board](https://github.com/orgs/prostir-app/projects/1) shows where each
issue stands, and the bot keeps it up to date. It holds issues only: a pull request
shows on its issue's card as linked.

| Column | What it means |
|---|---|
| Backlog | Open, but not wanted soon, or not ready (it needs a decision, or its sub-issues or the issues it waits for are still open). |
| Next | Ready and wanted soon: a good place to start. An issue is here because it has the label `priority: high` or `priority: urgent`, or because it is planned for the coming release and has the label `good first issue` or `help wanted`. |
| In progress | Someone is assigned. |
| In review | An open pull request by the person who holds the issue says it fixes it. |
| Done | Closed. |

## Sending a change

1. **Open an issue first for anything beyond a typo or an obvious one-line fix.** Use
   the bug or feature template. Say what you want to do and why, so nobody builds
   something that will not be merged. For a bug, say how to reproduce it. The bot reminds
   the author on a pull request of 300 changed lines or more that links no issue.
2. **For larger work, agree on a design note before writing code.** Larger means a new
   feature, a change to the protocol or the layout rules, a new platform, or anything
   that touches several crates. Put a short note in the issue:
   - what you build and why, what is out of scope, what you postpone on purpose;
   - how it works: the parts, who owns each piece of state and who changes it, how data
     flows, which protocols and file formats it touches, which thread does what;
   - what happens when it fails (the connection drops, a restart, an external tool
     hangs) and how you will check that;
   - the extension points you will certainly need (another OS, another transport),
     without building for needs nobody has.

   Something you can only judge by trying (a gesture, a look) can start as a throwaway
   prototype to learn from. Say it is a prototype. It is not the product.
3. **Fork the repository, branch from `dev/0.2.0`, and open the pull request against
   `dev/0.2.0`.** Not `main`. Link the issue ("Fixes #123"). Once 0.2.0 is released,
   fixes will go to `release/0.2` and new work to `dev/0.3.0`; this file will say so.
4. **One topic per pull request.** A bug fix does not carry a refactoring, and a refactoring
   does not change behaviour. Moving code and changing it go in separate commits.
5. **Commit messages** follow `git log`: what the change does, in one plain sentence,
   usually after a short area name (`layout: ...`, `handshake: ...`, `lint: ...`). Say
   what is different afterwards, not "fix stuff".
6. **A bug gets a test that fails first.** Write the test, see it fail for the reason in
   the issue, then fix. If you cannot reproduce the bug, do not change code for it: say
   so in the issue.
7. **A change a user would notice gets a line in [CHANGELOG.md](CHANGELOG.md)** under
   "0.2.0 (not released yet)", in the same plain style.
8. **A change to the bytes on the wire** updates [PROTOCOL.md](PROTOCOL.md) and the
   changelog. If an older build cannot skip it, it also raises `PROTO_REVISION` (in
   `crates/prostir-proto/src/lib.rs`) by 1; a new message or a late field that older
   builds skip keeps the revision. A line added to a saved file's format (settings, layout, profiles,
   keyboard, screens) is added to the sample in that crate's `tests/samples/0.2.0/`.
   Needs an agreed design note first.
9. **CI must be green, and a maintainer must review.** Which workflows run depends on
   the files you changed (each lists its paths). Every job that runs must pass: look at
   all of them, not the first. Answer review comments in the thread and push fixes to the
   same branch.

## Build and run

The pinned Rust is in `rust-toolchain.toml` (rustup installs it with clippy, rustfmt and
the Android target). The edition is 2024. `rust-version` in `Cargo.toml` is the oldest
Rust that distributions may build with; it is separate.

### The PC program

Needs pkg-config, a C compiler, libclang, and the development files of GStreamer
(`-base` too), GBM and PipeWire. Package names per distribution are in the README under
[From source](README.md#from-source). `nix develop` opens a shell with them.

```sh
cargo build --release -p prostir
./scripts/install.sh      # installs into ~/.local without root; run it again to update
prostir                   # opens the settings window and starts Prostir in the background
RUST_LOG=debug prostir    # the same with GStreamer pipeline and encoder timings
```

On KDE Plasma 6.0 to 6.7, KWin gives screen capture only to a program named by an
installed desktop file. `install.sh` installs one. To run `target/release/prostir`
directly, run `scripts/install-kde-shortcut.sh` first (Plasma 6.8 and newer need
neither). On Hyprland, see the README's [Hyprland](README.md#hyprland) section.

### The headset app

Needs the Android SDK with the NDK and build-tools (found through `ANDROID_HOME` or
`~/Android/Sdk`). Installing needs a headset in developer mode, connected with adb.

```sh
./scripts/build-apk.sh --install    # builds build/prostir.apk and installs it with adb
PROSTIR_PREVIEW=1 ./scripts/build-apk.sh --install   # test build with the menu's "For development" part, installed next to the normal app
adb logcat -s prostir               # the headset's log
```

`PROSTIR_STORE=1` is for the Meta Horizon Store build and needs Meta's SDK, which is not
in this repository. You do not need it.

## Testing without a headset

Most of the work needs no headset.

- `cargo test -p prostir-client` runs the headset's core on the PC: the model, the
  hands, the menu's logic, a frame's memory use (`tests/frame_allocations.rs`).
- `cargo e2e` runs the PC program with a fake desktop against a fake headset
  (`prostir-testkit`'s `FakeHeadset`): pairing, monitors, taking the headset off,
  reconnecting, a codec switch. It needs GStreamer with the `x264enc` plugin
  (gst-plugins-ugly). `PROSTIR_E2E_JOBS=N` sets how many run at once.
- `cargo run -p prostir-testkit --bin prostir-probe -- [HOST:PORT] [SECONDS] [DIR]`
  connects to a real PC program like a headset, pairs (it prints a code to type into the
  dialog on the PC), and saves each monitor's video (`monitor-N.h264`
  or `.h265`) and the sound (`audio.raw`) into `DIR`. `PROBE_SEND=detach`, `here:N`,
  `shot:N`, `close:N`, `find` or `mouse:N` sends one request after two seconds.
- `cargo run -p prostir-client --example panel_preview -- menu.png` draws the headset
  menu to a PNG (`TAB=monitors|look|controls|sound|language|pc|help`, `LANG_UI=en`,
  `WRIST=1`). `--example sky_preview -- DIR` draws the panoramas. `--example replay --
  FILE.rec` plays a recording of the headset's input through the current hands.
- `tests/env-matrix/run.sh` runs a real compositor with no screen in a rootless podman
  container, with the PC program and the fake headset, and checks that a monitor
  appears and a frame arrives.
- With a headset: `scripts/selftest-headset.sh` runs the headset app's own scenario
  against a fake PC and prints the numbers; `--pc` runs it against a real PC program.

## Checks before you open a pull request

CI runs these on Linux with the pinned Rust. Run the ones for the crates you touched
while working, and all of them once before you open the pull request. A change to
`prostir-proto`, `prostir-files`, `prostir-layout`, `prostir-lang` or `lang/` is in both the
PC and the headset checks.

PC (the `pc` job):

```sh
cargo fmt -p prostir -p prostir-proto -p prostir-files -p prostir-layout -p prostir-api -p prostir-testkit -p prostir-lang -p prostir-window --check
cargo clippy -p prostir -p prostir-proto -p prostir-files -p prostir-layout -p prostir-api -p prostir-testkit -p prostir-lang -p prostir-window --all-targets --locked -- -D warnings
cargo test -p prostir -p prostir-proto -p prostir-files -p prostir-layout -p prostir-api -p prostir-testkit -p prostir-lang --locked
cargo test -p prostir-window --locked --lib --test texts --test window
cargo clippy -p prostir --no-default-features --features fake-desktop,prostir-proto/rekey-often --all-targets --locked -- -D warnings
cargo e2e --locked
```

Headset on the PC (the `desktop` job):

```sh
cargo fmt -p prostir-client --check
cargo clippy -p prostir-client --all-targets --locked -- -D warnings
cargo test -p prostir-client --locked
cargo test -p prostir-client --locked --features preview
cargo test -p prostir-lang --locked --test files
```

Headset for Android (the `android` job). `ANDROID_NDK_HOME` is your NDK folder; CI uses
`ANDROID_NDK_LATEST_HOME`:

```sh
TC="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$TC/aarch64-linux-android32-clang"
export CC_aarch64_linux_android="$TC/aarch64-linux-android32-clang"
export AR_aarch64_linux_android="$TC/llvm-ar"
cargo clippy -p prostir-client --target aarch64-linux-android --locked -- -D warnings
cargo clippy -p prostir-client --target aarch64-linux-android --locked --no-default-features --features store -- -D warnings
# must print nothing: one version of jni for the headset
cargo tree -d -e normal --target aarch64-linux-android -p prostir-client --locked | grep '^jni v'
```

When dependencies change (the `licenses` job):

```sh
python3 scripts/third-party-licenses.py -o /tmp/THIRD-PARTY-LICENSES.txt
```

The Windows jobs (x86-64 and ARM64) build the PC program against GStreamer's own Windows
packages and run only on GitHub. If you touch code that is built on Windows, CI is the
check. The settings window's picture tests (`crates/prostir-window/tests/pictures.rs`)
need a graphics card, which the CI runner does not have, so CI does not run them.

The tests are not a formality. `cargo test -p prostir-lang` and the `texts` tests check
the rules under [Texts](#texts-and-translations), and `neutrality.rs` and
`frame_allocations.rs` check rules from [Code rules](#code-rules).

## Code rules

The first five rules below apply to every line that is written or
changed. Existing code does not meet them everywhere yet; [where it stands](#where-the-code-is-now)
is at the end of this section.

- **Correct architecture first.** Read [ARCHITECTURE.md](ARCHITECTURE.md) and fit the
  change into it: one owner for each piece of state, events to that owner rather than
  state shared and changed from several threads, pure rules that take the time as a
  parameter, input and output at the edges, capabilities as data, failures as explicit
  states that the person is told about. A change that does not fit is a question for
  the design note, not something to work around.
- **No `unwrap()` or `expect()` outside tests.** Handle the error or return it: `?`,
  `anyhow::Context`, an `errors::UserError` when the person must hear of it, a failure
  state. The one exception is an invariant the code itself proves, written as an
  `expect` with its lint silenced and the invariant as the reason:
  ```rust
  #[expect(clippy::expect_used, reason = "the list was checked non-empty just above")]
  let first = list.first().expect("checked non-empty just above");
  ```
  `unwrap()` is never the answer, not even for an invariant. Tests may unwrap and expect.
- **A poisoned mutex is recovered, not passed on.** No `lock().unwrap()`. The headset
  app already does what the whole project should: one small helper per crate (see
  `net/mod.rs`, `persist/disk.rs`, `platform/video/decoder.rs` in `prostir-client`),
  ```rust
  fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
      m.lock().unwrap_or_else(PoisonError::into_inner)
  }
  ```
  with every locked section short and written so that a panic inside it leaves the
  data valid (whole values assigned, no invariant half updated). A panic is then the
  failure of the thread that panicked, which its owner handles (the PC's `input` thread
  catches a panicking pass, lets go of every key and goes on), instead of a panic in
  every thread that shares the lock. Where a panic could leave the data inconsistent,
  the section is restructured.
- **Clones.** Zero `clone()` on hot paths: per frame, per packet, per input event, per
  encoded frame. Outside hot paths a clone is acceptable when it is cheap or rare (a
  setting read at startup, something done once in a while), but the default is still
  to borrow or move, and each clone of data that is not trivial is obviously justified
  (with a comment when it is not obvious). A clone of a reference-counted pointer is
  written `Arc::clone(&x)` or `Rc::clone(&x)`, so that it reads as a count and not as a
  copy of the data.
- **No allocation in per-frame paths, on either side.** The headset's rule and its test
  are below ("A frame of the headset allocates nothing"). On the PC, code that runs for
  every frame, packet, sound slice or input event makes no new `Vec`, `String` or `Box`
  and calls no `format!`: see "Hot paths reuse buffers" below.
- **fmt and clippy.** `cargo fmt` with its defaults, and clippy with `-D warnings`. The
  lints are chosen in the workspace `Cargo.toml` (each crate takes them with
  `[lints] workspace = true`), with a comment on what is left out and why. Read it before
  adding an `allow`. A silenced lint says why: `#[expect(lint, reason = "...")]`.
- **Comments are full sentences for someone who sees the code for the first time.**
  They say why, not what the next line does. No internal shorthand: no plan or step
  numbers, no "as agreed", no abbreviation that is not defined in the code or the docs.
  Rewriting old comments that break this rule, in a file you change anyway, is welcome
  in a commit of its own. So is splitting a long function you are already changing.
- **`unsafe` says why it is sound.** Every `unsafe` block has a `// SAFETY:` comment
  (`clippy::undocumented_unsafe_blocks` is denied in `prostir` and `prostir-client`),
  and each unsafe operation has its own block, also inside an `unsafe fn`.
- **Hot paths reuse buffers.** Code that runs for every frame or every packet keeps its
  `Vec` or `String` in a struct and clears and refills it (or takes it with
  `std::mem::take` and puts it back, as `main_loop/compose.rs` does), instead of making
  a new one each time.
- **A frame of the headset allocates nothing.** The model, the hands and the menu's view,
  as the shell runs them each frame, take no memory. `crates/prostir-client/tests/frame_allocations.rs`
  counts allocations over a quiet frame, a ray on a monitor or the menu, a drag, and so
  on, and must stay at zero. New per-frame code gets a case there.
- **The headset's core does not wait, spawn threads, read the clock or touch files.** It
  takes the time as a parameter. `crates/prostir-client/clippy.toml` bars `Instant::now`,
  `thread::sleep`, `thread::spawn`, `std::fs`, `Command::new` and the like. The shell
  (OpenXR, Android, the network, the file writer) lifts that for a whole module with
  `#[expect(clippy::disallowed_methods, reason = "...")]`; the core does not.
- **Layout maths goes through libm.** In `prostir-layout` and `prostir-client`, clippy
  refuses `f32` and `f64` `sin`, `cos`, `tan`, `asin`, `acos`, `atan`, `atan2`, `exp`,
  `ln`, `log`, `powf`, `powi`, `hypot`, `sinh`, `cbrt` and the rest, because the C
  library rounds them differently from one system to another and the layout would then
  differ between the PC, the headset and CI. Use `prostir_layout::m` (pure-Rust libm).
  `sqrt`, `abs`, `floor`, `ceil`, `round`, `trunc`, `min`, `max`, `clamp`, `mul_add`,
  `to_degrees` and `to_radians` are exact and allowed. `libm` is pinned to an exact
  version in the workspace `Cargo.toml`: a new one is a commit of its own that pins the
  results again. The sky's pixels (`background.rs`) are the one place that uses the
  system's functions, with an `expect` that says so.
- **The headset's code names no desktop, sound system, maker, headset or store.**
  `crates/prostir-client/tests/neutrality.rs` looks in `src`, `assets`, `lang` and `tests`
  for names such as `kde`, `plasma`, `kwin`, `hyprland`, `gnome`, `sway`, `pipewire`,
  `pulseaudio`, `meta`, `quest`, `horizon`, `pico`, `steamvr` (whole words, any case). A
  place that is truly about one (a maker's OpenXR extension, the store's module) is a
  line in `neutrality-allow.txt` with its reason, so it shows in review. The headset app
  is meant to run on any OpenXR headset on Android and to work with any desktop on the
  PC; what the PC and the store are called comes from them at run time.
- **Do not change the toolchain, a pinned dependency or `Cargo.lock` as a side effect.**
  A new Rust is a commit of its own that also fixes what its clippy finds. CI uses
  `--locked`.
- **Each working copy has its own `target/`.** A shared `CARGO_TARGET_DIR` between
  worktrees can silently run code that did not change. The build is heavy (GStreamer,
  the window's graphics libraries, the encryption): do not start several full builds at
  once on a small machine.

### Where the code is now

Measured on 2026-12-08 with clippy over the workspace's code without its tests (library
and program targets, built for Linux on x86-64, so the headset's Android-only modules
are not counted):

| Crate | `unwrap_used` | `expect_used` | `clone_on_ref_ptr` | `redundant_clone` |
|---|---:|---:|---:|---:|
| `prostir` | 299 | 21 | 120 | 0 |
| `prostir-window` | 40 | 5 | 7 | 0 |
| `prostir-testkit` | 36 | 7 | 8 | 0 |
| `prostir-client` | 16 | 10 | 21 | 0 |
| `prostir-proto` | 7 | 7 | 5 | 0 |
| `prostir-layout` | 0 | 7 | 0 | 0 |
| `prostir-api` | 0 | 3 | 0 | 0 |
| `prostir-lang`, `prostir-mac-probe` | 0 | 0 | 0 | 0 |

Most of the `unwrap_used` findings (about 350 of 398) are `lock().unwrap()`. The code is
being cleaned up crate by crate, each crate in a branch of its own that changes no
behaviour. Once a crate is clean, its root gets `#![warn(clippy::unwrap_used,
clippy::expect_used, clippy::clone_on_ref_ptr)]` (`clippy::redundant_clone` is already
on for the whole workspace), with `allow-unwrap-in-tests = true` and
`allow-expect-in-tests = true` in a new `clippy.toml` at the root and in
`crates/prostir-client/clippy.toml` (clippy reads only the nearest one), and CI's
`-D warnings` holds it there. When every crate is clean, the lints move to
`[workspace.lints.clippy]` in `Cargo.toml`. Until then, add no new findings in the code
you touch, and keep a cleanup out of an unrelated pull request.

## Texts and translations

- **Every text a person reads is a message in `lang/*.ftl`**, in English (`en.ftl`, the
  language the others fall back to) and Ukrainian (`uk.ftl`), both complete. The id starts
  with the program that shows it: `pc-`, `window-` or `headset-`. A message is a whole
  sentence with its values as placeholders, never a piece joined to another. If you do
  not write Ukrainian, say so in the pull request and ask for help with it.
- **No text in the code.** `crates/prostir/tests/texts.rs` finds a text for a person
  written as a string. The few that stay (a program's name, an error for programs and not
  for people) are lines of `crates/prostir/texts-allow.txt`, each with a reason. The
  window and the headset have `texts` tests too.
- **No em dash and no en dash** (U+2014, U+2013) in any text, comment or document. The
  tests check the window's and the headset's Rust files and the `.ftl` files; the same
  holds for Markdown and commit messages.
  Use a comma, a colon, a full stop or a hyphen.
- **Write for the person using the app, not for the people who built it.** Wording such
  as "ours", "as requested", "exactly like that" belongs to a conversation, not to a
  button. Prefer a neutral, self-explanatory label: "Default", "Standard", "Reset".
  The headset's texts name no desktop, store or headset either (`the_texts_name_no_desktop_store_or_headset`).
- `lang/dev/` holds the texts of the headset's "For development" menu, a file for each
  language that has one, built in only for the preview build.
- **A language is one file, `lang/<code>.ftl`, and no Rust.** `prostir-lang` lists the
  built-in languages from the files in `lang/`. [TRANSLATING.md](TRANSLATING.md) is the guide
  for translators (how to start, plurals, tone, glossary, trying a file without building,
  sending it, credit). `cargo lang` prints where each language stands (translated, missing,
  changed in English since translated, ready) and what is wrong in its file, with the same
  checks `cargo test -p prostir-lang` runs for every language file: parses, has
  `language-name`, only English's messages with English's placeholders, terms and
  attributes, the plural forms its language needs, only characters the headset's font has
  (Latin, Cyrillic, Greek), no long dash. A partial file passes; the rest is English. When you
  change an English text, `cargo lang` lists the translations that are now older than it.

## Licence and other people's code

Prostir is [GPL-3.0-or-later](LICENSE), with an
[additional permission](LICENSE-EXCEPTION.md): the headset build for the Meta Horizon
Store may link Meta's Platform SDK, which is the only way to do the store's entitlement
check. Builds from this repository do not include the SDK. **A contribution is accepted
under the same licence and the same additional permission**, and by opening a pull
request you say you have the right to give it so.

- **Never copy code from another GPL project**, not a function, not a few lines, not
  "rewritten a bit". The additional permission can only be granted by those who hold the
  rights to the code, so GPL code from elsewhere cannot carry it. The same goes for code
  with no licence, a proprietary licence, or any licence that does not allow GPL-3.0-or-later.
  Ideas, public documentation, published protocols and file formats, and facts you can
  observe from outside are fine to use. If you read another project's source closely, do
  not write its equivalent from memory: describe the behaviour in the issue and let
  someone who has not read that source write the code.
- **MIT and Apache-2.0 code** may be taken only with attribution and the licence notice
  kept, and usually the idea is enough. Say in the pull request where it came from.
- **Dependencies** are permissive (MIT, Apache-2.0, BSD, ISC, Zlib and similar).
  `scripts/third-party-licenses.py` collects their licence texts for every release and
  fails when one is missing, so a dependency without a licence file is noticed in CI. The
  bundled font is under the SIL Open Font License 1.1.
- **Code a tool suggested is still somebody's code.** See
  [the one rule](#the-one-rule-understand-your-change).

## Security

- **No secrets in the repository**: no keys, tokens, passwords, signing keystores (`*.keystore`
  is ignored, keep it that way), no personal data, no real addresses or device serial
  numbers in code, tests, logs or documents. Use made-up values in tests. Do not force-add
  anything `.gitignore` excludes. The key in `crates/prostir/count.key` is deliberate: it
  can only add counts.
- **Report a vulnerability privately** through
  [GitHub's private vulnerability reporting](https://github.com/prostir-app/prostir/security/advisories/new),
  not in a public issue or pull request. The README's [Security](README.md#security)
  section describes how the connection and pairing work, which is what to read first.
- A change that touches the handshake, the keys, pairing or what a PC answers to a
  stranger needs a design note first and gets a closer review.
