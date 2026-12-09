//! The right side of the Monitors page: the monitor picked, adding one, the layout.

use crate::ids::DisplayKey;
use crate::settings::{Curve, Drag, Preset};
use crate::ui::action::Action;
use crate::ui::colors::{MUTED, SECTION};
use crate::ui::draw::item::{Item, Style};
use crate::ui::draw::shapes::{button, rect, text, text_in};
use crate::ui::pages::monitors::{SCALES_SHOWN, scales_of};
use crate::ui::state::UiState;
use crate::ui::widgets::{segmented, segmented_by};

/// The width of "Reset" beside the layout's title.
const RESET_W: f32 = 220.0;

/// The sizes shown before the PC says its own.
const STANDARD_SIZES: [(u32, u32); 5] = [
    (1920, 1080),
    (2560, 1440),
    (3840, 2160),
    (3440, 1440),
    (1440, 2560),
];

/// Add a monitor, layout, curve.
pub(super) fn build_monitor_options(
    s: &UiState,
    items: &mut Vec<Item>,
    rx: f32,
    rw: f32,
    mut y: f32,
    measure: &dyn Fn(&str) -> f32,
) -> f32 {
    let l = &s.texts;
    let scales = scales_of(s);
    // The scale the new monitor gets, beside the title: small choices on its right,
    // "Auto" first where the PC changes scales in place. With more than three, no
    // word before them (the title needs the room).
    let scales = &scales[..scales.len().min(SCALES_SHOWN)];
    let auto = s.can_auto && !scales.is_empty();
    let shown = scales.len() + usize::from(auto);
    let (sw, sgap) = if shown > 3 { (58.0, 5.0) } else { (76.0, 6.0) };
    let choices_w = shown as f32 * (sw + sgap);
    let label_w = if shown > 3 { 0.0 } else { 120.0 };
    if shown > 0 {
        if label_w > 0.0 {
            let label = l.t("headset-scale");
            items.push(text_in(
                label_w,
                text(rx + rw - choices_w - label_w, y, 17.0, false, MUTED, label),
            ));
        }
        let at = |i: usize| {
            rect(
                rx + rw - choices_w + sgap + i as f32 * (sw + sgap),
                y - 26.0,
                sw,
                36.0,
            )
        };
        if auto {
            let on = s.add_auto;
            let action = Action::AddAuto;
            let mut b = button(
                at(0),
                l.t("headset-scale-auto"),
                if on { Style::Selected } else { Style::Normal },
                (!on).then_some(action),
            );
            if let Item::Button { key, size, .. } = &mut b {
                *key = Some(action);
                *size = 15.0;
            }
            items.push(b);
        }
        for (i, &scale) in scales.iter().enumerate() {
            let r = at(i + usize::from(auto));
            let on = !(auto && s.add_auto) && s.add_scale == scale;
            let action = Action::AddScale(scale);
            // More than three: numbers alone, as the PC's window shows them.
            let label = if shown > 3 {
                scale.to_string()
            } else {
                l.f("headset-percent", &[("value", scale.into())])
            };
            let mut b = button(
                r,
                &label,
                if on { Style::Selected } else { Style::Normal },
                (!on).then_some(action),
            );
            if let Item::Button { key, size, .. } = &mut b {
                *key = Some(action);
                *size = if shown > 3 { 15.0 } else { 16.0 };
            }
            items.push(b);
        }
    }
    let title_room = if shown > 0 {
        rw - choices_w - label_w - 10.0
    } else {
        rw
    };
    items.push(text_in(
        title_room,
        text(rx, y, 21.0, false, MUTED, l.t("headset-add-monitor")),
    ));
    y += 18.0;
    // The sizes the PC offers (it says them when the headset connects), six at most.
    // None past the PC's monitors, or past what this headset shows at once of every
    // PC together.
    let max = s.limits.as_ref().map(|l| usize::from(l.virtual_max));
    let pc_full = max.is_some_and(|max| s.monitors.len() >= max);
    let headset_full = s.streams >= usize::from(s.streams_max);
    let full = s.host.is_none() || max.is_none() || pc_full || headset_full;
    let sizes: Vec<(u32, u32)> = match &s.limits {
        Some(l) if !l.sizes.is_empty() => {
            let mut sizes: Vec<(u32, u32)> = Vec::new();
            for m in &l.sizes {
                if !sizes.contains(&(m.w, m.h)) {
                    sizes.push((m.w, m.h));
                }
            }
            sizes.truncate(6);
            sizes
        }
        _ => STANDARD_SIZES.to_vec(),
    };
    let bw = (rw - 2.0 * 10.0) / 3.0;
    for (i, (width, height)) in sizes.iter().enumerate() {
        let label = format!("{width}×{height}");
        let r = rect(
            rx + (i % 3) as f32 * (bw + 10.0),
            y + (i / 3) as f32 * 58.0,
            bw,
            48.0,
        );
        let (style, action) = if full {
            (Style::Disabled, None)
        } else {
            (
                Style::Normal,
                Some(Action::Add {
                    width: *width,
                    height: *height,
                }),
            )
        };
        items.push(button(r, &label, style, action));
    }
    y += sizes.len().div_ceil(3) as f32 * 58.0 + 40.0;
    // Why none can be added, when it is a limit: the PC's, or this headset's (left of
    // "Reset", which comes next).
    let why = match max {
        Some(max) if pc_full => Some(text(
            rx,
            y - 22.0,
            18.0,
            false,
            MUTED,
            &l.f("headset-monitors-at-most", &[("count", max.into())]),
        )),
        _ if headset_full && s.host.is_some() => Some(text_in(
            rw - RESET_W - 16.0,
            text(
                rx,
                y - 22.0,
                18.0,
                false,
                MUTED,
                &l.f(
                    "headset-add-limit-together",
                    &[("count", s.streams_max.into())],
                ),
            ),
        )),
        _ => None,
    };
    if let Some(why) = why {
        items.push(why);
        y += 10.0;
    }

    let st = s.settings;
    // "Reset" beside the title: the arrangement as the layout makes it (asks again
    // first).
    let reset_w = RESET_W;
    let (label, style) = if s.confirm_reset {
        (l.t("headset-layout-reset-confirm"), Style::Armed)
    } else {
        (l.t("headset-layout-reset"), Style::Normal)
    };
    let mut b = button(
        rect(rx + rw - reset_w, y - 30.0, reset_w, 40.0),
        label,
        style,
        Some(Action::ResetArrangement),
    );
    if let Item::Button { size, .. } = &mut b {
        *size = size.min(17.0);
    }
    items.push(b);
    items.push(text_in(
        rw - reset_w - 16.0,
        text(rx, y, 21.0, true, SECTION, l.t("headset-layout")),
    ));
    // The title is drawn: the choices where `segmented` puts them under one.
    y += 48.0;
    let layouts = items.len();
    segmented(
        items,
        rx,
        rw,
        &mut y,
        "",
        vec![
            (
                l.t("headset-layout-around"),
                Action::Preset(Preset::Arc),
                st.preset == Preset::Arc,
                true,
            ),
            (
                l.t("headset-layout-wall"),
                Action::Preset(Preset::Wall),
                st.preset == Preset::Wall,
                true,
            ),
            (
                l.t("headset-layout-lying"),
                Action::Preset(Preset::Overhead),
                st.preset == Preset::Overhead,
                true,
            ),
        ],
    );
    // The chosen layout pressed again lays the monitors out by it anew, as choosing it
    // does (without going through another one first).
    for item in items.get_mut(layouts..).into_iter().flatten() {
        if let Item::Button {
            style: Style::Selected,
            action,
            ..
        } = item
        {
            *action = Some(Action::Preset(st.preset));
        }
    }
    segmented(
        items,
        rx,
        rw,
        &mut y,
        l.t("headset-curve"),
        vec![
            (
                l.t("headset-curve-flat"),
                Action::Curve(Curve::Flat),
                st.curve == Curve::Flat,
                true,
            ),
            (
                l.t("headset-curve-gentle"),
                Action::Curve(Curve::Gentle),
                st.curve == Curve::Gentle,
                s.curve_available,
            ),
            (
                l.t("headset-curve-strong"),
                Action::Curve(Curve::Strong),
                st.curve == Curve::Strong,
                s.curve_available,
            ),
        ],
    );
    // Two switches side by side.
    let half = (rw - 16.0) / 2.0;
    let mut y2 = y;
    segmented(
        items,
        rx,
        half,
        &mut y,
        l.t("headset-follow-head"),
        vec![
            (l.t("headset-off"), Action::Follow(false), !st.follow, true),
            (l.t("headset-on"), Action::Follow(true), st.follow, true),
        ],
    );
    segmented(
        items,
        rx + half + 16.0,
        half,
        &mut y2,
        l.t("headset-magnet"),
        vec![
            (l.t("headset-off"), Action::Magnet(false), !st.magnet, true),
            (l.t("headset-on"), Action::Magnet(true), st.magnet, true),
        ],
    );
    y = y.max(y2);
    // How a hand moves monitors: the one taken, the row it is the main monitor of, the
    // whole arrangement, or none ("Locked"). Four in a row, each as wide as its label
    // wants: four equal buttons are too narrow for the longest labels in some
    // languages, and a two by two grid does not fit under the other controls.
    let drag = [
        (
            l.t("headset-drag-one"),
            Action::Drag(Drag::One),
            !st.locked && st.drag == Drag::One,
        ),
        (
            l.t("headset-drag-row"),
            Action::Drag(Drag::Row),
            !st.locked && st.drag == Drag::Row,
        ),
        (
            l.t("headset-drag-all"),
            Action::Drag(Drag::All),
            !st.locked && st.drag == Drag::All,
        ),
        (l.t("headset-drag-locked"), Action::Lock(true), st.locked),
    ];
    let wanted: Vec<f32> = drag.iter().map(|d| measure(d.0) + 28.0).collect();
    segmented_by(
        items,
        rx,
        rw,
        &mut y,
        l.t("headset-drag"),
        drag.iter().map(|&(t, a, on)| (t, a, on, true)).collect(),
        Some(&wanted),
    );
    // The cinema screen can be picked before switching to cinema.
    if s.monitors.len() > 1 {
        let sizes: Vec<(DisplayKey, u32, u32)> = s
            .monitors
            .iter()
            .map(|m| (m.id, m.width, m.height))
            .collect();
        let shown = crate::layout::cinema_choice(&sizes, s.cinema_screen);
        let short = s.monitors.len() > 3;
        let labels: Vec<String> = s
            .monitors
            .iter()
            .map(|m| {
                if short {
                    m.label.clone()
                } else {
                    l.f("headset-monitor-n", &[("n", (&m.label).into())])
                }
            })
            .collect();
        let from = items.len();
        segmented(
            items,
            rx,
            rw,
            &mut y,
            l.t("headset-cinema-screen"),
            s.monitors
                .iter()
                .zip(&labels)
                .map(|(m, label)| {
                    (
                        label.as_str(),
                        Action::CinemaScreen(m.id),
                        shown == Some(m.id),
                        true,
                    )
                })
                .collect(),
        );
        // The monitors' names, as the PC calls them: shortened where long.
        for item in items.get_mut(from..).into_iter().flatten() {
            if let Item::Button { label, full, .. } = item {
                *full = Some(label.clone());
            }
        }
    }
    y
}
