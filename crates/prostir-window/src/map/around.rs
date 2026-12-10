//! The editor of the headset's arrangement: the monitors as the eye sees them, the
//! circle around the user unrolled (degrees across and up, the same on both axes),
//! moved by dragging or with the arrow keys. Where a monitor stands is the headset's
//! to say, so a move is asked for and the map shows what came of it. The tiles and
//! labels it shares with the flat map are in the parent module.

use eframe::egui::{
    self, Align2, CornerRadius, Key, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};

use super::{Caption, Hand, MapEvent, MapState, Spot, colors, hover_text, label, screen_icon};
use crate::theme::mix;
use crate::widgets::{Tk, faded};

/// Always in the editor's view, whatever the monitors are: left, right, bottom, top in
/// degrees. A single monitor straight ahead is not blown up to the whole view.
const ALWAYS_SEEN: [f32; 4] = [-40.0, 40.0, -22.0, 22.0];
/// The most the view zooms in, in points per degree.
const MAX_SCALE: f32 = 12.0;
/// Between the lines of the grid, degrees.
const GRID: f32 = 30.0;
/// An arrow key moves a monitor this many degrees, and with Shift this many.
const STEP: f32 = 1.0;
const BIG_STEP: f32 = 5.0;
/// A drag shorter than this many degrees is no move.
const LEAST_MOVE: f32 = 0.05;
/// How much of its colour a monitor keeps in the editor when the headset is gone.
const PALE: f32 = 0.55;

/// An angle across, taken into the half circle either way from straight ahead, to a
/// hundredth of a degree.
pub fn across(yaw: f32) -> f64 {
    let wrapped = (yaw + 180.0).rem_euclid(360.0) - 180.0;
    // 180 is behind: it stays +180, never -180.
    let wrapped = if wrapped <= -180.0 { 180.0 } else { wrapped };
    // `+ 0.0`: never `-0.0`, which a request would write as it is.
    (f64::from(wrapped) * 100.0).round() / 100.0 + 0.0
}

/// An angle up, to within a quarter circle either way, to a hundredth of a degree.
pub fn up(pitch: f32) -> f64 {
    (f64::from(pitch.clamp(-90.0, 90.0)) * 100.0).round() / 100.0 + 0.0
}

/// What the editor lets the person do now.
#[derive(Clone, Copy, Debug)]
pub struct Editing {
    /// The monitors can be dragged and moved with the arrow keys.
    pub movable: bool,
    /// The monitors are shown pale: the headset is gone, and this is the last it said.
    pub faded: bool,
}

/// How far an angle across goes from `from` to `to`, degrees, the short way round: from
/// 170 to -170 is 20 (to 190), not -340, so a monitor asked to go over the back of the
/// user is shown there on the side it was dragged to.
pub fn shift_across(from: f32, to: f32) -> f32 {
    (to - from + 180.0).rem_euclid(360.0) - 180.0
}

/// The editor greyed out: why nothing can be shown or changed here.
pub fn around_off(ui: &mut Ui, tk: &Tk<'_>, height: f32, why: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    ui.painter().rect_filled(rect, tk.r_large(), tk.p.well);
    let label = egui::Label::new(
        egui::RichText::new(why)
            .font(tk.body())
            .color(tk.p.text_muted),
    )
    .selectable(false);
    // In a child of its own: the page goes on below the well, not below the text.
    let mut inside = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.shrink(tk.th.shape.padding * 2.0))
            .layout(egui::Layout::centered_and_justified(
                egui::Direction::TopDown,
            )),
    );
    inside.add(label);
}

