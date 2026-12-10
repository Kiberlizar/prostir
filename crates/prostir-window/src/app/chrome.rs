//! The frame around a page: the sidebar with its list of pages and its status line,
//! and the notice that follows an action.

use eframe::egui::{self, Align, Layout, Sense, Stroke, Ui, vec2};

use super::{Conn, Page, UiState};
use crate::api::{ClientError, DisplayState};
use crate::pages::{self, Action};
use crate::widgets::{self as w, Kind, Tk, text};

/// The status line at the bottom of the sidebar: one dot, one sentence.
fn status_line(tk: &Tk<'_>, conn: &Conn) -> (egui::Color32, String) {
    let p = tk.p;
    match conn {
        Conn::Loading => (p.text_muted, tk.t("window-side-loading")),
        Conn::Absent {
            why: ClientError::TooOld,
            ..
        } => (p.warning, tk.t("window-side-old")),
        Conn::Absent { why, .. } if pages::silent(why) => (p.warning, tk.t("window-side-silent")),
        Conn::Absent { .. } => (p.warning, tk.t("window-side-not-running")),
        Conn::Live { snap, .. } => {
            let s = &snap.state;
            if let Some((h, session)) = s.connected() {
                if s.displays.iter().any(|d| d.state == DisplayState::Failed) {
                    (p.danger, tk.t("window-side-failed"))
                } else if !session.worn {
                    (
                        p.text_muted,
                        tk.f("window-side-taken-off", &[("name", (&h.name).into())]),
                    )
                } else {
                    (
                        p.ok,
                        tk.f("window-side-connected", &[("name", (&h.name).into())]),
                    )
                }
            } else if let Some(name) = &s.connecting {
                (
                    p.accent_ink,
                    tk.f("window-side-connecting", &[("name", name.into())]),
                )
            } else if s.headsets.is_empty() {
                (p.text_muted, tk.t("window-side-no-headsets"))
            } else {
                (p.text_muted, tk.t("window-side-waiting"))
            }
        }
    }
}

pub(super) fn sidebar(
    ui: &mut Ui,
    tk: &Tk<'_>,
    conn: &Conn,
    st: &UiState,
    first_run: bool,
    out: &mut Vec<Action>,
) {
    let p = tk.p;
    ui.horizontal(|ui| {
        w::brand_mark(ui, tk, 30.0);
        ui.add_space(2.0);
        text(
            ui,
            "Prostir",
            tk.font(tk.th.type_.size_heading + 3.0, true),
            p.text,
        );
        text(ui, env!("CARGO_PKG_VERSION"), tk.small(), p.text_muted);
    });
    ui.add_space(tk.th.shape.section_gap);
    for (page, id) in [
        (Page::Overview, "window-nav-overview"),
        (Page::Monitors, "window-nav-monitors"),
        (Page::Headsets, "window-nav-headsets"),
        (Page::Sound, "window-nav-sound"),
        (Page::Quality, "window-nav-quality"),
        (Page::Look, "window-nav-look"),
    ] {
        nav_item(ui, tk, st.page, page, id, out);
    }
    if first_run {
        ui.add_space(tk.th.shape.spacing);
        let (r, _) = ui.allocate_exact_size(
            vec2(ui.available_width(), tk.th.shape.stroke.max(1.0)),
            Sense::hover(),
        );
        ui.painter()
            .rect_filled(r.shrink2(vec2(12.0, 0.0)), 0.0, p.border);
        ui.add_space(tk.th.shape.spacing);
        nav_item(ui, tk, st.page, Page::FirstRun, "window-nav-first-run", out);
    }
    ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
        // The whole program quits from here as from the tray, while it runs.
        if matches!(conn, Conn::Live { .. }) {
            if w::button(ui, tk, &tk.t("window-quit-prostir"), Kind::Quiet, true).clicked() {
                out.push(Action::QuitProstir);
            }
            ui.add_space(tk.th.shape.spacing);
        }
        let (c, s) = status_line(tk, conn);
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(12.0, 20.0), Sense::hover());
            w::dot(ui, tk, r.center(), c);
            text(ui, s, tk.small(), p.text);
        });
    });
}

fn nav_item(ui: &mut Ui, tk: &Tk<'_>, current: Page, page: Page, id: &str, out: &mut Vec<Action>) {
    let p = tk.p;
    let (rect, resp) = ui.allocate_exact_size(
        vec2(ui.available_width(), tk.th.shape.control_height),
        Sense::click(),
    );
    let on = current == page;
    let h = ui.ctx().animate_bool_with_time(
        resp.id.with("h"),
        resp.hovered(),
        tk.secs(tk.th.motion.hover_ms),
    );
    let fill = if on {
        p.control
    } else {
        w::faded(p.control, h * 0.6)
    };
    ui.painter().rect_filled(rect, tk.r(), fill);
    let label = tk.t(id);
    let font = if on { tk.body_m() } else { tk.body() };
    let g =
        ui.painter()
            .layout_no_wrap(label.clone(), font, if on { p.text } else { p.text_muted });
    let tp = egui::pos2(rect.left() + 14.0, rect.center().y - g.size().y / 2.0);
    let tw = g.size().x;
    ui.painter().galley(tp, g, p.text);
    if on {
        // The headset menu marks its open tab with a blue line under the name.
        let bar = egui::Rect::from_min_size(egui::pos2(tp.x, rect.bottom() - 7.0), vec2(tw, 3.0));
        ui.painter()
            .rect_filled(bar, egui::CornerRadius::same(2), p.accent_ink);
    }
    tk.focus_ring(ui, &resp, tk.th.shape.radius);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, on, &label));
    if resp.clicked() {
        out.push(Action::Go(page));
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand);
}

/// A message after an action, above the page, until closed.
pub(super) fn notice(ui: &mut Ui, tk: &Tk<'_>, s: &str, out: &mut Vec<Action>) {
    egui::Frame::new()
        .fill(tk.p.surface)
        .stroke(Stroke::new(tk.th.shape.stroke, tk.p.danger))
        .corner_radius(tk.r())
        .inner_margin(egui::Margin::same((tk.th.shape.padding * 0.6).round() as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let close = tk.t("window-notice-close");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if w::button_named(
                        ui,
                        tk,
                        &tk.t("window-pair-close"),
                        &close,
                        Kind::Quiet,
                        true,
                    )
                    .clicked()
                    {
                        out.push(Action::Dismiss);
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        w::status(ui, tk, tk.p.danger, s);
                    });
                });
            });
        });
    ui.add_space(tk.th.shape.section_gap * 0.6);
}
