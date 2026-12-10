//! The monitor map. Flat: the displays as the PC's desktop has them, moved by dragging
//! or with the arrow keys, each landing against a neighbour ([`crate::snap`]). Around
//! you, the editor of the headset's arrangement: the monitors as the eye sees them,
//! the circle around the user unrolled (degrees across and up, the same on both
//! axes), moved by dragging or with the arrow keys; where a monitor stands is the
//! headset's to say, so a move is asked for and the map shows what came of it.

use eframe::egui::{Color32, CornerRadius, Pos2, Rect, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};

use prostir_lang::shortened;

use crate::snap;
use crate::theme::mix;
use crate::widgets::{Tk, faded};

mod around;
mod flat;

pub use around::{Editing, across, around, around_off, shift_across, up};
pub use flat::flat;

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

struct Drag {
    id: u32,
    /// Where the pointer took the tile, in desktop pixels from its top-left.
    grab: Vec2,
    scale: f32,
    origin: Pos2,
    at: Pos2,
}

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
/// `MIN_FONT`) over the size line (`body - small` smaller, not under
/// `MIN_FONT`); where both do not fit even at the smallest, the name alone as large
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
