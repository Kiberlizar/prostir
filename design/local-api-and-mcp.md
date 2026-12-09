# Local API, `prostir ctl`, D-Bus, MCP

Status: works in `dev/0.2.0`, including arrangement from the PC; on Windows the named pipe is after 0.2.0. The contract for clients: `LOCAL-API.md`; the types are in the `prostir-api` crate, shared by the service and clients, the JSON is pinned by tests.

## Decided

### Transport and access
- The D-Bus session bus: name `io.github.prostir_app.Prostir`, object `/io/github/prostir_app/Prostir`, interface `io.github.prostir_app.Prostir1`, errors `...Prostir1.Error.<Name>`. An incompatible change adds `Prostir2` alongside. If the project gets its own domain some day: a new bus name, the old one stays as a second name until the next major version.
- Access: only programs of the same user (the session bus); the same trust as the tray icon (it also sees the pairing code). The person at the PC acts with all permissions; there is no separate check per request.
- Windows: the same JSON over a named pipe `\\.\pipe\prostir-<SID>`, one object per line.
- No D-Bus activation: when Prostir is not running, a call at once gives `ServiceUnknown`; `prostir` starts it. Prostir is on the bus only while something needs it (sleep mode holds only the systemd sockets or the watcher); it leaves 10 s after nothing needs it. The bus vanished: Prostir takes the name again (1 s, then doubling up to a minute).

### Methods, signals, order
- `Call(request_json) → answer_json` (any request, up to 64 KiB; the window and `ctl` go this way), `GetState → (revision, state_json)`, typed methods for hotkeys and scripts (headset commands, profiles, monitors, quality, pairing, `SetInput` and so on), the properties `Version`, `StateVersion`.
- Signals: `StateChanged(revision, state_json)` (the whole state, never a delta, up to 10 per second), `HeadsetConnected(headset, name, via)` (`wifi`/`usb`), `HeadsetDisconnected(headset, reason)`, `HeadsetWorn`.
- Order: the reply comes after the `StateChanged` that shows the change; revisions count from 1 after each start.
- Timeouts: a headset command waits up to 30 s (`TimedOut`); `ctl` and the window wait 35 s; `busctl` and `gdbus` need `--timeout=35`.

### `prostir ctl`
- Commands: `status`, `watch` (a line per change), `recenter|lineup|showmouse|reset`, `profile` (and `rename`), `cinema|focus|follow|mic|nolimits|lock on|off`, `preset`, `curve`, `distance METRES`, `place ID [YAW PITCH] [distance] [width] [pc] [seen]`, `monitor list|add|remove|retry|primary`, `screen show|hide`, `screenshot ID`, `quality|sharp|codec`, `sound headset|pc`, `pair`, `headsets|forget`, `input on|off HEADSET`, `autostart`, `count`, `settings`, `quit`.
- `--json`: one object (a reply, a state, a list) or `{"error": NAME, "text": ...}`. Exit codes: 0 done, 1 failed, 2 Prostir is not running or there is no headset, 3 no reply in time, 64 wrong arguments. `ctl status` does not start Prostir.

### MCP (`prostir mcp`)
- A thin wrapper over the local API, not a new interface: each tool is one `Call` or `GetState` with the same replies and errors. What `ctl` can do, MCP can do; the only new thing in the service is the `screenshot` request.
- A separate process, stdio, JSON-RPC 2.0 by lines; its own JSON-RPC without `rmcp` (without tokio, schemars, macros; a few hundred lines on top of `serde_json`). MCP versions `2025-11-25`, `2025-06-18`, `2025-03-26`, `2024-11-05`; to any other it answers with the newest. Only the protocol on stdout, the log on stderr.
- It reaches Prostir through the same `CtlClient` (D-Bus), the connection is lazy and recovers after a break. stdin is read by a separate thread: non-JSON gives `-32700`, and reading goes on; `ping` answers at once; `notifications/cancelled` stops `wait_for_state`; with a `progressToken` the wait sends progress once a second.
- Errors: a refusal from Prostir, `NotRunning`, `TimedOut`, `BadArgument` are a result with `isError: true` and `{"error", "text"}`, like `ctl --json`; JSON-RPC errors only for a broken protocol. When Prostir is not running, everything gives `NotRunning`, and only the tool `start` starts it (like `prostir`: the watcher or systemd, otherwise `systemd-run --user`; with no session and no systemd, with an explanation).
- Tools: state and monitors (`get_state`, `list_monitors`, `add_monitor`, `remove_monitor`, `retry_monitor`, `set_primary`, `place_monitor`, `set_scale`, `show_pc_display`), headset commands, profiles and modes, quality, codec, `set_sharp`, sound, pairing and forgetting, `autostart`, `quit`; `call` (any request, including one newer than this MCP); `screenshot_monitor`; `wait_for_state` (a condition on a JSON Pointer: `equals`, `contains` recursively, `exists`; timeout 10 s, up to 50; it looks at `GetState`, wakes on `StateChanged` and by itself once a second).
- Screenshot: the `screenshot` request with `id` (a monitor or a window panel) → `path` of a PNG in "Pictures/Prostir" and `whole` (the desktop could capture only the whole desktop). KDE: Spectacle or, while the monitor is being sent to the headset, the decoded fresh keyframe of the stream; Hyprland `grim -o`. Up to 20 s. MCP returns `image/png` as base64 and without `keep` deletes the file; it reads only a regular `.png` in its own folder that starts like a PNG. Over 5 MB it does not send the image, only the path.
- Security: only the same user, no network port. `quit`, `forget_*`, `autostart` have `destructiveHint`, reads have `readOnlyHint` (a screenshot does not); schemas are closed (`additionalProperties: false`). What the MCP client sees, the model behind it sees too: the state contains the pairing code while it is shown, and a screenshot on KDE without a stream shows the whole desktop. This is stated in the tool descriptions and in `LOCAL-API.md`.
- Tests: unit tests with a fake `CtlClient`; e2e through stdio with a fake desktop; by hand on KDE (add a monitor, wait for `running`, take a screenshot).
- The arrangement distance in metres: `ctl distance METRES`, `place`; there is no separate "Closer/Farther" command.
- Traffic per monitor (Mbit/s, frames per second, keyframes) in `ctl status` and the local API is in 0.2.0 as part of diagnostics (`video-pipeline.md`, #206).
- Postponed: MCP resources and subscriptions (`wait_for_state` covers the need); shrinking large screenshots; cancelling interrupts only `wait_for_state`, a headset command or a screenshot runs to the end without a reply.
