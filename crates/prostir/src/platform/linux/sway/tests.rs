use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::json;

use super::ipc::tests::FakeSway;
use super::ipc::{EVENT_OUTPUT, EVENT_SHUTDOWN, EVENT_WORKSPACE, RUN_COMMAND, encode};
use super::*;

/// What Sway 1.11 answered in a container (`fixtures/`): two headless outputs, the
/// second made with `create_output` and set to 2560x1440 at 125 %.
const OUTPUTS: &str = include_str!("fixtures/1.11/outputs.json");

#[test]
fn reads_the_outputs_sway_lists() {
    let heads = parse_outputs(&serde_json::from_str(OUTPUTS).unwrap());
    assert_eq!(heads.len(), 2);
    let made = &heads[1];
    assert_eq!(made.name, "HEADLESS-2");
    assert_eq!((made.width, made.height, made.scale), (2560, 1440, 1.25));
    assert_eq!(made.logical(), (2048, 1152));
    assert_eq!((made.x, made.y, made.refresh), (100_010, 0, 60.0));
    // Sway says `Unknown` where a display says nothing: nothing, then.
    assert_eq!((made.make.as_str(), made.serial.as_str()), ("", ""));
    // A mode set without a rate says 0 Hz: kept, so a mode sent back names none.
    assert_eq!(heads[0].refresh, 0.0);
    assert!(heads[0].focused && !heads[0].disabled);
}

/// Sway 1.10.1 (Debian 13), 1.11 (Fedora 43) and 1.12 (Arch) list outputs alike.
#[test]
fn every_version_lists_outputs_alike() {
    for (version, text) in [
        ("1.10.1", include_str!("fixtures/1.10.1/outputs.json")),
        ("1.11", OUTPUTS),
        ("1.12", include_str!("fixtures/1.12/outputs.json")),
    ] {
        let heads = parse_outputs(&serde_json::from_str(text).unwrap());
        let names: Vec<&str> = heads.iter().map(|h| h.name.as_str()).collect();
        assert_eq!(names, ["HEADLESS-1", "HEADLESS-2"], "{version}");
        assert_eq!(heads[1].logical(), (2048, 1152), "{version}");
    }
    for text in [
        include_str!("fixtures/1.10.1/version.json"),
        include_str!("fixtures/1.11/version.json"),
        include_str!("fixtures/1.12/version.json"),
    ] {
        let v: Value = serde_json::from_str(text).unwrap();
        assert_eq!(v["major"], 1);
    }
}

#[test]
fn reads_disabled_and_turned_displays() {
    let v = json!([
        {"name": "eDP-1", "make": "BOE", "model": "0x0BCA", "serial": "", "active": false,
         "rect": {"x": 0, "y": 0, "width": 0, "height": 0}},
        {"name": "DP-2", "make": "Dell Inc.", "model": "DELL U2720Q", "serial": "ABC",
         "active": true, "scale": 1.5, "transform": "90",
         "rect": {"x": 1920, "y": 0, "width": 1440, "height": 2560},
         "current_mode": {"width": 3840, "height": 2160, "refresh": 59997}}
    ]);
    let heads = parse_outputs(&v);
    assert!(heads[0].disabled);
    assert_eq!(heads[0].scale, 1.0);
    let dp = &heads[1];
    assert_eq!(
        (dp.width, dp.height),
        (2160, 3840),
        "turned: as on the desktop"
    );
    assert_eq!(dp.logical(), (1440, 2560));
    assert!((dp.refresh - 59.997).abs() < 1e-9);
    assert_eq!(dp.model, "DELL U2720Q");
}

