# Prostir architecture

How Prostir is built, so that a new contributor can add to it in the same way. It names
real crates, modules and types. It describes the design that new code follows; where
the code does not follow it yet, that is a defect of the code, tracked in the project's
issues, and the design is not changed to fit it.

Other documents: [README.md](README.md) (what it does), [PROTOCOL.md](PROTOCOL.md) (the
wire protocol, the source for every byte), [LOCAL-API.md](LOCAL-API.md) (`prostir ctl`,
D-Bus, MCP), [CONTRIBUTING.md](CONTRIBUTING.md) (how to send a change, the checks,
the code rules) and [design/](design/README.md) (the agreed design of each part, with
its open questions). The `//!` comment at the top of each module says what that module owns
and why; read it before changing the module.

## 1. The parts

Two programs talk over one encrypted TCP connection: the PC program (the *host*) makes
virtual monitors as real outputs of the desktop, encodes each one as a video stream and
sends it; the headset app (the *client*) shows each stream as a layer of the headset's
compositor. A settings window and command-line clients talk to the PC program over a
local API.

```text
                      PC                                         headset
 +---------------------------------------------+     +------------------------------+
 | prostir-window  prostir ctl  prostir mcp     |     |                              |
 |        \            |          /             |     |  prostir-client              |
 |         +---- local API (D-Bus) ---+         |     |  core: app, world, session,  |
 |                                    |         |     |        interaction, ui, view |
 |  prostir (service)                 v         |     |  shell: main_loop, platform, |
 |  control loop <- events <- every thread      |     |         net threads, decoders|
 |  desk worker, encoders, router, sessions  ---+-TCP-+--> (Noise + ML-KEM records)  |
 |  platform/{posix,linux,windows,fake}         |     |                              |
 +---------------------------------------------+     +------------------------------+
        shared: prostir-proto, prostir-layout, prostir-lang (both sides)
                prostir-api (PC program and its clients)
```

