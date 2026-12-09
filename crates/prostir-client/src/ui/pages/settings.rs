//! The Settings tab: its parts on the left, the part chosen on the right.

use crate::lang::{Language, Moment};
use crate::ui::WIDTH;
use crate::ui::action::{Action, Section, Tab};
use crate::ui::colors::{DIVIDER, MUTED};
use crate::ui::draw::item::{Item, Style};
use crate::ui::draw::shapes::{button, in_column, rect, text};
use crate::ui::pages::Wrap;
use crate::ui::pages::connect::SITE;
use crate::ui::pages::controls::build_controls;
#[cfg(feature = "preview")]
use crate::ui::pages::dev::{build_dev, build_dev_hands};
use crate::ui::pages::look::build_look;
use crate::ui::pages::pc::{build_pc, paired_pcs};
use crate::ui::pages::sound::build_sound;
use crate::ui::state::UiState;
use crate::ui::widgets::{hints, segmented};

/// Settings: the parts listed on the left, the chosen one on the right.
pub(super) fn build_settings(
    s: &UiState,
    section: Section,
    items: &mut Vec<Item>,
    top: f32,
    wrap: Wrap<'_>,
) {
    let l = &s.texts;
    let (nx, nw) = (44.0, 230.0);
    let sections = [
        (Section::Look, l.t("headset-section-look")),
        (Section::Controls, l.t("headset-section-controls")),
        (Section::Sound, l.t("headset-section-sound")),
        (Section::Language, l.t("headset-section-language")),
        (Section::Pc, l.t("headset-section-pc")),
        (Section::Paired, l.t("headset-section-paired")),
        (Section::Help, l.t("headset-section-help")),
    ];
    // "For development" only where the build has it.
    #[cfg(feature = "preview")]
    let dev = s.dev.is_some().then(|| {
        [
            (Section::Dev, l.t("headset-section-dev")),
            (Section::DevHands, l.t("headset-section-dev-hands")),
        ]
    });
    #[cfg(not(feature = "preview"))]
    let dev: Option<[(Section, &str); 0]> = None;
    for (i, (sec, label)) in sections
        .into_iter()
        .chain(dev.into_iter().flatten())
        .enumerate()
    {
        let r = rect(nx, top + i as f32 * 60.0, nw, 52.0);
        if sec == section {
            items.push(button(r, label, Style::TabOn, None));
        } else {
            items.push(button(
                r,
                label,
                Style::TabOff,
                Some(Action::Tab(Tab::Settings(sec))),
            ));
        }
    }
    // A thin line between the list and the content.
    items.push(Item::Box(rect(nx + nw + 20.0, top, 2.0, 640.0), DIVIDER));
    let (cx, cw) = (nx + nw + 50.0, WIDTH as f32 - (nx + nw + 50.0) - 44.0);
    let ctop = top + 12.0;
    let at = items.len();
    settings_page(s, section, items, cx, cw, ctop, wrap);
    in_column(&mut items[at..], cx, cw);
}

