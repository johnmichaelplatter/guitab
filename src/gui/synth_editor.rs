//! Interactive Sound Design & Patch Editor UI (`src/gui/synth_editor.rs`).
//!
//! Provides real-time parameter tweaking with lock-free SPSC dispatch, context-aware track targeting,
//! exclusive synthesis engine switching (Physical String vs FM Synth for pitched tracks, Procedural Drum Kit
//! for Channel 10 tracks), frequency response and envelope preview painting, factory preset selection,
//! and JSON preset export/import.

use super::*;
use crate::synth::body::{BiquadFilter, InstrumentProfile};
use crate::synth::command::SynthCommand;
use crate::synth::patch::{
    AdsrEnvelopeParams, DrumFamily, DrumKitParams, DrumRole, DrumVoiceParams, FmVoiceParams,
    HandClapParams, HiHatParams, KickParams, PercAuxParams, PitchedEngine, RideCymbalParams,
    ShakerAndEffectParams, SingleCymbalParams, SnareParams, SynthPreset, TomParams,
};
use crate::synth::SynthEditorTab;
use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};

/// Returns `true` when any part of a slider or DragValue (rail or number box) is double-clicked,
/// surrendering focus from the DragValue so the reset value immediately renders.
fn slider_double_clicked(ui: &egui::Ui, resp: &egui::Response) -> bool {
    let hit = resp.double_clicked()
        || ui.input(|i| {
            i.pointer.button_double_clicked(egui::PointerButton::Primary)
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| resp.rect.contains(p))
        });
    if hit {
        ui.memory_mut(|m| m.surrender_focus(resp.id));
    }
    hit
}

/// Returns the pristine baseline preset corresponding to the active Synth Lab preset selection.
fn active_preset_baseline(app: &MnxEditorApp, is_percussion: bool) -> SynthPreset {
    let factory_presets = SynthPreset::factory_presets();
    let idx = app.synth_lab.selected_preset_idx;
    if let Some(fp) = factory_presets.get(idx).filter(|p| p.is_percussion == is_percussion) {
        return fp.clone();
    }
    if idx >= factory_presets.len() {
        if let Some(up) = app
            .synth_lab
            .user_presets
            .get(idx - factory_presets.len())
            .filter(|p| p.is_percussion == is_percussion)
        {
            return up.clone();
        }
    }
    factory_presets
        .iter()
        .chain(app.synth_lab.user_presets.iter())
        .find(|p| p.is_percussion == is_percussion && p.name == app.synth_lab.preset.name)
        .cloned()
        .unwrap_or_else(|| {
            if is_percussion {
                SynthPreset::linn_808_kit()
            } else {
                SynthPreset::default()
            }
        })
}

/// Formats the Synth Lab "Editing Instrument" dropdown entry as `"{1-based index}: {display_name}"`
/// without redundant preset/body suffixes.
pub(crate) fn format_part_synth_label(idx: usize, part: &crate::mnx::Part) -> String {
    format!("{}: {}", idx + 1, part.display_name(idx))
}

/// Renders the complete Sound Design & Patch Editor floating window.
pub fn render_synth_editor_window(app: &mut MnxEditorApp, ctx: &egui::Context) {
    if !app.synth_lab.open {
        return;
    }

    let mut open = app.synth_lab.open;
    let mut commands_to_send: Vec<SynthCommand> = Vec::new();
    let mut reconnect_requested = false;
    let mut strum_open_requested = false;
    let mut export_json_requested = false;
    let mut import_json_requested = false;

    if !app.synth_lab.output_devices_scanned && !cfg!(test) {
        app.synth_lab.available_output_devices = crate::synth::list_output_devices();
        app.synth_lab.output_devices_scanned = true;
    }

    let engine_info = app.synth_engine.as_ref().map(|e| {
        (
            e.sample_rate(),
            e.channels(),
            e.device_name().to_string(),
            e.buffer_size_label().to_string(),
            e.stream_error_count(),
        )
    });

    let sample_rate = engine_info.as_ref().map(|(sr, _, _, _, _)| *sr).unwrap_or(48_000.0);

    // Validate and clamp target_part_idx
    let part_count = app
        .parsed_mnx
        .as_ref()
        .map(|d| d.parts.len())
        .unwrap_or(1)
        .max(1);
    if app.synth_lab.target_part_idx >= part_count {
        app.synth_lab.target_part_idx = 0;
    }

    // Always bind the editor state to the active target part's persisted preset
    let bound_preset = app.get_part_synth_preset(app.synth_lab.target_part_idx);
    app.synth_lab.preset = bound_preset.clone();
    app.synth_lab.profile = bound_preset.body_params.profile_base;

    let is_target_percussion = app
        .parsed_mnx
        .as_ref()
        .and_then(|d| d.parts.get(app.synth_lab.target_part_idx))
        .map(|p| p.is_percussion())
        .unwrap_or(false);

    egui::Window::new("Sound Design & Patch Editor (Synth Lab)")
        .open(&mut open)
        .resizable(true)
        .default_width(740.0)
        .default_height(780.0)
        .show(ctx, |ui| {
            // -------------------------------------------------------------
            // Top Audio Setup, Output Device Selector, Status & Panic Bar
            // -------------------------------------------------------------
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Audio Output:").strong());

                let selected_dev_label = match &app.synth_lab.selected_output_device {
                    Some(name) => name.clone(),
                    None => {
                        if let Some((_, _, active_dev, _, _)) = &engine_info {
                            format!("System Default ({})", active_dev)
                        } else {
                            "System Default".to_string()
                        }
                    }
                };

                egui::ComboBox::from_id_salt("synth_audio_output_device_combo")
                    .selected_text(selected_dev_label)
                    .width(210.0)
                    .show_ui(ui, |ui| {
                        let is_def = app.synth_lab.selected_output_device.is_none();
                        if ui.selectable_label(is_def, "System Default").clicked() && !is_def {
                            app.synth_lab.selected_output_device = None;
                            reconnect_requested = true;
                        }
                        if !app.synth_lab.available_output_devices.is_empty() {
                            ui.separator();
                            let devices = app.synth_lab.available_output_devices.clone();
                            for dev_name in devices {
                                let is_sel = app
                                    .synth_lab
                                    .selected_output_device
                                    .as_deref()
                                    == Some(dev_name.as_str());
                                if ui.selectable_label(is_sel, &dev_name).clicked() && !is_sel {
                                    app.synth_lab.selected_output_device = Some(dev_name);
                                    reconnect_requested = true;
                                }
                            }
                        }
                    });

                ui.label("Buffer:");
                egui::ComboBox::from_id_salt("synth_audio_buffer_size_combo")
                    .selected_text(app.synth_lab.selected_buffer_size.short_label())
                    .width(72.0)
                    .show_ui(ui, |ui| {
                        for preset_buf in crate::synth::AudioBufferSize::ALL_PRESETS {
                            let is_sel = app.synth_lab.selected_buffer_size == preset_buf;
                            if ui
                                .selectable_label(is_sel, preset_buf.label())
                                .clicked()
                                && !is_sel
                            {
                                app.synth_lab.selected_buffer_size = preset_buf;
                                reconnect_requested = true;
                            }
                        }
                    })
                    .response
                    .on_hover_text(
                        "Audio output buffer size. Use 'Auto' or 1024–2048 frames on Linux if you experience underruns or crackling.",
                    );

                if ui
                    .small_button("Refresh")
                    .on_hover_text("Rescan available audio output devices on this machine")
                    .clicked()
                {
                    app.synth_lab.available_output_devices = crate::synth::list_output_devices();
                    app.synth_lab.output_devices_scanned = true;
                    app.synth_lab.status_msg = Some(format!(
                        "Found {} audio output device(s)",
                        app.synth_lab.available_output_devices.len()
                    ));
                }

                let synth_theme = crate::gui::theme::UiThemeTokens::from_ui(ui);
                if let Some((_sr, _ch, _, _buf_label, err_count)) = &engine_info {
                    if *err_count > 0 {
                        ui.colored_label(
                            synth_theme.status_warn.to_color32(),
                            format!("⚠ {} err", err_count),
                        )
                        .on_hover_text(
                            "Audio stream errors/underruns detected. Try selecting 'Auto' or a larger Buffer size (1024–2048 frames).",
                        );
                    }
                } else {
                    ui.colored_label(
                        synth_theme.status_warn.to_color32(),
                        "Inactive",
                    );
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .small_button("All Notes Off")
                        .on_hover_text("Send SynthCommand::AllNotesOff to immediately silence all voices")
                        .clicked()
                    {
                        app.synth_lab.pending_strum_notes.clear();
                        commands_to_send.push(SynthCommand::AllNotesOff);
                    }
                    if ui
                        .small_button("Init / Reconnect")
                        .on_hover_text("Start or restart the real-time cpal stream on the selected audio output")
                        .clicked()
                    {
                        reconnect_requested = true;
                    }
                });
            });

            if let Some(msg) = &app.synth_lab.status_msg {
                let synth_theme = crate::gui::theme::UiThemeTokens::from_ui(ui);
                let msg_color = if synth_theme.dark_mode {
                    Color32::from_rgb(200, 200, 100)
                } else {
                    synth_theme.status_warn.to_color32()
                };
                ui.label(egui::RichText::new(msg).size(11.0).italics().color(msg_color));
            }

            ui.add_space(2.0);

            // -------------------------------------------------------------
            // 1. Target Instrument / Track Selector (Context-Aware Editing)
            // -------------------------------------------------------------
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Editing Instrument:").strong());

                let current_label = if let Some(doc) = &app.parsed_mnx {
                    if let Some(part) = doc.parts.get(app.synth_lab.target_part_idx) {
                        format_part_synth_label(app.synth_lab.target_part_idx, part)
                    } else {
                        format!(
                            "{}: Track {}",
                            app.synth_lab.target_part_idx + 1,
                            app.synth_lab.target_part_idx + 1
                        )
                    }
                } else {
                    "1: Default Track".to_string()
                };

                let mut target_switched = false;

                egui::ComboBox::from_id_salt("synth_target_part_selector")
                    .selected_text(current_label)
                    .width(220.0)
                    .show_ui(ui, |ui| {
                        let part_entries: Vec<(usize, String)> = if let Some(doc) = &app.parsed_mnx
                        {
                            doc.parts
                                .iter()
                                .enumerate()
                                .map(|(idx, part)| (idx, format_part_synth_label(idx, part)))
                                .collect()
                        } else {
                            Vec::new()
                        };

                        if !part_entries.is_empty() {
                            for (idx, label) in part_entries {
                                if ui
                                    .selectable_label(app.synth_lab.target_part_idx == idx, label)
                                    .clicked()
                                {
                                    if app.synth_lab.target_part_idx != idx {
                                        app.synth_lab.target_part_idx = idx;
                                        target_switched = true;
                                    }
                                }
                            }
                        } else if ui
                            .selectable_label(
                                app.synth_lab.target_part_idx == 0,
                                "1: Default Track (Pitched)",
                            )
                            .clicked()
                        {
                            app.synth_lab.target_part_idx = 0;
                        }
                    });

                if target_switched {
                    // Load new target state
                    let new_p = app.get_part_synth_preset(app.synth_lab.target_part_idx);
                    app.synth_lab.preset = new_p.clone();
                    app.synth_lab.profile = new_p.body_params.profile_base;

                    let is_perc = app
                        .parsed_mnx
                        .as_ref()
                        .and_then(|d| d.parts.get(app.synth_lab.target_part_idx))
                        .map(|p| p.is_percussion())
                        .unwrap_or(false);

                    if is_perc {
                        app.synth_lab.active_tab = SynthEditorTab::DrumKit;
                    } else {
                        app.synth_lab.active_tab = match new_p.engine {
                            PitchedEngine::PhysicalString => SynthEditorTab::PhysicalString,
                            PitchedEngine::FmSynth => SynthEditorTab::FmSynth,
                        };
                    }

                    app.sync_part_to_synth_engine(app.synth_lab.target_part_idx, &new_p);

                    app.synth_lab.status_msg = Some(format!(
                        "Editing Track {}: '{}' ({})",
                        app.synth_lab.target_part_idx + 1,
                        new_p.name,
                        match (is_perc, new_p.engine) {
                            (true, _) => "Drum Kit",
                            (false, PitchedEngine::PhysicalString) => "Physical String",
                            (false, PitchedEngine::FmSynth) => "FM Synth",
                        }
                    ));
                }
            });

            ui.separator();

            // -------------------------------------------------------------
            // 2. Preset Management & Master Level Bar
            // -------------------------------------------------------------
            render_preset_bar(
                ui,
                app,
                &mut commands_to_send,
                &mut export_json_requested,
                &mut import_json_requested,
                is_target_percussion,
            );

            ui.separator();

            // -------------------------------------------------------------
            // 3. Scoped Live Audition Strip
            // -------------------------------------------------------------
            render_scoped_audition_strip(
                ui,
                app,
                &mut commands_to_send,
                &mut strum_open_requested,
                is_target_percussion,
            );

            ui.separator();

            // -------------------------------------------------------------
            // 4. Interactive Frequency / Envelope Preview Canvas
            // -------------------------------------------------------------
            render_visual_preview_canvas(ui, &app.synth_lab, sample_rate, is_target_percussion);

            ui.separator();

            // -------------------------------------------------------------
            // 5. Exclusive Engine Selection & Unified Panels
            // -------------------------------------------------------------
            if is_target_percussion {
                // Drum Mode: Hide pitched tabs, show only Drum Kit Editor
                app.synth_lab.active_tab = SynthEditorTab::DrumKit;
                egui::ScrollArea::vertical()
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        render_drum_kit_tab(ui, app, &mut commands_to_send);
                    });
            } else {
                // Pitched Mode: Hide Drums & Cymbals, show exclusive algorithm tabs
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Synthesis Engine:").strong());

                    let current_engine = app.synth_lab.preset.engine;
                    if ui
                        .selectable_label(
                            current_engine == PitchedEngine::PhysicalString,
                            "1. Physical String (EKS + Body)",
                        )
                        .clicked()
                    {
                        app.synth_lab.active_tab = SynthEditorTab::PhysicalString;
                        app.synth_lab.preset.engine = PitchedEngine::PhysicalString;
                        app.set_part_synth_preset(app.synth_lab.target_part_idx, app.synth_lab.preset.clone());
                        commands_to_send.push(SynthCommand::SetPitchedEngine(PitchedEngine::PhysicalString));
                        commands_to_send.push(SynthCommand::SetPartEngine {
                            part_idx: app.synth_lab.target_part_idx as u8,
                            engine: PitchedEngine::PhysicalString,
                        });
                    }
                    if ui
                        .selectable_label(
                            current_engine == PitchedEngine::FmSynth,
                            "2. FM Synth (2-Operator)",
                        )
                        .clicked()
                    {
                        app.synth_lab.active_tab = SynthEditorTab::FmSynth;
                        app.synth_lab.preset.engine = PitchedEngine::FmSynth;
                        app.set_part_synth_preset(app.synth_lab.target_part_idx, app.synth_lab.preset.clone());
                        commands_to_send.push(SynthCommand::SetPitchedEngine(PitchedEngine::FmSynth));
                        commands_to_send.push(SynthCommand::SetPartEngine {
                            part_idx: app.synth_lab.target_part_idx as u8,
                            engine: PitchedEngine::FmSynth,
                        });
                    }
                });

                ui.add_space(4.0);

                egui::ScrollArea::vertical()
                    .auto_shrink([false, true])
                    .show(ui, |ui| match app.synth_lab.preset.engine {
                        PitchedEngine::PhysicalString => {
                            app.synth_lab.active_tab = SynthEditorTab::PhysicalString;
                            render_unified_string_and_body_panel(ui, app, &mut commands_to_send);
                        }
                        PitchedEngine::FmSynth => {
                            app.synth_lab.active_tab = SynthEditorTab::FmSynth;
                            render_fm_tab(ui, app, &mut commands_to_send);
                        }
                    });
            }
        });

    app.synth_lab.open = open;

    // Dispatch accumulated lock-free commands scoped to the target part
    if !commands_to_send.is_empty() {
        let _ = app.ensure_synth_engine();
        let target_p = app.synth_lab.target_part_idx as u8;
        let active_p = app.selected_part_idx as u8;
        let is_fm_part = app.synth_lab.preset.engine == PitchedEngine::FmSynth;
        let mut fm_audition_strings: Vec<u8> = Vec::new();
        if let Some(engine) = &mut app.synth_engine {
            engine.send(SynthCommand::SetActivePart(target_p));
            for cmd in commands_to_send {
                if is_fm_part {
                    if let SynthCommand::TriggerString { string_idx, .. } = cmd {
                        fm_audition_strings.push(string_idx);
                    }
                }
                engine.send(cmd);
            }
            if target_p != active_p {
                engine.send(SynthCommand::SetActivePart(active_p));
            }
        }
        // Schedule automatic note-off (ADSR Release) for one-shot FM audition buttons so
        // the user hears the full A->D->S->R contour including `release_ms` without droning.
        if !fm_audition_strings.is_empty() {
            let release_at = std::time::Instant::now() + std::time::Duration::from_millis(350);
            for s_idx in fm_audition_strings {
                app.synth_lab.pending_strum_notes.retain(|(_, p, c)| {
                    !(*p == target_p
                        && matches!(c, SynthCommand::MuteString { string_idx, .. } if *string_idx == s_idx))
                });
                app.synth_lab.pending_strum_notes.push((
                    release_at,
                    target_p,
                    SynthCommand::MuteString {
                        string_idx: s_idx,
                        release_rate: 0.9965,
                    },
                ));
            }
        }
    }

    if strum_open_requested {
        strum_current_part_open_strings(app);
    }

    if reconnect_requested {
        app.synth_lab.pending_strum_notes.clear();
        app.midi_player.stop();
        app.synth_engine = None;
        let _ = app.ensure_synth_engine();
        app.sync_live_play_config();
    }

    if export_json_requested {
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Export Synthesizer Preset")
            .add_filter("Synth Preset", &["json"])
            .set_file_name(&format!("{}.json", app.synth_lab.preset.name.replace(' ', "_").to_lowercase()))
            .save_file()
        {
            let mut to_export = app.synth_lab.preset.clone();
            to_export.is_percussion = is_target_percussion;
            if let Err(e) = to_export.save_to_json_file(&path) {
                app.synth_lab.status_msg = Some(format!("Export failed: {}", e));
            } else {
                app.synth_lab.status_msg = Some(format!("Exported preset to {:?}", path));
            }
        }
    }

    if import_json_requested {
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Import Synthesizer Preset")
            .add_filter("Synth Preset", &["json"])
            .pick_file()
        {
            match SynthPreset::load_from_json_file(&path) {
                Ok(loaded) => {
                    if loaded.is_percussion != is_target_percussion {
                        let expected_kind = if is_target_percussion {
                            "percussion"
                        } else {
                            "pitched"
                        };
                        let found_kind = if loaded.is_percussion {
                            "percussion"
                        } else {
                            "pitched"
                        };
                        app.synth_lab.status_msg = Some(format!(
                            "Cannot load {} preset '{}' onto a {} instrument",
                            found_kind, loaded.name, expected_kind
                        ));
                    } else {
                        let factory_len = SynthPreset::factory_presets().len();
                        app.synth_lab.preset = loaded.clone();
                        app.synth_lab.profile = loaded.body_params.profile_base;
                        app.synth_lab.user_presets.push(loaded.clone());
                        app.synth_lab.selected_preset_idx =
                            factory_len + app.synth_lab.user_presets.len() - 1;
                        app.synth_lab.status_msg =
                            Some(format!("Loaded preset '{}'", loaded.name));

                        // Save to target part
                        app.set_part_synth_preset(app.synth_lab.target_part_idx, loaded.clone());

                        // Push full update to audio thread
                        let _ = app.ensure_synth_engine();
                        if let Some(engine) = &mut app.synth_engine {
                            engine.send(SynthCommand::SetInstrumentProfile(
                                loaded.body_params.profile_base,
                            ));
                            engine.send(SynthCommand::SetPitchedEngine(loaded.engine));
                            engine.send(SynthCommand::SetPartEngine {
                                part_idx: app.synth_lab.target_part_idx as u8,
                                engine: loaded.engine,
                            });
                            engine.send(SynthCommand::UpdateStringParams(loaded.string_params));
                            engine.send(SynthCommand::UpdateBodyParams(loaded.body_params));
                            for &role in DrumRole::all() {
                                engine.send(SynthCommand::UpdateDrumParams {
                                    drum_role: role,
                                    params: loaded.drum_params.params_for_role(role),
                                });
                            }
                            engine.send(SynthCommand::UpdateGmVoiceParams(loaded.fm_params));
                        }
                    }
                }
                Err(e) => {
                    app.synth_lab.status_msg = Some(format!("Import error: {}", e));
                }
            }
        }
    }
}

// -----------------------------------------------------------------------------
// Sub-panels & UI Component Implementations
// -----------------------------------------------------------------------------

