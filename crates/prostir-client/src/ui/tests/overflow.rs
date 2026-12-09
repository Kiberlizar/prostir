//! Nothing of any page runs out of its place, in any language.

use super::*;

/// Every state `nothing_overflows` looks at, each with a name that says which: its
/// language, its page and what is different in it. The golden test draws the same.
pub(super) fn overflow_states() -> Vec<(String, UiState)> {
    let mut states: Vec<(String, UiState)> = Vec::new();
    for lang in [
        crate::lang::builtin("uk"),
        crate::lang::builtin("en"),
        pseudo(),
    ] {
        let lc = lang.lang().as_str().to_owned();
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
            let at = format!("{lc}/{tab:?}");
            let mut st = sample_state();
            st.texts = lang.clone();
            st.tab = tab;
            states.push((at.clone(), st.clone()));
            st.confirm_remove = Some(k(103));
            st.selected = Some(k(103));
            st.settings.cinema = true;
            st.settings.focus = true;
            st.mic_wanted = false;
            st.audio_wanted = false;
            for d in &mut st.physical {
                d.shown = false;
                d.connected = true;
            }
            st.confirm_delete = Some(1);
            st.confirm_reset = true;
            st.active_profile = Some(1);
            st.error = Some(lang.f("headset-monitors-at-most", &[("count", 6.into())]));
            states.push((format!("{at}/asking"), st.clone()));
            // Auto and five scales, and three (a PC that does not give 150 % every size).
            if tab == Tab::Monitors {
                for scales in [vec![100, 125, 150, 175, 200], vec![100, 125, 200]] {
                    for auto in [true, false] {
                        let mut a = st.clone();
                        a.confirm_remove = None;
                        if let Some(l) = a.limits.as_mut() {
                            l.scales.clone_from(&scales);
                        }
                        a.can_auto = true;
                        a.add_auto = auto;
                        a.auto = if auto { vec![k(103)] } else { Vec::new() };
                        let name = format!(
                            "{at}/scales-{}-{}",
                            scales.len(),
                            if auto { "auto" } else { "fixed" }
                        );
                        states.push((name, a));
                    }
                }
            }
            // As many streams as the headset shows at once, and the monitor picked left
            // out for want of layers.
            if tab == Tab::Monitors {
                let mut full = st.clone();
                full.confirm_remove = None;
                full.streams = usize::from(full.streams_max);
                for m in &mut full.monitors {
                    if Some(m.id) == full.selected {
                        m.picture = Picture::NoRoom;
                    }
                }
                states.push((format!("{at}/headset-full"), full));
            }
            // Twenty languages, every page of them.
            if tab == Tab::Settings(Section::Language) {
                for page in 0..3 {
                    let mut many = st.clone();
                    many.languages = (0..20)
                        .map(|i| crate::lang::Known {
                            lang: crate::lang::Lang::new(&format!("x{i}")).expect("a code"),
                            name: format!("Мова номер {i}"),
                        })
                        .collect();
                    many.language_page = page;
                    states.push((format!("{at}/twenty-page-{page}"), many));
                }
            }
            // Every page of "Hands (trial)".
            #[cfg(feature = "preview")]
            if tab == Tab::Settings(Section::DevHands) {
                for page in 1..DEV_HANDS_PAGES {
                    let mut other = st.clone();
                    if let Some(dev) = other.dev.as_mut() {
                        dev.hands.page = u8::try_from(page).unwrap_or(0);
                    }
                    states.push((format!("{at}/page-{page}"), other));
                }
            }
            // Many paired PCs.
            let mut many = st.clone();
            many.paired = (0..5).map(|i| format!("pc-{i}")).collect();
            states.push((format!("{at}/five-paired"), many));
            // Six monitors.
            st.monitors = (0..6)
                .map(|id| MonitorEntry {
                    id: k(id),
                    label: (id + 1).to_string(),
                    width: 3440,
                    height: 1440,
                    // The longest name.
                    place: Place::Right,
                    seen: Some([(id as f32 - 2.5) * 0.9, 0.0, 0.45, 0.19]),
                    scale: 100,
                    picture: Picture::Shows,
                })
                .collect();
            states.push((format!("{at}/six-monitors"), st));
        }
        for (name, why) in [
            ("new", OfferWhy::New),
            ("wrong-codes", OfferWhy::WrongCodes),
            ("forgotten", OfferWhy::Forgotten),
            ("pc-refused", OfferWhy::PcRefused { pc_shows: false }),
            ("pc-refused-shows", OfferWhy::PcRefused { pc_shows: true }),
        ] {
            let mut offer = sample_state();
            offer.texts = lang.clone();
            offer.host = None;
            offer.pair_offer = Some((
                "a-very-long-pc-name.example.lan 192.168.100.200".into(),
                why,
            ));
            states.push((format!("{lc}/offer-{name}"), offer));
        }
        for pc_newer in [true, false] {
            let mut update = sample_state();
            update.texts = lang.clone();
            update.host = None;
            update.update = Some((pc_newer, "0.12.3".into()));
            states.push((format!("{lc}/update-pc-newer-{pc_newer}"), update));
        }
        // Another version, and other PCs found meanwhile: more than fit under it, a
        // blocked one's lines (its name as long as it is shown) and Type IP.
        let mut update = sample_state();
        update.texts = lang.clone();
        update.host = None;
        update.update = Some((true, "0.12.3".into()));
        update.found = (1..=5)
            .map(|n| (format!("workstation-{n}"), format!("192.168.1.{n}")))
            .collect();
        update.unreachable = Some("a-very-long-workstation-name.example.lan".into());
        states.push((format!("{lc}/update-found"), update.clone()));
        update.ip_input = Some("192.168.100.200".into());
        states.push((format!("{lc}/update-keypad"), update));
        let mut intro = sample_state();
        intro.texts = lang.clone();
        intro.intro = true;
        states.push((format!("{lc}/intro"), intro));
        let mut offline = sample_state();
        offline.texts = lang.clone();
        offline.host = None;
        for (name, hint) in [
            ("new-pc", crate::session::Hint::NewPc),
            ("silent", crate::session::Hint::Silent),
        ] {
            let mut hinted = offline.clone();
            hinted.hint = Some(hint);
            states.push((format!("{lc}/offline-{name}"), hinted));
        }
        offline.found = vec![("workstation".into(), "192.168.1.10".into())];
        states.push((format!("{lc}/offline-found"), offline.clone()));
        offline.ip_input = Some("192.168.100.200".into());
        states.push((format!("{lc}/offline-keypad"), offline));
        for (name, code, typed, failed) in [
            ("shows", Some("482 913".to_owned()), String::new(), false),
            ("typed-failed", None, "4829".to_owned(), true),
        ] {
            let mut pairing = sample_state();
            pairing.texts = lang.clone();
            pairing.pairing = Some(PairingView {
                host: "workstation".into(),
                code,
                typed,
                failed,
            });
            states.push((format!("{lc}/pairing-{name}"), pairing));
        }
    }
    // Each page with the error line too, the longest ones there are.
    let with_error: Vec<(String, UiState)> = states
        .iter()
        .filter(|(_, st)| st.error.is_none())
        .flat_map(|(name, st)| {
            let left = |id: &str| {
                let why = st.texts.t("headset-save-left");
                st.texts.f(id, &[("error", why.into())])
            };
            [
                st.texts.t("headset-error-cameras-lost").to_owned(),
                st.texts.t("headset-error-keyboard-window").to_owned(),
                // A file the app leaves as it is: the longest of the lines that
                // say so, and the one for several files.
                left("headset-error-save-keyboard"),
                left("headset-error-save-files"),
            ]
            .into_iter()
            .enumerate()
            .map(move |(n, error)| {
                let with = UiState {
                    error: Some(error),
                    ..st.clone()
                };
                (format!("{name}/error-{n}"), with)
            })
        })
        .collect();
    states.extend(with_error);
    states
}

