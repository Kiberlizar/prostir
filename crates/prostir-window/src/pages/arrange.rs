//! The editor of the headset's arrangement, on the Monitors page: the monitors as the
//! eye sees them (`map::around`), the distance and size of the one selected, and the
//! arrangement's own settings (layout, curve, distance, following, cinema, lock, line
//! up, in front of me, reset). The headset decides where a monitor stands; the editor
//! asks, shows what was asked until the headset says, then what it did.

use super::*;
use crate::edit::{EditNote, Key, Placements, Tuning};
use crate::map::Spot;
use crate::widgets::Span;

/// Metres in an inch.
const INCH: f64 = 0.0254;

/// How long the headset may take to answer before the editor says it does not.
const SLOW_SECONDS: f64 = 4.0;

/// What the editor can do now, and why not.
pub(super) struct Standing<'a> {
    /// The headset's arrangement (the last it said, once the headset has gone).
    pub scene: Option<&'a Scene>,
    /// Monitors can be placed, and the distance of the whole arrangement changed.
    pub movable: bool,
    /// The arrangement's other settings can be changed.
    pub commands: bool,
    /// Why not, as a message id.
    pub why: Option<&'static str>,
}

pub(super) fn standing<'a>(v: &View<'_, '_>, s: &'a State) -> Standing<'a> {
    let Some(scene) = s.scene.as_ref() else {
        let main = s
            .headsets
            .iter()
            .any(|h| h.session.as_ref().is_some_and(|x| x.main));
        return Standing {
            scene: None,
            movable: false,
            commands: false,
            why: Some(if main {
                "window-mon-edit-lacks"
            } else {
                "window-mon-edit-waiting"
            }),
        };
    };
    if !scene.live {
        return Standing {
            scene: Some(scene),
            movable: false,
            commands: false,
            why: Some("window-mon-edit-off"),
        };
    }
    let (movable, why) = if scene.cinema {
        (false, Some("window-mon-edit-cinema"))
    } else if v.ui.unsupported.contains("place_around") {
        (false, Some("window-mon-edit-lacks"))
    } else {
        (true, None)
    };
    Standing {
        scene: Some(scene),
        movable,
        commands: true,
        why,
    }
}

/// `1.4` as `1.4 m` (or `1,4 m`): to a centimetre, without a zero at its end.
fn metres(tk: &Tk<'_>, m: f64) -> String {
    let n = format!("{m:.2}");
    let n = n.trim_end_matches('0').trim_end_matches('.');
    tk.f("window-mon-metres", &[("n", decimal(tk, n).into())])
}

/// `43″`.
fn inches(tk: &Tk<'_>, n: f64) -> String {
    tk.f("window-mon-inches", &[("n", format!("{n:.0}").into())])
}

/// The monitor of the scene by its PC and number.
fn monitor_of(scene: &Scene, (pc, id): Key) -> Option<&SceneMonitor> {
    if pc == 0 {
        scene.monitors.iter().find(|m| m.id == id)
    } else {
        scene
            .others
            .iter()
            .find(|o| (o.pc, o.monitor.id) == (pc, id))
            .map(|o| &o.monitor)
    }
}

/// How a monitor of another PC is named: its PC's name, and its place among that PC's
/// monitors where it has more than one.
fn other_name(tk: &Tk<'_>, scene: &Scene, o: &OtherMonitor) -> String {
    let pc = scene
        .pcs
        .iter()
        .find(|p| p.pc == o.pc)
        .map(|p| p.name.as_str())
        .filter(|n| !n.is_empty())
        .map_or_else(|| tk.t("window-mon-other-pc"), str::to_owned);
    let of_pc: Vec<_> = scene.others.iter().filter(|x| x.pc == o.pc).collect();
    match of_pc.iter().position(|x| x.monitor.id == o.monitor.id) {
        Some(i) if of_pc.len() > 1 => tk.f(
            "window-mon-other-n",
            &[("pc", pc.into()), ("n", (i + 1).into())],
        ),
        _ => pc,
    }
}

