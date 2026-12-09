//! The groups of the golden test: the pages, the wrist menu, pointing and the pictures of the layers.

use super::states::{golden_states, note_states, wrist_states};
use super::*;

/// The kinds of buttons, notes and shapes that `p` draws, added to `kinds`.
fn add_kinds(p: &Panel, kinds: &mut std::collections::BTreeSet<String>) {
    for item in &p.items {
        let kind = match item {
            Item::Button { style, .. } | Item::Wedge { style, .. } => format!("{style:?}"),
            Item::Note { kind, .. } => format!("note {kind:?}"),
            Item::Panel(_) => "Panel".to_owned(),
            Item::Box(..) => "Box".to_owned(),
            Item::Dot { .. } => "Dot".to_owned(),
            Item::Text { .. } => "Text".to_owned(),
        };
        kinds.insert(kind);
    }
}

/// The menu in each of the states: its items, and its picture whole. The pages that
/// are only another page with an error line, and those with a note, are drawn at
/// their items (and the note's own part of the picture): their picture is the
/// page's, the error line's and the note's.
pub(super) fn golden_pages(seen: &mut Seen) -> std::collections::BTreeSet<String> {
    let mut kinds = std::collections::BTreeSet::new();
    // One panel for each language, as the headset has one: what it drew before is no
    // part of what it draws.
    let mut panels: BTreeMap<String, Panel> = BTreeMap::new();
    for (name, st) in golden_states() {
        let p = panels
            .entry(st.texts.lang().as_str().to_owned())
            .or_default();
        p.set_state(&st);
        let items = debug_hash(&p.items);
        if name.contains("/error-") {
            seen.add(&format!("page/{name}"), format!("items={items}"));
        } else {
            p.render_if_dirty();
            seen.add(
                &format!("page/{name}"),
                format!("pixels={} items={items}", pixels_hash(p.pixels())),
            );
        }
        add_kinds(p, &mut kinds);
    }
    for (name, st) in note_states() {
        let p = panels
            .entry(st.texts.lang().as_str().to_owned())
            .or_default();
        p.set_state(&st);
        let items = debug_hash(&p.items);
        // Where the note is, with its point, and a margin.
        let (w, h) = (p.pixmap.width(), p.pixmap.height());
        let area = p.items.iter().rev().find_map(|i| match i {
            Item::Note { rect, .. } => Area::around(*rect, NOTE_GAP + 8.0, w, h),
            _ => None,
        });
        let part = area.map_or_else(String::new, |area| {
            p.draw_part(area, None);
            pixels_hash(&p.scratch)
        });
        seen.add(
            &format!("page/{name}"),
            format!("note={part} items={items}"),
        );
        add_kinds(p, &mut kinds);
    }
    kinds
}

/// The wrist menu in each state, and pointed at in each sector.
pub(super) fn golden_wrist(seen: &mut Seen) -> std::collections::BTreeSet<String> {
    let mut kinds = std::collections::BTreeSet::new();
    for (name, st) in wrist_states() {
        let mut p = Panel::wrist();
        p.set_state(&st);
        p.render_if_dirty();
        let items = debug_hash(&p.items);
        seen.add(
            &format!("wrist/{name}"),
            format!("pixels={} items={items}", pixels_hash(p.pixels())),
        );
        seen.add(
            &format!("wrist-pointing/{name}"),
            pointing(&mut p, &mut kinds),
        );
        add_kinds(&p, &mut kinds);
    }
    kinds
}

/// The points `pointing` aims at: the middle of each button and note, a little
/// below the top of each wedge's box.
fn aimed_at(p: &Panel) -> Vec<(usize, (f32, f32))> {
    p.items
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
        .collect()
}

