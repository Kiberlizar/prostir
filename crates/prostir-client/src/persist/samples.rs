//! The files of version 0.2.0, frozen: what its code wrote from a full state (every
//! kind of line, values that are not the usual ones), kept in
//! `tests/samples/0.2.0/`. A new format always reads the old one: whatever
//! the format of a file grows to, these files are read, whole, into the values the tests
//! below spell out, and a file is never written over what a newer version holds (see
//! `persist`).
//!
//! The numbers of a turn are those a read leaves as they are (a turn is made a unit
//! one on reading), so that what is written is the sample byte for byte.

use std::collections::HashMap;

use glam::{Quat, Vec3};
use prostir_proto::state::{DisplayId, Mode};

use super::{File, LoadError};
use crate::ids::{DisplayKey, PcId};
use crate::lang::{Lang, Language};
use crate::layout::{self, Desk, Placement};
use crate::profiles::{self, Profile, ProfileFrame, Slots};
use crate::settings::{Background, Curve, DateStyle, Drag, HandMode, Preset, Settings, Sky};

const LAYOUT: &str = include_str!("../../tests/samples/0.2.0/layout.txt");
const PROFILES: &str = include_str!("../../tests/samples/0.2.0/profiles.txt");
const KEYBOARD: &str = include_str!("../../tests/samples/0.2.0/keyboard.txt");
const SETTINGS: &str = include_str!("../../tests/samples/0.2.0/settings.txt");

/// A line of a newer version's, as the plan has it: a word this version does not know.
const BEND: &str = "bend 0123456789abcdef:3 1.2";

fn pc() -> PcId {
    PcId::parse("0123456789abcdef").unwrap()
}

fn key(n: u32) -> DisplayKey {
    DisplayKey::new(pc(), DisplayId(n))
}

fn place(position: [f32; 3], turn: [f32; 4], width: f32) -> Placement {
    Placement {
        position: Vec3::from_array(position),
        rotation: Quat::from_array(turn),
        width,
    }
}

/// The desk `layout.txt` was written from.
fn desk() -> Desk {
    let places = [
        (
            key(1),
            place([-1.1, 1.6, -0.9], [0.0, 0.28, 0.0, 0.96], 0.77),
        ),
        (key(2), place([0.0, 1.2, -1.2], [0.0, 0.0, 0.0, 1.0], 0.6)),
        (
            key(3),
            place([-0.6, 1.6, -1.2], [0.0, -0.28, 0.0, 0.96], 0.77),
        ),
    ];
    let sizes = HashMap::from([
        (key(1), (2560, 1440)),
        (key(2), (1920, 1080)),
        (key(3), (2560, 1440)),
    ]);
    let mut desk = Desk::default();
    assert!(desk.keep(
        places,
        &sizes,
        ((Vec3::new(0.0, 1.6, 0.0), 0.25), 1.3, 0.0),
        false
    ));
    assert!(desk.pick_cinema(Some(key(3))));
    assert!(desk.keep_rows(pc(), &[vec![key(3), key(1)], vec![key(2)]]));
    desk
}

/// The profiles `profiles.txt` was written from.
fn profiles() -> Slots {
    let monitors = vec![
        Mode::new(2560, 1440),
        Mode {
            scale: 150,
            ..Mode::new(2560, 1440)
        },
        Mode::new(1440, 2560),
    ];
    let work = Profile {
        name: Some("Робота".into()),
        monitors,
        auto: vec![0, 2],
        primary: 1,
        shown: vec![key(100)],
        shown_places: vec![(
            key(100),
            place([0.0, -0.8, -1.0], [0.0, 0.0, 0.0, 1.0], 0.6),
        )],
        places: vec![
            place([-1.1, 0.0, -0.9], [0.0, 0.28, 0.0, 0.96], 0.77),
            place([0.0, 0.0, -1.2], [0.0, 0.0, 0.0, 1.0], 0.77),
            place([1.0, 0.0, -0.95], [0.0, -0.28, 0.0, 0.96], 0.43),
        ],
        frame: Some(ProfileFrame {
            tilt: 0.0,
            radius: 1.3,
        }),
        rows: vec![vec![0, 1, 2]],
        extra: Vec::new(),
        tails: std::collections::BTreeMap::new(),
    };
    let bare = Profile {
        name: None,
        monitors: vec![Mode::new(3840, 2160)],
        auto: Vec::new(),
        primary: 0,
        shown: Vec::new(),
        shown_places: Vec::new(),
        places: Vec::new(),
        frame: None,
        rows: Vec::new(),
        extra: Vec::new(),
        tails: std::collections::BTreeMap::new(),
    };
    vec![work, bare]
}