#[test]
fn writes_output_commands() {
    let r = Rule {
        name: "HEADLESS-3".into(),
        width: 2560,
        height: 1440,
        refresh: 60.0,
        x: -2048,
        y: 360,
        scale: 1.25,
    };
    assert_eq!(
        rule_command(&r, true),
        r#"output "HEADLESS-3" mode 2560x1440@60Hz position -2048 360 scale 1.25"#
    );
    // A display of the PC: only its place.
    let dp = Rule {
        name: "DP-1".into(),
        refresh: 59.951,
        scale: 1.0,
        ..r
    };
    assert_eq!(
        rule_command(&dp, false),
        r#"output "DP-1" position -2048 360"#
    );
    assert!(
        rule_command(&dp, true).contains("@59.951Hz")
            && rule_command(&dp, true).ends_with("scale 1")
    );
    // No rate of its own (a nested Sway's output): the mode names none, which such an
    // output refuses (Sway 1.12, wlroots 0.19: "Requested backend configuration failed",
    // and it can no longer be captured).
    let nested = Rule {
        name: "WL-2".into(),
        refresh: 0.0,
        ..r.clone()
    };
    assert_eq!(
        rule_command(&nested, true),
        r#"output "WL-2" mode 2560x1440 position -2048 360 scale 1.25"#
    );
    // A name with a space, a quote or a `;` stays one argument.
    let odd = Rule {
        name: "a \"b\"; c".into(),
        ..r
    };
    assert_eq!(
        rule_command(&odd, false),
        r#"output "a \"b\"; c" position -2048 360"#
    );
}

fn head(name: &str) -> Head {
    Head {
        name: name.into(),
        width: 1920,
        height: 1080,
        refresh: 60.0,
        x: 0,
        y: 0,
        scale: 1.0,
        focused: false,
        disabled: false,
        make: String::new(),
        model: String::new(),
        serial: String::new(),
    }
}

#[test]
fn the_new_output_is_the_one_that_was_not_there() {
    let before = [head("eDP-1"), head("HEADLESS-1")];
    let one = [head("eDP-1"), head("HEADLESS-1"), head("HEADLESS-4")];
    assert_eq!(new_outputs(&before, &one), ["HEADLESS-4"]);
    // Inside another desktop it is a window, `WL-N`.
    let nested = [head("WL-1"), head("WL-2")];
    assert_eq!(new_outputs(&[head("WL-1")], &nested), ["WL-2"]);
    let two = [head("HEADLESS-9"), head("HEADLESS-10"), head("eDP-1")];
    assert_eq!(new_outputs(&[head("eDP-1")], &two).len(), 2);
    assert!(new_outputs(&before, &before).is_empty());
}

#[test]
fn reads_a_variable_of_sways_environment() {
    let all = b"PATH=/usr/bin\0WLR_NO_HARDWARE_CURSORS=1\0WLR_X=2\0";
    assert_eq!(
        environ_var(all, "WLR_NO_HARDWARE_CURSORS").as_deref(),
        Some("1")
    );
    assert_eq!(environ_var(all, "WLR"), None);
    assert_eq!(environ_var(all, "HOME"), None);
}