fn render_preset_bar(
    ui: &mut egui::Ui,
    app: &mut MnxEditorApp,
    commands: &mut Vec<SynthCommand>,
    export_json: &mut bool,
    import_json: &mut bool,
    is_percussion: bool,
) {
    let factory_presets = SynthPreset::factory_presets();

    ui.horizontal(|ui| {
        ui.label(egui::RichText::new("Preset:").strong());

        let current_name = app.synth_lab.preset.name.clone();

        egui::ComboBox::from_id_salt("synth_preset_combo")
            .selected_text(&current_name)
            .width(180.0)
            .show_ui(ui, |ui| {
                ui.label(egui::RichText::new("— Factory Presets —").italics().weak());
                for (i, p) in factory_presets
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| p.is_percussion == is_percussion)
                {
                    if ui.selectable_label(current_name == p.name, &p.name).clicked() {
                        app.synth_lab.selected_preset_idx = i;
                        app.synth_lab.preset = p.clone();
                        app.synth_lab.profile = p.body_params.profile_base;
                        app.synth_lab.pluck_pos = p.string_params.pluck_pos;
                        app.synth_lab.master_gain_db = p.body_params.post_gain_db;
                        app.synth_lab.status_msg = Some(format!("Switched to preset '{}'", p.name));

                        app.set_part_synth_preset(app.synth_lab.target_part_idx, p.clone());

                        commands.push(SynthCommand::SetInstrumentProfile(p.body_params.profile_base));
                        commands.push(SynthCommand::SetPitchedEngine(p.engine));
                        commands.push(SynthCommand::SetPartEngine {
                            part_idx: app.synth_lab.target_part_idx as u8,
                            engine: p.engine,
                        });
                        commands.push(SynthCommand::UpdateStringParams(p.string_params));
                        commands.push(SynthCommand::UpdateBodyParams(p.body_params));
                        for &role in DrumRole::all() {
                            commands.push(SynthCommand::UpdateDrumParams {
                                drum_role: role,
                                params: p.drum_params.params_for_role(role),
                            });
                        }
                        commands.push(SynthCommand::UpdateGmVoiceParams(p.fm_params));
                    }
                }

                let has_compatible_user_presets = app
                    .synth_lab
                    .user_presets
                    .iter()
                    .any(|p| p.is_percussion == is_percussion);
                if has_compatible_user_presets {
                    ui.separator();
                    ui.label(egui::RichText::new("— User Presets —").italics().weak());
                    let mut chosen_user = None;
                    for (u_i, p) in app
                        .synth_lab
                        .user_presets
                        .iter()
                        .enumerate()
                        .filter(|(_, p)| p.is_percussion == is_percussion)
                    {
                        let idx = factory_presets.len() + u_i;
                        if ui.selectable_label(app.synth_lab.selected_preset_idx == idx, &p.name).clicked() {
                            chosen_user = Some((idx, u_i));
                        }
                    }
                    if let Some((idx, u_i)) = chosen_user {
                        let p = app.synth_lab.user_presets[u_i].clone();
                        app.synth_lab.selected_preset_idx = idx;
                        app.synth_lab.preset = p.clone();
                        app.synth_lab.profile = p.body_params.profile_base;
                        app.synth_lab.pluck_pos = p.string_params.pluck_pos;
                        app.synth_lab.master_gain_db = p.body_params.post_gain_db;
                        app.synth_lab.status_msg = Some(format!("Switched to user preset '{}'", p.name));

                        app.set_part_synth_preset(app.synth_lab.target_part_idx, p.clone());

                        commands.push(SynthCommand::SetInstrumentProfile(p.body_params.profile_base));
                        commands.push(SynthCommand::SetPitchedEngine(p.engine));
                        commands.push(SynthCommand::SetPartEngine {
                            part_idx: app.synth_lab.target_part_idx as u8,
                            engine: p.engine,
                        });
                        commands.push(SynthCommand::UpdateStringParams(p.string_params));
                        commands.push(SynthCommand::UpdateBodyParams(p.body_params));
                        for &role in DrumRole::all() {
                            commands.push(SynthCommand::UpdateDrumParams {
                                drum_role: role,
                                params: p.drum_params.params_for_role(role),
                            });
                        }
                        commands.push(SynthCommand::UpdateGmVoiceParams(p.fm_params));
                    }
                }
            });

        if ui
            .button("Reset")
            .on_hover_text("Reset to the default state of the current preset")
            .clicked()
        {
            let def = factory_presets
                .get(app.synth_lab.selected_preset_idx)
                .filter(|p| p.is_percussion == is_percussion)
                .cloned()
                .unwrap_or_else(|| {
                    if is_percussion {
                        SynthPreset::linn_808_kit()
                    } else {
                        SynthPreset::default()
                    }
                });
            app.synth_lab.preset = def.clone();
            app.synth_lab.profile = def.body_params.profile_base;
            app.synth_lab.pluck_pos = def.string_params.pluck_pos;
            app.synth_lab.master_gain_db = def.body_params.post_gain_db;
            app.set_part_synth_preset(app.synth_lab.target_part_idx, def.clone());

            commands.push(SynthCommand::SetInstrumentProfile(def.body_params.profile_base));
            commands.push(SynthCommand::SetPitchedEngine(def.engine));
            commands.push(SynthCommand::SetPartEngine {
                part_idx: app.synth_lab.target_part_idx as u8,
                engine: def.engine,
            });
            commands.push(SynthCommand::UpdateStringParams(def.string_params));
            commands.push(SynthCommand::UpdateBodyParams(def.body_params));
            for &role in DrumRole::all() {
                commands.push(SynthCommand::UpdateDrumParams {
                    drum_role: role,
                    params: def.drum_params.params_for_role(role),
                });
            }
            commands.push(SynthCommand::UpdateGmVoiceParams(def.fm_params));
            app.synth_lab.status_msg = Some("Reset parameters to default".to_string());
        }

        if ui
            .button("Save As...")
            .on_hover_text("Save current sound design state as a new user preset")
            .clicked()
        {
            app.synth_lab.save_dialog_open = !app.synth_lab.save_dialog_open;
        }

        if ui
            .button("Export Preset")
            .on_hover_text("Save complete patch to a preset file")
            .clicked()
        {
            *export_json = true;
        }

        if ui
            .button("Import Preset")
            .on_hover_text("Load patch from a preset file")
            .clicked()
        {
            *import_json = true;
        }
    });

    if app.synth_lab.save_dialog_open {
        ui.horizontal(|ui| {
            ui.label("Preset Name:");
            ui.text_edit_singleline(&mut app.synth_lab.save_preset_name);
            if ui.button("Save").clicked() {
                let mut new_p = app.synth_lab.preset.clone();
                new_p.is_percussion = is_percussion;
                new_p.name = app.synth_lab.save_preset_name.trim().to_string();
                if new_p.name.is_empty() {
                    new_p.name = "Custom Preset".to_string();
                }
                app.synth_lab.user_presets.push(new_p.clone());
                app.synth_lab.selected_preset_idx = factory_presets.len() + app.synth_lab.user_presets.len() - 1;
                app.synth_lab.save_dialog_open = false;
                app.set_part_synth_preset(app.synth_lab.target_part_idx, new_p.clone());
                app.synth_lab.status_msg = Some(format!("Saved user preset '{}'", new_p.name));
            }
            if ui.button("Cancel").clicked() {
                app.synth_lab.save_dialog_open = false;
            }
        });
    }

    // Master Gain & Output Level Slider
    let theme = crate::gui::theme::UiThemeTokens::from_ui(ui);
    let baseline_gain = active_preset_baseline(app, is_percussion)
        .body_params
        .post_gain_db;
    egui::Frame::new()
        .fill(theme.bg_highlight.to_color32())
        .stroke(egui::Stroke::new(1.0, theme.border_subtle.to_color32()))
        .corner_radius(egui::CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(8, 5))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Master Gain:").strong());
                let slider_rail_h = ui.spacing().slider_rail_height;
                let rail_outline_idx = ui.painter().add(egui::Shape::Noop);
                let track_resp = ui
                    .scope(|ui| {
                        ui.visuals_mut().widgets.inactive.bg_fill = if theme.dark_mode {
                            theme.bg_input.to_color32()
                        } else {
                            Color32::from_rgb(0xD4, 0xD8, 0xE2)
                        };
                        ui.add(
                            egui::Slider::new(&mut app.synth_lab.master_gain_db, -24.0..=12.0)
                                .show_value(false)
                                .clamping(egui::SliderClamping::Always),
                        )
                    })
                    .inner;
                let rail_radius = slider_rail_h * 0.5;
                let rail_rect = Rect::from_min_max(
                    Pos2::new(
                        track_resp.rect.left(),
                        track_resp.rect.center().y - rail_radius,
                    ),
                    Pos2::new(
                        track_resp.rect.right(),
                        track_resp.rect.center().y + rail_radius,
                    ),
                );
                let rail_outline = if theme.dark_mode {
                    theme.border_subtle.to_color32()
                } else {
                    theme.border_strong.to_color32()
                };
                ui.painter().set(
                    rail_outline_idx,
                    egui::epaint::RectShape::stroke(
                        rail_rect,
                        rail_radius,
                        Stroke::new(1.0, rail_outline),
                        egui::StrokeKind::Outside,
                    ),
                );
                let val_resp = ui.add(
                    egui::DragValue::new(&mut app.synth_lab.master_gain_db)
                        .range(-24.0..=12.0)
                        .speed(0.1)
                        .fixed_decimals(1)
                        .suffix(" dB"),
                );

                let reset_gain =
                    slider_double_clicked(ui, &track_resp) || slider_double_clicked(ui, &val_resp);
                if reset_gain {
                    app.synth_lab.master_gain_db = baseline_gain;
                    app.synth_lab.preset.body_params.post_gain_db = baseline_gain;
                    app.set_part_synth_preset(
                        app.synth_lab.target_part_idx,
                        app.synth_lab.preset.clone(),
                    );
                    commands.push(SynthCommand::UpdateBodyParams(
                        app.synth_lab.preset.body_params,
                    ));
                    commands.push(SynthCommand::UpdatePartBodyParams {
                        part_idx: app.synth_lab.target_part_idx as u8,
                        params: app.synth_lab.preset.body_params,
                    });
                } else if track_resp.changed() || val_resp.changed() {
                    app.synth_lab.preset.body_params.post_gain_db = app.synth_lab.master_gain_db;
                    app.set_part_synth_preset(
                        app.synth_lab.target_part_idx,
                        app.synth_lab.preset.clone(),
                    );
                    commands.push(SynthCommand::UpdateBodyParams(
                        app.synth_lab.preset.body_params,
                    ));
                    commands.push(SynthCommand::UpdatePartBodyParams {
                        part_idx: app.synth_lab.target_part_idx as u8,
                        params: app.synth_lab.preset.body_params,
                    });
                }
            });
        });
}

fn render_scoped_audition_strip(
    ui: &mut egui::Ui,
    app: &mut MnxEditorApp,
    commands: &mut Vec<SynthCommand>,
    strum_open: &mut bool,
    is_percussion: bool,
) {
    ui.horizontal_wrapped(|ui| {
        ui.label(egui::RichText::new("Live Audition:").strong());

        if is_percussion {
            // Percussion Audition Strip dynamically scoped to the current part's mapped kit lines
            let target_part = app
                .parsed_mnx
                .as_ref()
                .and_then(|d| d.parts.get(app.synth_lab.target_part_idx));
            let mut quick_notes: Vec<(String, u8)> = Vec::new();
            if let Some(part) = target_part {
                for (_line, _id, comp) in part.ordered_kit_lines() {
                    let note = comp.sound.unwrap_or(38);
                    if !quick_notes.iter().any(|(_, n)| *n == note) {
                        let short = comp
                            .ext
                            .short_name
                            .as_deref()
                            .filter(|s| !s.trim().is_empty())
                            .or(comp.name.as_deref())
                            .unwrap_or(crate::presets::gm_percussion_name(note));
                        quick_notes.push((format!("{} ({})", short, note), note));
                    }
                    if quick_notes.len() >= 8 {
                        break;
                    }
                }
            }
            if quick_notes.is_empty() {
                quick_notes = vec![
                    ("Kick (36)".into(), 36),
                    ("Snare (38)".into(), 38),
                    ("Stick (37)".into(), 37),
                    ("Closed HH (42)".into(), 42),
                    ("Open HH (46)".into(), 46),
                    ("Crash 1 (49)".into(), 49),
                    ("Ride 1 (51)".into(), 51),
                    ("Bell (53)".into(), 53),
                ];
            }
            for (label, note) in quick_notes {
                if ui.button(label).clicked() {
                    commands.push(SynthCommand::TriggerDrum {
                        gm_drum_note: note,
                        velocity: app.synth_lab.velocity,
                    });
                }
            }
            if ui
                .button("Hit All Kit Lines")
                .on_hover_text("Audition all defined kit lines for this percussion part")
                .clicked()
            {
                *strum_open = true;
            }
        } else {
            // Pitched Audition Strip (scoped to active PitchedEngine)
            let is_fm = app.synth_lab.preset.engine == PitchedEngine::FmSynth;

            let trigger_pitch = |cmds: &mut Vec<SynthCommand>, string_idx: u8, freq_hz: f64, vel: f32, pluck_p: f32| {
                cmds.push(SynthCommand::TriggerString {
                    string_idx,
                    freq_hz,
                    velocity: vel,
                    pluck_pos: pluck_p,
                    palm_mute: 0.0,
                    harmonic_node: None,
                });
            };

            if ui
                .button("Low E2 (82 Hz)")
                .on_hover_text("Trigger low string at 82.41 Hz (E2)")
                .clicked()
            {
                trigger_pitch(commands, 1, 82.40689, app.synth_lab.velocity, app.synth_lab.preset.string_params.pluck_pos);
            }

            if ui
                .button("E3 (165 Hz)")
                .on_hover_text("Trigger middle string at 164.81 Hz (E3)")
                .clicked()
            {
                trigger_pitch(commands, 3, 164.8138, app.synth_lab.velocity, app.synth_lab.preset.string_params.pluck_pos);
            }

            if ui
                .button("High E4 (330 Hz)")
                .on_hover_text("Trigger high string at 329.63 Hz (E4)")
                .clicked()
            {
                trigger_pitch(commands, 6, 329.6276, app.synth_lab.velocity, app.synth_lab.preset.string_params.pluck_pos);
            }

            if !is_fm {
                if ui
                    .button("Harmonic 2/1 (1st string)")
                    .on_hover_text("Pluck the 1st string at the 2/1 octave harmonic node")
                    .clicked()
                {
                    let str1_hz = app
                        .parsed_mnx
                        .as_ref()
                        .and_then(|doc| {
                            let part = doc
                                .parts
                                .get(app.synth_lab.target_part_idx)
                                .or_else(|| doc.parts.first())?;
                            let table =
                                crate::tuning_table::FretboardFrequencyTable::from_doc_part(
                                    doc, part,
                                );
                            table.string_fret_to_frequency_hz(part, 1, 0)
                        })
                        .unwrap_or(329.6276);
                    commands.push(SynthCommand::TriggerString {
                        string_idx: 1,
                        freq_hz: str1_hz,
                        velocity: app.synth_lab.velocity,
                        pluck_pos: 0.15,
                        palm_mute: 0.0,
                        harmonic_node: Some(2),
                    });
                }
            }

            if ui
                .button("Strum Tab Open Strings")
                .on_hover_text("Strum all open strings of the current tab part using exact microtonal tuning")
                .clicked()
            {
                *strum_open = true;
            }
        }
    });
}

fn render_visual_preview_canvas(
    ui: &mut egui::Ui,
    state: &crate::synth::SynthTestLabState,
    sample_rate: f32,
    is_percussion: bool,
) {
    let desired_size = Vec2::new(560.0_f32.min(ui.available_width().max(320.0)), 85.0);
    let (rect, _response) = ui.allocate_exact_size(desired_size, egui::Sense::hover());
    let painter = ui.painter_at(rect);

    // Dark sleek synthesizer canvas background
    painter.rect_filled(rect, 4.0, Color32::from_rgb(18, 22, 28));
    painter.rect_stroke(
        rect,
        4.0,
        Stroke::new(1.0, Color32::from_rgb(45, 55, 70)),
        egui::StrokeKind::Inside,
    );

    if is_percussion {
        paint_drum_envelopes_preview(&painter, rect, &state.preset.drum_params, state.active_drum_role);
    } else {
        match state.preset.engine {
            PitchedEngine::PhysicalString => {
                paint_frequency_response_preview(&painter, rect, &state.preset.body_params, sample_rate);
            }
            PitchedEngine::FmSynth => {
                paint_fm_adsr_preview(&painter, rect, &state.preset.fm_params);
            }
        }
    }
}

/// Paints the magnitude response curve of the 4 parametric biquad bands.
fn paint_frequency_response_preview(
    painter: &egui::Painter,
    rect: Rect,
    body: &crate::synth::patch::BodyResonatorParams,
    sample_rate: f32,
) {
    let min_freq = 20.0_f32;
    let max_freq = 20_000.0_f32;
    let log_min = min_freq.log10();
    let log_max = max_freq.log10();

    let db_min = -24.0_f32;
    let db_max = 24.0_f32;

    let y_from_db = |db: f32| -> f32 {
        let norm = (db - db_min) / (db_max - db_min);
        rect.max.y - norm.clamp(0.0, 1.0) * rect.height()
    };

    let x_from_freq = |f: f32| -> f32 {
        let log_f = f.clamp(min_freq, max_freq).log10();
        rect.min.x + ((log_f - log_min) / (log_max - log_min)) * rect.width()
    };

    // Grid lines: 0 dB line
    let zero_y = y_from_db(0.0);
    painter.line_segment(
        [Pos2::new(rect.min.x, zero_y), Pos2::new(rect.max.x, zero_y)],
        Stroke::new(1.0, Color32::from_rgb(60, 75, 95)),
    );
    // +12 dB & -12 dB lines
    painter.line_segment(
        [Pos2::new(rect.min.x, y_from_db(12.0)), Pos2::new(rect.max.x, y_from_db(12.0))],
        Stroke::new(0.5, Color32::from_rgb(35, 45, 60)),
    );
    painter.line_segment(
        [Pos2::new(rect.min.x, y_from_db(-12.0)), Pos2::new(rect.max.x, y_from_db(-12.0))],
        Stroke::new(0.5, Color32::from_rgb(35, 45, 60)),
    );

    // Vertical frequency markers: 100 Hz, 1 kHz, 10 kHz
    for &f_mark in &[100.0, 1_000.0, 10_000.0] {
        let x = x_from_freq(f_mark);
        painter.line_segment(
            [Pos2::new(x, rect.min.y), Pos2::new(x, rect.max.y)],
            Stroke::new(0.5, Color32::from_rgb(35, 45, 60)),
        );
    }

    // Build biquad filter objects for each active band to evaluate their transfer function
    let mut filters: Vec<BiquadFilter> = Vec::with_capacity(4);
    for b in &body.bands {
        if b.enabled {
            let f = b.freq_hz.clamp(20.0, sample_rate * 0.45);
            let q = b.q.clamp(0.1, 15.0);
            let g = b.gain_db.clamp(-24.0, 24.0);
            let filt = BiquadFilter::peaking_eq(sample_rate, f, q, g);
            filters.push(filt);
        }
    }

    let steps = 96;
    let mut points: Vec<Pos2> = Vec::with_capacity(steps + 1);

    for s in 0..=steps {
        let t = (s as f32) / (steps as f32);
        let log_f = log_min + t * (log_max - log_min);
        let freq = 10.0_f32.powf(log_f);

        let mut total_db = 0.0_f32;
        for filt in &filters {
            total_db += filt.magnitude_db(freq, sample_rate);
        }
        total_db += body.post_gain_db;

        let px = rect.min.x + t * rect.width();
        let py = y_from_db(total_db);
        points.push(Pos2::new(px, py));
    }

    // Draw the curve with vibrant teal stroke
    painter.add(egui::Shape::line(
        points,
        Stroke::new(2.0, Color32::from_rgb(90, 230, 200)),
    ));

    // Legend label
    painter.text(
        Pos2::new(rect.min.x + 8.0, rect.min.y + 6.0),
        egui::Align2::LEFT_TOP,
        format!("EQ / Body Spectrum: {} (Gain {:+.1} dB)", body.profile_base.label(), body.post_gain_db),
        egui::FontId::proportional(11.0),
        Color32::from_rgb(170, 210, 230),
    );
}

