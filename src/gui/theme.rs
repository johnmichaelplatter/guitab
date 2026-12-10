//! Runtime theme tokens, presets (`Obsidian Violet`, `Editorial Violet`), debug-mode
//! `ui_theme.yaml` hot-reloading, and the live `F12` UI Theme Studio window.

use eframe::egui::{self, Color32, CornerRadius, Margin, Stroke, Vec2};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

/// Default file watched for live hot-reload in debug builds and saved by the Theme Studio.
pub const DEFAULT_THEME_FILE: &str = "ui_theme.yaml";

const HOT_RELOAD_POLL_INTERVAL: Duration = Duration::from_millis(250);
const THEME_TOKENS_DATA_ID: &str = "guitab_active_theme_tokens";

/// RGBA color token serialized in YAML as `#RRGGBB` or `#RRGGBBAA`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemeColor(pub [u8; 4]);

impl ThemeColor {
    /// Creates an opaque RGB color token.
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self([r, g, b, 255])
    }

    /// Creates an RGBA color token.
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self([r, g, b, a])
    }

    /// Converts an `egui::Color32` into a `ThemeColor`.
    pub fn from_color32(c: Color32) -> Self {
        Self(c.to_srgba_unmultiplied())
    }

    /// Converts this token into an `egui::Color32`.
    pub fn to_color32(self) -> Color32 {
        let [r, g, b, a] = self.0;
        Color32::from_rgba_unmultiplied(r, g, b, a)
    }

    /// Returns a copy with overridden alpha byte `a`.
    pub const fn with_alpha(self, a: u8) -> Self {
        Self([self.0[0], self.0[1], self.0[2], a])
    }

    /// Formats the color as `#RRGGBB` (when opaque) or `#RRGGBBAA`.
    pub fn to_hex(self) -> String {
        let [r, g, b, a] = self.0;
        if a == 255 {
            format!("#{:02X}{:02X}{:02X}", r, g, b)
        } else {
            format!("#{:02X}{:02X}{:02X}{:02X}", r, g, b, a)
        }
    }

    /// Parses a `#RRGGBB`, `#RRGGBBAA`, or `#RGB` hex color string.
    pub fn from_hex(raw: &str) -> Result<Self, String> {
        let s = raw.trim().strip_prefix('#').unwrap_or(raw.trim());
        match s.len() {
            3 => {
                let bytes = s.as_bytes();
                let mut rgb = [0u8; 3];
                for (i, &b) in bytes.iter().enumerate() {
                    let nibble = u8::from_str_radix(
                        std::str::from_utf8(&[b]).map_err(|_| format!("Invalid hex color: {}", raw))?,
                        16,
                    )
                    .map_err(|_| format!("Invalid hex color: {}", raw))?;
                    rgb[i] = nibble * 17;
                }
                Ok(Self([rgb[0], rgb[1], rgb[2], 255]))
            }
            6 => {
                let r = u8::from_str_radix(&s[0..2], 16)
                    .map_err(|_| format!("Invalid hex color: {}", raw))?;
                let g = u8::from_str_radix(&s[2..4], 16)
                    .map_err(|_| format!("Invalid hex color: {}", raw))?;
                let b = u8::from_str_radix(&s[4..6], 16)
                    .map_err(|_| format!("Invalid hex color: {}", raw))?;
                Ok(Self([r, g, b, 255]))
            }
            8 => {
                let r = u8::from_str_radix(&s[0..2], 16)
                    .map_err(|_| format!("Invalid hex color: {}", raw))?;
                let g = u8::from_str_radix(&s[2..4], 16)
                    .map_err(|_| format!("Invalid hex color: {}", raw))?;
                let b = u8::from_str_radix(&s[4..6], 16)
                    .map_err(|_| format!("Invalid hex color: {}", raw))?;
                let a = u8::from_str_radix(&s[6..8], 16)
                    .map_err(|_| format!("Invalid hex color: {}", raw))?;
                Ok(Self([r, g, b, a]))
            }
            _ => Err(format!(
                "Expected #RGB, #RRGGBB, or #RRGGBBAA hex color, got '{}'",
                raw
            )),
        }
    }

    /// Computes WCAG 2.1 relative luminance in `[0.0, 1.0]` ignoring alpha.
    #[allow(dead_code)]
    pub fn relative_luminance(self) -> f64 {
        fn linearize(channel: u8) -> f64 {
            let c = (channel as f64) / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * linearize(self.0[0])
            + 0.7152 * linearize(self.0[1])
            + 0.0722 * linearize(self.0[2])
    }

    /// Computes WCAG 2.1 contrast ratio against `other` in `[1.0, 21.0]`.
    #[allow(dead_code)]
    pub fn contrast_ratio(self, other: Self) -> f64 {
        let l1 = self.relative_luminance();
        let l2 = other.relative_luminance();
        let (bright, dark) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
        (bright + 0.05) / (dark + 0.05)
    }

    /// Chooses `dark` on bright backgrounds or `light` on dark backgrounds using luminance.
    pub fn contrasting_text(self, light: Color32, dark: Color32) -> Color32 {
        if self.relative_luminance() > 0.36 {
            dark
        } else {
            light
        }
    }
}

impl Serialize for ThemeColor {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_hex())
    }
}

impl<'de> Deserialize<'de> for ThemeColor {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        ThemeColor::from_hex(&s).map_err(serde::de::Error::custom)
    }
}