/// The monitors of the headset's arrangement as the eye sees them: the circle around
/// the user unrolled, left and right across, up and down up. Straight ahead is the
/// line down the middle, the level of the eyes the line across; a grid every 30
/// degrees. The view fits every monitor (dragging an empty spot moves it, a double
/// click brings it back). `edit.movable`: the monitors can be dragged and moved with
/// the arrow keys, one degree at a time, five with Shift.
///
/// A monitor dragged stays where it is, with a ghost of it under the pointer; let go,
/// the move is an event, and the ghost stays (see `Spot::asked`) until the headset
/// has said where it put the monitor. Escape while it is held, or the moves ending
/// meanwhile (the headset gone, cinema on, a hand taking the monitor), puts it back
/// and asks for nothing.
pub fn around(
    ui: &mut Ui,
    tk: &Tk<'_>,
    st: &mut MapState,
    spots: &[Spot],
    selected: Option<(u8, u32)>,
    edit: Editing,
    height: f32,
) -> Vec<MapEvent> {
    let mut events = Vec::new();
    let (rect, bg) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click_and_drag());
    let p = tk.p;
    ui.painter().rect_filled(rect, tk.r_large(), p.well);
    bg.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, tk.t("window-mon-arc")));
    if st
        .hand
        .as_ref()
        .is_some_and(|h| !spots.iter().any(|s| (s.pc, s.id) == h.key))
    {
        st.hand = None;
    }
    // Escape puts a monitor held back where it was.
    if st.hand.is_some() && ui.input(|i| i.key_pressed(Key::Escape)) {
        st.hand = None;
    }

    // Where a spot's rectangle would be moved to by its ghost, degrees.
    let shift_of = |s: &Spot| {
        s.asked.map_or(Vec2::ZERO, |a| {
            vec2(shift_across(s.yaw, a[0]), a[1] - s.pitch)
        })
    };
    let (scale, origin) = if let Some(h) = &st.hand {
        (h.scale, h.origin)
    } else {
        // The view fits the monitors where the scene has them: a ghost goes where it
        // is asked to, and the view does not zoom out after it before the answer.
        let mut b = ALWAYS_SEEN;
        for s in spots {
            b = [
                b[0].min(s.edges[0]),
                b[1].max(s.edges[1]),
                b[2].min(s.edges[2]),
                b[3].max(s.edges[3]),
            ];
        }
        let pad = tk.th.shape.padding * 2.0;
        let scale = ((rect.width() - pad * 2.0) / (b[1] - b[0]))
            .min((rect.height() - pad * 2.0) / (b[3] - b[2]))
            .clamp(0.5, MAX_SCALE);
        let middle = vec2((b[0] + b[1]) / 2.0, (b[2] + b[3]) / 2.0);
        // The spot taken stays under the pointer, from where the button went down.
        if bg.drag_started() {
            st.pan_from = Some(st.pan);
        }
        if bg.dragged()
            && let (Some(from), Some(press), Some(now)) = (
                st.pan_from,
                ui.input(|i| i.pointer.press_origin()),
                bg.interact_pointer_pos(),
            )
        {
            st.pan = from + (now - press) / scale;
        }
        if bg.double_clicked() {
            st.pan = Vec2::ZERO;
        }
        (
            scale,
            rect.center() + (st.pan - vec2(middle.x, -middle.y)) * scale,
        )
    };
    let to_screen = |yaw: f32, pitch: f32| origin + vec2(yaw, -pitch) * scale;
    let rect_of = |e: [f32; 4]| Rect::from_min_max(to_screen(e[0], e[3]), to_screen(e[1], e[2]));

    let outer_clip = ui.clip_rect();
    ui.set_clip_rect(rect.intersect(outer_clip));
    grid(ui, tk, rect, origin, scale);

    // The selected one last, so it is on top where two touch.
    let mut order: Vec<&Spot> = spots.iter().collect();
    order.sort_by_key(|s| selected == Some((s.pc, s.id)));
    let gap = 3.0;
    for s in order {
        let key = (s.pc, s.id);
        let id = ui.scope_id().with(("spot", s.pc, s.id));
        let can_move = edit.movable && !s.held;
        if !can_move && st.hand.as_ref().is_some_and(|h| h.key == key) {
            // Moves ended while it was held: it goes back, nothing is asked.
            st.hand = None;
        }
        let held = st.hand.as_ref().filter(|h| h.key == key);
        let still = rect_of(s.edges).shrink(gap);
        let sense = if can_move {
            Sense::click_and_drag()
        } else {
            Sense::click()
        };
        let mut resp = ui.interact(still, id, sense);
        if st.hand.is_none() {
            resp = resp.on_hover_text(hover_text(&s.name, &s.detail));
        }
        let hover = ui.ctx().animate_bool_with_time(
            id.with("h"),
            resp.hovered(),
            tk.secs(tk.th.motion.hover_ms),
        );
        let on = selected == Some(key);
        let (fill, fg) = if s.other && !on {
            (mix(p.control, p.control_hover, hover), p.text_muted)
        } else {
            colors(tk, s.screen, on, hover)
        };
        let outline = if s.held {
            Stroke::new(tk.th.shape.stroke * 2.0, p.warning)
        } else if s.screen {
            Stroke::new(
                tk.th.shape.stroke * 1.5,
                mix(p.control_border, p.accent_ink, hover),
            )
        } else {
            Stroke::NONE
        };
        let k = if s.shown { 1.0 } else { 0.5 } * if edit.faded { PALE } else { 1.0 };
        // Where it is. While it is asked to go elsewhere, or held, it is dimmed.
        let away = held.is_some() || s.asked.is_some();
        let k_here = if away { k * 0.45 } else { k };
        ui.painter().rect(
            still,
            tk.r(),
            faded(fill, k_here),
            outline,
            StrokeKind::Inside,
        );
        if s.main {
            let bar = Rect::from_center_size(
                pos2(still.center().x, still.bottom() - 7.0),
                vec2(still.width() * 0.4, 3.0),
            );
            ui.painter()
                .rect_filled(bar, CornerRadius::same(2), faded(fg, 0.7 * k_here));
        }
        let caption = Caption {
            name: &s.name,
            size: &s.detail,
            main: s.main,
        };
        // A tile too small for its name has a monitor drawn on it instead (the name is
        // in its tooltip), never a name cut short.
        if !label(ui, tk, still, &caption, faded(fg, k_here), false) {
            screen_icon(ui, still, faded(fg, k_here));
        }
        tk.focus_ring(ui, &resp, tk.th.shape.radius);
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, &s.name));

        // Where it was asked to go, or where the pointer has it now.
        let ghost = match (held, s.asked) {
            (Some(h), _) => Some((h.at - h.from, true)),
            (None, Some(_)) => Some((shift_of(s) * scale * vec2(1.0, -1.0), false)),
            _ => None,
        };
        if let Some((by, lifted)) = ghost {
            let r = still.translate(by);
            if lifted {
                // The one lifted thing: it is in the hand, not on the desk.
                ui.painter().add(
                    egui::epaint::RectShape::filled(r.translate(vec2(0.0, 6.0)), tk.r(), p.shadow)
                        .with_blur_width(18.0),
                );
            }
            ui.painter().rect(
                r,
                tk.r(),
                faded(fill, k * 0.8),
                Stroke::new(tk.th.shape.focus_width, p.focus),
                StrokeKind::Inside,
            );
            if !label(ui, tk, r, &caption, faded(fg, k), false) {
                screen_icon(ui, r, faded(fg, k));
            }
        }

        let select = || {
            if s.pc == 0 {
                MapEvent::Select(s.id)
            } else {
                MapEvent::SelectOther { pc: s.pc, id: s.id }
            }
        };
        if resp.clicked() {
            events.push(select());
        }
        if resp.clicked() || resp.drag_started() {
            // A monitor taken with the pointer has the arrow keys, as one reached with Tab.
            resp.request_focus();
        }
        if resp.has_focus() {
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
            let (across_by, up_by, shift) = ui.input(|i| {
                let keys = |plus: Key, minus: Key| {
                    i.num_presses(plus) as f32 - i.num_presses(minus) as f32
                };
                (
                    keys(Key::ArrowRight, Key::ArrowLeft),
                    keys(Key::ArrowUp, Key::ArrowDown),
                    i.modifiers.shift,
                )
            });
            if can_move && (across_by != 0.0 || up_by != 0.0) {
                if !on {
                    events.push(select());
                }
                // From where it was last asked to go: the keys held down add up.
                let [yaw, pitch] = s.asked.unwrap_or([s.yaw, s.pitch]);
                let step = if shift { BIG_STEP } else { STEP };
                events.push(MapEvent::Around {
                    pc: s.pc,
                    id: s.id,
                    yaw: across(yaw + across_by * step),
                    pitch: up(pitch + up_by * step),
                });
            }
        }
        if can_move
            && resp.drag_started()
            && let Some(pos) = resp.interact_pointer_pos()
        {
            if !on {
                events.push(select());
            }
            // Where the button went down, not where the drag began a few points on.
            let from = ui.input(|i| i.pointer.press_origin()).unwrap_or(pos);
            st.hand = Some(Hand {
                key,
                scale,
                origin,
                from,
                at: pos,
            });
        }
        if resp.dragged()
            && let (Some(h), Some(pos)) = (&mut st.hand, resp.interact_pointer_pos())
        {
            h.at = pos;
        }
        if resp.drag_stopped()
            && let Some(h) = st.hand.take_if(|h| h.key == key)
        {
            let by = (h.at - h.from) / h.scale;
            if by.length() > LEAST_MOVE {
                events.push(MapEvent::Around {
                    pc: s.pc,
                    id: s.id,
                    yaw: across(s.yaw + by.x),
                    pitch: up(s.pitch - by.y),
                });
            }
        }
    }
    ui.set_clip_rect(outer_clip);

    if st.hand.is_some() || bg.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    } else if bg.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
    }
    events
}

