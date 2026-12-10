//! Nothing of any page runs out of its place, in any language.

use super::*;

/// Every state `nothing_overflows` looks at, each with a name that says which: its
/// language, its page and what is different in it. The golden test draws the same.
pub(super) fn overflow_states() -> Vec<(String, UiState)> {
    overflow_states_in(golden_languages())
}

/// The same in each of `languages`.
pub(super) fn overflow_states_in(languages: Vec<Texts>) -> Vec<(String, UiState)> {
    let mut states: Vec<(String, UiState)> = Vec::new();
    for lang in languages {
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
        for (name, code, typed, failed, busy) in [
            (
                "shows",
                Some("482 913".to_owned()),
                String::new(),
                false,
                false,
            ),
            ("typed-failed", None, "4829".to_owned(), true, false),
            ("busy", None, String::new(), false, true),
        ] {
            let mut pairing = sample_state();
            pairing.texts = lang.clone();
            pairing.pairing = Some(PairingView {
                host: "workstation".into(),
                code,
                typed,
                failed,
                busy,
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
    let states: Vec<UiState> = overflow_states_in(every_language())
        .into_iter()
        .map(|(_, st)| st)
        .collect();
    let mut problems = Vec::new();
    for st in &states {
        let mut p = Panel::new();
        p.set_state(st);
        for o in p.overflows() {
            problems.push(format!("{:?}/{:?}: {o}", st.texts, st.tab));
        }
        // The languages the authors write fit as they are: nothing of theirs is drawn
        // smaller. Another language may be: the menu makes a text that is too long
        // smaller, down to a limit, and only what still does not fit is a problem.
        if matches!(st.texts.lang().as_str(), "en" | "uk") {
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
    for lang in every_language() {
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
            // The languages the authors write fit as they are: the battery, the date
            // and "Menu" at their own sizes (the 12-hour clock is made smaller to fit
            // in any language, and so are the sectors' labels).
            if matches!(lang.lang().as_str(), "en" | "uk") {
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

/// Every built-in language is in the menu's list of languages, named in itself, and the
/// page that lists them (every page of it) fits in each language.
#[test]
fn every_built_in_language_is_listed_and_the_list_fits() {
    let known: Vec<crate::lang::Known> = crate::lang::BUILTIN
        .iter()
        .map(|(code, _)| {
            let texts = crate::lang::builtin(code);
            crate::lang::Known {
                lang: texts.lang(),
                name: texts.t(prostir_lang::NAME_ID).to_owned(),
            }
        })
        .collect();
    let codes: Vec<&str> = known.iter().map(|k| k.lang.as_str()).collect();
    let files: Vec<&str> = crate::lang::BUILTIN.iter().map(|(code, _)| *code).collect();
    assert_eq!(codes, files);
    assert!(
        known.iter().all(|k| k.name != k.lang.as_str()),
        "a language that does not name itself: {known:?}"
    );
    let mut problems = Vec::new();
    for lang in every_language() {
        for page in 0..3 {
            let mut st = sample_state();
            st.texts = lang.clone();
            st.tab = Tab::Settings(Section::Language);
            st.languages = known.clone().into();
            st.language_page = page;
            let mut p = Panel::new();
            p.set_state(&st);
            for o in p.overflows() {
                problems.push(format!("{:?}/language page {page}: {o}", st.texts));
            }
        }
    }
    problems.dedup();
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// A language whose file names its translators: the credit on the Help page fits, even
/// with as many names as the file may carry, each as long as a name may be.
#[test]
fn the_translators_credit_fits_the_help_page() {
    let names = |n: usize, len: usize| {
        (0..n)
            .map(|i| format!("{i:0>len$}"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let mut problems = Vec::new();
    for (count, len) in [
        (1, 12),
        (3, 24),
        (
            prostir_lang::credit::NAMES_MAX,
            prostir_lang::credit::NAME_MAX,
        ),
    ] {
        let credited: &'static str = Box::leak(
            format!(
                "# Translators: {}\n{}",
                names(count, len),
                prostir_lang::builtin("uk").expect("a built-in language")
            )
            .into_boxed_str(),
        );
        let mut loader =
            crate::lang::Loader::with(&[crate::lang::BUILTIN[0], ("uk", credited)], Vec::new());
        #[expect(clippy::disallowed_methods, reason = "built-in files only, in a test")]
        let texts = loader.load(crate::lang::Lang::new("uk").expect("a code"));
        assert!(
            texts.credit().is_some(),
            "the names of the file are not credited"
        );
        for lang in [texts, crate::lang::builtin("en")] {
            let mut st = sample_state();
            st.texts = lang.clone();
            st.tab = Tab::Settings(Section::Help);
            let mut p = Panel::new();
            p.set_state(&st);
            for o in p.overflows() {
                problems.push(format!("{count} names of {len}: {o}"));
            }
            // The credit is on the page, whole: the names are in what is drawn.
            if lang.credit().is_some() {
                let drawn: String = p
                    .items
                    .iter()
                    .filter_map(|i| match i {
                        Item::Text { text, .. } => Some(text.as_str()),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
                    .join(" ");
                let last = format!("{:0>len$}", count - 1);
                if !drawn.contains(&last) {
                    problems.push(format!("{count} names of {len}: the credit is not drawn"));
                }
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// What the checks of a language file take for a letter the headset's font has is what
/// the font the menu draws with really has: the checks read the font's table of
/// characters themselves, and this holds that reading to the font library's, for
/// every character of the Basic Multilingual Plane, in both weights.
#[test]
fn the_checks_read_the_font_as_the_menu_does() {
    for (name, bytes) in [
        (
            "NotoSans-Regular",
            &include_bytes!("../../../assets/NotoSans-Regular.ttf")[..],
        ),
        (
            "NotoSans-Medium",
            &include_bytes!("../../../assets/NotoSans-Medium.ttf")[..],
        ),
    ] {
        let ours = prostir_lang::font::Coverage::from_font(bytes).expect("a font");
        let theirs =
            fontdue::Font::from_bytes(bytes, fontdue::FontSettings::default()).expect("a font");
        let mut differ = Vec::new();
        for code in 0x20u32..=0xFFFF {
            let Some(c) = char::from_u32(code) else {
                continue;
            };
            if ours.covers(c) != (theirs.lookup_glyph_index(c) != 0) {
                differ.push(format!("U+{code:04X}"));
            }
        }
        assert!(
            differ.is_empty(),
            "{name}: the checks and the menu disagree about {} characters, among them {:?}",
            differ.len(),
            &differ[..differ.len().min(10)]
        );
        // And the letters the languages written so far need are there.
        for c in
            "aZ\u{e9}\u{f1}\u{142}\u{17c}\u{43f}\u{456}\u{491}\u{3a9}\u{a0}\u{201c}\u{2026}".chars()
        {
            assert!(ours.covers(c), "{name}: no glyph for {c:?}");
        }
    }
}