/// Built-in visual theme presets plus `Custom` for modified/`ui_theme.yaml` themes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UiThemePreset {
    ObsidianViolet,
    EditorialViolet,
    Custom,
}

/// Selectable non-SMuFL font families bundled with `guitab`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum UiFontFamily {
    #[default]
    Proportional,
    Monospace,
    JostBook,
    JostMedium,
    JostSemiBold,
}

impl UiFontFamily {
    /// All non-SMuFL font choices exposed in the Theme Studio.
    pub const fn all() -> &'static [Self] {
        &[
            Self::Proportional,
            Self::Monospace,
            Self::JostBook,
            Self::JostMedium,
            Self::JostSemiBold,
        ]
    }

    /// Display name shown in the Theme Studio font picker.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Proportional => "System UI (Sans)",
            Self::Monospace => "Monospace",
            Self::JostBook => "Jost Book",
            Self::JostMedium => "Jost Medium",
            Self::JostSemiBold => "Jost SemiBold",
        }
    }

    /// Maps this choice to the matching `egui::FontFamily`.
    pub fn to_egui_family(self) -> egui::FontFamily {
        match self {
            Self::Proportional => egui::FontFamily::Proportional,
            Self::Monospace => egui::FontFamily::Monospace,
            Self::JostBook => egui::FontFamily::Name("Jost Book".into()),
            Self::JostMedium => egui::FontFamily::Name("Jost".into()),
            Self::JostSemiBold => egui::FontFamily::Name("Jost SemiBold".into()),
        }
    }
}

/// Paired font family + base point size serialized to `ui_theme.yaml`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FontToken {
    pub family: UiFontFamily,
    pub size: f32,
}

impl FontToken {
    pub const fn new(family: UiFontFamily, size: f32) -> Self {
        Self { family, size }
    }

    pub fn font_id(self) -> egui::FontId {
        egui::FontId::new(self.size.clamp(7.0, 40.0), self.family.to_egui_family())
    }

    pub fn font_id_scaled(self, scale: f32) -> egui::FontId {
        egui::FontId::new(
            (self.size * scale).clamp(5.0, 72.0),
            self.family.to_egui_family(),
        )
    }
}

impl UiThemePreset {
    /// Human-readable menu/UI label for this preset.
    pub fn label(self) -> &'static str {
        match self {
            Self::ObsidianViolet => "Obsidian Violet",
            Self::EditorialViolet => "Editorial Violet",
            Self::Custom => "Custom",
        }
    }
}

/// Complete serializable set of surface, accent, typography, canvas, and spacing tokens.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UiThemeTokens {
    pub name: String,
    pub dark_mode: bool,

    // Surfaces
    pub bg_app: ThemeColor,
    pub bg_canvas: ThemeColor,
    pub bg_panel: ThemeColor,
    pub bg_toolbar_group: ThemeColor,
    pub bg_elevated: ThemeColor,
    pub bg_input: ThemeColor,
    pub bg_highlight: ThemeColor,
    pub border_subtle: ThemeColor,
    pub border_strong: ThemeColor,

    // Text & Icons
    pub text_primary: ThemeColor,
    pub text_secondary: ThemeColor,
    pub text_muted: ThemeColor,
    pub icon_default: ThemeColor,
    pub icon_active: ThemeColor,

    // Royal-to-Neon Purple & Semantic Accents
    pub accent_royal: ThemeColor,
    pub accent_neon: ThemeColor,
    pub accent_edit: ThemeColor,
    pub accent_grid: ThemeColor,
    pub accent_play: ThemeColor,
    pub status_ok: ThemeColor,
    pub status_warn: ThemeColor,
    pub status_error: ThemeColor,

    // Score Canvas
    pub staff_line: ThemeColor,
    pub barline: ThemeColor,
    pub fret_text: ThemeColor,
    pub fret_halo: ThemeColor,
    pub selection_column_fill: ThemeColor,
    pub selection_box_stroke: ThemeColor,

    // Metrics
    pub radius_sm: f32,
    pub radius_md: f32,
    pub radius_lg: f32,
    pub toolbar_btn_size: f32,
    pub pill_padding_x: f32,
    pub pill_padding_y: f32,
    pub group_gap: f32,

    // Non-SMuFL Typography Catalog
    pub font_ui: FontToken,
    pub font_code: FontToken,
    pub font_fret: FontToken,
    pub font_string_labels: FontToken,
    pub font_part_header: FontToken,
    pub font_lyrics: FontToken,
}

impl Default for UiThemeTokens {
    fn default() -> Self {
        Self::obsidian_violet()
    }
}

