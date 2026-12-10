//! The flat map: the displays as the PC's desktop has them, moved by dragging or with
//! the arrow keys, each landing against a neighbour ([`crate::snap`]). The tiles and
//! labels it shares with the editor of the headset's arrangement are in the parent
//! module.

use eframe::egui::{self, CornerRadius, Key, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use super::{Caption, Drag, MapEvent, MapState, Tile, colors, hover_text, label};
use crate::snap;
use crate::theme::mix;
use crate::widgets::{Tk, faded};

/// The tile being dragged: its id, where the pointer has it, where it would land.
type Ghost = (u32, (i32, i32), Option<(i32, i32)>);

/// Pulled into line within this many points on screen.
const MAGNET_POINTS: f32 = 10.0;

fn bounds(tiles: &[Tile]) -> Rect {
    tiles.iter().fold(Rect::NOTHING, |b, t| {
        b.union(Rect::from_min_size(
            pos2(t.rect.x as f32, t.rect.y as f32),
            vec2(t.rect.w as f32, t.rect.h as f32),
        ))
    })
}

/// The flat map; `editable`: the displays can be moved (not while a headset arranges
/// them).
pub fn flat(
    ui: &mut Ui,
    tk: &Tk<'_>,
    st: &mut MapState,
    tiles: &[Tile],
    selected: Option<u32>,
    height: f32,
    editable: bool,
) -> Vec<MapEvent> {
    let mut events = Vec::new();
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let p = tk.p;
    ui.painter().rect_filled(rect, tk.r_large(), p.well);
    if tiles.is_empty() {
        return events;
    }
    if st
        .drag
        .as_ref()
        .is_some_and(|d| !tiles.iter().any(|t| t.id == d.id))
    {
        st.drag = None;
    }
    // Fit while at rest; keep the scale while dragging so the map does not swim.
    let (scale, origin) = if let Some(d) = &st.drag {
        (d.scale, d.origin)
    } else {
        let bb = bounds(tiles);
        let pad = tk.th.shape.padding * 2.0;
        let s = ((rect.width() - pad * 2.0) / bb.width())
            .min((rect.height() - pad * 2.0) / bb.height())
            .min(0.12);
        (
            s,
            rect.center() - bb.size() * s / 2.0 - bb.min.to_vec2() * s,
        )
    };
    let magnet = (MAGNET_POINTS / scale).round() as i32;
    let to_screen = |r: snap::Rect| {
        Rect::from_min_size(
            origin + vec2(r.x as f32, r.y as f32) * scale,
            vec2(r.w as f32, r.h as f32) * scale,
        )
    };
    // Tiles are drawn with a gap between them, so touching monitors still read as two.
    let gap = 3.0;
    let others = |id: u32| -> Vec<snap::Rect> {
        tiles
            .iter()
            .filter(|t| t.id != id)
            .map(|t| t.rect)
            .collect()
    };

    // Where the dragged tile is under the pointer, and where it would land.
    let ghost: Option<Ghost> = if let Some(d) = &st.drag
        && let Some(t) = tiles.iter().find(|t| t.id == d.id)
    {
        let want = ((d.at - origin) / scale - d.grab).round();
        let want = (want.x as i32, want.y as i32);
        let land = snap::snap(&others(t.id), (t.rect.w, t.rect.h), want, magnet);
        Some((t.id, want, land))
    } else {
        None
    };

    let mut order: Vec<&Tile> = tiles.iter().collect();
    if let Some((id, ..)) = ghost {
        order.sort_by_key(|t| t.id == id);
    }
    for t in order {
        let id = ui.scope_id().with(("monitor", t.id));
        let dragging = ghost.filter(|g| g.0 == t.id);
        let r = match dragging {
            Some((_, want, _)) => to_screen(t.rect.at(want)),
            None => to_screen(t.rect),
        }
        .shrink(gap);
        let sense = if editable {
            Sense::click_and_drag()
        } else {
            Sense::click()
        };
        let mut resp = ui.interact(r, id, sense);
        if st.drag.is_none() {
            // The whole name and size, also where the tile has room for less.
            resp = resp.on_hover_text(hover_text(&t.name, &t.size));
        }
        let h = ui.ctx().animate_bool_with_time(
            id.with("h"),
            resp.hovered(),
            tk.secs(tk.th.motion.hover_ms),
        );
        let on = selected == Some(t.id);
        let (fill, fg) = colors(tk, t.pc, on, h);
        if dragging.is_some() {
            // The one lifted thing on the page: it is in the hand, not on the desk.
            ui.painter().add(
                egui::epaint::RectShape::filled(r.translate(vec2(0.0, 6.0)), tk.r(), p.shadow)
                    .with_blur_width(18.0),
            );
        }
        let k = if t.shown { 1.0 } else { 0.5 };
        ui.painter().rect(
            r,
            tk.r(),
            faded(fill, k),
            if t.pc {
                Stroke::new(
                    tk.th.shape.stroke * 1.5,
                    mix(p.control_border, p.accent_ink, h),
                )
            } else {
                Stroke::NONE
            },
            StrokeKind::Inside,
        );
        if t.main {
            // The panel lives on the main monitor: a short bar where it sits.
            let bar = Rect::from_center_size(
                pos2(r.center().x, r.bottom() - 7.0),
                vec2(r.width() * 0.4, 3.0),
            );
            ui.painter()
                .rect_filled(bar, CornerRadius::same(2), faded(fg, 0.7));
        }
        let caption = Caption {
            name: &t.name,
            size: &t.size,
            main: t.main,
        };
        label(ui, tk, r, &caption, faded(fg, k), true);
        tk.focus_ring(ui, &resp, tk.th.shape.radius);
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, &t.name));

        if resp.clicked() {
            events.push(MapEvent::Select(t.id));
        }
        if resp.has_focus() && editable {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    id,
                    egui::EventFilter {
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        ..Default::default()
                    },
                );
            });
            let dir = ui.input(|i| {
                [
                    (Key::ArrowLeft, (-1, 0)),
                    (Key::ArrowRight, (1, 0)),
                    (Key::ArrowUp, (0, -1)),
                    (Key::ArrowDown, (0, 1)),
                ]
                .into_iter()
                .find(|(k, _)| i.key_pressed(*k))
                .map(|(_, d)| d)
            });
            if let Some(d) = dir {
                if !on {
                    events.push(MapEvent::Select(t.id));
                }
                if let Some((x, y)) = snap::step(&others(t.id), t.rect, d, 0) {
                    events.push(MapEvent::Place { id: t.id, x, y });
                }
            }
        }
        if resp.drag_started()
            && let Some(pos) = resp.interact_pointer_pos()
        {
            if !on {
                events.push(MapEvent::Select(t.id));
            }
            let grab = (pos - origin) / scale - vec2(t.rect.x as f32, t.rect.y as f32);
            st.drag = Some(Drag {
                id: t.id,
                grab,
                scale,
                origin,
                at: pos,
            });
        }
        if resp.dragged()
            && let (Some(d), Some(pos)) = (&mut st.drag, resp.interact_pointer_pos())
        {
            d.at = pos;
        }
        if resp.drag_stopped() {
            if let Some((id, _, Some((x, y)))) = ghost
                && (x, y) != (t.rect.x, t.rect.y)
            {
                events.push(MapEvent::Place { id, x, y });
            }
            st.drag = None;
        }
    }
    if let Some((id, _, Some(land))) = ghost
        && let Some(t) = tiles.iter().find(|t| t.id == id)
    {
        let r = to_screen(t.rect.at(land)).shrink(gap);
        ui.painter().rect_stroke(
            r,
            tk.r(),
            Stroke::new(tk.th.shape.focus_width, p.focus),
            StrokeKind::Inside,
        );
    }
    if st.drag.is_some() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    }
    events
}
