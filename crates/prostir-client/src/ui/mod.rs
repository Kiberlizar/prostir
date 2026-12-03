//! The floating menu panel. It is drawn on the CPU into an RGBA image and only
//! re-uploaded when something changes (hover, a click, news from the host). Pointing at
//! another button draws only that button's part of the picture again (see
//! [`Panel::damage`]), from copies kept after the first time.

#![forbid(unsafe_code)]

use prostir_proto::Codec;

#[cfg(feature = "preview")]
use crate::clarity::{Filter, MonitorSize};
use crate::lang::{Language, Moment};
use crate::settings::{Background, HandMode, Sky};
use crate::ui::colors::{BOX_SOFT, DANGER, DIVIDER, MUTED, SECTION, TEXT};
use crate::ui::draw::item::{Item, Style};
use crate::ui::draw::shapes::{button, in_column, name_button, rect, text, text_in};
use crate::ui::pages::Wrap;
use crate::ui::widgets::{PAGER_W, hints, pager, segmented, tile};
#[cfg(feature = "preview")]
use crate::ui::widgets::{beside_pager, segmented_rows};

mod action;
mod colors;
mod draw;
mod images;
mod pages;
mod panel;
mod state;
mod widgets;

pub use action::{Action, Section, Tab};
pub use draw::area::Area;
pub use images::{cursor_image, menu_button_image, toast_pill};
pub use pages::SITE;
pub use panel::Panel;
#[cfg(feature = "preview")]
pub use state::DEV_HANDS_PAGES;
pub use state::{
    Asked, DevHands, DevView, EncodingChange, Failure, MonitorEntry, OfferWhy, PROFILES_PER_PAGE,
    PairingView, PhysicalEntry, Picture, Place, UiState, display_label,
};

pub const WIDTH: u32 = 1280;
pub const HEIGHT: u32 = 960;
/// The small menu by the left wrist, in pixels.
pub const WRIST_WIDTH: u32 = 512;
pub const WRIST_HEIGHT: u32 = 512;

/// Scales the PC makes monitors at, where it makes them at more than one: what the
/// menu offers.
/// The line under "Keyboard window": whether it follows the keyboard now, may follow
/// it, or is placed by hand.
fn keyboard_note(s: &UiState) -> &'static str {
    if s.keyboard_follows {
        "headset-keyboard-window-follows"
    } else if s.keyboard_tracking {
        "headset-keyboard-window-note-tracked"
    } else {
        "headset-keyboard-window-note"
    }
}

