#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

pub mod curve_editor;
mod edo;
pub mod fretboard_editor;
pub mod grid_input;
pub mod harmonic;
mod gui;
pub mod layout;
pub mod midi;
mod mnx;
pub mod pdf_export;
pub mod presets;
mod render;
pub mod synth;
pub mod tuning_table;
mod validate;
pub mod wav_export;
pub mod yaml_editor;

use eframe::egui;

/// Register the Bravura SMuFL font so egui can render music notation glyphs.
pub(crate) fn setup_custom_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "Bravura".to_owned(),
        egui::FontData::from_static(include_bytes!("../assets/Bravura.otf")).into(),
    );
    fonts.font_data.insert(
        "BravuraText".to_owned(),
        egui::FontData::from_static(include_bytes!("../assets/BravuraText.otf")).into(),
    );
    fonts.font_data.insert(
        "Jost Book".to_owned(),
        egui::FontData::from_static(include_bytes!("../assets/Jost/Jost-400-Book.ttf")).into(),
    );
    fonts.font_data.insert(
        "Jost".to_owned(),
        egui::FontData::from_static(include_bytes!("../assets/Jost/Jost-500-Medium.ttf")).into(),
    );
    fonts.font_data.insert(
        "Jost SemiBold".to_owned(),
        egui::FontData::from_static(include_bytes!("../assets/Jost/Jost-600-Semi.ttf")).into(),
    );
    fonts
        .families
        .entry(egui::FontFamily::Name("Bravura".into()))
        .or_default()
        .insert(0, "Bravura".to_owned());
    fonts
        .families
        .entry(egui::FontFamily::Name("BravuraText".into()))
        .or_default()
        .insert(0, "BravuraText".to_owned());
    fonts
        .families
        .entry(egui::FontFamily::Name("Jost Book".into()))
        .or_default()
        .insert(0, "Jost Book".to_owned());
    fonts
        .families
        .entry(egui::FontFamily::Name("Jost".into()))
        .or_default()
        .insert(0, "Jost".to_owned());
    fonts
        .families
        .entry(egui::FontFamily::Name("Jost SemiBold".into()))
        .or_default()
        .insert(0, "Jost SemiBold".to_owned());
    fonts
        .families
        .entry(egui::FontFamily::Name("Serif".into()))
        .or_default()
        .push("Ubuntu-Light".to_owned());
    ctx.set_fonts(fonts);
}

fn main() -> eframe::Result<()> {
    let wgpu_options = {
        #[cfg(target_os = "windows")]
        {
            let mut setup = eframe::egui_wgpu::WgpuSetupCreateNew::without_display_handle();
            setup.instance_descriptor.backends = eframe::egui_wgpu::wgpu::Backends::from_env().unwrap_or(
                eframe::egui_wgpu::wgpu::Backends::DX12,
            );
            eframe::egui_wgpu::WgpuConfiguration {
                wgpu_setup: setup.into(),
                ..Default::default()
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            eframe::egui_wgpu::WgpuConfiguration::default()
        }
    };

    let icon = eframe::icon_data::from_png_bytes(&include_bytes!("../assets/icon.png")[..])
        .expect("Failed to load application icon");

    let options = eframe::NativeOptions {
        wgpu_options,
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1000.0, 600.0])
            .with_icon(icon),
        ..Default::default()
    };

    eframe::run_native(
        "guitab",
        options,
        Box::new(|cc| {
            setup_custom_fonts(&cc.egui_ctx);
            Ok(Box::new(gui::MnxEditorApp::default()))
        }),
    )
}
pub mod rebar;