#[test]
fn nothing_overflows() {
    let states: Vec<UiState> = overflow_states().into_iter().map(|(_, st)| st).collect();
    let mut problems = Vec::new();
    for st in &states {
        let mut p = Panel::new();
        p.set_state(st);
        for o in p.overflows() {
            problems.push(format!("{:?}/{:?}: {o}", st.texts, st.tab));
        }
        // The built-in languages fit as they are: nothing of theirs is drawn
        // smaller.
        if st.texts.lang().as_str() != "qps" {
            let sizes = |items: &[Item]| -> Vec<(String, f32)> {
                items
                    .iter()
                    .filter_map(|i| match i {
                        // Names are the PC's too, shortened where long.
                        Item::Text {
                            text,
                            size,
                            shorten: false,
                            ..
                        } => Some((text.clone(), *size)),
                        // Names are the PC's, not the menu's texts.
                        Item::Button {
                            label,
                            size,
                            full: None,
                            ..
                        } => Some((label.clone(), *size)),
                        _ => None,
                    })
                    .collect()
            };
            let made = Panel::new().build(st);
            for ((text, was), (_, now)) in sizes(&made).iter().zip(sizes(&p.items)) {
                if (was - now).abs() > f32::EPSILON {
                    problems.push(format!("{:?}: {text:?} drawn smaller", st.texts));
                }
            }
        }
    }
    problems.dedup();
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// The palm menu in every language, the longer one too, without text that does not
/// fit.
#[test]
fn the_palm_menu_fits() {
    for lang in [
        crate::lang::builtin("uk"),
        crate::lang::builtin("en"),
        pseudo(),
    ] {
        for (battery, twelve) in [
            (Some((100, true)), true),
            (Some((9, false)), false),
            (None, false),
        ] {
            let mut st = sample_state();
            let day = Moment::EXAMPLE;
            st.clock = lang.clock(twelve, &day).into();
            st.date = lang.date(crate::settings::DateStyle::LikeMenu, &day).into();
            st.battery = battery;
            st.texts = lang.clone();
            let mut p = Panel::wrist();
            p.set_state(&st);
            let mut problems = p.overflows();
            // The built-in languages fit as they are: the battery, the date and
            // "Menu" at their own sizes (the 12-hour clock is made smaller to fit
            // in any language, and so are the sectors' labels).
            if lang.lang().as_str() != "qps" {
                for item in &p.items {
                    if let Item::Text { text, size, .. } = item
                        && *text != *st.clock
                    {
                        let own = if text.contains('%') { 15.0 } else { 18.0 };
                        if (size - own).abs() > f32::EPSILON {
                            problems.push(format!("{text:?} drawn smaller ({size})"));
                        }
                    }
                }
            }
            assert!(problems.is_empty(), "{lang:?}: {}", problems.join("\n"));
        }
    }
}
