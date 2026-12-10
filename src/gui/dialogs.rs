use super::*;
use eframe::egui::{self};

/// Returns `(total_beats_in_measure_unit, beat_unit)` for the flattened `event_idx` on `part_idx`.
fn compute_event_beat_context(
    doc: &crate::mnx::MnxDocument,
    part_idx: usize,
    event_idx: usize,
) -> (f64, u32) {
    let mut counter = 0usize;
    if let Some(part) = doc.parts.get(part_idx).or_else(|| doc.parts.first()) {
        for (m_idx, measure) in part.measures.iter().enumerate() {
            if let Some(seq) = measure.sequences.first() {
                let mut events_scaled = Vec::new();
                crate::midi::walk_events_with_scaling(&seq.content, &mut events_scaled, 1.0);
                for (ev, scale) in events_scaled {
                    if counter == event_idx {
                        let ts = crate::render::get_time_signature_for_measure(
                            Some(&doc.global),
                            m_idx,
                        );
                        let unit = ts.unit.max(1);
                        let note_quarters = crate::validate::duration_to_quarter_beats(&ev.duration)
                            * scale.max(0.0);
                        let total_beats = (note_quarters * (unit as f64 / 4.0)).max(0.25);
                        return (total_beats, unit);
                    }
                    counter += 1;
                }
            }
        }
    }
    (1.0, 4)
}

/// Helper to paint a directional triangle (up or right) on the right side of a button,
/// dynamically matching the button's interactive foreground stroke color.
fn paint_directional_triangle(ui: &egui::Ui, response: &egui::Response, point_up: bool) {
    let r = response.rect;
    let margin_right = 10.0;
    let center_x = r.max.x - margin_right;
    let center_y = r.center().y;
    let color = ui.style().interact(response).fg_stroke.color;
    let size = 4.0;
    let points = if point_up {
        vec![
            egui::pos2(center_x - size, center_y + size * 0.7),
            egui::pos2(center_x + size, center_y + size * 0.7),
            egui::pos2(center_x, center_y - size * 0.9),
        ]
    } else {
        vec![
            egui::pos2(center_x - size * 0.7, center_y - size),
            egui::pos2(center_x - size * 0.7, center_y + size),
            egui::pos2(center_x + size * 0.9, center_y),
        ]
    };
    ui.painter().add(egui::Shape::convex_polygon(
        points,
        color,
        egui::Stroke::NONE,
    ));
}

/// Paints a small up/down arrow button using `ui.painter()` so it never relies on unicode font glyphs.
fn small_vertical_arrow_button(
    ui: &mut egui::Ui,
    point_up: bool,
    enabled: bool,
    tooltip: &str,
) -> bool {
    let resp = ui
        .add_enabled(
            enabled,
            egui::Button::new("").min_size(egui::vec2(17.0, 17.0)),
        )
        .on_hover_text(tooltip);
    let r = resp.rect;
    let center = r.center();
    let color = if enabled {
        ui.style().interact(&resp).fg_stroke.color
    } else {
        ui.visuals().weak_text_color()
    };
    let size = 3.5;
    let points = if point_up {
        vec![
            egui::pos2(center.x - size, center.y + size * 0.7),
            egui::pos2(center.x + size, center.y + size * 0.7),
            egui::pos2(center.x, center.y - size * 0.9),
        ]
    } else {
        vec![
            egui::pos2(center.x - size, center.y - size * 0.7),
            egui::pos2(center.x + size, center.y - size * 0.7),
            egui::pos2(center.x, center.y + size * 0.9),
        ]
    };
    ui.painter().add(egui::Shape::convex_polygon(
        points,
        color,
        egui::Stroke::NONE,
    ));
    resp.clicked()
}

/// Filters a Tab Letter Mapping input string so only single lowercase ASCII letters ('a'..='z')
/// that can be typed in tab edit mode are permitted.
pub fn sanitize_tab_letter_mapping_input(raw: &str, prev: &str) -> String {
    if raw.is_empty() {
        return String::new();
    }
    let valid_chars: Vec<char> = raw
        .chars()
        .filter(|c| c.is_ascii_alphabetic())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if valid_chars.is_empty() {
        return prev
            .chars()
            .filter(|c| c.is_ascii_alphabetic())
            .map(|c| c.to_ascii_lowercase())
            .last()
            .map(|c| c.to_string())
            .unwrap_or_default();
    }
    if valid_chars.len() > 1 {
        if let Some(prev_ch) = prev.chars().next() {
            if let Some(&new_ch) = valid_chars.iter().find(|&&c| c != prev_ch) {
                return new_ch.to_string();
            }
        }
    }
    valid_chars
        .last()
        .map(|c| c.to_string())
        .unwrap_or_default()
}

pub(crate) enum DialogAction {
    InsertTempo {
        bpm: f64,
        duration_value: String,
        dots: u32,
        event_idx: usize,
    },
    RemoveTempo {
        measure_idx: usize,
        tempo_idx: usize,
    },
    ApplyBend {
        event_idx: usize,
        string: u8,
        bend_str: String,
    },
    InsertTempoChange {
        event_idx: usize,
        end_bpm: f64,
        dur_beats: f64,
        bend_str: String,
        existing_target_id: Option<String>,
    },
    RemoveTempoChange {
        target_id: String,
    },
    InsertTimeSignature {
        count: u32,
        unit: u32,
        m_idx: usize,
        rebar_mode: u8,
    },
    CreateTuplet {
        inner: u32,
        outer: u32,
        base: String,
        from_select_mode: bool,
        event_idx: usize,
    },
    RemoveTuplet {
        event_idx: usize,
    },
    RemoveInstrument {
        part_idx: usize,
    },
    ApplyInstrumentSetup(Box<InstrumentSetupForm>),
    ApplyPercussionSetup {
        is_new_tab: bool,
    },
    TranslateInstrumentSetup {
        new_num_strings: u8,
        new_edo: u8,
        new_step_multiplier: u8,
        new_tunings: Vec<crate::mnx::StringTuning>,
        tuning_mode: InstrumentTuningMode,
        custom_fretboard: Option<crate::fretboard_editor::FretboardEditorState>,
    },
    StartNewTab {
        num_strings: u8,
        edo: u8,
        step_multiplier: u8,
        tunings: Vec<crate::mnx::StringTuning>,
        tuning_mode: InstrumentTuningMode,
        custom_fretboard: Option<crate::fretboard_editor::FretboardEditorState>,
    },
    OpenSavePresetDialog(Box<InstrumentSetupForm>),
    SaveInstrumentPreset {
        preset_name: String,
        form: Box<InstrumentSetupForm>,
    },
    ReturnToInstrumentSetup(Box<InstrumentSetupForm>),
    ImportPresetsYaml(Box<InstrumentSetupForm>),
    ExportSinglePresetYaml(Box<InstrumentSetupForm>),
    ExportAllPresetsYaml,
    OpenSaveDrumPresetDialog(Box<InstrumentSetupForm>),
    SaveDrumKitPreset {
        preset_name: String,
        form: Box<InstrumentSetupForm>,
    },
    ImportDrumPresetsYaml(Box<InstrumentSetupForm>),
    ExportSingleDrumPresetYaml,
    ExportAllDrumPresetsYaml,
    DiscardChangesSave {
        target: DiscardTarget,
    },
    DiscardChangesSaveAs {
        target: DiscardTarget,
    },
    DiscardChangesProceed {
        target: DiscardTarget,
    },
    ApplyScoreInfo {
        title: String,
        subtitle: String,
        composer: String,
    },
    ApplyPageSetup {
        page_size: String,
        orientation: String,
        margins: crate::mnx::PageMargins,
    },
    ApplyNaturalHarmonic {
        event_idx: usize,
        string: u8,
        touch: f64,
        sounding_pitch: crate::mnx::Pitch,
    },
    InsertEnding {
        start_m: usize,
        end_m: usize,
        times: u32,
    },
    RemoveEnding {
        start_m: usize,
    },
    StartupNewTab,
    StartupOpenFile,
    ApplyTextMarking {
        event_idx: usize,
        marking: Option<crate::mnx::TextMarking>,
    },
    StartWavExport(crate::wav_export::WavExportOptions),
}

