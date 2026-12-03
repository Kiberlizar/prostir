//! "For development" and "Hands (trial)", in the preview build only.

use prostir_proto::Codec;

use crate::clarity::{Filter, MonitorSize};
use crate::ui::action::Action;
use crate::ui::colors::MUTED;
use crate::ui::draw::item::{Item, Style};
use crate::ui::draw::shapes::{button, rect, text};
use crate::ui::pages::Wrap;
use crate::ui::state::DEV_HANDS_PAGES;
use crate::ui::state::{DevHands, DevView, EncodingChange, UiState};
use crate::ui::widgets::{beside_pager, segmented_rows};
use crate::ui::widgets::{pager, segmented};

/// "Hands (trial)" (the preview build): monitors touched and clicked and how a hand
/// takes one, how the hands and the effects look, the input recorded, `feel.txt`.
pub(in crate::ui) fn build_dev_hands(
    s: &UiState,
    v: DevHands,
    items: &mut Vec<Item>,
    x: f32,
    w: f32,
    y: f32,
    wrap: Wrap<'_>,
) {
    let l = &s.texts;
    let t = v.trial;
    let page = usize::from(v.page) % DEV_HANDS_PAGES;
    // Two pages: it does not fit in one.
    pager(
        items,
        l,
        (x + w, y - 7.0),
        (page, DEV_HANDS_PAGES),
        Action::DevHandsPage,
    );
    if page == 0 {
        dev_hands_monitors(s, t, items, x, w, y, wrap);
    } else {
        dev_hands_look(s, v, items, x, w, y, wrap);
    }
}

/// "Hands (trial)", its first page: monitors touched and clicked, how a hand takes
/// one and how it moves in the hand.
fn dev_hands_monitors(
    s: &UiState,
    t: crate::interaction::trial::Trial,
    items: &mut Vec<Item>,
    x: f32,
    w: f32,
    mut y: f32,
    wrap: Wrap<'_>,
) {
    use crate::interaction::Take;
    use crate::interaction::trial::Movement;
    let l = &s.texts;
    beside_pager(items, x, w, &mut y, l.t("headset-dev-monitors"));
    segmented(
        items,
        x,
        w,
        &mut y,
        "",
        vec![
            (
                l.t("headset-off"),
                Action::DevMonitors(false),
                !t.monitors,
                true,
            ),
            (
                l.t("headset-dev-monitors-on"),
                Action::DevMonitors(true),
                t.monitors,
                true,
            ),
        ],
    );
    let note = wrap(l.t("headset-dev-monitors-note"), 16.0, w);
    for (k, line) in note.iter().enumerate() {
        items.push(text(
            x,
            y - 20.0 + k as f32 * 21.0,
            16.0,
            false,
            MUTED,
            line,
        ));
    }
    y += note.len() as f32 * 21.0 + 6.0;
    let take = |label, take: Take| (label, Action::DevTake(take), t.take == take, t.monitors);
    segmented(
        items,
        x,
        w,
        &mut y,
        l.t("headset-dev-take"),
        vec![
            take(l.t("headset-dev-take-fist"), Take::Fist),
            take(l.t("headset-dev-take-middle"), Take::Middle),
            take(l.t("headset-dev-take-hold"), Take::Hold),
        ],
    );
    let powers: Vec<String> = Movement::ALL
        .iter()
        .map(|m| match m {
            Movement::AsNow => l.t("headset-dev-move-as-now").to_owned(),
            Movement::Sphere(p) => l.f("headset-dev-move-sphere", &[("power", (*p).into())]),
        })
        .collect();
    segmented_rows(
        items,
        x,
        w,
        &mut y,
        l.t("headset-dev-move"),
        &Movement::ALL
            .into_iter()
            .zip(&powers)
            .map(|(m, label)| {
                (
                    label.as_str(),
                    Action::DevMovement(m),
                    t.movement == m,
                    true,
                )
            })
            .collect::<Vec<_>>(),
        2,
    );
}