/// Where the keyboard window lay.
fn keyboard() -> Placement {
    place([0.0, 0.8, -0.4], [-0.6, 0.0, 0.0, 0.8], 0.42)
}

/// What `settings.txt` was written from: every setting, none of them the usual one.
fn settings() -> Settings {
    Settings {
        preset: Preset::Wall,
        curve: Curve::Gentle,
        background: Background::Sky(Sky::Aurora),
        hands: HandMode::Control,
        focus: true,
        cinema: true,
        intro_seen: true,
        keyboard_window: true,
        mic: false,
        last_tab: 2,
        follow: true,
        magnet: false,
        drag: Drag::Row,
        locked: true,
        sound_from_screen: true,
        clock_12h: true,
        date_style: DateStyle::Numbers,
        menu_button: false,
        brightness: 60,
        gaze_mouse: true,
        large_menu: true,
        left_handed: true,
        battery_saver: true,
        notifications: true,
        no_limits: true,
        rest_every: 20,
        language: Language::Fixed(Lang::new("uk").unwrap()),
        pc_language: Lang::new("ca-ES-valencia"),
    }
}

/// What a start and a write do to the text of `file`: read into the model, written
/// from it, and the lines this version does not know after them, as the saver
/// writes them. `Err` where the file is not read.
fn rewrite(file: File, text: &str) -> Result<String, LoadError> {
    let mut out = String::new();
    let mut kept = match file {
        File::Desk => {
            let (desk, skipped) = Desk::parse(text)?;
            desk.write_text(&mut out);
            skipped.kept
        }
        File::Profiles => {
            let (slots, skipped) = profiles::parse(text)?;
            profiles::write_text(&mut out, &slots);
            skipped.kept
        }
        File::Keyboard => {
            let (place, skipped) = layout::parse_keyboard(text)?;
            if let Some(place) = place {
                layout::write_keyboard(&mut out, &place);
            }
            skipped.kept
        }
        File::Settings => {
            let (settings, kept) = Settings::read(text);
            settings.write_text(&mut out);
            kept
        }
    };
    kept.apply(&mut out);
    Ok(out)
}

const SAMPLES: [(File, &str); 4] = [
    (File::Desk, LAYOUT),
    (File::Profiles, PROFILES),
    (File::Keyboard, KEYBOARD),
    (File::Settings, SETTINGS),
];

/// Each sample is read whole: into the values written here, with no line passed over
/// and none kept as not known. Whatever format this version has grown to, this holds:
/// it is what "a new format reads the old one" says of version 0.2.0's files.
#[test]
fn the_samples_of_0_2_0_are_read_whole() {
    let (read, skipped) = Desk::parse(LAYOUT).unwrap();
    assert!(skipped.is_empty() && skipped.kept.is_empty(), "{skipped:?}");
    let (want, got) = (desk(), read);
    let (want_saved, got_saved) = (want.arrangement(), got.arrangement());
    assert_eq!(got_saved.placements, want_saved.placements);
    assert_eq!(got_saved.sizes, want_saved.sizes);
    assert_eq!(got_saved.center, Some((Vec3::new(0.0, 1.6, 0.0), 0.25)));
    assert_eq!(got_saved.radius, Some(1.3));
    assert_eq!(got_saved.tilt, 0.0);
    assert_eq!(got.cinema(), Some(key(3)));
    assert_eq!(got.rows(pc()), [vec![key(3), key(1)], vec![key(2)]]);
    assert_eq!(got.rows(PcId([7; 8])), Vec::<Vec<DisplayKey>>::new());

    let (read, skipped) = profiles::parse(PROFILES).unwrap();
    assert!(skipped.is_empty() && skipped.kept.is_empty(), "{skipped:?}");
    assert_eq!(read, profiles());
    let work = &read[0];
    assert_eq!(work.name.as_deref(), Some("Робота"));
    assert_eq!((work.monitors.len(), work.primary), (3, 1));
    assert_eq!(work.monitors[1].scale, 150);
    assert_eq!((work.auto.as_slice(), work.rows.len()), (&[0, 2][..], 1));
    assert_eq!(read[1].monitors, [Mode::new(3840, 2160)]);

    let (read, skipped) = layout::parse_keyboard(KEYBOARD).unwrap();
    assert!(skipped.is_empty() && skipped.kept.is_empty(), "{skipped:?}");
    assert_eq!(read, Some(keyboard()));

    let (read, kept) = Settings::read(SETTINGS);
    assert!(kept.is_empty(), "{kept:?}");
    assert_eq!(read, settings());
}