#[allow(clippy::too_many_arguments)]
fn render_instrument_setup_contents(
    ui: &mut egui::Ui,
    theme: &crate::gui::theme::UiThemeTokens,
    presets_snapshot: &[crate::presets::InstrumentPreset],
    drum_presets_snapshot: &[crate::presets::DrumKitPreset],
    preset_status_snapshot: Option<&str>,
    is_adding_instrument: &mut bool,
    form: &mut InstrumentSetupForm,
    is_percussion: &mut bool,
    name_buf: &mut String,
    percussion_lines: &mut Vec<crate::presets::PercussionLineConfig>,
    can_toggle_type: bool,
    embedded: bool,
    body_scroll_max_h: f32,
) -> (Option<DialogAction>, bool, bool) {
    let InstrumentSetupForm {
        num_strings,
        edo,
        step_multiplier,
        tuning_mode,
        tunings_text,
        tunings_name,
        tunings_octave,
        show_custom_fretboard,
        fretboard_editor,
        is_new_tab,
    } = form;

    let mut apply_action: Option<DialogAction> = None;
    let mut close_dialog = false;
    let mut reset_embedded = false;

    ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);

    ui.horizontal(|ui| {
        ui.label(egui::RichText::new("Instrument Type:").strong());
        let type_label = if *is_percussion {
            "Drum / Percussion"
        } else {
            "🎸 Stringed / Fretted"
        };
        if can_toggle_type {
            if ui
                .selectable_label(!*is_percussion, "🎸 Stringed / Fretted")
                .clicked()
                && *is_percussion
            {
                *is_percussion = false;
                if name_buf.trim() == "Drum Kit" {
                    *name_buf = "Guitar".to_string();
                }
            }
            if ui
                .selectable_label(*is_percussion, "Drum / Percussion")
                .clicked()
                && !*is_percussion
            {
                *is_percussion = true;
                *show_custom_fretboard = false;
                let trimmed = name_buf.trim();
                if trimmed.is_empty() || trimmed == "Guitar" || trimmed.starts_with("Guitar ") {
                    *name_buf = "Drum Kit".to_string();
                }
                if percussion_lines.is_empty() {
                    *percussion_lines = crate::presets::standard_6_line_kit_configs();
                }
            }
        } else {
            egui::Frame::new()
                .fill(theme.bg_toolbar_group.to_color32())
                .stroke(egui::Stroke::new(1.0, theme.border_subtle.to_color32()))
                .corner_radius(egui::CornerRadius::same(4))
                .inner_margin(egui::Margin::symmetric(8, 3))
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new(type_label)
                            .strong()
                            .color(theme.text_secondary.to_color32()),
                    );
                });
        }
    });

    ui.horizontal(|ui| {
        ui.label(egui::RichText::new("Instrument Name:").strong());
        let hint = if *is_percussion {
            "e.g. Drum Kit, Jazz Kit, Aux Percussion..."
        } else {
            "e.g. Electric Guitar, Bass, 19-EDO Guitar..."
        };
        ui.add(
            egui::TextEdit::singleline(name_buf)
                .desired_width(240.0)
                .hint_text(hint),
        );
    });

    let snapshot_form = |num_strings: u8,
                         edo: u8,
                         step_multiplier: u8,
                         tuning_mode: InstrumentTuningMode,
                         tunings_text: &[String],
                         tunings_name: &[String],
                         tunings_octave: &[i32],
                         show_custom_fretboard: bool,
                         fretboard_editor: &crate::fretboard_editor::FretboardEditorState,
                         is_new_tab: bool| {
        InstrumentSetupForm {
            num_strings,
            edo,
            step_multiplier,
            tuning_mode,
            tunings_text: tunings_text.to_vec(),
            tunings_name: tunings_name.to_vec(),
            tunings_octave: tunings_octave.to_vec(),
            show_custom_fretboard,
            fretboard_editor: fretboard_editor.clone(),
            is_new_tab,
        }
    };

    if *is_percussion {
        let matched_kit_preset = drum_presets_snapshot
            .iter()
            .find(|p| p.lines == *percussion_lines)
            .map(|p| p.display_label())
            .unwrap_or_else(|| "Custom Drum Kit / Select Preset...".to_string());

        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new("Kit Preset:").strong());
            egui::ComboBox::from_id_salt("drum_kit_preset_combo")
                .selected_text(matched_kit_preset)
                .width(240.0)
                .show_ui(ui, |ui| {
                    for preset in drum_presets_snapshot {
                        if ui
                            .selectable_label(false, preset.display_label())
                            .clicked()
                        {
                            *percussion_lines = preset.lines.clone();
                        }
                    }
                });

            if ui.button("Save Preset").clicked() {
                apply_action = Some(DialogAction::OpenSaveDrumPresetDialog(Box::new(
                    snapshot_form(
                        *num_strings,
                        *edo,
                        *step_multiplier,
                        *tuning_mode,
                        tunings_text,
                        tunings_name,
                        tunings_octave,
                        *show_custom_fretboard,
                        fretboard_editor,
                        *is_new_tab,
                    ),
                )));
            }

            ui.separator();
            ui.label(egui::RichText::new("Lines:").strong());
            let mut num_lines = percussion_lines.len().clamp(1, 15);
            if ui
                .add(egui::DragValue::new(&mut num_lines).range(1..=15))
                .changed()
            {
                while percussion_lines.len() < num_lines {
                    let next_i = (percussion_lines.len() + 1) as u8;
                    percussion_lines.push(crate::presets::default_percussion_line_for_index(next_i));
                }
                percussion_lines.truncate(num_lines);
            }
            if ui
                .add_enabled(percussion_lines.len() < 15, egui::Button::new("+ Add Line"))
                .clicked()
            {
                let next_i = (percussion_lines.len() + 1) as u8;
                percussion_lines.push(crate::presets::default_percussion_line_for_index(next_i));
            }
        });

        ui.horizontal_wrapped(|ui| {
            if ui
                .button("Import Kit Preset(s)...")
                .on_hover_text(
                    "Import a single drum kit preset or a list of kit presets from a YAML file",
                )
                .clicked()
            {
                apply_action = Some(DialogAction::ImportDrumPresetsYaml(Box::new(snapshot_form(
                    *num_strings,
                    *edo,
                    *step_multiplier,
                    *tuning_mode,
                    tunings_text,
                    tunings_name,
                    tunings_octave,
                    *show_custom_fretboard,
                    fretboard_editor,
                    *is_new_tab,
                ))));
            }
            if ui
                .button("Export Current Kit...")
                .on_hover_text("Export the current drum kit setup as a YAML preset file")
                .clicked()
            {
                apply_action = Some(DialogAction::ExportSingleDrumPresetYaml);
            }
            if ui
                .button("Export Kit Preset List...")
                .on_hover_text("Export all saved drum kit presets to a YAML file")
                .clicked()
            {
                apply_action = Some(DialogAction::ExportAllDrumPresetsYaml);
            }
        });

        if let Some(status) = preset_status_snapshot {
            ui.label(
                egui::RichText::new(status)
                    .size(11.5)
                    .color(theme.status_ok.to_color32()),
            );
        }

        ui.separator();
        ui.label(
            egui::RichText::new(
                "Configure each staff line (top to bottom), its primary General MIDI percussion note, and Tab Letter Mappings (e.g. 'b' for Bell, 'r' for Rim):",
            )
            .size(11.5)
            .weak(),
        );

        let mut line_to_remove: Option<usize> = None;
        let mut line_to_swap: Option<(usize, usize)> = None;
        let total_lines = percussion_lines.len();
        let can_remove_line = total_lines > 1;
        let scroll_h = if embedded {
            (ui.available_height() - 42.0).max(160.0)
        } else {
            body_scroll_max_h
        };
        egui::ScrollArea::vertical()
            .id_salt(if embedded {
                "embedded_drum_lines_scroll"
            } else {
                "modal_drum_lines_scroll"
            })
            .max_height(scroll_h)
            .auto_shrink([false, !embedded])
            .show(ui, |ui| {
                for (idx, line) in percussion_lines.iter_mut().enumerate() {
                    egui::Frame::group(ui.style())
                        .inner_margin(egui::Margin::same(6))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.allocate_ui_with_layout(
                                    egui::vec2(38.0, 18.0),
                                    egui::Layout::left_to_right(egui::Align::Center),
                                    |ui| {
                                        ui.spacing_mut().item_spacing.x = 2.0;
                                        ui.spacing_mut().button_padding = egui::vec2(2.0, 2.0);
                                        if small_vertical_arrow_button(
                                            ui,
                                            true,
                                            idx > 0,
                                            "Move this line up",
                                        ) {
                                            line_to_swap = Some((idx, idx - 1));
                                        }
                                        if small_vertical_arrow_button(
                                            ui,
                                            false,
                                            idx + 1 < total_lines,
                                            "Move this line down",
                                        ) {
                                            line_to_swap = Some((idx, idx + 1));
                                        }
                                    },
                                );

                                egui::Frame::new()
                                    .fill(theme.bg_highlight.to_color32())
                                    .stroke(egui::Stroke::new(
                                        1.0,
                                        theme.border_subtle.to_color32(),
                                    ))
                                    .corner_radius(egui::CornerRadius::same(4))
                                    .inner_margin(egui::Margin::symmetric(6, 2))
                                    .show(ui, |ui| {
                                        ui.label(
                                            egui::RichText::new(format!("Line {}", idx + 1))
                                                .strong()
                                                .color(theme.text_primary.to_color32()),
                                        );
                                    });
                                ui.label("Name:");
                                ui.add(
                                    egui::TextEdit::singleline(&mut line.name)
                                        .desired_width(110.0)
                                        .hint_text("Component Name"),
                                );

                                ui.label("Label:");
                                ui.add(
                                    egui::TextEdit::singleline(&mut line.short_name)
                                        .desired_width(36.0)
                                        .hint_text("HH"),
                                )
                                .on_hover_text(
                                    "2-4 character label displayed at the left of the staff line",
                                );

                                ui.label("Main Symbol:");
                                if ui
                                    .selectable_label(line.default_symbol == "o", "o")
                                    .clicked()
                                {
                                    line.default_symbol = "o".to_string();
                                }
                                if ui
                                    .selectable_label(line.default_symbol == "x", "x")
                                    .clicked()
                                {
                                    line.default_symbol = "x".to_string();
                                }

                                ui.label("GM Sound:");
                                egui::ComboBox::from_id_salt(format!("perc_line_gm_{}", idx))
                                    .selected_text(crate::presets::format_gm_percussion_label(
                                        line.sound,
                                    ))
                                    .width(175.0)
                                    .show_ui(ui, |ui| {
                                        for &(note_num, note_name) in
                                            crate::presets::GM_PERCUSSION_NOTES
                                        {
                                            let lbl = format!("{} - {}", note_num, note_name);
                                            ui.selectable_value(&mut line.sound, note_num, lbl);
                                        }
                                    });

                                ui.label("MIDI Note:");
                                ui.add(egui::DragValue::new(&mut line.sound).range(0..=127))
                                    .on_hover_text("Custom MIDI note number (0-127)");

                                if can_remove_line
                                    && ui
                                        .small_button("🗑")
                                        .on_hover_text("Remove this line")
                                        .clicked()
                                {
                                    line_to_remove = Some(idx);
                                }
                            });

                            // 4D: Align "Tab Letter Mappings:" and symbol rows under the "Line N" badge
                            // (arrows box width 38.0 + item_spacing.x 8.0 = 46.0)
                            ui.horizontal(|ui| {
                                ui.add_space(46.0);
                                ui.vertical(|ui| {
                                    ui.label(
                                        egui::RichText::new("Tab Letter Mappings:")
                                            .size(11.5)
                                            .weak(),
                                    );
                                    let mut sym_to_remove = None;
                                    for (sym_i, (sym_str, sym_sound)) in
                                        line.symbol_sounds.iter_mut().enumerate()
                                    {
                                        ui.horizontal(|ui| {
                                            let prev_sym = sym_str.clone();
                                            let sym_font = egui::FontId::new(
                                                13.5,
                                                theme.font_fret.family.to_egui_family(),
                                            );
                                            let mut edit_hovered_or_focused = false;
                                            let mut resp_opt = None;
                                            let frame_resp = egui::Frame::new()
                                                .fill(theme.bg_highlight.to_color32())
                                                .stroke(egui::Stroke::new(
                                                    1.0,
                                                    theme.border_subtle.to_color32(),
                                                ))
                                                .corner_radius(egui::CornerRadius::same(4))
                                                .inner_margin(egui::Margin::symmetric(6, 1))
                                                .show(ui, |ui| {
                                                    ui.allocate_ui_with_layout(
                                                        egui::vec2(16.0, 18.0),
                                                        egui::Layout::centered_and_justified(
                                                            egui::Direction::LeftToRight,
                                                        ),
                                                        |ui| {
                                                            let resp = ui.add(
                                                                egui::TextEdit::singleline(sym_str)
                                                                    .frame(egui::Frame::NONE)
                                                                    .background_color(
                                                                        egui::Color32::TRANSPARENT,
                                                                    )
                                                                    .font(sym_font)
                                                                    .text_color(
                                                                        theme
                                                                            .text_primary
                                                                            .to_color32(),
                                                                    )
                                                                    .horizontal_align(
                                                                        egui::Align::Center,
                                                                    )
                                                                    .desired_width(16.0),
                                                            );
                                                            edit_hovered_or_focused =
                                                                resp.hovered() || resp.has_focus();
                                                            resp_opt = Some(resp);
                                                        },
                                                    );
                                                })
                                                .response;
                                            if frame_resp.hovered() || edit_hovered_or_focused {
                                                ui.painter().rect_stroke(
                                                    frame_resp.rect,
                                                    egui::CornerRadius::same(4),
                                                    egui::Stroke::new(
                                                        1.5,
                                                        theme.accent_neon.to_color32(),
                                                    ),
                                                    egui::StrokeKind::Inside,
                                                );
                                            }
                                            if let Some(resp) = resp_opt {
                                                let changed = resp.changed();
                                                resp.on_hover_text(
                                                    "Single lowercase letter symbol (a-z) typed on this line (e.g. b, r, o, x, p)",
                                                );
                                                if changed {
                                                    *sym_str = sanitize_tab_letter_mapping_input(
                                                        sym_str,
                                                        &prev_sym,
                                                    );
                                                }
                                            }
                                            ui.label("->");
                                            egui::ComboBox::from_id_salt(format!(
                                                "perc_sym_gm_{}_{}",
                                                idx, sym_i
                                            ))
                                            .selected_text(
                                                crate::presets::format_gm_percussion_label(
                                                    *sym_sound,
                                                ),
                                            )
                                            .width(175.0)
                                            .show_ui(ui, |ui| {
                                                for &(note_num, note_name) in
                                                    crate::presets::GM_PERCUSSION_NOTES
                                                {
                                                    let lbl =
                                                        format!("{} - {}", note_num, note_name);
                                                    ui.selectable_value(sym_sound, note_num, lbl);
                                                }
                                            });
                                            ui.label("MIDI Note:");
                                            ui.add(
                                                egui::DragValue::new(sym_sound).range(0..=127),
                                            );
                                            if ui
                                                .small_button("🗑")
                                                .on_hover_text("Remove tab letter mapping")
                                                .clicked()
                                            {
                                                sym_to_remove = Some(sym_i);
                                            }
                                        });
                                    }
                                    if let Some(rem_i) = sym_to_remove {
                                        line.symbol_sounds.remove(rem_i);
                                    }

                                    ui.horizontal(|ui| {
                                        if ui
                                            .small_button("+ Add Tab Letter Mapping")
                                            .on_hover_text(
                                                "Add a letter symbol (e.g. 'b' for Bell, 'r' for Rim, 'o' for Open) that triggers a specific MIDI note on this line",
                                            )
                                            .clicked()
                                        {
                                            let candidates =
                                                ["b", "r", "o", "x", "p", "c", "s", "m"];
                                            let next_sym = candidates
                                                .iter()
                                                .find(|&&c| {
                                                    c != line.default_symbol
                                                        && !line
                                                            .symbol_sounds
                                                            .iter()
                                                            .any(|(s, _)| s == c)
                                                })
                                                .copied()
                                                .unwrap_or("a");
                                            let default_override_sound = match next_sym {
                                                "b" => 53,
                                                "r" => 37,
                                                "o" => 46,
                                                "p" => 44,
                                                _ => line.sound,
                                            };
                                            line.symbol_sounds
                                                .push((next_sym.to_string(), default_override_sound));
                                        }
                                    });
                                });
                            });
                        });
                }
            });

        if let Some((from_i, to_i)) = line_to_swap {
            if from_i < percussion_lines.len() && to_i < percussion_lines.len() {
                percussion_lines.swap(from_i, to_i);
            }
        }
        if let Some(rem_idx) = line_to_remove {
            percussion_lines.remove(rem_idx);
        }

        ui.separator();
        ui.horizontal(|ui| {
            if !embedded && ui.button("Accept").clicked() {
                apply_action = Some(DialogAction::ApplyPercussionSetup {
                    is_new_tab: *is_new_tab,
                });
                close_dialog = true;
            }
            if embedded {
                if ui.button("Reset Changes").clicked() {
                    reset_embedded = true;
                }
            } else if ui.button("Cancel").clicked() {
                *is_adding_instrument = false;
                close_dialog = true;
            }
        });
        return (apply_action, close_dialog, reset_embedded);
    }

    // ── Preset Selector & Save Preset Row (Stringed) ────────────────────────
    let current_probe = crate::presets::InstrumentPreset::from_dialog_state(
        "probe",
        *num_strings,
        *edo,
        *step_multiplier,
        *tuning_mode,
        tunings_text,
        tunings_name,
        tunings_octave,
        fretboard_editor,
    )
    .ok();

    let matched_preset_label = current_probe
        .as_ref()
        .and_then(|probe| {
            presets_snapshot.iter().find(|p| {
                p.edo == probe.edo
                    && p.step_multiplier == probe.step_multiplier
                    && p.tuning == probe.tuning
                    && p.custom_frets == probe.custom_frets
            })
        })
        .map(|p| p.display_label())
        .unwrap_or_else(|| "Custom / Select Preset...".to_string());

    ui.horizontal_wrapped(|ui| {
        ui.label(egui::RichText::new("Preset:").strong());
        egui::ComboBox::from_id_salt("instrument_preset_combo")
            .selected_text(matched_preset_label)
            .width(240.0)
            .show_ui(ui, |ui| {
                let mut last_group: Option<Option<u8>> = None;
                for preset in presets_snapshot {
                    let current_group = if preset.has_custom_frets() || preset.has_non_edo_tuning()
                    {
                        None
                    } else {
                        Some(preset.edo())
                    };
                    if last_group.is_some() && last_group != Some(current_group) {
                        ui.separator();
                    }
                    last_group = Some(current_group);
                    if ui
                        .selectable_label(false, preset.display_label())
                        .clicked()
                    {
                        preset.apply_to_dialog_state(
                            num_strings,
                            edo,
                            step_multiplier,
                            tuning_mode,
                            tunings_text,
                            tunings_name,
                            tunings_octave,
                            fretboard_editor,
                            show_custom_fretboard,
                        );
                    }
                }
            });

        if ui.button("Save Preset").clicked() {
            apply_action = Some(DialogAction::OpenSavePresetDialog(Box::new(snapshot_form(
                *num_strings,
                *edo,
                *step_multiplier,
                *tuning_mode,
                tunings_text,
                tunings_name,
                tunings_octave,
                *show_custom_fretboard,
                fretboard_editor,
                *is_new_tab,
            ))));
        }
    });

    ui.horizontal_wrapped(|ui| {
        if ui
            .button("Import Preset(s)...")
            .on_hover_text("Import a single preset or a list of presets from a YAML file")
            .clicked()
        {
            apply_action = Some(DialogAction::ImportPresetsYaml(Box::new(snapshot_form(
                *num_strings,
                *edo,
                *step_multiplier,
                *tuning_mode,
                tunings_text,
                tunings_name,
                tunings_octave,
                *show_custom_fretboard,
                fretboard_editor,
                *is_new_tab,
            ))));
        }
        if ui
            .button("Export Current...")
            .on_hover_text("Export the current instrument setup as a YAML preset file")
            .clicked()
        {
            apply_action = Some(DialogAction::ExportSinglePresetYaml(Box::new(snapshot_form(
                *num_strings,
                *edo,
                *step_multiplier,
                *tuning_mode,
                tunings_text,
                tunings_name,
                tunings_octave,
                *show_custom_fretboard,
                fretboard_editor,
                *is_new_tab,
            ))));
        }
        if ui
            .button("Export Preset List...")
            .on_hover_text("Export all saved presets (ordered by EDO) to a YAML file")
            .clicked()
        {
            apply_action = Some(DialogAction::ExportAllPresetsYaml);
        }
    });

    if let Some(status) = preset_status_snapshot {
        ui.label(
            egui::RichText::new(status)
                .size(11.5)
                .color(theme.status_ok.to_color32()),
        );
    }

    ui.separator();

    ui.horizontal_wrapped(|ui| {
        ui.label("Number of strings:");
        if ui.add(egui::DragValue::new(num_strings).range(1..=15)).changed() {
            fretboard_editor.sync_num_strings(*num_strings);
        }
        ui.separator();
        ui.label(egui::RichText::new("String Tuning Mode:").strong());
        if ui
            .selectable_label(*tuning_mode == InstrumentTuningMode::Edo, "EDO Tuning")
            .clicked()
            && *tuning_mode != InstrumentTuningMode::Edo
        {
            *tuning_mode = InstrumentTuningMode::Edo;
            for s in 0..15 {
                if crate::fretboard_editor::parse_ratio_or_cents_to_cents(&tunings_text[s])
                    .is_some()
                {
                    tunings_text[s] = tunings_name[s].clone();
                }
            }
        }
        if ui
            .selectable_label(
                *tuning_mode == InstrumentTuningMode::RatioCents,
                "Ratio / Cents (JI)",
            )
            .clicked()
            && *tuning_mode != InstrumentTuningMode::RatioCents
        {
            *tuning_mode = InstrumentTuningMode::RatioCents;
            for s in 0..15 {
                if crate::fretboard_editor::parse_ratio_or_cents_to_cents(&tunings_text[s])
                    .is_none()
                {
                    tunings_name[s] = tunings_text[s].clone();
                    tunings_text[s] = "1/1".to_string();
                    tunings_name[s] = fretboard_editor.reference_note_step.clone();
                }
            }
        }
    });

    let expand_vert = embedded && *show_custom_fretboard;
    let scroll_h = if embedded {
        (ui.available_height() - 48.0).max(260.0)
    } else {
        body_scroll_max_h
    };
    egui::ScrollArea::vertical()
        .id_salt(if embedded {
            "embedded_stringed_body_scroll"
        } else {
            "instrument_setup_stringed_body_scroll"
        })
        .max_height(scroll_h)
        .auto_shrink([false, !expand_vert])
        .show(ui, |ui| {
            if *tuning_mode == InstrumentTuningMode::Edo {
                ui.horizontal(|ui| {
                    ui.label("Equal Divisions of the Octave:");
                    ui.add(egui::DragValue::new(edo).range(1..=100));
                    if fretboard_editor.frets.is_empty() {
                        ui.label("EDO steps per fret:");
                        ui.add(egui::DragValue::new(step_multiplier).range(1..=10));
                    }
                });
            } else {
                egui::Frame::new()
                    .fill(theme.bg_highlight.to_color32())
                    .stroke(egui::Stroke::new(1.0, theme.border_subtle.to_color32()))
                    .corner_radius(egui::CornerRadius::same(6))
                    .inner_margin(egui::Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                egui::RichText::new("Reference Pitch (1/1):")
                                    .strong()
                                    .color(theme.text_primary.to_color32()),
                            );
                            ui.label("Pitch Class:");
                            let ref_valid = crate::fretboard_editor::is_valid_ups_downs_name(
                                &fretboard_editor.reference_note_step,
                            );
                            let ref_color = if ref_valid {
                                ui.visuals().text_color()
                            } else {
                                egui::Color32::RED
                            };
                            let ref_resp = ui.add(
                                egui::TextEdit::singleline(
                                    &mut fretboard_editor.reference_note_step,
                                )
                                .text_color(ref_color)
                                .desired_width(45.0)
                                .hint_text("e.g. D"),
                            );
                            if ref_resp.changed() && ref_valid {
                                for s in 0..15 {
                                    if let Some((_, cents)) =
                                        crate::fretboard_editor::parse_ratio_or_cents_to_cents(
                                            &tunings_text[s],
                                        )
                                    {
                                        tunings_name[s] =
                                            crate::fretboard_editor::recommend_53edo_name_from_reference(
                                                &fretboard_editor.reference_note_step,
                                                cents,
                                            );
                                    }
                                }
                            }
                            ui.label("Octave:");
                            ui.add(
                                egui::DragValue::new(&mut fretboard_editor.reference_note_octave)
                                    .range(-2..=8),
                            );
                            ui.label("Frequency:");
                            ui.add(
                                egui::DragValue::new(&mut fretboard_editor.reference_frequency_hz)
                                    .range(20.0..=2000.0)
                                    .speed(0.5)
                                    .suffix(" Hz"),
                            );
                        });
                    });
            }

            let edo_val = *edo as u32;
            let edo_scale = crate::edo::generate_edo_scale(edo_val);

            ui.separator();
            if *tuning_mode == InstrumentTuningMode::Edo {
                egui::Grid::new("instrument_setup_edo_grid")
                    .num_columns(4)
                    .spacing([14.0, 6.0])
                    .striped(true)
                    .show(ui, |ui| {
                        ui.label(egui::RichText::new("String Number").strong());
                        ui.label(egui::RichText::new("EDO Step").strong());
                        ui.label(egui::RichText::new("Note Name").strong());
                        ui.label(egui::RichText::new("Octave").strong());
                        ui.end_row();

                        for s in 0..*num_strings as usize {
                            ui.label(egui::RichText::new(format!("{}", s + 1)).strong());

                            let tuning_calc = crate::edo::EdoTuning::new(edo_val);
                            let mut current_step = 0;
                            let parsed_pitch = tuning_calc
                                .parse_pitch_string(&tunings_text[s], tunings_octave[s]);
                            let is_valid = parsed_pitch.is_some();

                            if let Some(pitch) = &parsed_pitch {
                                current_step = tuning_calc
                                    .pitch_to_steps(pitch)
                                    .rem_euclid(edo_val as i32);
                            }

                            let prev_step = current_step;
                            ui.add(egui::Slider::new(&mut current_step, 0..=(edo_val as i32 - 1)));
                            if current_step != prev_step {
                                tunings_text[s] = edo_scale
                                    .iter()
                                    .find(|(st, _, _, _)| *st == current_step)
                                    .map(|(_, n, _, _)| n.clone())
                                    .unwrap_or_else(|| "C".to_string());
                                tunings_name[s] = tunings_text[s].clone();
                            }

                            let text_color = if is_valid {
                                ui.visuals().text_color()
                            } else {
                                egui::Color32::RED
                            };
                            if ui
                                .add(
                                    egui::TextEdit::singleline(&mut tunings_text[s])
                                        .text_color(text_color)
                                        .desired_width(52.0),
                                )
                                .changed()
                            {
                                tunings_name[s] = tunings_text[s].clone();
                            }
                            ui.add(egui::DragValue::new(&mut tunings_octave[s]).range(-2..=9));
                            ui.end_row();
                        }
                    });
            } else {
                egui::Grid::new("instrument_setup_ratio_grid")
                    .num_columns(4)
                    .spacing([14.0, 6.0])
                    .striped(true)
                    .show(ui, |ui| {
                        ui.label(egui::RichText::new("String Number").strong());
                        ui.label(egui::RichText::new("Ratio / Cents").strong());
                        ui.label(egui::RichText::new("Note Name").strong());
                        ui.label(egui::RichText::new("Octave").strong());
                        ui.end_row();

                        for s in 0..*num_strings as usize {
                            ui.label(egui::RichText::new(format!("{}", s + 1)).strong());

                            let parsed_rc = crate::fretboard_editor::parse_ratio_or_cents_to_cents(
                                &tunings_text[s],
                            );
                            let rc_valid = parsed_rc.is_some();
                            let rc_color = if rc_valid {
                                ui.visuals().text_color()
                            } else {
                                egui::Color32::RED
                            };
                            let rc_resp = ui.add(
                                egui::TextEdit::singleline(&mut tunings_text[s])
                                    .text_color(rc_color)
                                    .desired_width(84.0)
                                    .hint_text("e.g. 4/3 or 498.0"),
                            );
                            if rc_resp.changed() {
                                if let Some((_, cents)) =
                                    crate::fretboard_editor::parse_ratio_or_cents_to_cents(
                                        &tunings_text[s],
                                    )
                                {
                                    tunings_name[s] =
                                        crate::fretboard_editor::recommend_53edo_name_from_reference(
                                            &fretboard_editor.reference_note_step,
                                            cents,
                                        );
                                }
                            }

                            let name_valid =
                                crate::fretboard_editor::is_valid_ups_downs_name(&tunings_name[s]);
                            let name_color = if name_valid {
                                ui.visuals().text_color()
                            } else {
                                egui::Color32::RED
                            };
                            ui.add(
                                egui::TextEdit::singleline(&mut tunings_name[s])
                                    .text_color(name_color)
                                    .desired_width(52.0)
                                    .hint_text("e.g. G"),
                            );

                            ui.add(egui::DragValue::new(&mut tunings_octave[s]).range(-2..=9));
                            ui.end_row();
                        }
                    });
            }

            if *show_custom_fretboard {
                ui.separator();
                ui.heading("Add Custom Frets / Fretlets");
                fretboard_editor.sync_num_strings(*num_strings);
                fretboard_editor.ui(ui);
            }
        });

    ui.separator();
    ui.horizontal_wrapped(|ui| {
        if !embedded && ui.button("Accept").clicked() {
            apply_action = Some(DialogAction::ApplyInstrumentSetup(Box::new(snapshot_form(
                *num_strings,
                *edo,
                *step_multiplier,
                *tuning_mode,
                tunings_text,
                tunings_name,
                tunings_octave,
                *show_custom_fretboard,
                fretboard_editor,
                *is_new_tab,
            ))));
            close_dialog = true;
        }
        let toggle_label = if *show_custom_fretboard {
            "Hide Custom Fretboard Editor    "
        } else {
            "Custom Fretboard Editor    "
        };
        let resp = ui.button(toggle_label).on_hover_text(
            "Pop out / collapse the visual editor for custom fretlets, Just Intonation ratios, cents, or EDO steps",
        );
        paint_directional_triangle(ui, &resp, *show_custom_fretboard);
        if resp.clicked() {
            *show_custom_fretboard = !*show_custom_fretboard;
            fretboard_editor.sync_num_strings(*num_strings);
        }
        if *show_custom_fretboard
            && !fretboard_editor.frets.is_empty()
            && ui
                .button("Revert to Standard EDO Frets")
                .on_hover_text("Clear custom frets and return to standard EDO fret spacing")
                .clicked()
        {
            fretboard_editor.frets.clear();
            fretboard_editor.selected_fret_idx = None;
            fretboard_editor.editing_badge = None;
        }
        if embedded {
            if ui.button("Reset Changes").clicked() {
                reset_embedded = true;
            }
        } else if ui.button("Cancel").clicked() {
            *is_adding_instrument = false;
            close_dialog = true;
        }
    });

    (apply_action, close_dialog, reset_embedded)
}

pub(crate) fn part_has_written_notes(part: &crate::mnx::Part) -> bool {
    part.events().any(|ev| !ev.notes.is_empty())
}

fn effective_part_tunings(part: &crate::mnx::Part) -> Vec<crate::mnx::StringTuning> {
    let n = part.num_strings() as u8;
    (1..=n)
        .filter_map(|s| {
            part.get_string_tuning(s)
                .map(|pitch| crate::mnx::StringTuning { string: s, pitch })
        })
        .collect()
}

struct ParsedInstrumentSetup {
    num_strings: u8,
    edo: u8,
    step_multiplier: u8,
    tuning_mode: InstrumentTuningMode,
    tunings: Vec<crate::mnx::StringTuning>,
    fb_state: crate::fretboard_editor::FretboardEditorState,
}

