//! Unified SMuFL (`Bravura` / `BravuraText`) and procedural vector `epaint` iconography.
//!
//! Replaces mixed raster PNGs, SVG textures, and raw ASCII text labels (`<N.H.>`, `Bnd`, `T`)
//! with resolution-independent icons of uniform optical weight across Dark and Light themes.

use eframe::egui::{self, Color32, FontFamily, FontId, Pos2, Rect, Stroke, Vec2};

/// All toolbar and transport icons rendered uniformly across `guitab`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiIcon {
    // Durations & Note Modifiers
    Whole,
    Half,
    Quarter,
    Eighth,
    Sixteenth,
    ThirtySecond,
    SixtyFourth,
    Dot,
    Rest,
    Tuplet,
    Grace,

    // Articulations & Techniques
    Tie,
    Slur,
    Slide,
    Bend,
    Tap,
    NaturalHarmonic,
    Accent,
    ArpeggioUp,
    ArpeggioDown,
    StrumUp,
    StrumDown,

    // Barlines & Endings
    RepeatStart,
    RepeatEnd,
    DoubleBarline,
    FinalBarline,
    EndingOpen,
    EndingClosed,

    // Transport
    #[allow(dead_code)]
    Play,
    #[allow(dead_code)]
    Stop,
}

impl UiIcon {
    /// Exhaustive slice of every icon variant for headless rendering verification.
    #[allow(dead_code)]
    pub const ALL: &'static [Self] = &[
        Self::Whole,
        Self::Half,
        Self::Quarter,
        Self::Eighth,
        Self::Sixteenth,
        Self::ThirtySecond,
        Self::SixtyFourth,
        Self::Dot,
        Self::Rest,
        Self::Tuplet,
        Self::Grace,
        Self::Tie,
        Self::Slur,
        Self::Slide,
        Self::Bend,
        Self::Tap,
        Self::NaturalHarmonic,
        Self::Accent,
        Self::ArpeggioUp,
        Self::ArpeggioDown,
        Self::StrumUp,
        Self::StrumDown,
        Self::RepeatStart,
        Self::RepeatEnd,
        Self::DoubleBarline,
        Self::FinalBarline,
        Self::EndingOpen,
        Self::EndingClosed,
        Self::Play,
        Self::Stop,
    ];
}

/// Renders a SMuFL glyph optically centered inside `rect` using its inked `mesh_bounds`
/// (ignoring SMuFL baseline/em-box offsets).
pub fn paint_smufl_centered(
    painter: &egui::Painter,
    rect: Rect,
    glyph: &str,
    font_family: &str,
    font_size: f32,
    color: Color32,
) {
    let galley = painter.layout_no_wrap(
        glyph.to_string(),
        FontId::new(font_size, FontFamily::Name(font_family.into())),
        color,
    );
    let bounds = if galley.mesh_bounds.is_finite()
        && galley.mesh_bounds.width() > 0.0
        && galley.mesh_bounds.height() > 0.0
    {
        galley.mesh_bounds
    } else {
        galley.rect
    };
    let pos = rect.center() - bounds.center().to_vec2();
    painter.galley(pos, galley, color);
}

