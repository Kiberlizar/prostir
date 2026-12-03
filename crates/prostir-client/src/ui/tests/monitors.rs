//! The Monitors page: the PC's own displays, the scales and the names on the map.

use super::*;

/// A display's row: its name, "Shown" (its action where pressable, its style) and
/// "Hidden".
type Row = (String, Option<Action>, Style, Option<Action>, Style);

/// The switches of the PC's own displays, a row each for those that have one.
fn physical_rows(s: &UiState) -> Vec<Row> {
    let items = Panel::new().build(s);
    s.physical
        .iter()
        .filter_map(|d| {
            let of = |on: bool| {
                items.iter().find_map(|i| match i {
                    Item::Button {
                        key: Some(Action::ShowPhysical(k, o)),
                        action,
                        style,
                        ..
                    } if *k == d.id && *o == on => Some((*action, *style)),
                    _ => None,
                })
            };
            let (show, show_style) = of(true)?;
            let (hide, hide_style) = of(false).expect("both halves of the switch");
            Some((d.name.clone(), show, show_style, hide, hide_style))
        })
        .collect()
}

/// Every connected display of the PC has its switch, named as the PC names it, its
/// connector under; one not connected says so, without a switch; with as many
/// shown as the PC allows, the others' "Shown" waits, saying why; none at all: no
/// switches.
#[test]
fn every_pc_display_has_its_switch() {
    let says = |s: &UiState, what: &str| {
        Panel::new()
            .build(s)
            .iter()
            .any(|i| matches!(i, Item::Text { text, .. } if text == what))
    };
    let mut s = sample_state();
    s.tab = Tab::Monitors;
    let rows = physical_rows(&s);
    assert_eq!(
        rows,
        [(
            "DELL U2720Q".into(),
            None,
            Style::Selected,
            Some(Action::ShowPhysical(k(117), false)),
            Style::Normal
        ),]
    );
    assert!(says(&s, "Екран ноутбука"));
    assert!(says(&s, "eDP-1 · не підключено"));
    assert!(says(&s, "HDMI-A-1"));
    // The laptop's lid opened, the PC allowing one: its "Shown" waits.
    s.physical[0].connected = true;
    let rows = physical_rows(&s);
    assert_eq!((rows[0].1, rows[0].2), (None, Style::Disabled));
    assert!(says(&s, "eDP-1 · досягнуто межі ПК"));
    // Allowing two: it can be shown.
    s.limits.as_mut().unwrap().physical_max = 2;
    let rows = physical_rows(&s);
    assert_eq!(rows[0].1, Some(Action::ShowPhysical(k(100), true)));
    s.physical.clear();
    assert!(!says(
        &s,
        crate::lang::builtin("uk").t("headset-pc-displays")
    ));
}

/// A display of the PC shown and then disconnected (the laptop's lid closed) keeps
/// its switch, so it can still be hidden; "Shown" stays as it is.
#[test]
fn a_disconnected_pc_display_left_shown_can_be_hidden() {
    let mut s = sample_state();
    s.tab = Tab::Monitors;
    s.physical[0].shown = true;
    let rows = physical_rows(&s);
    assert_eq!(
        rows[0],
        (
            "Екран ноутбука".into(),
            None,
            Style::Selected,
            Some(Action::ShowPhysical(k(100), false)),
            Style::Normal
        )
    );
}

/// More displays of the PC than fit above "Line up": a page at a time, the pages
/// turned beside the title, round; every one of them can be switched on some page.
#[test]
fn every_pc_display_can_be_switched_page_by_page() {
    let mut s = sample_state();
    s.tab = Tab::Monitors;
    s.selected = Some(k(102));
    s.physical = (0..7)
        .map(|n| PhysicalEntry {
            id: k(200 + n),
            name: format!("DP-{n}"),
            connector: None,
            shown: false,
            connected: true,
        })
        .collect();
    let mut switched = std::collections::BTreeSet::new();
    let mut pages = 0;
    for page in 0..4 {
        s.physical_page = page;
        let items = Panel::new().build(&s);
        let turns: Vec<Action> = items
            .iter()
            .filter_map(|i| match i {
                Item::Button {
                    action: Some(a @ Action::PhysicalPage(_)),
                    ..
                } => Some(*a),
                _ => None,
            })
            .collect();
        assert_eq!(turns.len(), 2, "back and on");
        for i in &items {
            if let Item::Button {
                key: Some(Action::ShowPhysical(id, true)),
                ..
            } = i
            {
                switched.insert(*id);
            }
        }
        pages += 1;
        let mut p = Panel::new();
        p.set_state(&s);
        assert!(p.overflows().is_empty(), "{:?}", p.overflows());
    }
    assert_eq!(switched.len(), 7, "after {pages} pages");
}

/// The scale: of a monitor picked, where the PC makes monitors at its scales,
/// its own highlighted; for a monitor added, the one chosen; none where the PC has
/// one scale or does not name the capability.
#[test]
fn scales_where_the_pc_makes_them() {
    let scales = |s: &UiState| -> Vec<(Action, Style)> {
        Panel::new()
            .build(s)
            .into_iter()
            .filter_map(|i| match i {
                Item::Button {
                    key: Some(a @ (Action::SetScale(..) | Action::AddScale(_))),
                    style,
                    ..
                } => Some((a, style)),
                _ => None,
            })
            .collect()
    };
    let mut s = sample_state();
    s.tab = Tab::Monitors;
    s.selected = Some(k(102));
    s.monitors[1].scale = 125;
    s.add_scale = 150;
    let all = scales(&s);
    assert_eq!(all.len(), 6, "{all:?}");
    assert!(all.contains(&(Action::AddScale(150), Style::Selected)));
    assert!(all.contains(&(Action::AddScale(100), Style::Normal)));
    assert!(all.contains(&(Action::SetScale(k(102), 125), Style::Selected)));
    assert!(all.contains(&(Action::SetScale(k(102), 150), Style::Normal)));
    s.can_scale = false;
    assert!(scales(&s).is_empty());
    s.can_scale = true;
    s.limits.as_mut().unwrap().scales = vec![100];
    assert!(scales(&s).is_empty());
}