/// Background and hands on the left, focus mode on the right.
fn build_look(s: &UiState, items: &mut Vec<Item>, lx: f32, lw: f32, rx: f32, rw: f32, top: f32) {
    let l = &s.texts;
    let st = s.settings;
    let mut y = top;
    let bg = |b: Background| (Action::Background(b), st.background == b);
    let (a1, s1) = bg(Background::Black);
    let (a2, s2) = bg(Background::Room);
    let (a3, s3) = bg(Background::Custom);
    let (a4, s4) = bg(Background::RoomDim);
    segmented(
        items,
        lx,
        lw,
        &mut y,
        l.t("headset-background"),
        vec![
            (l.t("headset-background-black"), a1, s1, true),
            (l.t("headset-background-room"), a2, s2, s.room_available),
            (l.t("headset-background-dimmed"), a4, s4, s.room_available),
            (
                l.t("headset-background-own"),
                a3,
                s3,
                s.panorama_available && s.custom_available,
            ),
        ],
    );
    // Where an own photo comes from, while there is none yet.
    if s.panorama_available && !s.custom_available {
        for (k, line) in [
            l.t("headset-background-own-where"),
            "Android/data/dev.prostir.client/files/background.jpg",
        ]
        .into_iter()
        .enumerate()
        {
            items.push(text(
                lx,
                y - 10.0 + 24.0 * k as f32,
                17.0,
                false,
                MUTED,
                line,
            ));
        }
        y += 68.0;
    }
    let skies = [
        (l.t("headset-sky-night"), Sky::Night),
        (l.t("headset-sky-sunset"), Sky::Sunset),
        (l.t("headset-sky-space"), Sky::Space),
        (l.t("headset-sky-aurora"), Sky::Aurora),
    ];
    segmented(
        items,
        lx,
        lw,
        &mut y,
        "",
        skies
            .iter()
            .map(|(label, sky)| {
                let (a, sel) = bg(Background::Sky(*sky));
                (*label, a, sel, s.panorama_available)
            })
            .collect(),
    );

    // Side by side, or (one column) under the background and hands.
    let mut y = if rx == lx { y - 10.0 } else { top };
    segmented(
        items,
        rx,
        rw,
        &mut y,
        l.t("headset-focus"),
        vec![
            (l.t("headset-off"), Action::Focus(false), !st.focus, true),
            (
                l.t("headset-focus-dim-others"),
                Action::Focus(true),
                st.focus,
                true,
            ),
        ],
    );
    y -= 12.0;
    items.push(text(rx, y, 19.0, false, MUTED, l.t("headset-focus-note")));
    y += 48.0;
    segmented(
        items,
        rx,
        rw,
        &mut y,
        l.t("headset-keyboard-window"),
        vec![
            (
                l.t("headset-off"),
                Action::KeyboardWindow(false),
                !st.keyboard_window,
                s.keyboard_available,
            ),
            (
                l.t("headset-show"),
                Action::KeyboardWindow(true),
                st.keyboard_window,
                s.keyboard_available,
            ),
        ],
    );
    y -= 12.0;
    items.push(text(rx, y, 19.0, false, MUTED, l.t(keyboard_note(s))));
    y += 48.0;
    let every = st.rest_every;
    segmented(
        items,
        rx,
        rw,
        &mut y,
        l.t("headset-rest"),
        [
            (0, l.t("headset-off")),
            (20, l.t("headset-rest-every-20")),
            (60, l.t("headset-rest-hourly")),
        ]
        .into_iter()
        .map(|(m, label)| (label, Action::RestEvery(m), every == m, true))
        .collect(),
    );
    let levels = [100u8, 80, 60, 40];
    let labels = levels.map(|p| l.f("headset-percent", &[("value", p.into())]));
    segmented(
        items,
        rx,
        rw,
        &mut y,
        l.t("headset-brightness"),
        levels
            .iter()
            .zip(&labels)
            .map(|(&p, label)| {
                (
                    label.as_str(),
                    Action::Brightness(p),
                    st.brightness == p,
                    true,
                )
            })
            .collect(),
    );
}