/// The edges of `m` as a flat face turned to the eye, degrees.
fn flat_edges(m: &SceneMonitor) -> Edges {
    let half = |size: f64| (size / 2.0 / m.distance_m.max(0.01)).atan().to_degrees();
    let (across, up) = (half(m.width_m), half(m.height_m));
    Edges {
        left: m.yaw - across,
        right: m.yaw + across,
        bottom: m.pitch - up,
        top: m.pitch + up,
    }
}

/// The monitors of the scene as the map draws them, those of this PC first.
pub(super) fn spots(tk: &Tk<'_>, edit: &Placements, s: &State, scene: &Scene) -> Vec<Spot> {
    let spot = |pc: u8, m: &SceneMonitor, name: String, screen: bool, main: bool| {
        // What the PC worked out for every client; where it says nothing (a service that
        // does not know the edges yet) the monitor as a flat face turned to the eye.
        let e = if m.seen == Edges::default() {
            flat_edges(m)
        } else {
            m.seen
        };
        let (left, mut right) = (e.left as f32, e.right as f32);
        if right < left {
            // Across the back of the user, the way round.
            right += 360.0;
        }
        Spot {
            pc,
            id: m.id,
            name,
            detail: metres(tk, m.distance_m),
            yaw: m.yaw as f32,
            pitch: m.pitch as f32,
            edges: [left, right, e.bottom as f32, e.top as f32],
            shown: m.shown,
            held: m.held,
            main,
            screen,
            other: pc != 0,
            asked: edit
                .asked((pc, m.id))
                .and_then(|a| a.yaw.zip(a.pitch))
                .map(|(yaw, pitch)| [yaw as f32, pitch as f32]),
        }
    };
    let mut out = Vec::new();
    for m in &scene.monitors {
        let d = s.display(m.id);
        let name = d.map_or_else(|| m.id.to_string(), |d| display_name(tk, d));
        let screen = d.is_some_and(|d| d.kind == DisplayKind::Physical);
        out.push(spot(0, m, name, screen, s.primary == Some(m.id)));
    }
    for o in &scene.others {
        out.push(spot(
            o.pc,
            &o.monitor,
            other_name(tk, scene, o),
            false,
            false,
        ));
    }
    out
}

/// What the map did: a monitor selected, or moved.
pub(super) fn on_event(v: &mut View<'_, '_>, scene: Option<&Scene>, e: &MapEvent) {
    match *e {
        MapEvent::Select(id) => {
            v.ui.selected = Some(id);
            v.ui.selected_other = None;
        }
        MapEvent::SelectOther { pc, id } => {
            v.ui.selected_other = Some((pc, id));
            v.ui.selected = None;
        }
        MapEvent::Place { id, x, y } => v.send(Request::Place { id, x, y }),
        MapEvent::Around { pc, id, yaw, pitch } => {
            let seen = scene.map(|s| s.seq);
            v.send(Request::PlaceAround {
                pc,
                id,
                seen,
                yaw: Some(yaw),
                pitch: Some(pitch),
                distance_m: None,
                width_m: None,
            });
        }
    }
}

/// Under the map: why monitors cannot be moved now, and what the headset said to the
/// last ask.
pub(super) fn notes(ui: &mut Ui, v: &View<'_, '_>, st: &Standing<'_>) {
    let tk = v.tk;
    let p = tk.p;
    if let Some(why) = st.why {
        let color = if st.commands { p.warning } else { p.text_muted };
        w::status(ui, tk, color, &tk.t(why));
    }
    match v.ui.edit_note {
        Some(EditNote::Stale) => w::status(ui, tk, p.warning, &tk.t("window-mon-edit-stale")),
        Some(EditNote::Busy) => w::status(ui, tk, p.warning, &tk.t("window-mon-edit-busy")),
        None => {}
    }
    if v.ui
        .edit
        .waiting_since()
        .is_some_and(|since| v.now - since > SLOW_SECONDS)
    {
        w::status(ui, tk, p.warning, &tk.t("window-mon-edit-slow"));
    }
}

/// A slider's value while it is held, if it is `which` that is held.
fn held(v: &View<'_, '_>, which: Tuning) -> Option<f64> {
    v.ui.slider.filter(|(t, _)| *t == which).map(|(_, x)| x)
}

