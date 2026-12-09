//! The states the golden test draws: those of the overflow test, a change of each choice on top, the wrist menu's, and those with a note.

use super::*;
use crate::ui::tests::overflow::overflow_states;

/// A page of the menu and what to change in `sample_state` to make its state.
type Variety = (&'static str, Tab, fn(&mut UiState));

/// The pages of a `sample_state` with one thing changed on each: the choices of the
/// pages, what they offer where the headset or the PC cannot, the other kinds of
/// a monitor's picture and place, a long list. (The page, what to change.)
fn variety() -> Vec<Variety> {
    let (look, controls, sound) = (
        Tab::Settings(Section::Look),
        Tab::Settings(Section::Controls),
        Tab::Settings(Section::Sound),
    );
    let (language, pc, paired) = (
        Tab::Settings(Section::Language),
        Tab::Settings(Section::Pc),
        Tab::Settings(Section::Paired),
    );
    let (monitors, quick, profiles) = (Tab::Monitors, Tab::Quick, Tab::Profiles);
    let mut table: Vec<Variety> = vec![
        ("no-room", look, |s| s.room_available = false),
        ("no-panorama", look, |s| s.panorama_available = false),
        ("own-photo-there", look, |s| s.custom_available = true),
        ("room", look, |s| s.settings.background = Background::Room),
        ("room-dimmed", look, |s| {
            s.settings.background = Background::RoomDim;
        }),
        ("own-photo", look, |s| {
            s.custom_available = true;
            s.settings.background = Background::Custom;
        }),
        ("sky-night", look, |s| {
            s.settings.background = Background::Sky(Sky::Night);
        }),
        ("sky-sunset", look, |s| {
            s.settings.background = Background::Sky(Sky::Sunset);
        }),
        ("sky-space", look, |s| {
            s.settings.background = Background::Sky(Sky::Space);
        }),
        ("sky-aurora", look, |s| {
            s.settings.background = Background::Sky(Sky::Aurora);
        }),
        ("focus", look, |s| s.settings.focus = true),
        ("keyboard-window", look, |s| {
            s.settings.keyboard_window = true;
        }),
        ("keyboard-tracked", look, |s| {
            s.settings.keyboard_window = true;
            s.keyboard_tracking = true;
        }),
        ("keyboard-follows", look, |s| {
            s.settings.keyboard_window = true;
            s.keyboard_tracking = true;
            s.keyboard_follows = true;
        }),
        ("no-keyboard", look, |s| s.keyboard_available = false),
        ("rest-20", look, |s| s.settings.rest_every = 20),
        ("rest-60", look, |s| s.settings.rest_every = 60),
        ("brightness-80", look, |s| s.settings.brightness = 80),
        ("brightness-40", look, |s| s.settings.brightness = 40),
        ("wall", monitors, |s| s.settings.preset = Preset::Wall),
        ("overhead", monitors, |s| {
            s.settings.preset = Preset::Overhead;
        }),
        ("curve-gentle", monitors, |s| {
            s.settings.curve = Curve::Gentle;
        }),
        ("curve-strong", monitors, |s| {
            s.settings.curve = Curve::Strong;
        }),
        ("no-curve", monitors, |s| s.curve_available = false),
        ("hands-hidden", controls, |s| {
            s.settings.hands = HandMode::Hidden;
        }),
        ("hands-control", controls, |s| {
            s.settings.hands = HandMode::Control;
        }),
        ("no-hands", controls, |s| s.hands_available = false),
        ("drag-row", controls, |s| s.settings.drag = Drag::Row),
        ("drag-all", controls, |s| s.settings.drag = Drag::All),
        ("locked", controls, |s| s.settings.locked = true),
        ("follow", controls, |s| s.settings.follow = true),
        ("no-magnet", controls, |s| s.settings.magnet = false),
        ("gaze-mouse", controls, |s| {
            s.can_move_mouse = true;
            s.settings.gaze_mouse = true;
        }),
        ("mouse-can-move", controls, |s| s.can_move_mouse = true),
        ("large-menu", controls, |s| s.settings.large_menu = true),
        ("left-handed", controls, |s| s.settings.left_handed = true),
        ("no-menu-button", controls, |s| {
            s.settings.menu_button = false;
        }),
        ("notifications", controls, |s| {
            s.settings.notifications = true;
        }),
        ("battery-saver", controls, |s| {
            s.settings.battery_saver = true;
        }),
        ("no-display-rates", controls, |s| s.display_rates = None),
        ("rate-72", controls, |s| s.display_rate_now = Some(72)),
        ("sound-to-headset", sound, |s| s.audio_wanted = false),
        ("mic-off", sound, |s| s.mic_wanted = false),
        ("mic-allowed", sound, |s| s.mic_denied = false),
        ("sound-from-screen", sound, |s| {
            s.settings.sound_from_screen = true;
        }),
        ("clock-12h", sound, |s| s.settings.clock_12h = true),
        ("date-ukrainian", sound, |s| {
            s.settings.date_style = crate::settings::DateStyle::Ukrainian;
        }),
        ("date-english", sound, |s| {
            s.settings.date_style = crate::settings::DateStyle::English;
        }),
        ("date-numbers", sound, |s| {
            s.settings.date_style = crate::settings::DateStyle::Numbers;
        }),
        ("like-system", language, |s| {
            s.settings.language = Language::LikeSystem;
        }),
        ("fixed", language, |s| {
            s.settings.language = Language::Fixed(crate::lang::Lang::new("en").expect("a code"));
        }),
        ("h264", pc, |s| {
            if let Some(pc) = s.pc.as_mut() {
                pc.wanted.codec = Some(Codec::H264);
                pc.using = Some((Codec::H264, true));
            }
        }),
        ("any-codec", pc, |s| {
            if let Some(pc) = s.pc.as_mut() {
                pc.wanted.codec = None;
            }
        }),
        ("software", pc, |s| {
            if let Some(pc) = s.pc.as_mut() {
                pc.wanted.software = true;
                pc.using = Some((Codec::H264, false));
            }
        }),
        ("soft", pc, |s| {
            if let Some(pc) = s.pc.as_mut() {
                pc.wanted.sharp = false;
                pc.wanted.bitrate = 8;
            }
        }),
        ("not-encoding", pc, |s| {
            if let Some(pc) = s.pc.as_mut() {
                pc.using = None;
            }
        }),
        ("no-pc-encoding", pc, |s| s.pc = None),
        ("no-limits", pc, |s| s.settings.no_limits = true),
        ("not-known-limits", pc, |s| s.limits = None),
        ("one-paired", paired, |s| s.paired.truncate(1)),
        ("none-paired", paired, |s| s.paired.clear()),
        ("forgetting", paired, |s| s.confirm_forget = Some(0)),
        ("no-sizes-known", monitors, |s| s.limits = None),
        ("no-scales", monitors, |s| s.can_scale = false),
        ("scale-150", monitors, |s| s.add_scale = 150),
        ("none", monitors, |s| {
            s.monitors.clear();
            s.selected = None;
            s.primary = None;
        }),
        ("recovering", monitors, |s| {
            s.selected = Some(k(101));
            s.monitors[0].picture = Picture::Recovering;
        }),
        ("not-shown", monitors, |s| {
            s.selected = Some(k(101));
            s.monitors[0].picture = Picture::NotShown("The PC cannot capture it".into());
        }),
        ("paused", monitors, |s| {
            s.selected = Some(k(101));
            s.monitors[0].picture = Picture::Paused("The PC is locked".into());
        }),
        ("places", monitors, |s| {
            s.selected = Some(k(102));
            s.monitors[0].place = Place::Left;
            s.monitors[1].place = Place::Center;
            s.monitors[2].place = Place::Right;
        }),
        ("places-above-below", monitors, |s| {
            s.selected = Some(k(103));
            s.monitors[0].place = Place::Above;
            s.monitors[2].place = Place::Below;
        }),
        ("picked-first", monitors, |s| s.selected = Some(k(101))),
        ("picked-window", monitors, |s| s.selected = Some(k(110))),
        ("no-primary", monitors, |s| s.primary = None),
        ("cinema", monitors, |s| {
            s.settings.cinema = true;
            s.cinema_screen = Some(k(102));
        }),
        ("two-windows", monitors, |s| {
            let mut more = s.windows[0].clone();
            more.id = k(111);
            more.label = "A window with a long name".into();
            s.windows.push(more);
        }),
        ("no-windows", monitors, |s| s.windows.clear()),
        ("seven-displays", monitors, |s| {
            s.physical = (0..7)
                .map(|i| PhysicalEntry {
                    id: k(120 + i),
                    name: format!("Display {i}"),
                    connector: (i % 2 == 0).then(|| format!("DP-{i}")),
                    shown: i % 3 == 0,
                    connected: i != 4,
                })
                .collect();
        }),
        ("seven-displays-second-page", monitors, |s| {
            s.physical = (0..7)
                .map(|i| PhysicalEntry {
                    id: k(120 + i),
                    name: format!("Display {i}"),
                    connector: None,
                    shown: i % 2 == 0,
                    connected: true,
                })
                .collect();
            s.physical_page = 1;
        }),
        ("no-displays", monitors, |s| {
            s.physical.clear();
            s.physical_seen.clear();
        }),
        ("audio-off", quick, |s| s.audio_wanted = false),
        ("mic-off", quick, |s| s.mic_wanted = false),
        ("mic-denied-off", quick, |s| {
            s.mic_wanted = false;
            s.mic_denied = true;
        }),
        ("focus", quick, |s| s.settings.focus = true),
        ("cinema", quick, |s| s.settings.cinema = true),
        ("keyboard", quick, |s| s.settings.keyboard_window = true),
        ("no-keyboard", quick, |s| s.keyboard_available = false),
        ("no-profiles", profiles, |s| s.profiles.clear()),
        ("twelve-profiles", profiles, |s| {
            s.profiles = (1..=12).map(|i| format!("Профіль {i}")).collect();
        }),
        ("twelve-profiles-second-page", profiles, |s| {
            s.profiles = (1..=12).map(|i| format!("Профіль {i}")).collect();
            s.profile_page = 1;
        }),
        ("profile-active", profiles, |s| s.active_profile = Some(0)),
        ("profile-saving", profiles, |s| s.confirm_save = Some(1)),
    ];
    let before_a_pc: [Variety; 4] = [
        ("no-pc-found", quick, |s| {
            s.host = None;
            s.unreachable = None;
        }),
        ("three-pcs-found", quick, |s| {
            s.host = None;
            s.found = (0..3)
                .map(|i| (format!("pc-{i}"), format!("192.168.1.{i}")))
                .collect();
        }),
        ("many-pcs-found", quick, |s| {
            s.host = None;
            s.found = (0..9)
                .map(|i| (format!("a-long-name-of-pc-{i}"), format!("192.168.1.{i}")))
                .collect();
        }),
        ("typing-address", quick, |s| {
            s.host = None;
            s.ip_input = Some("19".into());
        }),
    ];
    table.extend(before_a_pc);
    table
}

/// The preview build's own pages, changed in their own ways.
#[cfg(feature = "preview")]
fn preview_variety() -> Vec<Variety> {
    use crate::clarity::{Filter, MonitorSize};
    let (dev, hands) = (
        Tab::Settings(Section::Dev),
        Tab::Settings(Section::DevHands),
    );
    vec![
        ("unknown-headset", dev, |s| {
            if let Some(v) = s.dev.as_mut() {
                v.known = false;
            }
        }),
        ("nothing-to-reset", dev, |s| {
            if let Some(v) = s.dev.as_mut() {
                v.can_reset = false;
            }
        }),
        ("standard-size", dev, |s| {
            if let Some(v) = s.dev.as_mut() {
                v.dev.size = MonitorSize::Standard;
            }
        }),
        ("main-only", dev, |s| {
            if let Some(v) = s.dev.as_mut() {
                v.dev.size = MonitorSize::MainOnly;
            }
        }),
        ("scale-85", dev, |s| {
            if let Some(v) = s.dev.as_mut() {
                v.dev.size = MonitorSize::Scale85;
            }
        }),
        ("filters-on", dev, |s| {
            if let Some(v) = s.dev.as_mut() {
                v.dev.super_sampling = Filter::On;
                v.dev.sharpening = Filter::On;
            }
        }),
        ("filters-off", dev, |s| {
            if let Some(v) = s.dev.as_mut() {
                v.dev.super_sampling = Filter::Off;
                v.dev.sharpening = Filter::Off;
                v.dev.metrics = false;
            }
        }),
        ("auto-line-70", dev, |s| {
            if let Some(v) = s.dev.as_mut() {
                v.auto_line = 70;
            }
        }),
        ("monitors-touched", hands, |s| {
            if let Some(v) = s.dev.as_mut() {
                v.hands.trial.monitors = true;
            }
        }),
        ("recording", hands, |s| {
            if let Some(v) = s.dev.as_mut() {
                v.hands.recording = Some(12);
            }
        }),
        ("feel-read", hands, |s| {
            if let Some(v) = s.dev.as_mut() {
                v.hands.feel = Some((true, 3, 1));
            }
        }),
        ("feel-not-found", hands, |s| {
            if let Some(v) = s.dev.as_mut() {
                v.hands.feel = Some((false, 0, 0));
            }
        }),
        ("second-page-monitors-touched", hands, |s| {
            if let Some(v) = s.dev.as_mut() {
                v.hands.page = 1;
                v.hands.trial.monitors = true;
            }
        }),
    ]
}

/// Every page and state the menu is drawn in: [`overflow_states`], and the changes
/// of [`variety`] in both languages.
pub(super) fn golden_states() -> Vec<(String, UiState)> {
    let mut states = overflow_states();
    #[cfg_attr(
        not(feature = "preview"),
        expect(
            unused_mut,
            reason = "only the preview build adds its pages to the table"
        )
    )]
    let mut table = variety();
    #[cfg(feature = "preview")]
    table.extend(preview_variety());
    for code in ["uk", "en"] {
        for (what, tab, change) in &table {
            let mut st = sample_state();
            st.texts = crate::lang::builtin(code);
            st.tab = *tab;
            change(&mut st);
            states.push((format!("{code}/{tab:?}/{what}"), st));
        }
    }
    states
}