/// Paints procedural drum envelopes and waveforms for any of the 28 active drum/percussion roles.
fn paint_drum_envelopes_preview(
    painter: &egui::Painter,
    rect: Rect,
    params: &DrumKitParams,
    active_role: DrumRole,
) {
    let half_w = rect.width() * 0.48;
    let role_name = active_role.display_name();

    match params.params_for_role(active_role) {
        DrumVoiceParams::Kick(k) => {
            let mut pitch_pts: Vec<Pos2> = Vec::with_capacity(41);
            let p_span = k.pitch_start_hz - k.pitch_end_hz;
            for s in 0..=40 {
                let t = (s as f32) / 40.0;
                let env = (-t * (100.0 / k.pitch_decay_ms.max(5.0))).exp();
                let f = k.pitch_end_hz + p_span * env;
                let norm_f = (f - 30.0) / (250.0 - 30.0);
                let px = rect.min.x + t * half_w;
                let py = rect.max.y - (norm_f.clamp(0.0, 1.0) * (rect.height() - 18.0) + 9.0);
                pitch_pts.push(Pos2::new(px, py));
            }
            painter.add(egui::Shape::line(pitch_pts, Stroke::new(2.0, Color32::from_rgb(255, 140, 90))));

            let right_start = rect.min.x + half_w + 10.0;
            let right_w = rect.max.x - right_start;
            let mut body_pts: Vec<Pos2> = Vec::with_capacity(41);
            for s in 0..=40 {
                let t = (s as f32) / 40.0;
                let amp = (-t * (400.0 / k.body_decay_ms.max(10.0))).exp();
                let px = right_start + t * right_w;
                let py = rect.max.y - (amp.clamp(0.0, 1.0) * (rect.height() - 18.0) + 9.0);
                body_pts.push(Pos2::new(px, py));
            }
            painter.add(egui::Shape::line(body_pts, Stroke::new(2.0, Color32::from_rgb(100, 220, 140))));

            painter.text(
                Pos2::new(rect.min.x + 8.0, rect.min.y + 6.0),
                egui::Align2::LEFT_TOP,
                format!(
                    "{}: Pitch {:.0}->{:.0}Hz ({:.0}ms) | Body Decay {:.0}ms | Vol {:.1} dB",
                    role_name, k.pitch_start_hz, k.pitch_end_hz, k.pitch_decay_ms, k.body_decay_ms, k.volume_db
                ),
                egui::FontId::proportional(11.0),
                Color32::from_rgb(255, 200, 160),
            );
        }
        DrumVoiceParams::Snare(s) => {
            let mut tone_pts: Vec<Pos2> = Vec::with_capacity(41);
            let mut wire_pts: Vec<Pos2> = Vec::with_capacity(41);
            for i in 0..=40 {
                let t = (i as f32) / 40.0;
                let amp_t = (-t * (220.0 / s.tone_decay_ms.max(10.0))).exp();
                let amp_w = (-t * (300.0 / s.noise_decay_ms.max(10.0))).exp();
                let px = rect.min.x + t * rect.width();
                tone_pts.push(Pos2::new(px, rect.max.y - (amp_t.clamp(0.0, 1.0) * (rect.height() - 18.0) + 9.0)));
                wire_pts.push(Pos2::new(px, rect.max.y - (amp_w.clamp(0.0, 1.0) * (rect.height() - 18.0) + 9.0)));
            }
            painter.add(egui::Shape::line(wire_pts, Stroke::new(1.8, Color32::from_rgb(120, 190, 255))));
            painter.add(egui::Shape::line(tone_pts, Stroke::new(1.8, Color32::from_rgb(255, 190, 110))));

            painter.text(
                Pos2::new(rect.min.x + 8.0, rect.min.y + 6.0),
                egui::Align2::LEFT_TOP,
                format!(
                    "{}: Modes {:.0}/{:.0}Hz | Wire {:.0}Hz ({:.0}ms) | Vol {:.1} dB",
                    role_name, s.tone_freq_hz, s.mode2_freq_hz, s.wire_cutoff_hz, s.noise_decay_ms, s.volume_db
                ),
                egui::FontId::proportional(11.0),
                Color32::from_rgb(200, 220, 255),
            );
        }
        DrumVoiceParams::HandClap(c) => {
            let mut clap_pts: Vec<Pos2> = Vec::with_capacity(61);
            for i in 0..=60 {
                let t = (i as f32) / 60.0;
                let ms = t * 240.0;
                let burst = if ms < c.clap_spacing_ms * 3.2 {
                    0.45 + 0.55 * ((ms / c.clap_spacing_ms.max(3.0)) * std::f32::consts::TAU).cos().abs()
                } else {
                    (-(ms - c.clap_spacing_ms * 3.2) / c.tail_decay_ms.max(20.0)).exp()
                };
                let px = rect.min.x + t * rect.width();
                let py = rect.max.y - (burst.clamp(0.0, 1.0) * (rect.height() - 18.0) + 9.0);
                clap_pts.push(Pos2::new(px, py));
            }
            painter.add(egui::Shape::line(clap_pts, Stroke::new(2.0, Color32::from_rgb(255, 170, 190))));

            painter.text(
                Pos2::new(rect.min.x + 8.0, rect.min.y + 6.0),
                egui::Align2::LEFT_TOP,
                format!(
                    "{}: Burst {:.1}ms | Formant {:.0}Hz (Q {:.1}) | Tail {:.0}ms | Vol {:.1} dB",
                    role_name, c.clap_spacing_ms, c.bandpass_hz, c.bandpass_q, c.tail_decay_ms, c.volume_db
                ),
                egui::FontId::proportional(11.0),
                Color32::from_rgb(255, 210, 220),
            );
        }
        DrumVoiceParams::Toms(t) => {
            let mut tom_pts: Vec<Pos2> = Vec::with_capacity(41);
            for i in 0..=40 {
                let u = (i as f32) / 40.0;
                let amp = (-u * (400.0 / t.decay_ms.max(10.0))).exp();
                let px = rect.min.x + u * rect.width();
                let py = rect.max.y - (amp.clamp(0.0, 1.0) * (rect.height() - 18.0) + 9.0);
                tom_pts.push(Pos2::new(px, py));
            }
            painter.add(egui::Shape::line(tom_pts, Stroke::new(2.0, Color32::from_rgb(220, 160, 240))));

            painter.text(
                Pos2::new(rect.min.x + 8.0, rect.min.y + 6.0),
                egui::Align2::LEFT_TOP,
                format!(
                    "{}: Pitch {:.2}x | Drop {:.2} | Decay {:.0}ms | Shell {:.2} | Vol {:.1} dB",
                    role_name, t.pitch_scale, t.pitch_drop_ratio, t.decay_ms, t.shell_wood_cavity, t.volume_db
                ),
                egui::FontId::proportional(11.0),
                Color32::from_rgb(235, 205, 250),
            );
        }
        DrumVoiceParams::HiHats(h) => {
            let mut closed_pts: Vec<Pos2> = Vec::with_capacity(41);
            let mut open_pts: Vec<Pos2> = Vec::with_capacity(41);
            for i in 0..=40 {
                let u = (i as f32) / 40.0;
                let amp_c = (-u * (100.0 / h.closed_decay_ms.max(5.0))).exp();
                let amp_o = (-u * (800.0 / h.open_decay_ms.max(10.0))).exp();
                let px = rect.min.x + u * rect.width();
                closed_pts.push(Pos2::new(px, rect.max.y - (amp_c * (rect.height() - 20.0) + 10.0)));
                open_pts.push(Pos2::new(px, rect.max.y - (amp_o * (rect.height() - 20.0) + 10.0)));
            }
            painter.add(egui::Shape::line(open_pts, Stroke::new(1.5, Color32::from_rgb(255, 220, 120))));
            painter.add(egui::Shape::line(closed_pts, Stroke::new(2.0, Color32::from_rgb(140, 240, 220))));

            painter.text(
                Pos2::new(rect.min.x + 8.0, rect.min.y + 6.0),
                egui::Align2::LEFT_TOP,
                format!(
                    "{}: HP {:.0}Hz | Closed {:.0}ms ({:.1}dB) | Open {:.0}ms ({:.1}dB)",
                    role_name, h.highpass_cutoff_hz, h.closed_decay_ms, h.closed_volume_db, h.open_decay_ms, h.open_volume_db
                ),
                egui::FontId::proportional(11.0),
                Color32::from_rgb(240, 240, 180),
            );
        }
        DrumVoiceParams::SingleCymbal(c) => {
            let mut pts: Vec<Pos2> = Vec::with_capacity(41);
            for i in 0..=40 {
                let u = (i as f32) / 40.0;
                let bloom = (u * 12.0).min(1.0);
                let amp = bloom * (-u * (1500.0 / c.decay_ms.max(30.0))).exp();
                let px = rect.min.x + u * rect.width();
                pts.push(Pos2::new(px, rect.max.y - (amp * (rect.height() - 20.0) + 10.0)));
            }
            painter.add(egui::Shape::line(pts, Stroke::new(2.0, Color32::from_rgb(255, 145, 185))));

            painter.text(
                Pos2::new(rect.min.x + 8.0, rect.min.y + 6.0),
                egui::Align2::LEFT_TOP,
                format!(
                    "{}: Size {:.2}x | Cutoff {:.0}Hz | Decay {:.0}ms | Shimmer {:.2} | Vol {:.1} dB",
                    role_name, c.bronze_size_pitch, c.cutoff_hz, c.decay_ms, c.nonlin_shimmer, c.volume_db
                ),
                egui::FontId::proportional(11.0),
                Color32::from_rgb(255, 205, 225),
            );
        }
        DrumVoiceParams::RideCymbal(r) => {
            let mut bow_pts: Vec<Pos2> = Vec::with_capacity(41);
            let mut bell_pts: Vec<Pos2> = Vec::with_capacity(41);
            for i in 0..=40 {
                let u = (i as f32) / 40.0;
                let amp_bow = (-u * (1500.0 / (r.bow_decay_ms as f32).max(30.0))).exp();
                let amp_bell = (-u * (1500.0 / (r.bell_decay_ms as f32).max(30.0))).exp();
                let px = rect.min.x + u * rect.width();
                bow_pts.push(Pos2::new(px, rect.max.y - (amp_bow * (rect.height() - 20.0) + 10.0)));
                bell_pts.push(Pos2::new(px, rect.max.y - (amp_bell * (rect.height() - 20.0) + 10.0)));
            }
            painter.add(egui::Shape::line(bow_pts, Stroke::new(1.8, Color32::from_rgb(150, 210, 255))));
            painter.add(egui::Shape::line(bell_pts, Stroke::new(1.8, Color32::from_rgb(255, 215, 120))));

            painter.text(
                Pos2::new(rect.min.x + 8.0, rect.min.y + 6.0),
                egui::Align2::LEFT_TOP,
                format!(
                    "{}: Bow {:.0}ms ({:.1}dB) | Bell {:.0}ms ({:.1}dB) | Size {:.2}x",
                    role_name, r.bow_decay_ms, r.bow_volume_db, r.bell_decay_ms, r.bell_volume_db, r.bronze_size_pitch
                ),
                egui::FontId::proportional(11.0),
                Color32::from_rgb(210, 230, 255),
            );
        }
        DrumVoiceParams::PercAux(a) => {
            let mut aux_pts: Vec<Pos2> = Vec::with_capacity(41);
            for i in 0..=40 {
                let u = (i as f32) / 40.0;
                let amp = (-u * (350.0 / a.decay_ms.max(10.0))).exp();
                let px = rect.min.x + u * rect.width();
                aux_pts.push(Pos2::new(px, rect.max.y - (amp * (rect.height() - 20.0) + 10.0)));
            }
            painter.add(egui::Shape::line(aux_pts, Stroke::new(2.0, Color32::from_rgb(255, 215, 110))));

            painter.text(
                Pos2::new(rect.min.x + 8.0, rect.min.y + 6.0),
                egui::Align2::LEFT_TOP,
                format!(
                    "{}: Modes {:.0}Hz + {:.0}Hz (Q {:.1}) | Decay {:.0}ms | Vol {:.1} dB",
                    role_name, a.freq1_hz, a.freq2_hz, a.bandpass_q, a.decay_ms, a.volume_db
                ),
                egui::FontId::proportional(11.0),
                Color32::from_rgb(255, 235, 180),
            );
        }
        DrumVoiceParams::ShakerEffect(s) => {
            let mut pts: Vec<Pos2> = Vec::with_capacity(51);
            for i in 0..=50 {
                let u = (i as f32) / 50.0;
                let env = (-u * (450.0 / s.decay_ms.max(15.0))).exp();
                let mod_w = 0.65 + 0.35 * (u * (8.0 + 18.0 * s.texture_rate) * std::f32::consts::TAU).sin().abs();
                let amp = env * mod_w;
                let px = rect.min.x + u * rect.width();
                pts.push(Pos2::new(px, rect.max.y - (amp.clamp(0.0, 1.0) * (rect.height() - 20.0) + 10.0)));
            }
            painter.add(egui::Shape::line(pts, Stroke::new(2.0, Color32::from_rgb(130, 235, 195))));

            painter.text(
                Pos2::new(rect.min.x + 8.0, rect.min.y + 6.0),
                egui::Align2::LEFT_TOP,
                format!(
                    "{}: Bright {:.0}Hz | Decay {:.0}ms | Pitch {:.2}x | Texture {:.2} | Vol {:.1} dB",
                    role_name, s.brightness_hz, s.decay_ms, s.pitch_scale, s.texture_rate, s.volume_db
                ),
                egui::FontId::proportional(11.0),
                Color32::from_rgb(195, 245, 225),
            );
        }
    }
}

/// Paints the FM Carrier & Modulator ADSR curves side-by-side.
fn paint_fm_adsr_preview(
    painter: &egui::Painter,
    rect: Rect,
    params: &FmVoiceParams,
) {
    let half_w = rect.width() * 0.48;

    let make_adsr_points = |adsr: &AdsrEnvelopeParams, offset_x: f32, width: f32| -> Vec<Pos2> {
        let total_time = adsr.attack_ms + adsr.decay_ms + 150.0 + adsr.release_ms;
        let x_from_t = |t_ms: f32| -> f32 {
            offset_x + (t_ms / total_time.max(10.0)) * width
        };
        let y_from_amp = |amp: f32| -> f32 {
            rect.max.y - (amp.clamp(0.0, 1.0) * (rect.height() - 20.0) + 10.0)
        };

        vec![
            Pos2::new(x_from_t(0.0), y_from_amp(0.0)),
            Pos2::new(x_from_t(adsr.attack_ms), y_from_amp(1.0)),
            Pos2::new(x_from_t(adsr.attack_ms + adsr.decay_ms), y_from_amp(adsr.sustain)),
            Pos2::new(x_from_t(adsr.attack_ms + adsr.decay_ms + 150.0), y_from_amp(adsr.sustain)),
            Pos2::new(x_from_t(total_time), y_from_amp(0.0)),
        ]
    };

    let carrier_pts = make_adsr_points(&params.carrier_adsr, rect.min.x, half_w);
    painter.add(egui::Shape::line(
        carrier_pts,
        Stroke::new(2.0, Color32::from_rgb(120, 240, 160)),
    ));

    let right_start = rect.min.x + half_w + 10.0;
    let right_w = rect.max.x - right_start;
    let mod_pts = make_adsr_points(&params.mod_adsr, right_start, right_w);
    painter.add(egui::Shape::line(
        mod_pts,
        Stroke::new(2.0, Color32::from_rgb(255, 140, 220)),
    ));

    painter.text(
        Pos2::new(rect.min.x + 8.0, rect.min.y + 6.0),
        egui::Align2::LEFT_TOP,
        format!(
            "FM Carrier ADSR (Green) | Modulator ADSR (Pink) - Ratio {:.2}, Index {:.2}",
            params.mod_ratio, params.mod_index
        ),
        egui::FontId::proportional(11.0),
        Color32::from_rgb(220, 240, 200),
    );
}

// -----------------------------------------------------------------------------
// Inspector Panels: Unified Physical String, Expanded GM Drum Kit, FM Synth
// -----------------------------------------------------------------------------

/// Unified panel merging Extended Karplus-Strong string waveguide and post-string Body/Amp Resonator.
fn render_unified_string_and_body_panel(
    ui: &mut egui::Ui,
    app: &mut MnxEditorApp,
    commands: &mut Vec<SynthCommand>,
) {
    let mut str_changed = false;
    let mut body_changed = false;

    // Archetype Profile Selector
    ui.group(|ui| {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Instrument Body:").strong());

            let current_prof = app.synth_lab.preset.body_params.profile_base;
            for prof in [
                InstrumentProfile::AcousticGuitar,
                InstrumentProfile::ElectricClean,
                InstrumentProfile::ElectricOverdrive,
                InstrumentProfile::FingeredBass,
                InstrumentProfile::PickedBass,
                InstrumentProfile::HarpOrLute,
            ] {
                if ui.selectable_label(current_prof == prof, prof.label()).clicked() {
                    app.synth_lab.profile = prof;
                    app.synth_lab.preset.body_params.profile_base = prof;
                    commands.push(SynthCommand::SetInstrumentProfile(prof));
                    body_changed = true;
                }
            }
        });
    });

    ui.add_space(4.0);

    let mut p = app.synth_lab.preset.string_params;
    let mut bp = app.synth_lab.preset.body_params;
    let baseline = active_preset_baseline(app, false);
    let base_p = baseline.string_params;
    let base_bp = baseline.body_params;

    // Two-Column Grid: Left = String & Pluck (EKS), Right = Body & Amp Resonator
    ui.columns(2, |cols| {
        // ---------------------------------------------------------
        // Column 1: String & Pluck (Extended Karplus-Strong)
        // ---------------------------------------------------------
        cols[0].group(|ui| {
            ui.label(egui::RichText::new("String Waveguide (EKS):").strong());
            ui.add_space(2.0);

            egui::Grid::new("unified_string_params_grid")
                .num_columns(2)
                .spacing([8.0, 4.0])
                .show(ui, |ui| {
                    ui.label("Pluck Position:");
                    let resp = ui.add(
                        egui::Slider::new(&mut p.pluck_pos, 0.05..=0.50)
                            .text("bridge -> neck"),
                    );
                    if resp.changed() { str_changed = true; }
                    if slider_double_clicked(ui, &resp) { p.pluck_pos = base_p.pluck_pos; str_changed = true; }
                    ui.end_row();

                    ui.label("Pick Hardness:");
                    let resp = ui.add(
                        egui::Slider::new(&mut p.pick_hardness, 500.0..=16_000.0)
                            .logarithmic(true)
                            .suffix(" Hz"),
                    );
                    if resp.changed() { str_changed = true; }
                    if slider_double_clicked(ui, &resp) { p.pick_hardness = base_p.pick_hardness; str_changed = true; }
                    ui.end_row();

                    ui.label("Pluck Noise Mix:");
                    let resp = ui.add(egui::Slider::new(&mut p.noise_mix, 0.0..=1.0));
                    if resp.changed() { str_changed = true; }
                    if slider_double_clicked(ui, &resp) { p.noise_mix = base_p.noise_mix; str_changed = true; }
                    ui.end_row();

                    ui.label("Sustain (T60):");
                    let resp = ui.add(
                        egui::Slider::new(&mut p.t60_decay_sec, 0.1..=10.0)
                            .suffix(" s")
                            .logarithmic(true),
                    );
                    if resp.changed() { str_changed = true; }
                    if slider_double_clicked(ui, &resp) { p.t60_decay_sec = base_p.t60_decay_sec; str_changed = true; }
                    ui.end_row();

                    ui.label("Brightness (S):");
                    let resp = ui.add(egui::Slider::new(&mut p.brightness_s, 0.01..=0.99));
                    if resp.changed() { str_changed = true; }
                    if slider_double_clicked(ui, &resp) { p.brightness_s = base_p.brightness_s; str_changed = true; }
                    ui.end_row();

                    ui.label("Stiffness Dispersion:");
                    let resp = ui.add(egui::Slider::new(&mut p.inharmonicity_dispersion, 0.0..=0.80));
                    if resp.changed() { str_changed = true; }
                    if slider_double_clicked(ui, &resp) { p.inharmonicity_dispersion = base_p.inharmonicity_dispersion; str_changed = true; }
                    ui.end_row();

                    ui.label("Palm Mute Damping:");
                    let resp = ui.add(egui::Slider::new(&mut p.palm_mute_damping, 0.01..=0.80));
                    if resp.changed() { str_changed = true; }
                    if slider_double_clicked(ui, &resp) { p.palm_mute_damping = base_p.palm_mute_damping; str_changed = true; }
                    ui.end_row();

                    ui.label("Harmonic Damping:");
                    let resp = ui.add(
                        egui::Slider::new(&mut p.harmonic_damping_ms, 10.0..=500.0)
                            .suffix(" ms"),
                    );
                    if resp.changed() { str_changed = true; }
                    if slider_double_clicked(ui, &resp) { p.harmonic_damping_ms = base_p.harmonic_damping_ms; str_changed = true; }
                    ui.end_row();
                });

            ui.add_space(4.0);
            ui.separator();
            ui.label(egui::RichText::new("Physical Modeling Realism:").strong());
            ui.add_space(2.0);

            egui::Grid::new("unified_string_realism_grid")
                .num_columns(2)
                .spacing([8.0, 4.0])
                .show(ui, |ui| {
                    ui.label("Dual-Polarization Bloom:")
                        .on_hover_text(format!(
                            "Coupled H/V waveguides with two-stage decay & harmonic bloom (detune {:.2} cents, coupling {:.4})",
                            p.polarization_detune_cents, p.polarization_coupling
                        ));
                    let mut bloom = (p.polarization_coupling / 0.024).clamp(0.0, 1.0);
                    let resp = ui.add(egui::Slider::new(&mut bloom, 0.0..=1.0));
                    if slider_double_clicked(ui, &resp) {
                        p.polarization_coupling = base_p.polarization_coupling;
                        p.polarization_detune_cents = base_p.polarization_detune_cents;
                        str_changed = true;
                    } else if resp.changed() {
                        p.polarization_coupling = bloom * 0.024;
                        p.polarization_detune_cents = bloom * 1.4;
                        str_changed = true;
                    }
                    ui.end_row();

                    ui.label("Tension Pitch Bend:")
                        .on_hover_text("Energy-driven string tension pitch drop over the first 50–100 ms on hard plucks");
                    let resp = ui.add(egui::Slider::new(&mut p.tension_mod_amount, 0.0..=1.0));
                    if resp.changed() { str_changed = true; }
                    if slider_double_clicked(ui, &resp) { p.tension_mod_amount = base_p.tension_mod_amount; str_changed = true; }
                    ui.end_row();

                    ui.label("Fret Buzz Sizzle:")
                        .on_hover_text("Asymmetric fret-clearance soft-clipping barrier triggered only on high-velocity plucks");
                    let resp = ui.add(egui::Slider::new(&mut p.fret_buzz_sizzle, 0.0..=1.0));
                    if resp.changed() { str_changed = true; }
                    if slider_double_clicked(ui, &resp) { p.fret_buzz_sizzle = base_p.fret_buzz_sizzle; str_changed = true; }
                    ui.end_row();

                    ui.label("Sympathetic Resonance:")
                        .on_hover_text(format!(
                            "Passive bridge-bus coupling across unmuted strings for natural chord & open-string bloom (coupling {:.4})",
                            p.sympathetic_coupling
                        ));
                    let mut symp_norm = (p.sympathetic_coupling / 0.010).clamp(0.0, 1.0);
                    let resp = ui.add(egui::Slider::new(&mut symp_norm, 0.0..=1.0));
                    if slider_double_clicked(ui, &resp) {
                        p.sympathetic_coupling = base_p.sympathetic_coupling;
                        str_changed = true;
                    } else if resp.changed() {
                        p.sympathetic_coupling = symp_norm * 0.010;
                        str_changed = true;
                    }
                    ui.end_row();
                });
        });

        // ---------------------------------------------------------
        // Column 2: Body Resonator & Cabinet Filter Bank
        // ---------------------------------------------------------
        cols[1].group(|ui| {
            ui.label(egui::RichText::new("Body & Resonator:").strong());
            ui.add_space(2.0);

            egui::Grid::new("unified_body_core_grid")
                .num_columns(2)
                .spacing([8.0, 4.0])
                .show(ui, |ui| {
                    ui.label("Wet/Dry Mix:");
                    let resp = ui.add(egui::Slider::new(&mut bp.body_wet_mix, 0.0..=1.0));
                    if resp.changed() { body_changed = true; }
                    if slider_double_clicked(ui, &resp) { bp.body_wet_mix = base_bp.body_wet_mix; body_changed = true; }
                    ui.end_row();

                    ui.label("Wood Modal Knock / Air:")
                        .on_hover_text("12-mode high-Q wood/cabinet resonant bank + 4-tap Householder micro soundboard diffusion (< 2.5 ms)");
                    let resp = ui.add(egui::Slider::new(&mut bp.modal_knock_air, 0.0..=1.0));
                    if resp.changed() { body_changed = true; }
                    if slider_double_clicked(ui, &resp) { bp.modal_knock_air = base_bp.modal_knock_air; body_changed = true; }
                    ui.end_row();

                    ui.label("Overdrive Drive:");
                    let resp = ui.add(egui::Slider::new(&mut bp.pre_drive, 0.0..=5.0));
                    if resp.changed() { body_changed = true; }
                    if slider_double_clicked(ui, &resp) { bp.pre_drive = base_bp.pre_drive; body_changed = true; }
                    ui.end_row();

                    ui.label("Makeup Gain:");
                    let resp = ui.add(
                        egui::Slider::new(&mut bp.post_gain_db, -18.0..=12.0)
                            .suffix(" dB"),
                    );
                    if resp.changed() { body_changed = true; }
                    if slider_double_clicked(ui, &resp) {
                        bp.post_gain_db = base_bp.post_gain_db;
                        app.synth_lab.master_gain_db = base_bp.post_gain_db;
                        body_changed = true;
                    }
                    ui.end_row();
                });

            ui.add_space(2.0);
            ui.label(egui::RichText::new("Parametric 4-Band EQ:").strong());

            let band_labels = [
                "B1: Helmholtz (~98Hz)",
                "B2: Wood Dipole (~205Hz)",
                "B3: Pickup Peak (~2.8kHz)",
                "B4: Cabinet Cone (~5kHz)",
            ];

            for (idx, b) in bp.bands.iter_mut().enumerate() {
                let def_b = base_bp.bands[idx];
                ui.horizontal(|ui| {
                    if ui.checkbox(&mut b.enabled, "").changed() {
                        body_changed = true;
                    }
                    ui.label(egui::RichText::new(band_labels[idx]).size(11.0));
                });
                if b.enabled {
                    ui.horizontal(|ui| {
                        ui.label("F:");
                        let rf = ui.add(
                            egui::DragValue::new(&mut b.freq_hz)
                                .speed(2.0)
                                .range(20.0..=18_000.0)
                                .suffix("Hz"),
                        );
                        if slider_double_clicked(ui, &rf) {
                            b.freq_hz = def_b.freq_hz;
                            body_changed = true;
                        } else if rf.changed() {
                            body_changed = true;
                        }
                        ui.label("Q:");
                        let rq = ui.add(egui::DragValue::new(&mut b.q).speed(0.05).range(0.1..=15.0));
                        if slider_double_clicked(ui, &rq) {
                            b.q = def_b.q;
                            body_changed = true;
                        } else if rq.changed() {
                            body_changed = true;
                        }
                        ui.label("G:");
                        let rg = ui.add(
                            egui::DragValue::new(&mut b.gain_db)
                                .speed(0.2)
                                .range(-24.0..=24.0)
                                .suffix("dB"),
                        );
                        if slider_double_clicked(ui, &rg) {
                            b.gain_db = def_b.gain_db;
                            body_changed = true;
                        } else if rg.changed() {
                            body_changed = true;
                        }
                    });
                }
            }
        });
    });

    if str_changed {
        app.synth_lab.preset.string_params = p;
        app.set_part_synth_preset(app.synth_lab.target_part_idx, app.synth_lab.preset.clone());
        commands.push(SynthCommand::UpdateStringParams(p));
        commands.push(SynthCommand::UpdatePartStringParams {
            part_idx: app.synth_lab.target_part_idx as u8,
            params: p,
        });
    }

    if body_changed {
        app.synth_lab.preset.body_params = bp;
        app.set_part_synth_preset(app.synth_lab.target_part_idx, app.synth_lab.preset.clone());
        commands.push(SynthCommand::UpdateBodyParams(bp));
        commands.push(SynthCommand::UpdatePartBodyParams {
            part_idx: app.synth_lab.target_part_idx as u8,
            params: bp,
        });
    }
}

