//! The Profiles page: the saved setups, switched to, saved, deleted.

use crate::ui::WIDTH;
use crate::ui::action::Action;
use crate::ui::colors::{MUTED, SECTION};
use crate::ui::draw::item::{Item, Style};
use crate::ui::draw::shapes::{button, in_column, name_button, rect, text, text_in};
use crate::ui::pages::Wrap;
use crate::ui::state::{PROFILES_PER_PAGE, UiState};
use crate::ui::widgets::{PAGER_W, pager};

/// Every profile, ten to a page, two to a row across the page, each with its name to
/// switch to it (the one in use highlighted), "Save here" to save the setup over it and
/// "×" to delete it (each asks again first); "New profile" saves the setup as one
/// more; with more than ten, the pages turn beside it. Under the list, how many there
/// may be and where they are named.
pub(in crate::ui) fn build_profiles(
    s: &UiState,
    items: &mut Vec<Item>,
    mut y: f32,
    wrap: Wrap<'_>,
) {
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