fn parse_instrument_setup_form(
    form: &InstrumentSetupForm,
) -> Result<ParsedInstrumentSetup, (String, String)> {
    let num_strings = form.num_strings;
    let edo = form.edo;
    let step_multiplier = form.step_multiplier;
    let tuning_mode = form.tuning_mode;
    let tuning_calc = crate::edo::EdoTuning::new(edo as u32);
    let mut tunings = Vec::with_capacity(num_strings as usize);

    if tuning_mode == InstrumentTuningMode::RatioCents {
        if !crate::fretboard_editor::is_valid_ups_downs_name(
            &form.fretboard_editor.reference_note_step,
        ) {
            return Err((
                "Invalid Reference Pitch".to_string(),
                "Reference pitch (1/1) must have a valid ups/downs pitch class (e.g. D, C, vE)."
                    .to_string(),
            ));
        }
        for s in 0..num_strings as usize {
            let Some((norm_step, _)) =
                crate::fretboard_editor::parse_ratio_or_cents_to_cents(&form.tunings_text[s])
            else {
                return Err((
                    "Invalid String Tuning".to_string(),
                    format!(
                        "String {} must specify a valid ratio (e.g. 4/3) or cents (e.g. 498.0).",
                        s + 1
                    ),
                ));
            };
            if !crate::fretboard_editor::is_valid_ups_downs_name(&form.tunings_name[s]) {
                return Err((
                    "Invalid Pitch Name".to_string(),
                    format!(
                        "String {} must have a valid ups/downs pitch name (e.g. G, vB).",
                        s + 1
                    ),
                ));
            }
            tunings.push(crate::mnx::StringTuning {
                string: (s + 1) as u8,
                pitch: crate::mnx::Pitch {
                    step: norm_step,
                    alter: None,
                    octave: form.tunings_octave[s],
                    ext: crate::mnx::PitchExt {
                        name: Some(form.tunings_name[s].trim().to_string()),
                    },
                },
            });
        }
    } else {
        for s in 0..num_strings as usize {
            let text = &form.tunings_text[s];
            let Some(pitch) = tuning_calc.parse_pitch_string(text, form.tunings_octave[s]) else {
                return Err((
                    "Invalid String".to_string(),
                    format!("String {} has an invalid name.", s + 1),
                ));
            };
            tunings.push(crate::mnx::StringTuning {
                string: (s + 1) as u8,
                pitch,
            });
        }
    }

    let mut fb_state = form.fretboard_editor.clone();
    fb_state.sync_num_strings(num_strings);

    Ok(ParsedInstrumentSetup {
        num_strings,
        edo,
        step_multiplier,
        tuning_mode,
        tunings,
        fb_state,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PendingSetupChangeKind {
    FretPattern,
    StringTuning,
}

fn classify_pending_setup_change(
    doc: &crate::mnx::MnxDocument,
    part_idx: usize,
    part: &crate::mnx::Part,
    parsed: &ParsedInstrumentSetup,
) -> Option<PendingSetupChangeKind> {
    let old_num_strings = part.num_strings() as u8;
    let old_edo = part.edo() as u8;
    let old_step = part.step_multiplier() as u8;
    let old_fb = crate::fretboard_editor::FretboardEditorState::from_doc_part(doc, part_idx);
    let old_tuning_mode = if part
        .ext
        .tuning
        .as_ref()
        .is_some_and(|t| t.iter().any(|st| st.pitch.is_ratio_or_cents_step()))
    {
        InstrumentTuningMode::RatioCents
    } else {
        InstrumentTuningMode::Edo
    };
    let old_tunings = effective_part_tunings(part);

    let new_is_pure_ratio_frets = !parsed.fb_state.frets.is_empty()
        && matches!(
            crate::fretboard_editor::classify_fretboard_alter_mode(
                &parsed.fb_state.frets,
                parsed.fb_state.reference_frequency_hz,
            ),
            crate::fretboard_editor::CustomFretboardAlterMode::PureRatio { .. }
        );

    if parsed.tuning_mode != old_tuning_mode
        || parsed.fb_state.frets != old_fb.frets
        || (parsed.tuning_mode == InstrumentTuningMode::Edo
            && !new_is_pure_ratio_frets
            && (parsed.edo != old_edo || parsed.step_multiplier != old_step))
    {
        return Some(PendingSetupChangeKind::FretPattern);
    }

    if parsed.num_strings != old_num_strings || parsed.tunings != old_tunings {
        return Some(PendingSetupChangeKind::StringTuning);
    }

    if parsed.tuning_mode == InstrumentTuningMode::RatioCents || !parsed.fb_state.frets.is_empty() {
        if parsed.fb_state.reference_note_step != old_fb.reference_note_step
            || parsed.fb_state.reference_note_octave != old_fb.reference_note_octave
            || (parsed.fb_state.reference_frequency_hz - old_fb.reference_frequency_hz).abs()
                > 1e-3
        {
            return Some(PendingSetupChangeKind::StringTuning);
        }
    }

    None
}

impl MnxEditorApp {
    /// Returns the SMuFL `BravuraText` note glyph (`U+ECA2`..`U+ECAD`) for a rhythmic duration base.
    pub(crate) fn duration_base_smufl_glyph(dur: &str) -> &'static str {
        match dur.to_lowercase().as_str() {
            "whole" | "1" => "\u{ECA2}",
            "half" | "1/2" => "\u{ECA3}",
            "quarter" | "4th" | "1/4" => "\u{ECA5}",
            "eighth" | "8th" | "1/8" => "\u{ECA7}",
            "16th" | "sixteenth" | "1/16" => "\u{ECA9}",
            "32nd" | "thirtysecond" | "thirty-second" | "1/32" => "\u{ECAB}",
            "64th" | "sixtyfourth" | "sixty-fourth" | "1/64" => "\u{ECAD}",
            _ => "\u{ECA7}",
        }
    }

    pub(crate) fn render_embedded_instrument_setup(
        &mut self,
        ui: &mut egui::Ui,
        body_height: f32,
    ) {
        self.sync_embedded_setup_if_needed(false);
        let Some(mut form) = self.setup_embedded_form.take() else {
            return;
        };
        let theme = self.theme.tokens.clone();
        let presets_snapshot = self.instrument_presets.clone();
        let drum_presets_snapshot = self.drum_kit_presets.clone();
        let preset_status_snapshot = self.preset_status_msg.clone();

        let mut is_adding_dummy = false;
        let mut is_perc = self.setup_embedded_is_percussion;
        let mut name_buf = self.setup_embedded_name_buf.clone();
        let mut perc_lines = self.setup_embedded_percussion_lines.clone();
        let body_scroll_max_h = (body_height - 230.0).max(200.0);

        let before_name = name_buf.clone();
        let before_perc_lines = perc_lines.clone();
        let before_num_strings = form.num_strings;
        let before_edo = form.edo;
        let before_step = form.step_multiplier;
        let before_tuning_mode = form.tuning_mode;
        let before_tunings_text = form.tunings_text.clone();
        let before_tunings_name = form.tunings_name.clone();
        let before_tunings_octave = form.tunings_octave.clone();
        let before_frets = form.fretboard_editor.frets.clone();
        let before_ref_step = form.fretboard_editor.reference_note_step.clone();
        let before_ref_oct = form.fretboard_editor.reference_note_octave;
        let before_ref_freq = form.fretboard_editor.reference_frequency_hz;

        let (action_opt, _close_ignored, reset_embedded) = render_instrument_setup_contents(
            ui,
            &theme,
            &presets_snapshot,
            &drum_presets_snapshot,
            preset_status_snapshot.as_deref(),
            &mut is_adding_dummy,
            &mut form,
            &mut is_perc,
            &mut name_buf,
            &mut perc_lines,
            false,
            true,
            body_scroll_max_h,
        );

        let name_changed = name_buf != before_name;
        let perc_lines_changed = perc_lines != before_perc_lines;
        let tuning_fields_changed = form.num_strings != before_num_strings
            || form.edo != before_edo
            || form.step_multiplier != before_step
            || form.tuning_mode != before_tuning_mode
            || form.tunings_text != before_tunings_text
            || form.tunings_name != before_tunings_name
            || form.tunings_octave != before_tunings_octave
            || form.fretboard_editor.frets != before_frets
            || form.fretboard_editor.reference_note_step != before_ref_step
            || form.fretboard_editor.reference_note_octave != before_ref_oct
            || (form.fretboard_editor.reference_frequency_hz - before_ref_freq).abs() > 1e-6;
        let live_changed = name_changed || perc_lines_changed || tuning_fields_changed;

        self.setup_embedded_is_percussion = is_perc;
        self.setup_embedded_name_buf = name_buf;
        self.setup_embedded_percussion_lines = perc_lines;
        self.setup_embedded_form = Some(form);

        if !is_perc && self.has_pending_setup_tuning_change() {
            ui.add_space(4.0);
            egui::Frame::new()
                .fill(theme.bg_highlight.to_color32())
                .corner_radius(4.0)
                .inner_margin(egui::Margin::symmetric(8, 4))
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new(
                            "Pending tuning/fret changes — existing notes will be converted when you leave Setup, switch instruments, play, save, or export.",
                        )
                        .small()
                        .color(theme.text_secondary.to_color32()),
                    );
                });
        }

        if reset_embedded {
            self.end_interactive_gesture();
            self.pending_setup_continuation = None;
            let p_idx = self.selected_part_idx;
            if let Some(orig_part) = self.setup_embedded_initial_part.clone() {
                let orig_global_tuning = self
                    .setup_embedded_initial_global_tuning
                    .clone()
                    .unwrap_or(None);
                self.mutate_doc(|doc| {
                    if let Some(slot) = doc.parts.get_mut(p_idx) {
                        *slot = orig_part.clone();
                    }
                    doc.global.ext.tuning = orig_global_tuning.clone();
                    Some(())
                });
            }
            self.sync_embedded_setup_if_needed(true);
            return;
        }

        if let Some(action) = action_opt {
            self.instrument_setup_name_buf = self.setup_embedded_name_buf.clone();
            self.instrument_setup_is_percussion = self.setup_embedded_is_percussion;
            self.instrument_setup_percussion_lines = self.setup_embedded_percussion_lines.clone();
            match &action {
                DialogAction::OpenSavePresetDialog(_)
                | DialogAction::ImportPresetsYaml(_)
                | DialogAction::OpenSaveDrumPresetDialog(_)
                | DialogAction::ImportDrumPresetsYaml(_) => {
                    self.preset_dialog_return_to_embedded = true;
                }
                _ => {}
            }
            self.execute_dialog_action(action);
        } else if live_changed {
            let p_idx = self.selected_part_idx;
            if is_perc {
                self.apply_embedded_percussion_live(p_idx);
            } else {
                if name_changed {
                    self.apply_embedded_name_only(p_idx);
                }
                if tuning_fields_changed {
                    let has_notes = self
                        .parsed_mnx
                        .as_ref()
                        .and_then(|d| d.parts.get(p_idx))
                        .is_some_and(part_has_written_notes);
                    if !has_notes {
                        self.apply_embedded_stringed_live(p_idx);
                    }
                }
            }
        }
    }

    fn apply_embedded_name_only(&mut self, part_idx: usize) {
        let name = self.setup_embedded_name_buf.trim().to_string();
        if name.is_empty() {
            return;
        }
        let changed = self.mutate_doc_interactive(|doc| {
            let Some(p) = doc.parts.get_mut(part_idx) else {
                return false;
            };
            if p.name.as_deref() == Some(name.as_str()) {
                return false;
            }
            p.name = Some(name);
            true
        });
        if changed && (self.show_yaml_panel || cfg!(test)) {
            self.ensure_yaml_synced();
            self.refresh_cached_event_ranges();
        }
    }

    pub(crate) fn has_pending_setup_tuning_change(&self) -> bool {
        if self.view_mode != ViewMode::Setup || self.setup_embedded_is_percussion {
            return false;
        }
        let p_idx = self.selected_part_idx;
        if self.setup_embedded_part_idx != Some(p_idx) {
            return false;
        }
        let (Some(doc), Some(form)) = (self.parsed_mnx.as_ref(), self.setup_embedded_form.as_ref())
        else {
            return false;
        };
        let Some(part) = doc.parts.get(p_idx) else {
            return false;
        };
        if !part_has_written_notes(part) {
            return false;
        }
        match parse_instrument_setup_form(form) {
            Ok(parsed) => classify_pending_setup_change(doc, p_idx, part, &parsed).is_some(),
            Err(_) => true,
        }
    }

    /// Checks for staged tuning/EDO/custom-fretboard edits in Setup Mode before executing
    /// `continuation`. Returns `true` if the caller may proceed immediately, or `false` if a
    /// confirmation/validation dialog was opened (and `continuation` will be resumed on confirm).
    pub(crate) fn guard_setup_tuning_change(&mut self, continuation: SetupExitContinuation) -> bool {
        if self.view_mode != ViewMode::Setup || self.setup_embedded_is_percussion {
            return true;
        }
        if matches!(
            self.active_dialog,
            ActiveDialog::ConfirmEdoChange { .. } | ActiveDialog::ConfirmTuningChange { .. }
        ) {
            return false;
        }
        let p_idx = self.selected_part_idx;
        if self.setup_embedded_part_idx != Some(p_idx) {
            return true;
        }
        let Some(form) = self.setup_embedded_form.as_ref().cloned() else {
            return true;
        };
        let (parsed, change_kind, has_notes) = {
            let Some(doc) = self.parsed_mnx.as_ref() else {
                return true;
            };
            let Some(part) = doc.parts.get(p_idx) else {
                return true;
            };
            let parsed = match parse_instrument_setup_form(&form) {
                Ok(p) => p,
                Err((title, text)) => {
                    self.active_dialog = ActiveDialog::Message { title, text };
                    return false;
                }
            };
            let Some(kind) = classify_pending_setup_change(doc, p_idx, part, &parsed) else {
                return true;
            };
            (parsed, kind, part_has_written_notes(part))
        };

        if !has_notes {
            self.apply_embedded_stringed_live(p_idx);
            self.sync_embedded_setup_if_needed(true);
            return true;
        }

        self.end_interactive_gesture();
        self.apply_embedded_name_only(p_idx);
        self.instrument_setup_name_buf = self.setup_embedded_name_buf.clone();
        self.pending_setup_continuation = Some(continuation);

        self.active_dialog = match change_kind {
            PendingSetupChangeKind::FretPattern => ActiveDialog::ConfirmEdoChange {
                new_num_strings: parsed.num_strings,
                new_edo: parsed.edo,
                new_step_multiplier: parsed.step_multiplier,
                new_tunings: parsed.tunings,
                tuning_mode: parsed.tuning_mode,
                custom_fretboard: Some(parsed.fb_state),
            },
            PendingSetupChangeKind::StringTuning => ActiveDialog::ConfirmTuningChange {
                new_num_strings: parsed.num_strings,
                new_edo: parsed.edo,
                new_step_multiplier: parsed.step_multiplier,
                new_tunings: parsed.tunings,
                tuning_mode: parsed.tuning_mode,
                custom_fretboard: Some(parsed.fb_state),
            },
        };
        false
    }

    fn run_pending_setup_continuation(&mut self) {
        let Some(cont) = self.pending_setup_continuation.take() else {
            return;
        };
        match cont {
            SetupExitContinuation::SwitchViewMode(mode) => {
                self.stop_sync_test();
                self.view_mode = mode;
            }
            SetupExitContinuation::SelectPart(idx) => {
                let max_idx = self
                    .parsed_mnx
                    .as_ref()
                    .map(|d| d.parts.len().saturating_sub(1))
                    .unwrap_or(0);
                self.stop_sync_test();
                self.select_part(idx.min(max_idx));
                self.sync_embedded_setup_if_needed(true);
            }
            SetupExitContinuation::OpenSynthLabForPart(idx) => {
                let max_idx = self
                    .parsed_mnx
                    .as_ref()
                    .map(|d| d.parts.len().saturating_sub(1))
                    .unwrap_or(0);
                let p = idx.min(max_idx);
                self.stop_sync_test();
                self.select_part(p);
                self.sync_embedded_setup_if_needed(true);
                self.synth_lab.open = true;
                self.synth_lab.target_part_idx = p;
                let preset = self.get_part_synth_preset(p);
                self.synth_lab.preset = preset.clone();
                self.synth_lab.profile = preset.body_params.profile_base;
                let _ = self.ensure_synth_engine();
            }
            SetupExitContinuation::OpenMidiInspectorForPart(idx) => {
                let max_idx = self
                    .parsed_mnx
                    .as_ref()
                    .map(|d| d.parts.len().saturating_sub(1))
                    .unwrap_or(0);
                let p = idx.min(max_idx);
                self.stop_sync_test();
                self.select_part(p);
                self.sync_embedded_setup_if_needed(true);
                self.show_yaml_panel = true;
                self.inspector_tab = InspectorTab::Midi;
                self.string_channel_dialog_part_idx = p;
            }
            SetupExitContinuation::Play {
                start_from_selected,
                current_part_only,
            } => {
                self.start_midi_playback_with_options(start_from_selected, current_part_only);
            }
            SetupExitContinuation::Save => {
                self.save_file();
            }
            SetupExitContinuation::SaveAs => {
                self.save_as_file();
            }
            SetupExitContinuation::ExportPdf => {
                self.export_pdf_file();
            }
            SetupExitContinuation::ExportAllPartsPdf => {
                self.export_all_parts_pdf_files();
            }
            SetupExitContinuation::ExportMnx => {
                self.export_mnx_file();
            }
            SetupExitContinuation::OpenWavExport => {
                self.open_wav_export_dialog();
            }
        }
    }

    fn apply_embedded_percussion_live(&mut self, part_idx: usize) {
        let name = self.setup_embedded_name_buf.trim().to_string();
        let lines = self.setup_embedded_percussion_lines.clone();
        let (kit, id_remap) = crate::presets::line_configs_to_kit_with_id_map(&lines);
        if self.mutate_doc_interactive(|doc| {
            let Some(part) = doc.parts.get_mut(part_idx) else {
                return false;
            };
            if !name.is_empty() {
                part.name = Some(name);
            }
            part.kit = Some(kit.clone());
            part.ext.tuning = None;
            part.ext.micro_fret_divisions = None;
            part.ext.fret_step_multiplier = None;
            part.ext.custom_frets = None;
            if part.ext.midi_channel.is_none() {
                part.ext.midi_channel = Some(10);
            }
            for ev in part.events_mut() {
                ev.notes.clear();
                for kn in &mut ev.kit_notes {
                    if let Some(new_id) = id_remap.get(&kn.kit_component) {
                        kn.kit_component = new_id.clone();
                    }
                }
                let mut seen = std::collections::HashSet::new();
                ev.kit_notes.retain(|kn| {
                    kit.contains_key(&kn.kit_component) && seen.insert(kn.kit_component.clone())
                });
            }
            true
        }) && (self.show_yaml_panel || cfg!(test))
        {
            self.ensure_yaml_synced();
            self.refresh_cached_event_ranges();
        }
    }

    fn apply_embedded_stringed_live(&mut self, part_idx: usize) {
        let Some(form) = self.setup_embedded_form.as_ref().cloned() else {
            return;
        };
        let num_strings = form.num_strings;
        let edo = form.edo;
        let step_multiplier = form.step_multiplier;
        let tuning_mode = form.tuning_mode;
        let name = self.setup_embedded_name_buf.trim().to_string();
        let tuning_calc = crate::edo::EdoTuning::new(edo as u32);
        let mut tunings = Vec::with_capacity(num_strings as usize);

        if tuning_mode == InstrumentTuningMode::RatioCents {
            if !crate::fretboard_editor::is_valid_ups_downs_name(
                &form.fretboard_editor.reference_note_step,
            ) {
                return;
            }
            for s in 0..num_strings as usize {
                let Some((norm_step, _)) =
                    crate::fretboard_editor::parse_ratio_or_cents_to_cents(&form.tunings_text[s])
                else {
                    return;
                };
                if !crate::fretboard_editor::is_valid_ups_downs_name(&form.tunings_name[s]) {
                    return;
                }
                tunings.push(crate::mnx::StringTuning {
                    string: (s + 1) as u8,
                    pitch: crate::mnx::Pitch {
                        step: norm_step,
                        alter: None,
                        octave: form.tunings_octave[s],
                        ext: crate::mnx::PitchExt {
                            name: Some(form.tunings_name[s].trim().to_string()),
                        },
                    },
                });
            }
        } else {
            for s in 0..num_strings as usize {
                let Some(pitch) =
                    tuning_calc.parse_pitch_string(&form.tunings_text[s], form.tunings_octave[s])
                else {
                    return;
                };
                tunings.push(crate::mnx::StringTuning {
                    string: (s + 1) as u8,
                    pitch,
                });
            }
        }

        let mut fb_state = form.fretboard_editor;
        fb_state.sync_num_strings(num_strings);

        if let Some(s) = self.editing_string {
            if s > num_strings {
                self.editing_string = Some(num_strings.max(1));
            }
        }

        let changed = self.mutate_doc_interactive(|doc| {
            let Some(p) = doc.parts.get_mut(part_idx) else {
                return false;
            };
            if !name.is_empty() {
                p.name = Some(name);
            }
            p.ext.tuning = Some(tunings);

            if !fb_state.frets.is_empty() {
                let alter_mode = crate::fretboard_editor::classify_fretboard_alter_mode(
                    &fb_state.frets,
                    fb_state.reference_frequency_hz,
                );
                p.ext.custom_frets = Some(fb_state.frets.clone());
                if tuning_mode == InstrumentTuningMode::RatioCents
                    || matches!(
                        alter_mode,
                        crate::fretboard_editor::CustomFretboardAlterMode::PureRatio { .. }
                    )
                {
                    p.ext.micro_fret_divisions = None;
                    p.ext.fret_step_multiplier = None;
                } else {
                    p.ext.micro_fret_divisions = Some(edo);
                    p.ext.fret_step_multiplier = Some(step_multiplier);
                }
            } else {
                p.ext.custom_frets = None;
                if tuning_mode == InstrumentTuningMode::RatioCents {
                    p.ext.micro_fret_divisions = None;
                    p.ext.fret_step_multiplier = None;
                } else {
                    p.ext.micro_fret_divisions = Some(edo);
                    p.ext.fret_step_multiplier = Some(step_multiplier);
                }
            }

            let any_ratio_or_cents = tuning_mode == InstrumentTuningMode::RatioCents
                || (!fb_state.frets.is_empty()
                    && matches!(
                        crate::fretboard_editor::classify_fretboard_alter_mode(
                            &fb_state.frets,
                            fb_state.reference_frequency_hz,
                        ),
                        crate::fretboard_editor::CustomFretboardAlterMode::PureRatio { .. }
                    ));
            if any_ratio_or_cents {
                doc.global.ext.tuning = Some(crate::mnx::GlobalTuningExt {
                    reference_note: Some(crate::mnx::ReferenceNoteSpec {
                        pitch: crate::mnx::Pitch {
                            step: fb_state.reference_note_step.clone(),
                            alter: None,
                            octave: fb_state.reference_note_octave,
                            ext: crate::mnx::PitchExt::default(),
                        },
                        frequency_hz: fb_state.reference_frequency_hz,
                    }),
                });
            }

            let part_clone = doc.parts[part_idx].clone();
            let ref_note = doc
                .global
                .ext
                .tuning
                .as_ref()
                .and_then(|t| t.reference_note.as_ref())
                .cloned();

            fn resync_items(
                items: &mut [crate::mnx::SequenceItem],
                part_clone: &crate::mnx::Part,
                num_strings: u8,
                ref_note: Option<&crate::mnx::ReferenceNoteSpec>,
            ) {
                for item in items {
                    match item {
                        crate::mnx::SequenceItem::Event(ev) => {
                            ev.notes.retain(|n| n.string.is_none_or(|s| s <= num_strings));
                            for note in &mut ev.notes {
                                if let Some(string) = note.string {
                                    if let Some(f) = note.effective_fret() {
                                        if let Some(new_pitch) =
                                            crate::yaml_editor::calculate_pitch_for_string_decimal_fret_with_ref(
                                                part_clone, string, f, ref_note,
                                            )
                                        {
                                            note.pitch = new_pitch;
                                        }
                                    }
                                }
                            }
                        }
                        crate::mnx::SequenceItem::Tuplet(tup) => {
                            resync_items(&mut tup.content, part_clone, num_strings, ref_note);
                        }
                        crate::mnx::SequenceItem::Grace(g) => {
                            resync_items(&mut g.content, part_clone, num_strings, ref_note);
                        }
                    }
                }
            }

            for m in &mut doc.parts[part_idx].measures {
                for seq in &mut m.sequences {
                    resync_items(&mut seq.content, &part_clone, num_strings, ref_note.as_ref());
                }
            }
            true
        });

        if changed && (self.show_yaml_panel || cfg!(test)) {
            self.ensure_yaml_synced();
            self.refresh_cached_event_ranges();
        }
    }

    #[cfg(test)]
    pub(crate) fn apply_embedded_setup_changes_for_test(&mut self) {
        let p_idx = self.selected_part_idx;
        if self.setup_embedded_is_percussion {
            self.apply_embedded_percussion_live(p_idx);
        } else {
            self.apply_embedded_stringed_live(p_idx);
        }
    }

    pub(crate) fn render_dialogs(&mut self, ctx: &egui::Context) {

        let mut close_dialog = false;
        let mut apply_action = None;
        let mut lyric_action: Option<(usize, usize, String, Option<String>, Option<bool>)> = None;
        let mut lyric_advance: Option<(usize, usize, bool)> = None;

        match &mut self.active_dialog {
            ActiveDialog::None => {}
            ActiveDialog::StartupPrompt => {
                egui::Window::new("Welcome to guitab")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                    .default_width(380.0)
                    .show(ctx, |ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(10.0, 10.0);
                        ui.vertical_centered(|ui| {
                            ui.heading(egui::RichText::new("guitab").size(22.0).strong());
                            ui.label(
                                egui::RichText::new("Microtonal Tablature & Notation Editor")
                                    .color(self.theme.tokens.text_secondary.to_color32()),
                            );
                            ui.add_space(8.0);
                            ui.label("No tab file is currently loaded. What would you like to do?");
                            ui.add_space(12.0);

                            let btn_size = egui::vec2(240.0, 36.0);
                            if ui
                                .add_sized(
                                    btn_size,
                                    egui::Button::new(
                                        egui::RichText::new("➕  Create a New Tab").size(14.0).strong(),
                                    ),
                                )
                                .clicked()
                            {
                                apply_action = Some(DialogAction::StartupNewTab);
                                close_dialog = true;
                            }

                            if ui
                                .add_sized(
                                    btn_size,
                                    egui::Button::new(
                                        egui::RichText::new("📂  Open a Tab File...").size(14.0).strong(),
                                    ),
                                )
                                .clicked()
                            {
                                apply_action = Some(DialogAction::StartupOpenFile);
                                close_dialog = true;
                            }

                            ui.add_space(8.0);
                            let esc_pressed = ui.input(|i| i.key_pressed(egui::Key::Escape));
                            if ui.button(egui::RichText::new("Dismiss").size(11.0)).clicked() || esc_pressed {
                                close_dialog = true;
                            }
                        });
                    });
            }
            ActiveDialog::Manual => {
                egui::Window::new("User Manual")
                    .collapsible(false)
                    .resizable(true)
                    .default_width(480.0)
                    .show(ctx, |ui| {
                        ui.heading("guitab — Manual");
                        ui.separator();
                        ui.label("Documentation placeholder — full user manual coming soon.");
                        ui.add_space(8.0);
                        ui.label(egui::RichText::new("Quick Shortcuts:").strong());
                        ui.label("• Arrow Keys: Move across events and strings");
                        ui.label("• Enter / Number Keys: Edit fret on selected string");
                        ui.label("• 2–8: Set note duration (64th to Whole)");
                        ui.label("• . (Period): Toggle dotted duration");
                        ui.label("• R: Convert event to rest");
                        ui.label("• Shift+L: Open lyric syllable editor");
                        ui.label("• P / Shift+P: Play · Space: Stop");
                        ui.add_space(12.0);
                        let esc_pressed = ui.input(|i| i.key_pressed(egui::Key::Escape));
                        if ui.button("Close").clicked() || esc_pressed {
                            close_dialog = true;
                        }
                    });
            }
            ActiveDialog::About => {
                egui::Window::new("About")
                    .collapsible(false)
                    .resizable(false)
                    .default_width(360.0)
                    .show(ctx, |ui| {
                        ui.heading("guitab");
                        ui.label(format!("Version {}", env!("CARGO_PKG_VERSION")));
                        ui.separator();
                        ui.label(
                            "A microtonal-ready guitar & fretted instrument tablature editor built on the W3C MNX specification with YAML editing, MPE/multi-channel MIDI playback, and PDF/MNX export.",
                        );
                        ui.add_space(12.0);
                        let esc_pressed = ui.input(|i| i.key_pressed(egui::Key::Escape));
                        if ui.button("Close").clicked() || esc_pressed {
                            close_dialog = true;
                        }
                    });
            }
            ActiveDialog::InsertEnding {
                start_m,
                end_m,
                times_str,
            } => {
                let start_m_val = *start_m;
                let end_m_val = *end_m;

                let has_existing_ending = self.parsed_mnx.as_ref()
                    .and_then(|doc| doc.global.measures.get(start_m_val))
                    .map(|gm| gm.ending.is_some())
                    .unwrap_or(false);

                egui::Window::new(if has_existing_ending { "Edit Ending" } else { "Insert Ending" })
                    .collapsible(false)
                    .resizable(false)
                    .show(ctx, |ui| {
                        ui.label("How many times will this ending be played?");
                        ui.add(egui::TextEdit::singleline(times_str).desired_width(60.0));

                        let parsed_times = times_str.trim().parse::<u32>();
                        let is_valid = match parsed_times {
                            Ok(t) => t >= 1 && t <= 15,
                            Err(_) => false,
                        };

                        ui.horizontal(|ui| {
                            let ok_btn = ui.add_enabled(is_valid, egui::Button::new("OK"));
                            let enter_pressed = ui.input(|i| i.key_pressed(egui::Key::Enter));
                            if (ok_btn.clicked() || enter_pressed) && is_valid {
                                let times = parsed_times.unwrap();
                                apply_action = Some(DialogAction::InsertEnding {
                                    start_m: start_m_val,
                                    end_m: end_m_val,
                                    times,
                                });
                                close_dialog = true;
                            }
                            if has_existing_ending {
                                if ui.button("Remove").clicked() {
                                    apply_action = Some(DialogAction::RemoveEnding {
                                        start_m: start_m_val,
                                    });
                                    close_dialog = true;
                                }
                            }
                            if ui.button("Cancel").clicked()
                                || ui.input(|i| i.key_pressed(egui::Key::Escape))
                            {
                                close_dialog = true;
                            }
                        });
                    });
            }
            ActiveDialog::InsertTempo {
                bpm_str,
                duration_value,
                dots,
                event_idx,
                existing_tempo,
            } => {
                let mut close_dialog = false;
                
                let event_idx_val = *event_idx;
                let dots_val = *dots;
                let existing_val = *existing_tempo;
                let title = if existing_val.is_some() { "Edit Tempo" } else { "Insert Tempo" };

                egui::Window::new(title)
                    .collapsible(false)
                    .resizable(false)
                    .show(ctx, |ui| {
                        ui.horizontal(|ui| {
                            egui::ComboBox::from_id_salt("tempo_dur")
                                .width(40.0)
                                .selected_text(
                                    egui::RichText::new(match duration_value.as_str() {
                                        "eighth" => "\u{ECA7}",
                                        "16th" | "sixteenth" => "\u{ECA9}",
                                        _ => "\u{ECA5}",
                                    })
                                    .family(egui::FontFamily::Name("BravuraText".into()))
                                    .size(20.0)
                                )
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(duration_value, "quarter".to_string(), egui::RichText::new("\u{ECA5}").family(egui::FontFamily::Name("BravuraText".into())).size(20.0));
                                    ui.selectable_value(duration_value, "eighth".to_string(), egui::RichText::new("\u{ECA7}").family(egui::FontFamily::Name("BravuraText".into())).size(20.0));
                                    ui.selectable_value(duration_value, "16th".to_string(), egui::RichText::new("\u{ECA9}").family(egui::FontFamily::Name("BravuraText".into())).size(20.0));
                                });
                                
                            let mut is_dotted = *dots > 0;
                            if ui.checkbox(&mut is_dotted, "Dotted").changed() {
                                *dots = if is_dotted { 1 } else { 0 };
                            }

                            ui.label("=");

                            ui.add(
                                egui::TextEdit::singleline(bpm_str)
                                    .desired_width(40.0)
                            );
                        });

                        ui.horizontal(|ui| {
                            let action_btn_text = if existing_val.is_some() { "Update" } else { "Insert" };
                            if ui.button(action_btn_text).clicked() {
                                if let Ok(bpm) = bpm_str.parse::<f64>() {
                                    apply_action = Some(DialogAction::InsertTempo {
                                        bpm,
                                        duration_value: duration_value.clone(),
                                        dots: dots_val,
                                        event_idx: event_idx_val,
                                    });
                                    close_dialog = true;
                                }
                            }
                            if let Some((m_idx, t_idx)) = existing_val {
                                if ui.button("Remove Tempo").clicked() {
                                    apply_action = Some(DialogAction::RemoveTempo {
                                        measure_idx: m_idx,
                                        tempo_idx: t_idx,
                                    });
                                    close_dialog = true;
                                }
                            }
                            if ui.button("Cancel").clicked() {
                                self.is_adding_instrument_in_dialog = false;
                                close_dialog = true;
                            }
                        });
                    });

                if close_dialog {
                    self.active_dialog = ActiveDialog::None;
                }
            }


            ActiveDialog::InsertTempoChange {
                event_idx,
                start_bpm,
                ending_tempo,
                duration_beats,
                curve_editor,
                existing_target_id,
            } => {
                let mut close_dialog = false;
                let event_idx_val = *event_idx;
                let start_bpm_val = *start_bpm;

                egui::Window::new("Insert Ritardando / Accelerando")
                    .collapsible(false)
                    .resizable(false)
                    .show(ctx, |ui| {
                        let theme = crate::gui::theme::UiThemeTokens::from_ui(ui);
                        ui.label(
                            egui::RichText::new(format!("Current Tempo: {:.0} BPM", start_bpm_val))
                                .color(theme.text_secondary.to_color32()),
                        );
                        ui.horizontal(|ui| {
                            ui.label("Ending Tempo:");
                            let response = ui.text_edit_singleline(ending_tempo);
                            if response.changed() {
                                if let Ok(bpm) = ending_tempo.trim().parse::<f64>() {
                                    if (bpm - start_bpm_val).abs() >= 0.05 {
                                        let rect = curve_editor.last_rect.unwrap_or(
                                            egui::Rect::from_min_size(
                                                egui::pos2(0.0, 0.0),
                                                egui::vec2(100.0, 100.0),
                                            ),
                                        );
                                        if bpm > start_bpm_val {
                                            let top_right = rect.right_top();
                                            let bottom_left = rect.left_bottom();
                                            let delta = top_right - bottom_left;
                                            curve_editor.nodes = vec![
                                                crate::curve_editor::CurveNode {
                                                    anchor: bottom_left,
                                                    left_handle: bottom_left,
                                                    right_handle: bottom_left + delta * 0.33,
                                                },
                                                crate::curve_editor::CurveNode {
                                                    anchor: top_right,
                                                    left_handle: bottom_left + delta * 0.66,
                                                    right_handle: top_right,
                                                },
                                            ];
                                        } else {
                                            let top_left = rect.left_top();
                                            let bottom_right = rect.right_bottom();
                                            let delta = bottom_right - top_left;
                                            curve_editor.nodes = vec![
                                                crate::curve_editor::CurveNode {
                                                    anchor: top_left,
                                                    left_handle: top_left,
                                                    right_handle: top_left + delta * 0.33,
                                                },
                                                crate::curve_editor::CurveNode {
                                                    anchor: bottom_right,
                                                    left_handle: top_left + delta * 0.66,
                                                    right_handle: bottom_right,
                                                },
                                            ];
                                        }
                                    }
                                }
                            }
                        });

                        ui.horizontal(|ui| {
                            ui.label("Duration (in beats):");
                            ui.text_edit_singleline(duration_beats);
                        });

                        let parsed_end_bpm = ending_tempo.trim().parse::<f64>().ok();
                        let parsed_dur = duration_beats.trim().parse::<f64>().ok();
                        let same_as_current =
                            parsed_end_bpm.is_some_and(|b| (b - start_bpm_val).abs() < 0.05);
                        let can_ok = parsed_end_bpm.is_some_and(|b| b > 0.0 && !same_as_current)
                            && parsed_dur.is_some_and(|d| d > 0.0);

                        if same_as_current {
                            ui.label(
                                egui::RichText::new("Set new target BPM")
                                    .color(theme.status_warn.to_color32())
                                    .strong(),
                            );
                        }

                        ui.label("Tempo Curve:");
                        let rect =
                            egui::Rect::from_min_size(ui.cursor().min, egui::vec2(300.0, 150.0));
                        curve_editor.ui_with_mode(
                            ui,
                            rect,
                            crate::curve_editor::CurveGridMode::Tempo {
                                start_bpm: start_bpm_val,
                                end_bpm: parsed_end_bpm.unwrap_or(start_bpm_val),
                            },
                        );
                        ui.label(
                            egui::RichText::new(
                                "Double-click curve to add a point · Double-click a point to remove it",
                            )
                            .size(10.5)
                            .color(ui.visuals().weak_text_color()),
                        );
                        ui.add_space(6.0);

                        ui.horizontal(|ui| {
                            let ok_resp = ui.add_enabled(can_ok, egui::Button::new("OK"));
                            if ok_resp.clicked()
                                || (can_ok && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                            {
                                if let (Some(end_bpm), Some(dur_beats)) =
                                    (parsed_end_bpm, parsed_dur)
                                {
                                    let bend_str = curve_editor.to_svg_path_normalized();
                                    apply_action = Some(DialogAction::InsertTempoChange {
                                        event_idx: event_idx_val,
                                        end_bpm,
                                        dur_beats,
                                        bend_str,
                                        existing_target_id: existing_target_id.clone(),
                                    });
                                    close_dialog = true;
                                }
                            }
                            if let Some(tid) = existing_target_id {
                                if ui.button("Remove rit/accel").clicked() {
                                    apply_action = Some(DialogAction::RemoveTempoChange {
                                        target_id: tid.clone(),
                                    });
                                    close_dialog = true;
                                }
                            }
                            if ui.button("Cancel").clicked()
                                || ui.input(|i| i.key_pressed(egui::Key::Escape))
                            {
                                close_dialog = true;
                            }
                        });
                    });

                if close_dialog {
                    self.active_dialog = ActiveDialog::None;
                }
            }

            ActiveDialog::ConfirmDiscardChanges { target } => {
                let target = *target;
                egui::Window::new("Discard changes?")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                    .show(ctx, |ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                        ui.label("You have unsaved changes. What would you like to do?");
                        ui.separator();
                        ui.horizontal(|ui| {
                            if ui.button("Save").clicked() {
                                apply_action = Some(DialogAction::DiscardChangesSave { target });
                                close_dialog = true;
                            }
                            if ui.button("Save As").clicked() {
                                apply_action = Some(DialogAction::DiscardChangesSaveAs { target });
                                close_dialog = true;
                            }
                            if ui.button("Discard Changes").clicked() {
                                apply_action = Some(DialogAction::DiscardChangesProceed { target });
                                close_dialog = true;
                            }
                            if ui.button("Cancel").clicked() {
                                self.is_adding_instrument_in_dialog = false;
                                close_dialog = true;
                            }
                        });
                    });
            }

            ActiveDialog::ScoreInfo { title, subtitle, composer } => {
                egui::Window::new("Score Information")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                    .show(ctx, |ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                        egui::Grid::new("score_info_grid").num_columns(2).show(ui, |ui| {
                            ui.label("Title:");
                            ui.text_edit_singleline(title);
                            ui.end_row();

                            ui.label("Subtitle:");
                            ui.text_edit_singleline(subtitle);
                            ui.end_row();

                            ui.label("Composer:");
                            ui.text_edit_singleline(composer);
                            ui.end_row();
                        });
                        ui.separator();
                        ui.horizontal(|ui| {
                            if ui.button("Ok").clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                apply_action = Some(DialogAction::ApplyScoreInfo {
                                    title: title.clone(),
                                    subtitle: subtitle.clone(),
                                    composer: composer.clone(),
                                });
                                close_dialog = true;
                            }
                            if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                                close_dialog = true;
                            }
                        });
                    });
            }
            ActiveDialog::PageSetup {
                page_size,
                orientation,
                margin_top,
                margin_bottom,
                margin_left,
                margin_right,
                use_mm,
            } => {
                let mut window_open = true;
                egui::Window::new("Page Setup")
                    .open(&mut window_open)
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                    .show(ctx, |ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);

                        egui::Grid::new("page_setup_options_grid")
                            .num_columns(2)
                            .spacing([12.0, 8.0])
                            .show(ui, |ui| {
                                ui.label(egui::RichText::new("Page Size:").strong());
                                ui.horizontal(|ui| {
                                    if ui
                                        .selectable_label(
                                            !page_size.eq_ignore_ascii_case("a4"),
                                            "Letter (8.5 × 11 in)",
                                        )
                                        .clicked()
                                    {
                                        *page_size = "letter".to_string();
                                    }
                                    if ui
                                        .selectable_label(
                                            page_size.eq_ignore_ascii_case("a4"),
                                            "A4 (210 × 297 mm)",
                                        )
                                        .clicked()
                                    {
                                        *page_size = "a4".to_string();
                                    }
                                });
                                ui.end_row();

                                ui.label(egui::RichText::new("Orientation:").strong());
                                ui.horizontal(|ui| {
                                    if ui
                                        .selectable_label(
                                            !orientation.eq_ignore_ascii_case("landscape"),
                                            "Portrait",
                                        )
                                        .clicked()
                                    {
                                        *orientation = "portrait".to_string();
                                    }
                                    if ui
                                        .selectable_label(
                                            orientation.eq_ignore_ascii_case("landscape"),
                                            "Landscape",
                                        )
                                        .clicked()
                                    {
                                        *orientation = "landscape".to_string();
                                    }
                                });
                                ui.end_row();

                                ui.label(egui::RichText::new("Margin Units:").strong());
                                ui.horizontal(|ui| {
                                    if ui.selectable_label(!*use_mm, "Inches (in)").clicked() {
                                        *use_mm = false;
                                    }
                                    if ui.selectable_label(*use_mm, "Millimeters (mm)").clicked() {
                                        *use_mm = true;
                                    }
                                });
                                ui.end_row();
                            });

                        ui.separator();
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("Margins").strong());
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.small_button("Reset Defaults").clicked() {
                                    let def = crate::mnx::PageMargins::default();
                                    *margin_top = def.top;
                                    *margin_bottom = def.bottom;
                                    *margin_left = def.left;
                                    *margin_right = def.right;
                                }
                            });
                        });

                        let margin_drag = |ui: &mut egui::Ui, val_px: &mut f32, in_mm: bool| {
                            let factor = if in_mm { 25.4_f32 / 96.0_f32 } else { 1.0_f32 / 96.0_f32 };
                            let mut disp = (*val_px * factor) as f64;
                            let (min_u, max_u, speed, suffix, decimals) = if in_mm {
                                (4.0_f64, 76.2_f64, 0.4_f64, " mm", 1usize)
                            } else {
                                (0.15_f64, 3.0_f64, 0.015_f64, " in", 2usize)
                            };
                            if ui
                                .add(
                                    egui::DragValue::new(&mut disp)
                                        .range(min_u..=max_u)
                                        .speed(speed)
                                        .fixed_decimals(decimals)
                                        .suffix(suffix),
                                )
                                .changed()
                            {
                                *val_px = (disp as f32 / factor).clamp(14.4, 288.0);
                            }
                        };

                        let theme = crate::gui::theme::UiThemeTokens::from_ui(ui);
                        let (pw_px, ph_px) = {
                            let is_a4 = page_size.eq_ignore_ascii_case("a4");
                            let (w, h) = if is_a4 {
                                (793.7_f32, 1122.5_f32)
                            } else {
                                (816.0_f32, 1056.0_f32)
                            };
                            if orientation.eq_ignore_ascii_case("landscape") {
                                (h, w)
                            } else {
                                (w, h)
                            }
                        };

                        // Compass (North / West-East / South) layout for margins
                        ui.vertical_centered(|ui| {
                            // North: Top
                            ui.allocate_ui_with_layout(
                                egui::vec2(140.0, 22.0),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.label("Top:");
                                    margin_drag(ui, margin_top, *use_mm);
                                },
                            );
                        });
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            // West: Left
                            ui.vertical(|ui| {
                                ui.add_space(24.0);
                                ui.horizontal(|ui| {
                                    ui.label("Left:");
                                    margin_drag(ui, margin_left, *use_mm);
                                });
                            });
                            ui.add_space(8.0);
                            // Center: miniature Portrait / Landscape page preview
                            let box_size = egui::vec2(76.0, 72.0);
                            let (preview_rect, _) =
                                ui.allocate_exact_size(box_size, egui::Sense::hover());
                            let painter = ui.painter();
                            let scale = (62.0 / pw_px).min(62.0 / ph_px);
                            let draw_w = pw_px * scale;
                            let draw_h = ph_px * scale;
                            let page_rect = egui::Rect::from_center_size(
                                preview_rect.center(),
                                egui::vec2(draw_w, draw_h),
                            );
                            painter.rect_filled(page_rect, 2.0, theme.bg_canvas.to_color32());
                            painter.rect_stroke(
                                page_rect,
                                2.0,
                                egui::Stroke::new(1.5, theme.border_strong.to_color32()),
                                egui::StrokeKind::Outside,
                            );
                            let ml = (*margin_left * scale).clamp(2.0, draw_w * 0.42);
                            let mr = (*margin_right * scale).clamp(2.0, draw_w * 0.42);
                            let mt = (*margin_top * scale).clamp(2.0, draw_h * 0.42);
                            let mb = (*margin_bottom * scale).clamp(2.0, draw_h * 0.42);
                            if page_rect.min.x + ml < page_rect.max.x - mr
                                && page_rect.min.y + mt < page_rect.max.y - mb
                            {
                                let inner_rect = egui::Rect::from_min_max(
                                    egui::pos2(page_rect.min.x + ml, page_rect.min.y + mt),
                                    egui::pos2(page_rect.max.x - mr, page_rect.max.y - mb),
                                );
                                painter.rect_filled(
                                    inner_rect,
                                    1.0,
                                    theme.accent_royal.with_alpha(28).to_color32(),
                                );
                                painter.rect_stroke(
                                    inner_rect,
                                    1.0,
                                    egui::Stroke::new(
                                        1.0,
                                        theme.accent_royal.with_alpha(180).to_color32(),
                                    ),
                                    egui::StrokeKind::Inside,
                                );
                            }
                            ui.add_space(8.0);
                            // East: Right
                            ui.vertical(|ui| {
                                ui.add_space(24.0);
                                ui.horizontal(|ui| {
                                    ui.label("Right:");
                                    margin_drag(ui, margin_right, *use_mm);
                                });
                            });
                        });
                        ui.add_space(4.0);
                        ui.vertical_centered(|ui| {
                            // South: Bottom
                            ui.allocate_ui_with_layout(
                                egui::vec2(160.0, 22.0),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.label("Bottom:");
                                    margin_drag(ui, margin_bottom, *use_mm);
                                },
                            );
                        });

                        ui.separator();
                        ui.horizontal(|ui| {
                            if ui.button("Accept").clicked()
                                || ui.input(|i| i.key_pressed(egui::Key::Enter))
                            {
                                apply_action = Some(DialogAction::ApplyPageSetup {
                                    page_size: page_size.clone(),
                                    orientation: orientation.clone(),
                                    margins: crate::mnx::PageMargins {
                                        top: *margin_top,
                                        bottom: *margin_bottom,
                                        left: *margin_left,
                                        right: *margin_right,
                                    },
                                });
                                close_dialog = true;
                            }
                            if ui.button("Cancel").clicked()
                                || ui.input(|i| i.key_pressed(egui::Key::Escape))
                            {
                                close_dialog = true;
                            }
                        });
                    });
                if !window_open {
                    close_dialog = true;
                }
            }
            ActiveDialog::InsertTimeSignature {
                count,
                unit,
                m_idx,
                warning,
            } => {
                egui::Window::new("Insert Time Signature")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                    .show(ctx, |ui| {
                        ui.label("Type Time Signature:");
                        ui.add_space(8.0);
                        
                        ui.horizontal(|ui| {
                            let mut c = *count;
                            let mut u = *unit;
                            ui.add(egui::DragValue::new(&mut c).speed(1.0).range(1..=32));
                            ui.label("/");
                            ui.add(egui::DragValue::new(&mut u).speed(1.0).range(1..=32));
                            *count = c;
                            *unit = u;
                        });
                        
                        ui.add_space(8.0);
                        
                        if let Some(w) = warning {
                            ui.label(
                                egui::RichText::new(w.as_str())
                                    .color(self.theme.tokens.status_error.to_color32()),
                            );
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                if ui.button("Re-bar all following measures").clicked() {
                                    apply_action = Some(DialogAction::InsertTimeSignature { count: *count, unit: *unit, m_idx: *m_idx, rebar_mode: 0 });
                                    close_dialog = true;
                                }
                                if ui.button("Truncate content in this bar only").clicked() {
                                    apply_action = Some(DialogAction::InsertTimeSignature { count: *count, unit: *unit, m_idx: *m_idx, rebar_mode: 1 });
                                    close_dialog = true;
                                }
                                if ui.button("Cancel").clicked() {
                                    close_dialog = true;
                                }
                            });
                        } else {
                            ui.horizontal(|ui| {
                                if ui.button("OK").clicked() {
                                    let capacity = (*count as f64) * 4.0 / (*unit as f64);
                                    let measure_beats = self
                                        .parsed_mnx
                                        .as_ref()
                                        .map(|d| {
                                            d.parts
                                                .iter()
                                                .filter_map(|p| p.measures.get(*m_idx))
                                                .filter_map(|m| m.sequences.first())
                                                .map(|s| s.total_beats())
                                                .fold(0.0_f64, f64::max)
                                        })
                                        .unwrap_or(0.0);

                                    if measure_beats > capacity + 0.001 {
                                        *warning = Some(format!("Warning: there is note content outside the new barline ({} beats in bar, new TS holds {} beats)", measure_beats, capacity));
                                    } else {
                                        apply_action = Some(DialogAction::InsertTimeSignature { count: *count, unit: *unit, m_idx: *m_idx, rebar_mode: 0 });
                                        close_dialog = true;
                                    }
                                }
                                if ui.button("Cancel").clicked() {
                                    close_dialog = true;
                                }
                            });
                        }
                    });
            }
            ActiveDialog::Message { title, text } => {
                egui::Window::new(title.clone())
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                    .show(ctx, |ui| {
                        ui.label(text.clone());
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            if ui.button("OK").clicked() {
                                close_dialog = true;
                            }
                        });
                    });
            }
            ActiveDialog::CreateTuplet {
                inner_multiple,
                outer_multiple,
                base,
                from_select_mode,
                event_idx,
            } => {
                let from_sel = *from_select_mode;
                let ev_i = *event_idx;

                egui::Window::new("Create Tuplet")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                    .show(ctx, |ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                        ui.label(egui::RichText::new("Specify Tuplet Ratio:").strong());
                        ui.horizontal(|ui| {
                            ui.label("Base duration:");
                            let smufl_font = egui::FontFamily::Name("BravuraText".into());
                            let selected_glyph = egui::RichText::new(
                                Self::duration_base_smufl_glyph(base.as_str()),
                            )
                            .family(smufl_font.clone())
                            .size(20.0);
                            egui::ComboBox::from_id_salt("tuplet_base_duration_combo")
                                .selected_text(selected_glyph)
                                .width(48.0)
                                .show_ui(ui, |ui| {
                                    for (dur_name, tooltip) in [
                                        ("whole", "Whole Note"),
                                        ("half", "Half Note"),
                                        ("quarter", "Quarter Note"),
                                        ("eighth", "Eighth Note"),
                                        ("16th", "16th Note"),
                                        ("32nd", "32nd Note"),
                                        ("64th", "64th Note"),
                                    ] {
                                        let glyph = egui::RichText::new(
                                            Self::duration_base_smufl_glyph(dur_name),
                                        )
                                        .family(smufl_font.clone())
                                        .size(20.0);
                                        ui.selectable_value(base, dur_name.to_string(), glyph)
                                            .on_hover_text(tooltip);
                                    }
                                });
                        });

                        ui.horizontal(|ui| {
                            ui.label("Inner multiple:");
                            ui.add(egui::DragValue::new(inner_multiple).range(1..=64));
                        });

                        ui.horizontal(|ui| {
                            ui.label("Outer multiple:");
                            ui.add(egui::DragValue::new(outer_multiple).range(1..=64));
                        });

                        ui.separator();

                        let ok_pressed = ui.input(|i| i.key_pressed(egui::Key::Enter));
                        let esc_pressed = ui.input(|i| i.key_pressed(egui::Key::Escape));

                        ui.horizontal(|ui| {
                            if ui.button("OK").clicked() || ok_pressed {
                                apply_action = Some(DialogAction::CreateTuplet {
                                    inner: *inner_multiple,
                                    outer: *outer_multiple,
                                    base: base.clone(),
                                    from_select_mode: from_sel,
                                    event_idx: ev_i,
                                });
                                close_dialog = true;
                            }
                            if ui.button("Cancel").clicked() || esc_pressed {
                                close_dialog = true;
                            }
                        });
                    });
            }
            ActiveDialog::ConfirmRemoveTuplet { event_idx } => {
                let ev_i = *event_idx;
                egui::Window::new("Remove Tuplet")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                    .show(ctx, |ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                        ui.label(egui::RichText::new("Remove this tuple?").strong());
                        ui.label(
                            "This will convert all existing note and rhythm durations as standard durations outside the tuple.",
                        );

                        ui.separator();

                        let ok_pressed = ui.input(|i| i.key_pressed(egui::Key::Enter));
                        let esc_pressed = ui.input(|i| i.key_pressed(egui::Key::Escape));

                        ui.horizontal(|ui| {
                            if ui.button("OK").clicked() || ok_pressed {
                                apply_action = Some(DialogAction::RemoveTuplet { event_idx: ev_i });
                                close_dialog = true;
                            }
                            if ui.button("Cancel").clicked() || esc_pressed {
                                close_dialog = true;
                            }
                        });
                    });
            }
            ActiveDialog::ConfirmRemoveInstrument { part_idx } => {
                let p_idx = *part_idx;
                egui::Window::new("Remove Instrument")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                    .show(ctx, |ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                        ui.label(
                            "Are you sure you want to delete the selected instrument and all its music data?",
                        );

                        ui.separator();

                        let ok_pressed = ui.input(|i| i.key_pressed(egui::Key::Enter));
                        let esc_pressed = ui.input(|i| i.key_pressed(egui::Key::Escape));

                        ui.horizontal(|ui| {
                            if ui.button("Ok").clicked() || ok_pressed {
                                apply_action =
                                    Some(DialogAction::RemoveInstrument { part_idx: p_idx });
                                close_dialog = true;
                            }
                            if ui.button("Cancel").clicked() || esc_pressed {
                                close_dialog = true;
                            }
                        });
                    });
            }
            ActiveDialog::InstrumentSetup(form) => {
                let theme = self.theme.tokens.clone();
                let presets_snapshot = self.instrument_presets.clone();
                let drum_presets_snapshot = self.drum_kit_presets.clone();
                let preset_status_snapshot = self.preset_status_msg.clone();
                let can_toggle_type = form.is_new_tab || self.is_adding_instrument_in_dialog;
                let max_win_h = (ctx.content_rect().height() - 32.0).max(360.0);
                let win_title = if self.is_adding_instrument_in_dialog {
                    if form.show_custom_fretboard {
                        "Add Instrument & Custom Fretboard Editor"
                    } else {
                        "Add Instrument"
                    }
                } else if form.show_custom_fretboard {
                    "Instrument Setup & Custom Fretboard Editor"
                } else {
                    "Instrument Setup"
                };
                let mut window_open = true;
                let mut win = egui::Window::new(win_title)
                    .collapsible(false)
                    .resizable(form.show_custom_fretboard || self.instrument_setup_is_percussion)
                    .default_width(if form.show_custom_fretboard {
                        900.0
                    } else if self.instrument_setup_is_percussion {
                        720.0
                    } else {
                        540.0
                    })
                    .max_height(max_win_h)
                    .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0));
                if !form.is_new_tab {
                    win = win.open(&mut window_open);
                }
                win.show(ctx, |ui| {
                    let (act, close, _) = render_instrument_setup_contents(
                        ui,
                        &theme,
                        &presets_snapshot,
                        &drum_presets_snapshot,
                        preset_status_snapshot.as_deref(),
                        &mut self.is_adding_instrument_in_dialog,
                        form,
                        &mut self.instrument_setup_is_percussion,
                        &mut self.instrument_setup_name_buf,
                        &mut self.instrument_setup_percussion_lines,
                        can_toggle_type,
                        false,
                        (max_win_h - 140.0).max(200.0),
                    );
                    if let Some(a) = act {
                        apply_action = Some(a);
                    }
                    if close {
                        close_dialog = true;
                    }
                });
                if !form.is_new_tab && !window_open {
                    self.is_adding_instrument_in_dialog = false;
                    close_dialog = true;
                }
            }
            ActiveDialog::SaveInstrumentPreset {
                preset_name,
                error_msg,
                form,
            } => {
                egui::Window::new("Save as Instrument Preset")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                    .show(ctx, |ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                        ui.label(format!(
                            "Save current {}-EDO ({}-string) tuning to preset list:",
                            form.edo, form.num_strings
                        ));
                        ui.horizontal(|ui| {
                            ui.label("Preset name:");
                            let resp = ui.add(
                                egui::TextEdit::singleline(preset_name)
                                    .desired_width(220.0)
                                    .hint_text("e.g. Custom 41-EDO Guitar"),
                            );
                            if !resp.has_focus() && error_msg.is_none() {
                                resp.request_focus();
                            }
                        });

                        if let Some(err) = error_msg {
                            ui.label(egui::RichText::new(err.as_str()).color(egui::Color32::RED));
                        }

                        let enter_pressed = ui.input(|i| i.key_pressed(egui::Key::Enter));
                        let esc_pressed = ui.input(|i| i.key_pressed(egui::Key::Escape));

                        ui.separator();
                        ui.horizontal(|ui| {
                            if ui.button("Save Preset").clicked() || enter_pressed {
                                apply_action = Some(DialogAction::SaveInstrumentPreset {
                                    preset_name: preset_name.clone(),
                                    form: form.clone(),
                                });
                            }
                            if ui.button("Cancel").clicked() || esc_pressed {
                                apply_action =
                                    Some(DialogAction::ReturnToInstrumentSetup(form.clone()));
                            }
                        });
                    });
            }
            ActiveDialog::SaveDrumKitPreset {
                preset_name,
                error_msg,
                form,
            } => {
                egui::Window::new("Save as Drum Kit Preset")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                    .show(ctx, |ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                        ui.label(format!(
                            "Save current {}-line drum kit setup to preset list:",
                            self.instrument_setup_percussion_lines.len()
                        ));
                        ui.horizontal(|ui| {
                            ui.label("Kit preset name:");
                            let resp = ui.add(
                                egui::TextEdit::singleline(preset_name)
                                    .desired_width(220.0)
                                    .hint_text("e.g. Custom Studio Kit"),
                            );
                            if !resp.has_focus() && error_msg.is_none() {
                                resp.request_focus();
                            }
                        });

                        if let Some(err) = error_msg {
                            ui.label(egui::RichText::new(err.as_str()).color(egui::Color32::RED));
                        }

                        let enter_pressed = ui.input(|i| i.key_pressed(egui::Key::Enter));
                        let esc_pressed = ui.input(|i| i.key_pressed(egui::Key::Escape));

                        ui.separator();
                        ui.horizontal(|ui| {
                            if ui.button("Save Kit Preset").clicked() || enter_pressed {
                                apply_action = Some(DialogAction::SaveDrumKitPreset {
                                    preset_name: preset_name.clone(),
                                    form: form.clone(),
                                });
                            }
                            if ui.button("Cancel").clicked() || esc_pressed {
                                apply_action =
                                    Some(DialogAction::ReturnToInstrumentSetup(form.clone()));
                            }
                        });
                    });
            }
            ActiveDialog::ConfirmEdoChange {
                new_num_strings,
                new_edo,
                new_step_multiplier,
                new_tunings,
                tuning_mode,
                custom_fretboard,
            } => {
                let has_custom_frets = custom_fretboard
                    .as_ref()
                    .is_some_and(|fb| !fb.frets.is_empty());
                let (prompt_text, translate_btn_label) = if has_custom_frets {
                    (
                        "Do you want to translate the current music to this new fretboard or start a new tab?",
                        "Translate to Custom Fretboard".to_string(),
                    )
                } else if *tuning_mode == InstrumentTuningMode::RatioCents {
                    (
                        "Do you want to translate the current music to this new tuning system or start a new tab?",
                        "Translate to Ratio / Cents".to_string(),
                    )
                } else {
                    (
                        "Do you want to translate the current music to this new EDO or start a new tab?",
                        format!("Translate to {} EDO", new_edo),
                    )
                };
                egui::Window::new("Fret pattern has changed")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                    .show(ctx, |ui| {
                        ui.label(prompt_text);
                        ui.horizontal(|ui| {
                            if ui.button(translate_btn_label).clicked() {
                                apply_action = Some(DialogAction::TranslateInstrumentSetup {
                                    new_num_strings: *new_num_strings,
                                    new_edo: *new_edo,
                                    new_step_multiplier: *new_step_multiplier,
                                    new_tunings: new_tunings.clone(),
                                    tuning_mode: *tuning_mode,
                                    custom_fretboard: custom_fretboard.clone(),
                                });
                                close_dialog = true;
                            }
                            if ui.button("Start New Tab").clicked() {
                                apply_action = Some(DialogAction::StartNewTab {
                                    num_strings: *new_num_strings,
                                    edo: *new_edo,
                                    step_multiplier: *new_step_multiplier,
                                    tunings: new_tunings.clone(),
                                    tuning_mode: *tuning_mode,
                                    custom_fretboard: custom_fretboard.clone(),
                                });
                                close_dialog = true;
                            }
                            let esc_pressed = ui.input(|i| i.key_pressed(egui::Key::Escape));
                            if ui.button("Cancel").clicked() || esc_pressed {
                                self.is_adding_instrument_in_dialog = false;
                                self.pending_setup_continuation = None;
                                close_dialog = true;
                            }
                        });
                    });
            }
            ActiveDialog::BendEditor {
                event_idx,
                string,
                curve_editor,
                bend_range_steps: _,
            } => {
                let (total_beats, beat_unit) = self
                    .parsed_mnx
                    .as_ref()
                    .map(|doc| {
                        compute_event_beat_context(doc, self.selected_part_idx, *event_idx)
                    })
                    .unwrap_or((1.0, 4));
                egui::Window::new(format!(
                    "Bend Editor - Note {} on String {}",
                    *event_idx + 1,
                    string
                ))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(format!(
                            "Max Bend ({} semitones, set via MIDI config)",
                            self.pitch_bend_range
                        ));
                    });
                    ui.add_space(8.0);

                    let rect = egui::Rect::from_min_size(ui.cursor().min, egui::vec2(400.0, 200.0));
                    let pb_range = self.pitch_bend_range;
                    let mfd = self
                        .parsed_mnx
                        .as_ref()
                        .and_then(|d| d.parts.get(self.selected_part_idx))
                        .and_then(|p| p.micro_fret_divisions)
                        .unwrap_or(12) as u32;
                    curve_editor.ui_with_mode(
                        ui,
                        rect,
                        crate::curve_editor::CurveGridMode::PitchBend {
                            pitch_bend_range: pb_range,
                            micro_fret_divisions: mfd,
                            total_beats,
                            beat_unit,
                        },
                    );
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new(
                            "Double-click curve to add a point · Double-click a point to remove it",
                        )
                        .size(10.5)
                        .color(ui.visuals().weak_text_color()),
                    );
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button("Apply").clicked() {
                            let bend_str = curve_editor.to_svg_path_normalized();
                            apply_action = Some(DialogAction::ApplyBend {
                                event_idx: *event_idx,
                                string: *string,
                                bend_str,
                            });
                            close_dialog = true;
                        }
                        if ui.button("Clear Bend").clicked() {
                            apply_action = Some(DialogAction::ApplyBend {
                                event_idx: *event_idx,
                                string: *string,
                                bend_str: String::new(),
                            });
                            close_dialog = true;
                        }
                        if ui.button("Cancel").clicked() {
                            close_dialog = true;
                        }
                    });
                });
            }
            ActiveDialog::ConfirmTuningChange {
                new_num_strings,
                new_edo,
                new_step_multiplier,
                new_tunings,
                tuning_mode,
                custom_fretboard,
            } => {
                egui::Window::new("String tuning has changed")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                    .show(ctx, |ui| {
                        ui.label(
                            "Convert your existing music to this new tuning, or start a new tab?",
                        );
                        ui.horizontal(|ui| {
                            if ui.button("Convert to new string tuning").clicked() {
                                apply_action = Some(DialogAction::TranslateInstrumentSetup {
                                    new_num_strings: *new_num_strings,
                                    new_edo: *new_edo,
                                    new_step_multiplier: *new_step_multiplier,
                                    new_tunings: new_tunings.clone(),
                                    tuning_mode: *tuning_mode,
                                    custom_fretboard: custom_fretboard.clone(),
                                });
                                close_dialog = true;
                            }
                            if ui.button("Start New Tab").clicked() {
                                apply_action = Some(DialogAction::StartNewTab {
                                    num_strings: *new_num_strings,
                                    edo: *new_edo,
                                    step_multiplier: *new_step_multiplier,
                                    tunings: new_tunings.clone(),
                                    tuning_mode: *tuning_mode,
                                    custom_fretboard: custom_fretboard.clone(),
                                });
                                close_dialog = true;
                            }
                            let esc_pressed = ui.input(|i| i.key_pressed(egui::Key::Escape));
                            if ui.button("Cancel").clicked() || esc_pressed {
                                self.is_adding_instrument_in_dialog = false;
                                self.pending_setup_continuation = None;
                                close_dialog = true;
                            }
                        });
                    });
            }
            ActiveDialog::NaturalHarmonicPrompt {
                event_idx,
                string,
                touch_buf,
            } => {
                let event_idx_val = *event_idx;
                let string_val = *string;

                let part = self
                    .parsed_mnx
                    .as_ref()
                    .and_then(|d| d.parts.get(self.selected_part_idx));
                let table = match (&self.parsed_mnx, part) {
                    (Some(doc), Some(p)) => {
                        Some(crate::harmonic::HarmonicLookupTable::from_doc_part(doc, p))
                    }
                    _ => None,
                };

                egui::Window::new("Natural Harmonic")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                    .show(ctx, |ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                        ui.horizontal(|ui| {
                            ui.label("Touch String at:");
                            ui.add(egui::TextEdit::singleline(touch_buf).desired_width(70.0));
                        });

                        // Real-time lookup of harmonic node
                        let parsed_touch = touch_buf.trim().parse::<f64>();
                        let mut matched_node: Option<crate::harmonic::HarmonicNode> = None;
                        if let (Ok(touch_val), Some(tbl)) = (&parsed_touch, &table) {
                            let matching = tbl.find_nodes_at_touch(string_val, *touch_val);
                            if !matching.is_empty() {
                                matched_node = Some(matching[0].clone());
                            }
                        }

                        let is_custom_fretboard =
                            part.map(|p| p.has_custom_frets()).unwrap_or(false);
                        let format_node_edo = |node: &crate::harmonic::HarmonicNode,
                                               always_show_cents: bool|
                         -> String {
                            if let Some(tbl) = &table {
                                let (note_name, cents_diff) =
                                    tbl.name_node_in_edo(node, is_custom_fretboard);
                                if cents_diff.abs() < 0.05 {
                                    if always_show_cents {
                                        format!("{} (0.0c)", note_name)
                                    } else {
                                        note_name
                                    }
                                } else {
                                    let sign = if cents_diff > 0.0 { "+" } else { "" };
                                    if always_show_cents {
                                        format!("{} ({}{:.1}c)", note_name, sign, cents_diff)
                                    } else {
                                        format!("{} {}{:.1}c", note_name, sign, cents_diff)
                                    }
                                }
                            } else {
                                format!("{}{}", node.sounding_pitch.step, node.sounding_pitch.octave)
                            }
                        };

                        if let Some(node) = &matched_node {
                            ui.label(
                                egui::RichText::new(format!(
                                    "Harmonic: {}th Harmonic ({}/{} node)",
                                    node.harmonic_number, node.node_index, node.harmonic_number
                                ))
                                .color(self.theme.tokens.status_ok.to_color32()),
                            );
                            ui.label(
                                egui::RichText::new(format!(
                                    "Sounding Note: {}",
                                    format_node_edo(node, true)
                                ))
                                .strong(),
                            );
                        } else if !touch_buf.trim().is_empty() {
                            ui.label(
                                egui::RichText::new(format!(
                                    "Not a valid harmonic location on string {}.",
                                    string_val
                                ))
                                .color(egui::Color32::RED),
                            );
                            if let (Ok(touch_val), Some(tbl)) = (&parsed_touch, &table) {
                                let (left, right) = tbl.find_nearest_neighbors(string_val, *touch_val, 2);
                                if !left.is_empty() {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            egui::RichText::new("Closest left:")
                                                .size(11.0)
                                                .weak(),
                                        );
                                        for node in &left {
                                            let lbl = format!(
                                                "{:.1} ({}/{} · {})",
                                                node.touch_fret,
                                                node.fraction.0,
                                                node.fraction.1,
                                                format_node_edo(node, false)
                                            );
                                            if ui.small_button(lbl).clicked() {
                                                *touch_buf = format!("{:.1}", node.touch_fret);
                                            }
                                        }
                                    });
                                }
                                if !right.is_empty() {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            egui::RichText::new("Closest right:")
                                                .size(11.0)
                                                .weak(),
                                        );
                                        for node in &right {
                                            let lbl = format!(
                                                "{:.1} ({}/{} · {})",
                                                node.touch_fret,
                                                node.fraction.0,
                                                node.fraction.1,
                                                format_node_edo(node, false)
                                            );
                                            if ui.small_button(lbl).clicked() {
                                                *touch_buf = format!("{:.1}", node.touch_fret);
                                            }
                                        }
                                    });
                                }
                            }
                        } else {
                            let helper_msg = if part.map(|p| p.has_custom_frets()).unwrap_or(false) {
                                "Enter a custom fret number installed on this string (e.g. 2, 4, 6, 1.5)"
                            } else {
                                "Enter a decimal fret position (e.g. 3.9, 2.7, 7.0)"
                            };
                            ui.label(
                                egui::RichText::new(helper_msg)
                                    .weak(),
                            );
                        }

                        ui.separator();
                        ui.horizontal(|ui| {
                            let can_ok = matched_node.is_some();
                            let ok_btn = ui.add_enabled(can_ok, egui::Button::new("Ok"));
                            if (ok_btn.clicked()
                                || (can_ok && ui.input(|i| i.key_pressed(egui::Key::Enter))))
                                && matched_node.is_some()
                            {
                                let node = matched_node.unwrap();
                                apply_action = Some(DialogAction::ApplyNaturalHarmonic {
                                    event_idx: event_idx_val,
                                    string: string_val,
                                    touch: node.touch_fret,
                                    sounding_pitch: node.sounding_pitch.clone(),
                                });
                                close_dialog = true;
                            }

                            if ui.button("Cancel").clicked()
                                || ui.input(|i| i.key_pressed(egui::Key::Escape))
                            {
                                close_dialog = true;
                            }
                        });
                    });
            }
            ActiveDialog::LyricEditor {
                event_idx,
                line_idx,
                syllable_buf,
                in_word,
            } => {
                let curr_ev = *event_idx;
                let curr_line = *line_idx;
                let total_events = self
                    .parsed_mnx
                    .as_ref()
                    .map(|d| d.get_flattened_event_paths_for_part(self.selected_part_idx).len())
                    .unwrap_or(0);

                egui::Window::new(format!("Lyrics - Lyric Line {}", curr_line))
                    .collapsible(false)
                    .resizable(false)
                    .show(ctx, |ui| {
                        let theme = crate::gui::theme::UiThemeTokens::from_ui(ui);
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(format!("Event {} / {}", curr_ev + 1, total_events))
                                    .strong(),
                            );
                            ui.label(
                                egui::RichText::new(format!("(Lyric Line {})", curr_line)).italics(),
                            );
                        });

                        ui.add_space(4.0);

                        let text_edit_id = ui.make_persistent_id("lyric_syllable_input");
                        let text_edit = egui::TextEdit::singleline(syllable_buf)
                            .id(text_edit_id)
                            .desired_width(180.0)
                            .hint_text("Syllable...");

                        let resp = ui.add(text_edit);
                        resp.request_focus();

                        ui.add_space(4.0);
                        let keycap = |ui: &mut egui::Ui, label: &str| {
                            egui::Frame::new()
                                .fill(theme.bg_elevated.to_color32())
                                .stroke(egui::Stroke::new(1.0, theme.border_subtle.to_color32()))
                                .corner_radius(3.0)
                                .inner_margin(egui::Margin::symmetric(4, 1))
                                .show(ui, |ui| {
                                    ui.label(
                                        egui::RichText::new(label)
                                            .monospace()
                                            .strong()
                                            .size(9.5)
                                            .color(theme.accent_neon.to_color32()),
                                    );
                                });
                        };
                        let arrow_keycap = |ui: &mut egui::Ui, is_up: bool| {
                            let (rect, _) =
                                ui.allocate_exact_size(egui::vec2(16.0, 15.0), egui::Sense::hover());
                            let p = ui.painter();
                            p.rect_filled(rect, 3.0, theme.bg_elevated.to_color32());
                            p.rect_stroke(
                                rect,
                                3.0,
                                egui::Stroke::new(1.0, theme.border_subtle.to_color32()),
                                egui::StrokeKind::Inside,
                            );
                            let c = rect.center();
                            let stroke = egui::Stroke::new(1.3, theme.accent_neon.to_color32());
                            let tip_y = if is_up { c.y - 3.5 } else { c.y + 3.5 };
                            let tail_y = if is_up { c.y + 3.5 } else { c.y - 3.5 };
                            let head_dy = if is_up { 2.8 } else { -2.8 };
                            p.line_segment([egui::pos2(c.x, tail_y), egui::pos2(c.x, tip_y)], stroke);
                            p.line_segment(
                                [egui::pos2(c.x, tip_y), egui::pos2(c.x - 2.6, tip_y + head_dy)],
                                stroke,
                            );
                            p.line_segment(
                                [egui::pos2(c.x, tip_y), egui::pos2(c.x + 2.6, tip_y + head_dy)],
                                stroke,
                            );
                        };

                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            keycap(ui, "Space");
                            ui.label(egui::RichText::new("Next").size(10.0).color(theme.text_secondary.to_color32()));
                            ui.add_space(4.0);
                            keycap(ui, "-");
                            ui.label(egui::RichText::new("Hyphenate").size(10.0).color(theme.text_secondary.to_color32()));
                            ui.add_space(4.0);
                            keycap(ui, "_");
                            ui.label(egui::RichText::new("Extend").size(10.0).color(theme.text_secondary.to_color32()));
                        });
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            arrow_keycap(ui, true);
                            arrow_keycap(ui, false);
                            ui.label(egui::RichText::new("Lyric Line").size(10.0).color(theme.text_secondary.to_color32()));
                        });

                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            let ok_btn = ui.button("OK");
                            let cancel_btn = ui.button("Cancel");

                            let enter_pressed = ui.input(|i| i.key_pressed(egui::Key::Enter));
                            let esc_pressed = ui.input(|i| i.key_pressed(egui::Key::Escape));
                            let up_pressed = ui.input(|i| i.key_pressed(egui::Key::ArrowUp));
                            let down_pressed = ui.input(|i| i.key_pressed(egui::Key::ArrowDown));
                            let space_pressed = ui.input(|i| i.key_pressed(egui::Key::Space))
                                || syllable_buf.ends_with(' ');
                            let hyphen_typed = syllable_buf.ends_with('-');
                            let underscore_typed = syllable_buf.ends_with('_');

                            if esc_pressed || cancel_btn.clicked() {
                                close_dialog = true;
                            } else if enter_pressed || ok_btn.clicked() {
                                let clean = syllable_buf.trim();
                                let l_type = if *in_word && !clean.is_empty() {
                                    Some("end".to_string())
                                } else {
                                    None
                                };
                                lyric_action = Some((curr_ev, curr_line, clean.to_string(), l_type, None));
                                close_dialog = true;
                            } else if hyphen_typed {
                                while syllable_buf.ends_with('-') {
                                    syllable_buf.pop();
                                }
                                let clean = syllable_buf.trim();
                                if !clean.is_empty() {
                                    let l_type = if *in_word { "middle" } else { "start" };
                                    lyric_action = Some((
                                        curr_ev,
                                        curr_line,
                                        clean.to_string(),
                                        Some(l_type.to_string()),
                                        None,
                                    ));
                                }
                                let next_ev = curr_ev + 1;
                                if next_ev < total_events {
                                    lyric_advance = Some((next_ev, curr_line, true));
                                } else {
                                    close_dialog = true;
                                }
                            } else if underscore_typed {
                                while syllable_buf.ends_with('_') {
                                    syllable_buf.pop();
                                }
                                let clean = syllable_buf.trim();
                                let l_type = if *in_word && !clean.is_empty() {
                                    Some("end".to_string())
                                } else {
                                    None
                                };
                                lyric_action = Some((
                                    curr_ev,
                                    curr_line,
                                    clean.to_string(),
                                    l_type,
                                    Some(true),
                                ));
                                let next_ev = curr_ev + 1;
                                if next_ev < total_events {
                                    lyric_advance = Some((next_ev, curr_line, false));
                                } else {
                                    close_dialog = true;
                                }
                            } else if space_pressed {
                                while syllable_buf.ends_with(' ') {
                                    syllable_buf.pop();
                                }
                                let clean = syllable_buf.trim();
                                let l_type = if *in_word && !clean.is_empty() {
                                    Some("end".to_string())
                                } else {
                                    None
                                };
                                lyric_action = Some((
                                    curr_ev,
                                    curr_line,
                                    clean.to_string(),
                                    l_type,
                                    None,
                                ));
                                let next_ev = curr_ev + 1;
                                if next_ev < total_events {
                                    lyric_advance = Some((next_ev, curr_line, false));
                                } else {
                                    close_dialog = true;
                                }
                            } else if down_pressed {
                                let clean = syllable_buf.trim();
                                let l_type = if *in_word && !clean.is_empty() {
                                    Some("end".to_string())
                                } else {
                                    None
                                };
                                lyric_action = Some((
                                    curr_ev,
                                    curr_line,
                                    clean.to_string(),
                                    l_type,
                                    None,
                                ));
                                lyric_advance = Some((curr_ev, curr_line + 1, false));
                            } else if up_pressed && curr_line > 1 {
                                let clean = syllable_buf.trim();
                                let l_type = if *in_word && !clean.is_empty() {
                                    Some("end".to_string())
                                } else {
                                    None
                                };
                                lyric_action = Some((
                                    curr_ev,
                                    curr_line,
                                    clean.to_string(),
                                    l_type,
                                    None,
                                ));
                                lyric_advance = Some((curr_ev, curr_line - 1, false));
                            }
                        });
                    });
            }
            ActiveDialog::InsertTextMarking {
                event_idx,
                text_buf,
                bold,
                italic,
                underline,
                font_family,
                font_size,
                has_existing,
            } => {
                let target_ev = *event_idx;
                let window_title = if *has_existing {
                    format!("Edit Text Marking (Duration {})", target_ev + 1)
                } else {
                    format!("Insert Text Marking (Duration {})", target_ev + 1)
                };
                egui::Window::new(window_title)
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                    .show(ctx, |ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                        ui.horizontal(|ui| {
                            ui.label("Text:");
                            let text_edit_id = ui.make_persistent_id("insert_text_marking_input");
                            let resp = ui.add(
                                egui::TextEdit::singleline(text_buf)
                                    .id(text_edit_id)
                                    .desired_width(220.0)
                                    .hint_text("e.g. Let ring, Chorus, palm mute..."),
                            );
                            if !resp.has_focus() && text_buf.is_empty() {
                                resp.request_focus();
                            }
                        });

                        ui.horizontal(|ui| {
                            ui.label("Style:");
                            ui.toggle_value(bold, egui::RichText::new("B").strong())
                                .on_hover_text("Bold");
                            ui.toggle_value(italic, egui::RichText::new("I").italics())
                                .on_hover_text("Italic");
                            ui.toggle_value(underline, egui::RichText::new("U").underline())
                                .on_hover_text("Underline");
                        });

                        ui.horizontal(|ui| {
                            ui.label("Font:");
                            egui::ComboBox::from_id_salt("text_marking_font_family")
                                .selected_text(font_family.as_str())
                                .width(120.0)
                                .show_ui(ui, |ui| {
                                    for fam in &["Sans-Serif", "Serif", "Monospace"] {
                                        ui.selectable_value(
                                            font_family,
                                            (*fam).to_string(),
                                            *fam,
                                        );
                                    }
                                });

                            ui.add_space(8.0);
                            ui.label("Size:");
                            ui.add(
                                egui::DragValue::new(font_size)
                                    .range(6.0..=48.0)
                                    .speed(0.5)
                                    .suffix(" pt"),
                            );
                        });

                        ui.separator();
                        let enter_pressed = ui.input(|i| i.key_pressed(egui::Key::Enter));
                        let esc_pressed = ui.input(|i| i.key_pressed(egui::Key::Escape));

                        ui.horizontal(|ui| {
                            if ui.button("Apply").clicked() || enter_pressed {
                                let trimmed = text_buf.trim();
                                let marking = if trimmed.is_empty() {
                                    None
                                } else {
                                    Some(crate::mnx::TextMarking {
                                        text: trimmed.to_string(),
                                        bold: *bold,
                                        italic: *italic,
                                        underline: *underline,
                                        font_family: if font_family == "Sans-Serif" {
                                            None
                                        } else {
                                            Some(font_family.clone())
                                        },
                                        font_size: if (*font_size - 12.0).abs() < 0.05 {
                                            None
                                        } else {
                                            Some(*font_size)
                                        },
                                    })
                                };
                                apply_action = Some(DialogAction::ApplyTextMarking {
                                    event_idx: target_ev,
                                    marking,
                                });
                                close_dialog = true;
                            }
                            if *has_existing && ui.button("Remove").clicked() {
                                apply_action = Some(DialogAction::ApplyTextMarking {
                                    event_idx: target_ev,
                                    marking: None,
                                });
                                close_dialog = true;
                            }
                            if ui.button("Cancel").clicked() || esc_pressed {
                                close_dialog = true;
                            }
                        });
                    });
            }
            ActiveDialog::ExportWav {
                sample_rate,
                bit_depth,
                normalize_peak,
                max_tail_seconds,
            } => {
                let part_count = self
                    .parsed_mnx
                    .as_ref()
                    .map(|d| d.parts.len())
                    .unwrap_or(1)
                    .max(1);
                let enter_pressed = ctx.input(|i| i.key_pressed(egui::Key::Enter));
                let esc_pressed = ctx.input(|i| i.key_pressed(egui::Key::Escape));

                egui::Window::new("Export WAV Audio")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                    .default_width(360.0)
                    .show(ctx, |ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                        ui.label(
                            egui::RichText::new(format!(
                                "Renders all {} instrument {} through the internal synthesizer with natural end-of-piece ring-out.",
                                part_count,
                                if part_count == 1 { "part" } else { "parts" }
                            ))
                            .weak(),
                        );
                        ui.separator();

                        egui::Grid::new("wav_export_settings_grid")
                            .num_columns(2)
                            .spacing([12.0, 8.0])
                            .show(ui, |ui| {
                                ui.label("Sample Rate:");
                                egui::ComboBox::from_id_salt("wav_export_sample_rate")
                                    .selected_text(format!("{:.1} kHz", *sample_rate as f64 / 1000.0))
                                    .width(190.0)
                                    .show_ui(ui, |ui| {
                                        for &sr in &crate::wav_export::SUPPORTED_SAMPLE_RATES {
                                            ui.selectable_value(
                                                sample_rate,
                                                sr,
                                                format!("{:.1} kHz ({} Hz)", sr as f64 / 1000.0, sr),
                                            );
                                        }
                                    });
                                ui.end_row();

                                ui.label("Bit Depth:");
                                egui::ComboBox::from_id_salt("wav_export_bit_depth")
                                    .selected_text(bit_depth.label())
                                    .width(190.0)
                                    .show_ui(ui, |ui| {
                                        for &bd in &crate::wav_export::WavBitDepth::ALL {
                                            ui.selectable_value(bit_depth, bd, bd.label());
                                        }
                                    });
                                ui.end_row();

                                ui.label("Extra Time at End (for ringing instruments):");
                                ui.add(
                                    egui::DragValue::new(max_tail_seconds)
                                        .range(1.0..=20.0)
                                        .speed(0.2)
                                        .suffix(" s"),
                                )
                                .on_hover_text(
                                    "Stops automatically as soon as all ringing strings, drums, and cymbals decay to silence.",
                                );
                                ui.end_row();
                            });

                        ui.checkbox(
                            normalize_peak,
                            "Peak normalize output to -1.0 dBFS",
                        );

                        ui.separator();
                        ui.horizontal(|ui| {
                            if ui.button("Export WAV...").clicked() || enter_pressed {
                                let opts = crate::wav_export::WavExportOptions {
                                    sample_rate: *sample_rate,
                                    bit_depth: *bit_depth,
                                    normalize_peak_db: if *normalize_peak {
                                        Some(-1.0)
                                    } else {
                                        None
                                    },
                                    max_tail_seconds: *max_tail_seconds,
                                    ..Default::default()
                                };
                                apply_action = Some(DialogAction::StartWavExport(opts));
                                close_dialog = true;
                            }
                            if ui.button("Cancel").clicked() || esc_pressed {
                                close_dialog = true;
                            }
                        });
                    });
            }
        }

        if let Some((ev, line, text, l_type, ext)) = lyric_action {
            self.action_set_event_lyric_line(ev, line, &text, l_type, ext);
        }

        if close_dialog {
            self.active_dialog = ActiveDialog::None;
        } else if let Some((next_ev, next_line, next_in_word)) = lyric_advance {
            self.selected_event_idx = Some(next_ev);
            self.needs_scroll = true;
            let mut loaded_text = String::new();
            let mut loaded_in_word = next_in_word;
            if let Some(lyr) = self.get_event_lyric_line(next_ev, next_line) {
                loaded_text = lyr.text.clone();
                if matches!(lyr.line_type.as_deref(), Some("start") | Some("middle")) {
                    loaded_in_word = true;
                }
            }
            self.active_dialog = ActiveDialog::LyricEditor {
                event_idx: next_ev,
                line_idx: next_line,
                syllable_buf: loaded_text,
                in_word: loaded_in_word,
            };
        }

        if let Some(action) = apply_action {
            self.execute_dialog_action(action);
        }

        if let Some(task) = &self.wav_export_task {
            let frac = (task
                .progress_permille
                .load(std::sync::atomic::Ordering::Relaxed) as f32)
                / 1000.0;
            let file_label = task
                .target_path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("score.wav")
                .to_string();
            let cancel_flag = std::sync::Arc::clone(&task.cancel_flag);
            let is_cancelling = cancel_flag.load(std::sync::atomic::Ordering::Relaxed);

            egui::Window::new("Exporting WAV Audio")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .default_width(320.0)
                .show(ctx, |ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                    ui.label(format!("Rendering {}...", file_label));
                    ui.add(
                        egui::ProgressBar::new(frac.clamp(0.0, 1.0))
                            .show_percentage()
                            .animate(true),
                    );
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(!is_cancelling, egui::Button::new("Cancel"))
                            .clicked()
                        {
                            cancel_flag.store(true, std::sync::atomic::Ordering::Relaxed);
                        }
                        if is_cancelling {
                            ui.label("Cancelling...");
                        }
                    });
                });
        }

        self.render_synth_lab_window(ctx);
    }

    pub(crate) fn execute_dialog_action(&mut self, action: DialogAction) {
        match action {
                DialogAction::InsertTempoChange { event_idx, end_bpm, dur_beats, bend_str, existing_target_id } => {
                    self.action_insert_tempo_change(event_idx, end_bpm, dur_beats, &bend_str, existing_target_id);
                }
                DialogAction::RemoveTempoChange { target_id } => {
                    self.action_remove_tempo_change(&target_id);
                }
                DialogAction::InsertTempo { bpm, duration_value, dots, event_idx } => {
                    self.insert_tempo(bpm, &duration_value, dots, event_idx);
                }
                DialogAction::RemoveTempo { measure_idx, tempo_idx } => {
                    self.action_remove_tempo(measure_idx, tempo_idx);
                    self.selected_tempo = None;
                }
                DialogAction::ApplyBend {
                    event_idx,
                    string,
                    bend_str,
                } => {
                    let p_idx = self.selected_part_idx;
                    self.mutate_doc(|doc| {
                        if crate::yaml_editor::set_note_bend_in_doc_part(
                            doc, p_idx, event_idx, string, &bend_str,
                        ) {
                            Some(())
                        } else {
                            None
                        }
                    });
                }
                DialogAction::InsertTimeSignature {
                    count,
                    unit,
                    m_idx,
                    rebar_mode,
                } => {
                    self.insert_time_signature(m_idx, count, unit, rebar_mode);
                }
                DialogAction::CreateTuplet {
                    inner,
                    outer,
                    base,
                    from_select_mode,
                    event_idx,
                } => {
                    let p_idx = self.selected_part_idx;
                    if self
                        .mutate_doc(|doc| {
                            if crate::yaml_editor::create_tuplet_in_doc_part(
                                doc, p_idx, event_idx, inner, outer, &base,
                            ) {
                                Some(())
                            } else {
                                None
                            }
                        })
                        .is_some()
                    {
                        self.selected_event_idx = Some(event_idx);
                        if from_select_mode {
                            self.is_editing_fret = true;
                            let cur_str =
                                self.find_primary_string_for_event(event_idx).unwrap_or(1);
                            self.editing_string = Some(cur_str);
                            self.select_note_on_string(event_idx, cur_str);
                            self.editing_fret_buf.clear();
                        }
                    }
                }
                DialogAction::RemoveTuplet { event_idx } => {
                    let p_idx = self.selected_part_idx;
                    if self
                        .mutate_doc(|doc| {
                            if crate::yaml_editor::remove_tuplet_in_doc_part(doc, p_idx, event_idx)
                            {
                                Some(())
                            } else {
                                None
                            }
                        })
                        .is_some()
                    {
                        self.selected_event_idx = Some(event_idx);
                    }
                }
                DialogAction::RemoveInstrument { part_idx } => {
                    self.remove_instrument_part(part_idx);
                }
                DialogAction::ApplyPercussionSetup { is_new_tab } => {
                    let lines = self.instrument_setup_percussion_lines.clone();
                    let name = self.instrument_setup_name_buf.trim().to_string();
                    if is_new_tab {
                        self.start_new_percussion_tab(lines);
                    } else if self.is_adding_instrument_in_dialog {
                        self.add_new_percussion_part(name, lines);
                    } else {
                        let p_idx = self.selected_part_idx;
                        self.apply_percussion_setup_to_part(p_idx, name, lines);
                    }
                    self.is_adding_instrument_in_dialog = false;
                    self.active_dialog = ActiveDialog::None;
                }
                DialogAction::ApplyInstrumentSetup(form) => {
                    let InstrumentSetupForm {
                        num_strings,
                        edo,
                        step_multiplier,
                        tuning_mode,
                        tunings_text,
                        tunings_name,
                        tunings_octave,
                        show_custom_fretboard: _,
                        fretboard_editor,
                        is_new_tab,
                    } = *form;
                    let p_idx = self.selected_part_idx;
                    let part = self.parsed_mnx.as_ref().and_then(|d| d.parts.get(p_idx));
                    let old_num_strings = part.map(|p| p.num_strings()).unwrap_or(6) as u8;
                    let old_edo = part.map(|p| p.edo()).unwrap_or(12) as u8;
                    let old_step = part.map(|p| p.step_multiplier()).unwrap_or(1) as u8;
                    let had_custom_frets = part
                        .and_then(|p| p.ext.custom_frets.as_ref())
                        .map(|cf| !cf.is_empty())
                        .unwrap_or(false);

                    let mut tunings = Vec::new();
                    let edo_val = edo as u32;
                    let tuning_calc = crate::edo::EdoTuning::new(edo_val);

                    if tuning_mode == InstrumentTuningMode::RatioCents {
                        if !crate::fretboard_editor::is_valid_ups_downs_name(
                            &fretboard_editor.reference_note_step,
                        ) {
                            self.active_dialog = ActiveDialog::Message {
                                title: "Invalid Reference Pitch".to_string(),
                                text: "Reference pitch (1/1) must have a valid ups/downs pitch class (e.g. D, C, vE).".to_string(),
                            };
                            return;
                        }
                        for s in 0..num_strings as usize {
                            let Some((norm_step, _)) =
                                crate::fretboard_editor::parse_ratio_or_cents_to_cents(
                                    &tunings_text[s],
                                )
                            else {
                                self.active_dialog = ActiveDialog::Message {
                                    title: "Invalid String Tuning".to_string(),
                                    text: format!(
                                        "String {} must specify a valid ratio (e.g. 4/3) or cents (e.g. 498.0).",
                                        s + 1
                                    ),
                                };
                                return;
                            };
                            if !crate::fretboard_editor::is_valid_ups_downs_name(&tunings_name[s]) {
                                self.active_dialog = ActiveDialog::Message {
                                    title: "Invalid Pitch Name".to_string(),
                                    text: format!(
                                        "String {} must have a valid ups/downs pitch name (e.g. G, vB).",
                                        s + 1
                                    ),
                                };
                                return;
                            }
                            tunings.push(crate::mnx::StringTuning {
                                string: (s + 1) as u8,
                                pitch: crate::mnx::Pitch {
                                    step: norm_step,
                                    alter: None,
                                    octave: tunings_octave[s],
                                    ext: crate::mnx::PitchExt {
                                        name: Some(tunings_name[s].trim().to_string()),
                                    },
                                },
                            });
                        }
                    } else {
                        for s in 0..num_strings as usize {
                            let text = &tunings_text[s];
                            let pitch = if let Some(p) =
                                tuning_calc.parse_pitch_string(text, tunings_octave[s])
                            {
                                p
                            } else {
                                self.active_dialog = ActiveDialog::Message {
                                    title: "Invalid String".to_string(),
                                    text: format!("String {} has an invalid name.", s + 1),
                                };
                                return;
                            };
                            tunings.push(crate::mnx::StringTuning {
                                string: (s + 1) as u8,
                                pitch,
                            });
                        }
                    }

                    let mut fb_state = fretboard_editor;
                    fb_state.sync_num_strings(num_strings);

                    if is_new_tab {
                        self.start_new_tab(num_strings, edo, step_multiplier, tunings);
                        if !fb_state.frets.is_empty()
                            || tuning_mode == InstrumentTuningMode::RatioCents
                        {
                            self.apply_custom_fretboard_state(fb_state);
                        }
                    } else if self.is_adding_instrument_in_dialog {
                        let new_name = self.instrument_setup_name_buf.trim().to_string();
                        let custom_frets = if !fb_state.frets.is_empty() {
                            Some(fb_state.frets.clone())
                        } else {
                            None
                        };
                        self.add_new_instrument_part(
                            new_name,
                            num_strings,
                            edo,
                            step_multiplier,
                            tunings,
                            custom_frets,
                        );
                        if !fb_state.frets.is_empty()
                            || tuning_mode == InstrumentTuningMode::RatioCents
                        {
                            self.apply_custom_fretboard_state(fb_state);
                        }
                        self.is_adding_instrument_in_dialog = false;
                        self.active_dialog = ActiveDialog::None;
                    } else if !fb_state.frets.is_empty()
                        || had_custom_frets
                        || tuning_mode == InstrumentTuningMode::RatioCents
                    {
                        let new_name = self.instrument_setup_name_buf.trim().to_string();
                        if !new_name.is_empty() {
                            self.mutate_doc(|doc| {
                                if let Some(p) = doc.parts.get_mut(p_idx) {
                                    p.name = Some(new_name.clone());
                                }
                                Some(())
                            });
                        }
                        let has_notes = self
                            .parsed_mnx
                            .as_ref()
                            .and_then(|d| d.parts.get(p_idx))
                            .is_some_and(part_has_written_notes);
                        if has_notes {
                            self.active_dialog = ActiveDialog::ConfirmEdoChange {
                                new_num_strings: num_strings,
                                new_edo: edo,
                                new_step_multiplier: step_multiplier,
                                new_tunings: tunings,
                                tuning_mode,
                                custom_fretboard: Some(fb_state),
                            };
                        } else {
                            self.translate_instrument_setup(
                                num_strings,
                                edo,
                                step_multiplier,
                                tunings,
                                tuning_mode,
                                Some(fb_state),
                            );
                            self.active_dialog = ActiveDialog::None;
                        }
                    } else if edo != old_edo || step_multiplier != old_step {
                        let new_name = self.instrument_setup_name_buf.trim().to_string();
                        if !new_name.is_empty() {
                            self.mutate_doc(|doc| {
                                if let Some(p) = doc.parts.get_mut(p_idx) {
                                    p.name = Some(new_name.clone());
                                }
                                Some(())
                            });
                        }
                        let has_notes = self
                            .parsed_mnx
                            .as_ref()
                            .and_then(|d| d.parts.get(p_idx))
                            .is_some_and(part_has_written_notes);
                        if has_notes {
                            self.active_dialog = ActiveDialog::ConfirmEdoChange {
                                new_num_strings: num_strings,
                                new_edo: edo,
                                new_step_multiplier: step_multiplier,
                                new_tunings: tunings,
                                tuning_mode,
                                custom_fretboard: Some(fb_state),
                            };
                        } else {
                            self.translate_instrument_setup(
                                num_strings,
                                edo,
                                step_multiplier,
                                tunings,
                                tuning_mode,
                                Some(fb_state),
                            );
                            self.active_dialog = ActiveDialog::None;
                        }
                    } else if num_strings != old_num_strings
                        || part.map(effective_part_tunings).as_ref() != Some(&tunings)
                    {
                        let new_name = self.instrument_setup_name_buf.trim().to_string();
                        if !new_name.is_empty() {
                            self.mutate_doc(|doc| {
                                if let Some(p) = doc.parts.get_mut(p_idx) {
                                    p.name = Some(new_name.clone());
                                }
                                Some(())
                            });
                        }
                        let has_notes = self
                            .parsed_mnx
                            .as_ref()
                            .and_then(|d| d.parts.get(p_idx))
                            .is_some_and(part_has_written_notes);
                        if has_notes {
                            self.active_dialog = ActiveDialog::ConfirmTuningChange {
                                new_num_strings: num_strings,
                                new_edo: edo,
                                new_step_multiplier: step_multiplier,
                                new_tunings: tunings,
                                tuning_mode,
                                custom_fretboard: Some(fb_state),
                            };
                        } else {
                            self.translate_instrument_setup(
                                num_strings,
                                edo,
                                step_multiplier,
                                tunings,
                                tuning_mode,
                                Some(fb_state),
                            );
                            self.active_dialog = ActiveDialog::None;
                        }
                    } else {
                        let new_name = self.instrument_setup_name_buf.trim().to_string();
                        if !new_name.is_empty()
                            && part.and_then(|p| p.name.as_deref()) != Some(new_name.as_str())
                        {
                            self.mutate_doc(|doc| {
                                if let Some(p) = doc.parts.get_mut(p_idx) {
                                    p.name = Some(new_name.clone());
                                }
                                Some(())
                            });
                        }
                        self.active_dialog = ActiveDialog::None;
                    }
                }
                DialogAction::TranslateInstrumentSetup {
                    new_num_strings,
                    new_edo,
                    new_step_multiplier,
                    new_tunings,
                    tuning_mode,
                    custom_fretboard,
                } => {
                    self.translate_instrument_setup(
                        new_num_strings,
                        new_edo,
                        new_step_multiplier,
                        new_tunings,
                        tuning_mode,
                        custom_fretboard,
                    );
                    self.sync_embedded_setup_if_needed(true);
                    self.run_pending_setup_continuation();
                }
                DialogAction::StartNewTab {
                    num_strings,
                    edo,
                    step_multiplier,
                    tunings,
                    tuning_mode,
                    custom_fretboard,
                } => {
                    self.start_new_tab(num_strings, edo, step_multiplier, tunings);
                    if let Some(fb) = custom_fretboard {
                        if !fb.frets.is_empty() || tuning_mode == InstrumentTuningMode::RatioCents {
                            self.apply_custom_fretboard_state(fb);
                        }
                    }
                    self.sync_embedded_setup_if_needed(true);
                    self.run_pending_setup_continuation();
                }
                DialogAction::StartupNewTab => {
                    self.prompt_new_tab_instrument_setup();
                }
                DialogAction::StartupOpenFile => {
                    if !self.perform_open_file() {
                        self.active_dialog = ActiveDialog::StartupPrompt;
                    }
                }
                DialogAction::OpenSavePresetDialog(form) => {
                    self.preset_status_msg = None;
                    self.active_dialog = ActiveDialog::SaveInstrumentPreset {
                        preset_name: String::new(),
                        error_msg: None,
                        form,
                    };
                }
                DialogAction::SaveInstrumentPreset { preset_name, form } => {
                    match crate::presets::InstrumentPreset::from_setup_form(&preset_name, &form) {
                        Ok(preset) => {
                            let saved_label = preset.display_label();
                            crate::presets::add_or_update_preset(
                                &mut self.instrument_presets,
                                preset,
                            );
                            let _ = crate::presets::save_presets_to_user_config(
                                &self.instrument_presets,
                            );
                            self.preset_status_msg =
                                Some(format!("Saved preset: {}", saved_label));
                            if self.preset_dialog_return_to_embedded {
                                self.setup_embedded_form = Some(*form);
                                self.active_dialog = ActiveDialog::None;
                                self.preset_dialog_return_to_embedded = false;
                            } else {
                                self.active_dialog = ActiveDialog::InstrumentSetup(form);
                            }
                        }
                        Err(err) => {
                            self.active_dialog = ActiveDialog::SaveInstrumentPreset {
                                preset_name,
                                error_msg: Some(err),
                                form,
                            };
                        }
                    }
                }
                DialogAction::ReturnToInstrumentSetup(form) => {
                    if self.preset_dialog_return_to_embedded {
                        self.setup_embedded_form = Some(*form);
                        self.active_dialog = ActiveDialog::None;
                        self.preset_dialog_return_to_embedded = false;
                    } else {
                        self.active_dialog = ActiveDialog::InstrumentSetup(form);
                    }
                }
                DialogAction::ImportPresetsYaml(mut form) => {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("YAML Preset(s)", &["yaml", "yml"])
                        .pick_file()
                    {
                        match std::fs::read_to_string(&path) {
                            Ok(content) => match crate::presets::parse_presets_from_yaml(&content) {
                                Ok(imported) => {
                                    let count = imported.len();
                                    if let Some(first) = imported.first() {
                                        first.apply_to_setup_form(&mut form);
                                    }
                                    for p in imported {
                                        crate::presets::add_or_update_preset(
                                            &mut self.instrument_presets,
                                            p,
                                        );
                                    }
                                    let _ = crate::presets::save_presets_to_user_config(
                                        &self.instrument_presets,
                                    );
                                    self.preset_status_msg = Some(format!(
                                        "Imported {} preset(s) from {}",
                                        count,
                                        path.file_name()
                                            .and_then(|s| s.to_str())
                                            .unwrap_or("file")
                                    ));
                                }
                                Err(e) => {
                                    self.preset_status_msg = Some(e);
                                }
                            },
                            Err(e) => {
                                self.preset_status_msg =
                                    Some(format!("Failed to read file: {}", e));
                            }
                        }
                    }
                    if self.preset_dialog_return_to_embedded {
                        self.setup_embedded_form = Some(*form);
                        self.active_dialog = ActiveDialog::None;
                        self.preset_dialog_return_to_embedded = false;
                        if !self.setup_embedded_is_percussion {
                            let p_idx = self.selected_part_idx;
                            let has_notes = self
                                .parsed_mnx
                                .as_ref()
                                .and_then(|d| d.parts.get(p_idx))
                                .is_some_and(part_has_written_notes);
                            if !has_notes {
                                self.apply_embedded_stringed_live(p_idx);
                            }
                        }
                    } else {
                        self.active_dialog = ActiveDialog::InstrumentSetup(form);
                    }
                }
                DialogAction::ExportSinglePresetYaml(form) => {
                    let matched_name =
                        crate::presets::InstrumentPreset::from_setup_form("probe", &form)
                            .ok()
                            .and_then(|probe| {
                                self.instrument_presets
                                    .iter()
                                    .find(|p| {
                                        p.edo == probe.edo
                                            && p.step_multiplier == probe.step_multiplier
                                            && p.tuning == probe.tuning
                                            && p.custom_frets == probe.custom_frets
                                    })
                                    .map(|p| p.name.clone())
                            })
                            .unwrap_or_else(|| {
                                if !form.fretboard_editor.frets.is_empty() {
                                    format!("Custom Fretboard ({}-str)", form.num_strings)
                                } else if form.tuning_mode == InstrumentTuningMode::RatioCents {
                                    format!("JI ({}-str)", form.num_strings)
                                } else {
                                    format!("Custom {}-EDO ({}-str)", form.edo, form.num_strings)
                                }
                            });

                    match crate::presets::InstrumentPreset::from_setup_form(&matched_name, &form) {
                        Ok(preset) => {
                            if let Ok(yaml) = crate::presets::serialize_preset_to_yaml(&preset) {
                                if let Some(path) = rfd::FileDialog::new()
                                    .set_file_name("instrument_preset.yaml")
                                    .add_filter("YAML Preset", &["yaml", "yml"])
                                    .save_file()
                                {
                                    if let Err(e) =
                                        crate::rebar::atomic_write_file(&path, yaml.as_bytes())
                                    {
                                        self.preset_status_msg =
                                            Some(format!("Failed to export preset: {}", e));
                                    } else {
                                        self.preset_status_msg = Some(format!(
                                            "Exported preset '{}'",
                                            preset.name
                                        ));
                                    }
                                }
                            }
                        }
                        Err(e) => {
                            self.preset_status_msg = Some(e);
                        }
                    }
                }
                DialogAction::ExportAllPresetsYaml => {
                    if let Ok(yaml) =
                        crate::presets::serialize_presets_list_to_yaml(&self.instrument_presets)
                    {
                        if let Some(path) = rfd::FileDialog::new()
                            .set_file_name("instrument_presets.yaml")
                            .add_filter("YAML Presets List", &["yaml", "yml"])
                            .save_file()
                        {
                            if let Err(e) = crate::rebar::atomic_write_file(&path, yaml.as_bytes())
                            {
                                self.preset_status_msg =
                                    Some(format!("Failed to export preset list: {}", e));
                            } else {
                                self.preset_status_msg = Some(format!(
                                    "Exported {} presets to YAML",
                                    self.instrument_presets.len()
                                ));
                            }
                        }
                    }
                }
                DialogAction::OpenSaveDrumPresetDialog(form) => {
                    self.preset_status_msg = None;
                    self.active_dialog = ActiveDialog::SaveDrumKitPreset {
                        preset_name: String::new(),
                        error_msg: None,
                        form,
                    };
                }
                DialogAction::SaveDrumKitPreset { preset_name, form } => {
                    let clean_name = preset_name.trim().to_string();
                    if clean_name.is_empty() {
                        self.active_dialog = ActiveDialog::SaveDrumKitPreset {
                            preset_name,
                            error_msg: Some("Kit preset name cannot be empty.".to_string()),
                            form,
                        };
                    } else {
                        let mut preset_lines = self.instrument_setup_percussion_lines.clone();
                        crate::presets::normalize_percussion_line_ids(&mut preset_lines);
                        let preset = crate::presets::DrumKitPreset {
                            name: clean_name,
                            lines: preset_lines,
                        };
                        let saved_label = preset.display_label();
                        crate::presets::add_or_update_drum_preset(
                            &mut self.drum_kit_presets,
                            preset,
                        );
                        let _ = crate::presets::save_drum_presets_to_user_config(
                            &self.drum_kit_presets,
                        );
                        self.preset_status_msg =
                            Some(format!("Saved kit preset: {}", saved_label));
                        if self.preset_dialog_return_to_embedded {
                            self.setup_embedded_form = Some(*form);
                            self.active_dialog = ActiveDialog::None;
                            self.preset_dialog_return_to_embedded = false;
                        } else {
                            self.active_dialog = ActiveDialog::InstrumentSetup(form);
                        }
                    }
                }
                DialogAction::ImportDrumPresetsYaml(form) => {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("YAML Drum Kit Preset(s)", &["yaml", "yml"])
                        .pick_file()
                    {
                        match std::fs::read_to_string(&path) {
                            Ok(content) => {
                                match crate::presets::parse_drum_presets_from_yaml(&content) {
                                    Ok(imported) => {
                                        let count = imported.len();
                                        if let Some(first) = imported.first() {
                                            self.instrument_setup_percussion_lines =
                                                first.lines.clone();
                                        }
                                        for p in imported {
                                            crate::presets::add_or_update_drum_preset(
                                                &mut self.drum_kit_presets,
                                                p,
                                            );
                                        }
                                        let _ = crate::presets::save_drum_presets_to_user_config(
                                            &self.drum_kit_presets,
                                        );
                                        self.preset_status_msg = Some(format!(
                                            "Imported {} kit preset(s) from {}",
                                            count,
                                            path.file_name()
                                                .and_then(|s| s.to_str())
                                                .unwrap_or("file")
                                        ));
                                    }
                                    Err(e) => {
                                        self.preset_status_msg = Some(e);
                                    }
                                }
                            }
                            Err(e) => {
                                self.preset_status_msg =
                                    Some(format!("Failed to read file: {}", e));
                            }
                        }
                    }
                    if self.preset_dialog_return_to_embedded {
                        self.setup_embedded_percussion_lines =
                            self.instrument_setup_percussion_lines.clone();
                        self.setup_embedded_form = Some(*form);
                        self.active_dialog = ActiveDialog::None;
                        self.preset_dialog_return_to_embedded = false;
                    } else {
                        self.active_dialog = ActiveDialog::InstrumentSetup(form);
                    }
                }
                DialogAction::ExportSingleDrumPresetYaml => {
                    let matched_name = self
                        .drum_kit_presets
                        .iter()
                        .find(|p| p.lines == self.instrument_setup_percussion_lines)
                        .map(|p| p.name.clone())
                        .unwrap_or_else(|| {
                            let n = self.instrument_setup_name_buf.trim();
                            if n.is_empty() {
                                format!(
                                    "Custom Drum Kit ({}-line)",
                                    self.instrument_setup_percussion_lines.len()
                                )
                            } else {
                                n.to_string()
                            }
                        });
                    let mut preset_lines = self.instrument_setup_percussion_lines.clone();
                    crate::presets::normalize_percussion_line_ids(&mut preset_lines);
                    let preset = crate::presets::DrumKitPreset {
                        name: matched_name,
                        lines: preset_lines,
                    };
                    if let Ok(yaml) = crate::presets::serialize_drum_preset_to_yaml(&preset) {
                        if let Some(path) = rfd::FileDialog::new()
                            .set_file_name("drum_kit_preset.yaml")
                            .add_filter("YAML Drum Kit Preset", &["yaml", "yml"])
                            .save_file()
                        {
                            if let Err(e) = crate::rebar::atomic_write_file(&path, yaml.as_bytes())
                            {
                                self.preset_status_msg =
                                    Some(format!("Failed to export kit preset: {}", e));
                            } else {
                                self.preset_status_msg =
                                    Some(format!("Exported kit preset '{}'", preset.name));
                            }
                        }
                    }
                }
                DialogAction::ExportAllDrumPresetsYaml => {
                    if let Ok(yaml) = crate::presets::serialize_drum_presets_list_to_yaml(
                        &self.drum_kit_presets,
                    ) {
                        if let Some(path) = rfd::FileDialog::new()
                            .set_file_name("drum_kit_presets.yaml")
                            .add_filter("YAML Drum Kit Presets List", &["yaml", "yml"])
                            .save_file()
                        {
                            if let Err(e) = crate::rebar::atomic_write_file(&path, yaml.as_bytes())
                            {
                                self.preset_status_msg =
                                    Some(format!("Failed to export kit preset list: {}", e));
                            } else {
                                self.preset_status_msg = Some(format!(
                                    "Exported {} kit presets to YAML",
                                    self.drum_kit_presets.len()
                                ));
                            }
                        }
                    }
                }
                DialogAction::DiscardChangesSave { target } => {
                    if self.save_file() {
                        match target {
                            DiscardTarget::NewProject => self.prompt_new_tab_instrument_setup(),
                            DiscardTarget::OpenFile => {
                                self.perform_open_file();
                            }
                        }
                    }
                }
                DialogAction::DiscardChangesSaveAs { target } => {
                    if self.save_as_file() {
                        match target {
                            DiscardTarget::NewProject => self.prompt_new_tab_instrument_setup(),
                            DiscardTarget::OpenFile => {
                                self.perform_open_file();
                            }
                        }
                    }
                }
                DialogAction::DiscardChangesProceed { target } => {
                    match target {
                        DiscardTarget::NewProject => self.prompt_new_tab_instrument_setup(),
                        DiscardTarget::OpenFile => {
                            self.perform_open_file();
                        }
                    }
                }
                DialogAction::ApplyScoreInfo { title, subtitle, composer } => {
                    self.mutate_doc(|doc| {
                        doc.global.title = if title.trim().is_empty() { None } else { Some(title.trim().to_string()) };
                        doc.global.subtitle = if subtitle.trim().is_empty() { None } else { Some(subtitle.trim().to_string()) };
                        doc.global.composer = if composer.trim().is_empty() { None } else { Some(composer.trim().to_string()) };
                        Some(())
                    });
                }
                DialogAction::ApplyPageSetup {
                    page_size,
                    orientation,
                    margins,
                } => {
                    self.action_apply_page_setup(page_size, orientation, margins);
                }
                DialogAction::ApplyNaturalHarmonic {
                    event_idx,
                    string,
                    touch,
                    sounding_pitch,
                } => {
                    let p_idx = self.selected_part_idx;
                    let mut doc = match self.parsed_mnx.clone() {
                        Some(d) => d,
                        None => return,
                    };
                    let flattened = doc.get_flattened_event_paths_for_part(p_idx);
                    if event_idx < flattened.len() {
                        let cur_path = flattened[event_idx];
                        let mut matched_idx = None;
                        if let Some(ev) = doc.get_event_mut_at_part_path(p_idx, cur_path) {
                            let note_idx = ev
                                .notes
                                .iter()
                                .position(|n| n.string == Some(string))
                                .or_else(|| {
                                    if ev.notes.len() == 1 {
                                        Some(0)
                                    } else {
                                        None
                                    }
                                });

                            if let Some(idx) = note_idx {
                                matched_idx = Some(idx);
                                let note = &mut ev.notes[idx];
                                if note.string.is_none() {
                                    note.string = Some(string);
                                }
                                if touch.fract().abs() > 1e-4 {
                                    note.decimal_fret = Some(touch);
                                    note.fret = Some(touch.round() as i32);
                                } else {
                                    note.fret = Some(touch as i32);
                                    note.decimal_fret = None;
                                }
                                note.harmonic = Some(crate::mnx::Harmonic {
                                    touch,
                                    sounding_note: Box::new(crate::mnx::Note {
                                        id: None,
                                        pitch: sounding_pitch,
                                        accidental_display: None,
                                        ties: None,
                                        comment: None,
                                        ext: crate::mnx::NoteExt::default(),
                                    }),
                                });
                            }
                        }
                        self.apply_mutated_doc(doc);
                        self.selected_event_idx = Some(event_idx);
                        self.editing_string = Some(string);
                        if let Some(idx) = matched_idx {
                            self.selected_note_idx_in_event = Some(idx);
                        }
                        self.preview_selected_sound();
                    }
                }
                DialogAction::InsertEnding {
                    start_m,
                    end_m,
                    times,
                } => {
                    let prev_max = if let Some(doc) = &self.parsed_mnx {
                        doc.get_prior_ending_max(start_m)
                    } else {
                        None
                    }
                    .unwrap_or(0);
                    let start_num = prev_max + 1;
                    let numbers: Vec<u32> = (start_num..(start_num + times)).collect();
                    let duration = (end_m - start_m + 1) as u32;
                    let ending_val =
                        format!("{{ duration: {}, numbers: {:?} }}", duration, numbers);
                    self.mutate_doc(|doc| {
                        crate::yaml_editor::set_global_measure_property_in_doc(
                            doc,
                            start_m,
                            "ending",
                            &ending_val,
                        );
                        crate::yaml_editor::set_global_measure_property_in_doc(
                            doc,
                            end_m,
                            "repeatEnd",
                            "{}",
                        );
                        Some(())
                    });
                }
                DialogAction::RemoveEnding { start_m } => {
                    self.mutate_doc(|doc| {
                        crate::yaml_editor::set_global_measure_property_in_doc(
                            doc,
                            start_m,
                            "ending",
                            "",
                        );
                        Some(())
                    });
                }
                DialogAction::ApplyTextMarking { event_idx, marking } => {
                    let p_idx = self.selected_part_idx;
                    let markings = marking.into_iter().collect();
                    self.mutate_doc(|doc| {
                        if crate::yaml_editor::set_event_text_markings_in_doc_part(
                            doc, p_idx, event_idx, markings,
                        ) {
                            Some(())
                        } else {
                            None
                        }
                    });
                }
                DialogAction::StartWavExport(opts) => {
                    self.start_wav_export_with_options(opts);
                }
        }
    }

    pub(crate) fn render_synth_lab_window(&mut self, ctx: &egui::Context) {
        crate::gui::synth_editor::render_synth_editor_window(self, ctx);
    }

    pub(crate) fn apply_custom_fretboard_state(
        &mut self,
        state: crate::fretboard_editor::FretboardEditorState,
    ) {
        let p_idx = self.selected_part_idx;
        let mut doc = match self.parsed_mnx.clone() {
            Some(d) => d,
            None => return,
        };
        if p_idx >= doc.parts.len() {
            return;
        }

        let any_ratio_or_cents_tuning = doc.parts[p_idx]
            .ext
            .tuning
            .as_ref()
            .map(|tunings| tunings.iter().any(|t| t.pitch.is_ratio_or_cents_step()))
            .unwrap_or(false);

        let need_ref_note = if state.frets.is_empty() {
            doc.parts[p_idx].ext.custom_frets = None;
            any_ratio_or_cents_tuning
        } else {
            let alter_mode = crate::fretboard_editor::classify_fretboard_alter_mode(
                &state.frets,
                state.reference_frequency_hz,
            );
            doc.parts[p_idx].ext.custom_frets = Some(state.frets);
            if any_ratio_or_cents_tuning
                || matches!(
                    alter_mode,
                    crate::fretboard_editor::CustomFretboardAlterMode::PureRatio { .. }
                )
            {
                doc.parts[p_idx].ext.micro_fret_divisions = None;
                doc.parts[p_idx].ext.fret_step_multiplier = None;
            } else {
                if doc.parts[p_idx].ext.micro_fret_divisions.is_none() {
                    if let Some(edo) = doc.parts[p_idx].detect_tuning_edo() {
                        doc.parts[p_idx].ext.micro_fret_divisions = Some(edo);
                    }
                }
                if doc.parts[p_idx].ext.fret_step_multiplier.is_none() {
                    if let Some(m) = doc.parts[p_idx].detect_step_multiplier() {
                        doc.parts[p_idx].ext.fret_step_multiplier = Some(m);
                    }
                }
            }
            any_ratio_or_cents_tuning
                || matches!(
                    alter_mode,
                    crate::fretboard_editor::CustomFretboardAlterMode::PureRatio { .. }
                )
        };

        if need_ref_note {
            doc.global.ext.tuning = Some(crate::mnx::GlobalTuningExt {
                reference_note: Some(crate::mnx::ReferenceNoteSpec {
                    pitch: crate::mnx::Pitch {
                        step: state.reference_note_step,
                        alter: None,
                        octave: state.reference_note_octave,
                        ext: crate::mnx::PitchExt::default(),
                    },
                    frequency_hz: state.reference_frequency_hz,
                }),
            });
        } else if !doc.parts.iter().any(|p| {
            p.ext
                .tuning
                .as_ref()
                .map(|tunings| tunings.iter().any(|t| t.pitch.is_ratio_or_cents_step()))
                .unwrap_or(false)
                || p.has_custom_frets()
        }) {
            doc.global.ext.tuning = None;
        }

        let part_clone = doc.parts[p_idx].clone();
        let ref_note = doc
            .global
            .ext
            .tuning
            .as_ref()
            .and_then(|t| t.reference_note.as_ref())
            .cloned();

        fn resynthesize_items(
            items: &mut [crate::mnx::SequenceItem],
            part_clone: &crate::mnx::Part,
            ref_note: Option<&crate::mnx::ReferenceNoteSpec>,
        ) {
            for item in items {
                match item {
                    crate::mnx::SequenceItem::Event(ev) => {
                        for note in &mut ev.notes {
                            if let Some(string) = note.string {
                                let eff_fret = note.effective_fret();
                                if let Some(f) = eff_fret {
                                    if let Some(new_pitch) =
                                        crate::yaml_editor::calculate_pitch_for_string_decimal_fret_with_ref(
                                            part_clone, string, f, ref_note,
                                        )
                                    {
                                        note.pitch = new_pitch;
                                    }
                                }
                            }
                        }
                    }
                    crate::mnx::SequenceItem::Tuplet(tup) => {
                        resynthesize_items(&mut tup.content, part_clone, ref_note);
                    }
                    crate::mnx::SequenceItem::Grace(g) => {
                        resynthesize_items(&mut g.content, part_clone, ref_note);
                    }
                }
            }
        }

        for m in &mut doc.parts[p_idx].measures {
            for seq in &mut m.sequences {
                resynthesize_items(&mut seq.content, &part_clone, ref_note.as_ref());
            }
        }

        self.apply_mutated_doc(doc);
    }

    pub(crate) fn translate_instrument_setup(
        &mut self,
        new_num_strings: u8,
        new_edo: u8,
        new_step_multiplier: u8,
        new_tunings: Vec<crate::mnx::StringTuning>,
        tuning_mode: InstrumentTuningMode,
        custom_fretboard: Option<crate::fretboard_editor::FretboardEditorState>,
    ) {
        let p_idx = self.selected_part_idx;
        let mut doc = match self.parsed_mnx.clone() {
            Some(d) => d,
            None => return,
        };
        if p_idx >= doc.parts.len() {
            return;
        }

        let old_doc = doc.clone();
        let old_part = doc.parts[p_idx].clone();
        let old_edo = old_part.edo() as u32;
        let old_has_custom = old_part.has_custom_frets();
        let old_is_ratio = old_part
            .ext
            .tuning
            .as_ref()
            .is_some_and(|t| t.iter().any(|st| st.pitch.is_ratio_or_cents_step()));
        let new_has_custom = custom_fretboard
            .as_ref()
            .is_some_and(|fb| !fb.frets.is_empty());
        let new_is_ratio = tuning_mode == InstrumentTuningMode::RatioCents
            || new_tunings.iter().any(|st| st.pitch.is_ratio_or_cents_step());
        let use_freq_translation =
            old_has_custom || old_is_ratio || new_has_custom || new_is_ratio;

        let old_tuning = crate::edo::EdoTuning::new(old_edo);
        let new_tuning = crate::edo::EdoTuning::new(new_edo as u32);
        let step_mult = (new_step_multiplier.max(1)) as i32;

        if doc.parts[p_idx].name.is_none() {
            doc.parts[p_idx].name = Some(format!("Instrument {}", p_idx + 1));
        }

        doc.parts[p_idx].ext.tuning = Some(new_tunings.clone());
        let need_ref_note = if let Some(mut fb_state) = custom_fretboard {
            fb_state.sync_num_strings(new_num_strings);
            if !fb_state.frets.is_empty() {
                let alter_mode = crate::fretboard_editor::classify_fretboard_alter_mode(
                    &fb_state.frets,
                    fb_state.reference_frequency_hz,
                );
                let is_pure_ratio = matches!(
                    alter_mode,
                    crate::fretboard_editor::CustomFretboardAlterMode::PureRatio { .. }
                );
                doc.parts[p_idx].ext.custom_frets = Some(fb_state.frets);
                if new_is_ratio || is_pure_ratio {
                    doc.parts[p_idx].ext.micro_fret_divisions = None;
                    doc.parts[p_idx].ext.fret_step_multiplier = None;
                } else {
                    doc.parts[p_idx].ext.micro_fret_divisions = Some(new_edo);
                    doc.parts[p_idx].ext.fret_step_multiplier = Some(new_step_multiplier);
                }
                if new_is_ratio || is_pure_ratio {
                    Some((
                        fb_state.reference_note_step,
                        fb_state.reference_note_octave,
                        fb_state.reference_frequency_hz,
                    ))
                } else {
                    None
                }
            } else {
                doc.parts[p_idx].ext.custom_frets = None;
                if new_is_ratio {
                    doc.parts[p_idx].ext.micro_fret_divisions = None;
                    doc.parts[p_idx].ext.fret_step_multiplier = None;
                    Some((
                        fb_state.reference_note_step,
                        fb_state.reference_note_octave,
                        fb_state.reference_frequency_hz,
                    ))
                } else {
                    doc.parts[p_idx].ext.micro_fret_divisions = Some(new_edo);
                    doc.parts[p_idx].ext.fret_step_multiplier = Some(new_step_multiplier);
                    None
                }
            }
        } else {
            doc.parts[p_idx].ext.custom_frets = None;
            if new_is_ratio {
                doc.parts[p_idx].ext.micro_fret_divisions = None;
                doc.parts[p_idx].ext.fret_step_multiplier = None;
            } else {
                doc.parts[p_idx].ext.micro_fret_divisions = Some(new_edo);
                doc.parts[p_idx].ext.fret_step_multiplier = Some(new_step_multiplier);
            }
            None
        };

        if let Some((ref_step, ref_oct, ref_hz)) = need_ref_note {
            doc.global.ext.tuning = Some(crate::mnx::GlobalTuningExt {
                reference_note: Some(crate::mnx::ReferenceNoteSpec {
                    pitch: crate::mnx::Pitch {
                        step: ref_step,
                        alter: None,
                        octave: ref_oct,
                        ext: crate::mnx::PitchExt::default(),
                    },
                    frequency_hz: ref_hz,
                }),
            });
        } else if !doc.parts.iter().any(|p| {
            p.ext
                .tuning
                .as_ref()
                .is_some_and(|tunings| tunings.iter().any(|t| t.pitch.is_ratio_or_cents_step()))
                || p.has_custom_frets()
        }) {
            doc.global.ext.tuning = None;
        }

        if let Some(s) = self.editing_string {
            if s > new_num_strings {
                self.editing_string = Some(new_num_strings.max(1));
            }
        }

        let part_clone = doc.parts[p_idx].clone();

        if use_freq_translation {
            let old_table =
                crate::tuning_table::FretboardFrequencyTable::from_doc_part(&old_doc, &old_part);
            let new_table =
                crate::tuning_table::FretboardFrequencyTable::from_doc_part(&doc, &part_clone);
            let ref_note = doc
                .global
                .ext
                .tuning
                .as_ref()
                .and_then(|t| t.reference_note.as_ref())
                .cloned();

            let mut candidates_by_string: std::collections::HashMap<u8, Vec<(f64, f64)>> =
                std::collections::HashMap::new();
            for s in 1..=new_num_strings {
                let mut cands = Vec::new();
                let Some(open_hz) = new_table
                    .get_hz(s, 0)
                    .or_else(|| part_clone.get_string_tuning(s).map(|p| new_table.pitch_to_hz(&p)))
                else {
                    continue;
                };
                cands.push((0.0, open_hz));
                if let Some(custom_frets) = part_clone.ext.custom_frets.as_ref() {
                    if !custom_frets.is_empty() {
                        for cf in custom_frets {
                            if cf.has_string(s) {
                                let hz = open_hz * 2.0_f64.powf(cf.cents() / 1200.0);
                                cands.push((cf.fret_number, hz));
                            }
                        }
                    } else {
                        for f in 1..=(new_table.max_fret as i32) {
                            if let Some(hz) = new_table.get_hz(s, f) {
                                cands.push((f as f64, hz));
                            }
                        }
                    }
                } else {
                    for f in 1..=(new_table.max_fret as i32) {
                        if let Some(hz) = new_table.get_hz(s, f) {
                            cands.push((f as f64, hz));
                        }
                    }
                }
                candidates_by_string.insert(s, cands);
            }

            #[allow(clippy::too_many_arguments)]
            fn translate_items_freq(
                items: &mut [crate::mnx::SequenceItem],
                old_part: &crate::mnx::Part,
                new_part: &crate::mnx::Part,
                old_table: &crate::tuning_table::FretboardFrequencyTable,
                candidates_by_string: &std::collections::HashMap<u8, Vec<(f64, f64)>>,
                new_num_strings: u8,
                ref_note: Option<&crate::mnx::ReferenceNoteSpec>,
            ) {
                let best_on_string = |s: u8, target_hz: f64| -> Option<(f64, f64)> {
                    let cands = candidates_by_string.get(&s)?;
                    let mut best: Option<(f64, f64)> = None;
                    for &(fret_num, hz) in cands {
                        let err = 1200.0 * (hz / target_hz).log2().abs();
                        if best.is_none_or(|(_, best_err)| err < best_err) {
                            best = Some((fret_num, err));
                        }
                    }
                    best
                };

                for item in items {
                    match item {
                        crate::mnx::SequenceItem::Event(ev) => {
                            let mut used_strings = std::collections::HashSet::new();
                            for note in &ev.notes {
                                if let Some(s) = note.string {
                                    if s <= new_num_strings {
                                        used_strings.insert(s);
                                    }
                                }
                            }

                            for note in &mut ev.notes {
                                if let Some(string) = note.string {
                                    if note.effective_fret().is_some() {
                                        let target_hz = old_table
                                            .note_to_frequency_hz(old_part, note)
                                            .unwrap_or_else(|| old_table.pitch_to_hz(&note.pitch));

                                        let mut best_string = string;
                                        let mut best_fret = 0.0_f64;
                                        let mut chosen = false;

                                        if string <= new_num_strings {
                                            let open_hz = candidates_by_string
                                                .get(&string)
                                                .and_then(|v| v.first())
                                                .map(|&(_, hz)| hz)
                                                .unwrap_or(0.0);
                                            if target_hz >= open_hz * 2.0_f64.powf(-25.0 / 1200.0) {
                                                if let Some((f, err)) =
                                                    best_on_string(string, target_hz)
                                                {
                                                    if err <= 60.0 {
                                                        best_string = string;
                                                        best_fret = f;
                                                        chosen = true;
                                                    }
                                                }
                                            }
                                        }

                                        if !chosen {
                                            used_strings.remove(&string);
                                            let mut best_overall: Option<(u8, f64, f64)> = None;
                                            for s in 1..=new_num_strings {
                                                if used_strings.contains(&s) {
                                                    continue;
                                                }
                                                if let Some((f, err)) =
                                                    best_on_string(s, target_hz)
                                                {
                                                    if best_overall
                                                        .is_none_or(|(_, _, berr)| err < berr)
                                                    {
                                                        best_overall = Some((s, f, err));
                                                    }
                                                }
                                            }
                                            if let Some((s, f, _)) = best_overall {
                                                best_string = s;
                                                best_fret = f;
                                            } else {
                                                best_string = string.min(new_num_strings.max(1));
                                                best_fret = best_on_string(best_string, target_hz)
                                                    .map(|(f, _)| f)
                                                    .unwrap_or(0.0);
                                            }
                                            used_strings.insert(best_string);
                                        }

                                        let int_fret = best_fret.round().max(0.0) as i32;
                                        let is_decimal =
                                            (best_fret - (int_fret as f64)).abs() >= 0.05;
                                        note.string = Some(best_string);
                                        note.fret = Some(int_fret);
                                        note.decimal_fret = if is_decimal {
                                            Some((best_fret * 10.0).round() / 10.0)
                                        } else {
                                            None
                                        };
                                        if let Some(new_pitch) =
                                            crate::yaml_editor::calculate_pitch_for_string_decimal_fret_with_ref(
                                                new_part,
                                                best_string,
                                                best_fret.max(0.0),
                                                ref_note,
                                            )
                                        {
                                            note.pitch = new_pitch;
                                        }
                                    } else {
                                        let mut best_string = string;
                                        if string > new_num_strings {
                                            best_string = (1..=new_num_strings)
                                                .rev()
                                                .find(|s| !used_strings.contains(s))
                                                .unwrap_or(new_num_strings.max(1));
                                            used_strings.insert(best_string);
                                            note.string = Some(best_string);
                                        }
                                        if let Some(st_pitch) =
                                            new_part.get_string_tuning(best_string)
                                        {
                                            note.pitch = st_pitch;
                                        }
                                    }
                                }
                            }
                        }
                        crate::mnx::SequenceItem::Tuplet(tup) => {
                            translate_items_freq(
                                &mut tup.content,
                                old_part,
                                new_part,
                                old_table,
                                candidates_by_string,
                                new_num_strings,
                                ref_note,
                            );
                        }
                        crate::mnx::SequenceItem::Grace(g) => {
                            translate_items_freq(
                                &mut g.content,
                                old_part,
                                new_part,
                                old_table,
                                candidates_by_string,
                                new_num_strings,
                                ref_note,
                            );
                        }
                    }
                }
            }

            for m in &mut doc.parts[p_idx].measures {
                for seq in &mut m.sequences {
                    translate_items_freq(
                        &mut seq.content,
                        &old_part,
                        &part_clone,
                        &old_table,
                        &candidates_by_string,
                        new_num_strings,
                        ref_note.as_ref(),
                    );
                }
            }

            self.apply_mutated_doc(doc);
            return;
        }

        fn translate_items(
            items: &mut [crate::mnx::SequenceItem],
            part_clone: &crate::mnx::Part,
            old_tuning: &crate::edo::EdoTuning,
            new_tuning: &crate::edo::EdoTuning,
            new_num_strings: u8,
            step_mult: i32,
            new_tunings: &[crate::mnx::StringTuning],
        ) {
            for item in items {
                match item {
                    crate::mnx::SequenceItem::Event(ev) => {
                        let mut used_strings = std::collections::HashSet::new();
                        for note in &ev.notes {
                            if let Some(s) = note.string {
                                if s <= new_num_strings {
                                    used_strings.insert(s);
                                }
                            }
                        }

                        for note in &mut ev.notes {
                            if let (Some(string), Some(_fret)) = (note.string, note.fret) {
                                let target_steps = old_tuning.pitch_to_steps(&note.pitch);
                                let old_semitones =
                                    old_tuning.step_semitones * target_steps as f64;
                                let new_target_steps =
                                    (old_semitones / new_tuning.step_semitones).round() as i32;

                                let mut best_string = string;
                                let mut new_fret = -1;

                                if string <= new_num_strings {
                                    if let Some(st_pitch) = part_clone.get_string_tuning(string) {
                                        let base_steps = new_tuning.pitch_to_steps(&st_pitch);
                                        let diff = new_target_steps - base_steps;
                                        new_fret =
                                            (diff as f32 / step_mult as f32).round() as i32;
                                    }
                                }

                                if new_fret < 0 {
                                    used_strings.remove(&string);
                                    let mut found = false;
                                    for t in new_tunings {
                                        if !used_strings.contains(&t.string) {
                                            let alt_base = new_tuning.pitch_to_steps(&t.pitch);
                                            let alt_diff = new_target_steps - alt_base;
                                            let alt_fret =
                                                (alt_diff as f32 / step_mult as f32).round() as i32;
                                            if alt_fret >= 0 {
                                                best_string = t.string;
                                                new_fret = alt_fret;
                                                found = true;
                                                break;
                                            }
                                        }
                                    }
                                    if !found {
                                        // Fallback: pick lowest-pitched unused string (or clamp string) at fret 0
                                        if let Some(t) = new_tunings
                                            .iter()
                                            .filter(|t| !used_strings.contains(&t.string))
                                            .min_by_key(|t| new_tuning.pitch_to_steps(&t.pitch))
                                        {
                                            best_string = t.string;
                                        } else {
                                            best_string = string.min(new_num_strings.max(1));
                                        }
                                        new_fret = 0;
                                    }
                                    used_strings.insert(best_string);
                                }

                                let final_fret = new_fret.max(0);
                                note.string = Some(best_string);
                                note.fret = Some(final_fret);
                                note.decimal_fret = None;

                                if let Some(final_st_pitch) =
                                    part_clone.get_string_tuning(best_string)
                                {
                                    let final_base_steps =
                                        new_tuning.pitch_to_steps(&final_st_pitch);
                                    let actual_steps = final_base_steps + final_fret * step_mult;
                                    note.pitch = new_tuning.steps_to_pitch(actual_steps);
                                } else {
                                    note.pitch = new_tuning.steps_to_pitch(new_target_steps);
                                }
                            } else if let Some(string) = note.string {
                                // Muted note or note without fret
                                let mut best_string = string;
                                if string > new_num_strings {
                                    best_string = (1..=new_num_strings)
                                        .rev()
                                        .find(|s| !used_strings.contains(s))
                                        .unwrap_or(new_num_strings.max(1));
                                    used_strings.insert(best_string);
                                    note.string = Some(best_string);
                                }
                                if let Some(st_pitch) = part_clone.get_string_tuning(best_string) {
                                    note.pitch = st_pitch;
                                }
                            }
                        }
                    }
                    crate::mnx::SequenceItem::Tuplet(tup) => {
                        translate_items(
                            &mut tup.content,
                            part_clone,
                            old_tuning,
                            new_tuning,
                            new_num_strings,
                            step_mult,
                            new_tunings,
                        );
                    }
                    crate::mnx::SequenceItem::Grace(g) => {
                        translate_items(
                            &mut g.content,
                            part_clone,
                            old_tuning,
                            new_tuning,
                            new_num_strings,
                            step_mult,
                            new_tunings,
                        );
                    }
                }
            }
        }

        for m in &mut doc.parts[p_idx].measures {
            for seq in &mut m.sequences {
                translate_items(
                    &mut seq.content,
                    &part_clone,
                    &old_tuning,
                    &new_tuning,
                    new_num_strings,
                    step_mult,
                    &new_tunings,
                );
            }
        }

        self.apply_mutated_doc(doc);
    }
}