/// The panel pointed at each of its items in turn, then at nothing: what each point
/// answers (the action, and what a press makes of it) and which part of the picture
/// is drawn again, with its pixels, hashed together.
fn pointing(p: &mut Panel, kinds: &mut std::collections::BTreeSet<String>) -> String {
    let mut h = Hash::new();
    p.render_if_dirty();
    for (i, at) in aimed_at(p) {
        p.hover(Some(at));
        h.debug(&(i, p.hovered, p.hovered_action()));
        match p.hovered.and_then(|i| p.items.get(i)) {
            Some(Item::Button { style, .. }) => {
                kinds.insert(format!("hover {style:?}"));
            }
            Some(Item::Wedge { .. }) => {
                kinds.insert("hover Wedge".to_owned());
            }
            Some(Item::Note { .. }) => {
                kinds.insert("hover Note".to_owned());
            }
            _ => {}
        }
        if let Some(Item::Button {
            label,
            full: Some(full),
            ..
        }) = p.hovered.and_then(|i| p.items.get(i))
            && label != full
        {
            kinds.insert("hover Tip".to_owned());
        }
        let width = p.pixmap.width();
        if p.render_if_dirty().is_some() {
            let damage = p.damage();
            h.debug(&damage);
            h.bytes(part_hash(p.pixels(), width, damage).as_bytes());
        }
        h.debug(&p.press());
    }
    p.hover(None);
    p.render_if_dirty();
    h.bytes(pixels_hash(p.pixels()).as_bytes());
    h.done()
}

/// What is under points across the whole picture, and just either side of the edge
/// of each button and note.
fn hits(p: &mut Panel) -> String {
    let (w, h) = (p.pixmap.width() as f32, p.pixmap.height() as f32);
    let mut hash = Hash::new();
    let mut at = |p: &mut Panel, x: f32, y: f32| {
        p.hover(Some((x, y)));
        hash.debug(&(p.hovered, p.hovered_action()));
    };
    let mut y = 0.0;
    while y < h {
        let mut x = 0.0;
        while x < w {
            at(p, x, y);
            x += 20.0;
        }
        y += 20.0;
    }
    let rects: Vec<Rect> = p
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Button { rect, .. } | Item::Note { rect, .. } => Some(*rect),
            _ => None,
        })
        .collect();
    for r in rects {
        let (cx, cy) = (r.left() + r.width() / 2.0, r.top() + r.height() / 2.0);
        for d in [-0.5, 0.5] {
            at(p, r.left() + d, cy);
            at(p, r.right() + d, cy);
            at(p, cx, r.top() + d);
            at(p, cx, r.bottom() + d);
        }
    }
    hash.done()
}

/// The menu pointed at, in the pages of both languages: where each point of the
/// picture leads and which parts are drawn again.
pub(super) fn golden_pointing(seen: &mut Seen) -> std::collections::BTreeSet<String> {
    let mut kinds = std::collections::BTreeSet::new();
    // The changes of a page that bring other buttons: a monitor picked, a question
    // asked, a long list.
    let changes = [
        "/asking",
        "uk/Monitors/six-monitors",
        "Paired)/five-paired",
        "picked",
        "recovering",
        "not-shown",
        "paused",
        "places",
        "cinema",
        "profile-",
        "forgetting",
        "seven-displays",
    ];
    for (name, st) in golden_states() {
        let code = st.texts.lang().as_str().to_owned();
        if code == "qps" || name.contains("/error-") {
            continue;
        }
        let mut p = Panel::new();
        p.set_state(&st);
        let hit = hits(&mut p);
        // Drawn again as it is pointed at: the page of each tab and the other
        // pages, and in Ukrainian each of the changes that bring other buttons.
        if name.matches('/').count() <= 1
            || (name.starts_with("uk/") && changes.iter().any(|c| name.contains(c)))
        {
            let pointed = pointing(&mut p, &mut kinds);
            seen.add(
                &format!("pointing/{name}"),
                format!("pointed={pointed} hits={hit}"),
            );
        } else {
            seen.add(&format!("pointing/{name}"), format!("hits={hit}"));
        }
    }
    // A name shortened on its button, a note over a button, the pressed button's
    // place kept for the note after the button has gone.
    let mut monitors = sample_state();
    monitors.monitors[0].label = "DELL U2720Q a very long name".into();
    monitors.note = Some(Note::done(
        Some(Action::Preset(Preset::Wall)),
        "Розкладку змінено",
    ));
    let mut p = Panel::new();
    p.set_state(&monitors);
    seen.add("pointing/long-name-and-note", pointing(&mut p, &mut kinds));
    let mut st = sample_state();
    st.selected = Some(k(102));
    let mut p = Panel::new();
    p.set_state(&st);
    let remove = Action::Remove(k(102));
    let at = p
        .items
        .iter()
        .find_map(|i| match i {
            Item::Button {
                rect,
                key: Some(key),
                ..
            } if *key == remove => Some((rect.left() + 1.0, rect.top() + 1.0)),
            _ => None,
        })
        .expect("the button");
    p.hover(Some(at));
    let pressed = p.press();
    st.monitors.retain(|m| m.id != k(102));
    st.selected = None;
    st.note = Some(Note::done(Some(remove), "Монітор прибрано"));
    p.set_state(&st);
    p.render_if_dirty();
    seen.add(
        "pointing/pressed-then-gone",
        format!(
            "{pressed:?} pixels={} items={}",
            pixels_hash(p.pixels()),
            debug_hash(&p.items)
        ),
    );
    kinds
}