/// The wrist menu's states: the clock and the battery in each language, a choice
/// being on.
pub(super) fn wrist_states() -> Vec<(String, UiState)> {
    let mut out = Vec::new();
    for lang in [
        crate::lang::builtin("uk"),
        crate::lang::builtin("en"),
        pseudo(),
    ] {
        let code = lang.lang().as_str().to_owned();
        for (name, battery, twelve) in [
            ("charging-12h", Some((100, true)), true),
            ("low-24h", Some((9, false)), false),
            ("no-battery", None, false),
        ] {
            let mut st = sample_state();
            let day = Moment::EXAMPLE;
            st.clock = lang.clock(twelve, &day).into();
            st.date = lang.date(crate::settings::DateStyle::LikeMenu, &day).into();
            st.battery = battery;
            st.texts = lang.clone();
            out.push((format!("{code}/{name}"), st.clone()));
            st.settings.focus = true;
            st.settings.cinema = true;
            out.push((format!("{code}/{name}-on"), st));
        }
    }
    out
}

/// The pages with a note: on each button of each page, the longest of the news, in
/// the pages' own two languages and the longer one; and the bottom line.
pub(super) fn note_states() -> Vec<(String, UiState)> {
    let mut out = Vec::new();
    for lang in [
        crate::lang::builtin("uk"),
        crate::lang::builtin("en"),
        pseudo(),
    ] {
        let code = lang.lang().as_str().to_owned();
        let mut pages = Vec::new();
        for tab in [
            Tab::Quick,
            Tab::Monitors,
            Tab::Settings(Section::Look),
            Tab::Settings(Section::Controls),
            Tab::Settings(Section::Sound),
            Tab::Settings(Section::Language),
            Tab::Settings(Section::Pc),
            Tab::Settings(Section::Paired),
            Tab::Settings(Section::Help),
            Tab::Profiles,
        ]
        .into_iter()
        .chain(dev_tab())
        {
            let mut st = sample_state();
            st.texts = lang.clone();
            st.tab = tab;
            st.selected = Some(k(103));
            pages.push((format!("{code}/{tab:?}"), st.clone()));
            st.error = Some(lang.t("headset-error-not-connected").to_owned());
            pages.push((format!("{code}/{tab:?}/error"), st));
        }
        let mut offline = sample_state();
        offline.texts = lang.clone();
        offline.host = None;
        offline.ip_input = Some("192.168.100.200".into());
        pages.push((format!("{code}/offline"), offline));
        let failed = Note {
            detail: Some("At most 6 monitors of 5120×1440 on this PC".into()),
            ..Note::failed(None, lang.t("headset-failure-bad-size"))
        };
        let done = Note::done(None, lang.t("headset-note-mic-ask"));
        let info = Note::info(lang.t("headset-note-language"));
        let mut p = Panel::new();
        for (name, page) in pages {
            // The news with no button: on the bottom line.
            for (what, note) in [
                ("waiting", Note::waiting(Some(Action::Tidy), &lang)),
                ("done", done.clone()),
                ("failed", failed.clone()),
                ("info", info.clone()),
            ] {
                let mut st = page.clone();
                st.note = Some(note);
                out.push((format!("{name}/bottom-{what}"), st));
            }
            // Under each button (each, in the first language; every third, in the
            // others), with and without the PC's detail.
            p.set_state(&page);
            let keys: Vec<Action> = p
                .items
                .iter()
                .filter_map(|i| match i {
                    Item::Button { key, rect, .. }
                        if rect.top() > NOTE_TOP && !matches!(key, Some(Action::Tab(_))) =>
                    {
                        *key
                    }
                    _ => None,
                })
                .collect();
            let every = if code == "uk" { 1 } else { 3 };
            for (n, on) in keys.into_iter().enumerate().filter(|(n, _)| n % every == 0) {
                for (what, note) in [("failed", &failed), ("done", &done)] {
                    let mut st = page.clone();
                    st.note = Some(Note {
                        on: Some(on),
                        ..note.clone()
                    });
                    out.push((format!("{name}/button-{n}-{what}"), st));
                }
            }
        }
    }
    out
}