/// A single entry in the Drum Tone Editor's navigable instrument/group palette.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrumPaletteEntry {
    pub role: DrumRole,
    /// Distinct GM MIDI notes belonging to this role that are mapped on the current percussion part.
    pub mapped_notes: Vec<u8>,
    /// Human-readable tab line/symbol bindings for this role (e.g., `"L1 CC (x)"`).
    pub tab_bindings: Vec<String>,
}

impl DrumPaletteEntry {
    /// Returns the preferred GM note to audition when stepping onto this role.
    pub fn primary_note(&self) -> u8 {
        self.mapped_notes
            .first()
            .copied()
            .unwrap_or_else(|| self.role.default_note())
    }
}

/// Discovers the set of editable drum/percussion roles from the active percussion part's tab kit
/// mapping (`comp.sound` + all `comp.ext.symbol_sounds`).
///
/// When `show_all_gm` is `false` (default) and the part has mapped kit lines, returns ONLY the
/// roles present in the kit's palette (e.g., hiding Agogo/Cuica/Whistle on a rock kit).
/// When `show_all_gm` is `true` (or no kit lines are mapped), returns all 28 GM roles in canonical
/// step-through order while still annotating mapped roles with their tab line/symbol bindings.
///
/// Returns `(visible_entries, total_mapped_roles_in_kit)`.
pub fn collect_part_drum_palette(
    part: Option<&crate::mnx::Part>,
    show_all_gm: bool,
) -> (Vec<DrumPaletteEntry>, usize) {
    let mut role_notes: std::collections::HashMap<DrumRole, Vec<u8>> =
        std::collections::HashMap::new();
    let mut role_bindings: std::collections::HashMap<DrumRole, Vec<String>> =
        std::collections::HashMap::new();

    if let Some(p) = part {
        if p.is_percussion() {
            for (line_num, _id, comp) in p.ordered_kit_lines() {
                let short = comp
                    .ext
                    .short_name
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .or(comp.name.as_deref())
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| format!("L{}", line_num));

                let mut register_note = |note: u8, sym: &str| {
                    let role = DrumRole::from_gm_note(note);
                    let notes = role_notes.entry(role).or_default();
                    if !notes.contains(&note) {
                        notes.push(note);
                    }
                    let binding = format!("L{} {} ({}→{})", line_num, short, sym, note);
                    let binds = role_bindings.entry(role).or_default();
                    if !binds.contains(&binding) {
                        binds.push(binding);
                    }
                };

                let def_note = comp.sound.unwrap_or(38);
                register_note(def_note, comp.effective_default_symbol());
                for (sym, note) in &comp.ext.symbol_sounds {
                    register_note(*note, sym);
                }
            }
        }
    }

    // Sort mapped notes within each role by GM note number for deterministic display
    for notes in role_notes.values_mut() {
        notes.sort_unstable();
    }

    let mapped_role_count = role_notes.len();
    let include_unmapped = show_all_gm || mapped_role_count == 0;

    let mut entries = Vec::new();
    for &role in DrumRole::all() {
        let mapped_notes = role_notes.remove(&role).unwrap_or_default();
        let tab_bindings = role_bindings.remove(&role).unwrap_or_default();
        if include_unmapped || !mapped_notes.is_empty() {
            entries.push(DrumPaletteEntry {
                role,
                mapped_notes,
                tab_bindings,
            });
        }
    }

    (entries, mapped_role_count)
}

/// Returns `true` if a drum role is completely muted (`<= -47.9 dB` across all its output channels).
fn drum_role_is_muted(dp: &DrumKitParams, role: DrumRole) -> bool {
    match dp.params_for_role(role) {
        DrumVoiceParams::Kick(k) => k.volume_db <= -47.9,
        DrumVoiceParams::Snare(s) => {
            if role == DrumRole::Snare {
                s.volume_db <= -47.9 && s.rim_volume_db <= -47.9
            } else {
                s.volume_db <= -47.9
            }
        }
        DrumVoiceParams::HandClap(c) => c.volume_db <= -47.9,
        DrumVoiceParams::Toms(t) => t.volume_db <= -47.9,
        DrumVoiceParams::HiHats(h) => {
            h.closed_volume_db <= -47.9
                && h.pedal_volume_db <= -47.9
                && h.open_volume_db <= -47.9
        }
        DrumVoiceParams::SingleCymbal(c) => c.volume_db <= -47.9,
        DrumVoiceParams::RideCymbal(r) => r.bow_volume_db <= -47.9 && r.bell_volume_db <= -47.9,
        DrumVoiceParams::PercAux(a) => a.volume_db <= -47.9,
        DrumVoiceParams::ShakerEffect(s) => {
            if role == DrumRole::Guiro {
                s.volume_db <= -47.9 && s.aux_volume_db <= -47.9
            } else {
                s.volume_db <= -47.9
            }
        }
    }
}

/// Compact helper for adding a `-48.0..=+18.0 dB` absolute volume slider row to an `egui::Grid`.
fn add_drum_volume_slider_row(
    ui: &mut egui::Ui,
    label: &str,
    tooltip: &str,
    value_db: &mut f32,
    default_db: f32,
    changed: &mut bool,
) {
    ui.label(egui::RichText::new(label).strong())
        .on_hover_text(tooltip);
    let r = ui.add(
        egui::Slider::new(value_db, -48.0..=18.0)
            .suffix(" dB")
            .fixed_decimals(1)
            .clamping(egui::SliderClamping::Always),
    );
    if r.changed() {
        *changed = true;
    }
    if slider_double_clicked(ui, &r) {
        *value_db = default_db;
        *changed = true;
    }
    ui.end_row();
}

/// Compact helper for adding the logarithmic `Hit Variation` slider row to an `egui::Grid`.
fn add_hit_variation_slider_row(
    ui: &mut egui::Ui,
    value: &mut f32,
    default_val: f32,
    tooltip: &str,
    changed: &mut bool,
) {
    ui.label("Hit Variation (Vel & Strike):").on_hover_text(tooltip);
    let r = ui.add(
        egui::Slider::new(value, 0.0..=1.0)
            .logarithmic(true)
            .smallest_positive(0.005),
    );
    if r.changed() {
        *changed = true;
    }
    if slider_double_clicked(ui, &r) {
        *value = default_val;
        *changed = true;
    }
    ui.end_row();
}

/// Kit-scoped Master-Detail Drum & Percussion Tone Editor (28 logical roles covering all 47 GM notes).
fn render_drum_kit_tab(ui: &mut egui::Ui, app: &mut MnxEditorApp, commands: &mut Vec<SynthCommand>) {
    let mut dp = app.synth_lab.preset.drum_params;
    let target_idx = app.synth_lab.target_part_idx;

    let target_part = app
        .parsed_mnx
        .as_ref()
        .and_then(|d| d.parts.get(target_idx));
    let (palette, mapped_role_count) =
        collect_part_drum_palette(target_part, app.synth_lab.drum_show_all_gm);

    if palette.is_empty() {
        ui.label("No drum voices available.");
        return;
    }

    // Keep active_drum_role clamped to the currently visible palette
    let mut active_idx = palette
        .iter()
        .position(|e| e.role == app.synth_lab.active_drum_role)
        .unwrap_or(0);
    if palette[active_idx].role != app.synth_lab.active_drum_role {
        app.synth_lab.active_drum_role = palette[active_idx].role;
        app.synth_lab.active_drum_note = palette[active_idx].primary_note();
    }

    let select_role = |app: &mut MnxEditorApp,
                       entry: &DrumPaletteEntry,
                       cmds: &mut Vec<SynthCommand>,
                       _force_audition: bool| {
        app.synth_lab.active_drum_role = entry.role;
        let note = entry.primary_note();
        app.synth_lab.active_drum_note = note;
        cmds.push(SynthCommand::TriggerDrum {
            gm_drum_note: note,
            velocity: app.synth_lab.velocity,
        });
    };

    // Two-Pane Master-Detail Layout: Left Kit Navigator Rail | Right Active Voice Inspector
    ui.horizontal_top(|ui| {
        // -----------------------------------------------------------------
        // LEFT RAIL: Kit-Scoped Instrument Navigator & Step-Through Controls
        // -----------------------------------------------------------------
        ui.vertical(|ui| {
            ui.set_min_width(218.0);
            ui.set_max_width(228.0);

            // Scope toggle pills: Kit Palette vs All GM (28)
            ui.horizontal(|ui| {
                if mapped_role_count > 0 {
                    let kit_label = format!("Kit Palette ({})", mapped_role_count);
                    if ui
                        .selectable_label(!app.synth_lab.drum_show_all_gm, kit_label)
                        .on_hover_text("Show only drum & percussion instruments mapped in this tab's kit")
                        .clicked()
                    {
                        app.synth_lab.drum_show_all_gm = false;
                    }
                    if ui
                        .selectable_label(app.synth_lab.drum_show_all_gm, "All GM (28)")
                        .on_hover_text("Show all 28 GM drum & percussion groups (notes 35–81)")
                        .clicked()
                    {
                        app.synth_lab.drum_show_all_gm = true;
                    }
                } else {
                    ui.label(egui::RichText::new("All GM Percussion (28)").strong());
                }
            });

            ui.add_space(3.0);

            // Step-through navigation bar: < Prev | idx / total | Next >
            ui.horizontal(|ui| {
                if ui
                    .button("< Prev")
                    .on_hover_text("Step to previous instrument in palette")
                    .clicked()
                {
                    let next_idx = if active_idx == 0 {
                        palette.len() - 1
                    } else {
                        active_idx - 1
                    };
                    active_idx = next_idx;
                    select_role(app, &palette[next_idx], commands, false);
                }

                ui.label(
                    egui::RichText::new(format!("{} / {}", active_idx + 1, palette.len()))
                        .monospace()
                        .strong(),
                );

                if ui
                    .button("Next >")
                    .on_hover_text("Step to next instrument in palette")
                    .clicked()
                {
                    let next_idx = (active_idx + 1) % palette.len();
                    active_idx = next_idx;
                    select_role(app, &palette[next_idx], commands, false);
                }
            });

            ui.separator();

            // Column Header Bar
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Voice").size(10.5).weak());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(egui::RichText::new("MIDI note:").size(10.5).strong().weak());
                });
            });

            // Scrollable Family-Grouped Instrument List
            egui::ScrollArea::vertical()
                .id_salt("drum_kit_palette_rail_scroll")
                .max_height(430.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for &family in DrumFamily::all() {
                        let family_items: Vec<(usize, &DrumPaletteEntry)> = palette
                            .iter()
                            .enumerate()
                            .filter(|(_, e)| e.role.family() == family)
                            .collect();
                        if family_items.is_empty() {
                            continue;
                        }

                        ui.add_space(3.0);
                        let synth_theme = crate::gui::theme::UiThemeTokens::from_ui(ui);
                        let fam_color = if synth_theme.dark_mode {
                            Color32::from_rgb(135, 165, 200)
                        } else {
                            synth_theme.accent_royal.to_color32()
                        };
                        ui.label(
                            egui::RichText::new(family.label())
                                .size(10.5)
                                .strong()
                                .color(fam_color),
                        );

                        for (idx, entry) in family_items {
                            let selected = idx == active_idx;
                            let is_muted = drum_role_is_muted(&dp, entry.role);
                            let is_custom = dp.is_role_customized(entry.role);
                            let in_kit = !entry.mapped_notes.is_empty();

                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;

                                // Inline quick audition play button
                                if ui
                                    .small_button("▶")
                                    .on_hover_text(format!(
                                        "Audition {} (GM {})",
                                        entry.role.display_name(),
                                        entry.primary_note()
                                    ))
                                    .clicked()
                                {
                                    commands.push(SynthCommand::TriggerDrum {
                                        gm_drum_note: entry.primary_note(),
                                        velocity: app.synth_lab.velocity,
                                    });
                                }

                                // Compact note numbers badge
                                let notes_to_show = if !entry.mapped_notes.is_empty()
                                    && !app.synth_lab.drum_show_all_gm
                                {
                                    entry.mapped_notes.as_slice()
                                } else {
                                    entry.role.gm_notes()
                                };
                                let notes_badge = if notes_to_show.len() <= 3 {
                                    notes_to_show
                                        .iter()
                                        .map(|n| n.to_string())
                                        .collect::<Vec<_>>()
                                        .join(",")
                                } else {
                                    format!(
                                        "{}..{}",
                                        notes_to_show[0],
                                        notes_to_show[notes_to_show.len() - 1]
                                    )
                                };

                                let prefix = if is_muted {
                                    "[M] "
                                } else if is_custom {
                                    "• "
                                } else {
                                    ""
                                };
                                let row_text = format!("{}{}", prefix, entry.role.short_name());
                                let mut rich = egui::RichText::new(row_text);
                                if is_muted {
                                    let synth_theme = crate::gui::theme::UiThemeTokens::from_ui(ui);
                                    rich = rich.color(synth_theme.status_error.to_color32());
                                } else if app.synth_lab.drum_show_all_gm && !in_kit && mapped_role_count > 0 {
                                    rich = rich.weak();
                                }

                                let mut row_clicked = ui.selectable_label(selected, rich).clicked();
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let badge_rich = egui::RichText::new(notes_badge)
                                            .monospace()
                                            .size(10.5)
                                            .weak();
                                        if ui.selectable_label(selected, badge_rich).clicked() {
                                            row_clicked = true;
                                        }
                                    },
                                );

                                if row_clicked {
                                    active_idx = idx;
                                    select_role(app, entry, commands, false);
                                }
                            });
                        }
                    }
                });
        });

        ui.separator();

        // -----------------------------------------------------------------
        // RIGHT PANE: Active Voice Inspector, Audition Strip & Sliders
        // -----------------------------------------------------------------
        let active_entry = palette[active_idx].clone();
        let active_role = active_entry.role;
        // Ensure active_drum_note belongs to active_role
        if !active_role.gm_notes().contains(&app.synth_lab.active_drum_note) {
            app.synth_lab.active_drum_note = active_entry.primary_note();
        }
        let active_note = app.synth_lab.active_drum_note;

        ui.vertical(|ui| {
            // Voice Title Header + Per-Voice Reset
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(active_role.display_name())
                        .size(15.0)
                        .strong(),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .small_button("Reset Voice")
                        .on_hover_text("Reset only this instrument/group back to its factory acoustic default")
                        .clicked()
                    {
                        dp.reset_role(active_role);
                        app.synth_lab.preset.drum_params = dp;
                        app.set_part_synth_preset(target_idx, app.synth_lab.preset.clone());
                        let updated = dp.params_for_role(active_role);
                        commands.push(SynthCommand::UpdateDrumParams {
                            drum_role: active_role,
                            params: updated,
                        });
                        commands.push(SynthCommand::UpdatePartDrumParams {
                            part_idx: target_idx as u8,
                            drum_role: active_role,
                            params: updated,
                        });
                        app.synth_lab.status_msg =
                            Some(format!("Reset {} to default", active_role.display_name()));
                    }
                });
            });

            if active_entry.tab_bindings.is_empty() && mapped_role_count > 0 {
                ui.label(
                    egui::RichText::new("Not mapped on current tab kit (All GM mode)")
                        .size(11.0)
                        .italics()
                        .weak(),
                );
            }

            ui.add_space(4.0);

            // Dedicated Trigger & Group Note Quick-Audition Strip
            ui.group(|ui| {
                ui.horizontal_wrapped(|ui| {
                    let trigger_label = format!(
                        "▶ Trigger {} ({})",
                        crate::presets::gm_percussion_name(active_note),
                        active_note
                    );
                    if ui.button(egui::RichText::new(trigger_label).strong()).clicked() {
                        commands.push(SynthCommand::TriggerDrum {
                            gm_drum_note: active_note,
                            velocity: app.synth_lab.velocity,
                        });
                    }

                    // Show individual note audition buttons for grouped roles (>1 note)
                    let group_notes: Vec<u8> =
                        if !app.synth_lab.drum_show_all_gm && !active_entry.mapped_notes.is_empty() {
                            active_entry.mapped_notes.clone()
                        } else {
                            active_role.gm_notes().to_vec()
                        };

                    if group_notes.len() > 1 {
                        ui.separator();
                        for note in group_notes {
                            let label =
                                format!("{}: {}", note, crate::presets::gm_percussion_name(note));
                            let is_cur = note == app.synth_lab.active_drum_note;
                            if ui.selectable_label(is_cur, label).clicked() {
                                app.synth_lab.active_drum_note = note;
                                commands.push(SynthCommand::TriggerDrum {
                                    gm_drum_note: note,
                                    velocity: app.synth_lab.velocity,
                                });
                            }
                        }
                    }
                });
            });

            ui.add_space(4.0);

            // Scrollable Parameter Controls for the Active Drum Role
            let mut changed_payload: Option<DrumVoiceParams> = None;
            let audition_vel = app.synth_lab.velocity;
            let show_all_gm = app.synth_lab.drum_show_all_gm;
            let baseline_dp = active_preset_baseline(app, true).drum_params;

            egui::ScrollArea::vertical()
                .id_salt("drum_voice_inspector_scroll")
                .max_height(370.0)
                .auto_shrink([false, false])
                .show(ui, |ui| match (dp.params_for_role(active_role), baseline_dp.params_for_role(active_role)) {
                    (DrumVoiceParams::Kick(mut k), DrumVoiceParams::Kick(def_k)) => {
                        if render_kick_params_grid(ui, active_role, &mut k, def_k) {
                            changed_payload = Some(DrumVoiceParams::Kick(k));
                        }
                    }
                    (DrumVoiceParams::Snare(mut s), DrumVoiceParams::Snare(def_s)) => {
                        let include_side_stick = active_role == DrumRole::Snare;
                        if render_snare_params_grid(ui, active_role, include_side_stick, &mut s, def_s) {
                            changed_payload = Some(DrumVoiceParams::Snare(s));
                        }
                    }
                    (DrumVoiceParams::HandClap(mut c), DrumVoiceParams::HandClap(def_c)) => {
                        if render_hand_clap_params_grid(ui, &mut c, def_c) {
                            changed_payload = Some(DrumVoiceParams::HandClap(c));
                        }
                    }
                    (DrumVoiceParams::Toms(mut t), DrumVoiceParams::Toms(def_t)) => {
                        let available_notes: Vec<u8> = if !show_all_gm
                            && !active_entry.mapped_notes.is_empty()
                        {
                            active_entry.mapped_notes.clone()
                        } else {
                            active_role.gm_notes().to_vec()
                        };
                        if render_membrane_group_params_grid(
                            ui,
                            active_role,
                            &available_notes,
                            &mut t,
                            def_t,
                            audition_vel,
                            commands,
                        ) {
                            changed_payload = Some(DrumVoiceParams::Toms(t));
                        }
                    }
                    (DrumVoiceParams::HiHats(mut h), DrumVoiceParams::HiHats(def_h)) => {
                        if render_hihat_params_grid(ui, &mut h, def_h) {
                            changed_payload = Some(DrumVoiceParams::HiHats(h));
                        }
                    }
                    (DrumVoiceParams::SingleCymbal(mut c), DrumVoiceParams::SingleCymbal(def_c)) => {
                        if render_single_cymbal_params_grid(ui, active_role, &mut c, def_c) {
                            changed_payload = Some(DrumVoiceParams::SingleCymbal(c));
                        }
                    }
                    (DrumVoiceParams::RideCymbal(mut r), DrumVoiceParams::RideCymbal(def_r)) => {
                        if render_ride_and_bell_params_grid(ui, &mut r, def_r) {
                            changed_payload = Some(DrumVoiceParams::RideCymbal(r));
                        }
                    }
                    (DrumVoiceParams::PercAux(mut a), DrumVoiceParams::PercAux(def_a)) => {
                        if render_perc_aux_params_grid(ui, active_role, &mut a, def_a) {
                            changed_payload = Some(DrumVoiceParams::PercAux(a));
                        }
                    }
                    (DrumVoiceParams::ShakerEffect(mut s), DrumVoiceParams::ShakerEffect(def_s)) => {
                        if render_shaker_effect_params_grid(ui, active_role, &mut s, def_s) {
                            changed_payload = Some(DrumVoiceParams::ShakerEffect(s));
                        }
                    }
                    _ => {}
                });

            if let Some(payload) = changed_payload {
                dp.set_params_for_role(active_role, payload);
                app.synth_lab.preset.drum_params = dp;
                app.set_part_synth_preset(target_idx, app.synth_lab.preset.clone());
                commands.push(SynthCommand::UpdateDrumParams {
                    drum_role: active_role,
                    params: payload,
                });
                commands.push(SynthCommand::UpdatePartDrumParams {
                    part_idx: target_idx as u8,
                    drum_role: active_role,
                    params: payload,
                });
            }
        });
    });
}