/// `value` while a slider is held: the one held is shown where the pointer has it; let
/// go, what it is for is asked of the headset.
fn moved(v: &mut View<'_, '_>, which: Tuning, now: Option<(f64, bool)>) -> Option<f64> {
    let (value, done) = now?;
    if done {
        v.ui.slider = None;
        Some(value)
    } else {
        v.ui.slider = Some((which, value));
        None
    }
}

/// Distance and size of a monitor of the arrangement, with sliders: what is let go is
/// asked of the headset.
pub(super) fn tuning(ui: &mut Ui, v: &mut View<'_, '_>, st: &Standing<'_>, key: Key) {
    let (Some(scene), tk) = (st.scene, v.tk) else {
        return;
    };
    let Some(m) = monitor_of(scene, key) else {
        return;
    };
    let p = tk.p;
    let can = st.movable && !m.held;
    let asked = v.ui.edit.asked(key).cloned();
    let (pc, id) = key;
    let ask = |distance_m: Option<f64>, width_m: Option<f64>| Request::PlaceAround {
        pc,
        id,
        seen: Some(scene.seq),
        yaw: None,
        pitch: None,
        distance_m,
        width_m,
    };

    let distance = asked
        .as_ref()
        .and_then(|a| a.distance_m)
        .unwrap_or(m.distance_m);
    let label = tk.t("window-mon-distance");
    let which = Tuning::Distance(key);
    let shown = held(v, which).unwrap_or(distance);
    let span = Span {
        min: scene.near_m,
        max: scene.far_m,
        step: 0.1,
        log: false,
    };
    let changed = slider_row(ui, tk, &label, None, &metres(tk, shown), shown, span, can);
    if let Some(d) = moved(v, which, changed) {
        let d = (d.clamp(span.min, span.max) * 100.0).round() / 100.0;
        v.send(ask(Some(d), None));
    }

    // The size is a diagonal in inches, as monitors are sold; the headset takes a width.
    let aspect = if m.width_m > 0.0 {
        (m.height_m / m.width_m).hypot(1.0)
    } else {
        1.0
    };
    let width = asked.and_then(|a| a.width_m).unwrap_or(m.width_m);
    let label = tk.t("window-mon-diagonal");
    let which = Tuning::Size(key);
    let diagonal = width * aspect / INCH;
    let shown = held(v, which).unwrap_or(diagonal);
    let span = Span {
        min: scene.width_min_m * aspect / INCH,
        max: scene.width_max_m * aspect / INCH,
        step: 1.0,
        log: true,
    };
    ui.add_space(tk.th.shape.padding * 0.5);
    let changed = slider_row(ui, tk, &label, None, &inches(tk, shown), shown, span, can);
    if let Some(d) = moved(v, which, changed) {
        let inches = (d.clamp(span.min, span.max) * 2.0).round() / 2.0;
        let width = (inches * INCH / aspect).clamp(scene.width_min_m, scene.width_max_m);
        v.send(ask(None, Some((width * 1000.0).round() / 1000.0)));
    }
    if m.held {
        ui.add_space(tk.th.shape.spacing);
        text(ui, tk.t("window-mon-held"), tk.small(), p.text_muted);
    }
}

/// A slider with its title on the line over it, the value written at the other end of
/// that line, and what the slider is for under the title where there is a word on it.
#[expect(
    clippy::too_many_arguments,
    reason = "a slider is its title, its note, its value as text and as a number, its span and whether it works"
)]
fn slider_row(
    ui: &mut Ui,
    tk: &Tk<'_>,
    title: &str,
    note: Option<&str>,
    shown: &str,
    value: f64,
    span: Span,
    enabled: bool,
) -> Option<(f64, bool)> {
    // Ends that leave no room (a headset that said none) leave nothing to move.
    let enabled = enabled
        && span.min.is_finite()
        && span.max.is_finite()
        && span.max > span.min
        && (!span.log || span.min > 0.0);
    let color = if enabled { tk.p.text } else { tk.p.text_muted };
    let line = vec2(ui.available_width(), tk.th.type_.size_body * 1.6);
    ui.allocate_ui_with_layout(line, Layout::right_to_left(Align::Center), |ui| {
        text(ui, shown, tk.body_m(), color);
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            text(ui, title, tk.body_m(), tk.p.text);
        });
    });
    if let Some(note) = note {
        text(ui, note, tk.small(), tk.p.text_muted);
    }
    let width = ui.available_width();
    w::slider_in(ui, tk, title, value, span, width, enabled)
}