impl UiThemeTokens {
    /// Default dark theme: deep obsidian neutrals with royal-to-neon purple accents.
    pub fn obsidian_violet() -> Self {
        Self {
            name: "Obsidian Violet".to_string(),
            dark_mode: true,
            bg_app: ThemeColor::rgb(0x0E, 0x0F, 0x15),
            bg_canvas: ThemeColor::rgb(0x13, 0x14, 0x1D),
            bg_panel: ThemeColor::rgb(0x18, 0x1A, 0x24),
            bg_toolbar_group: ThemeColor::rgb(0x20, 0x22, 0x30),
            bg_elevated: ThemeColor::rgb(0x26, 0x29, 0x3A),
            bg_input: ThemeColor::rgb(0x14, 0x16, 0x20),
            bg_highlight: ThemeColor::rgb(0x34, 0x36, 0x42),
            border_subtle: ThemeColor::rgb(0x2C, 0x2F, 0x44),
            border_strong: ThemeColor::rgb(0x4C, 0x3A, 0x7A),
            text_primary: ThemeColor::rgb(0xEC, 0xEA, 0xF6),
            text_secondary: ThemeColor::rgb(0xB4, 0xB0, 0xC8),
            text_muted: ThemeColor::rgb(0x7C, 0x78, 0x94),
            icon_default: ThemeColor::rgb(0xD2, 0xCE, 0xE6),
            icon_active: ThemeColor::rgb(0xF5, 0xF3, 0xFF),
            accent_royal: ThemeColor::rgb(0x7C, 0x3A, 0xED),
            accent_neon: ThemeColor::rgb(0xB7, 0x79, 0xFF),
            accent_edit: ThemeColor::rgb(0xF5, 0x9E, 0x0B),
            accent_grid: ThemeColor::rgb(0xF4, 0x3F, 0x5E),
            accent_play: ThemeColor::rgb(0xA8, 0x55, 0xF7),
            status_ok: ThemeColor::rgb(0x34, 0xD3, 0x99),
            status_warn: ThemeColor::rgb(0xFB, 0xBF, 0x24),
            status_error: ThemeColor::rgb(0xF8, 0x71, 0x71),
            staff_line: ThemeColor::rgb(0x5A, 0x5E, 0x7A),
            barline: ThemeColor::rgb(0x96, 0x9B, 0xB8),
            fret_text: ThemeColor::rgb(0xF3, 0xF1, 0xFA),
            fret_halo: ThemeColor::rgb(0x13, 0x14, 0x1D),
            selection_column_fill: ThemeColor::rgba(0x7C, 0x3A, 0xED, 0x38),
            selection_box_stroke: ThemeColor::rgb(0xB7, 0x79, 0xFF),
            radius_sm: 4.0,
            radius_md: 6.0,
            radius_lg: 10.0,
            toolbar_btn_size: 28.0,
            pill_padding_x: 7.0,
            pill_padding_y: 4.0,
            group_gap: 6.0,
            font_ui: FontToken::new(UiFontFamily::Proportional, 13.0),
            font_code: FontToken::new(UiFontFamily::Monospace, 12.5),
            font_fret: FontToken::new(UiFontFamily::JostMedium, 15.0),
            font_string_labels: FontToken::new(UiFontFamily::JostBook, 13.5),
            font_part_header: FontToken::new(UiFontFamily::JostSemiBold, 14.5),
            font_lyrics: FontToken::new(UiFontFamily::Proportional, 13.0),
        }
    }

    /// Light theme: near-white canvas with breezy neutral-grey chrome and crisp royal/neon purple accents.
    pub fn editorial_violet() -> Self {
        Self {
            name: "Editorial Violet".to_string(),
            dark_mode: false,
            bg_app: ThemeColor::rgb(0xEC, 0xEE, 0xF2),
            bg_canvas: ThemeColor::rgb(0xFD, 0xFD, 0xFE),
            bg_panel: ThemeColor::rgb(0xF3, 0xF4, 0xF6),
            bg_toolbar_group: ThemeColor::rgb(0xE8, 0xEA, 0xEF),
            bg_elevated: ThemeColor::rgb(0xFF, 0xFF, 0xFF),
            bg_input: ThemeColor::rgb(0xFF, 0xFF, 0xFF),
            bg_highlight: ThemeColor::rgb(0xE4, 0xE6, 0xEC),
            border_subtle: ThemeColor::rgb(0xD6, 0xD9, 0xE0),
            border_strong: ThemeColor::rgb(0xB4, 0xBA, 0xC8),
            text_primary: ThemeColor::rgb(0x14, 0x16, 0x1F),
            text_secondary: ThemeColor::rgb(0x4B, 0x50, 0x60),
            text_muted: ThemeColor::rgb(0x6E, 0x74, 0x85),
            icon_default: ThemeColor::rgb(0x2D, 0x31, 0x42),
            icon_active: ThemeColor::rgb(0xFF, 0xFF, 0xFF),
            accent_royal: ThemeColor::rgb(0x6D, 0x28, 0xD9),
            accent_neon: ThemeColor::rgb(0x8B, 0x5C, 0xF6),
            accent_edit: ThemeColor::rgb(0xD9, 0x77, 0x06),
            accent_grid: ThemeColor::rgb(0xE1, 0x1D, 0x48),
            accent_play: ThemeColor::rgb(0x7C, 0x3A, 0xED),
            status_ok: ThemeColor::rgb(0x05, 0x96, 0x69),
            status_warn: ThemeColor::rgb(0xD9, 0x77, 0x06),
            status_error: ThemeColor::rgb(0xDC, 0x26, 0x26),
            staff_line: ThemeColor::rgb(0x94, 0x99, 0xA8),
            barline: ThemeColor::rgb(0x3F, 0x44, 0x54),
            fret_text: ThemeColor::rgb(0x14, 0x16, 0x1F),
            fret_halo: ThemeColor::rgb(0xFD, 0xFD, 0xFE),
            selection_column_fill: ThemeColor::rgba(0x6D, 0x28, 0xD9, 0x20),
            selection_box_stroke: ThemeColor::rgb(0x7C, 0x3A, 0xED),
            radius_sm: 4.0,
            radius_md: 6.0,
            radius_lg: 10.0,
            toolbar_btn_size: 28.0,
            pill_padding_x: 7.0,
            pill_padding_y: 4.0,
            group_gap: 6.0,
            font_ui: FontToken::new(UiFontFamily::Proportional, 13.0),
            font_code: FontToken::new(UiFontFamily::Monospace, 12.5),
            font_fret: FontToken::new(UiFontFamily::JostMedium, 15.0),
            font_string_labels: FontToken::new(UiFontFamily::JostBook, 13.5),
            font_part_header: FontToken::new(UiFontFamily::JostSemiBold, 14.5),
            font_lyrics: FontToken::new(UiFontFamily::Proportional, 13.0),
        }
    }