/// Where the PC changes scales in place: "Auto" before the five scales, for the
/// monitor picked and for one added. In Auto, the scale chosen shows and can be
/// pressed to keep it; a monitor added in Auto has no scale picked.
#[test]
fn auto_before_the_scales() {
    let buttons = |s: &UiState| -> Vec<(Action, Style, Option<Action>)> {
        Panel::new()
            .build(s)
            .into_iter()
            .filter_map(|i| match i {
                Item::Button {
                    key:
                        Some(
                            a @ (Action::SetScale(..)
                            | Action::AddScale(_)
                            | Action::ScaleAuto(_)
                            | Action::AddAuto),
                        ),
                    style,
                    action,
                    ..
                } => Some((a, style, action)),
                _ => None,
            })
            .collect()
    };
    let mut s = sample_state();
    s.tab = Tab::Monitors;
    s.selected = Some(k(102));
    s.monitors[1].scale = 125;
    s.limits.as_mut().unwrap().scales = vec![100, 125, 150, 175, 200];
    s.can_auto = true;
    s.add_auto = true;
    s.auto = vec![k(102)];
    let all = buttons(&s);
    assert_eq!(all.len(), 12, "{all:?}");
    assert!(all.contains(&(Action::ScaleAuto(k(102)), Style::Selected, None)));
    let chosen = Action::SetScale(k(102), 125);
    assert!(all.contains(&(chosen, Style::TabOn, Some(chosen))));
    assert!(all.contains(&(Action::AddAuto, Style::Selected, None)));
    let added = Action::AddScale(100);
    assert!(all.contains(&(added, Style::Normal, Some(added))));
    // Not in Auto: its scale picked, Auto there to press.
    s.auto.clear();
    s.add_auto = false;
    let all = buttons(&s);
    let auto = Action::ScaleAuto(k(102));
    assert!(all.contains(&(auto, Style::Normal, Some(auto))));
    assert!(all.contains(&(chosen, Style::Selected, None)));
    assert!(all.contains(&(Action::AddScale(100), Style::Selected, None)));
    // Nothing of Auto where the PC cannot.
    s.can_auto = false;
    assert!(
        buttons(&s)
            .iter()
            .all(|(a, ..)| !matches!(a, Action::ScaleAuto(_) | Action::AddAuto))
    );
}

/// The PC names the monitors ("Selftest 2", or much longer): on the map each name
/// is centred on its tile, smaller where it does not fit, then shortened with an
/// ellipsis by whole letters; never past its tile. Picked, the monitor's name shows
/// in full under the map. In every language, the longer pseudo-language too.
#[test]
fn monitor_names_fit_their_tiles() {
    let names = [
        "Selftest 2",
        "Selftest monitor with a much longer name 1",
        "Монітор із дуже довгою назвою на ПК 3",
        "Pre\u{301}sentation wall-12",
    ];
    for lang in [
        crate::lang::builtin("uk"),
        crate::lang::builtin("en"),
        pseudo(),
    ] {
        let mut st = sample_state();
        st.texts = lang;
        st.tab = Tab::Monitors;
        for (m, name) in st.monitors.iter_mut().zip(names) {
            m.label = name.into();
        }
        // One not placed in view: on the row of small buttons under the map.
        st.monitors[2].seen = None;
        st.monitors[2].label = names[3].into();
        st.selected = Some(st.monitors[1].id);
        let mut p = Panel::new();
        p.set_state(&st);
        assert_eq!(p.overflows(), Vec::<String>::new(), "{:?}", st.texts);
        let tiles: Vec<(Rect, String, f32)> = p
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Button {
                    rect,
                    label,
                    size,
                    full: Some(_),
                    action: Some(Action::SelectMonitor(_)),
                    ..
                } => Some((*rect, label.clone(), *size)),
                _ => None,
            })
            .collect();
        assert_eq!(tiles.len(), 3);
        for (r, label, size) in &tiles {
            assert!(!label.is_empty(), "something of it shows");
            let w = p.text_width(label, *size, true);
            assert!(w <= r.width() - 16.0 + 0.5, "{label:?} fits its tile");
            let whole = names.contains(&label.as_str());
            assert!(
                whole || label.contains('…'),
                "{label:?}: whole or shortened"
            );
        }
        // The short one whole, the long ones shortened.
        assert!(tiles.iter().any(|t| t.1 == names[0]));
        assert!(
            tiles
                .iter()
                .any(|t| t.1.starts_with("Selftest") && t.1.contains('…'))
        );
        assert!(
            tiles
                .iter()
                .any(|t| t.1.contains('…') && t.1.ends_with(" 1")),
            "the ending that tells it apart"
        );
        // Pointed at, a shortened one shows its name whole above it.
        let (r, _, _) = tiles.iter().find(|t| t.1.contains('…')).unwrap();
        let (cx, above) = (
            (r.left() + r.width() / 2.0) as usize,
            (r.top() - 25.0) as usize,
        );
        let at = |px: &[u8]| px[(above * WIDTH as usize + cx) * 4..][..4].to_vec();
        let plain = at(p.render_if_dirty().unwrap());
        p.hover(Some((cx as f32, r.top() + r.height() / 2.0)));
        let pointed = at(p.render_if_dirty().unwrap());
        assert_ne!(plain, pointed, "its whole name over the map");
    }
}