/// "Hands (trial)", its second page: how the hands and the effects look, the input
/// recorded, `feel.txt`.
fn dev_hands_look(
    s: &UiState,
    v: DevHands,
    items: &mut Vec<Item>,
    x: f32,
    w: f32,
    mut y: f32,
    wrap: Wrap<'_>,
) {
    use crate::interaction::trial::{FxSet, HandLook};
    let l = &s.texts;
    let t = v.trial;
    let percents: Vec<String> = HandLook::ALL
        .iter()
        .map(|look| match look {
            HandLook::Percent(p) => l.f("headset-dev-hand-percent", &[("percent", (*p).into())]),
            HandLook::Solid => l.t("headset-dev-hand-standard").to_owned(),
            HandLook::Tips => l.t("headset-dev-hand-tips").to_owned(),
        })
        .collect();
    beside_pager(items, x, w, &mut y, l.t("headset-dev-hand-look"));
    segmented_rows(
        items,
        x,
        w,
        &mut y,
        "",
        &HandLook::ALL
            .into_iter()
            .zip(&percents)
            .map(|(look, label)| {
                (
                    label.as_str(),
                    Action::DevHandLook(look),
                    t.look == look,
                    true,
                )
            })
            .collect::<Vec<_>>(),
        3,
    );
    let models = |label, own: bool| (label, Action::DevOwnModels(own), t.own_models == own, true);
    segmented(
        items,
        x,
        w,
        &mut y,
        l.t("headset-dev-models"),
        vec![
            models(l.t("headset-dev-models-runtime"), false),
            models(l.t("headset-dev-models-own"), true),
        ],
    );
    let fx = |fx: FxSet| {
        let label = l.t(match fx {
            FxSet::Thin => "headset-dev-fx-thin",
            FxSet::Standard => "headset-dev-fx-standard",
            FxSet::Bold => "headset-dev-fx-bold",
        });
        (label, Action::DevFx(fx), t.fx == fx, true)
    };
    segmented(
        items,
        x,
        w,
        &mut y,
        l.t("headset-dev-fx"),
        FxSet::ALL.into_iter().map(fx).collect(),
    );
    // The recording of the input and `feel.txt`, side by side.
    let half = (w - 16.0) / 2.0;
    let recording = v
        .recording
        .map(|left| l.f("headset-dev-recording", &[("seconds", left.into())]));
    items.push(button(
        rect(x, y - 10.0, half, 48.0),
        recording
            .as_deref()
            .unwrap_or_else(|| l.t("headset-dev-record")),
        if recording.is_some() {
            Style::Disabled
        } else {
            Style::Normal
        },
        recording.is_none().then_some(Action::DevRecord),
    ));
    items.push(button(
        rect(x + half + 16.0, y - 10.0, half, 48.0),
        l.t("headset-dev-read-feel"),
        Style::Normal,
        Some(Action::DevReadFeel),
    ));
    let said = match v.feel {
        Some((false, _, _)) => Some(l.t("headset-dev-feel-none").to_owned()),
        Some((true, changed, skipped)) => Some(l.f(
            "headset-dev-feel-read",
            &[("changed", changed.into()), ("skipped", skipped.into())],
        )),
        None => None,
    };
    if let Some(said) = said {
        for (k, line) in wrap(&said, 16.0, half).iter().enumerate() {
            items.push(text(
                x + half + 16.0,
                y + 60.0 + k as f32 * 21.0,
                16.0,
                false,
                MUTED,
                line,
            ));
        }
    }
}

