//! Reusable studio UI primitives styled via `UiThemeTokens`.
//!
//! Provides segmented toolbar pill containers, uniform vector icon toggle buttons,
//! segmented mode switches, status/mode badges, and elevated inspector cards.

use crate::gui::icons::{self, UiIcon};
use crate::gui::theme::{ThemeColor, UiThemeTokens};
use eframe::egui::{self, Color32, CornerRadius, Margin, Pos2, Rect, Stroke, Vec2};

/// Recessed pill container grouping related toolbar icons.
pub fn toolbar_pill_group<R>(
    ui: &mut egui::Ui,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    let theme = UiThemeTokens::from_ui(ui);
    let r_md = CornerRadius::same(theme.radius_md.round().clamp(0.0, 24.0) as u8);
    egui::Frame::new()
        .fill(theme.bg_toolbar_group.to_color32())
        .stroke(Stroke::new(1.0, theme.border_subtle.to_color32()))
        .corner_radius(r_md)
        .inner_margin(Margin::symmetric(3, 2))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            add_contents(ui)
        })
}

/// Theme-styled square/pill icon button whose foreground graphic is drawn via `paint_content`.
pub fn pill_icon_button(
    ui: &mut egui::Ui,
    size: Vec2,
    selected: bool,
    enabled: bool,
    tooltip: &str,
    shortcut: Option<&str>,
    paint_content: impl FnOnce(&mut egui::Ui, Rect, Color32),
) -> egui::Response {
    let theme = UiThemeTokens::from_ui(ui);
    let sense = if enabled {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(size, sense);

    if ui.is_rect_visible(rect) {
        let r_sm = CornerRadius::same(theme.radius_sm.round().clamp(0.0, 20.0) as u8);
        let (fill, border, icon_color) = if !enabled {
            (
                Color32::TRANSPARENT,
                Stroke::NONE,
                theme.icon_default.with_alpha(82).to_color32(),
            )
        } else if selected {
            (
                theme.accent_royal.to_color32(),
                Stroke::new(1.25, theme.accent_neon.to_color32()),
                theme.icon_active.to_color32(),
            )
        } else if resp.hovered() {
            (
                theme.bg_elevated.to_color32(),
                Stroke::new(1.0, theme.accent_neon.to_color32()),
                theme.text_primary.to_color32(),
            )
        } else {
            (
                Color32::TRANSPARENT,
                Stroke::NONE,
                theme.icon_default.to_color32(),
            )
        };

        ui.painter()
            .rect(rect, r_sm, fill, border, egui::StrokeKind::Inside);

        if enabled && selected {
            let bar_w = (rect.width() * 0.52).max(10.0);
            let bar_rect = Rect::from_min_max(
                Pos2::new(rect.center().x - bar_w * 0.5, rect.bottom() - 2.5),
                Pos2::new(rect.center().x + bar_w * 0.5, rect.bottom() - 0.5),
            );
            ui.painter()
                .rect_filled(bar_rect, 1.0, theme.accent_neon.to_color32());
        }

        paint_content(ui, rect, icon_color);
    }

    let tip = match shortcut {
        Some(sc) if !sc.is_empty() => format!("{} ({})", tooltip, sc),
        _ => tooltip.to_string(),
    };
    resp.on_hover_text(tip)
}

/// Uniform square vector icon button with theme-aware hover/active indicator bar and shortcut tooltip.
#[allow(dead_code)]
pub fn icon_toggle_btn(
    ui: &mut egui::Ui,
    icon: UiIcon,
    selected: bool,
    enabled: bool,
    tooltip: &str,
    shortcut: Option<&str>,
) -> egui::Response {
    let theme = UiThemeTokens::from_ui(ui);
    let btn_size = Vec2::splat(theme.toolbar_btn_size.clamp(22.0, 44.0));
    pill_icon_button(ui, btn_size, selected, enabled, tooltip, shortcut, |ui, rect, icon_color| {
        icons::paint_icon(ui.painter(), rect.shrink(3.5), icon, icon_color);
    })
}

/// Scopes egui button hover/active visuals for filled accent buttons so hovering does not
/// replace their accent fill with a bright panel background underneath contrasting text.
pub fn accent_button_scoped<R>(
    ui: &mut egui::Ui,
    fill: Color32,
    hover_fill: Color32,
    fg: Color32,
    border: Stroke,
    add_btn: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        w.inactive.bg_fill = fill;
        w.inactive.weak_bg_fill = fill;
        w.inactive.bg_stroke = border;
        w.inactive.fg_stroke = Stroke::new(1.2, fg);
        w.hovered.bg_fill = hover_fill;
        w.hovered.weak_bg_fill = hover_fill;
        w.hovered.bg_stroke = border;
        w.hovered.fg_stroke = Stroke::new(1.2, fg);
        w.active.bg_fill = fill;
        w.active.weak_bg_fill = fill;
        w.active.bg_stroke = border;
        w.active.fg_stroke = Stroke::new(1.2, fg);
        add_btn(ui)
    })
    .inner
}

/// Compact pill segmented control; returns `true` when the active selection changed.
#[allow(dead_code)]
pub fn segmented_switch<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    current: &mut T,
    options: &[(T, &str)],
) -> bool {
    segmented_switch_sized(ui, current, options, 1.0)
}

