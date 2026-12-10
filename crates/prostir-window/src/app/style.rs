//! The window's look as it is now: which of light and dark is shown, the theme's fonts
//! and colours cross-fading when that changes, and egui's own style made from them.

use eframe::egui::{self, Context, FontFamily, FontId, Stroke, TextStyle, Visuals, vec2};

use super::App;
use crate::api::ThemeMode;
use crate::theme::{Palette, PaletteName, Scheme, Theme};
use crate::widgets::cr;

impl App {
    fn scheme_now(&self, ctx: &Context) -> Scheme {
        match self.look.theme {
            ThemeMode::Light => Scheme::Light,
            ThemeMode::Dark => Scheme::Dark,
            ThemeMode::System | ThemeMode::Other => self
                .system
                .get()
                .or_else(|| {
                    ctx.system_theme().map(|t| match t {
                        egui::Theme::Dark => Scheme::Dark,
                        egui::Theme::Light => Scheme::Light,
                    })
                })
                .unwrap_or(Scheme::Dark),
        }
    }

    /// Theme, fonts and the colours shown now, cross-fading between light and dark.
    pub(super) fn prepare_look(&mut self, ctx: &Context, now: f64) {
        let palette = PaletteName::from_id(&self.look.palette).unwrap_or_default();
        if self.file.changed(now) || palette != self.palette {
            self.palette = palette;
            self.theme = Theme::load_file(palette, self.file.content());
            if let Some(shown) = &self.shown {
                self.fade = Some((shown.clone(), now));
            }
        }
        let scheme = self.scheme_now(ctx);
        let target = self.theme.palette(scheme).clone();
        if self.scheme.is_some_and(|s| s != scheme)
            && let Some(shown) = &self.shown
        {
            self.fade = Some((shown.clone(), now));
        }
        self.scheme = Some(scheme);
        let theme_ms = self.theme.motion.theme_ms;
        let shown = match self.fade.take() {
            Some((from, start)) if theme_ms > 0.0 => {
                let t = ((now - start) as f32 / (theme_ms / 1000.0)).min(1.0);
                if t < 1.0 {
                    ctx.request_repaint();
                    self.fade = Some((from.clone(), start));
                    from.lerp(&target, t * t * (3.0 - 2.0 * t))
                } else {
                    target
                }
            }
            _ => target,
        };
        self.shown = Some(shown.clone());
        let fonts = (
            self.theme.type_.font.clone(),
            self.theme.type_.font_medium.clone(),
            self.theme.font_files.clone(),
        );
        if self.fonts.as_ref() != Some(&fonts) {
            ctx.set_fonts(crate::fonts::definitions(
                &self.theme.type_,
                &self.theme.font_files,
            ));
            self.fonts = Some(fonts);
        }
        if self
            .applied
            .as_ref()
            .is_none_or(|(p, t)| *p != shown || *t != self.theme)
        {
            apply_style(ctx, &shown, &self.theme, scheme);
            self.applied = Some((shown, self.theme.clone()));
        }
        let code = self.language();
        if code != self.strings.code() {
            self.strings = self.catalog.load(&code);
        }
    }
}

/// egui's own look from the theme, for what egui draws itself (scroll bars, text
/// selection, the text cursor).
fn apply_style(ctx: &Context, p: &Palette, th: &Theme, scheme: Scheme) {
    let mut v = match scheme {
        Scheme::Dark => Visuals::dark(),
        Scheme::Light => Visuals::light(),
    };
    v.override_text_color = Some(p.text);
    v.panel_fill = p.background;
    v.window_fill = p.surface;
    v.extreme_bg_color = p.well;
    v.faint_bg_color = p.control;
    v.text_edit_bg_color = Some(p.well);
    v.window_stroke = Stroke::new(th.shape.stroke, p.border);
    v.window_corner_radius = cr(th.shape.radius_large);
    v.menu_corner_radius = cr(th.shape.radius);
    v.window_shadow.color = p.shadow;
    v.popup_shadow.color = p.shadow;
    v.selection.bg_fill = p.selection;
    v.selection.stroke = Stroke::new(th.shape.focus_width, p.focus);
    v.hyperlink_color = p.accent_ink;
    v.text_cursor.stroke = Stroke::new(2.0, p.text);
    v.warn_fg_color = p.warning;
    v.error_fg_color = p.danger;
    let ws = &mut v.widgets;
    for (wv, fill) in [
        (&mut ws.noninteractive, p.surface),
        (&mut ws.inactive, p.control),
        (&mut ws.hovered, p.control_hover),
        (&mut ws.active, p.control_hover),
        (&mut ws.open, p.control),
    ] {
        wv.bg_fill = fill;
        wv.weak_bg_fill = fill;
        wv.fg_stroke = Stroke::new(1.0, p.text);
        wv.bg_stroke = Stroke::NONE;
        wv.corner_radius = cr(th.shape.radius);
    }
    ws.noninteractive.bg_stroke = Stroke::new(th.shape.stroke, p.border);
    let t = &th.type_;
    let sp = th.shape.spacing;
    for which in [egui::Theme::Dark, egui::Theme::Light] {
        ctx.set_visuals_of(which, v.clone());
        ctx.style_mut_of(which, |s| {
            s.text_styles = [
                (
                    TextStyle::Small,
                    FontId::new(t.size_small, FontFamily::Proportional),
                ),
                (
                    TextStyle::Body,
                    FontId::new(t.size_body, FontFamily::Proportional),
                ),
                (
                    TextStyle::Button,
                    FontId::new(t.size_body, crate::fonts::medium()),
                ),
                (
                    TextStyle::Heading,
                    FontId::new(t.size_heading, crate::fonts::medium()),
                ),
                (
                    TextStyle::Monospace,
                    FontId::new(t.size_body, FontFamily::Monospace),
                ),
            ]
            .into();
            s.spacing.item_spacing = vec2(sp, sp);
            s.spacing.button_padding = vec2(sp * 1.5, sp);
        });
    }
}
