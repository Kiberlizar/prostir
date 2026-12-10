//! Renders the headset menu to a PNG for checking the design on the desktop.
//! cargo run -p prostir-client --example panel_preview -- panel.png [hover_x hover_y]
//! Environment: WRIST=1 (the wrist menu), TAB=monitors|profiles|look|sound|language|pc|paired|help|dev|dev-hands (default: quick), DEV=1 ("For development", as the preview build has it, built with `--features preview`; UNKNOWN_HEADSET=1: a headset not in the table), LANG_UI=en|uk|qps (qps: the longer pseudo-language), PAIR=show|type|failed, OFFLINE=1, KEYPAD=…, NOTE=done|failed|waiting|saved (what the page says under a button pressed on it), PHYSICAL=n (the PC's own displays, 0 to 5; 2 by default), PHYSICAL_MAX=n (how many of them the PC lets show; 4 by default), PROFILES=n (saved profiles; 3 by default), SELECTED=1 (the second monitor picked on the map), NO_SCALE=1 (a PC without monitors at another scale), RESET=1 ("Reset" of the layout asking again)

use prostir::ids::{DisplayKey, PcId};
use prostir::lang::{BUILTIN, Known, Lang, Language, Loader, Texts};
use prostir::note::Note;
use prostir::platform::store::{NoStore, Store as _};
use prostir::settings::Settings;
use prostir::ui::{
    Action, MonitorEntry, OfferWhy, PairingView, Panel, PhysicalEntry, Place, Section, Tab, UiState,
};

/// NOTE=`kind`: what the page of `s` says under one of its buttons, as after pressing
/// it: done, failed (with the PC's detail where the PC says one), waiting for the PC;
/// `saved`: a profile saved, on the Monitors page.
fn note(kind: &str, s: &UiState) -> Option<Note> {
    let l = &s.texts;
    let (on, done, failed, detail) = match (s.tab, kind) {
        (Tab::Profiles, "saved") => {
            let text = l.f("headset-toast-profile-saved", &[("name", "Робота".into())]);
            return Some(Note::done(Some(Action::SaveProfile(1)), &text));
        }
        (Tab::Profiles, _) => (
            Action::NewProfile,
            l.t("headset-note-profile-deleted"),
            l.t("headset-failure-not-connected"),
            None,
        ),
        (Tab::Monitors, "physical") => {
            let on = Some(Action::ShowPhysical(k(117), false));
            return Some(Note::done(on, l.t("headset-note-display-hidden")));
        }
        (Tab::Monitors, "scale") => {
            let on = Some(Action::SetScale(k(1), 125));
            return Some(Note::waiting(on, l));
        }
        (Tab::Quick, _) => (
            Action::SetAudio(false),
            l.t("headset-note-sound-pc"),
            l.t("headset-failure-sound"),
            None,
        ),
        (Tab::Monitors, _) => (
            Action::Add {
                width: 2560,
                height: 1440,
            },
            l.t("headset-note-monitor-added"),
            l.t("headset-failure-limit"),
            Some("at most 6 virtual displays"),
        ),
        (Tab::Settings(Section::Sound), _) => (
            Action::SetMic(true),
            l.t("headset-note-mic-headset"),
            l.t("headset-note-mic-denied"),
            None,
        ),
        (Tab::Settings(Section::Language), _) => (
            Action::Language(Language::LikeSystem),
            l.t("headset-note-language"),
            l.t("headset-failure-not-connected"),
            None,
        ),
        (Tab::Settings(Section::Pc), _) => {
            return Some(Note::done(
                Some(Action::NoLimits(true)),
                l.t("headset-note-no-limits-on"),
            ));
        }
        (Tab::Settings(Section::Paired), _) => {
            let text = l.f("headset-note-pc-forgotten", &[("pc", "laptop".into())]);
            return Some(Note::done(Some(Action::ForgetPc(1)), &text));
        }
        _ => return None,
    };
    let on = Some(on);
    Some(match kind {
        "failed" => Note {
            detail: detail.map(Into::into),
            ..Note::failed(on, failed)
        },
        "waiting" => Note::waiting(on, l),
        _ => Note::done(on, done),
    })
}