/// Paints `icon` cleanly centered inside `rect` in `color`.
pub fn paint_icon(painter: &egui::Painter, rect: Rect, icon: UiIcon, color: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height()).max(8.0);
    let stroke_w = (s * 0.08).clamp(1.4, 2.2);
    let stroke = Stroke::new(stroke_w, color);

    match icon {
        UiIcon::Whole => paint_smufl_centered(painter, rect, "\u{E1D2}", "BravuraText", s * 0.86, color),
        UiIcon::Half => paint_smufl_centered(painter, rect, "\u{E1D3}", "BravuraText", s * 0.86, color),
        UiIcon::Quarter => paint_smufl_centered(painter, rect, "\u{E1D5}", "BravuraText", s * 0.86, color),
        UiIcon::Eighth => paint_smufl_centered(painter, rect, "\u{E1D7}", "BravuraText", s * 0.86, color),
        UiIcon::Sixteenth => {
            paint_smufl_centered(painter, rect, "\u{E1D9}", "BravuraText", s * 0.86, color)
        }
        UiIcon::ThirtySecond => {
            paint_smufl_centered(painter, rect, "\u{E1DB}", "BravuraText", s * 0.86, color)
        }
        UiIcon::SixtyFourth => {
            paint_smufl_centered(painter, rect, "\u{E1DD}", "BravuraText", s * 0.86, color)
        }
        UiIcon::Dot => {
            painter.circle_filled(c, (s * 0.14).max(2.2), color);
        }
        UiIcon::Rest => paint_smufl_centered(painter, rect, "\u{E4E5}", "Bravura", s * 0.9, color),
        UiIcon::Tuplet => {
            painter.text(
                c - Vec2::new(0.0, s * 0.18),
                egui::Align2::CENTER_CENTER,
                "3",
                FontId::proportional((s * 0.48).max(9.0)),
                color,
            );
            let y = c.y + s * 0.22;
            let hook = s * 0.14;
            let dx = s * 0.36;
            let gap = s * 0.12;
            let b_stroke = Stroke::new((stroke_w * 0.85).max(1.2), color);
            painter.line_segment([Pos2::new(c.x - dx, y - hook), Pos2::new(c.x - dx, y)], b_stroke);
            painter.line_segment([Pos2::new(c.x - dx, y), Pos2::new(c.x - gap, y)], b_stroke);
            painter.line_segment([Pos2::new(c.x + gap, y), Pos2::new(c.x + dx, y)], b_stroke);
            painter.line_segment([Pos2::new(c.x + dx, y), Pos2::new(c.x + dx, y - hook)], b_stroke);
        }
        UiIcon::Grace => {
            let note_rect = Rect::from_center_size(c + Vec2::new(s * 0.04, 0.0), Vec2::splat(s * 0.85));
            paint_smufl_centered(painter, note_rect, "\u{E1D7}", "BravuraText", s * 0.68, color);
            painter.line_segment(
                [
                    Pos2::new(c.x - s * 0.24, c.y + s * 0.06),
                    Pos2::new(c.x + s * 0.26, c.y - s * 0.28),
                ],
                Stroke::new((stroke_w * 0.85).max(1.2), color),
            );
        }
        UiIcon::Tie => {
            let p0 = Pos2::new(c.x - s * 0.34, c.y - s * 0.10);
            let p3 = Pos2::new(c.x + s * 0.34, c.y - s * 0.10);
            let p1 = Pos2::new(c.x - s * 0.14, c.y + s * 0.24);
            let p2 = Pos2::new(c.x + s * 0.14, c.y + s * 0.24);
            painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
                [p0, p1, p2, p3],
                false,
                Color32::TRANSPARENT,
                stroke,
            ));
            let r = (s * 0.075).max(1.5);
            painter.circle_filled(p0, r, color);
            painter.circle_filled(p3, r, color);
        }
        UiIcon::Slur => {
            let p0 = Pos2::new(c.x - s * 0.32, c.y + s * 0.10);
            let p3 = Pos2::new(c.x + s * 0.32, c.y + s * 0.10);
            let p1 = Pos2::new(c.x - s * 0.14, c.y - s * 0.28);
            let p2 = Pos2::new(c.x + s * 0.14, c.y - s * 0.28);
            painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
                [p0, p1, p2, p3],
                false,
                Color32::TRANSPARENT,
                stroke,
            ));
            let r = (s * 0.085).max(1.6);
            painter.circle_filled(Pos2::new(p0.x, p0.y + s * 0.08), r, color);
            painter.circle_filled(Pos2::new(p3.x, p3.y + s * 0.08), r, color);
        }
        UiIcon::Slide => {
            let p0 = Pos2::new(c.x - s * 0.28, c.y + s * 0.24);
            let p1 = Pos2::new(c.x + s * 0.28, c.y - s * 0.24);
            painter.line_segment([p0, p1], stroke);
            let r = (s * 0.075).max(1.4);
            painter.circle_filled(p0, r, color);
            painter.circle_filled(p1, r, color);
        }
        UiIcon::Bend => {
            let start = Pos2::new(c.x - s * 0.28, c.y + s * 0.26);
            let c1 = Pos2::new(c.x + s * 0.02, c.y + s * 0.26);
            let c2 = Pos2::new(c.x + s * 0.18, c.y + s * 0.08);
            let tip = Pos2::new(c.x + s * 0.20, c.y - s * 0.26);
            painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
                [start, c1, c2, tip],
                false,
                Color32::TRANSPARENT,
                stroke,
            ));
            let arrow_w = s * 0.16;
            let arrow_h = s * 0.18;
            painter.line_segment([tip, Pos2::new(tip.x - arrow_w, tip.y + arrow_h)], stroke);
            painter.line_segment([tip, Pos2::new(tip.x + arrow_w, tip.y + arrow_h)], stroke);
        }
        UiIcon::Tap => {
            let r = s * 0.34;
            painter.circle_stroke(c, r, Stroke::new((stroke_w * 0.85).max(1.2), color));
            painter.text(
                c,
                egui::Align2::CENTER_CENTER,
                "T",
                FontId::proportional((s * 0.52).max(10.0)),
                color,
            );
        }
        UiIcon::NaturalHarmonic => {
            let dx = s * 0.28;
            let dy = s * 0.28;
            let pts = vec![
                Pos2::new(c.x, c.y - dy),
                Pos2::new(c.x + dx, c.y),
                Pos2::new(c.x, c.y + dy),
                Pos2::new(c.x - dx, c.y),
            ];
            painter.add(egui::Shape::closed_line(pts, stroke));
        }
        UiIcon::Accent => paint_smufl_centered(painter, rect, "\u{E4A0}", "Bravura", s * 0.85, color),
        UiIcon::ArpeggioUp => {
            paint_smufl_centered(painter, rect, "\u{E634}", "Bravura", s * 0.72, color)
        }
        UiIcon::ArpeggioDown => {
            paint_smufl_centered(painter, rect, "\u{E635}", "Bravura", s * 0.72, color)
        }
        UiIcon::StrumUp => paint_smufl_centered(painter, rect, "\u{EB70}", "Bravura", s * 0.9, color),
        UiIcon::StrumDown => {
            paint_smufl_centered(painter, rect, "\u{EB74}", "Bravura", s * 0.9, color)
        }
        UiIcon::RepeatStart => {
            paint_smufl_centered(painter, rect, "\u{E040}", "BravuraText", s * 0.86, color)
        }
        UiIcon::RepeatEnd => {
            paint_smufl_centered(painter, rect, "\u{E041}", "BravuraText", s * 0.86, color)
        }
        UiIcon::DoubleBarline => {
            paint_smufl_centered(painter, rect, "\u{E031}", "BravuraText", s * 0.86, color)
        }
        UiIcon::FinalBarline => {
            paint_smufl_centered(painter, rect, "\u{E032}", "BravuraText", s * 0.86, color)
        }
        UiIcon::EndingOpen | UiIcon::EndingClosed => {
            let left = c.x - s * 0.34;
            let right = c.x + s * 0.34;
            let top = c.y - s * 0.24;
            let bot = c.y + s * 0.16;
            let b_stroke = Stroke::new((stroke_w * 0.85).max(1.2), color);
            painter.line_segment([Pos2::new(left, bot), Pos2::new(left, top)], b_stroke);
            painter.line_segment([Pos2::new(left, top), Pos2::new(right, top)], b_stroke);
            if matches!(icon, UiIcon::EndingClosed) {
                painter.line_segment([Pos2::new(right, top), Pos2::new(right, bot)], b_stroke);
            }
            painter.text(
                Pos2::new(left + s * 0.14, top + s * 0.06),
                egui::Align2::LEFT_TOP,
                "1.",
                FontId::proportional((s * 0.38).max(8.5)),
                color,
            );
        }
        UiIcon::Play => {
            let pts = vec![
                Pos2::new(c.x - s * 0.22, c.y - s * 0.26),
                Pos2::new(c.x + s * 0.28, c.y),
                Pos2::new(c.x - s * 0.22, c.y + s * 0.26),
            ];
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        UiIcon::Stop => {
            let stop_rect = Rect::from_center_size(c, Vec2::splat(s * 0.46));
            painter.rect_filled(stop_rect, 2.0, color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_all_ui_icons_paint_cleanly_headless() {
        let ctx = egui::Context::default();
        crate::setup_custom_fonts(&ctx);
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            for &icon in UiIcon::ALL {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(28.0), egui::Sense::hover());
                paint_icon(ui.painter(), rect.shrink(3.0), icon, Color32::WHITE);
            }
        });
        out.textures_delta.clear();
    }
}
