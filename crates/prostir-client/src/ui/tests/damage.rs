//! Pointing at a button draws only its part again, and the wedges are hit where drawn.

use super::*;

/// Where two pictures `width` wide differ by more than `by`: none, or how many
/// bytes, by how much at most, and the box around them.
fn differ(a: &[u8], b: &[u8], width: u32, by: u8) -> Option<String> {
    assert_eq!(a.len(), b.len());
    let (mut n, mut most, mut bx) = (0, 0, (u32::MAX, u32::MAX, 0, 0));
    for (i, (x, y)) in a.iter().zip(b).enumerate() {
        if x.abs_diff(*y) > by {
            n += 1;
            most = most.max(x.abs_diff(*y));
            let px = (i / 4) as u32;
            let (cx, cy) = (px % width, px / width);
            bx = (bx.0.min(cx), bx.1.min(cy), bx.2.max(cx), bx.3.max(cy));
        }
    }
    (n > 0).then(|| format!("{n} bytes differ, by {most} at most, in {bx:?}"))
}

/// The whole picture with item `lit` pointed at, drawn at once.
fn drawn_whole(p: &mut Panel, lit: usize) -> Vec<u8> {
    let mut pixmap = Pixmap::new(p.pixmap.width(), p.pixmap.height()).unwrap();
    let items = std::mem::take(&mut p.items);
    p.paint(&mut Canvas::whole(&mut pixmap), &items, Some(lit));
    p.items = items;
    pixmap.take()
}

/// Pointing at a button (a tab, a monitor on the map with its whole name above,
/// the note, a sector of the palm menu) draws only its part again, and the picture
/// is the one drawing it whole with that button pointed at makes (a curved edge cut
/// at the part's edge is smoothed by at most one step otherwise); going back to a
/// button already pointed at draws nothing (copied) and changes only its part;
/// pointing at nothing gives back the picture with nothing pointed at, to the bit.
#[test]
fn pointing_draws_only_its_part_as_the_whole_would() {
    let mut monitors = sample_state();
    monitors.monitors[0].label = "DELL U2720Q a very long name".into();
    monitors.note = Some(Note::done(
        Some(Action::Preset(Preset::Wall)),
        "Розкладку змінено",
    ));
    let mut quick = sample_state();
    quick.tab = Tab::Quick;
    let mut pc = sample_state();
    pc.tab = Tab::Settings(Section::Pc);
    let mut checked = 0;
    for (wrist, st) in [
        (false, monitors),
        (false, quick),
        (false, pc),
        (true, sample_state()),
    ] {
        let mut p = if wrist { Panel::wrist() } else { Panel::new() };
        p.set_state(&st);
        let plain = p.render_if_dirty().unwrap().to_vec();
        assert_eq!(p.damage(), None, "drawn whole");
        let points: Vec<(usize, (f32, f32))> = p
            .items
            .iter()
            .enumerate()
            .filter_map(|(i, item)| match item {
                Item::Button { rect: r, .. } | Item::Note { rect: r, .. } => {
                    Some((i, (r.left() + r.width() / 2.0, r.top() + r.height() / 2.0)))
                }
                Item::Wedge { .. } => {
                    let b = item.bounds()?;
                    Some((i, (b.left() + b.width() / 2.0, b.top() + 30.0)))
                }
                _ => None,
            })
            .collect();
        let mut before: Option<usize> = None;
        for &(i, at) in &points {
            p.hover(Some(at));
            if p.hovered != Some(i) {
                continue;
            }
            let drawn = p.render_if_dirty().expect("another button").to_vec();
            let whole = drawn_whole(&mut p, i);
            let w = p.pixmap.width();
            let what = match &p.items[i] {
                Item::Button { label, rect, .. } => format!("{label:?} {rect:?}"),
                Item::Note { rect, .. } => format!("note {rect:?}"),
                _ => String::new(),
            };
            assert_eq!(
                differ(&drawn, &whole, w, 0),
                None,
                "item {i} {what} {:?} of {:?}",
                p.damage(),
                st.tab
            );
            // The parts of the one pointed at before and of this one, not the whole
            // picture (the two may be far apart: the box around both).
            let damage = p.damage().expect("parts");
            assert!(!damage.is_empty());
            if let Some(b) = before {
                // Back to the one before: its kept copies.
                let at = points.iter().find(|(j, _)| *j == b).unwrap().1;
                p.hover(Some(at));
                let back = p.render_if_dirty().unwrap().to_vec();
                assert_eq!(differ(&back, &drawn_whole(&mut p, b), w, 0), None);
                p.hover(Some(points.iter().find(|(j, _)| *j == i).unwrap().1));
                let again = p.render_if_dirty().unwrap().to_vec();
                assert_eq!(differ(&again, &drawn, w, 0), None);
            }
            before = Some(i);
            checked += 1;
        }
        p.hover(None);
        let w = p.pixmap.width();
        let none = p.render_if_dirty().unwrap().to_vec();
        assert_eq!(differ(&none, &plain, w, 0), None);

        assert!(p.render_if_dirty().is_none(), "nothing changed");
    }
    assert!(checked > 60, "{checked} buttons");
}

/// Every page and state, in both languages, without text that does not fit.
#[test]
fn wedges_are_hit_where_drawn() {
    let w = Item::Wedge {
        cx: 0.0,
        cy: 0.0,
        r0: 10.0,
        r1: 20.0,
        a0: std::f32::consts::TAU - 0.5,
        a1: std::f32::consts::TAU + 0.5,
        label: String::new(),
        size: 10.0,
        style: Style::Normal,
        action: None,
    };
    // Straight up, a little left and right of it; not in the middle or below.
    assert!(w.wedge_contains(0.0, -15.0));
    assert!(w.wedge_contains(3.0, -15.0));
    assert!(w.wedge_contains(-3.0, -15.0));
    assert!(!w.wedge_contains(0.0, -5.0));
    assert!(!w.wedge_contains(0.0, 15.0));
}
