//! The notes under the buttons: where they sit, that they fit and cover nothing.

use super::*;

/// The note drawn: its box, its point, whether it is above its button, its text
/// and that text's size.
fn note_of(p: &Panel) -> Option<(Rect, Option<f32>, bool, String, f32)> {
    p.items.iter().find_map(|i| match i {
        Item::Note {
            rect,
            tip,
            above,
            text,
            size,
            ..
        } => Some((*rect, *tip, *above, text.clone(), *size)),
        _ => None,
    })
}

/// Where the button standing for `key` is.
fn button_at(p: &Panel, key: Action) -> Rect {
    p.items
        .iter()
        .find_map(|i| match i {
            Item::Button {
                rect, key: Some(k), ..
            } if *k == key => Some(*rect),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no button for {key:?}"))
}

fn middle(r: Rect) -> (f32, f32) {
    (r.left() + r.width() / 2.0, r.top() + r.height() / 2.0)
}

/// The buttons a note at `r` covers, not being inside them.
fn covered_by(p: &Panel, r: Rect) -> Vec<String> {
    p.items
        .iter()
        .filter_map(|i| match i {
            Item::Button { rect: b, label, .. }
                if overlap(b, &r)
                    && !(b.left() <= r.left()
                        && b.right() >= r.right()
                        && b.top() <= r.top()
                        && b.bottom() >= r.bottom()) =>
            {
                Some(label.clone())
            }
            _ => None,
        })
        .collect()
}

/// A note sits right under the button it is about, its point at the button's
/// middle, where the space there is free; else in the nearest free space, never
/// over another control (the row below stays pressable); inside a tile that stands
/// for the other value since, which still takes its own press; where a button was
/// pressed after the button has gone; on the bottom line for a wait and where the
/// page has no button for it, above the error line.
#[test]
fn a_note_sits_under_its_button() {
    let texts = crate::lang::builtin("uk");
    let mut st = sample_state();
    let add = Action::Add {
        width: 2560,
        height: 1440,
    };
    st.note = Some(Note::done(Some(add), texts.t("headset-note-monitor-added")));
    let mut p = Panel::new();
    p.set_state(&st);
    let b = button_at(&p, add);
    let (r, _, _, text, size) = note_of(&p).expect("a note");
    assert_eq!(text, "Монітор додано");
    assert!(r.width() >= b.width());
    assert!(
        (size - NOTE_SIZE).abs() < f32::EPSILON,
        "drawn at its own size"
    );
    assert!(p.overflows().is_empty(), "{:?}", p.overflows());
    // The sizes below are not covered: pressing one adds it.
    assert_eq!(covered_by(&p, r), Vec::<String>::new());
    let below = Action::Add {
        width: 5120,
        height: 1440,
    };
    p.hover(Some(middle(button_at(&p, below))));
    assert_eq!(p.press(), Some(below));
    // Free space right under its button: there, with its point at the button.
    let tidy = Action::Tidy;
    st.note = Some(Note::done(Some(tidy), "Готово"));
    let mut p = Panel::new();
    p.set_state(&st);
    let b = button_at(&p, tidy);
    let (r, tip, above, ..) = note_of(&p).expect("a note");
    assert!(!above);
    assert!(
        (r.top() - (b.bottom() + NOTE_GAP)).abs() < 0.01,
        "{r:?} under {b:?}"
    );
    assert_eq!(tip, Some(middle(b).0));

    // The last row of the page: not over the rows above either.
    let cinema = Action::CinemaScreen(k(103));
    st.note = Some(Note::done(Some(cinema), "Готово"));
    let mut p = Panel::new();
    p.set_state(&st);
    let (r, ..) = note_of(&p).expect("a note");
    assert_eq!(covered_by(&p, r), Vec::<String>::new());
    assert!(p.overflows().is_empty(), "{:?}", p.overflows());

    // A tile pressed: it turns the sound to the PC, and then stands for turning
    // it back. The note covers its state line, under its title.
    let mut st = sample_state();
    st.tab = Tab::Quick;
    st.audio_wanted = false;
    st.note = Some(Note::done(
        Some(Action::SetAudio(false)),
        texts.t("headset-note-sound-pc"),
    ));
    let mut p = Panel::new();
    p.set_state(&st);
    let tile = button_at(&p, Action::SetAudio(true));
    let (r, tip, ..) = note_of(&p).expect("a note");
    assert_eq!(tip, None);
    assert!(r.left() > tile.left() && r.right() < tile.right());
    assert!(r.top() > tile.top() + 70.0 && r.bottom() < tile.bottom());
    p.hover(Some(middle(r)));
    assert_eq!(
        p.press(),
        Some(Action::SetAudio(true)),
        "the tile's own press"
    );

    // Monitor 2 removed: the note stays where its "×" was.
    let mut st = sample_state();
    st.selected = Some(k(102));
    let mut p = Panel::new();
    p.set_state(&st);
    let remove = Action::Remove(k(102));
    let cross = button_at(&p, remove);
    p.hover(Some(middle(cross)));
    assert_eq!(p.press(), Some(remove));
    st.monitors.retain(|m| m.id != k(102));
    st.selected = None;
    st.note = Some(Note::done(
        Some(remove),
        texts.t("headset-note-monitor-removed"),
    ));
    p.set_state(&st);
    // In the column where it was, over nothing that is there now.
    let (r, ..) = note_of(&p).expect("a note");
    assert!(
        r.top() > cross.top() && r.right() <= 624.5,
        "{r:?} by {cross:?}"
    );
    assert_eq!(covered_by(&p, r), Vec::<String>::new());

    // No button for it here: the bottom line, above the error line when there is
    // one.
    for (on, error, waiting) in [
        (None, None, false),
        (Some(Action::FindMouse), None, false),
        (
            None,
            Some("Не вдалося зберегти налаштування".to_owned()),
            false,
        ),
        (Some(add), None, true),
        (
            Some(add),
            Some("Не вдалося зберегти налаштування".to_owned()),
            true,
        ),
    ] {
        let mut st = sample_state();
        st.error.clone_from(&error);
        st.note = Some(if waiting {
            Note::waiting(on, &texts)
        } else {
            Note::failed(on, texts.t("headset-failure-not-on-displays"))
        });
        let mut p = Panel::new();
        p.set_state(&st);
        let (r, tip, ..) = note_of(&p).expect("a note");
        assert_eq!(tip, None);
        let bottom = if error.is_some() { 66.0 } else { 24.0 };
        assert!((r.bottom() - (HEIGHT as f32 - bottom)).abs() < 0.01);
        assert!(p.overflows().is_empty(), "{:?}", p.overflows());
    }
}

/// The longest notes, a failure with the PC's detail and a long "done", fit under
/// every button of every page, with and without the error line, in both languages
/// at their own size, in the longer pseudo-language made smaller: nothing peeks out
/// from under them, and the tabs and the error line stay in view (see
/// `Panel::under_the_note`). A wait and news without a button go on the bottom line
/// of every page, else the lowest free place, over nothing.
#[test]
fn notes_fit_under_every_button() {
    let mut problems = Vec::new();
    for lang in [
        crate::lang::builtin("uk"),
        crate::lang::builtin("en"),
        pseudo(),
    ] {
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
            pages.push(st.clone());
            st.error = Some(lang.t("headset-error-not-connected").to_owned());
            pages.push(st);
        }
        let mut offline = sample_state();
        offline.texts = lang.clone();
        offline.host = None;
        offline.ip_input = Some("192.168.100.200".into());
        pages.push(offline);
        let failed = Note {
            detail: Some("At most 6 monitors of 5120×1440 on this PC".into()),
            ..Note::failed(None, lang.t("headset-failure-bad-size"))
        };
        let done = Note::done(None, lang.t("headset-note-mic-ask"));
        let mut p = Panel::new();
        for page in pages {
            // On the bottom line, above the error line when there is one (or where
            // nothing is).
            let lowest = HEIGHT as f32 - if page.error.is_some() { 66.0 } else { 24.0 };
            for note in [Note::waiting(Some(Action::Tidy), &lang), done.clone()] {
                let mut st = page.clone();
                st.note = Some(note);
                p.set_state(&st);
                problems.extend(p.overflows());
                let (r, tip, ..) = note_of(&p).expect("a note");
                let bottom = (r.bottom() - lowest).abs() < 0.01;
                let top = (r.top() - NOTE_TOP).abs() < 0.01;
                let free = covered_by(&p, r).is_empty();
                if tip.is_some() || !(bottom || top || free) {
                    problems.push(format!("{:?}: not on the bottom line", page.tab));
                }
            }
            p.set_state(&page);
            let keys: Vec<Action> = p
                .items
                .iter()
                .filter_map(|i| match i {
                    // The header, the tabs and the parts of Settings: their news is
                    // never under them (a page changes, or the menu closes), it
                    // goes on the bottom line.
                    Item::Button { key, rect, .. }
                        if rect.top() > NOTE_TOP && !matches!(key, Some(Action::Tab(_))) =>
                    {
                        *key
                    }
                    _ => None,
                })
                .collect();
            assert!(!keys.is_empty());
            for on in keys {
                for note in [&failed, &done] {
                    let mut st = page.clone();
                    st.note = Some(Note {
                        on: Some(on),
                        ..note.clone()
                    });
                    p.set_state(&st);
                    for o in p.overflows() {
                        problems.push(format!("{:?}/{:?}/{on:?}: {o}", lang, page.tab));
                    }
                    let Some((r, ..)) = note_of(&p) else {
                        panic!("no note")
                    };
                    // Over no other control: inside a tile it stands for, or where
                    // nothing is. The densest parts of Settings have no free place
                    // as wide as a long note: there it goes over the bottom line.
                    let dense =
                        matches!(page.tab, Tab::Settings(Section::Look | Section::Controls));
                    let inside = |b: &Rect| {
                        b.left() <= r.left()
                            && b.right() >= r.right()
                            && b.top() <= r.top()
                            && b.bottom() >= r.bottom()
                    };
                    for i in &p.items {
                        if let Item::Button { rect: b, label, .. } = i
                            && overlap(b, &r)
                            && !inside(b)
                            && !dense
                        {
                            problems
                                .push(format!("{:?}/{on:?}: the note covers {label:?}", page.tab));
                        }
                    }
                    // The built-in languages are made smaller at most (in a narrow
                    // column), never cut short.
                    let whole = p.items.iter().all(|i| match i {
                        Item::Note { text, detail, .. } => {
                            **text == *note.text && detail.as_deref() == note.detail.as_deref()
                        }
                        _ => true,
                    });
                    if lang.lang().as_str() != "qps" && !whole {
                        problems.push(format!("{lang:?}/{on:?}: note cut short"));
                    }
                }
            }
        }
    }
    problems.dedup();
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