    /// Returns the built-in tokens corresponding to `preset` (`Custom` falls back to `ObsidianViolet`).
    pub fn from_preset(preset: UiThemePreset) -> Self {
        match preset {
            UiThemePreset::ObsidianViolet | UiThemePreset::Custom => Self::obsidian_violet(),
            UiThemePreset::EditorialViolet => Self::editorial_violet(),
        }
    }

    /// Maps these tokens onto `ctx`'s `egui::Style`, `egui::Visuals`, and spacing metrics.
    pub fn apply_to_ctx(&self, ctx: &egui::Context) {
        let mut visuals = if self.dark_mode {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };

        let r_md = CornerRadius::same(self.radius_md.round().clamp(0.0, 24.0) as u8);
        let r_lg = CornerRadius::same(self.radius_lg.round().clamp(0.0, 24.0) as u8);

        visuals.dark_mode = self.dark_mode;
        visuals.panel_fill = self.bg_panel.to_color32();
        visuals.window_fill = self.bg_elevated.to_color32();
        visuals.extreme_bg_color = self.bg_input.to_color32();
        visuals.faint_bg_color = self.bg_highlight.to_color32();
        visuals.code_bg_color = self.bg_input.to_color32();
        visuals.override_text_color = None;
        visuals.weak_text_color = Some(self.text_muted.to_color32());
        visuals.hyperlink_color = if self.dark_mode {
            self.accent_neon.to_color32()
        } else {
            self.accent_royal.to_color32()
        };
        visuals.warn_fg_color = self.status_warn.to_color32();
        visuals.error_fg_color = self.status_error.to_color32();

        visuals.window_corner_radius = r_lg;
        visuals.menu_corner_radius = r_md;
        visuals.window_stroke = Stroke::new(1.0, self.border_strong.to_color32());
        visuals.popup_shadow.color = if self.dark_mode {
            Color32::from_rgba_unmultiplied(6, 4, 14, 150)
        } else {
            Color32::from_rgba_unmultiplied(32, 18, 64, 42)
        };

        visuals.selection.bg_fill = self
            .accent_royal
            .with_alpha(if self.dark_mode { 115 } else { 44 })
            .to_color32();
        visuals.selection.stroke = Stroke::new(
            1.5,
            if self.dark_mode {
                self.accent_neon.to_color32()
            } else {
                self.accent_royal.to_color32()
            },
        );

        visuals.widgets.noninteractive.bg_fill = self.bg_panel.to_color32();
        visuals.widgets.noninteractive.weak_bg_fill = self.bg_app.to_color32();
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, self.border_subtle.to_color32());
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, self.text_primary.to_color32());
        visuals.widgets.noninteractive.corner_radius = r_md;

        visuals.widgets.inactive.bg_fill = self.bg_toolbar_group.to_color32();
        visuals.widgets.inactive.weak_bg_fill = self.bg_toolbar_group.to_color32();
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, self.border_subtle.to_color32());
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, self.text_primary.to_color32());
        visuals.widgets.inactive.corner_radius = r_md;

        let menu_hover_fill = self
            .accent_royal
            .with_alpha(if self.dark_mode { 120 } else { 48 })
            .to_color32();
        let menu_open_fill = self
            .accent_royal
            .with_alpha(if self.dark_mode { 150 } else { 70 })
            .to_color32();

        visuals.widgets.hovered.bg_fill = if self.dark_mode {
            self.bg_elevated.to_color32()
        } else {
            Color32::from_rgb(0xE2, 0xE5, 0xEC)
        };
        visuals.widgets.hovered.weak_bg_fill = menu_hover_fill;
        visuals.widgets.hovered.bg_stroke = Stroke::new(
            1.25,
            if self.dark_mode {
                self.accent_neon.to_color32()
            } else {
                self.accent_royal.to_color32()
            },
        );
        visuals.widgets.hovered.fg_stroke = Stroke::new(1.25, self.text_primary.to_color32());
        visuals.widgets.hovered.corner_radius = r_md;

        let active_bg = if self.dark_mode {
            self.accent_royal.to_color32()
        } else {
            Color32::from_rgb(0xDC, 0xD6, 0xF7)
        };
        let active_fg = if self.dark_mode {
            self.icon_active.to_color32()
        } else {
            self.text_primary.to_color32()
        };
        visuals.widgets.active.bg_fill = active_bg;
        visuals.widgets.active.weak_bg_fill = active_bg;
        visuals.widgets.active.bg_stroke = Stroke::new(
            1.5,
            if self.dark_mode {
                self.accent_neon.to_color32()
            } else {
                self.accent_royal.to_color32()
            },
        );
        visuals.widgets.active.fg_stroke = Stroke::new(1.5, active_fg);
        visuals.widgets.active.corner_radius = r_md;

        visuals.widgets.open.bg_fill = if self.dark_mode {
            self.bg_elevated.to_color32()
        } else {
            self.bg_toolbar_group.to_color32()
        };
        visuals.widgets.open.weak_bg_fill = menu_open_fill;
        visuals.widgets.open.bg_stroke = Stroke::new(
            1.25,
            if self.dark_mode {
                self.accent_neon.to_color32()
            } else {
                self.accent_royal.to_color32()
            },
        );
        visuals.widgets.open.fg_stroke = Stroke::new(1.25, self.text_primary.to_color32());
        visuals.widgets.open.corner_radius = r_md;

        ctx.data_mut(|d| {
            d.insert_temp(egui::Id::new(THEME_TOKENS_DATA_ID), self.clone());
        });

        ctx.set_theme(if self.dark_mode {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        });
        let ui_fam = self.font_ui.family.to_egui_family();
        let ui_base = self.font_ui.size.clamp(9.0, 24.0);
        ctx.global_style_mut(|style| {
            style.visuals = visuals;
            style.text_styles.insert(
                egui::TextStyle::Heading,
                egui::FontId::new((ui_base + 3.5).clamp(11.0, 32.0), ui_fam.clone()),
            );
            style
                .text_styles
                .insert(egui::TextStyle::Body, self.font_ui.font_id());
            style
                .text_styles
                .insert(egui::TextStyle::Button, self.font_ui.font_id());
            style.text_styles.insert(
                egui::TextStyle::Small,
                egui::FontId::new((ui_base - 2.0).max(8.0), ui_fam.clone()),
            );
            style
                .text_styles
                .insert(egui::TextStyle::Monospace, self.font_code.font_id());
            style.spacing.button_padding = Vec2::new(
                self.pill_padding_x.clamp(2.0, 20.0),
                self.pill_padding_y.clamp(1.0, 14.0),
            );
            style.spacing.item_spacing = Vec2::new(
                self.group_gap.clamp(2.0, 20.0),
                (self.group_gap * 0.75).clamp(2.0, 16.0),
            );
            style.spacing.window_margin = Margin::same(12);
        });
    }

    /// Retrieves the active theme tokens stored in `ctx` (or preset fallback matching `ctx.theme()`).
    #[allow(dead_code)]
    pub fn from_ctx(ctx: &egui::Context) -> Self {
        if let Some(tokens) =
            ctx.data(|d| d.get_temp::<UiThemeTokens>(egui::Id::new(THEME_TOKENS_DATA_ID)))
        {
            return tokens;
        }
        match ctx.theme() {
            egui::Theme::Dark => Self::obsidian_violet(),
            egui::Theme::Light => Self::editorial_violet(),
        }
    }

    /// Retrieves active theme tokens from `ui`, falling back to `ui.visuals().dark_mode` if unset.
    pub fn from_ui(ui: &egui::Ui) -> Self {
        if let Some(tokens) =
            ui.ctx()
                .data(|d| d.get_temp::<UiThemeTokens>(egui::Id::new(THEME_TOKENS_DATA_ID)))
        {
            return tokens;
        }
        if ui.visuals().dark_mode {
            Self::obsidian_violet()
        } else {
            Self::editorial_violet()
        }
    }
}