/// The samples hold a line of every kind this version writes: what a full state
/// writes is what is in the files, key for key.
#[test]
fn the_samples_say_every_kind_of_line() {
    let first_words = |text: &str| -> Vec<String> {
        text.lines()
            .filter_map(|l| l.split(' ').next())
            .filter(|w| !w.is_empty() && !w.starts_with('['))
            .map(str::to_owned)
            .collect()
    };
    // Settings: every key `write_text` writes, each once.
    let mut written = String::new();
    Settings::default().write_text(&mut written);
    assert_eq!(first_words(SETTINGS), first_words(&written));
    // Layout: the file's own words, and a place of a display for each.
    let words = first_words(LAYOUT);
    for word in ["center", "radius", "tilt", "cinema", "rows"] {
        assert!(words.iter().any(|w| w == word), "{word}");
    }
    // Profiles: each kind of line a profile has.
    let words = first_words(PROFILES);
    for word in [
        "name",
        "monitors",
        "auto",
        "shown",
        "place",
        "shown-place",
        "frame",
        "rows",
    ] {
        assert!(words.iter().any(|w| w == word), "{word}");
    }
}

/// What 0.2.0 wrote, version 0.2.0 writes again byte for byte (and the files in the
/// folder are the ones its code writes from a full state). Only while this version's
/// format is 2: a newer one reads these files and writes them in its own format, which
/// the test above and the one below say.
#[test]
fn the_samples_are_what_0_2_0_writes() {
    if File::ALL
        .into_iter()
        .any(|f| f.formats().is_some_and(|f| f.now != 2))
    {
        return;
    }
    let mut text = String::new();
    desk().write_text(&mut text);
    assert_eq!(text, LAYOUT);
    text.clear();
    profiles::write_text(&mut text, &profiles());
    assert_eq!(text, PROFILES);
    text.clear();
    layout::write_keyboard(&mut text, &keyboard());
    assert_eq!(text, KEYBOARD);
    assert_eq!(settings().to_text(), SETTINGS);
    // And a start and a write change nothing in them.
    for (file, sample) in SAMPLES {
        assert_eq!(rewrite(file, sample).as_deref(), Ok(sample), "{file:?}");
    }
}

/// A file read is written in the newest format, whatever its own was.
#[test]
fn what_is_written_is_in_the_newest_format() {
    for (file, sample) in SAMPLES {
        let again = rewrite(file, sample).unwrap();
        if let Some(formats) = file.formats() {
            let first = format!("format {}", formats.now);
            assert_eq!(again.lines().next(), Some(first.as_str()), "{file:?}");
        }
    }
}