/// Everyday things in one place: profiles to switch to, and toggles as tiles.
fn build_quick(s: &UiState, items: &mut Vec<Item>, x: f32, w: f32, mut y: f32) {
    let l = &s.texts;
    let st = s.settings;
    let connected = s.host.is_some();
    items.push(text(
        x,
        y + 14.0,
        21.0,
        true,
        SECTION,
        l.t("headset-profiles"),
    ));
    y += 32.0;
    // The first three, the one in use among them (in place of the third where it is
    // further down the list), and the way to all of them.
    let cw = (w - 3.0 * 12.0) / 4.0;
    let mut first: Vec<usize> = (0..s.profiles.len().min(3)).collect();
    if let Some(a) = s
        .active_profile
        .filter(|a| *a >= 3 && *a < s.profiles.len())
    {
        first[2] = a;
    }
    for (k, &i) in first.iter().enumerate() {
        let r = rect(x + k as f32 * (cw + 12.0), y, cw, 72.0);
        let active = s.active_profile == Some(i);
        let style = match (connected, active) {
            (false, _) => Style::Disabled,
            (true, true) => Style::Selected,
            (true, false) => Style::Normal,
        };
        // The one in use too: pressed again, its monitors go back where it has them.
        let action = connected.then_some(Action::ApplyProfile(i));
        let mut b = name_button(r, &s.profiles[i], 19.0, style, action);
        if let Item::Button { key, .. } = &mut b {
            *key = Some(Action::ApplyProfile(i));
        }
        items.push(b);
    }
    if s.profiles.is_empty() {
        let none = l.t("headset-profiles-none-short");
        items.push(text_in(
            3.0 * (cw + 12.0) - 12.0,
            text(x, y + 44.0, 19.0, false, MUTED, none),
        ));
    }
    items.push(button(
        rect(x + 3.0 * (cw + 12.0), y, cw, 72.0),
        l.t("headset-profiles-all"),
        Style::Normal,
        Some(Action::Tab(Tab::Profiles)),
    ));
    y += 72.0 + 40.0;
    let on_off = |on: bool| {
        if on {
            l.t("headset-on")
        } else {
            l.t("headset-off")
        }
    };
    let tw = (w - 2.0 * 12.0) / 3.0;
    let th = 140.0;
    let full = s
        .limits
        .as_ref()
        .is_none_or(|l| s.windows.len() >= usize::from(l.windows_max));
    let tiles: [(&str, String, bool, Option<Action>); 9] = [
        (
            l.t("headset-quick-in-front"),
            l.t("headset-quick-in-front-state").to_owned(),
            false,
            Some(Action::Recenter),
        ),
        (
            l.t("headset-focus"),
            on_off(st.focus).to_owned(),
            st.focus,
            Some(Action::Focus(!st.focus)),
        ),
        (
            l.t("headset-cinema"),
            on_off(st.cinema).to_owned(),
            st.cinema,
            Some(Action::Cinema(!st.cinema)),
        ),
        (
            l.t("headset-keyboard-window"),
            on_off(st.keyboard_window).to_owned(),
            st.keyboard_window,
            s.keyboard_available
                .then_some(Action::KeyboardWindow(!st.keyboard_window)),
        ),
        (
            l.t("headset-pc-sound"),
            if s.audio_wanted {
                l.t("headset-sound-in-headset")
            } else {
                l.t("headset-sound-on-pc")
            }
            .to_owned(),
            s.audio_wanted,
            connected.then_some(Action::SetAudio(!s.audio_wanted)),
        ),
        (
            l.t("headset-microphone"),
            if s.mic_wanted {
                l.t("headset-quick-mic-headset")
            } else {
                l.t("headset-quick-mic-pc")
            }
            .to_owned(),
            s.mic_wanted,
            connected.then_some(Action::SetMic(!s.mic_wanted)),
        ),
        (
            l.t("headset-quick-detach"),
            if full {
                l.t("headset-quick-detach-full")
            } else {
                l.t("headset-quick-detach-state")
            }
            .to_owned(),
            false,
            (connected && !full).then_some(Action::DetachWindow),
        ),
        (
            l.t("headset-quick-window-here"),
            l.t("headset-quick-window-here-state").to_owned(),
            false,
            connected.then_some(Action::WindowHere),
        ),
        (
            l.t("headset-quick-screenshot"),
            l.t("headset-quick-screenshot-state").to_owned(),
            false,
            connected.then_some(Action::Screenshot),
        ),
    ];
    for (i, (title, state, on, action)) in tiles.into_iter().enumerate() {
        let r = rect(
            x + (i % 3) as f32 * (tw + 12.0),
            y + (i / 3) as f32 * (th + 12.0),
            tw,
            th,
        );
        tile(items, r, title, &state, on, action);
    }
}