/// The card of the selected monitor of another PC: its name, whose it is, and its
/// distance and size.
pub(super) fn other_selected(ui: &mut Ui, v: &mut View<'_, '_>, st: &Standing<'_>, key: Key) {
    let tk = v.tk;
    let p = tk.p;
    let Some(o) = st.scene.and_then(|sc| {
        sc.others
            .iter()
            .find(|o| (o.pc, o.monitor.id) == key)
            .zip(Some(sc))
    }) else {
        text(ui, tk.t("window-mon-none"), tk.body(), p.text_muted);
        return;
    };
    let (o, scene) = o;
    text(ui, other_name(tk, scene, o), tk.heading(), p.text);
    text(ui, tk.t("window-mon-other-pc"), tk.small(), p.text_muted);
    w::divider(ui, tk);
    tuning(ui, v, st, key);
}

/// The arrangement's own settings, side by side in two columns: layout, curve and
/// distance; following, cinema, lock, and the three buttons.
pub(super) fn arrangement(ui: &mut Ui, v: &mut View<'_, '_>, st: &Standing<'_>) {
    let tk = v.tk;
    let default = Scene::default();
    let scene = st.scene.unwrap_or(&default);
    let can = st.commands;
    w::section_title(ui, tk, &tk.t("window-mon-arrange"));
    w::card(ui, tk, |ui| {
        ui.horizontal_top(|ui| {
            let total = ui.available_width();
            let gap = tk.th.shape.padding * 1.5;
            let left = (total - gap) * 0.56;
            ui.allocate_ui_with_layout(vec2(left, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_min_width(left);
                layout_and_curve(ui, v, scene, can);
                ui.add_space(tk.th.shape.padding * 0.75);
                whole_distance(ui, v, st, scene);
            });
            ui.add_space(gap - tk.th.shape.spacing);
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), 0.0),
                Layout::top_down(Align::Min),
                |ui| {
                    switches(ui, v, scene, can);
                    ui.add_space(tk.th.shape.padding * 0.75);
                    buttons(ui, v, can);
                },
            );
        });
    });
}

/// "Layout" and "Curve": a title and the choices under it.
fn layout_and_curve(ui: &mut Ui, v: &mut View<'_, '_>, scene: &Scene, can: bool) {
    let tk = v.tk;
    let p = tk.p;
    let modes = [
        tk.t("window-mon-mode-around"),
        tk.t("window-mon-mode-wall"),
        tk.t("window-mon-mode-lying"),
    ];
    let modes: Vec<&str> = modes.iter().map(String::as_str).collect();
    let current = match scene.mode {
        SceneMode::Around => 0,
        SceneMode::Wall => 1,
        SceneMode::Lying => 2,
        SceneMode::Other => usize::MAX,
    };
    text(ui, tk.t("window-mon-mode"), tk.body_m(), p.text);
    ui.add_space(tk.th.shape.spacing * 0.5);
    let within = ui.available_width();
    if let Some(i) = w::segmented_within(ui, tk, &modes, current, can, within) {
        v.send(Request::Preset { preset: i as u8 });
    }

    ui.add_space(tk.th.shape.padding * 0.75);
    let curves_ok = scene.curves && !v.ui.unsupported.contains("curve");
    let curves = [
        tk.t("window-mon-curve-flat"),
        tk.t("window-mon-curve-gentle"),
        tk.t("window-mon-curve-strong"),
    ];
    let curves: Vec<&str> = curves.iter().map(String::as_str).collect();
    let current = match scene.curve {
        SceneCurve::Flat => 0,
        SceneCurve::Gentle => 1,
        SceneCurve::Strong => 2,
        SceneCurve::Other => usize::MAX,
    };
    text(ui, tk.t("window-mon-curve"), tk.body_m(), p.text);
    ui.add_space(tk.th.shape.spacing * 0.5);
    let within = ui.available_width();
    if let Some(i) = w::segmented_within(ui, tk, &curves, current, can && curves_ok, within) {
        let curve = [SceneCurve::Flat, SceneCurve::Gentle, SceneCurve::Strong][i];
        v.send(Request::Curve { curve });
    }
    if can && !curves_ok {
        ui.add_space(tk.th.shape.spacing * 0.5);
        text(ui, tk.t("window-mon-curve-none"), tk.small(), p.text_muted);
    }
}