/// A line of a newer version's (`bend 0123456789abcdef:3 1.2`) comes out of a start
/// and a write once and in its place: at the end of `layout.txt` and `keyboard.txt`
/// and `settings.txt`, wherever it stood; after the others in the profile's own
/// section.
#[test]
fn a_line_of_a_newer_version_stays_once_and_in_its_place() {
    let after = |text: &str, line: &str, added: &str| {
        assert!(text.contains(line), "{line}");
        text.replacen(line, &format!("{line}{added}\n"), 1)
    };
    let at_the_end = |sample: &str| format!("{sample}{BEND}\n");
    // Layout: before the first line, in the middle, at the end.
    for read in [
        LAYOUT.replacen("format 2\n", &format!("format 2\n{BEND}\n"), 1),
        after(LAYOUT, "tilt 0\n", BEND),
        at_the_end(LAYOUT),
    ] {
        assert_eq!(
            rewrite(File::Desk, &read).unwrap(),
            at_the_end(LAYOUT),
            "{read}"
        );
    }
    // Keyboard.
    for read in [
        KEYBOARD.replacen("format 2\n", &format!("format 2\n{BEND}\n"), 1),
        at_the_end(KEYBOARD),
    ] {
        assert_eq!(
            rewrite(File::Keyboard, &read).unwrap(),
            at_the_end(KEYBOARD)
        );
    }
    // Settings.
    let settings = SETTINGS.replacen("mic off\n", &format!("mic off\n{BEND}\n"), 1);
    assert_eq!(
        rewrite(File::Settings, &settings).unwrap(),
        at_the_end(SETTINGS)
    );
    // Profiles: in the middle of a section, and at the end of each: after the
    // profile's own lines, and in its own section.
    let in_work = PROFILES.replacen("rows 0 1 2\n", &format!("rows 0 1 2\n{BEND}\n"), 1);
    for read in [
        PROFILES.replacen("auto 0 2\n", &format!("auto 0 2\n{BEND}\n"), 1),
        PROFILES.replacen("name Робота\n", &format!("name Робота\n{BEND}\n"), 1),
        in_work.clone(),
    ] {
        assert_eq!(rewrite(File::Profiles, &read).unwrap(), in_work, "{read}");
    }
    let in_bare = at_the_end(PROFILES);
    assert_eq!(rewrite(File::Profiles, &in_bare).unwrap(), in_bare);
    // The profile that has the line: read into it, and gone with it.
    let (mut slots, skipped) = profiles::parse(&in_work).unwrap();
    assert!(skipped.is_empty() && skipped.kept.is_empty());
    assert_eq!(slots[0].extra, [BEND]);
    assert!(slots[1].extra.is_empty());
    let text = |slots: &Slots| {
        let mut out = String::new();
        profiles::write_text(&mut out, slots);
        out
    };
    // Renamed: it stays, once.
    slots[0].name = Some("Нова".into());
    assert_eq!(text(&slots).matches(BEND).count(), 1);
    assert!(text(&slots).contains("name Нова\n"));
    // Moved in the list: it goes along.
    slots.reverse();
    let moved = text(&slots);
    assert_eq!(moved.matches(BEND).count(), 1);
    assert!(moved.find(BEND) > moved.find("[1]"));
    // Deleted: it goes.
    slots.remove(1);
    assert_eq!(text(&slots).matches(BEND).count(), 0);
}

/// A line this version knows by its first word, but cannot read, is not kept: it is
/// passed over, as before (and said in the log).
#[test]
fn a_known_word_with_a_bad_value_is_passed_over() {
    let read = LAYOUT.replacen("radius 1.3\n", "radius wide\n", 1);
    let (desk, skipped) = Desk::parse(&read).unwrap();
    assert_eq!((skipped.count, skipped.first), (1, Some(3)));
    assert!(skipped.kept.is_empty());
    assert_eq!(desk.arrangement().radius, None);
    assert_eq!(
        rewrite(File::Desk, &read).unwrap(),
        LAYOUT.replacen("radius 1.3\n", "", 1)
    );
    let read = PROFILES.replacen("frame 0 1.3\n", "frame up 1.3\n", 1);
    let (slots, skipped) = profiles::parse(&read).unwrap();
    assert_eq!((skipped.count, skipped.first), (1, Some(3)));
    assert_eq!(slots.len(), 1, "that profile is not read, the other is");
}

/// Whether two texts of a file are the same model: the same lines, word for word, the
/// numbers among them alike but for the last digit (a turn that is not a unit one is
/// made one on each read, and a number is not always the same after).
fn same_model(a: &str, b: &str) -> bool {
    let close = |x: &str, y: &str| match (x.parse::<f32>(), y.parse::<f32>()) {
        (Ok(x), Ok(y)) => (x - y).abs() <= 1e-5 * x.abs().max(y.abs()).max(1.0),
        _ => false,
    };
    let (mut a, mut b) = (a.lines(), b.lines());
    loop {
        match (a.next(), b.next()) {
            (None, None) => return true,
            (Some(x), Some(y)) => {
                let (mut x, mut y) = (x.split(' '), y.split(' '));
                loop {
                    match (x.next(), y.next()) {
                        (None, None) => break,
                        (Some(x), Some(y)) if x == y || close(x, y) => {}
                        _ => return false,
                    }
                }
            }
            _ => return false,
        }
    }
}

/// A deterministic source of numbers.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }

    fn below(&mut self, n: usize) -> usize {
        usize::try_from(self.next()).unwrap_or(0) % n.max(1)
    }
}