/// Every profile, ten to a page, two to a row across the page, each with its name to
/// switch to it (the one in use highlighted), "Save here" to save the setup over it and
/// "×" to delete it (each asks again first); "New profile" saves the setup as one
/// more; with more than ten, the pages turn beside it. Under the list, how many there
/// may be and where they are named.
fn build_profiles(s: &UiState, items: &mut Vec<Item>, mut y: f32, wrap: Wrap<'_>) {
    let l = &s.texts;
    let (x, w) = (44.0, WIDTH as f32 - 88.0);
    let at = items.len();
    let connected = s.host.is_some();
    // Something to save: the PC's monitors.
    let can_save = connected && !s.monitors.is_empty();
    let full = s.profiles.len() >= crate::profiles::MAX_PROFILES;
    let pages = s.profiles.len().div_ceil(PROFILES_PER_PAGE).max(1);
    let page = usize::from(s.profile_page) % pages;
    let pager_room = if pages > 1 { PAGER_W + 20.0 } else { 0.0 };
    items.push(text_in(
        w - 330.0 - pager_room,
        text(x, y + 30.0, 21.0, true, SECTION, l.t("headset-profiles")),
    ));
    if pages > 1 {
        pager(
            items,
            l,
            (x + w - 320.0, y + 24.0),
            (page, pages),
            Action::ProfilePage,
        );
    }
    let new = Action::NewProfile;
    let mut b = button(
        rect(x + w - 300.0, y, 300.0, 48.0),
        l.t("headset-profile-new"),
        if can_save && !full {
            Style::Normal
        } else {
            Style::Disabled
        },
        (can_save && !full).then_some(new),
    );
    if let Item::Button { key, .. } = &mut b {
        *key = Some(new);
    }
    items.push(b);
    y += 70.0;
    if s.profiles.is_empty() {
        let none = l.t("headset-profiles-none");
        for (k, line) in wrap(none, 19.0, w).iter().enumerate() {
            items.push(text(
                x,
                y + 30.0 + k as f32 * 28.0,
                19.0,
                false,
                MUTED,
                line,
            ));
        }
    }
    let col_w = (w - 32.0) / 2.0;
    let on_page = s
        .profiles
        .len()
        .saturating_sub(page * PROFILES_PER_PAGE)
        .min(PROFILES_PER_PAGE);
    for (k, (i, name)) in s
        .profiles
        .iter()
        .enumerate()
        .skip(page * PROFILES_PER_PAGE)
        .take(PROFILES_PER_PAGE)
        .enumerate()
    {
        let cx = x + (k % 2) as f32 * (col_w + 32.0);
        let ry = y + (k / 2) as f32 * 62.0;
        let active = s.active_profile == Some(i);
        let (save_w, del_w) = (170.0, 52.0);
        let name_w = col_w - save_w - del_w - 20.0;
        let style = match (connected, active) {
            (false, _) => Style::Disabled,
            (true, true) => Style::Selected,
            (true, false) => Style::Normal,
        };
        let apply = Action::ApplyProfile(i);
        let mut b = name_button(
            rect(cx, ry, name_w, 52.0),
            name,
            19.0,
            style,
            connected.then_some(apply),
        );
        if let Item::Button { key, .. } = &mut b {
            *key = Some(apply);
        }
        items.push(b);
        let tools = rect(cx + name_w + 10.0, ry, save_w + del_w + 10.0, 52.0);
        if s.confirm_delete == Some(i) {
            items.push(button(
                tools,
                l.t("headset-profile-delete-confirm"),
                Style::Armed,
                Some(Action::DeleteProfile(i)),
            ));
            continue;
        }
        let save = Action::SaveProfile(i);
        let armed = s.confirm_save == Some(i);
        let mut b = button(
            rect(tools.left(), ry, save_w, 52.0),
            if armed {
                l.t("headset-profile-replace")
            } else {
                l.t("headset-profile-save-here")
            },
            match (can_save, armed) {
                (false, _) => Style::Disabled,
                (true, true) => Style::Armed,
                (true, false) => Style::Normal,
            },
            can_save.then_some(save),
        );
        if let Item::Button { key, .. } = &mut b {
            *key = Some(save);
        }
        items.push(b);
        items.push(button(
            rect(tools.right() - del_w, ry, del_w, 52.0),
            "×",
            Style::Danger,
            Some(Action::DeleteProfile(i)),
        ));
    }
    y += on_page.div_ceil(2) as f32 * 62.0;
    if s.profiles.is_empty() {
        y += 90.0;
    }
    if full {
        items.push(text(
            x,
            y + 10.0,
            18.0,
            false,
            MUTED,
            &l.f(
                "headset-profiles-at-most",
                &[("count", crate::profiles::MAX_PROFILES.into())],
            ),
        ));
        y += 34.0;
    }
    for (k, line) in wrap(l.t("headset-profiles-rename-hint"), 17.0, w)
        .iter()
        .enumerate()
    {
        items.push(text(
            x,
            y + 20.0 + k as f32 * 26.0,
            17.0,
            false,
            MUTED,
            line,
        ));
    }
    in_column(&mut items[at..], x, w);
}