#[test]
fn hears_a_reload_and_sway_quitting() {
    let reload = br#"{ "change": "reload", "old": null, "current": null }"#;
    assert_eq!(heard(EVENT_WORKSPACE, reload), Heard::Reload);
    assert_eq!(
        heard(EVENT_WORKSPACE, br#"{ "change": "focus" }"#),
        Heard::Other
    );
    assert_eq!(
        heard(EVENT_SHUTDOWN, br#"{ "change": "exit" }"#),
        Heard::Shutdown
    );
    assert_eq!(
        heard(EVENT_OUTPUT, br#"{ "change": "unspecified" }"#),
        Heard::Other
    );
    assert_eq!(heard(EVENT_WORKSPACE, b"garbage"), Heard::Other);
}

#[test]
fn the_pointer_goes_apart_only_with_sessions_and_a_cursor_of_its_own() {
    assert_eq!(pointer_in_frames(true, None), None);
    assert_eq!(pointer_in_frames(true, Some("0")), None);
    assert_eq!(pointer_in_frames(true, Some("")), None);
    assert!(
        pointer_in_frames(true, Some("1")).is_some(),
        "two pointers otherwise"
    );
    assert!(
        pointer_in_frames(false, None).is_some(),
        "Sway 1.10 and older"
    );
}

/// A pretend Sway that keeps outputs: `create_output` adds `HEADLESS-N` (or, told
/// it is nested, `WL-N` with no rate of its own, which refuses a mode with one),
/// `output …` sets them (unless it is told to answer `success` and do nothing),
/// `unplug` removes them.
struct MiniSway {
    fake: FakeSway,
    outputs: Arc<Mutex<Vec<Head>>>,
    applies: Arc<AtomicBool>,
    nested: Arc<AtomicBool>,
}

impl MiniSway {
    fn start(name: &str, outputs: Vec<Head>) -> Self {
        let outputs = Arc::new(Mutex::new(outputs));
        let applies = Arc::new(AtomicBool::new(true));
        let nested = Arc::new(AtomicBool::new(false));
        let (o, a, n) = (outputs.clone(), applies.clone(), nested.clone());
        let created = Mutex::new(10);
        let fake = FakeSway::start(name, move |kind, payload| {
            let mut outputs = o.lock().unwrap();
            let reply = match kind {
                GET_OUTPUTS => {
                    serde_json::to_string(&outputs.iter().map(listed).collect::<Vec<_>>()).unwrap()
                }
                RUN_COMMAND => {
                    let done: Vec<Value> = payload
                        .split("; ")
                        .map(|c| {
                            let ok = run(
                                c,
                                &mut outputs,
                                &created,
                                a.load(Ordering::Relaxed),
                                n.load(Ordering::Relaxed),
                            );
                            json!({"success": ok})
                        })
                        .collect();
                    Value::Array(done).to_string()
                }
                _ => "{}".to_owned(),
            };
            Some(encode(kind, &reply))
        });
        Self {
            fake,
            outputs,
            applies,
            nested,
        }
    }

    fn state(&self, file: &Path) -> State {
        State::new(self.fake.client(), file.to_owned())
    }

    fn names(&self) -> Vec<String> {
        self.outputs
            .lock()
            .unwrap()
            .iter()
            .map(|h| h.name.clone())
            .collect()
    }

    fn commands(&self) -> Vec<String> {
        self.fake
            .heard()
            .into_iter()
            .filter(|(k, _)| *k == RUN_COMMAND)
            .map(|(_, c)| c)
            .collect()
    }
}

/// An output as `GET_OUTPUTS` lists it.
fn listed(h: &Head) -> Value {
    let (w, h_) = h.logical();
    json!({"name": h.name, "make": "Unknown", "model": "Unknown", "serial": "Unknown",
           "active": !h.disabled, "scale": h.scale, "focused": h.focused,
           "rect": {"x": h.x, "y": h.y, "width": w, "height": h_},
           "current_mode": {"width": h.width, "height": h.height,
                            "refresh": (h.refresh * 1000.0).round() as i64}})
}

/// One command of the pretend Sway; whether it says it took it.
fn run(
    command: &str,
    outputs: &mut Vec<Head>,
    created: &Mutex<u32>,
    applies: bool,
    nested: bool,
) -> bool {
    if command == "create_output" {
        let mut n = created.lock().unwrap();
        *n += 1;
        outputs.push(if nested {
            Head {
                refresh: 0.0,
                ..head(&format!("WL-{n}"))
            }
        } else {
            head(&format!("HEADLESS-{n}"))
        });
        return true;
    }
    let words: Vec<&str> = command.split_whitespace().collect();
    let ["output", name, rest @ ..] = words.as_slice() else {
        return false;
    };
    let name = name.trim_matches('"');
    let Some(i) = outputs.iter().position(|h| h.name == name) else {
        return false;
    };
    if rest == ["unplug"] {
        outputs.remove(i);
        return true;
    }
    if !applies {
        return true;
    }
    let o = &mut outputs[i];
    let mut it = rest.iter();
    while let Some(word) = it.next() {
        match *word {
            "mode" => {
                let mode = it.next().unwrap();
                if o.refresh == 0.0 && mode.contains('@') {
                    return false;
                }
                let mode = mode.split('@').next().unwrap();
                let (w, h) = mode.split_once('x').unwrap();
                (o.width, o.height) = (w.parse().unwrap(), h.parse().unwrap());
            }
            "position" => {
                o.x = it.next().unwrap().parse().unwrap();
                o.y = it.next().unwrap().parse().unwrap();
            }
            "scale" => o.scale = it.next().unwrap().parse().unwrap(),
            _ => return false,
        }
    }
    true
}

fn spec(number: u32) -> VirtualSpec {
    VirtualSpec {
        id: crate::screen::ScreenId::saved(number),
        number,
        w: 2560,
        h: 1440,
        scale: 125,
        refresh: 60,
    }
}

fn temp_file(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("prostir-sway-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir.join("sway-outputs")
}

/// A monitor: the new output found, kept as ours (in the file at once), set to its
/// mode and scale out of the way; removed, it is unplugged and forgotten.
#[test]
fn a_monitor_is_made_set_and_removed() {
    let sway = MiniSway::start("make", vec![head("eDP-1"), head("HEADLESS-1")]);
    let file = temp_file("make");
    let state = Arc::new(sway.state(&file));
    let name = state.create(&spec(2)).unwrap();
    assert_eq!(name, "HEADLESS-11");
    assert!(state.ours(&name) && !state.ours("HEADLESS-1"));
    assert_eq!(owned::read(&file, &state.run), [name.as_str()]);
    let made = sway.outputs.lock().unwrap()[2].clone();
    assert_eq!((made.width, made.height, made.scale), (2560, 1440, 1.25));
    assert_eq!((made.x, made.y), (120_000, 0));
    assert_eq!(
        sway.commands()[1],
        r#"output "HEADLESS-11" mode 2560x1440@60Hz position 120000 0 scale 1.25"#
    );
    // Another program's headless output is virtual, and not ours.
    assert!(state.is_virtual("HEADLESS-1") && state.is_virtual(&name));
    assert!(!state.is_virtual("eDP-1"));
    // Dropping the output removes it.
    drop(WlrOutput::new(name.clone(), Some(state.clone()), None));
    assert_eq!(sway.names(), ["eDP-1", "HEADLESS-1"]);
    assert!(!state.ours(&name));
    assert!(!file.exists(), "nothing of ours left");
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

/// In a nested Sway the new output is a window of the outer compositor, with no rate
/// of its own: its mode is set without one, which it takes.
#[test]
fn a_nested_output_gets_a_mode_with_no_rate() {
    let sway = MiniSway::start("nested", vec![head("WL-1")]);
    sway.nested.store(true, Ordering::Relaxed);
    let file = temp_file("nested");
    let state = sway.state(&file);
    let name = state.create(&spec(1)).unwrap();
    assert_eq!(name, "WL-11");
    assert_eq!(
        sway.commands()[1],
        r#"output "WL-11" mode 2560x1440 position 110000 0 scale 1.25"#
    );
    state.remove(&name);
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

/// Sway answers `success` and does not apply: no monitor, and the output it made goes.
#[test]
fn a_mode_sway_did_not_take_is_an_error() {
    let sway = MiniSway::start("ignores", vec![head("eDP-1")]);
    sway.applies.store(false, Ordering::Relaxed);
    let file = temp_file("ignores");
    let state = sway.state(&file);
    let e = state.create(&spec(1)).unwrap_err();
    assert!(format!("{e:#}").contains("did not take"), "{e:#}");
    assert_eq!(sway.names(), ["eDP-1"]);
    assert!(!file.exists());
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

/// A Sway that does not answer: no monitor, at once.
#[test]
fn no_monitor_from_a_silent_sway() {
    let silent = FakeSway::start("silent-make", |_, _| None);
    let file = temp_file("silent");
    let state = State::new(silent.client(), file);
    assert!(state.create(&spec(1)).is_err());
    assert!(state.place(&[("eDP-1".into(), 0, 0)], &[]).is_err());
    assert!(state.heads().is_empty());
}

/// The layout in one request; read back until Sway shows it; the displays of the PC
/// go back where they stood when it goes.
#[test]
fn the_layout_is_sent_at_once_and_read_back() {
    let sway = MiniSway::start("place", vec![head("eDP-1")]);
    let file = temp_file("place");
    let state = sway.state(&file);
    let ours = state.create(&spec(1)).unwrap();
    let positions = [("eDP-1".to_owned(), 2048, 0), (ours.clone(), 0, 0)];
    state.place(&positions, &[(ours.clone(), 2.0)]).unwrap();
    let last = sway.commands().pop().unwrap();
    assert_eq!(
        last,
        format!(
            r#"output "eDP-1" position 2048 0; output "{ours}" mode 2560x1440@60Hz position 0 0 scale 2"#
        )
    );
    // Nothing to change: nothing sent.
    let sent = sway.commands().len();
    state.place(&positions, &[]).unwrap();
    assert_eq!(sway.commands().len(), sent);
    // A Sway that stops applying: the layout is an error.
    sway.applies.store(false, Ordering::Relaxed);
    let e = state
        .place(&[("eDP-1".to_owned(), 0, 1080)], &[])
        .unwrap_err();
    assert_eq!(e.to_string(), "Sway did not take the layout");
    sway.applies.store(true, Ordering::Relaxed);
    // Going: the display goes back to 0,0.
    state.kept.restore_real_outputs(&state);
    assert_eq!(
        sway.commands().last().unwrap(),
        r#"output "eDP-1" position 0 0"#
    );
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

/// After a reload Sway has dropped the settings: ours are sent again whole.
#[test]
fn a_reload_puts_our_settings_back() {
    let sway = MiniSway::start("reload", vec![head("eDP-1")]);
    let file = temp_file("reload");
    let state = sway.state(&file);
    let ours = state.create(&spec(1)).unwrap();
    state.place(&[(ours.clone(), -2048, 0)], &[]).unwrap();
    {
        // What a reload does to an output made at run time.
        let mut outputs = sway.outputs.lock().unwrap();
        let o = outputs.iter_mut().find(|h| h.name == ours).unwrap();
        (o.x, o.y, o.scale) = (1920, 0, 1.0);
    }
    state.kept.reapply(&state, "Sway");
    let o = sway.outputs.lock().unwrap()[1].clone();
    assert_eq!((o.x, o.y, o.scale), (-2048, 0, 1.25));
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

/// At the start: the outputs the file names for this very Sway go, other programs'
/// stay; a file of another Sway removes nothing and goes.
#[test]
fn a_crashed_runs_outputs_go_and_nobody_elses() {
    let sway = MiniSway::start(
        "leftovers",
        vec![head("eDP-1"), head("HEADLESS-1"), head("HEADLESS-3")],
    );
    let file = temp_file("leftovers");
    let run = sway.state(&file).run;
    assert!(run.started.is_some(), "the pretend Sway is this process");
    owned::write(&file, &run, &["HEADLESS-3".into(), "HEADLESS-7".into()]);
    sway.state(&file).remove_leftovers();
    assert_eq!(sway.names(), ["eDP-1", "HEADLESS-1"]);
    assert!(!file.exists());
    let elsewhere = owned::Run {
        socket: "/run/other-sway.sock".into(),
        started: run.started,
    };
    owned::write(&file, &elsewhere, &["HEADLESS-1".into()]);
    sway.state(&file).remove_leftovers();
    assert_eq!(sway.names(), ["eDP-1", "HEADLESS-1"]);
    assert!(!file.exists());
    // The same socket, but a process that started at another time: another Sway.
    let reused = owned::Run {
        started: run.started.map(|t| t + 1),
        ..run
    };
    owned::write(&file, &reused, &["HEADLESS-1".into()]);
    sway.state(&file).remove_leftovers();
    assert_eq!(sway.names(), ["eDP-1", "HEADLESS-1"]);
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

/// Sway not answering: an output whose removal is not known to have happened stays
/// Prostir's (in the file, for the next start), and the clean-up changes nothing.
#[test]
fn what_is_not_known_removed_stays_ours() {
    let silent = FakeSway::start("silent-remove", |_, _| None);
    let file = temp_file("silent-remove");
    let state = State::new(silent.client(), file.clone());
    state.own("HEADLESS-5");
    state.remove("HEADLESS-5");
    assert!(state.ours("HEADLESS-5"));
    assert_eq!(owned::read(&file, &state.run), ["HEADLESS-5"]);
    state.remove_leftovers();
    assert_eq!(owned::read(&file, &state.run), ["HEADLESS-5"]);
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}