/// Pieces of lines a file could hold, and the words and numbers inside them: what a
/// mix of them can make is never read as a panic.
const PIECES: [&str; 44] = [
    "format 2",
    "format 3",
    "format 1",
    "[0]",
    "[1]",
    "[x]",
    "[20]",
    "name",
    "monitors",
    "*2560x1440@150",
    "1440x2560",
    "auto",
    "shown",
    "place",
    "shown-place",
    "frame",
    "rows",
    "center",
    "radius",
    "tilt",
    "cinema",
    "keyboard",
    "0123456789abcdef:3",
    "0123456789abcdef:100",
    "fedcba9876543210:1",
    "/",
    "0",
    "1",
    "-1.1",
    "0.28",
    "1e39",
    "NaN",
    "inf",
    "2560x1440",
    "x",
    "bend",
    "lens 2",
    "mic off",
    "preset dome",
    "drag circle",
    "hands on",
    "roll 0.2",
    "language uk",
    "\u{202E}",
];

/// Whatever is made of the samples (a line gone, doubled, moved, cut short, a letter
/// changed, a piece of another kind of line put in) is read without a panic, and what
/// is written from it is read as itself: `parse(write(parse(x)))` is what `parse(x)`
/// is, and written again it is the same text.
#[test]
fn whatever_the_files_hold_is_read_and_settles() {
    let mut rng = Rng(0x2026_1202);
    for case in 0..4000 {
        let (file, sample) = SAMPLES[rng.below(SAMPLES.len())];
        let mut lines: Vec<String> = sample.lines().map(str::to_owned).collect();
        for _ in 0..=rng.below(4) {
            if lines.is_empty() {
                lines.push(String::new());
            }
            let at = rng.below(lines.len());
            match rng.below(8) {
                0 => {
                    lines.remove(at);
                }
                1 => lines.insert(at, lines[at].clone()),
                2 => {
                    let to = rng.below(lines.len());
                    lines.swap(at, to);
                }
                3 => {
                    // Cut short.
                    let chars: Vec<char> = lines[at].chars().collect();
                    let keep = rng.below(chars.len() + 1);
                    lines[at] = chars[..keep].iter().collect();
                }
                4 => {
                    // A character changed.
                    let mut chars: Vec<char> = lines[at].chars().collect();
                    if !chars.is_empty() {
                        let i = rng.below(chars.len());
                        chars[i] = [' ', 'x', '9', '-', '.', '/', '*', '\u{e9}'][rng.below(8)];
                    }
                    lines[at] = chars.into_iter().collect();
                }
                5 => {
                    // A made-up line.
                    let words: Vec<&str> = (0..=rng.below(6))
                        .map(|_| PIECES[rng.below(PIECES.len())])
                        .collect();
                    lines.insert(at, words.join(" "));
                }
                6 => lines[at].push_str(PIECES[rng.below(PIECES.len())]),
                _ => lines[at].insert_str(0, PIECES[rng.below(PIECES.len())]),
            }
        }
        let text = lines.join(["\n", "\r\n"][rng.below(2)]);
        let Ok(once) = rewrite(file, &text) else {
            continue;
        };
        // A keyboard file with no keyboard line in it writes nothing: no file.
        if once.is_empty() {
            continue;
        }
        settles(file, &once)
            .unwrap_or_else(|e| panic!("case {case}: {file:?}: {e}\nfrom:\n{text}"));
    }
}

/// What is written of a file (`once`) is read as itself: written again it is the same
/// model. Only `profiles.txt` may take one more round: a section that was passed over
/// for a number a section before it had is a profile once the numbers after the
/// profiles written are free of it.
fn settles(file: File, once: &str) -> Result<(), String> {
    let again =
        |text: &str| rewrite(file, text).map_err(|e| format!("not read again ({e}):\n{text}"));
    let twice = again(once)?;
    if file != File::Profiles && !same_model(&twice, once) {
        return Err(format!("once:\n{once}\ntwice:\n{twice}"));
    }
    let thrice = again(&twice)?;
    if same_model(&thrice, &twice) {
        Ok(())
    } else {
        Err(format!("twice:\n{twice}\nthrice:\n{thrice}"))
    }
}

/// The text of a file that is not any of the samples' kind, made of pieces only: no
/// panic either.
#[test]
fn text_made_of_pieces_is_read_without_a_panic() {
    let mut rng = Rng(7);
    for _ in 0..4000 {
        let lines: Vec<String> = (0..rng.below(12))
            .map(|_| {
                (0..rng.below(7))
                    .map(|_| PIECES[rng.below(PIECES.len())])
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect();
        let text = format!("format 2\n{}", lines.join("\n"));
        for file in File::ALL {
            if let Ok(once) = rewrite(file, &text)
                && !once.is_empty()
            {
                settles(file, &once).unwrap_or_else(|e| panic!("{file:?}: {e}\nfrom:\n{text}"));
            }
        }
    }
}