/// The distance of the whole arrangement.
fn whole_distance(ui: &mut Ui, v: &mut View<'_, '_>, st: &Standing<'_>, scene: &Scene) {
    let tk = v.tk;
    let label = tk.t("window-mon-distance");
    let desc = tk.t("window-mon-distance-all");
    let can = st.movable;
    let asked = v.ui.whole_distance.map(|(d, _)| d);
    let shown = held(v, Tuning::Whole).or(asked).unwrap_or(scene.distance_m);
    let span = Span {
        min: scene.near_m,
        max: scene.far_m,
        step: 0.1,
        log: false,
    };
    let changed = slider_row(
        ui,
        tk,
        &label,
        Some(&desc),
        &metres(tk, shown),
        shown,
        span,
        can,
    );
    if let Some(d) = moved(v, Tuning::Whole, changed) {
        let d = (d.clamp(span.min, span.max) * 100.0).round() / 100.0;
        v.send(Request::Distance { distance_m: d });
    }
}

/// A switch of the arrangement: its text, whether it is on, and what turning it asks.
type Switch = (&'static str, bool, fn(bool) -> Request);

/// "Follow my head", "Cinema", "Locked".
fn switches(ui: &mut Ui, v: &mut View<'_, '_>, scene: &Scene, can: bool) {
    let tk = v.tk;
    let rows: [Switch; 3] = [
        ("window-mon-follow", scene.follow, |on| Request::Follow {
            on,
        }),
        ("window-mon-cinema", scene.cinema, |on| Request::Cinema {
            on,
        }),
        ("window-mon-locked", scene.locked, |on| Request::Lock { on }),
    ];
    for (i, (id, on, request)) in rows.into_iter().enumerate() {
        if i > 0 {
            ui.add_space(tk.th.shape.padding * 0.5);
        }
        let label = tk.t(id);
        w::row(ui, tk, &label, None, |ui| {
            if let Some(on) = w::switch(ui, tk, &label, on, can) {
                v.send(request(on));
            }
        });
    }
}

/// "Line up", "In front of me" and "Reset", which asks first.
fn buttons(ui: &mut Ui, v: &mut View<'_, '_>, can: bool) {
    let tk = v.tk;
    let p = tk.p;
    if !can {
        // The headset is gone: the question goes with it.
        v.ui.reset_ask = false;
    }
    if v.ui.reset_ask {
        text(ui, tk.t("window-mon-reset-ask"), tk.body(), p.text);
        ui.add_space(tk.th.shape.spacing);
        ui.horizontal(|ui| {
            let confirm = w::button(ui, tk, &tk.t("window-mon-reset"), Kind::Danger, true);
            if std::mem::take(&mut v.ui.reset_focus) {
                // The button that asked is gone: the keyboard goes on to this one.
                confirm.request_focus();
            }
            if confirm.clicked() {
                v.send(Request::ResetArrangement);
                v.ui.reset_ask = false;
            }
            if w::button(ui, tk, &tk.t("window-hs-cancel"), Kind::Quiet, true).clicked() {
                v.ui.reset_ask = false;
            }
        });
        return;
    }
    ui.horizontal_wrapped(|ui| {
        if w::button(ui, tk, &tk.t("window-mon-line-up"), Kind::Secondary, can).clicked() {
            v.send(Request::LineUp);
        }
        if w::button(ui, tk, &tk.t("window-mon-in-front"), Kind::Secondary, can).clicked() {
            v.send(Request::Recenter);
        }
        if w::button(ui, tk, &tk.t("window-mon-reset"), Kind::Danger, can).clicked() {
            v.ui.reset_ask = true;
            v.ui.reset_focus = true;
        }
    });
}