/// The chosen part of Settings, in the column from `cx`, `cw` wide.
fn settings_page(
    s: &UiState,
    section: Section,
    items: &mut Vec<Item>,
    cx: f32,
    cw: f32,
    ctop: f32,
    wrap: Wrap<'_>,
) {
    let l = &s.texts;
    match section {
        Section::Look => {
            let col = cw.min(640.0);
            build_look(s, items, cx, col, cx, col, ctop);
        }
        Section::Sound => build_sound(s, items, cx, cw.min(620.0), ctop - 12.0),
        Section::Language => {
            let w = cw.min(620.0);
            let mut y = ctop;
            let chosen = s.settings.language;
            let choice = |label, language: Language| {
                (label, Action::Language(language), chosen == language, true)
            };
            segmented(
                items,
                cx,
                w,
                &mut y,
                l.t("headset-language-title"),
                vec![
                    choice(l.t("headset-language-like-pc"), Language::LikePc),
                    choice(l.t("headset-language-like-system"), Language::LikeSystem),
                ],
            );
            // Every language there is a file for, by the name it calls itself, three
            // to a row, three rows at most: with more, eight at a time and "More…" to
            // the next ones.
            let all = &s.languages;
            let (shown, more) = if all.len() <= 9 {
                (&all[..], None)
            } else {
                let pages = all.len().div_ceil(8);
                let page = usize::from(s.language_page) % pages;
                let next = u8::try_from((page + 1) % pages).unwrap_or(0);
                let end = (page * 8 + 8).min(all.len());
                (&all[page * 8..end], Some(next))
            };
            let mut options: Vec<_> = shown
                .iter()
                .map(|k| choice(k.name.as_str(), Language::Fixed(k.lang)))
                .collect();
            if let Some(next) = more {
                options.push((
                    l.t("headset-language-more"),
                    Action::LanguagePage(next),
                    false,
                    true,
                ));
            }
            for row in options.chunks(3) {
                let options = row.to_vec();
                // The buttons of a shorter last row as wide as those of a full one.
                let k = options.len() as f32;
                let width = k * (w - 20.0) / 3.0 + 10.0 * (k - 1.0);
                segmented(items, cx, width, &mut y, "", options);
            }
            // The clock and date on the palm menu, each choice shown as it looks.
            let st = s.settings;
            let example = Moment::EXAMPLE;
            let clocks = [false, true].map(|twelve| l.clock(twelve, &example));
            segmented(
                items,
                cx,
                w,
                &mut y,
                l.t("headset-time"),
                vec![
                    (
                        clocks[0].as_str(),
                        Action::Clock12h(false),
                        !st.clock_12h,
                        true,
                    ),
                    (
                        clocks[1].as_str(),
                        Action::Clock12h(true),
                        st.clock_12h,
                        true,
                    ),
                ],
            );
            use crate::settings::DateStyle;
            let styles = [DateStyle::Ukrainian, DateStyle::English, DateStyle::Numbers];
            let dates = styles.map(|style| l.date(style, &example));
            let mut options = vec![(
                l.t("headset-date-like-menu"),
                Action::DateStyle(DateStyle::LikeMenu),
                st.date_style == DateStyle::LikeMenu,
                true,
            )];
            options.extend(styles.iter().zip(&dates).map(|(&style, label)| {
                (
                    label.as_str(),
                    Action::DateStyle(style),
                    st.date_style == style,
                    true,
                )
            }));
            segmented(items, cx, w, &mut y, l.t("headset-date"), options);
        }
        Section::Pc => {
            let w = cw.min(700.0);
            let mut y = build_pc(s, items, cx, w, ctop);
            // Two switches side by side.
            let half = (w - 16.0) / 2.0;
            let mut y2 = y;
            let on = s.settings.notifications;
            segmented(
                items,
                cx,
                half,
                &mut y,
                l.t("headset-pc-notifications"),
                vec![
                    (l.t("headset-off"), Action::Notifications(false), !on, true),
                    (l.t("headset-on"), Action::Notifications(true), on, true),
                ],
            );
            let on = s.settings.no_limits;
            segmented(
                items,
                cx + half + 16.0,
                half,
                &mut y2,
                l.t("headset-no-limits"),
                vec![
                    (l.t("headset-off"), Action::NoLimits(false), !on, true),
                    (l.t("headset-on"), Action::NoLimits(true), on, true),
                ],
            );
            // What it costs, under its own switch.
            let note = wrap(l.t("headset-no-limits-note"), 17.0, half);
            for (k, line) in note.iter().enumerate() {
                items.push(text(
                    cx + half + 16.0,
                    y2 - 18.0 + k as f32 * 23.0,
                    17.0,
                    false,
                    MUTED,
                    line,
                ));
            }
            // Under it: the limit it does not lift, the headset's, of every PC together
            // (as wide as the page lets it).
            let headset = l.f(
                "headset-streams-at-most",
                &[("count", s.streams_max.into())],
            );
            let below = y2 - 18.0 + note.len() as f32 * 23.0 + 6.0;
            let room = (cw - half - 16.0).max(half);
            for (k, line) in wrap(&headset, 17.0, room).iter().enumerate() {
                items.push(text(
                    cx + half + 16.0,
                    below + k as f32 * 23.0,
                    17.0,
                    false,
                    MUTED,
                    line,
                ));
            }
        }
        Section::Paired => paired_pcs(s, items, cx, cw.min(700.0), ctop + 10.0),
        Section::Controls => build_controls(s, items, cx, cw.min(640.0), ctop),
        #[cfg(feature = "preview")]
        Section::Dev => {
            if let Some(dev) = s.dev {
                build_dev(s, dev, items, cx, cw.min(700.0), ctop);
            }
        }
        #[cfg(feature = "preview")]
        Section::DevHands => {
            if let Some(dev) = s.dev {
                build_dev_hands(s, dev.hands, items, cx, cw.min(700.0), ctop, wrap);
            }
        }
        Section::Help => {
            let y = hints(l, items, cx, cw, ctop + 10.0, wrap);
            items.push(button(
                rect(cx, y + 40.0, 300.0, 50.0),
                l.t("headset-help-show-tips"),
                Style::Normal,
                Some(Action::ShowTips),
            ));
            items.push(text(
                cx,
                y + 140.0,
                19.0,
                false,
                MUTED,
                &format!("Prostir {} · {SITE}", env!("CARGO_PKG_VERSION")),
            ));
            // Who translated this language, when its file says.
            if let Some(credit) = l.credit() {
                for (k, line) in wrap(credit, 19.0, cw).iter().enumerate() {
                    items.push(text(
                        cx,
                        y + 176.0 + k as f32 * 24.0,
                        19.0,
                        false,
                        MUTED,
                        line,
                    ));
                }
            }
        }
    }
}
