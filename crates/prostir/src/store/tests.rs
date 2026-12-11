use super::*;
use peers::tests::{HEADSETS_0_2_0, full_peers};
use prostir_proto::state::perms;

fn spec(s: &str) -> MonitorSpec {
    s.parse().unwrap()
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("prostir-store-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Every monitors.txt 0.1 ever wrote moves over: sizes, scales, rows, where each was
/// seen, the primary one, and the choices.
#[test]
fn every_old_monitors_txt_moves_over() {
    // Before rows were saved: one row.
    let (_, set) = migrate("2560x1440\n1920x1080@1.5\n");
    assert_eq!(set.specs.len(), 2);
    assert_eq!(set.specs[&ScreenId::saved(1)].scale, 1.5);
    assert_eq!(set.rows.len(), 1);
    // Before vertical positions (0.1.0).
    let (s, set) = migrate("row\n2560x1440 at -1300 *\n1920x1080\nmirror off\nbitrate 30\n");
    assert_eq!(set.primary, Some(ScreenId::saved(0)));
    assert_eq!(
        set.rows,
        vec![vec![
            Entry {
                id: ScreenId::saved(0),
                center: Some(-1300),
                middle: None
            },
            Entry::new(ScreenId::saved(1)),
        ]]
    );
    assert!(!s.mirror && s.bitrate == 30);
    // 0.1.1 and 0.1.2: rows, middles, `next`, every choice.
    let (s, set) = migrate(
        "row\n2560x1440 at -1300 200\nrow\n1440x2560 at next -40 *\nmirror on\naudio off\n\
         mic off\nbitrate 40\nsharp on\ncodec h264\nsoftware on\n",
    );
    assert_eq!(set.rows.len(), 2);
    assert_eq!(set.rows[1][0].center, None);
    assert_eq!(set.rows[1][0].middle, Some(-40));
    assert_eq!(set.primary, Some(ScreenId::saved(1)));
    assert_eq!(
        s,
        Settings {
            bitrate: 40,
            bitrate_chosen: true,
            sharp: Some(true),
            codec: Codec::H264,
            software: true,
            audio: false,
            mirror: true,
            count: Counting::Unasked,
            autostart: None,
            window: prostir_api::WindowLook::default(),
        }
    );
}

/// The settings window's look is kept, and only when it is not the default; a
/// value that does not read stays as an unknown line.
#[test]
fn the_window_look_is_kept() {
    let (s, kept) = parse_settings("bitrate 30\n");
    assert!(!settings_text(&s, &kept).contains("window-"));
    let (s, kept) =
        parse_settings("window-theme dark\nwindow-palette graphite\nwindow-language uk\n");
    assert_eq!(
        s.window,
        prostir_api::WindowLook {
            theme: prostir_api::ThemeMode::Dark,
            palette: "graphite".into(),
            language: Some("uk".into()),
        }
    );
    let text = settings_text(&s, &kept);
    assert!(
        text.contains("window-theme dark\nwindow-palette graphite\nwindow-language uk\n"),
        "{text}"
    );
    assert_eq!(parse_settings(&text).0, s);
    let (s, kept) = parse_settings("window-theme purple\nwindow-palette a b\n");
    assert_eq!(s.window, prostir_api::WindowLook::default());
    assert_eq!(kept.unknown.len(), 2);
}

/// Clearer text is not chosen by default (on where it fits in a frame's time), and a
/// `sharp off` line is no choice before version 3, where it was the default written
/// for everyone: from version 3 on, on or off is a choice, written as such, and no
/// line is none.
#[test]
fn clearer_text_by_default() {
    assert_eq!(Settings::default().sharp, None);
    assert!(Settings::default().clear_text());
    for (text, sharp) in [
        ("bitrate 30\n", None),
        ("version 2\nsharp off\n", None),
        ("version 2\nsharp on\n", Some(true)),
        // 0.1's monitors.txt, which has no version.
        ("sharp off\n", None),
        ("version 3\nsharp off\n", Some(false)),
        ("version 3\nsharp on\n", Some(true)),
        ("version 3\n", None),
        // A newer version's choice too.
        ("version 4\nsharp off\n", Some(false)),
    ] {
        let (s, kept) = parse_settings(text);
        assert_eq!(s.sharp, sharp, "{text}");
        // Written as it holds, and read back so.
        let again = settings_text(&s, &kept);
        assert!(again.starts_with(&format!("version {}\n", kept.version.max(4))));
        assert_eq!(again.contains("sharp"), sharp.is_some(), "{again}");
        assert_eq!(parse_settings(&again).0.sharp, sharp, "{again}");
    }
    assert_eq!(migrate("2560x1440\nsharp off\n").0.sharp, None);
    // Chosen only when what shows changes: a headset that sends what it shows keeps
    // it by size.
    let mut s = Settings::default();
    s.choose_clear_text(true);
    assert_eq!(s.sharp, None);
    s.choose_clear_text(false);
    assert_eq!(s.sharp, Some(false));
    s.choose_clear_text(true);
    assert_eq!(s.sharp, Some(true));
}

/// The quality is a choice only once chosen: before version 3 `bitrate 30` was the
/// default written for everyone, another quality was chosen; from version 3 on a
/// `bitrate` line is a choice, written only then. Chosen here, from the command line,
/// or by a headset that changes it (not one that sends what it shows).
#[test]
fn the_quality_is_chosen_only_once_chosen() {
    assert!(!Settings::default().bitrate_chosen);
    for (text, bitrate, chosen) in [
        ("", 30, false),
        ("version 2\nbitrate 30\n", 30, false),
        ("version 2\nbitrate 50\n", 50, true),
        ("bitrate 30\n", 30, false),
        // Builds of version 3 wrote it for everyone too.
        ("version 3\nbitrate 30\n", 30, false),
        ("version 3\nbitrate 50\n", 50, true),
        ("version 4\nbitrate 30\n", 30, true),
        ("version 4\n", 30, false),
    ] {
        let (s, kept) = parse_settings(text);
        assert_eq!((s.bitrate, s.bitrate_chosen), (bitrate, chosen), "{text}");
        let again = settings_text(&s, &kept);
        assert_eq!(again.contains("bitrate"), chosen, "{again}");
        let (back, _) = parse_settings(&again);
        assert_eq!((back.bitrate, back.bitrate_chosen), (bitrate, chosen));
    }
    let mut store = Store::open(None, Run::default()).unwrap();
    assert!(!store.wanted().bitrate_chosen);
    store.set_encoding(30, true, Codec::H265, false);
    assert!(!store.wanted().bitrate_chosen, "what it showed");
    store.set_encoding(50, true, Codec::H265, false);
    assert!(store.wanted().bitrate_chosen);
    let mut store = Store::open(None, Run::default()).unwrap();
    store.set_bitrate(30);
    assert!(store.wanted().bitrate_chosen);
    let store = Store::open(
        None,
        Run {
            bitrate: Some(30),
            ..Run::default()
        },
    )
    .unwrap();
    assert!(store.wanted().bitrate_chosen, "for this run");
    assert!(!store.settings.bitrate_chosen);
}

/// The choice to start with the session is kept once made, and written only then:
/// none before the first start.
#[test]
fn the_autostart_choice_is_kept() {
    let (s, kept) = parse_settings("bitrate 30\n");
    assert_eq!(s.autostart, None);
    assert!(!settings_text(&s, &kept).contains("autostart"));
    for (line, on) in [("autostart off\n", false), ("autostart on\n", true)] {
        let (s, kept) = parse_settings(line);
        assert_eq!(s.autostart, Some(on));
        let text = settings_text(&s, &kept);
        assert!(text.contains(line), "{text}");
        assert_eq!(parse_settings(&text).0.autostart, Some(on));
    }
}

/// The answer about counting is one of three and written as it is; nothing read is
/// taken for a yes. `on` and `off` (earlier builds of 0.2, which counted until turned
/// off): off stays no, on is no answer.
#[test]
fn the_counting_answer_is_kept() {
    let (s, kept) = parse_settings("bitrate 30\n");
    assert_eq!(s.count, Counting::Unasked);
    assert!(settings_text(&s, &kept).contains("count unasked\n"));
    for (line, count) in [
        ("count yes", Counting::Yes),
        ("count no", Counting::No),
        ("count unasked", Counting::Unasked),
    ] {
        let (s, kept) = parse_settings(line);
        assert_eq!(s.count, count, "{line}");
        let text = settings_text(&s, &kept);
        assert!(text.contains(&format!("{line}\n")), "{text}");
        assert_eq!(parse_settings(&text).0.count, count);
    }
    for (line, count, written) in [
        ("count off", Counting::No, "count no\n"),
        ("count on", Counting::Unasked, "count unasked\n"),
    ] {
        let (s, kept) = parse_settings(line);
        assert_eq!(s.count, count, "{line}");
        assert!(settings_text(&s, &kept).contains(written));
    }
    // A value that does not read is kept as it was and counts as no answer.
    let (s, kept) = parse_settings("count maybe\n");
    assert_eq!(s.count, Counting::Unasked);
    assert_eq!(kept.unknown, ["count maybe"]);
}

/// 0.1 kept the counter's switch in `count`, written only when the person used it:
/// an off stays no, also where 0.1 kept no monitors; an on, like no file at all, is
/// no answer, so the question is asked once after the update. Once `settings.txt`
/// has the answer, 0.1's notice goes, and its switch unless it is off (a downgrade
/// to 0.1 reads that).
#[test]
fn the_counting_answer_of_0_1() {
    for monitors in [true, false] {
        for (file, count) in [
            (None, Counting::Unasked),
            (Some("on\n"), Counting::Unasked),
            (Some("off\n"), Counting::No),
        ] {
            let dir = temp_dir("count-0.1");
            if monitors {
                std::fs::write(dir.join("monitors.txt"), "row\n2560x1440\n").unwrap();
            }
            std::fs::write(dir.join("count-notice"), "2026-11-18\n").unwrap();
            if let Some(text) = file {
                std::fs::write(dir.join("count"), text).unwrap();
            }
            let store = Store::open(Some(dir.clone()), Run::default()).unwrap();
            assert_eq!(store.wanted().count, count, "{file:?} {monitors}");
            store.close();
            let text = std::fs::read_to_string(dir.join("settings.txt")).unwrap_or_default();
            let store = Store::open(Some(dir.clone()), Run::default()).unwrap();
            assert_eq!(store.wanted().count, count, "{text}");
            store.close();
            if !text.is_empty() {
                assert!(!dir.join("count-notice").exists());
                assert_eq!(dir.join("count").exists(), count == Counting::No);
            }
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

/// The six monitors of 2026-11-19, as 0.1.2 saved them.
#[test]
fn the_six_monitors_move_over() {
    let (s, set) = migrate(
        "row\n3440x1440 at -2872 -72\nrow\n2560x1440 at -1280 1368\n1440x2560 at 720 1280 *\n\
         3440x1440 at -2264 6768\n2560x1440 at -2000 5328\nrow\n3440x1440 at -1800 2808\n\
         mirror on\naudio on\nmic on\nbitrate 30\nsharp on\ncodec h265\nsoftware off\n",
    );
    assert_eq!(set.specs.len(), 6);
    let lens: Vec<usize> = set.rows.iter().map(Vec::len).collect();
    assert_eq!(lens, [1, 4, 1]);
    assert_eq!(set.primary, Some(ScreenId::saved(2)));
    assert!(s.sharp == Some(true) && s.mirror);
    // Read back from the new file as it was moved over.
    let text = screens_text(&set, &Kept::default(), FIRST_ID);
    assert_eq!(parse_screens(&text).0, set);
}

#[test]
fn files_round_trip_and_keep_unknown_lines() {
    let settings = Settings {
        bitrate: 50,
        bitrate_chosen: true,
        codec: Codec::H264,
        count: Counting::No,
        ..Settings::default()
    };
    let kept = Kept {
        version: 4,
        unknown: vec!["theme dark".into()],
        ..Kept::default()
    };
    let text = settings_text(&settings, &kept);
    assert_eq!(parse_settings(&text), (settings, kept.clone()));

    let mut set = SavedScreens::of(&[spec("2560x1440"), spec("1440x2560@1.25")]);
    set.rows[0][1].center = Some(720);
    set.rows[0][1].middle = Some(-40);
    let laptop = ScreenId::saved(100);
    let hdmi = ScreenId::saved(117);
    set.physical.insert(
        laptop,
        Physical {
            key: PhysicalKey {
                edid: Some("BOE 0x0a1c 0".into()),
                connector: "eDP-1".into(),
            },
            builtin: true,
            shown: true,
            seen: 1_795_000_000,
        },
    );
    set.physical.insert(
        hdmi,
        Physical {
            key: PhysicalKey {
                edid: None,
                connector: "HDMI-A-1".into(),
            },
            builtin: false,
            shown: false,
            seen: 0,
        },
    );
    set.rows.push(vec![Entry {
        id: laptop,
        center: None,
        middle: Some(2200),
    }]);
    set.primary = Some(ScreenId::saved(1));
    set.auto.insert(ScreenId::saved(1));
    let text = screens_text(&set, &kept, 133);
    assert!(text.contains("next 133\n"), "{text}");
    assert!(text.contains("screen 1 1440x2560@1.25 at 720 -40 auto primary\n"));
    assert!(text.contains("screen 0 2560x1440\n"), "not in Auto: {text}");
    assert!(text.contains(
        "physical 100 edid \"BOE 0x0a1c 0\" connector eDP-1 builtin shown seen 1795000000\n"
    ));
    assert!(text.contains("physical 117 connector HDMI-A-1\n"));
    assert!(text.contains("place 100 at next 2200\n"));
    assert_eq!(parse_screens(&text), (set, kept, Some(133)));
    // The laptop screen of version 1 is number 100.
    let (old, _, next) = parse_screens("row\nscreen 0 2560x1440\nmirror at 10 20\n");
    assert_eq!(old.rows[0][1].id, laptop);
    assert_eq!(old.rows[0][1].middle, Some(20));
    assert_eq!(next, None);
}

/// Numbers never come back: the next block is on disk before its first number is
/// given out, so after a crash the counter goes on after it (a gap, never a number
/// twice). It starts above every number earlier versions gave out.
#[test]
fn numbers_never_come_back() {
    let dir = temp_dir("counter");
    std::fs::write(
        dir.join("screens.txt"),
        "row\nscreen 0 2560x1440\nscreen 5 1920x1080\n",
    )
    .unwrap();
    let mut store = Store::open(Some(dir.clone()), Run::default()).unwrap();
    let first = store.new_id();
    assert_eq!(
        first,
        ScreenId::saved(FIRST_ID),
        "above 0..5, 10..12 and 100"
    );
    let on_disk = std::fs::read_to_string(dir.join("screens.txt")).unwrap();
    assert!(
        on_disk.contains(&format!("next {}\n", FIRST_ID + ID_BLOCK)),
        "{on_disk}"
    );
    let given: Vec<ScreenId> = (0..20).map(|_| store.new_id()).collect();
    // Crashed: nothing more written.
    drop(store);
    let mut again = Store::open(Some(dir.clone()), Run::default()).unwrap();
    let after = again.new_id();
    assert!(
        given.iter().all(|g| *g < after),
        "{after:?} after {given:?}"
    );
    assert_eq!(
        after,
        ScreenId::saved(FIRST_ID + 2 * ID_BLOCK),
        "the gap of a block"
    );
    again.close();
    // Saved numbers above the counter push it up.
    std::fs::write(
        dir.join("screens.txt"),
        "next 150\nrow\nscreen 400 2560x1440\n",
    )
    .unwrap();
    let mut high = Store::open(Some(dir.clone()), Run::default()).unwrap();
    assert_eq!(high.new_id(), ScreenId::saved(401));
    high.close();
    let _ = std::fs::remove_dir_all(dir);
}

/// A quality out of the range the PC offers, written into `settings.txt` by hand or
/// given as `--bitrate`, holds at the nearest end of it: as kbit/s it would not fit.
#[test]
fn the_quality_stays_in_its_range() {
    for (line, mbps) in [
        ("bitrate 4294967\n", 100),
        ("bitrate 101\n", 100),
        ("bitrate 0\n", 5),
        ("bitrate 4\n", 5),
        ("bitrate 50\n", 50),
    ] {
        assert_eq!(parse_settings(line).0.bitrate, mbps, "{line}");
    }
    let store = Store::open(
        None,
        Run {
            bitrate: Some(u32::MAX),
            ..Run::default()
        },
    )
    .unwrap();
    assert_eq!(store.wanted().bitrate, 100);
    let store = Store::open(
        None,
        Run {
            bitrate: Some(1),
            ..Run::default()
        },
    )
    .unwrap();
    assert_eq!(store.wanted().bitrate, 5);
}

/// Bad lines are skipped and kept; a monitor listed twice counts once.
#[test]
fn bad_lines_are_skipped() {
    let (set, kept, _) =
        parse_screens("row\nscreen 0 2560x1440\nscreen 0 1920x1080\nscreen x 1x1\nscreen 1 9x9\n");
    assert_eq!(set.specs.len(), 1);
    assert_eq!(kept.unknown.len(), 3);
}

#[test]
fn the_command_line_holds_for_this_run_only() {
    let saved = SavedScreens::of(&[spec("2560x1440"), spec("2560x1440")]);
    assert_eq!(startup_set(&saved, &[]), None, "the saved set");
    let set = startup_set(&saved, &[spec("1920x1080")]).unwrap();
    assert_eq!(set.specs.len(), 1);
    assert_eq!(
        startup_set(&SavedScreens::default(), &[]),
        Some(SavedScreens::first())
    );

    let dir = temp_dir("run");
    let run = Run {
        bitrate: Some(8),
        codec: Some(Codec::H264),
        software: Some(true),
        screens: Some(set.clone()),
    };
    let mut store = Store::open(Some(dir.clone()), run).unwrap();
    store.set_screens(saved.clone(), true);
    store.close();
    // A first start: the defaults and the chosen set are saved, not the options.
    let mut store = Store::open(Some(dir.clone()), Run::default()).unwrap();
    assert_eq!(store.settings, Settings::default());
    assert_eq!(store.screens(), &saved);
    // Changed while running: it holds over the command line, and is saved.
    store.run.bitrate = Some(8);
    store.set_bitrate(15);
    assert_eq!(store.wanted().bitrate, 15);
    // A layout change to a set from the command line stays in this run.
    store.run.screens = Some(set.clone());
    let mut moved = set;
    moved.rows[0][0].center = Some(100);
    store.set_screens(moved, false);
    store.close();
    let store = Store::open(Some(dir.clone()), Run::default()).unwrap();
    assert_eq!(store.settings.bitrate, 15);
    assert_eq!(store.screens(), &saved);
    store.close();
    let _ = std::fs::remove_dir_all(dir);
}

/// A first start writes no empty set, so the next start does not take it for a
/// broken file.
#[test]
fn a_first_start_leaves_nothing_broken() {
    let dir = temp_dir("first");
    let mut store = Store::open(Some(dir.clone()), Run::default()).unwrap();
    store.start_with(&[]);
    assert_eq!(store.screens(), &SavedScreens::first());
    store.change(|s| s.audio = false);
    store.close();
    assert!(!dir.join("screens.txt").exists());
    let mut store = Store::open(Some(dir.clone()), Run::default()).unwrap();
    assert!(!store.settings.audio);
    // Arranged in the headset: kept.
    store.start_with(&[]);
    let mut moved = SavedScreens::first();
    moved.rows[0][0].middle = Some(10);
    store.set_screens(moved.clone(), false);
    store.close();
    let store = Store::open(Some(dir.clone()), Run::default()).unwrap();
    assert_eq!(store.screens(), &moved);
    assert!(!dir.join("screens.txt.bad").exists());
    store.close();
    let _ = std::fs::remove_dir_all(dir);
}

/// The codec the person chose stays chosen, whatever the graphics card made.
#[test]
fn the_wanted_codec_stays() {
    let dir = temp_dir("codec");
    let mut store = Store::open(Some(dir.clone()), Run::default()).unwrap();
    store.set_encoding(30, false, Codec::H265, false);
    store.close();
    let store = Store::open(Some(dir.clone()), Run::default()).unwrap();
    assert_eq!(store.settings.codec, Codec::H265);
    store.close();
    let _ = std::fs::remove_dir_all(dir);
}

/// 0.1's files move over once, and stay for a downgrade; a cut-short write is
/// removed; a file with nothing readable is kept aside.
#[test]
fn moving_over_and_broken_files() {
    let dir = temp_dir("migrate");
    let old = "row\n2560x1440 at -1300 200\n1920x1080 *\nmirror off\n";
    std::fs::write(dir.join("monitors.txt"), old).unwrap();
    std::fs::write(dir.join("count"), "off\n").unwrap();
    std::fs::write(dir.join("screens.txt.tmp"), "half a fi").unwrap();
    std::fs::write(dir.join("settings.txt.tmp.4321.7"), "half a fi").unwrap();
    let store = Store::open(Some(dir.clone()), Run::default()).unwrap();
    assert!(!store.settings.mirror);
    assert_eq!(store.settings.count, Counting::No);
    assert_eq!(store.screens().specs.len(), 2);
    assert!(!dir.join("screens.txt.tmp").exists());
    assert!(!dir.join("settings.txt.tmp.4321.7").exists());
    store.close();
    assert_eq!(
        std::fs::read_to_string(dir.join("monitors.txt")).unwrap(),
        old
    );
    assert!(dir.join("settings.txt").exists() && dir.join("screens.txt").exists());
    // The new files win from now on.
    std::fs::write(dir.join("monitors.txt"), "3840x2160\n").unwrap();
    let store = Store::open(Some(dir.clone()), Run::default()).unwrap();
    assert_eq!(store.screens().specs.len(), 2);
    store.close();
    // Nothing readable: the default, and the file kept aside.
    std::fs::write(dir.join("screens.txt"), "garbage\n").unwrap();
    let store = Store::open(Some(dir.clone()), Run::default()).unwrap();
    assert!(store.screens().specs.is_empty());
    assert!(dir.join("screens.txt.bad").exists());
    store.close();
    let _ = std::fs::remove_dir_all(dir);
}

// The files of version 0.2.0, frozen in `tests/samples/0.2.0/`: what its code writes
// from a full state, every kind of line and values that are not the usual ones. A
// version that reads them reads them whole, whatever it has grown to (the file's own
// `version` line says which version wrote it: see `Kept`).

const SETTINGS_0_2_0: &str = include_str!("../../tests/samples/0.2.0/settings.txt");
const SCREENS_0_2_0: &str = include_str!("../../tests/samples/0.2.0/screens.txt");

/// The settings `settings.txt` of 0.2.0 was written from: none of them the usual one,
/// the longest word a `window-language` line holds.
fn full_settings() -> Settings {
    Settings {
        bitrate: 60,
        bitrate_chosen: true,
        sharp: Some(false),
        codec: Codec::Av1,
        software: true,
        audio: false,
        mirror: false,
        count: Counting::Yes,
        autostart: Some(false),
        window: prostir_api::WindowLook {
            theme: prostir_api::ThemeMode::Dark,
            palette: "graphite".into(),
            language: Some("pt-BR-u-ca-gregory-x-private-use".into()),
        },
    }
}

/// The counter `screens.txt` of 0.2.0 was written with.
const SCREENS_NEXT: u32 = 133;

/// The screens `screens.txt` of 0.2.0 was written from: monitors with a scale, in Auto
/// and not, where each was seen (both ways, one way, not at all), the primary one,
/// displays of the PC (with and without an EDID, shown and not, placed and not).
fn full_screens() -> SavedScreens {
    let at = |n: u32, center: Option<i32>, middle: Option<i32>| Entry {
        id: ScreenId::saved(n),
        center,
        middle,
    };
    let physical = |edid: Option<&str>, connector: &str, builtin, shown, seen| Physical {
        key: PhysicalKey {
            edid: edid.map(str::to_owned),
            connector: connector.into(),
        },
        builtin,
        shown,
        seen,
    };
    SavedScreens {
        specs: BTreeMap::from([
            (ScreenId::saved(0), spec("2560x1440")),
            (ScreenId::saved(1), spec("1440x2560@1.25")),
            (ScreenId::saved(2), spec("1920x1080@1.5")),
        ]),
        physical: BTreeMap::from([
            (
                ScreenId::saved(100),
                physical(Some("BOE 0x0a1c 0"), "eDP-1", true, true, 1_795_000_000),
            ),
            (
                ScreenId::saved(117),
                physical(None, "HDMI-A-1", false, false, 0),
            ),
            (
                ScreenId::saved(118),
                physical(Some("DEL 0xa0b9 4C5H2"), "DP-2", false, true, 1_794_000_000),
            ),
        ]),
        rows: vec![
            vec![at(0, Some(-1300), Some(200)), at(1, Some(720), Some(-40))],
            vec![at(2, None, Some(-40)), at(100, Some(40), None)],
            vec![at(118, None, None)],
        ],
        primary: Some(ScreenId::saved(1)),
        auto: [ScreenId::saved(1), ScreenId::saved(2)].into(),
    }
}

/// The version line the files of 0.2.0 start with, as `parse_*` reads it: nothing
/// else in them is unknown, nothing mistyped.
fn kept_of_0_2_0() -> Kept {
    Kept {
        version: 4,
        ..Kept::default()
    }
}

/// Each sample is read whole: into the values written here, no line unknown, none
/// mistyped, the counter there. Whatever version this one has grown to (`VERSION`),
/// this holds: it is what "a new version reads the old one" says of 0.2.0's files.
#[test]
fn the_samples_of_0_2_0_are_read_whole() {
    let (s, kept) = parse_settings(SETTINGS_0_2_0);
    assert_eq!(s, full_settings());
    assert_eq!(kept, kept_of_0_2_0());
    let (set, kept, next) = parse_screens(SCREENS_0_2_0);
    assert_eq!(set, full_screens());
    assert_eq!(kept, kept_of_0_2_0());
    assert_eq!(next, Some(SCREENS_NEXT));
    // Every kind of line is in them: the longest word of a window language, a monitor
    // with and without a place, a display of the PC with and without its EDID (and
    // the headsets', see `peers`).
    assert_eq!(s.window.language.as_deref().map(str::len), Some(32));
    assert!(set.physical.values().any(|p| p.key.edid.is_none()));
    assert!(set.rows.iter().flatten().any(|e| e.center.is_none()));
}

/// What 0.2.0 wrote is what this version writes from the same state, byte for byte
/// (so the files in the folder are the ones its code writes from a full state). Only
/// while the version is 4: a later one reads these files and writes them as its own.
#[test]
fn the_samples_are_what_0_2_0_writes() {
    if VERSION != 4 {
        return;
    }
    let kept = kept_of_0_2_0();
    assert_eq!(settings_text(&full_settings(), &kept), SETTINGS_0_2_0);
    assert_eq!(
        screens_text(&full_screens(), &kept, SCREENS_NEXT),
        SCREENS_0_2_0
    );
    // Read and written again, nothing changes.
    let (s, kept) = parse_settings(SETTINGS_0_2_0);
    assert_eq!(settings_text(&s, &kept), SETTINGS_0_2_0);
    let (set, kept, next) = parse_screens(SCREENS_0_2_0);
    assert_eq!(screens_text(&set, &kept, next.unwrap()), SCREENS_0_2_0);
}

/// A newer version's files are written back with everything they hold: its version
/// number (never lowered) and the lines this version does not know, once, whatever
/// else changes.
#[test]
fn a_newer_versions_files_lose_nothing() {
    let settings = SETTINGS_0_2_0.replacen("version 4\n", "version 5\nlens 2\n", 1);
    let screens = SCREENS_0_2_0.replacen("version 4\n", "version 5\nlens 2\nbend 3 1.2\n", 1);
    let (s, kept) = parse_settings(&settings);
    assert_eq!((s.clone(), kept.version), (full_settings(), 5));
    assert_eq!(kept.unknown, ["lens 2"]);
    assert_eq!(settings_text(&s, &kept), settings);
    let (set, kept, next) = parse_screens(&screens);
    assert_eq!(set, full_screens());
    assert_eq!(kept.unknown, ["lens 2", "bend 3 1.2"]);
    assert_eq!(screens_text(&set, &kept, next.unwrap()), screens);
    // Through the store: a change is written, and they are still there.
    let dir = temp_dir("newer-0.2.0");
    std::fs::write(dir.join("settings.txt"), &settings).unwrap();
    std::fs::write(dir.join("screens.txt"), &screens).unwrap();
    let mut store = Store::open(Some(dir.clone()), Run::default()).unwrap();
    store.change(|s| s.audio = true);
    store.close();
    let text = std::fs::read_to_string(dir.join("settings.txt")).unwrap();
    assert_eq!(text, settings.replacen("audio off\n", "audio on\n", 1));
    assert_eq!(
        std::fs::read_to_string(dir.join("screens.txt")).unwrap(),
        screens,
        "not changed, not written"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// The store opens the samples of 0.2.0 whole, writes nothing while nothing changes,
/// and a change is written with everything else as it was.
#[test]
fn the_store_keeps_the_samples_of_0_2_0() {
    let dir = temp_dir("samples-0.2.0");
    std::fs::write(dir.join("settings.txt"), SETTINGS_0_2_0).unwrap();
    std::fs::write(dir.join("screens.txt"), SCREENS_0_2_0).unwrap();
    let store = Store::open(Some(dir.clone()), Run::default()).unwrap();
    assert_eq!(store.wanted(), full_settings());
    assert_eq!(store.screens(), &full_screens());
    store.close();
    let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap();
    assert_eq!(read("settings.txt"), SETTINGS_0_2_0);
    assert_eq!(read("screens.txt"), SCREENS_0_2_0);
    // A setting changed, a monitor moved.
    let mut store = Store::open(Some(dir.clone()), Run::default()).unwrap();
    store.change(|s| s.bitrate = 40);
    let mut moved = full_screens();
    moved.rows[0][0].center = Some(-1200);
    store.set_screens(moved, true);
    store.close();
    assert_eq!(
        read("settings.txt"),
        SETTINGS_0_2_0.replacen("bitrate 60\n", "bitrate 40\n", 1)
    );
    assert_eq!(
        read("screens.txt"),
        SCREENS_0_2_0.replacen("at -1300 200", "at -1200 200", 1)
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// A directory with the files of 0.2.0: settings, screens, headsets and find secret.
fn with_samples(name: &str) -> PathBuf {
    let dir = temp_dir(name);
    std::fs::write(dir.join("settings.txt"), SETTINGS_0_2_0).unwrap();
    std::fs::write(dir.join("screens.txt"), SCREENS_0_2_0).unwrap();
    std::fs::write(dir.join("headsets.txt"), HEADSETS_0_2_0).unwrap();
    std::fs::write(dir.join("find_secret"), format!("{}\n", "f5".repeat(32))).unwrap();
    dir
}

fn read(dir: &Path, name: &str) -> String {
    std::fs::read_to_string(dir.join(name)).unwrap_or_default()
}

/// The store opens the sample of `headsets.txt` whole and writes nothing while nothing
/// changes; a change is written with everything else as it was.
#[test]
fn the_store_keeps_the_headsets_of_0_2_0() {
    let dir = with_samples("headsets-0.2.0");
    let store = Store::open(Some(dir.clone()), Run::default()).unwrap();
    assert_eq!(store.peers(), &full_peers());
    assert_eq!(store.find_secret(), [0xf5; 32]);
    store.close();
    assert_eq!(read(&dir, "headsets.txt"), HEADSETS_0_2_0);
    assert_eq!(read(&dir, "settings.txt"), SETTINGS_0_2_0);
    let mut store = Store::open(Some(dir.clone()), Run::default()).unwrap();
    assert_eq!(store.set_input(&[0x5c; 32], true), Some(true));
    store.close();
    let guest = format!("access {} guest mic\n", "5c".repeat(32));
    let input = format!("access {} guest input mic\n", "5c".repeat(32));
    assert_eq!(
        read(&dir, "headsets.txt"),
        HEADSETS_0_2_0.replacen(&guest, &input, 1)
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// The files of an earlier build (the trusted headsets in `paired_headsets`, their
/// rights in `settings.txt`, when each was seen in a `headsets.txt` of its own, the
/// find secrets owed in `find_secret_owed`) become the files of 0.2.0, byte for byte:
/// `headsets.txt` first, then `settings.txt` without its `access` lines, then the old
/// files go. What is about a headset not trusted is left out. The sockets' watcher
/// reads them the same before and after.
#[test]
fn an_earlier_builds_headsets_move_into_one_file() {
    let dir = temp_dir("headsets-earlier");
    let key = |b: &str| b.repeat(32);
    let access = format!(
        "access {} main input mic clipboard changes private\naccess {} guest mic\n\
         access {} main input clipboard\naccess {} main input\n",
        key("0a"),
        key("5c"),
        key("f1"),
        key("99"),
    );
    std::fs::write(
        dir.join("settings.txt"),
        format!("{SETTINGS_0_2_0}{access}"),
    )
    .unwrap();
    std::fs::write(dir.join("screens.txt"), SCREENS_0_2_0).unwrap();
    let paired = format!(
        "{} Шолом Олени\n{} guest headset\n{} \n{} headset\n",
        key("0a"),
        key("5c"),
        key("f1"),
        key("7e"),
    );
    std::fs::write(dir.join("paired_headsets"), paired).unwrap();
    let seen = format!(
        "seen {} 1795000000 0.2.0\nseen {} 1794000000\nseen {} 5\n",
        key("0a"),
        key("5c"),
        key("99"),
    );
    std::fs::write(dir.join("headsets.txt"), seen).unwrap();
    let owed = format!(
        "{} {} 3\n{} {} 2\n{} {} 4\n",
        key("5c"),
        key("1d"),
        key("f1"),
        key("2e"),
        key("99"),
        key("33"),
    );
    std::fs::write(dir.join("find_secret_owed"), owed).unwrap();
    std::fs::write(dir.join("find_secret"), format!("{}\n", key("f5"))).unwrap();
    let before = peers::read_trust(&dir).unwrap();
    assert!(before.trusts(&[0x7e; 32]) && !before.trusts(&[0x99; 32]));
    assert_eq!(before.secrets().stale(), [[0x1d; 32], [0x2e; 32]]);
    let store = Store::open(Some(dir.clone()), Run::default()).unwrap();
    assert_eq!(
        store.peers().iter().collect::<Vec<_>>(),
        full_peers().iter().collect::<Vec<_>>()
    );
    assert_eq!(store.wanted(), full_settings());
    store.close();
    assert_eq!(read(&dir, "headsets.txt"), HEADSETS_0_2_0);
    assert_eq!(read(&dir, "settings.txt"), SETTINGS_0_2_0);
    assert_eq!(read(&dir, "screens.txt"), SCREENS_0_2_0, "not changed");
    assert!(!dir.join("paired_headsets").exists());
    assert!(!dir.join("find_secret_owed").exists());
    assert_eq!(peers::read_trust(&dir).unwrap(), before);
    // Lines an earlier build wrote again into `settings.txt` (after a downgrade, say):
    // taken for a headset without rights here, left out for the rest.
    let again = format!(
        "{SETTINGS_0_2_0}access {} guest\naccess {} guest\n",
        key("0a"),
        key("7e")
    );
    std::fs::write(dir.join("settings.txt"), again).unwrap();
    let store = Store::open(Some(dir.clone()), Run::default()).unwrap();
    assert!(store.access_of(&[0x0a; 32]).is_main(), "its own line holds");
    assert!(!store.access_of(&[0x7e; 32]).is_main(), "it had none");
    store.close();
    assert_eq!(read(&dir, "settings.txt"), SETTINGS_0_2_0);
    let _ = std::fs::remove_dir_all(dir);
}

/// Forgetting a headset is one write of `headsets.txt`, and the new find secret is
/// written after it: when that second write fails, the headset is forgotten whole
/// (not trusted, no rights, no time, no secret, the old secret still owed to the
/// others), never trusted without rights or with them. When the first write fails,
/// the second is not made: the secret does not change before the headset is
/// forgotten on disk.
#[test]
fn a_forgotten_headset_is_forgotten_whole_or_not_at_all() {
    let guest = [0x5c; 32];
    // The second write fails: `find_secret` is a directory with something in it.
    let dir = with_samples("forget-second-fails");
    let mut store = Store::open(Some(dir.clone()), Run::default()).unwrap();
    std::fs::remove_file(dir.join("find_secret")).unwrap();
    std::fs::create_dir_all(dir.join("find_secret/in")).unwrap();
    assert!(store.forget(&guest, |_| false).is_some());
    store.close();
    let text = read(&dir, "headsets.txt");
    assert!(!text.contains(&"5c".repeat(32)), "{text}");
    let on_disk = peers::load(&dir).unwrap().peers;
    assert!(!on_disk.contains(&guest));
    assert_eq!(on_disk.len(), 3);
    assert_eq!(on_disk.secrets([0; 32]).stale(), [[0xf5; 32], [0x2e; 32]]);
    std::fs::remove_dir_all(dir.join("find_secret")).unwrap();
    std::fs::write(dir.join("find_secret"), format!("{}\n", "f5".repeat(32))).unwrap();
    let store = Store::open(Some(dir.clone()), Run::default()).unwrap();
    assert!(!store.peers().contains(&guest));
    assert_eq!(
        store.access_of(&guest),
        peers::UNLISTED,
        "no rights of before"
    );
    assert_eq!(store.last_seen(&guest), None);
    store.close();
    let _ = std::fs::remove_dir_all(dir);

    // The first write fails (`headsets.txt` became a directory with something in it):
    // the find secret is not written either.
    let dir = with_samples("forget-first-fails");
    let mut store = Store::open(Some(dir.clone()), Run::default()).unwrap();
    std::fs::remove_file(dir.join("headsets.txt")).unwrap();
    std::fs::create_dir_all(dir.join("headsets.txt/in")).unwrap();
    assert!(store.forget(&guest, |_| false).is_some());
    store.close();
    assert_eq!(read(&dir, "find_secret"), format!("{}\n", "f5".repeat(32)));
    let _ = std::fs::remove_dir_all(dir);
}

/// Forgetting a headset writes nothing on the thread that forgets it (the control
/// loop's): the files change only once the writer thread runs.
#[test]
fn forgetting_writes_on_the_writers_thread_only() {
    let dir = with_samples("forget-off-the-loop");
    let mut store = Store::open(Some(dir.clone()), Run::default()).unwrap();
    let held = store.hold_writer();
    let secret = store.forget(&[0x5c; 32], |_| false).unwrap();
    store.forget_all();
    store.flush();
    assert_eq!(
        read(&dir, "headsets.txt"),
        HEADSETS_0_2_0,
        "not written yet"
    );
    assert_eq!(read(&dir, "find_secret"), format!("{}\n", "f5".repeat(32)));
    assert!(
        !store.trust().now().paired(),
        "trusted no more all the same"
    );
    drop(held);
    store.close();
    assert_eq!(read(&dir, "headsets.txt"), "version 4\n");
    assert_ne!(
        read(&dir, "find_secret"),
        format!("{}\n", prostir_proto::secure::to_hex(&secret))
    );
    assert_eq!(read(&dir, "find_secret").trim().len(), 64);
    let _ = std::fs::remove_dir_all(dir);
}

/// The find secret is made once and kept; a file that does not read is an error, not
/// a new secret; forgetting a headset makes a new one, and the one before stays valid
/// for the headsets that were off, across a restart, until each gets the new one.
#[test]
fn the_find_secret_is_kept_and_made_anew_on_forgetting() {
    let dir = temp_dir("find-secret");
    let (on, off, gone) = ([1; 32], [2; 32], [3; 32]);
    let mut store = Store::open(Some(dir.clone()), Run::default()).unwrap();
    let first = store.find_secret();
    assert_eq!(
        read(&dir, "find_secret").trim(),
        prostir_proto::secure::to_hex(&first)
    );
    for key in [on, off, gone] {
        store.pair(key, "");
    }
    assert_eq!(
        store.peers().name(&on),
        Some("headset"),
        "a name all the same"
    );
    store.close();
    let mut store = Store::open(Some(dir.clone()), Run::default()).unwrap();
    assert_eq!(store.find_secret(), first, "kept");
    // `on` is in a session.
    let second = store.forget(&gone, |k| *k == on).unwrap();
    assert_ne!(second, first);
    assert_eq!(store.forget(&gone, |_| false), None, "forgotten already");
    let view = store.trust().now();
    assert_eq!(view.secrets().current, second);
    assert_eq!(view.secrets().stale(), [first], "still valid for `off`");
    store.close();
    let mut store = Store::open(Some(dir.clone()), Run::default()).unwrap();
    assert_eq!(store.find_secret(), second);
    assert_eq!(store.trust().now().secrets().stale(), [first]);
    store.gave_find_secret(&off);
    assert!(store.trust().now().secrets().stale().is_empty());
    store.close();
    std::fs::write(dir.join("find_secret"), "not hex\n").unwrap();
    assert!(
        Store::open(Some(dir.clone()), Run::default()).is_err(),
        "not replaced"
    );
    assert_eq!(read(&dir, "find_secret"), "not hex\n");
    let _ = std::fs::remove_dir_all(dir);
}

/// A file of paired headsets that is there but cannot be read stops the start: read
/// as none, the PC would answer everyone and lose every headset's rights.
#[test]
fn unreadable_headsets_stop_the_start() {
    let dir = temp_dir("headsets-unreadable");
    std::fs::create_dir_all(dir.join("headsets.txt/in")).unwrap();
    assert!(Store::open(Some(dir.clone()), Run::default()).is_err());
    assert!(peers::read_trust(&dir).is_err());
    let _ = std::fs::remove_dir_all(dir);
}

/// Allowed at the PC, the input right is in `headsets.txt` for the next start; a
/// headset whose line is mistyped keeps it as it was (and no rights), and one not
/// paired gets nothing.
#[test]
fn the_input_right_is_saved() {
    let dir = temp_dir("input-right");
    let typo = format!("access {} main inptu", "ee".repeat(32));
    let text = format!(
        "version 4\npaired {} a\npaired {} b\n{typo}\n",
        "ab".repeat(32),
        "ee".repeat(32)
    );
    std::fs::write(dir.join("headsets.txt"), text).unwrap();
    let mut store = Store::open(Some(dir.clone()), Run::default()).unwrap();
    assert_eq!(store.set_input(&[0xee; 32], true), None);
    assert_eq!(store.set_input(&[0x99; 32], true), None);
    assert_eq!(store.set_input(&[0xab; 32], true), Some(true));
    assert_eq!(store.set_input(&[0xab; 32], true), Some(false));
    store.close();
    let again = Store::open(Some(dir.clone()), Run::default()).unwrap();
    assert!(again.access_of(&[0xab; 32]).may(perms::INPUT));
    assert_eq!(again.access_of(&[0xee; 32]).perms, 0);
    assert!(read(&dir, "headsets.txt").contains(&format!("{typo}\n")));
    again.close();
    let _ = std::fs::remove_dir_all(dir);
}

/// When each paired headset was last seen, with its app, is kept between runs; a
/// forgotten headset's goes with it, and one not paired is not kept.
#[test]
fn when_each_headset_was_seen_is_kept() {
    let dir = temp_dir("seen");
    let (a, b) = ([0xa1; 32], [0xb2; 32]);
    let mut store = Store::open(Some(dir.clone()), Run::default()).unwrap();
    store.pair(a, "a");
    store.pair(b, "b");
    assert_eq!(store.last_seen(&a), None);
    store.headset_seen(&a, 100, Some("0.2.0-dev+p6"));
    store.headset_seen(&b, 200, None);
    store.headset_seen(&a, 300, None);
    store.headset_seen(&[0xc3; 32], 400, None);
    store.close();
    let mut store = Store::open(Some(dir.clone()), Run::default()).unwrap();
    let seen = |at, app: &str| Seen {
        at,
        app: app.into(),
    };
    assert_eq!(store.last_seen(&a), Some(&seen(300, "0.2.0-dev+p6")));
    assert_eq!(store.last_seen(&b), Some(&seen(200, "")));
    assert_eq!(store.last_seen(&[0xc3; 32]), None);
    store.forget(&b, |_| false);
    assert_eq!(store.last_seen(&b), None);
    store.close();
    let text = read(&dir, "headsets.txt");
    assert!(
        text.contains(&format!("seen {} 300 0.2.0-dev+p6\n", "a1".repeat(32))),
        "{text}"
    );
    assert!(!text.contains(&"b2".repeat(32)), "{text}");
    let _ = std::fs::remove_dir_all(dir);
}

/// Forgetting is said done only once `headsets.txt` is on disk: not when it cannot be
/// written (the headset would be trusted again at the next start), and so once it can.
#[test]
fn forgetting_is_said_done_only_once_on_disk() {
    let dir = with_samples("forget-said-done");
    let mut store = Store::open(Some(dir.clone()), Run::default()).unwrap();
    std::fs::remove_file(dir.join("headsets.txt")).unwrap();
    std::fs::create_dir_all(dir.join("headsets.txt/in")).unwrap();
    assert!(store.forget(&[0x5c; 32], |_| false).is_some());
    assert!(!store.headsets_saved(), "not on disk");
    assert!(
        !store.trust().now().trusts(&[0x5c; 32]),
        "forgotten all the same"
    );
    std::fs::remove_dir_all(dir.join("headsets.txt")).unwrap();
    assert!(store.headsets_saved(), "written once it could be");
    assert!(!read(&dir, "headsets.txt").contains(&"5c".repeat(32)));
    store.close();
    let _ = std::fs::remove_dir_all(dir);
}

/// A `headsets.txt` that cannot be written holds back only what must come after it
/// (the new find secret): the settings and the screens are saved all the same.
#[test]
fn a_broken_headsets_txt_holds_back_only_what_waits_for_it() {
    let dir = with_samples("headsets-broken");
    let mut store = Store::open(Some(dir.clone()), Run::default()).unwrap();
    std::fs::remove_file(dir.join("headsets.txt")).unwrap();
    std::fs::create_dir_all(dir.join("headsets.txt/in")).unwrap();
    assert!(store.forget(&[0x5c; 32], |_| false).is_some());
    store.change(|s| s.bitrate = 40);
    let mut moved = full_screens();
    moved.rows[0][0].center = Some(-1200);
    store.set_screens(moved, true);
    store.close();
    assert_eq!(
        read(&dir, "settings.txt"),
        SETTINGS_0_2_0.replacen("bitrate 60\n", "bitrate 40\n", 1)
    );
    assert_eq!(
        read(&dir, "screens.txt"),
        SCREENS_0_2_0.replacen("at -1300 200", "at -1200 200", 1)
    );
    assert_eq!(read(&dir, "find_secret"), format!("{}\n", "f5".repeat(32)));
    let _ = std::fs::remove_dir_all(dir);
}

/// A crash right after the first start of this version wrote `headsets.txt` (before
/// `settings.txt` lost its `access` lines and the old files went): the next start
/// loses nothing, takes no line twice, and finishes the move.
#[test]
fn a_move_cut_short_after_headsets_txt_is_finished() {
    let dir = with_samples("move-cut-short");
    let key = |b: &str| b.repeat(32);
    let access = format!(
        "access {} main input mic clipboard changes private\naccess {} guest mic\n\
         access {} main input clipboard\n",
        key("0a"),
        key("5c"),
        key("f1"),
    );
    std::fs::write(
        dir.join("settings.txt"),
        format!("{SETTINGS_0_2_0}{access}"),
    )
    .unwrap();
    std::fs::write(dir.join("paired_headsets"), format!("{} gone\n", key("99"))).unwrap();
    std::fs::write(dir.join("find_secret_owed"), "").unwrap();
    let store = Store::open(Some(dir.clone()), Run::default()).unwrap();
    assert_eq!(store.peers(), &full_peers());
    assert!(
        !store.peers().contains(&[0x99; 32]),
        "the old file is not read again"
    );
    store.close();
    assert_eq!(read(&dir, "headsets.txt"), HEADSETS_0_2_0);
    assert_eq!(read(&dir, "settings.txt"), SETTINGS_0_2_0);
    assert!(!dir.join("paired_headsets").exists(), "0.1 would trust it");
    assert!(!dir.join("find_secret_owed").exists());
    let _ = std::fs::remove_dir_all(dir);
}

/// A block of screen numbers that did not reach the disk is not taken as reserved:
/// the next number reserves it again.
#[test]
fn an_unsaved_block_of_numbers_is_reserved_again() {
    let dir = temp_dir("ids-unsaved");
    let mut store = Store::open(Some(dir.clone()), Run::default()).unwrap();
    std::fs::create_dir_all(dir.join("screens.txt/in")).unwrap();
    let first = store.new_id();
    std::fs::remove_dir_all(dir.join("screens.txt")).unwrap();
    let second = store.new_id();
    let (_, _, counter) = parse_screens(&read(&dir, "screens.txt"));
    assert!(
        counter.is_some_and(|n| n > second.number() && n > first.number()),
        "{counter:?}"
    );
    store.close();
    let _ = std::fs::remove_dir_all(dir);
}

/// A write that failed is tried again on its own, with nothing else changing: a
/// forgotten headset reaches the disk once it can, without the person forgetting it
/// again (it is not paired any more to be named).
#[test]
fn a_failed_write_is_tried_again_on_its_own() {
    let dir = with_samples("retried");
    let mut store = Store::open(Some(dir.clone()), Run::default()).unwrap();
    std::fs::remove_file(dir.join("headsets.txt")).unwrap();
    std::fs::create_dir_all(dir.join("headsets.txt/in")).unwrap();
    assert!(store.forget(&[0x5c; 32], |_| false).is_some());
    assert!(!store.headsets_saved());
    std::fs::remove_dir_all(dir.join("headsets.txt")).unwrap();
    let until = Instant::now() + Duration::from_secs(10);
    while !dir.join("headsets.txt").is_file() {
        assert!(Instant::now() < until, "not tried again");
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(!read(&dir, "headsets.txt").contains(&"5c".repeat(32)));
    store.close();
    let _ = std::fs::remove_dir_all(dir);
}

/// The tests' wait for the writer outlasts the 2 s that quitting waits: a write held
/// for 2.2 s (a busy disk; on Windows CI one flush can take over a second) is still
/// said saved, and what the test reads is what the writer wrote. The program itself
/// still gives up after 2 s.
#[test]
fn tests_wait_past_the_quit_wait() {
    let dir = with_samples("slow-disk");
    let mut store = Store::open(Some(dir.clone()), Run::default()).unwrap();
    let held = store.hold_writer();
    let slow = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(2200));
        drop(held);
    });
    assert!(store.forget(&[0x5c; 32], |_| false).is_some());
    assert!(store.headsets_saved(), "on disk once written");
    assert!(!read(&dir, "headsets.txt").contains(&"5c".repeat(32)));
    slow.join().unwrap();
    store.close();
    let _ = std::fs::remove_dir_all(dir);
}

/// Waits that tell the quit wait for a change that takes trust away apart from the
/// plain one: the plain one short, the longer one as long as the tests wait anywhere.
fn short_plain_wait() -> Waits {
    Waits {
        change: Duration::from_millis(100),
        security: CLOSE_WAIT,
    }
}

/// Holds the writer for `for_ms`, as a slow disk would: the thread that lets it go.
fn hold_for(store: &Store, for_ms: u64) -> std::thread::JoinHandle<()> {
    let held = store.hold_writer();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(for_ms));
        drop(held);
    })
}

/// Waits until the writer has put `name` on disk with `text` in it, so that the test's
/// directory is not removed under it.
fn wait_for(dir: &Path, name: &str, text: &str) {
    let until = Instant::now() + CLOSE_WAIT;
    while !read(dir, name).contains(text) {
        assert!(Instant::now() < until, "{name} never got {text:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A forget still being written at quit is waited for past the plain quit wait (a
/// slow disk), and lands: the next start does not trust the headset again.
#[test]
fn a_forget_pending_at_quit_lands_within_the_longer_wait() {
    let dir = with_samples("forget-at-quit");
    let mut store = Store::open(Some(dir.clone()), Run::default()).unwrap();
    store.waits = short_plain_wait();
    let slow = hold_for(&store, 600);
    assert!(store.forget(&[0x5c; 32], |_| false).is_some());
    assert!(store.close(), "on disk within the longer wait");
    assert!(!read(&dir, "headsets.txt").contains(&"5c".repeat(32)));
    slow.join().unwrap();
    let _ = std::fs::remove_dir_all(dir);
}

/// Only a change that takes trust away holds quitting up past the plain wait: other
/// changes still being written are given up on after it.
#[test]
fn other_changes_are_not_waited_for_longer() {
    let dir = with_samples("plain-at-quit");
    let mut store = Store::open(Some(dir.clone()), Run::default()).unwrap();
    store.waits = Waits {
        change: Duration::from_millis(100),
        security: Duration::from_secs(60),
    };
    let slow = hold_for(&store, 3000);
    store.change(|s| s.bitrate = 40);
    assert_eq!(
        store.set_input(&[0x5c; 32], true),
        Some(true),
        "given, not taken"
    );
    let started = Instant::now();
    assert!(store.close(), "nothing taken away to lose");
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "{:?}",
        started.elapsed()
    );
    slow.join().unwrap();
    wait_for(&dir, "settings.txt", "bitrate 40\n");
    let _ = std::fs::remove_dir_all(dir);
}

/// A forget that does not reach the disk within the longer wait is reported at quit,
/// and quitting does not wait for it beyond that.
#[test]
fn a_forget_that_never_lands_is_reported() {
    let dir = with_samples("forget-lost");
    let mut store = Store::open(Some(dir.clone()), Run::default()).unwrap();
    store.waits = Waits {
        change: Duration::from_millis(100),
        security: Duration::from_millis(300),
    };
    let held = store.hold_writer();
    assert!(store.forget(&[0x5c; 32], |_| false).is_some());
    let started = Instant::now();
    assert!(!store.close(), "said not saved");
    assert!(started.elapsed() < CLOSE_WAIT, "{:?}", started.elapsed());
    assert!(
        read(&dir, "headsets.txt").contains(&"5c".repeat(32)),
        "not yet"
    );
    drop(held);
    let paired = format!("paired {}", "5c".repeat(32));
    let until = Instant::now() + CLOSE_WAIT;
    while read(&dir, "headsets.txt").contains(&paired) {
        assert!(Instant::now() < until, "the writer never finished");
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// A forget whose `headsets.txt` cannot be written is reported at quit too.
#[test]
fn a_forget_that_cannot_be_written_is_reported_at_quit() {
    let dir = with_samples("forget-unwritable");
    let mut store = Store::open(Some(dir.clone()), Run::default()).unwrap();
    std::fs::remove_file(dir.join("headsets.txt")).unwrap();
    std::fs::create_dir_all(dir.join("headsets.txt/in")).unwrap();
    store.forget_all();
    assert!(!store.close(), "said not saved");
    let _ = std::fs::remove_dir_all(dir);
}

/// A forget said not saved, then on disk with a later write, is not reported at quit.
#[test]
fn a_forget_saved_later_is_not_reported() {
    let dir = with_samples("forget-saved-later");
    let mut store = Store::open(Some(dir.clone()), Run::default()).unwrap();
    std::fs::remove_file(dir.join("headsets.txt")).unwrap();
    std::fs::create_dir_all(dir.join("headsets.txt/in")).unwrap();
    assert!(store.forget(&[0x5c; 32], |_| false).is_some());
    assert!(!store.headsets_saved());
    std::fs::remove_dir_all(dir.join("headsets.txt")).unwrap();
    assert!(store.headsets_saved());
    store.waits = Waits {
        change: Duration::from_millis(100),
        security: Duration::from_millis(100),
    };
    let held = store.hold_writer();
    assert!(store.close(), "nothing taken away waits");
    drop(held);
    let _ = std::fs::remove_dir_all(dir);
}

/// Turning a headset's mouse and keyboard off takes trust away like forgetting it:
/// still being written at quit, it is waited for and lands.
#[test]
fn input_off_waits_for_its_write() {
    let dir = with_samples("input-off-at-quit");
    let mut store = Store::open(Some(dir.clone()), Run::default()).unwrap();
    store.waits = short_plain_wait();
    let slow = hold_for(&store, 600);
    assert_eq!(store.set_input(&[0x0a; 32], false), Some(true));
    assert!(store.close(), "on disk within the longer wait");
    let again = Store::open(Some(dir.clone()), Run::default()).unwrap();
    assert!(!again.access_of(&[0x0a; 32]).may(perms::INPUT));
    again.close();
    slow.join().unwrap();
    let _ = std::fs::remove_dir_all(dir);
}

/// Forgetting every headset is said saved (`prostir ctl forget --all`) only once
/// `headsets.txt` is on disk, as the last wait for it found, and so once it can be
/// written.
#[test]
fn forgetting_all_is_said_saved_only_once_on_disk() {
    let dir = with_samples("forget-all-said-saved");
    let mut store = Store::open(Some(dir.clone()), Run::default()).unwrap();
    assert!(store.trust_saved(), "nothing taken away yet");
    std::fs::remove_file(dir.join("headsets.txt")).unwrap();
    std::fs::create_dir_all(dir.join("headsets.txt/in")).unwrap();
    store.forget_all();
    assert!(!store.headsets_saved());
    assert!(!store.trust_saved(), "not on disk");
    std::fs::remove_dir_all(dir.join("headsets.txt")).unwrap();
    assert!(store.headsets_saved());
    assert!(store.trust_saved(), "on disk once written");
    store.close();
    let _ = std::fs::remove_dir_all(dir);
}

/// A quit signal's time caps the longer wait: a forget still held back is reported by
/// then, so the notice and the log line come before the program is ended.
#[test]
fn the_longer_wait_ends_by_a_quit_signals_time() {
    let dir = with_samples("forget-signal");
    let mut store = Store::open(Some(dir.clone()), Run::default()).unwrap();
    store.waits = short_plain_wait();
    let held = store.hold_writer();
    assert!(store.forget(&[0x5c; 32], |_| false).is_some());
    let started = Instant::now();
    let by = started + Duration::from_millis(300);
    assert!(!store.closing().wait(Some(by)), "said not saved");
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );
    drop(held);
    let paired = format!("paired {}", "5c".repeat(32));
    let until = Instant::now() + CLOSE_WAIT;
    while read(&dir, "headsets.txt").contains(&paired) {
        assert!(Instant::now() < until, "the writer never finished");
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// The find secret made anew on forgetting is part of the forget: not on disk, a
/// forgotten headset could still find the PC, so forgetting is not said saved.
#[test]
fn a_find_secret_not_written_holds_the_forget_unsaved() {
    let dir = with_samples("find-secret-unwritable");
    let mut store = Store::open(Some(dir.clone()), Run::default()).unwrap();
    std::fs::remove_file(dir.join("find_secret")).unwrap();
    std::fs::create_dir_all(dir.join("find_secret/in")).unwrap();
    assert!(store.forget(&[0x5c; 32], |_| false).is_some());
    assert!(!store.headsets_saved());
    assert!(!store.trust_saved());
    std::fs::remove_dir_all(dir.join("find_secret")).unwrap();
    assert!(store.headsets_saved());
    assert!(store.trust_saved());
    store.close();
    let _ = std::fs::remove_dir_all(dir);
}

/// The mouse and keyboard turned on again undo turning them off: not on disk, that is
/// not reported at quit. A headset paired again is: lost with its forget, a restart
/// would bring back its old rights, which the new pairing did not give.
#[test]
fn only_input_on_again_undoes_a_change() {
    let dir = with_samples("undone");
    let mut store = Store::open(Some(dir.clone()), Run::default()).unwrap();
    std::fs::remove_file(dir.join("headsets.txt")).unwrap();
    std::fs::create_dir_all(dir.join("headsets.txt/in")).unwrap();
    assert_eq!(store.set_input(&[0x0a; 32], false), Some(true));
    assert_eq!(store.set_input(&[0x0a; 32], true), Some(true));
    assert!(store.trust_saved(), "on as before");
    assert!(store.forget(&[0x5c; 32], |_| false).is_some());
    store.pair([0x5c; 32], "guest headset");
    assert!(!store.trust_saved(), "paired again, the forget still waits");
    assert!(!store.close());
    let _ = std::fs::remove_dir_all(dir);
}

/// Turning the mouse and keyboard off again while the first time is not on disk
/// keeps it marked: quitting still waits for it and says it may be lost.
#[test]
fn input_off_asked_again_stays_unsaved() {
    let dir = with_samples("input-off-twice");
    let mut store = Store::open(Some(dir.clone()), Run::default()).unwrap();
    std::fs::remove_file(dir.join("headsets.txt")).unwrap();
    std::fs::create_dir_all(dir.join("headsets.txt/in")).unwrap();
    assert_eq!(store.set_input(&[0x0a; 32], false), Some(true));
    assert!(!store.headsets_saved());
    assert_eq!(store.set_input(&[0x0a; 32], false), Some(false));
    assert!(!store.trust_saved(), "still not on disk");
    assert!(!store.close(), "said not saved at quit");
    let _ = std::fs::remove_dir_all(dir);
}