/// The PC's own displays (PHYSICAL=n of them): the laptop's panel with its lid
/// closed, a monitor shown, and more of them hidden.
fn physical(texts: &Texts) -> Vec<PhysicalEntry> {
    let n: usize = std::env::var("PHYSICAL")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(2);
    let all = [
        (
            100,
            texts.t("headset-laptop-screen").to_owned(),
            "eDP-1",
            false,
            false,
        ),
        (117, "DELL U2720Q".to_owned(), "HDMI-A-1", true, true),
        (118, "LG ULTRAGEAR".to_owned(), "DP-2", false, true),
        (119, "Samsung Odyssey G9".to_owned(), "DP-3", false, true),
        (
            120,
            texts.f("headset-pc-display-named", &[("name", "DP-4".into())]),
            "DP-4",
            false,
            true,
        ),
    ];
    all.into_iter()
        .take(n)
        .map(|(id, name, connector, shown, connected)| PhysicalEntry {
            id: k(id),
            connector: (!name.contains(connector)).then(|| connector.into()),
            name,
            shown,
            connected,
        })
        .collect()
}

/// The profiles saved (PROFILES=n of them): the second one named.
fn profiles(texts: &Texts) -> Vec<String> {
    let n: usize = std::env::var("PROFILES")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(3);
    (0..n)
        .map(|i| match i {
            1 => "Робота".to_owned(),
            4 => "Ігри й кіно вечорами".to_owned(),
            _ => texts.f("headset-profile-n", &[("n", (i + 1).into())]),
        })
        .collect()
}

/// Display `n` of the PC of the preview.
fn k(n: u32) -> DisplayKey {
    DisplayKey::new(PcId([1; 8]), prostir_proto::state::DisplayId(n))
}

fn questmon_pairing(mode: &str) -> PairingView {
    PairingView {
        host: "workstation".into(),
        code: (mode == "show").then(|| "482 913".into()),
        typed: if mode == "show" {
            String::new()
        } else {
            "4829".into()
        },
        failed: mode == "failed",
        busy: mode == "busy",
    }
}

/// The menu's language: a built-in one, or `qps`, every text half as long again.
#[expect(
    clippy::disallowed_methods,
    reason = "a preview on the desktop, built-in files only"
)]
fn texts(code: &str) -> (Texts, Vec<Known>) {
    let qps: &'static str = Box::leak(prostir::lang::pseudo(BUILTIN[0].1).into_boxed_str());
    let mut files = BUILTIN.to_vec();
    files.push(("qps", qps));
    let mut loader = Loader::with(&files, Vec::new());
    let texts = loader.load(Lang::new(code).unwrap_or(Lang::FALLBACK));
    // The pseudo-language is listed only while it is shown.
    let mut languages = loader.languages();
    languages.retain(|k| k.lang.as_str() != "qps" || code == "qps");
    (texts, languages)
}