/// Manages active theme tokens, `ui_theme.yaml` hot-reloading, and the live `F12` Theme Studio.
pub struct ThemeManager {
    pub preset: UiThemePreset,
    pub tokens: UiThemeTokens,
    pub dirty: bool,
    pub studio_open: bool,
    pub hot_reload_enabled: bool,
    pub hot_reload_path: PathBuf,
    last_poll: Option<Instant>,
    last_mtime: Option<SystemTime>,
    pub status_msg: Option<String>,
}

impl Default for ThemeManager {
    fn default() -> Self {
        Self::new()
    }
}

impl ThemeManager {
    /// Initializes theme state, loading `ui_theme.yaml` at startup when present outside tests.
    pub fn new() -> Self {
        let hot_reload_path = PathBuf::from(DEFAULT_THEME_FILE);
        let mut mgr = Self {
            preset: UiThemePreset::ObsidianViolet,
            tokens: UiThemeTokens::obsidian_violet(),
            dirty: true,
            studio_open: false,
            hot_reload_enabled: cfg!(debug_assertions),
            hot_reload_path,
            last_poll: None,
            last_mtime: None,
            status_msg: None,
        };

        if !cfg!(test) && mgr.hot_reload_path.exists() {
            if let Ok(loaded) = Self::load_from_path(&mgr.hot_reload_path) {
                mgr.tokens = loaded;
                mgr.preset = UiThemePreset::Custom;
                mgr.last_mtime = std::fs::metadata(&mgr.hot_reload_path)
                    .and_then(|m| m.modified())
                    .ok();
                mgr.status_msg = Some(format!("Loaded {}", mgr.hot_reload_path.display()));
            }
        }
        mgr
    }

    /// Switches to a built-in preset and marks the `egui::Context` style dirty.
    pub fn set_preset(&mut self, preset: UiThemePreset) {
        self.preset = preset;
        self.tokens = UiThemeTokens::from_preset(preset);
        self.dirty = true;
    }

    /// Applies pending token updates to `ctx` if modified since the last apply.
    pub fn apply_if_needed(&mut self, ctx: &egui::Context) {
        if self.dirty {
            self.tokens.apply_to_ctx(ctx);
            self.dirty = false;
        }
    }

    /// Reads and parses a `UiThemeTokens` YAML file from `path`.
    pub fn load_from_path(path: &Path) -> Result<UiThemeTokens, String> {
        let content = std::fs::read_to_string(path)
            .map_err(|e| format!("Failed to read theme '{}': {}", path.display(), e))?;
        serde_saphyr::from_str(&content)
            .map_err(|e| format!("Failed to parse theme '{}': {}", path.display(), e))
    }

