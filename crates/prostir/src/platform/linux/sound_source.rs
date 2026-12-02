//! Which monitor the PC's sound comes from: the window of the app that is playing.
//! PipeWire says which processes play (their streams carry the process id), the
//! compositor says where their windows are. The headset then places the sound on that
//! side (the "sound from the screen" option). The choice itself is in `chooser`; this
//! file asks the sound system and the desktop, and keeps the answer.

mod chooser;

use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use serde_json::Value;

use crate::platform::{AppWindow, OutputKey, WindowList, run};
use chooser::{Chooser, Playing};

/// Looks every second and a half, off the session loop (asking KWin takes a moment).
pub struct Watcher {
    on: Arc<AtomicBool>,
    found: Arc<Mutex<Option<OutputKey>>>,
}

impl Watcher {
    /// Looks with `windows`, the desktop's list of windows, while the desktop keeps it;
    /// without one (a desktop with no windows), nothing is ever found.
    pub fn start(windows: Option<Arc<dyn WindowList>>) -> Self {
        let on = Arc::new(AtomicBool::new(true));
        let found = Arc::new(Mutex::new(None));
        let (running, slot) = (on.clone(), found.clone());
        let Some(windows) = windows else {
            return Self { on, found };
        };
        // Held weakly: what the list holds (KWin's reports on D-Bus) goes with the
        // desktop, not with this thread.
        let windows: Weak<dyn WindowList> = Arc::downgrade(&windows);
        let _ = std::thread::Builder::new()
            .name("sound-source".into())
            .spawn(move || {
                let mut chooser = Chooser::default();
                while running.load(Ordering::Relaxed) {
                    let Some(list) = windows.upgrade() else {
                        break;
                    };
                    let looked = look(&mut chooser, list.as_ref());
                    drop(list);
                    // A look that failed (no answer from the sound system or the
                    // desktop) is not "nothing plays": the last answer stays.
                    if let Some(now) = looked {
                        *slot.lock().unwrap() = now;
                    }
                    std::thread::sleep(Duration::from_millis(1500));
                }
            });
        Self { on, found }
    }

    /// The output sound comes from, as last found.
    pub fn output(&self) -> Option<OutputKey> {
        self.found.lock().unwrap().clone()
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.on.store(false, Ordering::Relaxed);
    }
}

/// `pactl -f json list <what>` as a JSON array; `None` when `pactl` did not give one.
fn pactl_list(what: &str) -> Option<Vec<Value>> {
    let out = run(
        Command::new("pactl").args(["-f", "json", "list", what]),
        Duration::from_secs(3),
    )
    .ok()?;
    if !out.status.success() {
        return None;
    }
    serde_json::from_slice::<Value>(&out.stdout)
        .ok()?
        .as_array()
        .cloned()
}

/// The streams that are playing; `None` when the sound system did not answer (which
/// is not the same as nothing playing).
fn playing() -> Option<Vec<Playing>> {
    let streams = pactl_list("sink-inputs")?;
    if streams.is_empty() {
        return Some(Vec::new());
    }
    // Native PipeWire programs (mpv, say) put their process on the client, not on
    // the stream.
    let clients = pactl_list("clients")?;
    Some(playing_of(&streams, &clients))
}

/// The streams of `pactl list sink-inputs` that are playing, with the process and name
/// they have of their own or of their client in `pactl list clients`.
fn playing_of(streams: &[Value], clients: &[Value]) -> Vec<Playing> {
    let prop = |v: &Value, k: &str| {
        v.get("properties")
            .and_then(|p| p.get(k))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned()
    };
    // Numbers may come as strings.
    let number =
        |v: Option<&Value>| v.and_then(|v| v.as_u64().or_else(|| v.as_str()?.parse().ok()));
    streams
        .iter()
        .filter(|i| i.get("corked").and_then(Value::as_bool) == Some(false))
        .filter_map(|i| {
            // A stream with no index has no identity to follow.
            let index = u32::try_from(number(i.get("index"))?).ok()?;
            let client = number(i.get("client"))
                .and_then(|c| clients.iter().find(|x| number(x.get("index")) == Some(c)));
            let either = |k: &str| {
                let own = prop(i, k);
                if own.is_empty() {
                    client.map(|c| prop(c, k)).unwrap_or_default()
                } else {
                    own
                }
            };
            let binary = either("application.process.binary");
            let app = either("application.name");
            if ignored(&binary, &app) {
                return None;
            }
            Some(Playing {
                index,
                pid: either("application.process.id").parse().unwrap_or(0),
                name: if binary.is_empty() { app } else { binary },
            })
        })
        .collect()
}

/// Prostir's own streams (the headset microphone and the like, some played by a
/// helper such as `pacat`) and PipeWire's tools do not count, nor nameless streams.
fn ignored(binary: &str, app: &str) -> bool {
    let name = if binary.is_empty() { app } else { binary };
    name.is_empty()
        || name.starts_with("pw-")
        || [binary, app]
            .iter()
            .any(|n| n.eq_ignore_ascii_case("prostir"))
}

/// The parent of process `pid`.
fn parent(pid: u32) -> Option<u32> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // "pid (comm) state ppid ...": comm may hold spaces and parentheses.
    let rest = stat.get(stat.rfind(')')? + 2..)?;
    rest.split_whitespace().nth(1)?.parse().ok()
}