fn render_kick_params_grid(ui: &mut egui::Ui, role: DrumRole, k: &mut KickParams, def: KickParams) -> bool {
    let mut changed = false;

    ui.group(|ui| {
        egui::Grid::new(("kick_params_grid", role))
            .num_columns(2)
            .spacing([12.0, 4.0])
            .show(ui, |ui| {
                add_drum_volume_slider_row(
                    ui,
                    &format!("{} Volume:", role.short_name()),
                    "Absolute output level (-48 dB = Mute, double-click resets to default).",
                    &mut k.volume_db,
                    def.volume_db,
                    &mut changed,
                );

                ui.label("Pitch Envelope Start:");
                let r1 = ui.add(
                    egui::Slider::new(&mut k.pitch_start_hz, 40.0..=500.0)
                        .suffix(" Hz")
                        .clamping(egui::SliderClamping::Never),
                );
                if r1.changed() { changed = true; }
                if slider_double_clicked(ui, &r1) { k.pitch_start_hz = def.pitch_start_hz; changed = true; }
                ui.end_row();

                ui.label("Resting Sub-Bass Pitch:");
                let r2 = ui.add(
                    egui::Slider::new(&mut k.pitch_end_hz, 18.0..=140.0)
                        .suffix(" Hz")
                        .clamping(egui::SliderClamping::Never),
                );
                if r2.changed() { changed = true; }
                if slider_double_clicked(ui, &r2) { k.pitch_end_hz = def.pitch_end_hz; changed = true; }
                ui.end_row();

                ui.label("Pitch Drop Time:");
                let r3 = ui.add(
                    egui::Slider::new(&mut k.pitch_decay_ms, 3.0..=250.0)
                        .suffix(" ms")
                        .clamping(egui::SliderClamping::Never),
                );
                if r3.changed() { changed = true; }
                if slider_double_clicked(ui, &r3) { k.pitch_decay_ms = def.pitch_decay_ms; changed = true; }
                ui.end_row();

                ui.label("Shell Body Decay:");
                let r4 = ui.add(
                    egui::Slider::new(&mut k.body_decay_ms, 20.0..=2000.0)
                        .suffix(" ms")
                        .clamping(egui::SliderClamping::Never),
                );
                if r4.changed() { changed = true; }
                if slider_double_clicked(ui, &r4) { k.body_decay_ms = def.body_decay_ms; changed = true; }
                ui.end_row();

                ui.label("Click Beater Level:");
                let r5 = ui.add(
                    egui::Slider::new(&mut k.click_level, 0.0..=1.5)
                        .clamping(egui::SliderClamping::Never),
                );
                if r5.changed() { changed = true; }
                if slider_double_clicked(ui, &r5) { k.click_level = def.click_level; changed = true; }
                ui.end_row();

                ui.label("Head Tension Mod (Pitch Bend):")
                    .on_hover_text("Non-linear circular membrane tension pitch stretch on hard hits (30–80 ms)");
                let r6 = ui.add(
                    egui::Slider::new(&mut k.head_tension_mod, 0.0..=1.5)
                        .clamping(egui::SliderClamping::Never),
                );
                if r6.changed() { changed = true; }
                if slider_double_clicked(ui, &r6) { k.head_tension_mod = def.head_tension_mod; changed = true; }
                ui.end_row();

                ui.label("Strike Position (Center vs Edge):")
                    .on_hover_text("0.0 = dead-center punch (1.00, 2.29 modes), 1.0 = rim/edge ring (1.59, 2.13, 2.65 modes)");
                let r7 = ui.add(egui::Slider::new(&mut k.strike_position, 0.0..=1.0));
                if r7.changed() { changed = true; }
                if slider_double_clicked(ui, &r7) { k.strike_position = def.strike_position; changed = true; }
                ui.end_row();

                ui.label("Overtones Ring (Bessel Decay):")
                    .on_hover_text("Controls how long upper Bessel membrane modes ring relative to the (0,1) fundamental");
                let r8 = ui.add(
                    egui::Slider::new(&mut k.overtones_ring, 0.0..=1.5)
                        .clamping(egui::SliderClamping::Never),
                );
                if r8.changed() { changed = true; }
                if slider_double_clicked(ui, &r8) { k.overtones_ring = def.overtones_ring; changed = true; }
                ui.end_row();

                ui.label("Shell Wood Cavity:")
                    .on_hover_text("Cylindrical wooden drum shell air-cavity mode & < 1.5 ms 2-tap micro-reflection body");
                let r9 = ui.add(
                    egui::Slider::new(&mut k.shell_wood_cavity, 0.0..=1.5)
                        .clamping(egui::SliderClamping::Never),
                );
                if r9.changed() { changed = true; }
                if slider_double_clicked(ui, &r9) { k.shell_wood_cavity = def.shell_wood_cavity; changed = true; }
                ui.end_row();

                add_hit_variation_slider_row(
                    ui,
                    &mut k.hit_variation,
                    def.hit_variation,
                    "Logarithmic humanization of hit velocity & strike position (0.0 = exact/identical, 1.0 = heavy variation)",
                    &mut changed,
                );
            });
    });
    changed
}

fn render_snare_params_grid(
    ui: &mut egui::Ui,
    role: DrumRole,
    include_side_stick: bool,
    s: &mut SnareParams,
    def: SnareParams,
) -> bool {
    let mut changed = false;

    ui.group(|ui| {
        egui::Grid::new(("snare_params_grid", role))
            .num_columns(2)
            .spacing([12.0, 4.0])
            .show(ui, |ui| {
                add_drum_volume_slider_row(
                    ui,
                    if include_side_stick {
                        "Snare Volume (38):"
                    } else {
                        "Electric Snare Volume (40):"
                    },
                    "Absolute output level (-48 dB = Mute, double-click resets to default).",
                    &mut s.volume_db,
                    def.volume_db,
                    &mut changed,
                );

                if include_side_stick {
                    add_drum_volume_slider_row(
                        ui,
                        "Side Stick Volume (37):",
                        "Absolute output level for Side Stick / Cross-Stick (GM 37), sharing this snare's shell size & wood cavity.",
                        &mut s.rim_volume_db,
                        def.rim_volume_db,
                        &mut changed,
                    );
                }

                ui.label("Mode 1 Tone Freq:");
                let r1 = ui.add(
                    egui::Slider::new(&mut s.tone_freq_hz, 60.0..=700.0)
                        .suffix(" Hz")
                        .clamping(egui::SliderClamping::Never),
                );
                if r1.changed() { changed = true; }
                if slider_double_clicked(ui, &r1) { s.tone_freq_hz = def.tone_freq_hz; changed = true; }
                ui.end_row();

                ui.label("Mode 2 Resonance:");
                let r2 = ui.add(
                    egui::Slider::new(&mut s.mode2_freq_hz, 100.0..=1400.0)
                        .suffix(" Hz")
                        .clamping(egui::SliderClamping::Never),
                );
                if r2.changed() { changed = true; }
                if slider_double_clicked(ui, &r2) { s.mode2_freq_hz = def.mode2_freq_hz; changed = true; }
                ui.end_row();

                ui.label("Shell Tone Decay:");
                let r3 = ui.add(
                    egui::Slider::new(&mut s.tone_decay_ms, 10.0..=800.0)
                        .suffix(" ms")
                        .clamping(egui::SliderClamping::Never),
                );
                if r3.changed() { changed = true; }
                if slider_double_clicked(ui, &r3) { s.tone_decay_ms = def.tone_decay_ms; changed = true; }
                ui.end_row();

                ui.label("Wire Noise Cutoff:");
                let r4 = ui.add(
                    egui::Slider::new(&mut s.wire_cutoff_hz, 500.0..=11000.0)
                        .suffix(" Hz")
                        .clamping(egui::SliderClamping::Never),
                );
                if r4.changed() { changed = true; }
                if slider_double_clicked(ui, &r4) { s.wire_cutoff_hz = def.wire_cutoff_hz; changed = true; }
                ui.end_row();

                ui.label("Wire Noise Decay:");
                let r5 = ui.add(
                    egui::Slider::new(&mut s.noise_decay_ms, 15.0..=1200.0)
                        .suffix(" ms")
                        .clamping(egui::SliderClamping::Never),
                );
                if r5.changed() { changed = true; }
                if slider_double_clicked(ui, &r5) { s.noise_decay_ms = def.noise_decay_ms; changed = true; }
                ui.end_row();

                ui.label("Noise / Tone Mix:");
                let r6 = ui.add(egui::Slider::new(&mut s.noise_mix, 0.0..=1.0));
                if r6.changed() { changed = true; }
                if slider_double_clicked(ui, &r6) { s.noise_mix = def.noise_mix; changed = true; }
                ui.end_row();

                ui.label("Head Tension Mod (Pitch Bend):")
                    .on_hover_text("Non-linear circular membrane tension pitch stretch on hard snare hits");
                let r8 = ui.add(
                    egui::Slider::new(&mut s.head_tension_mod, 0.0..=1.5)
                        .clamping(egui::SliderClamping::Never),
                );
                if r8.changed() { changed = true; }
                if slider_double_clicked(ui, &r8) { s.head_tension_mod = def.head_tension_mod; changed = true; }
                ui.end_row();

                ui.label("Strike Position (Center vs Edge):")
                    .on_hover_text("0.0 = dead-center punch (1.00, 2.29 modes), 1.0 = rim/edge overtone ring (1.59, 2.13, 2.65)");
                let r9 = ui.add(egui::Slider::new(&mut s.strike_position, 0.0..=1.0));
                if r9.changed() { changed = true; }
                if slider_double_clicked(ui, &r9) { s.strike_position = def.strike_position; changed = true; }
                ui.end_row();

                ui.label("Overtones Ring (Bessel Decay):")
                    .on_hover_text("Higher Bessel drumhead overtone ring duration relative to the fundamental");
                let r10 = ui.add(
                    egui::Slider::new(&mut s.overtones_ring, 0.0..=1.5)
                        .clamping(egui::SliderClamping::Never),
                );
                if r10.changed() { changed = true; }
                if slider_double_clicked(ui, &r10) { s.overtones_ring = def.overtones_ring; changed = true; }
                ui.end_row();

                ui.label("Shell Wood Cavity:")
                    .on_hover_text("Wooden snare shell air-cavity mode & < 1.5 ms 2-tap micro-reflection body (also shapes Side Stick)");
                let r11 = ui.add(
                    egui::Slider::new(&mut s.shell_wood_cavity, 0.0..=1.5)
                        .clamping(egui::SliderClamping::Never),
                );
                if r11.changed() { changed = true; }
                if slider_double_clicked(ui, &r11) { s.shell_wood_cavity = def.shell_wood_cavity; changed = true; }
                ui.end_row();

                ui.label("Snare Wire Tension / Buzz:")
                    .on_hover_text("Non-linear membrane-coupled snare strainer threshold (0.0 = loose buzz, 1.0 = tight snap)");
                let r12 = ui.add(egui::Slider::new(&mut s.wire_tension, 0.0..=1.0));
                if r12.changed() { changed = true; }
                if slider_double_clicked(ui, &r12) { s.wire_tension = def.wire_tension; changed = true; }
                ui.end_row();

                add_hit_variation_slider_row(
                    ui,
                    &mut s.hit_variation,
                    def.hit_variation,
                    "Logarithmic humanization of hit velocity & strike position (0.0 = exact/identical, 1.0 = heavy variation)",
                    &mut changed,
                );
            });
    });
    changed
}

fn render_hand_clap_params_grid(ui: &mut egui::Ui, c: &mut HandClapParams, def: HandClapParams) -> bool {
    let mut changed = false;

    ui.group(|ui| {
        egui::Grid::new("hand_clap_params_grid")
            .num_columns(2)
            .spacing([12.0, 4.0])
            .show(ui, |ui| {
                add_drum_volume_slider_row(
                    ui,
                    "Hand Clap Volume (39):",
                    "Absolute output level for Hand Clap (GM 39). -48 dB = Mute, double-click resets to default.",
                    &mut c.volume_db,
                    def.volume_db,
                    &mut changed,
                );

                ui.label("Multi-Clap Burst Spacing:")
                    .on_hover_text("Timing stagger between layered hand-clap transients");
                let r1 = ui.add(
                    egui::Slider::new(&mut c.clap_spacing_ms, 2.0..=80.0)
                        .suffix(" ms")
                        .clamping(egui::SliderClamping::Never),
                );
                if r1.changed() { changed = true; }
                if slider_double_clicked(ui, &r1) { c.clap_spacing_ms = def.clap_spacing_ms; changed = true; }
                ui.end_row();

                ui.label("Formant Bandpass Freq:")
                    .on_hover_text("Center frequency of cupped-hand acoustic resonance");
                let r2 = ui.add(
                    egui::Slider::new(&mut c.bandpass_hz, 250.0..=7500.0)
                        .suffix(" Hz")
                        .clamping(egui::SliderClamping::Never),
                );
                if r2.changed() { changed = true; }
                if slider_double_clicked(ui, &r2) { c.bandpass_hz = def.bandpass_hz; changed = true; }
                ui.end_row();

                ui.label("Formant Resonance Q:");
                let r3 = ui.add(
                    egui::Slider::new(&mut c.bandpass_q, 0.3..=12.0)
                        .clamping(egui::SliderClamping::Never),
                );
                if r3.changed() { changed = true; }
                if slider_double_clicked(ui, &r3) { c.bandpass_q = def.bandpass_q; changed = true; }
                ui.end_row();

                ui.label("Clap Tail Decay:");
                let r4 = ui.add(
                    egui::Slider::new(&mut c.tail_decay_ms, 15.0..=1500.0)
                        .suffix(" ms")
                        .clamping(egui::SliderClamping::Never),
                );
                if r4.changed() { changed = true; }
                if slider_double_clicked(ui, &r4) { c.tail_decay_ms = def.tail_decay_ms; changed = true; }
                ui.end_row();

                ui.label("Room Reflection Mix:");
                let r5 = ui.add(
                    egui::Slider::new(&mut c.room_mix, 0.0..=1.5)
                        .clamping(egui::SliderClamping::Never),
                );
                if r5.changed() { changed = true; }
                if slider_double_clicked(ui, &r5) { c.room_mix = def.room_mix; changed = true; }
                ui.end_row();

                add_hit_variation_slider_row(
                    ui,
                    &mut c.hit_variation,
                    def.hit_variation,
                    "Logarithmic humanization of clap velocity (0.0 = identical, 1.0 = heavy variation)",
                    &mut changed,
                );
            });
    });
    changed
}