fn main() {
    let mut args = std::env::args().skip(1);
    let out = args.next().unwrap_or_else(|| "panel.png".into());
    let hover = match (args.next(), args.next()) {
        (Some(x), Some(y)) => Some((x.parse().unwrap(), y.parse().unwrap())),
        _ => None,
    };
    let code = std::env::var("LANG_UI").unwrap_or_else(|_| "uk".into());
    let (texts, languages) = texts(&code);
    let day = prostir::lang::Moment::EXAMPLE;
    let mut state = UiState {
        mic_denied: std::env::var("MIC_DENIED").is_ok(),
        confirm_save: None,
        confirm_reset: std::env::var_os("RESET").is_some(),
        unreachable: std::env::var("BLOCKED").ok(),
        can_move_mouse: std::env::var("NO_MOUSE").is_err(),
        paired: vec!["workstation".into(), "laptop".into()],
        battery: Some((72, false)),
        clock: texts.clock(false, &day).into(),
        date: texts
            .date(prostir::settings::DateStyle::LikeMenu, &day)
            .into(),
        confirm_forget: None,
        windows: if std::env::var("WINDOWS").is_ok() {
            vec![MonitorEntry {
                id: k(10),
                label: "5".into(),
                width: 1200,
                height: 800,
                place: Place::default(),
                seen: None,
                scale: 100,
                picture: prostir::ui::Picture::Shows,
            }]
        } else {
            Vec::new()
        },
        streams: std::env::var("STREAMS")
            .ok()
            .and_then(|n| n.parse().ok())
            .unwrap_or(3),
        streams_max: 8,
        limits: Some(prostir_proto::state::Limits {
            virtual_max: 6,
            windows_max: 3,
            physical_max: std::env::var("PHYSICAL_MAX")
                .ok()
                .and_then(|n| n.parse().ok())
                .unwrap_or(4),
            streams_max: 16,
            min: (640, 480),
            max: (5120, 2880),
            sizes: [
                (1920, 1080),
                (2560, 1440),
                (3840, 2160),
                (3440, 1440),
                (5120, 1440),
                (1440, 2560),
            ]
            .into_iter()
            .map(|(w, h)| prostir_proto::state::Mode::new(w, h))
            .collect(),
            scales: vec![100, 125, 150],
        }),
        pc: Some(prostir_proto::state::Encoding {
            wanted: prostir_proto::state::Wanted {
                bitrate: 30,
                codec: Some(prostir_proto::Codec::H265),
                software: false,
                sharp: false,
            },
            using: Some((prostir_proto::Codec::H265, true)),
            choices: vec![
                (prostir_proto::Codec::H265, true),
                (prostir_proto::Codec::H264, true),
                (prostir_proto::Codec::H264, false),
            ],
        }),
        pair_offer: std::env::var("OFFER").ok().map(|v| {
            let why = match v.as_str() {
                "failed" => OfferWhy::WrongCodes,
                "forgotten" => OfferWhy::Forgotten,
                "refused" => OfferWhy::PcRefused { pc_shows: false },
                _ => OfferWhy::New,
            };
            ("workstation 192.168.1.10".into(), why)
        }),
        pairing: std::env::var("PAIR")
            .ok()
            .map(|mode| questmon_pairing(&mode)),
        host: std::env::var("OFFLINE")
            .is_err()
            .then(|| "workstation".into()),
        // With a hint (below), no PC answered.
        found: if std::env::var("HINT").is_ok() {
            Vec::new()
        } else {
            vec![
                ("workstation".into(), "192.168.1.10".into()),
                ("media-pc".into(), "192.168.1.20".into()),
            ]
        },
        ip_input: std::env::var("KEYPAD").ok(),
        // HINT=new or HINT=silent (with OFFLINE): what the search screen says while
        // no PC answers.
        hint: match std::env::var("HINT").as_deref() {
            Ok("new") => Some(prostir::session::Hint::NewPc),
            Ok("silent") => Some(prostir::session::Hint::Silent),
            _ => None,
        },
        monitors: vec![
            MonitorEntry {
                id: k(0),
                label: "1".into(),
                width: 2560,
                height: 1440,
                place: Place::default(),
                seen: Some([-1.0, 0.0, 0.5, 0.28]),
                scale: 100,
                picture: prostir::ui::Picture::Shows,
            },
            MonitorEntry {
                id: k(1),
                label: "2".into(),
                width: 2560,
                height: 1440,
                place: Place::default(),
                seen: Some([0.0, 0.0, 0.5, 0.28]),
                scale: 125,
                picture: prostir::ui::Picture::Shows,
            },
            MonitorEntry {
                id: k(2),
                label: "3".into(),
                width: 1440,
                height: 2560,
                place: Place::default(),
                seen: Some([0.78, 0.12, 0.28, 0.5]),
                scale: 100,
                picture: prostir::ui::Picture::Shows,
            },
        ],
        primary: Some(k(1)),
        cinema_screen: None,
        selected: std::env::var("SELECTED").is_ok().then_some(k(1)),
        physical_seen: vec![
            ([-0.35, -0.55, 0.2, 0.13], "DELL U2720Q".into()),
            (
                [0.15, -0.58, 0.3, 0.17],
                texts.t("headset-laptop-screen").into(),
            ),
        ],
        physical_page: std::env::var("PHYSICAL_PAGE")
            .ok()
            .and_then(|n| n.parse().ok())
            .unwrap_or(0),
        physical: physical(&texts),
        audio_wanted: true,
        mic_wanted: true,
        settings: Settings::default(),
        room_available: true,
        panorama_available: true,
        custom_available: false,
        curve_available: true,
        keyboard_available: true,
        keyboard_tracking: false,
        keyboard_follows: false,
        hands_available: true,
        display_rates: Some((90, 72)),
        display_rate_now: Some(90),
        error: None,
        confirm_remove: std::env::var("CONFIRM").is_ok().then_some(k(1)),
        intro: std::env::var("INTRO").is_ok(),
        update: std::env::var("UPDATE")
            .ok()
            .map(|v| (v == "pc", "0.2.0".into())),
        tab: match std::env::var("TAB").as_deref() {
            Ok("monitors") => Tab::Monitors,
            Ok("look") => Tab::Settings(Section::Look),
            Ok("sound") => Tab::Settings(Section::Sound),
            Ok("language") => Tab::Settings(Section::Language),
            Ok("pc") => Tab::Settings(Section::Pc),
            Ok("paired") => Tab::Settings(Section::Paired),
            Ok("profiles") => Tab::Profiles,
            Ok("help") => Tab::Settings(Section::Help),
            #[cfg(feature = "preview")]
            Ok("dev") => Tab::Settings(Section::Dev),
            #[cfg(feature = "preview")]
            Ok("dev-hands") => Tab::Settings(Section::DevHands),
            Ok("controls") => Tab::Settings(Section::Controls),
            _ => Tab::Quick,
        },
        profiles: profiles(&texts),
        profile_page: std::env::var("PAGE")
            .ok()
            .and_then(|n| n.parse().ok())
            .unwrap_or(0),
        confirm_delete: None,
        can_scale: std::env::var("NO_SCALE").is_err(),
        add_scale: 100,
        // `AUTO`: the PC changes scales in place, every monitor in Auto.
        can_auto: std::env::var("AUTO").is_ok(),
        add_auto: std::env::var("AUTO").is_ok(),
        auto: Vec::new(),
        active_profile: Some(1),
        note: None,
        // "For development", as the preview build has it (DEV=1).
        dev: std::env::var("DEV").is_ok().then(|| prostir::ui::DevView {
            dev: prostir::clarity::Dev::default(),
            known: std::env::var("UNKNOWN_HEADSET").is_err(),
            can_reset: true,
            auto_line: 85,
            // FEEL=1: feel.txt read; RECORDING=1: the input being recorded.
            hands: prostir::ui::DevHands {
                feel: std::env::var("FEEL").is_ok().then_some((true, 3, 1)),
                recording: std::env::var("RECORDING").is_ok().then_some(17),
                ..prostir::ui::DevHands::default()
            },
        }),
        texts,
        languages: languages.into(),
        language_page: 0,
        update_from: NoStore.update_hint(),
    };
    state.note = std::env::var("NOTE")
        .ok()
        .and_then(|kind| note(&kind, &state));
    // TOAST="text": a toast instead.
    if let Ok(message) = std::env::var("TOAST") {
        let mut panel = Panel::new();
        let (w, h) = (1024, 132);
        let rgba = panel.toast_image(&message, w, h);
        let pixmap =
            tiny_skia::Pixmap::from_vec(rgba, tiny_skia::IntSize::from_wh(w, h).unwrap()).unwrap();
        let mut bg = tiny_skia::Pixmap::new(w, h).unwrap();
        bg.fill(tiny_skia::Color::from_rgba8(90, 96, 110, 255));
        bg.draw_pixmap(
            0,
            0,
            pixmap.as_ref(),
            &tiny_skia::PixmapPaint::default(),
            tiny_skia::Transform::identity(),
            None,
        );
        bg.save_png(&out).unwrap();
        println!("{out}");
        return;
    }
    // WRIST=1: the wrist menu instead.
    let wrist = std::env::var("WRIST").is_ok();
    let (w, h) = if wrist {
        (prostir::ui::WRIST_WIDTH, prostir::ui::WRIST_HEIGHT)
    } else {
        (prostir::ui::WIDTH, prostir::ui::HEIGHT)
    };
    let mut panel = if wrist { Panel::wrist() } else { Panel::new() };
    panel.set_state(&state);
    panel.hover(hover);
    let rgba = panel.render_if_dirty().unwrap().to_vec();
    let pixmap =
        tiny_skia::Pixmap::from_vec(rgba, tiny_skia::IntSize::from_wh(w, h).unwrap()).unwrap();
    // Composite over a dark grey so translucent parts are visible in the preview.
    let mut bg = tiny_skia::Pixmap::new(w, h).unwrap();
    bg.fill(tiny_skia::Color::from_rgba8(40, 44, 52, 255));
    bg.draw_pixmap(
        0,
        0,
        pixmap.as_ref(),
        &tiny_skia::PixmapPaint::default(),
        tiny_skia::Transform::identity(),
        None,
    );
    bg.save_png(&out).unwrap();
    println!("{out}");
}