/// One look: what plays and where the windows are, and the output the sound comes from.
/// `None` when the sound system or the desktop did not answer: nothing is changed then,
/// not even in `chooser`.
fn look(chooser: &mut Chooser, windows: &dyn WindowList) -> Option<Option<OutputKey>> {
    look_with(chooser, playing, || windows.all(), &parent)
}

/// [`look`] with what asks the sound system and the desktop given.
fn look_with(
    chooser: &mut Chooser,
    playing: impl FnOnce() -> Option<Vec<Playing>>,
    windows: impl FnOnce() -> Option<Vec<AppWindow>>,
    parent: &dyn Fn(u32) -> Option<u32>,
) -> Option<Option<OutputKey>> {
    let playing = playing()?;
    // With nothing playing, the desktop is not asked.
    let list = if playing.is_empty() {
        Vec::new()
    } else {
        windows()?
    };
    Some(chooser.look(&playing, &list, parent))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prostirs_own_streams_do_not_count() {
        assert!(ignored("pacat", "prostir"));
        assert!(ignored("prostir", ""));
        assert!(ignored("pw-cat", "pw-cat"));
        assert!(ignored("", ""));
        assert!(!ignored("firefox", "Firefox"));
        assert!(!ignored("", "Spotify"));
    }

    #[test]
    fn playing_streams_are_read_with_the_process_of_their_client() {
        let streams: Vec<Value> = serde_json::from_str(
            r#"[
              {"index": 12, "corked": false, "client": "30", "properties": {
                 "application.name": "Firefox", "application.process.binary": "firefox",
                 "application.process.id": "4242"}},
              {"index": "13", "corked": false, "client": 31, "properties": {
                 "application.name": "mpv"}},
              {"index": 14, "corked": true, "properties": {"application.name": "paused"}},
              {"index": 15, "corked": false, "properties": {"application.name": "prostir"}},
              {"corked": false, "properties": {"application.name": "no-index"}}
            ]"#,
        )
        .unwrap();
        let clients: Vec<Value> = serde_json::from_str(
            r#"[
              {"index": "31", "properties": {"application.process.id": "777",
                 "application.process.binary": "mpv"}}
            ]"#,
        )
        .unwrap();
        let found = playing_of(&streams, &clients);
        let seen: Vec<_> = found
            .iter()
            .map(|p| (p.index, p.pid, p.name.as_str()))
            .collect();
        // A paused stream, Prostir's own and one with no index are not in it.
        assert_eq!(seen, [(12, 4242, "firefox"), (13, 777, "mpv")]);
    }

    #[test]
    fn a_failed_look_changes_nothing_and_is_not_nothing_playing() {
        let stream = |index, pid, name: &str| Playing {
            index,
            pid,
            name: name.into(),
        };
        let window = |id: &str, pid, output: &str| AppWindow {
            id: id.into(),
            pid,
            class: String::new(),
            output: OutputKey::new(output),
            fullscreen: false,
            minimised: false,
        };
        let call = stream(1, 100, "call");
        let video = stream(2, 200, "video");
        let windows = vec![window("c", 100, "DP-1"), window("v", 200, "DP-2")];
        let no_parent = |_: u32| None;
        let at = |c: &mut Chooser, streams: &[Playing]| {
            look_with(
                c,
                || Some(streams.to_vec()),
                || Some(windows.clone()),
                &no_parent,
            )
        };
        let out = |name: &str| Some(Some(OutputKey::new(name)));

        let mut chooser = Chooser::default();
        assert_eq!(at(&mut chooser, std::slice::from_ref(&call)), out("DP-1"));
        // The video starts: one look is not enough to take the direction.
        assert_eq!(
            at(&mut chooser, &[call.clone(), video.clone()]),
            out("DP-1")
        );
        // `pactl` fails: no answer at all, which is not "nothing plays" (`Some(None)`).
        let failed = look_with(&mut chooser, || None, || panic!("not asked"), &no_parent);
        assert_eq!(failed, None);
        // The window list fails: no answer either.
        let both = vec![call.clone(), video.clone()];
        let failed = look_with(&mut chooser, || Some(both.clone()), || None, &no_parent);
        assert_eq!(failed, None);
        // The failed looks were not looks: the video has played in two looks in a row
        // now, and takes the direction, though four calls were made since it began.
        assert_eq!(at(&mut chooser, &[call, video]), out("DP-2"));
        // Nothing playing is an answer, and the desktop is not asked.
        let idle = look_with(
            &mut chooser,
            || Some(Vec::new()),
            || panic!("not asked"),
            &no_parent,
        );
        assert_eq!(idle, Some(None));
    }

    #[test]
    fn parents_are_read_from_proc() {
        let me = std::process::id();
        assert!(parent(me).is_some_and(|p| p > 0 && p != me));
    }
}

#[cfg(test)]
mod live {
    /// Prints what the desktop reports (run by hand: `cargo test -- --ignored live`).
    #[test]
    #[ignore = "by hand: reads the real desktop"]
    fn live_windows_and_sound() {
        let mut desktop =
            crate::platform::connect(&crate::platform::GpuDevices::default()).unwrap();
        let list = desktop.windows().unwrap().list();
        for w in list.all().unwrap_or_default() {
            eprintln!("window {w:?}");
        }
        eprintln!("playing {:?}", super::playing());
        let mut chooser = super::Chooser::default();
        eprintln!("sound from {:?}", super::look(&mut chooser, list.as_ref()));
    }
}
