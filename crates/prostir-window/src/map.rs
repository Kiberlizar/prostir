//! The monitor map. Flat: the displays as the PC's desktop has them, moved by dragging
//! or with the arrow keys, each landing against a neighbour ([`crate::snap`]). Around
//! you, the editor of the headset's arrangement: the monitors as the eye sees them,
//! the circle around the user unrolled (degrees across and up, the same on both
//! axes), moved by dragging or with the arrow keys; where a monitor stands is the
//! headset's to say, so a move is asked for and the map shows what came of it.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, Key, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2,
    pos2, vec2,
};

use prostir_lang::shortened;

use crate::snap;
use crate::theme::mix;
use crate::widgets::{Tk, faded};

/// One display as the map draws it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tile {
    pub id: u32,
    pub name: String,
    /// Width and height as written under the name.
    pub size: String,
    pub rect: snap::Rect,
    /// A screen of the PC itself (drawn with an outline: hardware, not a stream).
    pub pc: bool,
    /// Shown in the headset; dimmed when not.
    pub shown: bool,
    pub main: bool,
}

/// One monitor of the headset's arrangement as the editor draws it.
#[derive(Clone, Debug, PartialEq)]
pub struct Spot {
    /// Its PC (0: this one) and its number there.
    pub pc: u8,
    pub id: u32,
    pub name: String,
    /// Under the name: how far it is.
    pub detail: String,
    /// Where its centre is, degrees across (right above 0) and up.
    pub yaw: f32,
    pub pitch: f32,
    /// The rectangle the eye sees it as, degrees: left, right, bottom, top.
    pub edges: [f32; 4],
    /// Shown in the headset; dimmed when not.
    pub shown: bool,
    /// In a hand in the headset: it cannot be moved from here.
    pub held: bool,
    /// The main monitor of the PC.
    pub main: bool,
    /// A screen of the PC itself (drawn with an outline: hardware, not a stream).
    pub screen: bool,
    /// Of another PC (greyer).
    pub other: bool,
    /// Where it was asked to go and the scene does not have it yet: its centre.
    pub asked: Option<[f32; 2]>,
}

/// What happened on the map.
#[derive(Clone, Debug, PartialEq)]
pub enum MapEvent {
    Select(u32),
    /// A monitor of another PC.
    SelectOther {
        pc: u8,
        id: u32,
    },
    Place {
        id: u32,
        x: i32,
        y: i32,
    },
    /// Monitor `id` of PC `pc` is wanted with its centre at `yaw` degrees across and
    /// `pitch` up.
    Around {
        pc: u8,
        id: u32,
        yaw: f64,
        pitch: f64,
    },
}

/// The tile being dragged: its id, where the pointer has it, where it would land.
type Ghost = (u32, (i32, i32), Option<(i32, i32)>);

struct Drag {
    id: u32,
    /// Where the pointer took the tile, in desktop pixels from its top-left.
    grab: Vec2,
    scale: f32,
    origin: Pos2,
    at: Pos2,
}

/// Pulled into line within this many points on screen.
const MAGNET_POINTS: f32 = 10.0;

/// A monitor of the editor held by the pointer.
struct Hand {
    key: (u8, u32),
    /// Points per degree and where 0, 0 is, kept while it is held so the view does not
    /// swim.
    scale: f32,
    origin: Pos2,
    from: Pos2,
    at: Pos2,
}

#[derive(Default)]
pub struct MapState {
    drag: Option<Drag>,
    hand: Option<Hand>,
    /// The editor's view moved by dragging an empty spot, in degrees (across, down).
    pan: Vec2,
    /// `pan` when that drag began.
    pan_from: Option<Vec2>,
}

impl MapState {
    /// A monitor of the editor is held by the pointer now (its preview follows it).
    pub fn holding(&self) -> bool {
        self.hand.is_some()
    }
}

fn bounds(tiles: &[Tile]) -> Rect {
    tiles.iter().fold(Rect::NOTHING, |b, t| {
        b.union(Rect::from_min_size(
            pos2(t.rect.x as f32, t.rect.y as f32),
            vec2(t.rect.w as f32, t.rect.h as f32),
        ))
    })
}

/// The smallest font a tile's text goes down to before less of it is shown.
const MIN_FONT: f32 = 10.0;
/// Between the name and the size line.
const LINE_GAP: f32 = 2.0;

/// How a tile's text fits it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LabelFit {
    /// The name's font size.
    pub name: f32,
    /// The size line's font size; none: the size line is left out.
    pub size: Option<f32>,
    /// The name is shortened with an ellipsis.
    pub elided: bool,
}