    /// Atomically writes `self.tokens` to `path` as YAML.
    pub fn save_to_path(&self, path: &Path) -> Result<(), String> {
        let yaml = serde_saphyr::to_string(&self.tokens)
            .map_err(|e| format!("Failed to serialize theme tokens: {}", e))?;
        crate::rebar::atomic_write_file(path, yaml.as_bytes())
    }

    /// Polls `hot_reload_path` every `250ms` in debug builds and reloads on modification.
    pub fn poll_hot_reload(&mut self, ctx: &egui::Context) {
        if !cfg!(debug_assertions) || cfg!(test) || !self.hot_reload_enabled {
            return;
        }

        let now = Instant::now();
        if let Some(prev) = self.last_poll {
            if now.duration_since(prev) < HOT_RELOAD_POLL_INTERVAL {
                if self.hot_reload_path.exists() {
                    ctx.request_repaint_after(HOT_RELOAD_POLL_INTERVAL);
                }
                return;
            }
        }
        self.last_poll = Some(now);

        let Ok(meta) = std::fs::metadata(&self.hot_reload_path) else {
            return;
        };
        ctx.request_repaint_after(HOT_RELOAD_POLL_INTERVAL);

        let Ok(mtime) = meta.modified() else {
            return;
        };
        if self.last_mtime == Some(mtime) {
            return;
        }
        self.last_mtime = Some(mtime);

        match Self::load_from_path(&self.hot_reload_path) {
            Ok(loaded) => {
                self.tokens = loaded;
                self.preset = UiThemePreset::Custom;
                self.dirty = true;
                self.status_msg = Some(format!("Hot-reloaded {}", self.hot_reload_path.display()));
            }
            Err(e) => {
                self.status_msg = Some(e);
            }
        }
    }