/// Settings: the parts listed on the left, the chosen one on the right.
fn build_settings(s: &UiState, section: Section, items: &mut Vec<Item>, top: f32, wrap: Wrap<'_>) {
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
            for (k, line) in wrap(l.t("headset-no-limits-note"), 17.0, half)
                .iter()
                .enumerate()
            {
                items.push(text(
                    cx + half + 16.0,
                    y2 - 18.0 + k as f32 * 23.0,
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
            hints(l, items, cx, ctop + 10.0);
            items.push(button(
                rect(cx, ctop + 170.0, 300.0, 50.0),
                l.t("headset-help-show-tips"),
                Style::Normal,
                Some(Action::ShowTips),
            ));
            items.push(text(
                cx,
                ctop + 270.0,
                19.0,
                false,
                MUTED,
                &format!("Prostir {} · {SITE}", env!("CARGO_PKG_VERSION")),
            ));
        }
    }
}

/// Hands, the mouse, the menu's size and which hand does what.
fn build_controls(s: &UiState, items: &mut Vec<Item>, x: f32, w: f32, mut y: f32) {
    let l = &s.texts;
    let st = s.settings;
    let (lx, lw) = (x, w);
    // Without tracked hands there is nothing to choose for them.
    if s.hands_available {
        segmented(
            items,
            lx,
            lw,
            &mut y,
            l.t("headset-hands"),
            vec![
                (
                    l.t("headset-hide"),
                    Action::Hands(HandMode::Hidden),
                    st.hands == HandMode::Hidden,
                    true,
                ),
                (
                    l.t("headset-show"),
                    Action::Hands(HandMode::Visible),
                    st.hands == HandMode::Visible,
                    true,
                ),
                (
                    l.t("headset-hands-use"),
                    Action::Hands(HandMode::Control),
                    st.hands == HandMode::Control,
                    true,
                ),
            ],
        );
    }
    let on_off = |on: bool, act: fn(bool) -> Action, enabled: bool| {
        vec![
            (l.t("headset-off"), act(false), !on, enabled),
            (l.t("headset-on"), act(true), on, enabled),
        ]
    };
    segmented(
        items,
        lx,
        lw,
        &mut y,
        l.t("headset-gaze-mouse"),
        on_off(st.gaze_mouse, Action::GazeMouse, s.can_move_mouse),
    );
    items.push(text(
        lx,
        y - 18.0,
        18.0,
        false,
        MUTED,
        if s.can_move_mouse || s.host.is_none() {
            l.t("headset-gaze-mouse-note")
        } else {
            l.t("headset-gaze-mouse-unavailable")
        },
    ));
    y += 22.0;
    segmented(
        items,
        lx,
        lw,
        &mut y,
        l.t("headset-menu-size"),
        vec![
            (
                l.t("headset-menu-size-normal"),
                Action::LargeMenu(false),
                !st.large_menu,
                true,
            ),
            (
                l.t("headset-menu-size-large"),
                Action::LargeMenu(true),
                st.large_menu,
                true,
            ),
        ],
    );
    // The palm menu needs tracked hands.
    if s.hands_available {
        segmented(
            items,
            lx,
            lw,
            &mut y,
            l.t("headset-palm-menu"),
            vec![
                (
                    l.t("headset-palm-menu-left"),
                    Action::LeftHanded(false),
                    !st.left_handed,
                    true,
                ),
                (
                    l.t("headset-palm-menu-right"),
                    Action::LeftHanded(true),
                    st.left_handed,
                    true,
                ),
            ],
        );
    }
    // The rates the runtime offers, by the rule; none to choose from: hidden.
    if let Some((usual, saver)) = s.display_rates {
        let usual_text = l.f("headset-display-rate-normal", &[("hz", usual.into())]);
        let saver_text = l.f("headset-display-rate-saver", &[("hz", saver.into())]);
        segmented(
            items,
            lx,
            lw,
            &mut y,
            l.t("headset-display-rate"),
            vec![
                (
                    usual_text.as_str(),
                    Action::BatterySaver(false),
                    !st.battery_saver,
                    true,
                ),
                (
                    saver_text.as_str(),
                    Action::BatterySaver(true),
                    st.battery_saver,
                    true,
                ),
            ],
        );
        // What the display shows now, when that is not what was chosen (the system
        // changed it); else why the slower rate loses nothing.
        let chosen = if st.battery_saver { saver } else { usual };
        let note = match s.display_rate_now {
            Some(now) if now != chosen => l.f("headset-display-rate-now", &[("hz", now.into())]),
            _ => l.f("headset-display-rate-note", &[("hz", saver.into())]),
        };
        items.push(text(lx, y - 18.0, 18.0, false, MUTED, &note));
        y += 22.0;
    }
    segmented(
        items,
        lx,
        lw,
        &mut y,
        l.t("headset-menu-button"),
        vec![
            (
                l.t("headset-show"),
                Action::MenuButton(true),
                st.menu_button,
                true,
            ),
            (
                l.t("headset-hide"),
                Action::MenuButton(false),
                !st.menu_button,
                true,
            ),
        ],
    );
}

/// The PCs this headset is paired with, each with "Forget" (pressed twice).
fn paired_pcs(s: &UiState, items: &mut Vec<Item>, x: f32, w: f32, mut y: f32) {
    let l = &s.texts;
    items.push(text(x, y, 21.0, true, SECTION, l.t("headset-paired-pcs")));
    y += 14.0;
    if s.paired.is_empty() {
        items.push(text(
            x,
            y + 26.0,
            19.0,
            false,
            MUTED,
            l.t("headset-paired-none"),
        ));
        return;
    }
    // Eight fit; with more, seven and how many others.
    let shown = if s.paired.len() > 8 {
        7
    } else {
        s.paired.len()
    };
    for (i, name) in s.paired.iter().take(shown).enumerate() {
        items.push(Item::Box(rect(x, y, w, 56.0), BOX_SOFT));
        // Long names are cut, not run under the button.
        let mut label: String = name.chars().take(32).collect();
        if name.chars().count() > 32 {
            label.push('…');
        }
        items.push(text(x + 18.0, y + 36.0, 20.0, true, TEXT, &label));
        let armed = s.confirm_forget == Some(i);
        items.push(button(
            rect(x + w - 200.0, y + 6.0, 192.0, 44.0),
            if armed {
                l.t("headset-paired-forget-confirm")
            } else {
                l.t("headset-paired-forget")
            },
            if armed { Style::Armed } else { Style::Normal },
            Some(Action::ForgetPc(i)),
        ));
        y += 62.0;
    }
    if s.paired.len() > shown {
        items.push(text(
            x,
            y + 20.0,
            18.0,
            false,
            MUTED,
            &l.f(
                "headset-paired-more",
                &[("count", (s.paired.len() - shown).into())],
            ),
        ));
    }
}

/// How the PC encodes: quality, codec, graphics card or CPU, text preset.
fn build_pc(s: &UiState, items: &mut Vec<Item>, x: f32, w: f32, mut y: f32) -> f32 {
    let l = &s.texts;
    let Some(pc) = &s.pc else {
        items.push(text(
            x,
            y + 20.0,
            21.0,
            false,
            MUTED,
            l.t("headset-pc-not-connected"),
        ));
        return y + 70.0;
    };
    let wanted = pc.wanted;
    let can = |codec: Codec, gpu: bool| pc.choices.contains(&(codec, gpu));
    let any_gpu = pc.choices.iter().any(|(_, gpu)| *gpu);
    let set = |change: EncodingChange| Action::SetEncoding(change);
    let none = EncodingChange::default();
    segmented(
        items,
        x,
        w,
        &mut y,
        l.t("headset-pc-quality"),
        [
            (15, l.t("headset-pc-quality-economy")),
            (30, l.t("headset-pc-quality-normal")),
            (50, l.t("headset-pc-quality-high")),
        ]
        .into_iter()
        .map(|(q, label)| {
            let change = EncodingChange {
                bitrate: Some(q),
                ..none
            };
            (label, set(change), wanted.bitrate == q, true)
        })
        .collect(),
    );
    let gpu = !wanted.software;
    segmented(
        items,
        x,
        w,
        &mut y,
        l.t("headset-pc-encoding-on"),
        vec![
            (
                l.t("headset-pc-gpu"),
                set(EncodingChange {
                    software: Some(false),
                    ..none
                }),
                gpu,
                any_gpu,
            ),
            (
                l.t("headset-pc-cpu"),
                set(EncodingChange {
                    software: Some(true),
                    codec: Some(Codec::H264),
                    ..none
                }),
                !gpu,
                can(Codec::H264, false),
            ),
        ],
    );
    segmented(
        items,
        x,
        w,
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
    items.push(text(
        x,
        y - 18.0,
        18.0,
        false,
        MUTED,
        l.t("headset-pc-codec-note"),
    ));
    y += 22.0;
    segmented(
        items,
        x,
        w,
        &mut y,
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
    y
}

/// "Hands (trial)" (the preview build): monitors touched and clicked and how a hand
/// takes one, how the hands and the effects look, the input recorded, `feel.txt`.
#[cfg(feature = "preview")]
fn build_dev_hands(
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
#[cfg(feature = "preview")]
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
#[cfg(feature = "preview")]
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
#[cfg(feature = "preview")]
fn build_dev(s: &UiState, v: DevView, items: &mut Vec<Item>, x: f32, w: f32, mut y: f32) {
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

/// PC sound and headset microphone.
fn build_sound(s: &UiState, items: &mut Vec<Item>, lx: f32, lw: f32, mut y: f32) {
    let l = &s.texts;
    // The current state is the highlighted option, not a button label to decode.
    y += 18.0;
    segmented(
        items,
        lx,
        lw,
        &mut y,
        l.t("headset-sound-plays"),
        vec![
            (
                l.t("headset-sound-in-headset"),
                Action::SetAudio(true),
                s.audio_wanted,
                true,
            ),
            (
                l.t("headset-sound-on-pc"),
                Action::SetAudio(false),
                !s.audio_wanted,
                true,
            ),
        ],
    );
    segmented(
        items,
        lx,
        lw,
        &mut y,
        l.t("headset-sound-apps-hear"),
        vec![
            (
                l.t("headset-sound-mic-headset"),
                Action::SetMic(true),
                s.mic_wanted,
                true,
            ),
            (
                l.t("headset-sound-mic-pc"),
                Action::SetMic(false),
                !s.mic_wanted,
                true,
            ),
        ],
    );
    y -= 24.0;
    if s.mic_denied {
        for line in [
            l.t("headset-sound-mic-denied-1"),
            l.t("headset-sound-mic-denied-2"),
        ] {
            items.push(text(lx, y, 19.0, false, DANGER, line));
            y += 30.0;
        }
        items.push(button(
            rect(lx, y - 8.0, 260.0, 48.0),
            l.t("headset-sound-ask-again"),
            Style::Normal,
            Some(Action::AskMic),
        ));
        y += 52.0;
    }
    y += 24.0;
    segmented(
        items,
        lx,
        lw,
        &mut y,
        l.t("headset-sound-from-screen"),
        vec![
            (
                l.t("headset-off"),
                Action::SoundFromScreen(false),
                !s.settings.sound_from_screen,
                true,
            ),
            (
                l.t("headset-on"),
                Action::SoundFromScreen(true),
                s.settings.sound_from_screen,
                true,
            ),
        ],
    );
    items.push(text(
        lx,
        y - 18.0,
        18.0,
        false,
        MUTED,
        l.t("headset-sound-from-screen-note"),
    ));
    y += 30.0;
    for line in [
        l.t("headset-sound-about-1"),
        l.t("headset-sound-about-2"),
        l.t("headset-sound-about-3"),
        l.t("headset-sound-about-4"),
    ] {
        items.push(text(lx, y, 19.0, false, MUTED, line));
        y += 30.0;
    }
}

#[cfg(test)]
mod tests;