/// The lines of the editor: the grid, the level of the eyes, straight ahead.
fn grid(ui: &Ui, tk: &Tk<'_>, rect: Rect, origin: Pos2, scale: f32) {
    let p = tk.p;
    let painter = ui.painter();
    let thin = Stroke::new(tk.th.shape.stroke.max(1.0), faded(p.border, 0.7));
    let strong = Stroke::new(tk.th.shape.stroke.max(1.0) * 1.5, faded(p.text_muted, 0.6));
    let font = tk.small();
    // The degrees that show: across, and up.
    let (left, right) = (
        (rect.left() - origin.x) / scale,
        (rect.right() - origin.x) / scale,
    );
    let (top, bottom) = (
        (origin.y - rect.top()) / scale,
        (origin.y - rect.bottom()) / scale,
    );
    let lines = |from: f32, to: f32| {
        let first = (from / GRID).ceil() as i32;
        let last = (to / GRID).floor() as i32;
        first..=last
    };
    for n in lines(left, right) {
        let x = origin.x + n as f32 * GRID * scale;
        let line = if n == 0 { strong } else { thin };
        painter.line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], line);
        if n != 0 {
            let text = format!("{}°", n * GRID as i32);
            let galley = painter.layout_no_wrap(text, font.clone(), faded(p.text_muted, 0.8));
            // After its line, and before it where there is no room after: never cut.
            let after = x + 3.0;
            let at = if after + galley.size().x <= rect.right() - 2.0 {
                after
            } else {
                x - 3.0 - galley.size().x
            };
            if at >= rect.left() + 2.0 {
                painter.galley(
                    pos2(at, rect.bottom() - 3.0 - galley.size().y),
                    galley,
                    p.text_muted,
                );
            }
        }
    }
    for n in lines(bottom, top) {
        let y = origin.y - n as f32 * GRID * scale;
        let line = if n == 0 { strong } else { thin };
        painter.line_segment([pos2(rect.left(), y), pos2(rect.right(), y)], line);
    }
    painter.text(
        pos2(origin.x + 4.0, rect.top() + 3.0),
        Align2::LEFT_TOP,
        tk.t("window-mon-ahead"),
        font,
        p.text_muted,
    );
}