    /// Renders the floating non-modal `UI Theme Studio (F12)` live editor window.
    pub fn render_theme_studio(&mut self, ctx: &egui::Context) {
        if !self.studio_open {
            return;
        }

        let mut open = self.studio_open;
        let mut preset_changed = false;
        let mut token_edited = false;

        egui::Window::new("UI Theme Studio (F12)")
            .open(&mut open)
            .default_size([360.0, 520.0])
            .resizable(true)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .selectable_label(
                            self.preset == UiThemePreset::ObsidianViolet,
                            "Obsidian Violet",
                        )
                        .clicked()
                    {
                        self.set_preset(UiThemePreset::ObsidianViolet);
                        preset_changed = true;
                    }
                    if ui
                        .selectable_label(
                            self.preset == UiThemePreset::EditorialViolet,
                            "Editorial Violet",
                        )
                        .clicked()
                    {
                        self.set_preset(UiThemePreset::EditorialViolet);
                        preset_changed = true;
                    }
                });

                ui.horizontal_wrapped(|ui| {
                    if ui.button("Save ui_theme.yaml").clicked() {
                        match self.save_to_path(&self.hot_reload_path) {
                            Ok(()) => {
                                self.last_mtime = std::fs::metadata(&self.hot_reload_path)
                                    .and_then(|m| m.modified())
                                    .ok();
                                self.status_msg =
                                    Some(format!("Saved {}", self.hot_reload_path.display()));
                            }
                            Err(e) => self.status_msg = Some(e),
                        }
                    }
                    if ui.button("Reload").clicked() {
                        match Self::load_from_path(&self.hot_reload_path) {
                            Ok(loaded) => {
                                self.tokens = loaded;
                                self.preset = UiThemePreset::Custom;
                                self.dirty = true;
                                preset_changed = true;
                                self.status_msg =
                                    Some(format!("Reloaded {}", self.hot_reload_path.display()));
                            }
                            Err(e) => self.status_msg = Some(e),
                        }
                    }
                    if ui.button("Reset").clicked() {
                        let base = if self.tokens.dark_mode {
                            UiThemePreset::ObsidianViolet
                        } else {
                            UiThemePreset::EditorialViolet
                        };
                        self.set_preset(base);
                        preset_changed = true;
                        self.status_msg = Some(format!("Reset to {}", base.label()));
                    }
                    if cfg!(debug_assertions) {
                        ui.checkbox(&mut self.hot_reload_enabled, "Hot-Reload (250ms)");
                    }
                });

                if let Some(msg) = &self.status_msg {
                    ui.label(
                        egui::RichText::new(msg)
                            .small()
                            .color(self.tokens.text_secondary.to_color32()),
                    );
                }

                ui.separator();

                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let surface_rows: [(&str, &mut ThemeColor); 9] = [
                            ("App BG", &mut self.tokens.bg_app),
                            ("Canvas BG", &mut self.tokens.bg_canvas),
                            ("Panel BG", &mut self.tokens.bg_panel),
                            ("Toolbar Pill BG", &mut self.tokens.bg_toolbar_group),
                            ("Elevated BG", &mut self.tokens.bg_elevated),
                            ("Input BG", &mut self.tokens.bg_input),
                            ("Neutral Highlight", &mut self.tokens.bg_highlight),
                            ("Border Subtle", &mut self.tokens.border_subtle),
                            ("Border Strong", &mut self.tokens.border_strong),
                        ];
                        token_edited |= color_group(ui, "Surfaces", true, surface_rows);

                        let accent_rows: [(&str, &mut ThemeColor); 8] = [
                            ("Royal Purple", &mut self.tokens.accent_royal),
                            ("Neon Purple", &mut self.tokens.accent_neon),
                            ("Fret Edit Accent", &mut self.tokens.accent_edit),
                            ("Grid Live Accent", &mut self.tokens.accent_grid),
                            ("Transport Play", &mut self.tokens.accent_play),
                            ("Status OK", &mut self.tokens.status_ok),
                            ("Status Warn", &mut self.tokens.status_warn),
                            ("Status Error", &mut self.tokens.status_error),
                        ];
                        token_edited |=
                            color_group(ui, "Royal & Neon Purple Accents", true, accent_rows);

                        let type_rows: [(&str, &mut ThemeColor); 5] = [
                            ("Text Primary", &mut self.tokens.text_primary),
                            ("Text Secondary", &mut self.tokens.text_secondary),
                            ("Text Muted", &mut self.tokens.text_muted),
                            ("Icon Default", &mut self.tokens.icon_default),
                            ("Icon Active", &mut self.tokens.icon_active),
                        ];
                        token_edited |= color_group(ui, "Typography & Icons", false, type_rows);

                        let canvas_rows: [(&str, &mut ThemeColor); 6] = [
                            ("Staff Line", &mut self.tokens.staff_line),
                            ("Barline", &mut self.tokens.barline),
                            ("Fret Text", &mut self.tokens.fret_text),
                            ("Fret Halo", &mut self.tokens.fret_halo),
                            ("Selection Column", &mut self.tokens.selection_column_fill),
                            ("Selection Stroke", &mut self.tokens.selection_box_stroke),
                        ];
                        token_edited |= color_group(ui, "Score Canvas", false, canvas_rows);

                        egui::CollapsingHeader::new("Fonts (Non-SMuFL)")
                            .default_open(true)
                            .show(ui, |ui| {
                                ui.label(
                                    egui::RichText::new(
                                        "Cataloged UI & score fonts (SMuFL music glyphs remain Bravura).",
                                    )
                                    .small()
                                    .color(self.tokens.text_muted.to_color32()),
                                );
                                let font_rows: [(&str, &mut FontToken, std::ops::RangeInclusive<f32>);
                                    6] = [
                                    ("UI Chrome (Menus/Panels)", &mut self.tokens.font_ui, 10.0..=18.0),
                                    ("YAML Inspector", &mut self.tokens.font_code, 9.0..=18.0),
                                    ("Tab Fret Numerals", &mut self.tokens.font_fret, 10.0..=24.0),
                                    (
                                        "Open String Labels",
                                        &mut self.tokens.font_string_labels,
                                        9.0..=22.0,
                                    ),
                                    (
                                        "Instrument Headers",
                                        &mut self.tokens.font_part_header,
                                        10.0..=22.0,
                                    ),
                                    (
                                        "Lyrics, Tempo & Marks",
                                        &mut self.tokens.font_lyrics,
                                        9.0..=20.0,
                                    ),
                                ];
                                for (idx, (label, tok, size_range)) in
                                    font_rows.into_iter().enumerate()
                                {
                                    ui.horizontal(|ui| {
                                        ui.add_sized(
                                            egui::vec2(142.0, 20.0),
                                            egui::Label::new(label),
                                        );
                                        egui::ComboBox::from_id_salt(("theme_font_family", idx))
                                            .width(126.0)
                                            .selected_text(tok.family.label())
                                            .show_ui(ui, |ui| {
                                                for &fam in UiFontFamily::all() {
                                                    if ui
                                                        .selectable_label(
                                                            tok.family == fam,
                                                            fam.label(),
                                                        )
                                                        .clicked()
                                                    {
                                                        tok.family = fam;
                                                        token_edited = true;
                                                    }
                                                }
                                            });
                                        if ui
                                            .add(
                                                egui::DragValue::new(&mut tok.size)
                                                    .range(size_range)
                                                    .speed(0.1)
                                                    .suffix("px"),
                                            )
                                            .changed()
                                        {
                                            token_edited = true;
                                        }
                                    });
                                }
                            });

                        ui.collapsing("Metrics", |ui| {
                            let metric_rows: [(&str, &mut f32, std::ops::RangeInclusive<f32>); 7] =
                                [
                                    ("Radius Small", &mut self.tokens.radius_sm, 0.0..=16.0),
                                    ("Radius Medium", &mut self.tokens.radius_md, 0.0..=20.0),
                                    ("Radius Large", &mut self.tokens.radius_lg, 0.0..=24.0),
                                    (
                                        "Toolbar Btn Size",
                                        &mut self.tokens.toolbar_btn_size,
                                        20.0..=44.0,
                                    ),
                                    ("Pill Pad X", &mut self.tokens.pill_padding_x, 2.0..=16.0),
                                    ("Pill Pad Y", &mut self.tokens.pill_padding_y, 1.0..=12.0),
                                    ("Group Gap", &mut self.tokens.group_gap, 2.0..=16.0),
                                ];
                            for (label, val, range) in metric_rows {
                                ui.horizontal(|ui| {
                                    ui.label(label);
                                    if ui
                                        .add(egui::DragValue::new(val).range(range).speed(0.25))
                                        .changed()
                                    {
                                        token_edited = true;
                                    }
                                });
                            }
                        });
                    });
            });

        if token_edited {
            self.preset = UiThemePreset::Custom;
            self.dirty = true;
            self.apply_if_needed(ctx);
        } else if preset_changed {
            self.dirty = true;
            self.apply_if_needed(ctx);
        }
        self.studio_open = open;
    }
}