fn render_membrane_group_params_grid(
    ui: &mut egui::Ui,
    role: DrumRole,
    available_notes: &[u8],
    t: &mut TomParams,
    def: TomParams,
    audition_vel: f32,
    commands: &mut Vec<SynthCommand>,
) -> bool {
    let mut changed = false;
    let attack_label = match role {
        DrumRole::Bongos | DrumRole::Congas => "Hand Slap Attack:",
        _ => "Stick Attack Level:",
    };
    let shell_label = match role {
        DrumRole::Timbales => "Shallow Shell Cavity:",
        _ => "Shell Wood Cavity:",
    };

    ui.group(|ui| {
        egui::Grid::new(("membrane_group_params_grid", role))
            .num_columns(2)
            .spacing([12.0, 4.0])
            .show(ui, |ui| {
                add_drum_volume_slider_row(
                    ui,
                    &format!("{} Volume:", role.short_name()),
                    "Absolute output level for this drum group (-48 dB = Mute, double-click resets to default).",
                    &mut t.volume_db,
                    def.volume_db,
                    &mut changed,
                );

                ui.label("Master Pitch Scale:");
                let r1 = ui.add(
                    egui::Slider::new(&mut t.pitch_scale, 0.25..=3.5)
                        .clamping(egui::SliderClamping::Never),
                );
                if r1.changed() { changed = true; }
                if slider_double_clicked(ui, &r1) { t.pitch_scale = def.pitch_scale; changed = true; }
                ui.end_row();

                ui.label("Pitch Drop Sweep Ratio:");
                let r2 = ui.add(
                    egui::Slider::new(&mut t.pitch_drop_ratio, 1.0..=4.5)
                        .clamping(egui::SliderClamping::Never),
                );
                if r2.changed() { changed = true; }
                if slider_double_clicked(ui, &r2) { t.pitch_drop_ratio = def.pitch_drop_ratio; changed = true; }
                ui.end_row();

                ui.label("Drumhead Decay Time:");
                let r3 = ui.add(
                    egui::Slider::new(&mut t.decay_ms, 20.0..=2000.0)
                        .suffix(" ms")
                        .clamping(egui::SliderClamping::Never),
                );
                if r3.changed() { changed = true; }
                if slider_double_clicked(ui, &r3) { t.decay_ms = def.decay_ms; changed = true; }
                ui.end_row();

                ui.label(attack_label);
                let r4 = ui.add(
                    egui::Slider::new(&mut t.stick_attack, 0.0..=1.5)
                        .clamping(egui::SliderClamping::Never),
                );
                if r4.changed() { changed = true; }
                if slider_double_clicked(ui, &r4) { t.stick_attack = def.stick_attack; changed = true; }
                ui.end_row();

                ui.label("Head Tension Mod (Pitch Bend):")
                    .on_hover_text("Non-linear circular membrane tension pitch stretch on hard hits (30–80 ms)");
                let r5 = ui.add(
                    egui::Slider::new(&mut t.head_tension_mod, 0.0..=1.5)
                        .clamping(egui::SliderClamping::Never),
                );
                if r5.changed() { changed = true; }
                if slider_double_clicked(ui, &r5) { t.head_tension_mod = def.head_tension_mod; changed = true; }
                ui.end_row();

                ui.label("Strike Position (Center vs Edge):")
                    .on_hover_text("0.0 = dead-center punch (1.00, 2.29 modes), 1.0 = rim/edge overtone ring (1.59, 2.13, 2.65)");
                let r6 = ui.add(egui::Slider::new(&mut t.strike_position, 0.0..=1.0));
                if r6.changed() { changed = true; }
                if slider_double_clicked(ui, &r6) { t.strike_position = def.strike_position; changed = true; }
                ui.end_row();

                ui.label("Overtones Ring (Bessel Decay):")
                    .on_hover_text("Higher Bessel drumhead overtone ring duration relative to the fundamental");
                let r7 = ui.add(
                    egui::Slider::new(&mut t.overtones_ring, 0.0..=1.5)
                        .clamping(egui::SliderClamping::Never),
                );
                if r7.changed() { changed = true; }
                if slider_double_clicked(ui, &r7) { t.overtones_ring = def.overtones_ring; changed = true; }
                ui.end_row();

                ui.label(shell_label)
                    .on_hover_text("Cylindrical drum shell air-cavity mode & < 1.5 ms 2-tap micro-reflection body");
                let r8 = ui.add(
                    egui::Slider::new(&mut t.shell_wood_cavity, 0.0..=1.5)
                        .clamping(egui::SliderClamping::Never),
                );
                if r8.changed() { changed = true; }
                if slider_double_clicked(ui, &r8) { t.shell_wood_cavity = def.shell_wood_cavity; changed = true; }
                ui.end_row();

                add_hit_variation_slider_row(
                    ui,
                    &mut t.hit_variation,
                    def.hit_variation,
                    "Logarithmic humanization of hit velocity & strike position (0.0 = exact/identical, 1.0 = heavy variation)",
                    &mut changed,
                );
            });
    });

    // Individual Per-Drum Tuning section (only showing drums available in the active palette!)
    let tunable_notes: Vec<(u8, usize, f32)> = available_notes
        .iter()
        .filter_map(|&note| {
            let slot = TomParams::tuning_slot_for_note(note)?;
            let base_hz = match note {
                41 => 78.0,
                43 => 95.0,
                45 => 118.0,
                47 => 145.0,
                48 => 172.0,
                50 => 205.0,
                60 => 315.0,
                61 => 220.0,
                62 => 245.0,
                63 => 235.0,
                64 => 165.0,
                65 => 290.0,
                66 => 212.0,
                _ => 120.0,
            };
            Some((note, slot, base_hz))
        })
        .collect();

    if !tunable_notes.is_empty() {
        ui.add_space(4.0);
        ui.group(|ui| {
            ui.label(
                egui::RichText::new("Individual Drum Tuning:")
                    .strong(),
            );
            egui::Grid::new(("membrane_per_drum_tuning_grid", role))
                .num_columns(3)
                .spacing([8.0, 4.0])
                .show(ui, |ui| {
                    for (note, slot, std_hz) in tunable_notes {
                        let eff_hz = std_hz
                            * t.pitch_scale
                            * 2.0_f32.powf(t.tom_tuning_semitones[slot] / 12.0);
                        ui.label(format!(
                            "{}: {} ({:.0} Hz)",
                            note,
                            crate::presets::gm_percussion_name(note),
                            eff_hz
                        ));
                        let r = ui.add(
                            egui::Slider::new(&mut t.tom_tuning_semitones[slot], -24.0..=24.0)
                                .suffix(" st")
                                .fixed_decimals(1)
                                .clamping(egui::SliderClamping::Never),
                        );
                        if r.changed() {
                            changed = true;
                        }
                        if slider_double_clicked(ui, &r) {
                            t.tom_tuning_semitones[slot] = def.tom_tuning_semitones[slot];
                            changed = true;
                        }
                        if ui
                            .small_button("▶")
                            .on_hover_text(format!("Audition GM {}", note))
                            .clicked()
                        {
                            commands.push(SynthCommand::TriggerDrum {
                                gm_drum_note: note,
                                velocity: audition_vel,
                            });
                        }
                        ui.end_row();
                    }
                });
        });
    }

    changed
}

fn add_cymbal_slider_row(
    ui: &mut egui::Ui,
    label: &str,
    hover: &str,
    val: &mut f32,
    def_val: f32,
    range: std::ops::RangeInclusive<f32>,
    suffix: &str,
    changed: &mut bool,
) {
    ui.label(label).on_hover_text(hover);
    let mut slider = egui::Slider::new(val, range).clamping(egui::SliderClamping::Never);
    if !suffix.is_empty() {
        slider = slider.suffix(suffix);
    }
    let resp = ui.add(slider);
    if resp.changed() {
        *changed = true;
    }
    if slider_double_clicked(ui, &resp) {
        *val = def_val;
        *changed = true;
    }
    ui.end_row();
}

fn render_hihat_params_grid(ui: &mut egui::Ui, h: &mut HiHatParams, def: HiHatParams) -> bool {
    let mut changed = false;

    ui.group(|ui| {
        ui.label(egui::RichText::new("Volumes, Decays & Fast-Path Excitation:").strong());
        egui::Grid::new("hihat_params_grid")
            .num_columns(2)
            .spacing([12.0, 4.0])
            .show(ui, |ui| {
                add_drum_volume_slider_row(
                    ui,
                    "Closed Hat Volume (42):",
                    "Absolute output level for Closed Hi-Hat (GM 42). -48 dB = Mute, double-click resets to default.",
                    &mut h.closed_volume_db,
                    def.closed_volume_db,
                    &mut changed,
                );
                add_drum_volume_slider_row(
                    ui,
                    "Pedal Hat Volume (44):",
                    "Absolute output level for Pedal Hi-Hat (GM 44). -48 dB = Mute, double-click resets to default.",
                    &mut h.pedal_volume_db,
                    def.pedal_volume_db,
                    &mut changed,
                );
                add_drum_volume_slider_row(
                    ui,
                    "Open Hat Volume (46):",
                    "Absolute output level for Open Hi-Hat (GM 46). -48 dB = Mute, double-click resets to default.",
                    &mut h.open_volume_db,
                    def.open_volume_db,
                    &mut changed,
                );

                add_cymbal_slider_row(
                    ui,
                    "Closed Hat Decay:",
                    "Closed Hi-Hat (GM 42) comb envelope decay duration",
                    &mut h.closed_decay_ms,
                    def.closed_decay_ms,
                    8.0..=500.0,
                    " ms",
                    &mut changed,
                );
                add_cymbal_slider_row(
                    ui,
                    "Pedal Hat Decay:",
                    "Pedal Hi-Hat (GM 44) foot-chick decay duration",
                    &mut h.pedal_decay_ms,
                    def.pedal_decay_ms,
                    10.0..=600.0,
                    " ms",
                    &mut changed,
                );
                add_cymbal_slider_row(
                    ui,
                    "Open Hat Decay:",
                    "Open Hi-Hat (GM 46) sustain wash decay duration (choked by 42 / 44)",
                    &mut h.open_decay_ms,
                    def.open_decay_ms,
                    50.0..=4500.0,
                    " ms",
                    &mut changed,
                );
                add_cymbal_slider_row(
                    ui,
                    "Bronze Size / Pitch:",
                    "Scales whole-plate & shimmer comb pitch (lower = larger/darker hats, higher = smaller/crisper)",
                    &mut h.bronze_size_pitch,
                    def.bronze_size_pitch,
                    0.30..=3.0,
                    "",
                    &mut changed,
                );
                add_cymbal_slider_row(
                    ui,
                    "Chick Osc Presence:",
                    "Pitch-enveloped metallic chick oscillator level feeding the comb banks",
                    &mut h.bell_level,
                    def.bell_level,
                    0.0..=2.0,
                    "",
                    &mut changed,
                );
                add_cymbal_slider_row(
                    ui,
                    "Air Sizzle Burst:",
                    "Shaped high-frequency noise burst level feeding Bank A + Bank B",
                    &mut h.nonlin_shimmer,
                    def.nonlin_shimmer,
                    0.0..=1.5,
                    "",
                    &mut changed,
                );
                add_cymbal_slider_row(
                    ui,
                    "Chick Transient Sustain:",
                    "Controls metallic oscillator transient length on stick/pedal contact",
                    &mut h.plate_dispersion,
                    def.plate_dispersion,
                    0.0..=1.5,
                    "",
                    &mut changed,
                );
                add_cymbal_slider_row(
                    ui,
                    "Stick Hardness:",
                    "Stick tip lowpass brightness (soft wood tip vs. crisp nylon tip)",
                    &mut h.stick_hardness,
                    def.stick_hardness,
                    0.0..=1.5,
                    "",
                    &mut changed,
                );
                add_cymbal_slider_row(
                    ui,
                    "Stick / Mallet Mix:",
                    "Direct hickory stick tip click mix on Closed (42) & Open (46) Hi-Hats (Pedal 44 stays purely metallic)",
                    &mut h.stick_attack_level,
                    def.stick_attack_level,
                    0.0..=1.5,
                    "",
                    &mut changed,
                );
            });
    });

    ui.add_space(4.0);
    ui.group(|ui| {
        ui.label(egui::RichText::new("Parallel Inharmonic Combs & Post Polish:").strong());
        egui::Grid::new("hihat_comb_polish_grid")
            .num_columns(2)
            .spacing([12.0, 4.0])
            .show(ui, |ui| {
                ui.label("Serial Sizzle (Hats):")
                    .on_hover_text("Routes 4 combs of Bank B in serial cascade for extra ringy metallic hi-hat sizzle");
                if ui
                    .checkbox(&mut h.serial_sizzle, "4-Comb Bank B Serial Cascade")
                    .changed()
                {
                    changed = true;
                }
                ui.end_row();

                add_cymbal_slider_row(
                    ui,
                    "Fundamental Cluster Freq:",
                    "Bank A (4 lower-order whole-plate combs) tight cluster center frequency",
                    &mut h.fundamental_cluster_hz,
                    def.fundamental_cluster_hz,
                    120.0..=1400.0,
                    " Hz",
                    &mut changed,
                );
                add_cymbal_slider_row(
                    ui,
                    "Shimmer Comb Spread:",
                    "Bank B (8 higher-order shimmer combs) non-uniform frequency spread",
                    &mut h.spread,
                    def.spread,
                    0.25..=3.0,
                    "",
                    &mut changed,
                );
                add_cymbal_slider_row(
                    ui,
                    "Inharmonic Shift (Hz):",
                    "Post-comb 4-stage Hilbert quadrature frequency shift turning integer comb harmonics into cast-bronze partials",
                    &mut h.inharmonic_shift_hz,
                    def.inharmonic_shift_hz,
                    -200.0..=400.0,
                    " Hz",
                    &mut changed,
                );
                add_cymbal_slider_row(
                    ui,
                    "Comb Material Damping:",
                    "Internal 1-pole low-pass damping frequency inside all 12 Thiran wet-only comb loops",
                    &mut h.comb_damping_hz,
                    def.comb_damping_hz,
                    1500.0..=18000.0,
                    " Hz",
                    &mut changed,
                );
                let mut hat_polish_hz_f32 = h.polish_comb_hz as f32;
                add_cymbal_slider_row(
                    ui,
                    "Post Polish Freq:",
                    "Static post-sum low-feedback polish comb frequency for metallic sheen",
                    &mut hat_polish_hz_f32,
                    def.polish_comb_hz as f32,
                    400.0..=8000.0,
                    " Hz",
                    &mut changed,
                );
                h.polish_comb_hz = hat_polish_hz_f32.round().clamp(100.0, 16_000.0) as u16;
                add_cymbal_slider_row(
                    ui,
                    "Post Polish Sheen:",
                    "Wet mix of the static post-sum polish comb filter",
                    &mut h.polish_comb_mix,
                    def.polish_comb_mix,
                    0.0..=0.80,
                    "",
                    &mut changed,
                );
                add_cymbal_slider_row(
                    ui,
                    "Post High-Pass Cutoff:",
                    "Post-comb high-pass filter removing low-end thud",
                    &mut h.highpass_cutoff_hz,
                    def.highpass_cutoff_hz,
                    1200.0..=15000.0,
                    " Hz",
                    &mut changed,
                );
                let mut hat_mid_hz_f32 = h.mid_cut_hz as f32;
                add_cymbal_slider_row(
                    ui,
                    "Mid Scoop Freq:",
                    "Post-comb peaking EQ center frequency to clean up boxy mid-range harshness",
                    &mut hat_mid_hz_f32,
                    def.mid_cut_hz as f32,
                    350.0..=3500.0,
                    " Hz",
                    &mut changed,
                );
                h.mid_cut_hz = hat_mid_hz_f32.round().clamp(200.0, 8_000.0) as u16;
                add_cymbal_slider_row(
                    ui,
                    "Mid Scoop Gain:",
                    "Post-comb mid-cut peaking EQ gain in dB (negative scoops boxy midrange)",
                    &mut h.mid_cut_db,
                    def.mid_cut_db,
                    -18.0..=6.0,
                    " dB",
                    &mut changed,
                );

                add_hit_variation_slider_row(
                    ui,
                    &mut h.hit_variation,
                    def.hit_variation,
                    "Logarithmic humanization of hit velocity & stick strike character (0.0 = exact/identical, 1.0 = heavy variation)",
                    &mut changed,
                );
            });
    });
    changed
}

fn render_single_cymbal_params_grid(
    ui: &mut egui::Ui,
    role: DrumRole,
    c: &mut SingleCymbalParams,
    def: SingleCymbalParams,
) -> bool {
    let mut changed = false;

    ui.group(|ui| {
        ui.label(egui::RichText::new("Output, Decay & Stage 1 Dispersion Loop:").strong());
        egui::Grid::new(("single_cymbal_stage1_grid", role))
            .num_columns(2)
            .spacing([12.0, 4.0])
            .show(ui, |ui| {
                add_drum_volume_slider_row(
                    ui,
                    &format!("{} Volume:", role.short_name()),
                    "Absolute output level for this cymbal (-48 dB = Mute, double-click resets to default).",
                    &mut c.volume_db,
                    def.volume_db,
                    &mut changed,
                );
                add_cymbal_slider_row(
                    ui,
                    "Ring / Wash Decay:",
                    "Overall cast-bronze wash & comb decay duration",
                    &mut c.decay_ms,
                    def.decay_ms,
                    80.0..=6000.0,
                    " ms",
                    &mut changed,
                );
                add_cymbal_slider_row(
                    ui,
                    "Bronze Size / Pitch:",
                    "Scales dispersion travel time and comb frequencies (lower = larger/darker plate, higher = smaller/brighter)",
                    &mut c.bronze_size_pitch,
                    def.bronze_size_pitch,
                    0.30..=3.0,
                    "",
                    &mut changed,
                );
                add_cymbal_slider_row(
                    ui,
                    "Dispersion Size (ms):",
                    "Stage 1 base fractional delay line length (1–25 ms) scaling perceived cymbal diameter",
                    &mut c.dispersion_size_ms,
                    def.dispersion_size_ms,
                    1.0..=25.0,
                    " ms",
                    &mut changed,
                );
                add_cymbal_slider_row(
                    ui,
                    "All-Pass Smear:",
                    "Stage 1 3-stage staggered all-pass disperser smearing sharp strikes into broadband wash",
                    &mut c.plate_dispersion,
                    def.plate_dispersion,
                    0.0..=1.25,
                    "",
                    &mut changed,
                );
                add_cymbal_slider_row(
                    ui,
                    "Hammering Vibrato Depth:",
                    "Stage 1 0.25–1.2 ms Hermite fractional delay depth (~0.045 subtle sheen on Rides, ~0.16 wash on Crashes)",
                    &mut c.vibrato_depth,
                    def.vibrato_depth,
                    0.0..=0.50,
                    "",
                    &mut changed,
                );
                add_cymbal_slider_row(
                    ui,
                    "Hammering Vibrato Speed:",
                    "Stage 1 hammering vibrato modulation rate in Hz (slow ~1.8 Hz shimmer drift to faster ~12+ Hz flutter)",
                    &mut c.vibrato_rate_hz,
                    def.vibrato_rate_hz,
                    0.1..=25.0,
                    " Hz",
                    &mut changed,
                );
                add_cymbal_slider_row(
                    ui,
                    "Hammering Vibrato Chaos:",
                    "Blends smoothed random-walk sheen (0.0) into stepped chaotic wash (1.0)",
                    &mut c.vibrato_chaos,
                    def.vibrato_chaos,
                    0.0..=1.0,
                    "",
                    &mut changed,
                );
                add_cymbal_slider_row(
                    ui,
                    "Bronze Swell (Self-PM Drive):",
                    "Stage 1 multi-radian Self-Phase-Modulation drive folding strike energy upward into 6–18 kHz bloom",
                    &mut c.nonlin_shimmer,
                    def.nonlin_shimmer,
                    0.0..=1.25,
                    "",
                    &mut changed,
                );
                let mut cym_pm_tone_f32 = c.pm_tone_hz as f32;
                add_cymbal_slider_row(
                    ui,
                    "Bronze Swell Tone (Hz):",
                    "One-pole low-pass cutoff shaping the self-phase-modulating loop signal",
                    &mut cym_pm_tone_f32,
                    def.pm_tone_hz as f32,
                    200.0..=8000.0,
                    " Hz",
                    &mut changed,
                );
                c.pm_tone_hz = cym_pm_tone_f32.round().clamp(150.0, 16_000.0) as u16;
                add_cymbal_slider_row(
                    ui,
                    "Air Sizzle (6–18 kHz):",
                    "Optional plate-energy-coupled high-frequency bronze air turbulence blend (0.0 = pure feedback/PM physics)",
                    &mut c.air_sizzle,
                    def.air_sizzle,
                    0.0..=1.0,
                    "",
                    &mut changed,
                );
            });
    });

    ui.add_space(4.0);
    ui.group(|ui| {
        ui.label(egui::RichText::new("Stage 2 Parallel Inharmonic Combs & Post Polish:").strong());
        egui::Grid::new(("single_cymbal_stage2_grid", role))
            .num_columns(2)
            .spacing([12.0, 4.0])
            .show(ui, |ui| {
                let mut cym_fund_f32 = c.fundamental_cluster_hz as f32;
                add_cymbal_slider_row(
                    ui,
                    "Fundamental Cluster Freq:",
                    "Bank A (4 lower-order whole-plate combs) tight cluster center frequency",
                    &mut cym_fund_f32,
                    def.fundamental_cluster_hz as f32,
                    120.0..=1400.0,
                    " Hz",
                    &mut changed,
                );
                c.fundamental_cluster_hz = cym_fund_f32.round().clamp(60.0, 4_000.0) as u16;
                add_cymbal_slider_row(
                    ui,
                    "Shimmer Comb Spread:",
                    "Bank B (8 higher-order Thiran shimmer combs) non-uniform upper frequency spread",
                    &mut c.matrix_spread,
                    def.matrix_spread,
                    0.25..=3.0,
                    "",
                    &mut changed,
                );
                add_cymbal_slider_row(
                    ui,
                    "Inharmonic Shift (Hz):",
                    "Post-comb Hilbert quadrature frequency shift (-200..+400 Hz) turning integer comb harmonics into bronze partials",
                    &mut c.inharmonic_shift_hz,
                    def.inharmonic_shift_hz,
                    -200.0..=400.0,
                    " Hz",
                    &mut changed,
                );
                add_cymbal_slider_row(
                    ui,
                    "Comb Material Damping:",
                    "Internal 1-pole low-pass material damping inside all 12 Thiran wet-only comb loops",
                    &mut c.comb_damping_hz,
                    def.comb_damping_hz,
                    1500.0..=18000.0,
                    " Hz",
                    &mut changed,
                );
                add_cymbal_slider_row(
                    ui,
                    "Bell / Impulse Energy:",
                    "Excitation energy / bell cup presence feeding Stage 1",
                    &mut c.bell_level,
                    def.bell_level,
                    0.0..=2.0,
                    "",
                    &mut changed,
                );
                add_cymbal_slider_row(
                    ui,
                    "Stick Hardness:",
                    "Excitation brightness / hickory stick tip vs. felt mallet character",
                    &mut c.stick_hardness,
                    def.stick_hardness,
                    0.0..=1.5,
                    "",
                    &mut changed,
                );
                add_cymbal_slider_row(
                    ui,
                    "Stick / Mallet Mix:",
                    "Direct wood-tip click / felt-mallet contact transient level (0.0 = pure wash swell)",
                    &mut c.stick_attack_level,
                    def.stick_attack_level,
                    0.0..=1.5,
                    "",
                    &mut changed,
                );
                let mut polish_hz_f32 = c.polish_comb_hz as f32;
                add_cymbal_slider_row(
                    ui,
                    "Post Polish Freq:",
                    "Post-sum 4-comb parallel spectral polish frequency for metallic sheen",
                    &mut polish_hz_f32,
                    def.polish_comb_hz as f32,
                    400.0..=8000.0,
                    " Hz",
                    &mut changed,
                );
                c.polish_comb_hz = polish_hz_f32.round().clamp(100.0, 16_000.0) as u16;

                add_cymbal_slider_row(
                    ui,
                    "Post Polish Sheen:",
                    "Wet mix of the post-sum 4-comb parallel spectral polish filter",
                    &mut c.polish_comb_mix,
                    def.polish_comb_mix,
                    0.0..=0.80,
                    "",
                    &mut changed,
                );
                add_cymbal_slider_row(
                    ui,
                    "Post High-Pass Cutoff:",
                    "Post-comb high-pass filter cutoff frequency",
                    &mut c.cutoff_hz,
                    def.cutoff_hz,
                    500.0..=12000.0,
                    " Hz",
                    &mut changed,
                );

                let mut mid_hz_f32 = c.mid_cut_hz as f32;
                add_cymbal_slider_row(
                    ui,
                    "Mid Scoop Freq:",
                    "Post-comb peaking EQ center frequency to scoop boxy mid-range harshness",
                    &mut mid_hz_f32,
                    def.mid_cut_hz as f32,
                    350.0..=3500.0,
                    " Hz",
                    &mut changed,
                );
                c.mid_cut_hz = mid_hz_f32.round().clamp(200.0, 8_000.0) as u16;
                add_cymbal_slider_row(
                    ui,
                    "Mid Scoop Gain:",
                    "Post-comb mid-cut peaking EQ gain in dB",
                    &mut c.mid_cut_db,
                    def.mid_cut_db,
                    -18.0..=6.0,
                    " dB",
                    &mut changed,
                );

                add_hit_variation_slider_row(
                    ui,
                    &mut c.hit_variation,
                    def.hit_variation,
                    "Logarithmic humanization of hit velocity & stick strike character (0.0 = exact/identical, 1.0 = heavy variation)",
                    &mut changed,
                );
            });
    });
    changed
}