/// The pictures of the layers made apart from the menu's: the buttons, the
/// placeholders, the toasts, the pointer.
pub(super) fn golden_images(seen: &mut Seen) {
    let mut p = Panel::new();
    let labels = [
        "OK",
        "Меню",
        "A long label that has to be made smaller to fit its pill",
        "Дуже довга назва монітора, що не вміщається в кнопку",
    ];
    for (n, label) in labels.iter().enumerate() {
        for (w, h) in [(256, 64), (512, 96), (160, 160)] {
            for lit in [false, true] {
                let image = p.pill_image(label, w, h, lit);
                seen.add(
                    &format!("pill/{n}/{w}x{h}/{}", if lit { "lit" } else { "plain" }),
                    pixels_hash(&image),
                );
            }
        }
    }
    for label in ["Adding a monitor…", "Додаємо монітор…", "A"] {
        for (w, h) in [(1024, 288), (1024, 576), (576, 1024), (64, 64)] {
            let image = p.placeholder_image(label, w, h);
            seen.add(
                &format!("placeholder/{label}/{w}x{h}").replace(' ', "-"),
                pixels_hash(&image),
            );
        }
    }
    let messages = [
        "Saved",
        "Профіль збережено",
        "A message that is long enough to need two lines in the toast",
        "Повідомлення, настільки довге, що йому потрібні два рядки в сповіщенні, і ще трохи, щоб кінець обрізався",
        "Averyveryveryveryveryveryverylongwordwithoutanyspacesatalltofitinthetoast",
    ];
    for (n, message) in messages.iter().enumerate() {
        for (w, h) in [(768, 96), (1024, 128)] {
            let image = p.toast_image(message, w, h);
            seen.add(&format!("toast/{n}/{w}x{h}"), pixels_hash(&image));
            let mut pill = toast_pill(w, h);
            seen.add(&format!("toast-pill/{w}x{h}"), pixels_hash(pill.data()));
            p.write_line(&mut pill, message);
            seen.add(&format!("toast-line/{n}/{w}x{h}"), pixels_hash(pill.data()));
        }
    }
    for size in [8, 16, 32, 64] {
        seen.add(&format!("cursor/{size}"), pixels_hash(&cursor_image(size)));
    }
    for size in [48, 64, 96, 128] {
        for hovered in [false, true] {
            let image = menu_button_image(size, hovered);
            seen.add(
                &format!(
                    "menu-button/{size}/{}",
                    if hovered { "hovered" } else { "plain" }
                ),
                pixels_hash(&image),
            );
        }
    }
}