/// "For development" (the preview build): how large the monitors are made and "Reset",
/// the layers' filters, the numbers next to the monitor looked at, and the PC's
/// settings that change how text looks, side by side.
pub(in crate::ui) fn build_dev(
    s: &UiState,
    v: DevView,
    items: &mut Vec<Item>,
    x: f32,
    w: f32,
    mut y: f32,
) {
    let l = &s.texts;
    let dev = v.dev;
    let (half, gap) = ((w - 16.0) / 2.0, 16.0);
    let size = |label, size: MonitorSize, known: bool| {
        (label, Action::DevSize(size), dev.size == size, known)
    };
    let top_of_size = y;
    segmented(
        items,
        x,
        w,
        &mut y,
        l.t("headset-dev-size"),
        vec![
            size(
                l.t("headset-dev-size-standard"),
                MonitorSize::Standard,
                true,
            ),
            size(l.t("headset-dev-size-one"), MonitorSize::OneToOne, v.known),
            size(l.t("headset-dev-size-main"), MonitorSize::MainOnly, v.known),
            size(l.t("headset-dev-size-85"), MonitorSize::Scale85, v.known),
        ],
    );
    // "Reset" of the size, small on the right of its title.
    let reset_w = 220.0;
    let mut reset = button(
        rect(x + w - reset_w, top_of_size - 26.0, reset_w, 36.0),
        l.t("headset-dev-reset"),
        if v.can_reset {
            Style::Normal
        } else {
            Style::Disabled
        },
        v.can_reset.then_some(Action::DevSizeReset),
    );
    if let Item::Button { size, .. } = &mut reset {
        *size = 16.0;
    }
    items.push(reset);
    if !v.known {
        items.push(text(
            x,
            y - 24.0,
            17.0,
            false,
            MUTED,
            l.t("headset-dev-unknown"),
        ));
        y += 16.0;
    }
    let filter = |title, now: Filter, make: fn(Filter) -> Action| {
        let option = |label, f: Filter| (label, make(f), now == f, true);
        (
            title,
            vec![
                option(l.t("headset-dev-auto"), Filter::Auto),
                option(l.t("headset-on"), Filter::On),
                option(l.t("headset-off"), Filter::Off),
            ],
        )
    };
    let (title, options) = filter(
        l.t("headset-dev-super-sampling"),
        dev.super_sampling,
        Action::DevSuperSampling,
    );
    segmented(items, x, w, &mut y, title, options);
    let (title, options) = filter(
        l.t("headset-dev-sharpening"),
        dev.sharpening,
        Action::DevSharpening,
    );
    segmented(items, x, w, &mut y, title, options);
    // The numbers, and on their right the line of Auto's scale: headset pixels a
    // logical pixel takes at least.
    let top = y;
    let on = dev.metrics;
    segmented(
        items,
        x,
        half,
        &mut y,
        l.t("headset-dev-metrics"),
        vec![
            (l.t("headset-off"), Action::DevMetrics(false), !on, true),
            (l.t("headset-on"), Action::DevMetrics(true), on, true),
        ],
    );
    let lines = crate::autoscale::LINES.map(|line| {
        let label = l.t(match line {
            85 => "headset-dev-line-85",
            90 => "headset-dev-line-90",
            _ => "headset-dev-line-100",
        });
        (
            label,
            Action::DevAutoLine(line),
            v.auto_line == line,
            v.known,
        )
    });
    let mut right = top;
    segmented(
        items,
        x + half + gap,
        half,
        &mut right,
        l.t("headset-dev-auto-line"),
        lines.to_vec(),
    );
    // The PC's settings that change how text looks, as on its own page.
    let Some(pc) = &s.pc else {
        items.push(text(
            x,
            y + 10.0,
            19.0,
            false,
            MUTED,
            l.t("headset-pc-not-connected"),
        ));
        return;
    };
    let wanted = pc.wanted;
    let can = |codec: Codec, gpu: bool| pc.choices.contains(&(codec, gpu));
    let gpu = !wanted.software;
    let none = EncodingChange::default();
    let set = Action::SetEncoding;
    const RATES: [u16; 3] = [33, 60, 100];
    let rates: Vec<String> = RATES
        .iter()
        .map(|&q| l.f("headset-dev-mbit", &[("rate", q.into())]))
        .collect();
    segmented(
        items,
        x,
        w,
        &mut y,
        l.t("headset-pc-quality"),
        RATES
            .into_iter()
            .zip(&rates)
            .map(|(q, label)| {
                let change = EncodingChange {
                    bitrate: Some(q),
                    ..none
                };
                (label.as_str(), set(change), wanted.bitrate == q, true)
            })
            .collect(),
    );
    let mut y2 = y;
    segmented(
        items,
        x,
        half,
        &mut y,
        l.t("headset-pc-codec"),
        vec![
            (
                "HEVC",
                set(EncodingChange {
                    codec: Some(Codec::H265),
                    ..none
                }),
                wanted.codec == Some(Codec::H265),
                gpu && can(Codec::H265, true),
            ),
            (
                "H.264",
                set(EncodingChange {
                    codec: Some(Codec::H264),
                    ..none
                }),
                wanted.codec == Some(Codec::H264),
                can(Codec::H264, true) || can(Codec::H264, false),
            ),
        ],
    );
    segmented(
        items,
        x + half + gap,
        half,
        &mut y2,
        l.t("headset-pc-sharp"),
        vec![
            (
                l.t("headset-off"),
                set(EncodingChange {
                    sharp: Some(false),
                    ..none
                }),
                !wanted.sharp,
                gpu,
            ),
            (
                l.t("headset-on"),
                set(EncodingChange {
                    sharp: Some(true),
                    ..none
                }),
                wanted.sharp,
                gpu,
            ),
        ],
    );
}