fn render_ride_and_bell_params_grid(
    ui: &mut egui::Ui,
    r: &mut RideCymbalParams,
    def: RideCymbalParams,
) -> bool {
    let mut changed = false;

    ui.group(|ui| {
        ui.label(egui::RichText::new("Ride & Bell Output, Decays & Stage 1 Dispersion Loop:").strong());
        egui::Grid::new("ride_and_bell_stage1_grid")
            .num_columns(2)
            .spacing([12.0, 4.0])
            .show(ui, |ui| {
                add_drum_volume_slider_row(
                    ui,
                    "Ride Bow Volume (51):",
                    "Absolute output level for Ride Cymbal 1 bow (GM 51). -48 dB = Mute, double-click resets to default.",
                    &mut r.bow_volume_db,
                    def.bow_volume_db,
                    &mut changed,
                );
                add_drum_volume_slider_row(
                    ui,
                    "Ride Bell Volume (53):",
                    "Absolute output level for Ride Bell cup (GM 53). -48 dB = Mute, double-click resets to default.",
                    &mut r.bell_volume_db,
                    def.bell_volume_db,
                    &mut changed,
                );
                let mut bow_decay_f32 = r.bow_decay_ms as f32;
                add_cymbal_slider_row(
                    ui,
                    "Ride Bow Decay:",
                    "Ride Bow (GM 51) wash decay duration",
                    &mut bow_decay_f32,
                    def.bow_decay_ms as f32,
                    100.0..=6000.0,
                    " ms",
                    &mut changed,
                );
                r.bow_decay_ms = bow_decay_f32.round().clamp(50.0, 15_000.0) as u16;
                let mut bell_decay_f32 = r.bell_decay_ms as f32;
                add_cymbal_slider_row(
                    ui,
                    "Ride Bell Decay:",
                    "Ride Bell (GM 53) singing cup decay duration",
                    &mut bell_decay_f32,
                    def.bell_decay_ms as f32,
                    80.0..=5000.0,
                    " ms",
                    &mut changed,
                );
                r.bell_decay_ms = bell_decay_f32.round().clamp(50.0, 15_000.0) as u16;
                add_cymbal_slider_row(
                    ui,
                    "Bronze Size / Pitch:",
                    "Shared ride plate diameter & pitch scaling (affects both Bow 51 and Bell 53)",
                    &mut r.bronze_size_pitch,
                    def.bronze_size_pitch,
                    0.30..=3.0,
                    "",
                    &mut changed,
                );
                add_cymbal_slider_row(
                    ui,
                    "Dispersion Size (ms):",
                    "Stage 1 base fractional delay line length (1–25 ms) scaling perceived ride plate size",
                    &mut r.dispersion_size_ms,
                    def.dispersion_size_ms,
                    1.0..=25.0,
                    " ms",
                    &mut changed,
                );
                add_cymbal_slider_row(
                    ui,
                    "All-Pass Smear:",
                    "Stage 1 3-stage staggered all-pass disperser smearing stick click into ride bed",
                    &mut r.plate_dispersion,
                    def.plate_dispersion,
                    0.0..=1.25,
                    "",
                    &mut changed,
                );
                add_cymbal_slider_row(
                    ui,
                    "Hammering Vibrato Depth:",
                    "Stage 1 0.25–1.2 ms Hermite fractional delay depth (~0.045 subtle organic sheen on Rides)",
                    &mut r.vibrato_depth,
                    def.vibrato_depth,
                    0.0..=0.50,
                    "",
                    &mut changed,
                );
                add_cymbal_slider_row(
                    ui,
                    "Hammering Vibrato Speed:",
                    "Stage 1 hammering vibrato modulation rate in Hz (~1.8 Hz slow organic sheen on Rides)",
                    &mut r.vibrato_rate_hz,
                    def.vibrato_rate_hz,
                    0.1..=25.0,
                    " Hz",
                    &mut changed,
                );
                add_cymbal_slider_row(
                    ui,
                    "Hammering Vibrato Chaos:",
                    "Blends smooth random-walk sheen (0.0) into stepped chaotic wash (1.0)",
                    &mut r.vibrato_chaos,
                    def.vibrato_chaos,
                    0.0..=1.0,
                    "",
                    &mut changed,
                );
                add_cymbal_slider_row(
                    ui,
                    "Bronze Swell (Self-PM Drive):",
                    "Stage 1 multi-radian Self-Phase-Modulation drive creating warm shimmering bronze swell",
                    &mut r.nonlin_shimmer,
                    def.nonlin_shimmer,
                    0.0..=1.25,
                    "",
                    &mut changed,
                );

                let mut pm_tone_f32 = r.pm_tone_hz as f32;
                add_cymbal_slider_row(
                    ui,
                    "Bronze Swell Tone (Hz):",
                    "One-pole low-pass cutoff shaping the self-phase-modulating loop signal",
                    &mut pm_tone_f32,
                    def.pm_tone_hz as f32,
                    200.0..=8000.0,
                    " Hz",
                    &mut changed,
                );
                r.pm_tone_hz = pm_tone_f32.round().clamp(150.0, 16_000.0) as u16;

                add_cymbal_slider_row(
                    ui,
                    "Air Sizzle (6–18 kHz):",
                    "Optional plate-energy-coupled high-frequency bronze air turbulence blend (0.0 = pure feedback/PM physics)",
                    &mut r.air_sizzle,
                    def.air_sizzle,
                    0.0..=1.0,
                    "",
                    &mut changed,
                );
            });
    });

    ui.add_space(4.0);
    ui.group(|ui| {
        ui.label(egui::RichText::new("Stage 2 Parallel Inharmonic Combs & Post Polish:").strong());
        egui::Grid::new("ride_and_bell_stage2_grid")
            .num_columns(2)
            .spacing([12.0, 4.0])
            .show(ui, |ui| {
                let mut fund_cluster_f32 = r.fundamental_cluster_hz as f32;
                add_cymbal_slider_row(
                    ui,
                    "Fundamental Cluster Freq:",
                    "Bank A (4 lower-order whole-plate combs) tight cluster center frequency",
                    &mut fund_cluster_f32,
                    def.fundamental_cluster_hz as f32,
                    120.0..=1400.0,
                    " Hz",
                    &mut changed,
                );
                r.fundamental_cluster_hz = fund_cluster_f32.round().clamp(60.0, 4_000.0) as u16;
                add_cymbal_slider_row(
                    ui,
                    "Shimmer Comb Spread:",
                    "Bank B (8 higher-order Thiran shimmer combs) non-uniform upper frequency spread",
                    &mut r.matrix_spread,
                    def.matrix_spread,
                    0.25..=3.0,
                    "",
                    &mut changed,
                );
                add_cymbal_slider_row(
                    ui,
                    "Inharmonic Shift (Hz):",
                    "Post-comb Hilbert quadrature frequency shift (-200..+400 Hz) turning integer comb harmonics into bronze partials",
                    &mut r.inharmonic_shift_hz,
                    def.inharmonic_shift_hz,
                    -200.0..=400.0,
                    " Hz",
                    &mut changed,
                );

                let mut comb_damp_f32 = r.comb_damping_hz as f32;
                add_cymbal_slider_row(
                    ui,
                    "Comb Material Damping:",
                    "Internal 1-pole low-pass material damping inside all 12 Thiran wet-only comb loops",
                    &mut comb_damp_f32,
                    def.comb_damping_hz as f32,
                    1500.0..=18000.0,
                    " Hz",
                    &mut changed,
                );
                r.comb_damping_hz = comb_damp_f32.round().clamp(1_000.0, 22_000.0) as u16;
                add_cymbal_slider_row(
                    ui,
                    "Bell Cup Presence:",
                    "Singing FM bell-cup ping level (strongly accentuated on Ride Bell GM 53)",
                    &mut r.bell_peak_level,
                    def.bell_peak_level,
                    0.0..=2.0,
                    "",
                    &mut changed,
                );
                add_cymbal_slider_row(
                    ui,
                    "Stick Hardness (Ping):",
                    "Hickory wood tip ping brightness vs. soft felt mallet thump balance",
                    &mut r.stick_hardness,
                    def.stick_hardness,
                    0.0..=1.5,
                    "",
                    &mut changed,
                );
                add_cymbal_slider_row(
                    ui,
                    "Stick / Mallet Mix:",
                    "Direct hickory stick tip / felt mallet attack mix over the ride wash (0.0 = pure wash)",
                    &mut r.stick_attack_level,
                    def.stick_attack_level,
                    0.0..=1.5,
                    "",
                    &mut changed,
                );

                let mut polish_hz_f32 = r.polish_comb_hz as f32;
                add_cymbal_slider_row(
                    ui,
                    "Post Polish Freq:",
                    "Static post-sum polish comb frequency for metallic sheen",
                    &mut polish_hz_f32,
                    def.polish_comb_hz as f32,
                    400.0..=8000.0,
                    " Hz",
                    &mut changed,
                );
                r.polish_comb_hz = polish_hz_f32.round().clamp(100.0, 16_000.0) as u16;

                add_cymbal_slider_row(
                    ui,
                    "Post Polish Sheen:",
                    "Wet mix of the static post-sum polish comb filter",
                    &mut r.polish_comb_mix,
                    def.polish_comb_mix,
                    0.0..=0.80,
                    "",
                    &mut changed,
                );
                let mut cutoff_hz_f32 = r.cutoff_hz as f32;
                add_cymbal_slider_row(
                    ui,
                    "Post High-Pass Cutoff:",
                    "Post-comb high-pass filter cutoff frequency",
                    &mut cutoff_hz_f32,
                    def.cutoff_hz as f32,
                    500.0..=12000.0,
                    " Hz",
                    &mut changed,
                );
                r.cutoff_hz = cutoff_hz_f32.round().clamp(250.0, 20_000.0) as u16;

                let mut mid_hz_f32 = r.mid_cut_hz as f32;
                add_cymbal_slider_row(
                    ui,
                    "Mid Scoop Freq:",
                    "Post-comb peaking EQ center frequency to scoop boxy mid-range harshness",
                    &mut mid_hz_f32,
                    def.mid_cut_hz as f32,
                    350.0..=3500.0,
                    " Hz",
                    &mut changed,
                );
                r.mid_cut_hz = mid_hz_f32.round().clamp(200.0, 8_000.0) as u16;

                add_cymbal_slider_row(
                    ui,
                    "Mid Scoop Gain:",
                    "Post-comb mid-cut peaking EQ gain in dB",
                    &mut r.mid_cut_db,
                    def.mid_cut_db,
                    -18.0..=6.0,
                    " dB",
                    &mut changed,
                );

                add_hit_variation_slider_row(
                    ui,
                    &mut r.hit_variation,
                    def.hit_variation,
                    "Logarithmic humanization of hit velocity & stick strike character",
                    &mut changed,
                );
            });
    });
    changed
}

fn render_perc_aux_params_grid(
    ui: &mut egui::Ui,
    role: DrumRole,
    a: &mut PercAuxParams,
    def: PercAuxParams,
) -> bool {
    let mut changed = false;
    let (_, f1_range, f2_range, decay_range) = match role {
        DrumRole::Agogo => (
            PercAuxParams::agogo_default(),
            200.0..=4000.0,
            300.0..=6000.0,
            15.0..=2000.0,
        ),
        DrumRole::Triangle => (
            PercAuxParams::triangle_default(),
            500.0..=8000.0,
            800.0..=12000.0,
            30.0..=4000.0,
        ),
        DrumRole::Claves => (
            PercAuxParams::claves_default(),
            400.0..=6000.0,
            600.0..=8500.0,
            8.0..=600.0,
        ),
        DrumRole::WoodBlocks => (
            PercAuxParams::wood_blocks_default(),
            180.0..=3600.0,
            250.0..=5500.0,
            8.0..=800.0,
        ),
        _ => (
            PercAuxParams::cowbell_default(),
            150.0..=2800.0,
            220.0..=4200.0,
            10.0..=1500.0,
        ),
    };

    ui.group(|ui| {
        egui::Grid::new(("perc_aux_params_grid", role))
            .num_columns(2)
            .spacing([12.0, 4.0])
            .show(ui, |ui| {
                add_drum_volume_slider_row(
                    ui,
                    &format!("{} Volume:", role.short_name()),
                    "Absolute output level (-48 dB = Mute, double-click resets to default).",
                    &mut a.volume_db,
                    def.volume_db,
                    &mut changed,
                );

                ui.label("Fundamental Mode 1:");
                let r1 = ui.add(
                    egui::Slider::new(&mut a.freq1_hz, f1_range)
                        .suffix(" Hz")
                        .clamping(egui::SliderClamping::Never),
                );
                if r1.changed() { changed = true; }
                if slider_double_clicked(ui, &r1) { a.freq1_hz = def.freq1_hz; changed = true; }
                ui.end_row();

                ui.label("Harmonic Mode 2:");
                let r2 = ui.add(
                    egui::Slider::new(&mut a.freq2_hz, f2_range)
                        .suffix(" Hz")
                        .clamping(egui::SliderClamping::Never),
                );
                if r2.changed() { changed = true; }
                if slider_double_clicked(ui, &r2) { a.freq2_hz = def.freq2_hz; changed = true; }
                ui.end_row();

                ui.label("Detune / Spread:");
                let r3 = ui.add(
                    egui::Slider::new(&mut a.detune, -250.0..=250.0)
                        .suffix(" Hz")
                        .clamping(egui::SliderClamping::Never),
                );
                if r3.changed() { changed = true; }
                if slider_double_clicked(ui, &r3) { a.detune = def.detune; changed = true; }
                ui.end_row();

                ui.label("Resonator Bandpass Q:");
                let r4 = ui.add(
                    egui::Slider::new(&mut a.bandpass_q, 0.3..=22.0)
                        .clamping(egui::SliderClamping::Never),
                );
                if r4.changed() { changed = true; }
                if slider_double_clicked(ui, &r4) { a.bandpass_q = def.bandpass_q; changed = true; }
                ui.end_row();

                ui.label("Ring Decay Time:");
                let r5 = ui.add(
                    egui::Slider::new(&mut a.decay_ms, decay_range)
                        .suffix(" ms")
                        .clamping(egui::SliderClamping::Never),
                );
                if r5.changed() { changed = true; }
                if slider_double_clicked(ui, &r5) { a.decay_ms = def.decay_ms; changed = true; }
                ui.end_row();

                add_hit_variation_slider_row(
                    ui,
                    &mut a.hit_variation,
                    def.hit_variation,
                    "Logarithmic humanization of strike velocity",
                    &mut changed,
                );
            });
    });
    changed
}

fn render_shaker_effect_params_grid(
    ui: &mut egui::Ui,
    role: DrumRole,
    s: &mut ShakerAndEffectParams,
    def: ShakerAndEffectParams,
) -> bool {
    let mut changed = false;
    let (_, bright_label, bright_range, texture_label, decay_label, decay_range) = match role {
        DrumRole::Tambourine => (
            ShakerAndEffectParams::tambourine_default(),
            "Jingle Metallic Pitch / Brightness:",
            1500.0..=15000.0,
            "Jingle Flutter Rate:",
            "Jingle Ring Decay:",
            15.0..=1500.0,
        ),
        DrumRole::Cabasa => (
            ShakerAndEffectParams::cabasa_default(),
            "Steel Bead Brightness:",
            1000.0..=14000.0,
            "Bead Grain Rate:",
            "Hand Twist Scrape Duration:",
            15.0..=1200.0,
        ),
        DrumRole::Maracas => (
            ShakerAndEffectParams::maracas_default(),
            "Seed Tone Cutoff:",
            1000.0..=14000.0,
            "Seed Swish Density:",
            "Main Cluster Decay:",
            10.0..=1000.0,
        ),
        DrumRole::Guiro => (
            ShakerAndEffectParams::guiro_default(),
            "Gourd Resonance Freq:",
            400.0..=8000.0,
            "Notch Scrape Rate:",
            "Long Guiro Scrape Length (74):",
            20.0..=2500.0,
        ),
        DrumRole::Whistle => (
            ShakerAndEffectParams::whistle_default(),
            "Whistle Base Pitch:",
            700.0..=8000.0,
            "Pea Trill Rate / Depth:",
            "Long / Low Whistle Duration (72):",
            15.0..=2500.0,
        ),
        DrumRole::Vibraslap => (
            ShakerAndEffectParams::vibraslap_default(),
            "Wood Box Resonance:",
            350.0..=7000.0,
            "Wood Ball Rattle Rate:",
            "Rattle Decay Duration:",
            40.0..=3000.0,
        ),
        _ => (
            ShakerAndEffectParams::cuica_default(),
            "Friction Pitch Center:",
            120.0..=2400.0,
            "Pitch Sweep Inflection:",
            "Stroke Duration:",
            20.0..=1800.0,
        ),
    };

    ui.group(|ui| {
        egui::Grid::new(("shaker_effect_params_grid", role))
            .num_columns(2)
            .spacing([12.0, 4.0])
            .show(ui, |ui| {
                if role == DrumRole::Guiro {
                    add_drum_volume_slider_row(
                        ui,
                        "Long Guiro Volume (74):",
                        "Absolute output level for Long Guiro strike/scrape (GM 74). -48 dB = Mute, double-click resets to default.",
                        &mut s.volume_db,
                        def.volume_db,
                        &mut changed,
                    );
                    add_drum_volume_slider_row(
                        ui,
                        "Short Guiro Volume (73):",
                        "Absolute output level for Short Guiro strike/scrape (GM 73), independent of Long Guiro (GM 74).",
                        &mut s.aux_volume_db,
                        def.aux_volume_db,
                        &mut changed,
                    );
                } else {
                    add_drum_volume_slider_row(
                        ui,
                        &format!("{} Volume:", role.short_name()),
                        "Absolute output level (-48 dB = Mute, double-click resets to default).",
                        &mut s.volume_db,
                        def.volume_db,
                        &mut changed,
                    );
                }

                ui.label("Pitch / Size Scale:");
                let r1 = ui.add(
                    egui::Slider::new(&mut s.pitch_scale, 0.25..=3.5)
                        .clamping(egui::SliderClamping::Never),
                );
                if r1.changed() { changed = true; }
                if slider_double_clicked(ui, &r1) { s.pitch_scale = def.pitch_scale; changed = true; }
                ui.end_row();

                ui.label(bright_label);
                let r2 = ui.add(
                    egui::Slider::new(&mut s.brightness_hz, bright_range)
                        .suffix(" Hz")
                        .clamping(egui::SliderClamping::Never),
                );
                if r2.changed() { changed = true; }
                if slider_double_clicked(ui, &r2) { s.brightness_hz = def.brightness_hz; changed = true; }
                ui.end_row();

                ui.label(decay_label);
                let r3 = ui.add(
                    egui::Slider::new(&mut s.decay_ms, decay_range)
                        .suffix(" ms")
                        .clamping(egui::SliderClamping::Never),
                );
                if r3.changed() { changed = true; }
                if slider_double_clicked(ui, &r3) { s.decay_ms = def.decay_ms; changed = true; }
                ui.end_row();

                // Role-specific auxiliary physical-modeling controls:
                match role {
                    DrumRole::Tambourine => {
                        ui.label("Drumhead Decay:")
                            .on_hover_text("Decay duration of the tambourine's frame drumhead mode independent of the metallic jingle tail");
                        let ra = ui.add(
                            egui::Slider::new(&mut s.aux_decay_ms, 5.0..=800.0)
                                .suffix(" ms")
                                .clamping(egui::SliderClamping::Never),
                        );
                        if ra.changed() { changed = true; }
                        if slider_double_clicked(ui, &ra) { s.aux_decay_ms = def.aux_decay_ms; changed = true; }
                        ui.end_row();
                    }
                    DrumRole::Guiro => {
                        ui.label("Short Guiro Scrape Length (73):")
                            .on_hover_text("Independent scrape duration for Short Guiro (GM 73), separate from Long Guiro (GM 74)");
                        let ra = ui.add(
                            egui::Slider::new(&mut s.aux_decay_ms, 10.0..=1500.0)
                                .suffix(" ms")
                                .clamping(egui::SliderClamping::Never),
                        );
                        if ra.changed() { changed = true; }
                        if slider_double_clicked(ui, &ra) { s.aux_decay_ms = def.aux_decay_ms; changed = true; }
                        ui.end_row();
                    }
                    DrumRole::Maracas => {
                        ui.label("Random Loose Beads:")
                            .on_hover_text("Stochastic individual beads flying around and knocking against the hollow wooden maraca shell walls");
                        let ra = ui.add(
                            egui::Slider::new(&mut s.aux_amount, 0.0..=1.5)
                                .clamping(egui::SliderClamping::Never),
                        );
                        if ra.changed() { changed = true; }
                        if slider_double_clicked(ui, &ra) { s.aux_amount = def.aux_amount; changed = true; }
                        ui.end_row();
                    }
                    DrumRole::Whistle => {
                        ui.label("Short / High Whistle Duration (71):")
                            .on_hover_text("Independent blow duration for Short Whistle (GM 71), separate from Long Whistle (GM 72)");
                        let rd = ui.add(
                            egui::Slider::new(&mut s.aux_decay_ms, 10.0..=1500.0)
                                .suffix(" ms")
                                .clamping(egui::SliderClamping::Never),
                        );
                        if rd.changed() { changed = true; }
                        if slider_double_clicked(ui, &rd) { s.aux_decay_ms = def.aux_decay_ms; changed = true; }
                        ui.end_row();

                        ui.label("Accent Pitch Bend (Louder = Higher):")
                            .on_hover_text("Raises whistle pitch and initial overblow inflection on louder/accented hits");
                        let ra = ui.add(
                            egui::Slider::new(&mut s.aux_amount, 0.0..=1.5)
                                .clamping(egui::SliderClamping::Never),
                        );
                        if ra.changed() { changed = true; }
                        if slider_double_clicked(ui, &ra) { s.aux_amount = def.aux_amount; changed = true; }
                        ui.end_row();
                    }
                    _ => {}
                }

                ui.label(texture_label);
                let r4 = ui.add(
                    egui::Slider::new(&mut s.texture_rate, 0.0..=1.5)
                        .clamping(egui::SliderClamping::Never),
                );
                if r4.changed() { changed = true; }
                if slider_double_clicked(ui, &r4) { s.texture_rate = def.texture_rate; changed = true; }
                ui.end_row();

                ui.label("Body Resonance Q:");
                let r5 = ui.add(
                    egui::Slider::new(&mut s.resonance_q, 0.3..=20.0)
                        .clamping(egui::SliderClamping::Never),
                );
                if r5.changed() { changed = true; }
                if slider_double_clicked(ui, &r5) { s.resonance_q = def.resonance_q; changed = true; }
                ui.end_row();

                add_hit_variation_slider_row(
                    ui,
                    &mut s.hit_variation,
                    def.hit_variation,
                    "Logarithmic humanization of hit velocity",
                    &mut changed,
                );
            });
    });
    changed
}