/// The largest text that fits `room` (width, height): the name (at `body` down to
/// [`MIN_FONT`]) over the size line (`body - small` smaller, not under
/// [`MIN_FONT`]); where both do not fit even at the smallest, the name alone as large
/// as it fits; then the name shortened at the smallest; nothing where not even one
/// line of it fits. `measure(name, font)`: the size of the name (true) or of the size
/// line (false) at that font size.
pub fn fit_label(
    room: Vec2,
    body: f32,
    small: f32,
    has_size: bool,
    measure: impl Fn(bool, f32) -> Vec2,
) -> Option<LabelFit> {
    let body = body.max(MIN_FONT);
    let smaller = (body - small).max(0.0);
    let steps = || {
        let n = (body - MIN_FONT).ceil() as i32;
        (0..=n).map(move |i| (body - i as f32).max(MIN_FONT))
    };
    if has_size {
        for font in steps() {
            let size_font = (font - smaller).max(MIN_FONT);
            let (n, s) = (measure(true, font), measure(false, size_font));
            if n.x <= room.x && s.x <= room.x && n.y + LINE_GAP + s.y <= room.y {
                return Some(LabelFit {
                    name: font,
                    size: Some(size_font),
                    elided: false,
                });
            }
        }
    }
    for font in steps() {
        let n = measure(true, font);
        if n.x <= room.x && n.y <= room.y {
            return Some(LabelFit {
                name: font,
                size: None,
                elided: false,
            });
        }
    }
    // Shortened: at least a letter and the ellipsis across.
    let n = measure(true, MIN_FONT);
    (n.y <= room.y && room.x >= MIN_FONT * 1.2).then_some(LabelFit {
        name: MIN_FONT,
        size: None,
        elided: true,
    })
}

/// A tile's name and size, in full.
fn hover_text(name: &str, size: &str) -> String {
    if size.is_empty() {
        name.to_owned()
    } else {
        format!("{name}\n{size}")
    }
}

/// What a tile says about itself: its name, the line under it, and whether it is the
/// PC's main monitor (a bar at its foot).
struct Caption<'a> {
    name: &'a str,
    size: &'a str,
    main: bool,
}

/// The text of a tile: its name and the line under it, as large as fits. `ellipsis`: a
/// name too long for the tile may be shortened with one; without, it is not drawn then.
/// Whether any text was drawn.
fn label(ui: &Ui, tk: &Tk<'_>, r: Rect, t: &Caption<'_>, color: Color32, ellipsis: bool) -> bool {
    // Inside the tile, above the main monitor's bar.
    let mut room = r.shrink2(vec2(6.0, 4.0));
    if t.main {
        room.max.y = (r.bottom() - 11.0).max(room.min.y);
    }
    if room.width() <= 0.0 || room.height() <= 0.0 {
        return false;
    }
    let painter = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    let font = |size: f32, name: bool| tk.font(size, name);
    let galley = |text: &str, size: f32, name: bool| {
        painter.layout_no_wrap(text.to_owned(), font(size, name), color)
    };
    let fit = fit_label(
        room.size(),
        tk.th.type_.size_body,
        tk.th.type_.size_small,
        !t.size.is_empty(),
        |name, size| {
            let text = if name { t.name } else { t.size };
            galley(text, size, name).size()
        },
    );
    let Some(fit) = fit else {
        return false;
    };
    if fit.elided && !ellipsis {
        return false;
    }
    let name = if fit.elided {
        let short = shortened(t.name, |s| {
            galley(s, fit.name, true).size().x <= room.width()
        });
        let Some(short) = short else {
            return false;
        };
        galley(&short, fit.name, true)
    } else {
        galley(t.name, fit.name, true)
    };
    let size = fit
        .size
        .map(|s| painter.layout_no_wrap(t.size.to_owned(), font(s, false), faded(color, 0.85)));
    let height = name.size().y + size.as_ref().map_or(0.0, |g| LINE_GAP + g.size().y);
    let mut y = room.center().y - height / 2.0;
    let x = |w: f32| room.center().x - w / 2.0;
    let name_height = name.size().y;
    painter.galley(pos2(x(name.size().x), y), name, color);
    y += name_height + LINE_GAP;
    if let Some(g) = size {
        painter.galley(pos2(x(g.size().x), y), g, color);
    }
    true
}

/// A small monitor drawn in `color` in the middle of `r`, for a tile too small for its
/// name (the name is in the tooltip). Nothing where not even that fits.
fn screen_icon(ui: &Ui, r: Rect, color: Color32) {
    let side = (r.width() / 1.6).min(r.height() * 0.6).min(18.0);
    if side < 8.0 {
        return;
    }
    let body = Rect::from_center_size(
        r.center() - vec2(0.0, side * 0.1),
        vec2(side * 1.4, side * 0.9),
    );
    let stroke = Stroke::new(1.5, color);
    let painter = ui.painter();
    painter.rect_stroke(body, CornerRadius::same(2), stroke, StrokeKind::Inside);
    let foot = body.center_bottom() + vec2(0.0, side * 0.3);
    painter.line_segment([body.center_bottom(), foot], stroke);
    painter.line_segment(
        [foot - vec2(side * 0.3, 0.0), foot + vec2(side * 0.3, 0.0)],
        stroke,
    );
}