| Crate | Owns | Must not |
|---|---|---|
| `prostir-proto` | The wire format (`wire.rs`: the `Wire` trait, `wire_struct!`, `wire_enum!`), the messages (`HostMsg`, `ClientMsg` in `lib.rs`), the state parts (`state.rs`), requests and replies (`request.rs`), packets and lanes (`packet.rs`), the frozen version handshake (`handshake.rs`), the transport (`link/`: `NoiseTcp`; `memory` and `shuffle` for tests; a sender names each record's lane and delivery class), keys, the text formats of identity and trust, and pairing (`secure.rs`), discovery (`discovery.rs`), the shared volume steps (`volume.rs`). | Know about desktops, threads of either app, or files. |
| `prostir-files` | Writing a file atomically (`write_atomic`, `remove_leftovers`), loading the key (`identity`) and the file of trusted devices (`TrustFile`): for the PC, the headset's shell and the test tools. | Any rule of either app, threads; the headset's core never calls it. |
| `prostir-layout` | Where monitors go, as pure functions: `space::see`, `rows::rows_of`, `desk::plan`, `circle::arrange`, `place::place_new`, `tidy::line_up`, `size::Size`; the deterministic maths in `m` (pure-Rust `libm`). The PC alone lays out its desktop with `desk`; the headset runs `desk::plan` only to preview it. | Any input or output, any OS code, any float function of the C library. |
| `prostir-api` | The local API's JSON types: `Request`, replies, events, the whole `State`. Lenient reading of state (unknown fields ignored), strict reading of requests. | Know any transport or user interface. |
| `prostir-lang` | Fluent loading for all three programs: the built-in files (`BUILTIN`, which a build script lists from the files of `lang/`: a language is one file), dropped-in files per domain, fallback to English message by message; the checks of a language file (`audit`), its status (`status`, `cargo lang`) and the translators' credit. | Hold texts in code. |
| `prostir` | The PC program: the control loop (`main.rs`), sessions, the desktop's worker, encoders, the router, the outbox, pacing, pairing, discovery answers, the store, the local API service, `prostir ctl`, `prostir mcp`, and the platform layer (`src/platform/`). | Let anything but the control loop change the PC's state; let the core name an OS or a desktop outside `platform/`. |
| `prostir-window` | The settings window, a separate process (`prostir window`) that keeps no settings of its own: it shows the service's state and asks it for every change (`api::Client`, `link.rs` off the UI thread, `mock.rs` for tests). | Start inside the service process; own any setting. |
| `prostir-client` | The headset app. The *core* (`app`, `world`, `layout`, `session`, `interaction`, `ui`, `view`, `layers`, `video`, `persist`, `caps`, ...) builds and is tested on any OS. The *shell* (`main_loop`, `platform`, the network threads in `net`, the decoders) is Android's. | In the core: read the clock, wait, spawn threads, touch files (`crates/prostir-client/clippy.toml` refuses it); name a desktop, maker, headset or store anywhere (`tests/neutrality.rs`). |
| `prostir-testkit` | `FakeHeadset` (for the PC's end-to-end tests and `prostir-probe`), `FakePc` (for the headset's tests and its on-device selftest), `classic` (the old handshake). | Be part of the PC program (a dev-dependency there) or of the store's headset build; every other headset build carries `FakePc` for its selftest, so it is product code there. |
| `prostir-mac-probe` | A one-off check of macOS APIs. Not product code. | |

## 2. One frame, desktop to eye, and input back

### A picture

1. **The desktop makes a frame.** Each virtual monitor is a real output of the desktop
   (`platform::Desktop::make` returns a `Box<dyn Output>`). Its `FrameSource` says what
   GStreamer source feeds it (a PipeWire node, a wlroots screencopy, the fake screen)
   and in which memory the frames live (`Memory::System`, `DmaBuf`, `D3D11`).
2. **The gate.** Before the encoder each frame asks the stream's `encoder::gate::Gate`
   whether it may pass (`Gate::turn`). The control loop sets the level from where the
   headsets look (`priority.rs`: the monitor looked at gets every frame, the
   others half, or 5 a second in Focus). The gate is atomics only: a frame takes no
   lock and no memory.
3. **The encoder.** One GStreamer pipeline per output, its encoder chosen by
   `encoder::choice` so frames stay on the graphics card (VA-API takes DMA-BUFs; on
   Windows the card's own encoder takes D3D11 textures), from the encoders `probe.rs`
   found to work, with one CUDA context or D3D11 device per card (`encoder::gpu`). An
   encoder that does not open moves that output alone to the next encoder
   (`EncoderEvent::Unopened`).
4. **The router.** Each encoded access unit goes, on the encoder's thread, through the
   routes the control loop published (`router`). A stream is encoded once and fans out
   to every session; what each headset has of it (announced, frame numbers, waiting for
   a keyframe) is per session. The last session takes the frame's bytes as they are and
   every other session gets a copy (`fan_out`'s `data.clone()`), so with one headset
   nothing is copied. Sharing one reference between sessions is planned (#386).
5. **The outbox.** `outbox::Outbox` queues per session, by priority: control, then the
   newest pointer position, then sound, then video, streams taking turns a packet each.
   Big frames go in packets of `FRAGMENT` bytes so sound waits at most one packet. A
   video frame that waited too long is dropped with the frames after it up to the next
   keyframe. From the router to the writer a frame's bytes move without a further copy;
   encryption copies them once, into the record.
6. **The writer.** One writer thread per session takes `Outbox::next`, encrypts the
   record (`link::tcp`, buffers kept for the connection: sending allocates nothing) and
   sends it at the pace `pacing.rs` allows (round trip watched, BBR-like).
7. **The headset's network thread** (`link-<pc>` in `net/link.rs`) decrypts and
   rebuilds messages from packets, and hands each to the session's `LinkCore`, which
   checks each state part on arrival (`PcState::apply(&msg)` copies only the part it
   keeps) and says what to do as `LinkOut`s (`Tell`, `Send`, `Push`, `Play`, `Record`
   and a few more) into a `Vec` the thread reuses. A `Frame` is moved through it to the
   stream's decoder through `frames.rs` (which also drops non-key frames after a gap),
   its bytes never copied.
8. **The decoder** (`platform/video/decoder.rs`, thread `decoder-<id>`) feeds MediaCodec,
   which decodes straight into an Android surface owned by the compositor
   (`XR_KHR_android_surface_swapchain`). The pixels never pass through the app's GPU code.
9. **The frame loop** (`main_loop`) puts that surface in a quad or cylinder layer where
   the core says (`layers::plan`, from the `World`), and the compositor draws it.

### Input back

1. Each pass, the shell reads the head, controllers and tracked hands into a
   `interaction::FrameInput` and calls `Hands::buttons(now, input, scene)`.
2. Each hand is a state machine (`interaction::Phase`: `Idle`, `Touching`, `Pressed`,
   `Carry`, `Scale`, `Poke`, `RayPress`, `Scroll`). It changes only its own state and says
   what it does to the `interaction::Scene` (the model) as it happens.
3. The model turns what a hand does on a PC's monitor into messages (`app/pc_input.rs`:
   `MouseTo`, buttons, wheel, touches, only to a PC that names the capability and gives
   the input right) as `Effect::Send`. The shell queues them in the headset's outbox
   (`outbox.rs`), whose writer thread sends them; the frame never waits on Wi-Fi.
4. On the PC the session's reader hands input straight to the `input` thread, mapped
   through the session's `InputRoute` (`input/route.rs`), a snapshot the control loop
   publishes as soon as something in it changes: where each display shown to the
   headsets is on the desktop, whether the session has the input right, whether its
   headset is worn. The control loop owns those rights and never sits on the input
   path. The reader checks the snapshot and hands the event on under the route's lock,
   and the control loop replaces the snapshot under the same lock and only then lets go
   of what the session holds, so a right taken away (a headset taken off, a session
   ended) holds from the reader's next event and nothing pressed before stays pressed.
   A headset without the right is said to the control loop once per snapshot
   (`Event::InputWish`), which asks the person. The `input` thread owns the
   desktop's virtual devices (`platform::Injector`), what each session holds down
   (`input::held`), and makes touches into mouse actions where the desktop has no touch
   (`input::touch_mouse`). Nothing stays pressed when a session ends or goes quiet.

## 3. State and threads on the PC

**Single owner.** `Brain` in `main.rs` is the control loop and the one owner of the
PC's state: the `Store` (settings, and the paired headsets with their rights),
`Displays` (which screens exist and their states), the sessions
(`BTreeMap<[u8; 32], Session>`), the `pairing::PairingDesk` (who pairs and who waits
for the turn, the limiter of wrong codes, the code the PC shows with its lifetime,
where a code typed in the settings window goes), the `Door` (pairing window, when to
leave), `Listening`, the local API's outlet. Nothing else changes these: the tray and
the local API read the pairing code and the headset pairing or waiting for its code
from the desk. The desk gives a turn only while the `Door`'s pairing window is open,
which the loop tells it as the window opens and closes (`Brain::open_pairing`,
`stop_pairing`).

**One event channel.** Every other thread sends an `events::Event` through an
`EventSink`: the listener (`Event::Accepted`), a connection being set up
(`Event::PairTurn`, asking for its turn to pair with a channel for the answer:
`Turn::Go` with its ticket, `Busy` or `Paused`; `Event::PairEnded`, sent by the ticket,
also when it is dropped; `Event::TurnedAway`, whether to tell the person about a
headset of another version), each session's reader (`Event::Headset`,
`Event::InputWish`, `Event::SessionEnded`), the tray, the local API (`Event::Ctl` with its `Reply`), the
signals, the desktop's worker (`Event::Desk`), the router (`Event::StreamSized`, an
encoder said its size, on the encoder's thread: the loop looks whether every headset
finds it too big; `Event::StillPicture`, a keyframe asked of a still
screen for a stream that has no size yet, on an encoder's thread; `Event::KeyframeWait`,
a headset that began to wait for a keyframe, on an encoder's thread, said once until a
frame goes to it again), the
sound worker (`Event::SoundDevices`), the input thread (`Event::Input`), the sound
watcher (`Event::Sound`). The channel has no bound, but each session's reader has a
quota of its events waiting there (`events::Quota`, `IN_FLIGHT`): each event holds a
place until it is dropped, and with every place taken the reader waits before it reads
more, so a headset that sends faster than the loop takes holds itself back through TCP
instead of growing the PC's memory. The reader waits only for the loop taking events,
which the loop does whatever the reader does, and a session that ends closes its quota,
so its reader stops waiting and drops what it still reads. What the headset sends on its
own several times a second and where only the newest counts (`Gaze`, `Battery`) takes
no place: the newest of each waits in the session (`session::Latest`), and the loop is
told once (`Event::Latest`) until it takes them. What is left: with every place taken
by requests, answers or changes of the headset's state, the reader reads nothing, so
the pointer, the microphone and the answers to pings wait with them; it takes a loop
that leaves 32 such messages waiting. The input has its own places in the `input`
thread's queue (`input::INPUT_IN_FLIGHT`, for every event but a move, which is
dropped where many wait), so a headset that sends buttons, the wheel or touches faster
than the desktop takes them waits on itself too; only an input thread that took nothing
for `INPUT_STUCK` has the reader drop input, so that the connection goes on.
The control loop waits for the next event or its next deadline
(`brain::earliest`), handles events for at most `TAKE_AT_ONCE`, and logs a pass longer
than `BUSY`. The pass builds every part of the state for comparison, so it runs only
after an event that can have changed what it publishes
(`Event::may_change_published_state`, decided by the event's kind in that one place: the
headset's pointer positions and `FrameShown` do not, and never reach it anyway (the
reader takes them); an `InputWish` does only when it asks the person, the first time)
or when a deadline falls due. A new
kind of event runs it unless it is named there. Without a session the loop has no
deadline and sleeps. What falls due with time is a deadline of the loop's own, on time
(a still screen's keyframe, a keyframe a headset waits for, a monitor the gaze left, a
stream a headset waits for a fresh picture of in vain: `Displays::starved_due`). Nothing else carries news to an
owner: no shared mailbox is read on a timer. An encoder that breaks or does not open
says so from its own thread straight into the desktop worker's inbox
(`worker::Job::Encoder`, through `encoder_sink`, numbered so that news of an encoder no
longer the screen's is dropped), since the worker owns the encoder and puts it right at
once; the control loop hears what it did (`Done`). So an encoder that breaks while the
PC lingers without a headset (`Phase::Lingering`, no housekeeping) is put right too,
where before it waited for the next session.

**Pure rules apart from the loop.** The rules of the loop live in modules with no
threads, files or clock: `brain.rs` (`Phase::Idle`, `Live`, `Lingering`, clocks, who may
open a session), `door.rs`, `pairing::desk` (the queue, the code, the window's channel)
and `pairing::limiter`, `find::Responder`,
`wake.rs`, `priority.rs`, `keyframes.rs`, `too_big.rs`, `starved.rs`, `stats.rs`,
`input::held`. They take the time as a parameter and
are tested with made-up times. The control loop itself is a state machine with the same
shape as the headset's `Model`: events and the time in, effects out, built in unit tests
without threads.

**Workers take wanted state, not commands.** The control loop never calls the desktop
or an encoder itself:

- The desktop's worker (`worker/`, thread `desk`) owns the `Box<dyn Desktop>`, the
  outputs and their encoders. `Displays::push` hands it the whole `worker::Wanted`
  state; the `worker::inbox::Inbox` keeps only the newest one. The worker does the
  difference step by step and reports each step as `worker::Done` (one-off jobs are
  `Job`s with a `JobId`, answered as `Done::Job`). `Displays::desk_done` follows it.
  The PC alone lays out its desktop (`worker/run/place.rs`, with `prostir_layout::desk`)
  from the main headset's `Arrange`, and each session's `Displays` part says which
  `Arrange` its `desk`s answer (`session::Arranged`).
- The sound worker (`worker/sound.rs`, thread `sound`) does the same for the PC's sound
  to the headset and the headset's microphone on the PC.
- The `input` thread owns the virtual input devices (see above).
- The store's writer thread writes the files `Store::flush` hands it, once a pass; a
  file it could not write it tries again by itself, after a pause that grows to a minute.

**Threads that only carry.** `listen` and one `setup` thread per incoming connection
(handshake, pairing, which may wait for the person, never holding the PC; it asks the
control loop for its turn to pair and hears the answer, and holds no pairing state of
its own but its ticket, which ends its attempt as it goes; the loop answers with
`try_send` into a channel with room, so it never waits for a setup thread). Each read
of a setup has its timeout, and one `deadlines` thread closes every setup that runs
over its time (a peer trickling a byte now and then), asleep until the earliest. At
most 16 connections are set up at once (`MAX_SETUPS` in `listen.rs`), and at most 3
from one IPv4 address (`MAX_SETUPS_PER_ADDRESS`); more are closed at once. The first cap keeps a peer from making the PC start
threads without end, the second keeps one device on the LAN from holding every place
and keeping the other headsets out. Three is a headset's connection, one more while the
one it left waits out its time, and room for a second headset behind the same address
(headsets on USB all come from 127.0.0.1). A
setup waiting for the code typed in the settings window sleeps in the kernel until the
code comes or its headset hangs up (`platform::sockets::hang_up_or_wake`); per session a reader (answers pings at once, hands input to the `input`
thread through its input route, forwards the rest within its quota) and a writer; `find` (discovery answers); the local API's
`local-api` thread (sends states and replies in order, at most ten states a second) and
zbus's own; `signals`; the tray; the encoder probes; `sound-events` (one `pactl
subscribe`). Each sleeps in the kernel until something happens, so an idle PC is not
woken.

**Shared structures, all on the data path.** Frames and the pointer are too many for
the event channel, so five things are shared, each with one writer of its decisions:
the routes (`Arc`, replaced whole by the control loop when sessions or streams
change), each stream's sender (its own small lock, taken by its encoder), the
pointer's sender (`cursor::CursorTx`, its own lock, taken by the desktop's pointer
thread for each move), each session's `Outbox` (encoders, the pointer and readers
queue, its writer takes), and each session's input route (an `Arc<InputRoute>` the
control loop replaces when the displays, the session's rights or its headset's presence
change, which its reader reads). They hold delivery state only. Which streams and
sessions exist, who wears a headset, where it looks, and every policy (priorities,
keyframe pacing, too-big decisions, the pointer) belong to the control loop. The code is
most of the way there (issue #369): each stream's state (its size, its tally, its copy
of the routes) is in its sender (`router::StreamTx`, and `SoundTx` for the sound), each
under its own lock, which its encoder takes for a frame; what a headset has of each
stream and of the sound (`outbox::delivery`) is in its session's `Outbox`, so a frame is
numbered and queued for a headset under that outbox's lock alone. Two encoders take no
lock in common but the outbox of a headset on the head that decodes both streams, one
frame at a time (a headset off is marked once, then left alone, and one too small for a
stream is never touched by it). The pointer is beside the router, not in it: `CursorTx`
keeps the pointer as the desktop said it last (`Pointer`), what each headset was told of
it (`Told`), whether it goes apart from the pictures, where each stream's picture is
(its output, whether a window panel keeps the pointer, its size as streamed) and its own
copy of the routes. The desktop's pointer thread and the `input` thread (touches hide
the pointer) hand it what they hear, so a move goes past the control loop and waits
for no encoder; the desktop's worker says which output a stream is of and when to
forget the pointer (it goes apart or back, another desktop connects), the router
hands it the routes and says which streams start and end, and an encoder says its new
size there under its stream's lock. The router's own lock (`Router::inner`) keeps the
list of the streams, the routes it hands them, the gates' levels and the count of
encoders started; no encoder takes it. The routes are the control loop's already: it
builds the table (`router::Routes`: each session's outbox, what its headset decodes,
whether it is worn, which displays it was told about) from its sessions in one place
(`sessions::routes`) after the events, and hands it to the router whole, a new `Arc`,
only when it changed (`Displays::set_routes`, `Router::set_routes`). Whether the
pointer goes apart from the pictures is the control loop's already: it decides it as
headsets come and go and as the desktop connects (`Displays::cursor_follow`), and
hands the pointer's sender the result. So are the priority levels: the control loop
keeps where the headsets look, their Focus and the active monitor (`priority.rs`, in
`Displays`), and hands the router every stream's level (`Displays::levels_follow`),
which it sets each encoder's gate to. So is when an encoder is asked for a keyframe for
the headsets (`keyframes.rs`, in `Displays`): a headset's request comes as its message,
and the router says only when a headset began to wait for one (`Event::KeyframeWait`)
and, when asked, the facts (who still waits, when the last keyframe and frame came:
`Router::keyframe_facts`); the loop asks the encoder as it takes the event, or at its
deadline once the pacing lets it. Only a stream's first frame with no size yet still
asks at once on the encoder's thread. So are the displays too big for every headset
(`too_big.rs`, in `Displays`, which keeps what each session's headset decodes): the
router says when an encoder said its size (`Event::StreamSized`) and each stream's
size and codec when asked, and the loop looks again as headsets come and go. So is
starting over a stream a headset waits for a fresh picture of in vain (`starved.rs`):
the router says, when asked, since when a headset waits so (`Router::fresh_waits`). So
is the report of what the streams sent (`stats.rs`): the router counts and hands the
counts over (`Router::take_counts`); the loop logs them, says when an encoder falls
behind, and moves one that keeps falling behind to the faster preset
(`Router::slow_down`). An encoder's failure goes to its owner at once, the desktop's
worker (see "One event channel"). Locks are taken in one order, written down in
`locks.rs`: the router's list of the streams and routes (`Router::inner`), then one
stream's sender (never two at once), then the pointer's sender (an encoder takes it
under its stream's as it says a new size), then one session's `Outbox`, then one
session's input route (its reader holds it while it hands an event to the input
thread's channel), then one session's quota (taken by its reader and by whoever drops
one of its events), then one session's newest gaze and battery (`session::Latest`);
never two of one level, never upwards. GStreamer's locks and an encoder's own come
above them all (the appsink's callback holds its stream lock while it hands its
stream's sender a frame), so whoever holds one of these never calls into GStreamer:
the router asks an encoder for a keyframe only after letting go of the stream's lock.
An encoder's pause and gate come below them all. Each is a `locks::Ordered` mutex: in
a debug build (the unit tests, `cargo e2e`) taking one out of order is said at once,
naming both levels and the thread, and ends the program (an abort, since a panic on an
encoder's thread would be caught and look like an encoder that broke); `cargo e2e`
fails any test whose PC app said so. A release build checks nothing and pays nothing.
They recover from poisoning.

**How platform code plugs in.** The core reaches the OS only through
`crate::platform`. Per desktop: the traits of `platform/contract.rs` (`Desktop`,
`Output`, `Windows`, `WindowList`, `Pointer`, `CursorSource`, `OpenInput`, `Injector`),
picked once per session by `platform::connect` and held as `Box<dyn Desktop>`. Per
build (one OS): one trait, `platform::Os`, implemented once per OS (`linux`, `windows`,
`fake`), so every build checks every signature (the tray, audio, autostart, dialogs,
the sockets and their watcher, `adb reverse`, ...); what is POSIX and not Linux (signals,
locks, processes) lives in `platform/posix`. `platform/fake/` is the smallest complete
platform, built with the `fake-desktop` feature for the end-to-end tests.

**Processes.** `prostir` opens the window; `prostir serve` is the service; when no
headset needs it, the sockets wait with systemd's `prostir.socket` or the platform's
sockets watcher (`wake.rs`), which starts the full program when a headset comes. The
settings window is its own process so a crash there takes nothing else down.

## 4. State and the loop on the headset

**The model is the one owner.** `app::Model` holds everything the headset keeps: the
`World` (where everything stands in the room), `Videos`, the `session::Session`
(connections to PCs), `Settings`, profiles, presence, the menu, cursors, Auto scale.
It holds no handle of the shell (no swapchain, thread, socket, file): only facts.

**Events in, effects out.** What changes the model comes in as `app::Event` through
`Model::handle(now, event)`: network news (`Event::Net`, `Connected`, `StreamStarted`),
video news (`Event::Video`), menu actions (`Event::Menu(Action, By)`), the system
(`Event::Platform(PlatformEvent)`), the file writer (`Event::Persist`). Time moves in
`Model::tick` (every pass) and `Model::animate` (end of a frame). What the model wants
done comes out as `app::Effect` (`Send`, `Tell`, `Net(NetCmd)`, `Save`, `Haptic`, `Xr`,
`Sound`, `Mic`, `Video`, `System`, `Exit`), which the shell takes with
`Model::take_effects` into a reused `Vec` and does in order. `Model::end_pass` says once
a pass which files changed (`persist::Dirty`).

**The pass** (`main_loop/mod.rs`, `shell.rs`): take the time once; hand over what
Android, OpenXR, the network, the system and the file writer said; read the frame's
input; let the hands act; do the effects; rebuild the menu's `ui::UiState` with
`view::build` only when `Model::rev` changed; draw only the parts of the menu's picture
that changed (`ui::Panel::render_if_dirty`, damage per button); plan the layers
(`layers::plan`, within `Caps::layers_max`) and end the frame (`main_loop/compose.rs`).

**Pure and I/O.** Pure (any OS, time as a parameter): `app`, `world`, `layout`,
`interaction`, `session`, `video`, `pending`, `note`, `presence`, `autoscale`, `ui`,
`view`, `layers`, `caps`, `persist` (the texts of the files), `model` (glTF and hand
meshes as data). I/O: `main_loop`, `platform`, `net` (threads `net`, `net-dial`,
`link-<pc>`, `net-writer`, `net-find`), the decoders, `persist/disk.rs` (thread
`persist`, the only reader and writer of the headset's files after the start), the
`models` thread (controller models), the `system` thread (languages, battery). The core
decides whom to reach and when (`session`); `net` only does what `NetCmd` says and
reports `NetEvent`s. Inside `net`, a trusted PC's session is split the same way: its
thread `link-<pc>` only reads the socket, keeps the clock and the timers, and carries
out what `net::link::LinkCore` says; the core takes each message with the time passed
in (`on_msg(now, msg, &mut out)`), owns the PC's state as the session checked it and
the table of its streams, and ends the microphone and every stream in one place
(`LinkCore::end`), which the thread's guard calls however the session ends (an
error, a goodbye, a panic). The core is tested without sockets
(`net/link/core_tests.rs`); the thread with the testkit's `FakePc` (`net/tests.rs`).

**Interaction.** `interaction::Hands` runs one `Phase` machine per hand; every number of
how it feels is in `interaction::Feel` (units in the names: `_m`, `_ms`, `_deg`). What a
press on a menu means is asked of `interaction::Menus`, which only the shell has.
A hand's `Phase` keeps only how it moves what it holds; what it holds is `World::held`.
`Hands::cancel_all` is the only thing done to it from outside.

**Capabilities as data.** `caps::Caps` is what this headset can do, found at start from
the runtime's extensions and the system; the core decides by its fields (`Caps::offers`,
`Caps::rate`, `room_ways`), never by the headset's name (`device.rs` is for display and
the pixels-per-degree table only).

## 5. The platform abstraction

- **Traits only where a desktop differs in behaviour**: `Desktop`, `Output`, `Windows`,
  `Pointer`, `CursorSource`, `OpenInput`/`Injector`. Optional parts are `Option`s
  (`Desktop::windows`, `pointer`, `cursor`, `input`), not empty implementations that
  pretend.
- **Differences as data where one answer fits all**: `DesktopCaps` (`virtual_monitors:
  Result<AddModel, Unavailable>`, `has_primary`, `origin_is_primary`, `scales`,
  `scales_in_place`, `refresh`, `screenshot_one_output`, `injects`,
  `cleans_up_after_crash`), `FrameSource` (`Origin`, `Memory`, `Cursor`), `OutputHealth`,
  `OutputKey`. The headset has the same idea in `caps::Caps`, and the protocol in
  `HostCaps` and `HeadsetCaps`.
- **One unit across the contract**: logical pixels. A desktop that works in pixels
  converts inside its own module.
- **The core never asks which desktop it is**, and never sees a desktop's own names for
  outputs.
- **Picking**: `platform::linux::desktop::connect` asks each backend of a registry
  (`Backend { name, detect, connect }`); each backend detects its desktop positively,
  and a desktop none of them knows is `Unusable` with its name.

**Adding a desktop**: see the checklist in section 12. **Adding an OS**: create
`platform/<os>/` with a type that implements `platform::Os` (the compiler refuses the
build until every function exists), select it with `cfg` in `platform/mod.rs`, and fill
the parts one by one; what is POSIX and not specific to one OS lives in
`platform/posix`, which a Unix OS shares. On the headset, a new runtime or vendor
extension goes into `platform/` and shows up only as fields of `Caps`.

## 6. Protocol rules

Everything below is in [PROTOCOL.md](PROTOCOL.md) in full; the code in `prostir-proto`
is the source of truth.

**Framing.** The message layer (tags, parts, requests, capabilities, generations) is
the protocol and does not depend on the transport. A message (`tag u8`, `length u32 LE`,
payload) is cut into pieces so urgent messages never wait behind a whole frame, each
piece on a lane: 0 control, 1 sound and up streams, 2 to 31 one per video stream.
Records and packets are how that is carried over TCP: after the Noise handshake the
transport carries records (`u16` big-endian length, AES-256-GCM ciphertext), and after
the version handshake each record is one packet (`flags`, `lane`, body). A receiver
relies on order only within a lane, never between lanes: tests deliver the lanes in an
order of their own (`link::shuffle`). The sender names each record's lane and class
(`link::Class`: `Reliable`, `Latest`, `Droppable`); TCP ignores both, a later transport
maps them onto its streams or datagrams. Over TCP any packet out of place ends the
connection; limits are checked before anything is allocated. Not done yet, and the
first step of a transport with a stream for each lane: each side has one writer for
every lane and a `send` that blocks, so a lane whose stream the network holds back
(its flow control) holds back the others too; such a transport first needs a `send`
that tells a lane that cannot take more now apart from the others (or a queue for
each lane), so the writer goes on with the lanes that can.
PROTOCOL.md section 3.

**Who computes what.** A value both sides need is computed on one side and sent; the
protocol never relies on both sides running the same floating-point algorithm. The
headset sends where the person wants the monitors (`Arrange`, numbered by `seq`); the PC
alone lays out the desktop and sends each monitor's `DeskRect` in `Displays`, with
`arranged` naming the `Arrange` they answer. The headset shows those `DeskRect`s; its
own plan of the desktop is only a preview on its map until the answer comes. Only the
main headset's `Arrange` moves the desktop. PROTOCOL.md section 7.

**State and requests.** Each side's state is cut into parts (`Displays`, `Prefs`, ...),
each sent whole when it changes, all of them at the start in `Open` (headset) and
`Snapshot` (host). A `Request` or `Command` gets exactly one `Reply`; the parts it
changed are sent before the reply. A state that breaks the rules checked on arrival
ends the session; bad arguments of a request get a failed reply. PROTOCOL.md section 4.

**Capabilities.** `HostCaps.features` and `HeadsetCaps.features` list numbers. A value of
an enum goes on the wire only when the other side named the capability it needs;
otherwise the sender falls back as PROTOCOL.md's table says. The test
`every_enum_value_has_a_capability_and_a_fallback` checks every enum value against that
table. A capability number never changes its meaning.

**The tail rule.** A reader reads the fields it knows and skips the bytes after them,
the message's tail. So a new field goes only at the end of a message, a part, a
request's or command's kind, an `Outcome`, or a `sized` value (`Spot`, `ScenePc`),
marked `#[wire(late)]` with the default an older peer's missing field means. Never
inside an item of a list, an enum variant or an `opt`: a new field there is a new part
or a new kind. A field whose absence would make an older reader do the wrong thing and
still answer `Done` is a new kind. Unknown tags are skipped; unknown enum values are
errors (except the soft values). Tests: `messages_with_a_tail_read_the_same`,
`bytes_inside_a_message_are_not_a_tail` and their neighbours in `src/tests.rs`.

**Versions.** `PROTOCOL_VERSION` and `MIN_PROTOCOL` (both 2) decide compatibility at
`Hello`; they change only for something an older peer cannot skip. `Hello`, `Welcome`,
`Incompatible` and `Error` are frozen byte for byte forever
(`the_version_handshake_is_frozen`). On a development branch `PROTO_REVISION` is raised
by one for every change an older development build cannot skip, so builds of another
revision are turned away at `Hello` with a clear word. Numbers (tags, kinds, error
codes, features, rights) are given by area and never reused.

**Encryption.** `Noise_XXpsk3_25519_AESGCM_BLAKE2s` with ML-KEM-768 mixed in as the
pre-shared key (`link/tcp.rs`, `link/kem.rs`): mutual authentication, and a recording
must break both X25519 and ML-KEM. Nonces are counters; each direction rekeys every
2^20 records with no message for it (`REKEY_EVERY`; the `rekey-often` feature makes it
64 for the end-to-end tests). Older suites are only finished far enough to say which
side to update. PROTOCOL.md section 2.

**Pairing and trust.** Each device has one long-term key (`secure::Identity`); a peer is
trusted only if its key is in the `TrustStore`. Pairing runs inside the encrypted
connection: one side shows a 6-digit code, the other types it, SPAKE2 turns it into a
key, and a confirmation tag binds it to this connection's handshake hash. Before trust
the host sends almost nothing and makes no monitors. Discovery answers only queries
carrying a tag of the PC's find secret, except while unpaired or its pairing window is
open (`find.rs` has the threat model). PROTOCOL.md "Trust" and "Pairing".

## 7. Errors and failure behaviour

The rule everywhere: **a failure is a state that is shown, not a hang and not a
crash.** Every wait has a limit, every limit ends in a named state, and the person
is told in their language.

- **How an error travels on the PC.** As an `anyhow::Error` with a
  `errors::UserError` in its chain; `errors::outcome` turns it into the reply's
  `ErrorCode`, and the headset shows its own text for the code. The PC's text goes to
  the log, the tray and the local API. A desktop that cannot be used at all says why as
  `platform::Unusable` (already translated), kept in `Brain::desk_unusable` and shown
  everywhere until a connect succeeds.
- **Lost connection.** Both sides end a session after 5 s with no record, or a write
  blocked for 5 s; the PC also uses TCP keepalive and `TCP_USER_TIMEOUT`. The PC keeps
  the monitors for `--linger` (`Phase::Lingering`) so a headset that comes back finds
  them; the headset's `session` marks the link `Link::Lost` and searches again
  (`connecting.rs`: `RETRY_PAUSE`, `QUICK_RETRY_AFTER`). A goodbye says why
  (`Goodbye` reasons by area), and the headset shows a text for it. End-to-end tests:
  `tests/e2e/failures.rs`.
- **Restart and crash.** The store writes atomically and durably on its own thread; a
  crash loses at most one pass, leftover temporary files are removed at the next
  start, screen numbers are reserved in blocks on disk so none is given twice. The PC's
  trust, rights and find secrets of a paired headset are one record in the `Store`,
  written by its thread. `platform::clean_up_after_crash` removes what a killed run left
  behind (Hyprland's and Sway's outputs, the sound devices); KWin removes its virtual
  outputs itself, which its desktop says as `DesktopCaps::cleans_up_after_crash`. The
  sockets' watcher starts a crashed child again only for something new, after 2, 4, 8 up
  to 60 s. On the headset, files are read once at start; a file of a newer format is set
  aside unread and never overwritten (`persist::LoadError::Newer`).
- **A hung external tool.** Other programs run through `platform::process::run` with a
  time limit. Encoder starts and stops run on a thread of their own and are left behind
  after their limit (`worker/timed.rs`). Encoder probes have `PROBE_TIMEOUT` each and
  count as failed when they hang. A desktop call with no limit shows in the worker's
  step, which the control loop watches (`worker/watch.rs`): after `STUCK` (15 s) the
  desktop is "not responding" (tray, log, local API, headsets); after `GIVE_UP` (2 min)
  the program ends so whoever started it starts it again. The control loop itself never
  waits for the desktop, an encoder, `pactl` or the headset.
- **A headset that floods the PC.** What a session's reader hands the control loop
  waits within the session's quota (`events::Quota`); past it the reader stops reading,
  TCP holds the rest back and the headset sees its own congestion (its pings go
  unanswered meanwhile). Its gaze and battery take no place (only the newest waits).
  The pointer does not wait for the loop at all (its input route), only for the
  reader; its other input waits within the session's places in the `input` thread's
  queue, and is dropped only when that thread takes nothing for `INPUT_STUCK` (3 s).
- **A desktop that refuses.** `NotYet(Duration)`: not now, ask again, others go on.
  `InputRefused`, `InputStopped`: the person said no or stopped remote control; not
  asked again by itself. A display that does not start stays in `Displays` as `Failed`
  in its place; a layout the desktop refused is tried again when due. An encoder that
  does not open moves that output alone to the next encoder. A stream too big for one
  headset fails for that headset only.
- **Panics.** A panic ends only its own thread. Shared locks recover from poisoning;
  every thread whose end matters reports it to its owner from a guard (also when it
  panics); both programs log every panic at error level with the thread's name, place
  and the first frames of its backtrace (`panic_log`, started first in `main`; on the
  headset it goes to the Android log, where stderr goes nowhere). The `input` thread
  additionally wraps each pass in `catch_unwind` and lets go of every held key and
  button, so a bug never leaves a key pressed. The local API's threads do their work
  again once under `catch_unwind` (`platform/local_api.rs`): what they work from is
  theirs alone and would go with a thread that ended.
- **On the headset**, video failures are typed (`video.rs`): a passing one recreates
  the codec after a pause growing from 0.2 s to 5 s and asks for a keyframe, never
  giving up; a lasting one is said once with its reason. A failure of the system (the
  cameras, the keyboard window, the microphone permission) arrives as a
  `PlatformEvent` and is shown in the menu; `note.rs` puts a result or a reason under
  the button that was pressed, or a toast when the menu is closed.

## 8. Performance rules

- **A headset frame allocates nothing.** The model, the hands, the menu's view, the
  layers and the effects take no memory in a frame: buffers live in structs and are
  cleared and refilled (`Model::take_effects(&mut Vec)`, `layers::plan(.., &mut Plan)`,
  `view::fx` keeping its list), texts without placeholders are formatted once per
  language (`lang::Texts`), the menu is rebuilt only when `Model::rev` moves.
  `crates/prostir-client/tests/frame_allocations.rs` counts allocations for a quiet
  frame, rays, drags, resizes, the pointer, the gaze, the hands of step 8 and a tracked
  keyboard; on the headset `alloc_count.rs` logs allocations per frame and the selftest
  reports `alloc_per_frame`. New per-frame code gets a case there.
- **The PC's hot paths reuse buffers.** Per frame, packet or input event: the transport
  keeps its buffers for the connection; a frame's bytes move from the router to the
  writer without a further copy (the router's copy for each session but the last stays
  until #386, section 2); the outbox frees dropped frames after letting go of its lock
  (`unlock`); the frame gate is atomics only; `std::mem::take` and put back instead of a
  new collection; a control loop pass runs only for events that can change state; the
  headset's input goes from its reader to the `input` thread past the control loop,
  through a snapshot read in place, with no memory taken on the way.
  `crates/prostir/src/outbox/frame_allocations.rs` counts what a video frame and a
  slice of sound allocate from the router to the socket, for one session and for two,
  and fails when a number goes over its limit. The limits are today's numbers, each
  with the issue that removes the copy; a change that lowers a number lowers its limit,
  and new per-frame code on that path gets its case there.
- **Zero copy where it matters.** Frames stay on the GPU from the desktop to the encoder
  (`encoder::choice` ranks encoders by whether they take the frames as they are;
  `Memory::DmaBuf`, `D3D11`). On the headset MediaCodec decodes into the compositor's
  surface; the app never touches the pixels. One encoding per stream for all headsets.
- **Nothing polls shared state.** Idle, every thread sleeps in the kernel (sockets,
  signals, `pactl subscribe`, the worker's inbox) and the control loop has no deadline;
  live, the control loop's one housekeeping timer is the only periodic work.
- **Deterministic maths.** In `prostir-layout` and `prostir-client` the trigonometric,
  exponential and power functions come from `prostir_layout::m` (pure-Rust `libm`,
  pinned exactly), never from `f32`/`f64` methods, which clippy refuses there. So seeded
  tests give the same desks on every C library. Nothing between the PC and the headset
  depends on these bits (section 6, "Who computes what"). `glam` is built with
  `scalar-math`, so x86 and ARM give the same bits too. The sky's pixels
  (`background.rs`) are the one exception. The headset's core iterates only ordered maps
  (`BTreeMap`), so a seed or a recording replays the same way.

## 9. Persistence, texts and neutrality

**Files on the PC** (`store/`, `store::config_dir()`: `~/.config/prostir/`,
`%APPDATA%\prostir\`): `settings.txt`, `screens.txt`, `headsets.txt`, plain `key value`
lines, one owner (`Store`). Lines a version does not know are kept and written back. What
is kept is what the person chose, not what came out of it. Command-line options hold for
the run only. The identity (`Store::identity`), the find secret and the paired headsets
(key, name, rights, find secret owed) are kept by the `Store`, which hands the setup and
find threads the key and a `TrustView` (`Store::trust`); `prostir_proto::secure` gives
only their text formats and the keys, `prostir-files` the atomic writes.

**Files on the headset** (`persist.rs`, `persist/disk.rs`): `settings.txt`,
`layout.txt`, `profiles.txt`, `keyboard.txt`. Each file has its own `format N`. New
lines do not change the format (unknown lines are kept); a format grows only when an
older reader would misread a line, and then a `Step` rewrites each older format to the
next. Texts are written by the part they belong to (`Settings::write_text`,
`layout::Desk::write_text`, `profiles::write_text`, `layout::write_keyboard`).

**Samples.** `crates/prostir/tests/samples/0.2.0/` and
`crates/prostir-client/tests/samples/0.2.0/` hold the files 0.2.0 writes from a full
state. `store/tests.rs` and `persist/samples.rs` read them whole into spelled-out values
and check that writing gives the same bytes. A new line in a file format is added to
its sample.

**Texts.** Every text a person reads is a Fluent message in a file of `lang/` (`en.ftl`,
complete and the reference; `uk.ftl`; and any language added since; ids `pc-`, `window-`,
`headset-`; `lang/dev/` for the headset's preview menu), a whole sentence with
placeholders. A language is one file: `prostir-lang`'s build script lists `BUILTIN` from the
files there are, and the language lists of all three programs come from it, so no Rust
changes for a new language ([TRANSLATING.md](TRANSLATING.md)). Checks:
`prostir-lang/tests/files.rs` runs `prostir_lang::audit` over every file (it parses and
names its language; only messages English has, with its placeholders, terms and
attributes; the plural forms its language needs; only characters the headset's font has;
no long dashes; a partial file passes and the rest is English) and checks that every id
the code names exists and every message is named. The headset's menu tests and the PC's
text tests run in every built-in language, so a translation that does not fit fails there.
`crates/prostir/tests/texts.rs` and the window's and headset's `texts` tests (no text as a
string in code; `texts-allow.txt` lists the exceptions with reasons; no long dashes). A
pseudo-language (`i18n/pseudo.rs`, and the menu's overflow test) makes every text longer so
a layout that fits it fits a wordier language. `cargo lang` says where each language
stands (translated, missing, changed in English since translated, ready for the menus a
person sees first) with the checks of the tests. The credit of a translation is a
`# Translators: ...` comment at the top of its file, shown on the headset's Help page and
beside the language choice in the settings window.

**Neutrality.** The headset's code, assets, texts and tests name no desktop, sound
system, maker, headset or store (`crates/prostir-client/tests/neutrality.rs`);
`neutrality-allow.txt` lists the real exceptions (a vendor's OpenXR extension, the
store module) with reasons. What the PC and its desktop are called comes from the PC at
run time.

## 10. Testing methodology

- **Unit tests of pure rules** next to the code, with the time and every input passed
  in: `brain`, `door`, `pairing`, `pacing`, `priority`, `input/held`, `session`,
  `pending`, `video`, `presence`, `autoscale`, the `World`, the headset's session core
  (`net::link::LinkCore`).
- **Property tests with fixed seeds.** No property-testing crate: the generators are
  written here and seeded, so a failure comes back from its seed.
  `prostir-layout/tests/properties.rs` checks every layout invariant over thousands of
  arrangements and prints the smallest failing one (a shrinker in `tests/common`);
  `world/tests/property.rs` runs random desks through every operation (no two monitors
  ever cut into each other, none hides another); `damaged_messages_never_panic_and_read_back_exactly`
  feeds broken bytes to the decoder.
- **Metamorphic tests.** `prostir-layout/tests/metamorphic.rs` changes an arrangement in
  a way whose effect is known and checks the plan changes exactly so, or not at all.
- **Regression tests** of real failures seen in the headset
  (`prostir-layout/tests/regressions.rs`, `tests/line_up.rs`, the `three_2560` data).
- **Golden hashes.** The headset menu's pictures and answers are hashed
  (`ui/tests/golden`, `hashes.txt`, `hashes-preview.txt`): a refactoring leaves them
  unchanged, a change of look on purpose rewrites them with `PROSTIR_BLESS=1` and the
  difference shows in review. The window has picture snapshots (`tests/pictures.rs`,
  needs a GPU) and keyboard/screen-reader tests (`tests/window/`).
- **Record and replay of interaction.** `interaction/record.rs` records every
  `FrameInput` with the room it started in; `interaction/record/tests.rs` plays scripted
  and real recordings (`tests/input/*.rec`) and compares the journal of what the hands
  asked with `tests/input/*.expected`. `cargo run -p prostir-client --example replay`.
- **The PC's control loop in unit tests**: built with fake sinks, driven by events with
  made-up times, its effects compared.
- **Fake desktop end to end.** `cargo e2e` builds the real PC program with
  `platform/fake` (monitors drawn in memory, a fake `pactl`, commands through
  `$XDG_RUNTIME_DIR/fake-desktop` such as `refuse-scale`, `unplug`, `sound-gone`,
  `close`) and drives it with `FakeHeadset` over a real encrypted connection
  (`crates/prostir/tests/e2e`: pairing, monitors, stalls, keyframes, rekeying, sound,
  input, the local API, MCP).
- **Fake headset and fake PC.** `prostir-testkit`: `FakeHeadset` for the PC; `FakePc`
  for the headset's network tests on Linux and its on-device selftest
  (`scripts/selftest-headset.sh`); `prostir-probe` against a real PC by hand.
- **Real compositors** in containers: `tests/env-matrix/`.
- **Dependencies.** `cargo deny check` (`deny.toml`, run by `.github/workflows/deny.yml`
  when the dependencies change and every Monday) fails on a known vulnerability, a
  yanked crate, an unmaintained one that is not listed, a licence that is not allowed
  (no copyleft but Prostir's own crates) and a crate from anywhere but crates.io. An
  exception in `deny.toml` carries its reason beside it.
- **Every fix comes with a test that fails without it.** Revert the fix, see the test
  fail, put it back. A randomized or property test that fails is a bug to find, never a
  threshold to loosen without a stated reason.

## 11. Patterns used throughout

- **Single owner of state.** On the PC the control loop (`Brain`); on the headset the
  `Model`; files have one writer (`Store`'s thread, `persist::Saver`); the virtual input
  devices belong to the `input` thread; the desktop to the `desk` worker.
- **Events over shared mutation.** Threads send events (`events::Event`, `app::Event`,
  `NetEvent`, `worker::Done`) to the owner instead of locking its state. The data
  path's shared structures (section 3) are the one exception, and they hold delivery
  state, not decisions.
- **Wanted state, not commands**, to workers: `worker::Wanted` and the sound worker's
  state, newest wins; the worker reconciles step by step.
- **Pure core, I/O at the edges.** Rules take the time and inputs as parameters and
  return decisions or effects (`app::Effect`, `NetCmd`); the shell or the control loop
  does the I/O. On the headset clippy enforces it.
- **Capabilities as data**: `DesktopCaps`, `FrameSource`, `caps::Caps`, protocol feature
  numbers. Decide by what something can do, never by its name.
- **Explicit failure states**: `OutputHealth`, `Failed` displays, `Phase`, `Link::Lost`,
  video trouble versus lasting failure, `Unusable`, `NotYet`. Each is shown to the
  person.
- **Every wait has a limit**, and the limit's end is a state (`STUCK`, `GIVE_UP`,
  `PROBE_TIMEOUT`, the 20 s and 30 s answers to requests and commands).
- **No hidden global state in the cores.** Process-wide statics are allowed only where
  the process is the real scope: the language tables, the signal pipe, the headset's
  allocation counter, and the fake desktop's state in tests. Pairing, USB forwarding,
  encoder probes and caches belong to an owner and are passed explicitly. New state goes
  to an owner, not into a static.
- **Panics stay in their thread.** A panic ends only its own thread: shared locks
  recover from poisoning, a thread whose end matters tells its owner from a guard, and
  every panic is logged with its thread's name (section 7).
- **Old data and old peers keep working**: unknown lines kept, unknown tags skipped,
  late fields with defaults, frozen samples and the frozen handshake.

## 12. Adding things the right way

Each of these starts with a short design note agreed in the issue (see CONTRIBUTING.md,
"Sending a change"). Copy names from the code, not from memory.

**A new PC setting**

1. Field on `store::settings::Settings`, parsed and written as a `key value` line, only
   when it differs from the default; a line added to
   `crates/prostir/tests/samples/0.2.0/settings.txt` and to the sample test.
2. The state field in `prostir_api::State` (with a default for older clients) and a
   `Request` with its name in `prostir_api::REQUESTS`; handled in `local.rs`, which
   changes the `Store` and sends the state before the reply. Tests pin the JSON.
3. `prostir ctl` (`ctl.rs`) and, if it fits, an MCP tool (`mcp.rs`); LOCAL-API.md.
4. The window page reads the state and sends the request (`prostir-window/src/pages`),
   the mock service (`mock.rs`) answers the same way; window tests.
5. If the headset must know it, a field at the end of a host part (tail rule) or a new
   part, behind a capability where the value is new.
6. Texts in `lang/en.ftl` and `lang/uk.ftl`; `CHANGELOG.md`.

**A new headset setting**

1. Field on `settings::Settings` and its line in `Settings::write_text` and the reader
   (a new line keeps the format; a changed meaning is a new format with a `Step`);
   sample in `crates/prostir-client/tests/samples/0.2.0/settings.txt`.
2. An `ui::Action` for it, handled in `app/actions/settings.rs` (or the topic's file),
   bumping `Model::rev` when the menu shows it, and marking the file dirty.
3. Shown through `ui::UiState` (filled in `view::build`) on its page; texts in both
   `.ftl` files; golden hashes rewritten on purpose; overflow test passes.
4. If the PC acts on it, it goes in the headset's `Prefs` part (tail rule).

**A new protocol message or field**

1. A design note first, and a closer review for anything near the handshake, keys or
   pairing.
2. The next free number of its area (tag, kind, feature, error code); never a reused or
   reserved one.
3. A field at the end only, `#[wire(late)]` with its default. A new enum value comes
   with a capability and a fallback, added to PROTOCOL.md's table and to
   `every_enum_value_has_a_capability_and_a_fallback`.
4. Round trip, tail and strictness tests in `prostir-proto/src/tests.rs`; a part checked
   on arrival if it has rules.
5. `PROTO_REVISION` raised by 1 if an older development build cannot skip it;
   PROTOCOL.md and CHANGELOG.md updated.
6. Both sides handle it; an end-to-end test with `FakeHeadset` or `FakePc`.

**A new desktop backend**

1. A module under `platform/linux/<desktop>/` implementing `Desktop` and `Output`, and
   `Windows`, `Pointer`, `CursorSource`, `OpenInput` where it can (else `None`).
2. Its `DesktopCaps` filled honestly; logical pixels across the contract; `NotYet`,
   `Unusable` and `InputRefused` where they apply; every external program through
   `platform::process::run` with a limit.
3. Added to the registry of backends in `platform::linux::desktop`
   (`Backend { name, detect, connect }`), its `detect` recognising the desktop
   positively; a test that an unknown desktop is `Unusable`.
4. What a crashed run leaves behind goes in `platform::clean_up_after_crash`, unless
   the desktop removes it itself (then `DesktopCaps::cleans_up_after_crash` says so).
5. Contract tests beside it (as in `platform/contract.rs` and `gnome/tests.rs`), a check
   in `tests/env-matrix` or a `scripts/check-<desktop>.sh`, and the README's list.
6. Nothing in the core changes; if it must, the contract is missing a capability: add it
   as data.

**A new headset menu page**

1. A `Tab` or `Section` in `ui/action.rs`; a file in `ui/pages/` dispatched from
   `ui/pages/mod.rs`; shared parts from `ui/widgets.rs`; colours from `ui/colors.rs`.
2. Everything it shows comes from `ui::UiState`, filled in `view::build` from the
   `Model`; its buttons are `Action`s handled in `app/actions/`.
3. Texts `headset-...` in both `.ftl` files (and `lang/dev/` for the preview menu).
4. Overflow test in every language, golden hashes rewritten with `PROSTIR_BLESS=1`,
   `frame_allocations.rs` still zero, `--example panel_preview` to look at it.