/// 2-Operator FM Melodic Backing Synthesizer Tab.
fn render_fm_tab(ui: &mut egui::Ui, app: &mut MnxEditorApp, commands: &mut Vec<SynthCommand>) {
    let mut changed = false;
    let mut fmp = app.synth_lab.preset.fm_params;
    let base_fmp = active_preset_baseline(app, false).fm_params;
    let target_idx = app.synth_lab.target_part_idx;

    ui.group(|ui| {
        ui.label(egui::RichText::new("2-Operator Modulation Parameters:").strong());

        egui::Grid::new("fm_core_params_grid")
            .num_columns(2)
            .spacing([12.0, 4.0])
            .show(ui, |ui| {
                ui.label("Modulator Frequency Ratio:");
                let r1 = ui.add(
                    egui::Slider::new(&mut fmp.mod_ratio, 0.5..=12.0)
                        .step_by(0.25),
                );
                if r1.changed() { changed = true; }
                if slider_double_clicked(ui, &r1) { fmp.mod_ratio = base_fmp.mod_ratio; changed = true; }
                ui.end_row();

                ui.label("Peak Modulation Index:");
                let r2 = ui.add(egui::Slider::new(&mut fmp.mod_index, 0.0..=10.0));
                if r2.changed() { changed = true; }
                if slider_double_clicked(ui, &r2) { fmp.mod_index = base_fmp.mod_index; changed = true; }
                ui.end_row();

                ui.label("Modulator Self-Feedback:");
                let r3 = ui.add(egui::Slider::new(&mut fmp.feedback, 0.0..=1.5));
                if r3.changed() { changed = true; }
                if slider_double_clicked(ui, &r3) { fmp.feedback = base_fmp.feedback; changed = true; }
                ui.end_row();
            });
    });

    ui.add_space(4.0);

    ui.columns(2, |cols| {
        cols[0].group(|ui| {
            ui.label(egui::RichText::new("Carrier Envelope (ADSR):").strong());
            ui.add_space(2.0);
            let c_adsr = &mut fmp.carrier_adsr;
            let bc = &base_fmp.carrier_adsr;
            egui::Grid::new("fm_carrier_adsr_grid")
                .num_columns(2)
                .spacing([8.0, 4.0])
                .show(ui, |ui| {
                    ui.label("Attack:");
                    let r = ui.add(egui::Slider::new(&mut c_adsr.attack_ms, 0.5..=500.0).suffix(" ms"));
                    if r.changed() { changed = true; }
                    if slider_double_clicked(ui, &r) { c_adsr.attack_ms = bc.attack_ms; changed = true; }
                    ui.end_row();

                    ui.label("Decay:");
                    let r = ui.add(egui::Slider::new(&mut c_adsr.decay_ms, 10.0..=2000.0).suffix(" ms"));
                    if r.changed() { changed = true; }
                    if slider_double_clicked(ui, &r) { c_adsr.decay_ms = bc.decay_ms; changed = true; }
                    ui.end_row();

                    ui.label("Sustain:");
                    let r = ui.add(egui::Slider::new(&mut c_adsr.sustain, 0.0..=1.0));
                    if r.changed() { changed = true; }
                    if slider_double_clicked(ui, &r) { c_adsr.sustain = bc.sustain; changed = true; }
                    ui.end_row();

                    ui.label("Release:");
                    let r = ui.add(egui::Slider::new(&mut c_adsr.release_ms, 10.0..=3000.0).suffix(" ms"));
                    if r.changed() { changed = true; }
                    if slider_double_clicked(ui, &r) { c_adsr.release_ms = bc.release_ms; changed = true; }
                    ui.end_row();
                });
        });

        cols[1].group(|ui| {
            ui.label(egui::RichText::new("Modulator Envelope (ADSR):").strong());
            ui.add_space(2.0);
            let m_adsr = &mut fmp.mod_adsr;
            let bm = &base_fmp.mod_adsr;
            egui::Grid::new("fm_modulator_adsr_grid")
                .num_columns(2)
                .spacing([8.0, 4.0])
                .show(ui, |ui| {
                    ui.label("Attack:");
                    let r = ui.add(egui::Slider::new(&mut m_adsr.attack_ms, 0.5..=500.0).suffix(" ms"));
                    if r.changed() { changed = true; }
                    if slider_double_clicked(ui, &r) { m_adsr.attack_ms = bm.attack_ms; changed = true; }
                    ui.end_row();

                    ui.label("Decay:");
                    let r = ui.add(egui::Slider::new(&mut m_adsr.decay_ms, 10.0..=2000.0).suffix(" ms"));
                    if r.changed() { changed = true; }
                    if slider_double_clicked(ui, &r) { m_adsr.decay_ms = bm.decay_ms; changed = true; }
                    ui.end_row();

                    ui.label("Sustain:");
                    let r = ui.add(egui::Slider::new(&mut m_adsr.sustain, 0.0..=1.0));
                    if r.changed() { changed = true; }
                    if slider_double_clicked(ui, &r) { m_adsr.sustain = bm.sustain; changed = true; }
                    ui.end_row();

                    ui.label("Release:");
                    let r = ui.add(egui::Slider::new(&mut m_adsr.release_ms, 10.0..=3000.0).suffix(" ms"));
                    if r.changed() { changed = true; }
                    if slider_double_clicked(ui, &r) { m_adsr.release_ms = bm.release_ms; changed = true; }
                    ui.end_row();
                });
        });
    });

    if changed {
        app.synth_lab.preset.fm_params = fmp;
        app.set_part_synth_preset(target_idx, app.synth_lab.preset.clone());
        commands.push(SynthCommand::UpdateGmVoiceParams(fmp));
        commands.push(SynthCommand::UpdatePartFmParams {
            part_idx: target_idx as u8,
            params: fmp,
        });
    }
}

/// Helper to strum the open strings of the active tab part using microtonal tuning with a natural roll delay.
pub(crate) fn strum_current_part_open_strings(app: &mut MnxEditorApp) {
    let _ = app.ensure_synth_engine();
    let target_p = app.synth_lab.target_part_idx as u8;
    let active_p = app.selected_part_idx as u8;

    let Some(doc) = app.parsed_mnx.as_ref().cloned() else {
        return;
    };
    let Some(part) = doc
        .parts
        .get(app.synth_lab.target_part_idx)
        .or_else(|| doc.parts.first())
    else {
        return;
    };

    if part.is_percussion() {
        if let Some(engine) = &mut app.synth_engine {
            engine.send(SynthCommand::SetActivePart(target_p));
            for (_line, _id, comp) in part.ordered_kit_lines() {
                engine.send(SynthCommand::TriggerDrum {
                    gm_drum_note: comp.sound.unwrap_or(38).min(127),
                    velocity: app.synth_lab.velocity,
                });
            }
            if target_p != active_p {
                engine.send(SynthCommand::SetActivePart(active_p));
            }
        }
    } else {
        let table = crate::tuning_table::FretboardFrequencyTable::from_doc_part(&doc, part);
        let n_str = part.num_strings() as u8;
        let pluck_pos = app.synth_lab.preset.string_params.pluck_pos;
        let palm_mute = app.synth_lab.palm_mute;
        let velocity = app.synth_lab.velocity;

        app.synth_lab.pending_strum_notes.clear();
        let step_ms: u64 = if n_str > 1 {
            (90 / (n_str as u64 - 1)).clamp(15, 28)
        } else {
            0
        };
        let now = std::time::Instant::now();
        let mut cmds: Vec<(u64, SynthCommand)> = Vec::with_capacity(n_str as usize);
        let mut strum_idx: u64 = 0;

        for s in (1..=n_str).rev() {
            if let Some(hz) = table.string_fret_to_frequency_hz(part, s, 0) {
                cmds.push((
                    strum_idx * step_ms,
                    SynthCommand::TriggerString {
                        string_idx: s,
                        freq_hz: hz,
                        velocity,
                        pluck_pos,
                        palm_mute,
                        harmonic_node: app.synth_lab.harmonic_node,
                    },
                ));
                strum_idx += 1;
            }
        }

        let is_fm_strum = app.synth_lab.preset.engine == PitchedEngine::FmSynth;
        if let Some((_, first_cmd)) = cmds.first().cloned() {
            if let Some(engine) = &mut app.synth_engine {
                engine.send(SynthCommand::SetActivePart(target_p));
                engine.send(first_cmd);
                if target_p != active_p {
                    engine.send(SynthCommand::SetActivePart(active_p));
                }
            }
            for (delay_ms, cmd) in cmds.iter().skip(1) {
                app.synth_lab.pending_strum_notes.push((
                    now + std::time::Duration::from_millis(*delay_ms),
                    target_p,
                    *cmd,
                ));
            }
            // For FM Synth open-string strums, schedule matching note-offs so each voice enters ADSR Release
            if is_fm_strum {
                for (delay_ms, cmd) in &cmds {
                    if let SynthCommand::TriggerString { string_idx, .. } = cmd {
                        app.synth_lab.pending_strum_notes.push((
                            now + std::time::Duration::from_millis(*delay_ms + 380),
                            target_p,
                            SynthCommand::MuteString {
                                string_idx: *string_idx,
                                release_rate: 0.9965,
                            },
                        ));
                    }
                }
            }
        }
    }
}

impl MnxEditorApp {
    /// Drains any scheduled rolled-strum open-string audition notes whose fire time has arrived.
    pub(crate) fn process_pending_synth_strums(&mut self, ctx: &egui::Context) {
        if self.synth_lab.pending_strum_notes.is_empty() {
            return;
        }
        let now = std::time::Instant::now();
        let active_p = self.selected_part_idx as u8;
        let mut due = Vec::new();
        let mut remaining = Vec::new();
        for item in self.synth_lab.pending_strum_notes.drain(..) {
            if now >= item.0 {
                due.push(item);
            } else {
                remaining.push(item);
            }
        }
        self.synth_lab.pending_strum_notes = remaining;

        if !due.is_empty() {
            if let Some(engine) = &mut self.synth_engine {
                let mut switched = false;
                for (_, target_p, cmd) in due {
                    if target_p != active_p {
                        engine.send(SynthCommand::SetActivePart(target_p));
                        switched = true;
                    }
                    engine.send(cmd);
                }
                if switched {
                    engine.send(SynthCommand::SetActivePart(active_p));
                }
            }
        }

        if !self.synth_lab.pending_strum_notes.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(8));
        }
    }
}

#[cfg(test)]
mod drum_palette_tests {
    use super::*;
    use crate::mnx::Part;
    use crate::presets::{builtin_drum_kit_presets, line_configs_to_kit, standard_6_line_kit_configs};

    fn make_perc_part(lines: &[crate::presets::PercussionLineConfig]) -> Part {
        let mut p = Part::default();
        p.kit = Some(line_configs_to_kit(lines));
        p
    }

    #[test]
    fn test_drum_palette_scoping_matches_tab_kit_lines() {
        // 1. Standard 6-Line Drum Kit exposes ONLY its mapped roles (no Agogo/Congas/Cuica/Whistle)
        let rock_part = make_perc_part(&standard_6_line_kit_configs());
        let (rock_palette, mapped_count) = collect_part_drum_palette(Some(&rock_part), false);
        let roles: Vec<DrumRole> = rock_palette.iter().map(|e| e.role).collect();

        assert_eq!(rock_palette.len(), mapped_count);
        assert!(roles.contains(&DrumRole::Kick));
        assert!(roles.contains(&DrumRole::Snare)); // includes both 38 and 37 Side Stick
        assert!(roles.contains(&DrumRole::Toms));
        assert!(roles.contains(&DrumRole::HiHats));
        assert!(roles.contains(&DrumRole::Crash1));
        assert!(roles.contains(&DrumRole::Splash));
        assert!(roles.contains(&DrumRole::China));
        assert!(roles.contains(&DrumRole::Ride1AndBell)); // 53 mapped on Snare 'b' symbol
        assert!(!roles.contains(&DrumRole::Agogo));
        assert!(!roles.contains(&DrumRole::Congas));
        assert!(!roles.contains(&DrumRole::Cuica));
        assert!(!roles.contains(&DrumRole::Whistle));
        assert!(!roles.contains(&DrumRole::AcousticKick));
        assert!(!roles.contains(&DrumRole::ElectricSnare));

        // Verify Toms entry exposes ONLY the mapped toms (43 High Floor, 48 Hi-Mid) for individual tuning!
        let toms_entry = rock_palette.iter().find(|e| e.role == DrumRole::Toms).unwrap();
        assert_eq!(toms_entry.mapped_notes, vec![43, 48]);

        // Verify Snare entry groups 37 (Side Stick) and 38 (Acoustic Snare) together!
        let snare_entry = rock_palette.iter().find(|e| e.role == DrumRole::Snare).unwrap();
        assert_eq!(snare_entry.mapped_notes, vec![37, 38]);

        // 2. Toggle show_all_gm = true exposes all 28 GM roles while preserving mapped_count
        let (all_palette, all_mapped_count) = collect_part_drum_palette(Some(&rock_part), true);
        assert_eq!(all_palette.len(), 28);
        assert_eq!(all_mapped_count, mapped_count);

        // 3. Latin / Aux Percussion (6-Line) kit exposes Cowbell, Agogo, Timbales, Bongos, Congas, Claves, Maracas, Tambourine, Side Stick
        let presets = builtin_drum_kit_presets();
        let (_, latin_lines) = presets
            .iter()
            .find(|(name, _)| name.contains("Latin"))
            .expect("Latin kit preset should exist");
        let latin_part = make_perc_part(latin_lines);
        let (latin_palette, _) = collect_part_drum_palette(Some(&latin_part), false);
        let latin_roles: Vec<DrumRole> = latin_palette.iter().map(|e| e.role).collect();

        assert!(latin_roles.contains(&DrumRole::Cowbell));
        assert!(latin_roles.contains(&DrumRole::Agogo));
        assert!(latin_roles.contains(&DrumRole::Timbales));
        assert!(latin_roles.contains(&DrumRole::Bongos));
        assert!(latin_roles.contains(&DrumRole::Congas));
        assert!(latin_roles.contains(&DrumRole::Claves));
        assert!(latin_roles.contains(&DrumRole::Maracas));
        assert!(latin_roles.contains(&DrumRole::Tambourine));
        assert!(!latin_roles.contains(&DrumRole::Kick));
        assert!(!latin_roles.contains(&DrumRole::HiHats));
        assert!(!latin_roles.contains(&DrumRole::Crash1));

        // Verify Congas entry groups 62, 63, 64 together
        let congas_entry = latin_palette.iter().find(|e| e.role == DrumRole::Congas).unwrap();
        assert_eq!(congas_entry.mapped_notes, vec![62, 63, 64]);
    }

    #[test]
    fn test_synth_lab_clean_instrument_label_and_rolled_open_strum_queue() {
        let mut app = MnxEditorApp::new_with_optional_example(Some(
            MnxEditorApp::default_empty_yaml(),
        ));
        let doc = app.parsed_mnx.as_ref().unwrap();
        let label = format_part_synth_label(0, &doc.parts[0]);
        assert!(label.starts_with("1: "));
        assert!(!label.contains('['));
        assert!(!label.contains(" - "));

        // Trigger rolled strum on default 6-string guitar: string 6 fires immediately, strings 5..1 queue staggered
        app.synth_lab.target_part_idx = 0;
        strum_current_part_open_strings(&mut app);
        assert_eq!(
            app.synth_lab.pending_strum_notes.len(),
            5,
            "6-string guitar should queue 5 staggered string strikes after immediate string 6"
        );
        for w in app.synth_lab.pending_strum_notes.windows(2) {
            let delta = w[1].0.duration_since(w[0].0);
            assert!(delta.as_millis() >= 15 && delta.as_millis() <= 28);
        }
    }

    #[test]
    fn test_master_gain_slider_rail_and_handle_alignment_dark_and_light() {
        use crate::gui::theme::UiThemePreset;
        for preset in [UiThemePreset::ObsidianViolet, UiThemePreset::EditorialViolet] {
            let ctx = egui::Context::default();
            let mut app = MnxEditorApp::new_with_optional_example(Some(
                MnxEditorApp::default_empty_yaml(),
            ));
            app.theme.set_preset(preset);
            app.theme.apply_if_needed(&ctx);

            let mut cmds = Vec::new();
            let mut exp = false;
            let mut imp = false;
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    render_preset_bar(ui, &mut app, &mut cmds, &mut exp, &mut imp, false);
                });
            });
            out.textures_delta.clear();

            // Collect all thin horizontal rail rects (~6..10px tall, >= 40px wide) and handle shapes (circle or rounded pill rect)
            let mut filled_rails = Vec::new();
            let mut stroked_rails = Vec::new();
            let mut handle_centers = Vec::new();

            fn visit_shape(
                s: &egui::Shape,
                filled_rails: &mut Vec<Rect>,
                stroked_rails: &mut Vec<Rect>,
                handle_centers: &mut Vec<Pos2>,
            ) {
                match s {
                    egui::Shape::Vec(v) => {
                        for child in v {
                            visit_shape(child, filled_rails, stroked_rails, handle_centers);
                        }
                    }
                    egui::Shape::Rect(rs) => {
                        let r = rs.rect;
                        if r.width() >= 40.0 && r.height() >= 4.0 && r.height() <= 12.0 {
                            if rs.fill != Color32::TRANSPARENT {
                                filled_rails.push(r);
                            }
                            if rs.stroke.width > 0.0 && rs.stroke.color != Color32::TRANSPARENT {
                                stroked_rails.push(r);
                            }
                        } else if r.width() >= 4.0
                            && r.width() <= 20.0
                            && r.height() >= 8.0
                            && r.height() <= 22.0
                        {
                            handle_centers.push(r.center());
                        }
                    }
                    egui::Shape::Circle(cs) => {
                        handle_centers.push(cs.center);
                    }
                    _ => {}
                }
            }

            for clipped in &out.shapes {
                visit_shape(
                    &clipped.shape,
                    &mut filled_rails,
                    &mut stroked_rails,
                    &mut handle_centers,
                );
            }

            assert!(
                !filled_rails.is_empty() && !stroked_rails.is_empty(),
                "Preset {:?}: expected filled rail ({:?}) and stroked rail ({:?})",
                preset,
                filled_rails,
                stroked_rails
            );

            let filled = filled_rails[0];
            let stroked = stroked_rails[0];
            let handle_center = handle_centers
                .into_iter()
                .find(|c| c.x >= filled.min.x - 2.0 && c.x <= filled.max.x + 2.0)
                .unwrap_or_else(|| {
                    panic!(
                        "Preset {:?}: expected slider handle inside rail {:?}",
                        preset, filled
                    )
                });

            assert!(
                (filled.min.x - stroked.min.x).abs() <= 0.5
                    && (filled.max.x - stroked.max.x).abs() <= 0.5
                    && (filled.min.y - stroked.min.y).abs() <= 0.5
                    && (filled.max.y - stroked.max.y).abs() <= 0.5,
                "Preset {:?}: outline rail {:?} did not align with egui filled rail {:?}",
                preset,
                stroked,
                filled
            );
            assert!(
                (handle_center.y - filled.center().y).abs() <= 0.5
                    && (handle_center.y - stroked.center().y).abs() <= 0.5,
                "Preset {:?}: handle center {:?} not vertically centered on filled {:?} / stroked {:?}",
                preset,
                handle_center,
                filled,
                stroked
            );
        }
    }
}