/// A tile's fill and text colours; `hardware`: a screen of the PC itself.
fn colors(tk: &Tk<'_>, hardware: bool, selected: bool, hover: f32) -> (Color32, Color32) {
    let p = tk.p;
    if selected {
        (p.accent, p.accent_text)
    } else if hardware {
        (p.screen_pc, p.screen_text)
    } else {
        (mix(p.screen, p.control_hover, hover * 0.5), p.screen_text)
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    /// About as the window's font measures: 0.55 of the size across a letter, 1.25 of
    /// it a line.
    fn measure(name: &str, size: &str) -> impl Fn(bool, f32) -> Vec2 {
        let (name, size) = (name.chars().count(), size.chars().count());
        move |is_name, font| {
            let n = if is_name { name } else { size };
            vec2(n as f32 * 0.55 * font, font * 1.25)
        }
    }

    fn fit(room: (f32, f32), name: &str, size: &str) -> Option<LabelFit> {
        fit_label(
            vec2(room.0, room.1),
            15.0,
            13.0,
            !size.is_empty(),
            measure(name, size),
        )
    }

    /// Whatever is shown stays inside the room.
    fn inside(room: (f32, f32), name: &str, size: &str, f: LabelFit) {
        let m = measure(name, size);
        let n = m(true, f.name);
        let mut height = n.y;
        if !f.elided {
            assert!(n.x <= room.0, "{name} at {f:?} in {room:?}");
        }
        if let Some(s) = f.size {
            let s = m(false, s);
            assert!(s.x <= room.0, "{size} at {f:?} in {room:?}");
            height += LINE_GAP + s.y;
        }
        assert!(height <= room.1, "{f:?} in {room:?}");
        assert!(f.name >= MIN_FONT && f.size.is_none_or(|s| s >= MIN_FONT));
    }

    #[test]
    fn an_angle_across_is_taken_into_the_half_circle_either_way() {
        assert_eq!(across(190.0), -170.0);
        assert_eq!(across(-190.0), 170.0);
        assert_eq!(across(180.0), 180.0);
        assert_eq!(across(-180.0), 180.0);
        assert_eq!(across(14.996), 15.0);
        assert_eq!(across(-360.0), 0.0);
        assert!(across(-0.001).is_sign_positive(), "never -0.0");
    }

    /// Over the back of the user the ghost stays on the side the monitor was taken to.
    #[test]
    fn a_shift_across_goes_the_short_way_round() {
        assert_eq!(shift_across(170.0, -170.0), 20.0);
        assert_eq!(shift_across(-170.0, 170.0), -20.0);
        assert_eq!(shift_across(0.0, 5.0), 5.0);
        assert_eq!(shift_across(-30.0, 40.0), 70.0);
        assert_eq!(shift_across(90.0, -90.0), -180.0);
    }

    #[test]
    fn an_angle_up_stays_within_a_quarter_circle_either_way() {
        assert_eq!(up(95.0), 90.0);
        assert_eq!(up(-95.0), -90.0);
        assert_eq!(up(12.344), 12.34);
        assert!(up(-0.001).is_sign_positive(), "never -0.0");
    }

    #[test]
    fn a_wide_tile_has_both_lines_at_full_size() {
        let f = fit((200.0, 100.0), "Prostir-1", "2560 × 1440").unwrap();
        assert_eq!(
            f,
            LabelFit {
                name: 15.0,
                size: Some(13.0),
                elided: false
            }
        );
    }

    /// A portrait or a scaled monitor: smaller text first, then the name alone, then
    /// shortened; never outside the tile.
    #[test]
    fn a_narrow_tile_shrinks_the_text_then_drops_the_size_then_shortens() {
        let (name, size) = ("Prostir-3", "1440 × 2560 · 125 %");
        let shrunk = fit((110.0, 100.0), name, size).unwrap();
        assert!(shrunk.name < 15.0 && shrunk.size.is_some() && !shrunk.elided);
        inside((110.0, 100.0), name, size, shrunk);

        let alone = fit((60.0, 100.0), name, size).unwrap();
        assert_eq!(alone.size, None);
        assert!(!alone.elided);
        inside((60.0, 100.0), name, size, alone);

        let short = fit((30.0, 100.0), name, size).unwrap();
        assert!(short.elided);
        assert_eq!(short.name, MIN_FONT);
        inside((30.0, 100.0), name, size, short);
    }

    #[test]
    fn a_low_tile_keeps_one_line_and_a_tiny_one_none() {
        let (name, size) = ("Prostir-2", "2560 × 1440");
        let one = fit((200.0, 20.0), name, size).unwrap();
        assert_eq!(one.size, None);
        inside((200.0, 20.0), name, size, one);
        assert_eq!(fit((200.0, 8.0), name, size), None);
        assert_eq!(fit((6.0, 100.0), name, size), None);
    }

    #[test]
    fn every_room_gets_text_that_fits_it() {
        let (name, size) = ("Prostir-12", "3840 × 2160 · 150 %");
        for w in (4..300).step_by(7) {
            for h in (4..120).step_by(5) {
                let room = (w as f32, h as f32);
                if let Some(f) = fit(room, name, size) {
                    inside(room, name, size, f);
                }
            }
        }
    }
}