fn color_group<const N: usize>(
    ui: &mut egui::Ui,
    heading: &str,
    default_open: bool,
    rows: [(&str, &mut ThemeColor); N],
) -> bool {
    let mut any_changed = false;
    egui::CollapsingHeader::new(heading)
        .default_open(default_open)
        .show(ui, |ui| {
            for (label, token) in rows {
                ui.horizontal(|ui| {
                    let mut c = token.to_color32();
                    if ui.color_edit_button_srgba(&mut c).changed() {
                        *token = ThemeColor::from_color32(c);
                        any_changed = true;
                    }
                    ui.label(label);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.monospace(token.to_hex());
                    });
                });
            }
        });
    any_changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_theme_tokens_yaml_roundtrip_and_hex_colors() {
        let tmp_path = std::env::temp_dir().join(format!(
            "guitab_theme_roundtrip_test_{}.yaml",
            std::process::id()
        ));

        for preset in [UiThemePreset::ObsidianViolet, UiThemePreset::EditorialViolet] {
            let mut mgr = ThemeManager::default();
            mgr.set_preset(preset);
            assert_eq!(mgr.tokens.accent_royal.to_hex().len(), 7);
            assert!(mgr.tokens.accent_neon.to_hex().starts_with('#'));
            mgr.tokens.font_string_labels = FontToken::new(UiFontFamily::JostMedium, 14.0);

            mgr.save_to_path(&tmp_path).expect("save theme yaml");
            let reloaded = ThemeManager::load_from_path(&tmp_path).expect("reload theme yaml");
            assert_eq!(reloaded, mgr.tokens);
        }

        let _ = std::fs::remove_file(&tmp_path);
    }

    #[test]
    fn test_theme_presets_wcag_contrast_and_purple_accents() {
        for tokens in [
            UiThemeTokens::obsidian_violet(),
            UiThemeTokens::editorial_violet(),
        ] {
            let panel_contrast = tokens.text_primary.contrast_ratio(tokens.bg_panel);
            assert!(
                panel_contrast >= 4.5,
                "Expected >= 4.5 WCAG AA contrast for {} panel text, got {:.2}",
                tokens.name,
                panel_contrast
            );

            let fret_contrast = tokens.fret_text.contrast_ratio(tokens.bg_canvas);
            assert!(
                fret_contrast >= 4.5,
                "Expected >= 4.5 WCAG AA contrast for {} fret text, got {:.2}",
                tokens.name,
                fret_contrast
            );

            assert_ne!(tokens.bg_highlight, tokens.bg_panel);
            assert_ne!(tokens.bg_highlight, tokens.bg_elevated);
            let hl_contrast = tokens.text_primary.contrast_ratio(tokens.bg_highlight);
            assert!(
                hl_contrast >= 4.5,
                "Expected >= 4.5 WCAG AA contrast for {} text on neutral highlight, got {:.2}",
                tokens.name,
                hl_contrast
            );

            for accent in [tokens.accent_royal, tokens.accent_neon] {
                let [r, g, b, _] = accent.0;
                assert!(
                    b > g && r > g,
                    "Expected royal/neon purple dominance (b>g && r>g) in {} ({})",
                    tokens.name,
                    accent.to_hex()
                );
            }
        }
    }

    #[test]
    fn test_theme_apply_and_studio_headless_render() {
        let ctx = egui::Context::default();
        let mut mgr = ThemeManager::default();

        mgr.set_preset(UiThemePreset::ObsidianViolet);
        mgr.apply_if_needed(&ctx);
        assert_eq!(ctx.theme(), egui::Theme::Dark);
        assert!(ctx.style_of(ctx.theme()).visuals.dark_mode);
        assert_eq!(
            ctx.style_of(ctx.theme()).visuals.faint_bg_color,
            mgr.tokens.bg_highlight.to_color32()
        );
        assert!(!mgr.dirty);

        mgr.set_preset(UiThemePreset::EditorialViolet);
        mgr.apply_if_needed(&ctx);
        assert_eq!(ctx.theme(), egui::Theme::Light);
        assert!(!ctx.style_of(ctx.theme()).visuals.dark_mode);
        assert_eq!(
            ctx.style_of(ctx.theme()).visuals.faint_bg_color,
            mgr.tokens.bg_highlight.to_color32()
        );
        assert!(!mgr.dirty);

        mgr.studio_open = true;
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            mgr.render_theme_studio(ui.ctx());
        });
        out.textures_delta.clear();
    }

    #[test]
    fn test_editorial_violet_light_mode_surfaces_and_contrast() {
        let light = UiThemeTokens::editorial_violet();
        assert!(!light.dark_mode);

        let lum = |c: ThemeColor| -> f32 {
            (0.2126 * c.0[0] as f32 + 0.7152 * c.0[1] as f32 + 0.0722 * c.0[2] as f32) / 255.0
        };

        // Canvas should be near-white and brighter than grey panel/app chrome
        assert!(lum(light.bg_canvas) > 0.96);
        assert!(lum(light.bg_canvas) > lum(light.bg_panel));
        assert!(lum(light.bg_panel) > lum(light.bg_app));
        assert!(lum(light.bg_elevated) > lum(light.bg_panel));

        // Primary and secondary text must be dark with strong contrast against canvas and panels
        assert!(lum(light.text_primary) < 0.12);
        assert!(lum(light.text_secondary) < 0.40);
    }
}