/// Pill segmented control scaled by `scale` (`1.0` default, `1.5` for main mode tabs).
pub fn segmented_switch_sized<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    current: &mut T,
    options: &[(T, &str)],
    scale: f32,
) -> bool {
    let scale = scale.clamp(0.8, 2.0);
    let theme = UiThemeTokens::from_ui(ui);
    let r_sm = CornerRadius::same(theme.radius_sm.round().clamp(0.0, 20.0) as u8);
    let mut changed = false;
    let btn_h = ((theme.toolbar_btn_size - 4.0).max(20.0) * scale).round();
    let min_w = if scale > 1.05 { 50.0 * scale } else { 0.0 };
    let font_sz = 12.0 * (1.0 + (scale - 1.0) * 0.25);

    toolbar_pill_group(ui, |ui| {
        ui.spacing_mut().button_padding = Vec2::new(8.0 * scale, 3.0 * scale);
        for &(val, label) in options {
            let is_active = *current == val;
            let text_color = if is_active {
                theme.icon_active.to_color32()
            } else {
                theme.text_primary.to_color32()
            };
            let mut rich = egui::RichText::new(label).color(text_color).size(font_sz);
            if is_active {
                rich = rich.strong();
            }
            let clicked = if is_active {
                let fill = theme.accent_royal.to_color32();
                let hover_fill = if theme.dark_mode {
                    theme.accent_royal.to_color32()
                } else {
                    theme.accent_play.to_color32()
                };
                let border = Stroke::new(1.0, theme.accent_neon.to_color32());
                accent_button_scoped(ui, fill, hover_fill, text_color, border, |ui| {
                    let btn = egui::Button::new(rich)
                        .fill(fill)
                        .stroke(border)
                        .corner_radius(r_sm)
                        .min_size(Vec2::new(min_w, btn_h));
                    ui.add(btn).clicked()
                })
            } else {
                let btn = egui::Button::new(rich)
                    .fill(Color32::TRANSPARENT)
                    .stroke(Stroke::NONE)
                    .corner_radius(r_sm)
                    .min_size(Vec2::new(min_w, btn_h));
                ui.add(btn).clicked()
            };
            if clicked && !is_active {
                *current = val;
                changed = true;
            }
        }
    });

    changed
}

/// Fixed-contrast pill badge for editor mode and status indicators.
pub fn mode_badge(ui: &mut egui::Ui, label: &str, accent: ThemeColor) -> egui::Response {
    let theme = UiThemeTokens::from_ui(ui);
    let r_sm = CornerRadius::same(theme.radius_sm.round().clamp(0.0, 20.0) as u8);
    let text_color = if theme.dark_mode {
        accent.to_color32()
    } else {
        accent.contrasting_text(accent.to_color32(), Color32::from_rgb(24, 18, 40))
    };
    egui::Frame::new()
        .fill(accent.with_alpha(if theme.dark_mode { 38 } else { 30 }).to_color32())
        .stroke(Stroke::new(1.0, accent.with_alpha(175).to_color32()))
        .corner_radius(r_sm)
        .inner_margin(Margin::symmetric(5, 1))
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new(label)
                    .size(10.0)
                    .strong()
                    .color(text_color),
            );
        })
        .response
}

/// Elevated titled card container for inspector drawers, dialogs, and Synth Lab sections.
#[allow(dead_code)]
pub fn inspector_section_card<R>(
    ui: &mut egui::Ui,
    title: &str,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    let theme = UiThemeTokens::from_ui(ui);
    let r_md = CornerRadius::same(theme.radius_md.round().clamp(0.0, 24.0) as u8);
    egui::Frame::new()
        .fill(theme.bg_panel.to_color32())
        .stroke(Stroke::new(1.0, theme.border_subtle.to_color32()))
        .corner_radius(r_md)
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new(title)
                    .size(12.5)
                    .strong()
                    .color(theme.text_primary.to_color32()),
            );
            ui.add_space(4.0);
            add_contents(ui)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_studio_widgets_and_context_theme_tokens_headless() {
        let ctx = egui::Context::default();
        crate::setup_custom_fonts(&ctx);

        let mut custom = UiThemeTokens::obsidian_violet();
        custom.accent_play = ThemeColor::rgb(0xD9, 0x46, 0xEF);
        custom.selection_box_stroke = ThemeColor::rgb(0xE8, 0x79, 0xF9);
        custom.apply_to_ctx(&ctx);

        let loaded = UiThemeTokens::from_ctx(&ctx);
        assert_eq!(loaded.accent_play, custom.accent_play);
        assert_eq!(loaded.selection_box_stroke, custom.selection_box_stroke);

        let mut selected_tab = 0usize;
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            assert_eq!(UiThemeTokens::from_ui(ui), custom);
            mode_badge(ui, "SELECT", custom.accent_neon);
            toolbar_pill_group(ui, |ui| {
                icon_toggle_btn(ui, UiIcon::Quarter, true, true, "Quarter Note", Some("6"));
                icon_toggle_btn(ui, UiIcon::Bend, false, false, "Bend", Some("B"));
            });
            segmented_switch(ui, &mut selected_tab, &[(0, "Write"), (1, "Setup")]);
            inspector_section_card(ui, "Routing", |ui| {
                ui.label("Internal Synth");
            });
        });
        out.textures_delta.clear();
    }
}
