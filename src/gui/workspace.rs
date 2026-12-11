//! Phase 2 Studio Workspace surfaces for `guitab`:
//! - Collapsible **Left Vertical Notation Palette** (grouped original icons in theme-aware pills)
//! - Dorico-style **`Setup`** workspace (score metadata, instruments, MIDI routing, Grid Controllers)
//! - Shared **`render_midi_routing_contents`** & **`render_grid_controllers_contents`** panels
//! - **24px Bottom Status Bar** (`render_status_bar`)

use super::*;
use crate::gui::theme::{ThemeColor, UiThemeTokens};
use crate::gui::widgets::{inspector_section_card, mode_badge, pill_icon_button, toolbar_pill_group};
use eframe::egui::{self, Color32};

impl MnxEditorApp {
    /// Returns the live theme tokens matching `self.theme` (or `ui` visuals fallback in isolated tests).
    pub(crate) fn active_theme(&self, ui: &egui::Ui) -> UiThemeTokens {
        if !self.theme.dirty {
            self.theme.tokens.clone()
        } else {
            UiThemeTokens::from_ui(ui)
        }
    }

    pub(crate) fn open_score_info_dialog(&mut self) {
        let title = self
            .parsed_mnx
            .as_ref()
            .and_then(|d| d.score_title())
            .unwrap_or("")
            .to_string();
        let subtitle = self
            .parsed_mnx
            .as_ref()
            .and_then(|d| d.score_subtitle())
            .unwrap_or("")
            .to_string();
        let composer = self
            .parsed_mnx
            .as_ref()
            .and_then(|d| d.score_composer())
            .unwrap_or("")
            .to_string();
        self.active_dialog = ActiveDialog::ScoreInfo {
            title,
            subtitle,
            composer,
        };
    }

    pub(crate) fn open_page_setup_dialog(&mut self) {
        let layout_cfg = self.parsed_mnx.as_ref().and_then(|d| d.layout.as_ref());
        let page_size = layout_cfg
            .map(|l| l.page_size.clone())
            .unwrap_or_else(|| "letter".to_string());
        let orientation = layout_cfg
            .map(|l| l.orientation.clone())
            .unwrap_or_else(|| "portrait".to_string());
        let margins = layout_cfg.map(|l| l.margins.clone()).unwrap_or_default();
        let use_mm = page_size.eq_ignore_ascii_case("a4");
        self.active_dialog = ActiveDialog::PageSetup {
            page_size,
            orientation,
            margin_top: margins.top,
            margin_bottom: margins.bottom,
            margin_left: margins.left,
            margin_right: margins.right,
            use_mm,
        };
    }

    pub(crate) fn open_insert_time_signature_dialog(&mut self) {
        let mut m_idx = 0;
        if let Some(doc) = &self.parsed_mnx {
            if let Some(part) = doc
                .parts
                .get(self.selected_part_idx)
                .or_else(|| doc.parts.first())
            {
                if let Some(e_idx) = self.selected_event_idx {
                    let mut count = 0;
                    'find_m: for (i, m) in part.measures.iter().enumerate() {
                        for seq in &m.sequences {
                            for _ in seq.flattened_events() {
                                if count == e_idx {
                                    m_idx = i;
                                    break 'find_m;
                                }
                                count += 1;
                            }
                        }
                    }
                }
            }
        }
        self.active_dialog = ActiveDialog::InsertTimeSignature {
            count: 4,
            unit: 4,
            m_idx,
            warning: None,
        };
    }

    fn open_insert_tempo_dialog(&mut self) {
        let start_event_idx = self.selected_event_idx.unwrap_or(0);
        let mut bpm_str = "120".to_string();
        let mut duration_value = "quarter".to_string();
        let mut dots = 0;
        let mut existing_tempo = None;

        if let Some((m_idx, t_idx)) = self.selected_tempo {
            if let Some(doc) = &self.parsed_mnx {
                if let Some(gm) = doc.global.measures.get(m_idx) {
                    if let Some(t) = gm.tempos.get(t_idx) {
                        bpm_str = t.bpm.to_string();
                        duration_value = t.value.base.clone();
                        dots = t.value.dots.unwrap_or(0);
                        existing_tempo = Some((m_idx, t_idx));
                    }
                }
            }
        } else if let Some((m_idx, t_idx, tempo)) = self.find_tempo_at_event(start_event_idx) {
            bpm_str = tempo.bpm.to_string();
            duration_value = tempo.value.base.clone();
            dots = tempo.value.dots.unwrap_or(0);
            existing_tempo = Some((m_idx, t_idx));
        }

        self.active_dialog = ActiveDialog::InsertTempo {
            bpm_str,
            duration_value,
            dots,
            event_idx: start_event_idx,
            existing_tempo,
        };
    }

    fn parse_tempo_change_location_beats(loc: &Option<String>) -> f64 {
        if let Some(s) = loc {
            if let Some((n, d)) = s.split_once('/') {
                if let (Ok(num), Ok(den)) = (n.parse::<f64>(), d.parse::<f64>()) {
                    if den > 0.0 {
                        return (num / den) * 4.0;
                    }
                }
            }
        }
        0.0
    }

    fn compute_tempo_beat_tables(doc: &crate::mnx::MnxDocument, part_idx: usize) -> (Vec<f64>, Vec<f64>) {
        let mut measure_start_beats = Vec::new();
        let mut event_beats = Vec::new();
        let mut cur_beat = 0.0;
        if let Some(part) = doc.parts.get(part_idx).or_else(|| doc.parts.first()) {
            for m in &part.measures {
                measure_start_beats.push(cur_beat);
                let mut measure_beats: f64 = 0.0;
                for seq in &m.sequences {
                    let mut events_scaled = Vec::new();
                    crate::midi::walk_events_with_scaling(&seq.content, &mut events_scaled, 1.0);
                    let mut seq_beat: f64 = 0.0;
                    for (ev, scale) in events_scaled {
                        event_beats.push(cur_beat + seq_beat);
                        seq_beat += crate::validate::duration_to_quarter_beats(&ev.duration) * scale;
                    }
                    measure_beats = measure_beats.max(seq_beat);
                }
                cur_beat += measure_beats;
            }
        }
        (measure_start_beats, event_beats)
    }

    fn resolve_tempo_at_beat(
        doc: &crate::mnx::MnxDocument,
        measure_start_beats: &[f64],
        target_beat: f64,
        exclude_target_id: Option<&str>,
    ) -> f64 {
        let mut resolved = 120.0;
        for (m_idx, gm) in doc.global.measures.iter().enumerate() {
            let m_start = measure_start_beats.get(m_idx).copied().unwrap_or(0.0);
            for t in &gm.tempos {
                if exclude_target_id.is_some() && t.id.as_deref() == exclude_target_id {
                    continue;
                }
                let t_beat = m_start
                    + t.location
                        .as_ref()
                        .map(|p| p.to_quarter_beats())
                        .unwrap_or(0.0);
                if t_beat <= target_beat + 0.001 {
                    resolved = t.bpm;
                }
            }
        }
        resolved
    }

    /// Opens the Ritardando / Accelerando editor for an existing `tempo_change` on measure `m_idx`.
    pub(crate) fn open_tempo_change_dialog_for(&mut self, m_idx: usize, tc_idx: usize) {
        let Some(doc) = &self.parsed_mnx else {
            return;
        };
        let Some(tc) = doc
            .global
            .measures
            .get(m_idx)
            .and_then(|gm| gm.tempo_changes.get(tc_idx))
        else {
            return;
        };

        let (measure_start_beats, event_beats) =
            Self::compute_tempo_beat_tables(doc, self.selected_part_idx);
        let m_start = measure_start_beats.get(m_idx).copied().unwrap_or(0.0);
        let tc_beat = m_start + Self::parse_tempo_change_location_beats(&tc.location);
        let start_bpm =
            Self::resolve_tempo_at_beat(doc, &measure_start_beats, tc_beat, tc.target.as_deref());

        let mut end_bpm = start_bpm;
        let mut dur_beats = 4.0;
        if let Some(tid) = &tc.target {
            'target_lookup: for (m2, gm2) in doc.global.measures.iter().enumerate() {
                let m_start2 = measure_start_beats.get(m2).copied().unwrap_or(0.0);
                for t in &gm2.tempos {
                    if t.id.as_ref() == Some(tid) {
                        let t_beat = m_start2
                            + t.location
                                .as_ref()
                                .map(|p| p.to_quarter_beats())
                                .unwrap_or(0.0);
                        end_bpm = t.bpm;
                        dur_beats = (t_beat - tc_beat).max(0.25);
                        break 'target_lookup;
                    }
                }
            }
        }

        let curve_rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(100.0, 100.0));
        let ce = tc
            .bend
            .as_deref()
            .filter(|b| !b.trim().is_empty())
            .map(|b| crate::curve_editor::parse_bend_string(b, curve_rect))
            .unwrap_or_else(|| crate::curve_editor::MonotonicCurveEditor::new(curve_rect));

        let mut best_idx = 0;
        let mut best_diff = f64::MAX;
        for (idx, &eb) in event_beats.iter().enumerate() {
            let diff = (eb - tc_beat).abs();
            if diff < best_diff {
                best_diff = diff;
                best_idx = idx;
            }
        }

        self.active_dialog = ActiveDialog::InsertTempoChange {
            event_idx: best_idx,
            start_bpm,
            ending_tempo: end_bpm.to_string(),
            duration_beats: dur_beats.to_string(),
            curve_editor: ce,
            existing_target_id: tc.target.clone(),
        };
    }

    fn open_insert_tempo_change_dialog(&mut self) {
        let mut start_event_idx = self
            .selected_event_range_for_part(self.selected_part_idx)
            .map(|(lo, _)| lo)
            .or(self.selected_event_idx)
            .unwrap_or(0);

        let mut default_beats = 4.0;
        if let (Some(_anchor), Some(_current)) = (self.selection_anchor, self.selected_event_idx) {
            if let Some((items, ..)) = self.extract_selected_items() {
                let mut total = 0.0;
                for item in &items {
                    total += item.total_beats();
                }
                if total > 0.0 {
                    default_beats = total;
                }
            }
        }

        let curve_rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(100.0, 100.0));
        let mut ce = crate::curve_editor::MonotonicCurveEditor::new(curve_rect);
        let mut existing_target = None;
        let mut start_bpm_val = 120.0;
        let mut end_bpm_str = "120".to_string();

        if let Some(doc) = &self.parsed_mnx {
            let (measure_start_beats, event_beats) =
                Self::compute_tempo_beat_tables(doc, self.selected_part_idx);
            let cursor_beat = event_beats.get(start_event_idx).copied().unwrap_or(0.0);
            start_bpm_val = Self::resolve_tempo_at_beat(doc, &measure_start_beats, cursor_beat, None);
            end_bpm_str = start_bpm_val.to_string();

            'tc_search: for (m_idx, gm) in doc.global.measures.iter().enumerate() {
                let m_start = measure_start_beats.get(m_idx).copied().unwrap_or(0.0);
                for tc in &gm.tempo_changes {
                    let tc_beat = m_start + Self::parse_tempo_change_location_beats(&tc.location);
                    if cursor_beat >= tc_beat - 0.001 {
                        if let Some(tid) = &tc.target {
                            for (m_idx2, gm2) in doc.global.measures.iter().enumerate() {
                                let m_start2 = measure_start_beats.get(m_idx2).copied().unwrap_or(0.0);
                                for t in &gm2.tempos {
                                    if t.id.as_ref() == Some(tid) {
                                        let t_beat = m_start2
                                            + t.location
                                                .as_ref()
                                                .map(|p| p.to_quarter_beats())
                                                .unwrap_or(0.0);
                                        if cursor_beat <= t_beat + 0.001 {
                                            existing_target = Some(tid.clone());
                                            start_bpm_val = Self::resolve_tempo_at_beat(
                                                doc,
                                                &measure_start_beats,
                                                tc_beat,
                                                Some(tid.as_str()),
                                            );
                                            end_bpm_str = t.bpm.to_string();
                                            default_beats = (t_beat - tc_beat).max(0.25);
                                            if let Some(bend) = &tc.bend {
                                                ce = crate::curve_editor::parse_bend_string(
                                                    bend,
                                                    curve_rect,
                                                );
                                            }

                                            let mut best_idx = 0;
                                            let mut best_diff = f64::MAX;
                                            for (idx, &eb) in event_beats.iter().enumerate() {
                                                let diff = (eb - tc_beat).abs();
                                                if diff < best_diff {
                                                    best_diff = diff;
                                                    best_idx = idx;
                                                }
                                            }
                                            start_event_idx = best_idx;
                                            break 'tc_search;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        self.active_dialog = ActiveDialog::InsertTempoChange {
            event_idx: start_event_idx,
            start_bpm: start_bpm_val,
            ending_tempo: end_bpm_str,
            duration_beats: default_beats.to_string(),
            curve_editor: ce,
            existing_target_id: existing_target,
        };
    }

    /// Renders per-instrument audio routing, MIDI port, latency sync, and channel/percussion mappings.
    /// Returns `true` if any nested `ComboBox` dropdown is open.
    pub(crate) fn render_midi_routing_contents(
        &mut self,
        ui: &mut egui::Ui,
        part_idx_hint: usize,
        show_part_selector: bool,
    ) -> bool {
        let theme = self.active_theme(ui);
        let part_names: Vec<String> = self
            .parsed_mnx
            .as_ref()
            .map(|d| {
                d.parts
                    .iter()
                    .enumerate()
                    .map(|(i, p)| p.display_name(i))
                    .collect()
            })
            .unwrap_or_else(|| vec!["Instrument 1".to_string()]);
        let num_parts = part_names.len();
        let mut dialog_p_idx = part_idx_hint.min(num_parts.saturating_sub(1));
        if show_part_selector {
            self.string_channel_dialog_part_idx = dialog_p_idx;
        }

        let part_combo_id = ui.make_persistent_id("string_channels_part_combo");
        let port_combo_id = ui
            .make_persistent_id(dialog_p_idx)
            .with("string_channels_port_combo");
        let was_any_sc_combo_open = egui::ComboBox::is_open(ui.ctx(), part_combo_id)
            || egui::ComboBox::is_open(ui.ctx(), port_combo_id);

        let is_any_sc_combo_open = ui
            .scope(|ui| {
                ui.spacing_mut().interact_size.y = 18.0;
                ui.spacing_mut().button_padding.y = 2.0;

                if show_part_selector && num_parts > 1 {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("Instrument:").strong());
                        let sel_name = part_names
                            .get(dialog_p_idx)
                            .cloned()
                            .unwrap_or_else(|| format!("Instrument {}", dialog_p_idx + 1));
                        let mut newly_selected_p = None;
                        egui::ComboBox::from_id_salt("string_channels_part_combo")
                            .selected_text(sel_name)
                            .show_ui(ui, |ui| {
                                for (idx, name) in part_names.iter().enumerate() {
                                    if ui.selectable_label(dialog_p_idx == idx, name).clicked() {
                                        newly_selected_p = Some(idx);
                                    }
                                }
                            });
                        if let Some(new_p) = newly_selected_p {
                            if new_p != dialog_p_idx {
                                self.stop_sync_test();
                            }
                            self.string_channel_dialog_part_idx = new_p;
                            self.select_part(new_p);
                            dialog_p_idx = new_p;
                        }
                    });
                    ui.add_space(2.0);
                }

                ui.push_id(dialog_p_idx, |ui| {
                    let mut part_internal = self.is_part_internal_synth_enabled(dialog_p_idx);
                    let mut part_external = self.is_part_external_midi_enabled(dialog_p_idx);
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("Instrument plays through:").strong());
                        if ui
                            .checkbox(&mut part_internal, "Internal Synth")
                            .on_hover_text(
                                "Play this instrument through the built-in microtonal synthesizer",
                            )
                            .changed()
                        {
                            self.set_part_internal_synth(dialog_p_idx, part_internal);
                        }
                        if ui
                            .checkbox(&mut part_external, "External MIDI")
                            .on_hover_text(
                                "Send this instrument to the selected external MIDI port",
                            )
                            .changed()
                        {
                            self.set_part_external_midi(dialog_p_idx, part_external);
                        }
                    });
                    ui.separator();

                    let current_port_id = self.get_part_midi_port(dialog_p_idx);

                    // 1. Per-instrument MIDI Out Device selector + refresh button
                    ui.horizontal(|ui| {
                        ui.label("MIDI Out:");
                        let selected_port_name = current_port_id
                            .and_then(|id| {
                                self.midi_ports
                                    .iter()
                                    .find(|p| p.id == id)
                                    .map(|p| p.name.clone())
                            })
                            .unwrap_or_else(|| {
                                if self.midi_ports.is_empty() {
                                    "No MIDI Out Found".to_string()
                                } else {
                                    "Select Device...".to_string()
                                }
                            });

                        let mut newly_selected_port = None;
                        egui::ComboBox::from_id_salt("string_channels_port_combo")
                            .selected_text(selected_port_name)
                            .width(160.0)
                            .show_ui(ui, |ui| {
                                if self.midi_ports.is_empty() {
                                    ui.label("No devices detected");
                                } else {
                                    for port in &self.midi_ports {
                                        let is_selected = current_port_id == Some(port.id);
                                        if ui.selectable_label(is_selected, &port.name).clicked() {
                                            newly_selected_port = Some(port.id);
                                        }
                                    }
                                }
                            });
                        if let Some(port_id) = newly_selected_port {
                            self.set_part_midi_port(dialog_p_idx, port_id);
                        }

                        if ui
                            .small_button("⟳")
                            .on_hover_text("Refresh MIDI devices")
                            .clicked()
                        {
                            self.midi_ports = crate::midi::get_midi_output_ports();
                            if let Some(port_id) = current_port_id {
                                if !self.midi_ports.iter().any(|p| p.id == port_id) {
                                    if let Some(first_p) = self.midi_ports.first() {
                                        self.set_part_midi_port(dialog_p_idx, first_p.id);
                                    }
                                }
                            } else if let Some(first_p) = self.midi_ports.first() {
                                self.set_part_midi_port(dialog_p_idx, first_p.id);
                            }
                        }
                    });

                    // 1b. Per-MIDI-port Latency Sync Offset + Live Sync Test pulse
                    if let Some(port_id) = current_port_id {
                        let mut offset_ms = self.get_midi_port_sync_offset_ms(port_id);
                        let is_testing = self.midi_player.is_sync_testing()
                            && self.sync_test_target == Some((dialog_p_idx, port_id));
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            ui.label("MIDI");
                            let (arrow_rect, _) = ui.allocate_exact_size(
                                egui::vec2(14.0, 12.0),
                                egui::Sense::hover(),
                            );
                            if ui.is_rect_visible(arrow_rect) {
                                let c = arrow_rect.center();
                                let col = theme.text_secondary.to_color32();
                                let st = egui::Stroke::new(1.4, col);
                                let lx = arrow_rect.min.x + 1.5;
                                let rx = arrow_rect.max.x - 1.5;
                                ui.painter().line_segment(
                                    [egui::pos2(lx, c.y), egui::pos2(rx, c.y)],
                                    st,
                                );
                                ui.painter().line_segment(
                                    [egui::pos2(lx, c.y), egui::pos2(lx + 3.5, c.y - 3.0)],
                                    st,
                                );
                                ui.painter().line_segment(
                                    [egui::pos2(lx, c.y), egui::pos2(lx + 3.5, c.y + 3.0)],
                                    st,
                                );
                                ui.painter().line_segment(
                                    [egui::pos2(rx, c.y), egui::pos2(rx - 3.5, c.y - 3.0)],
                                    st,
                                );
                                ui.painter().line_segment(
                                    [egui::pos2(rx, c.y), egui::pos2(rx - 3.5, c.y + 3.0)],
                                    st,
                                );
                            }
                            ui.label("Synth Sync:");
                            let sync_resp = ui
                                .add(
                                    egui::DragValue::new(&mut offset_ms)
                                        .range(
                                            crate::midi::MIN_MIDI_SYNC_OFFSET_MS
                                                ..=crate::midi::MAX_MIDI_SYNC_OFFSET_MS,
                                        )
                                        .speed(0.5)
                                        .custom_formatter(|v, _| {
                                            let iv = v.round() as i32;
                                            if iv > 0 {
                                                format!("+{} ms", iv)
                                            } else {
                                                format!("{} ms", iv)
                                            }
                                        }),
                                )
                                .on_hover_text(
                                    "Per-MIDI-port latency compensation (saved on this computer).\n\
                                     +ms: Fires MIDI earlier.\n\
                                     -ms: Delays MIDI.\n\
                                     Double-click to reset to 0 ms.",
                                );
                            let sync_double_clicked = sync_resp.double_clicked()
                                || ui.input(|i| {
                                    i.pointer.button_double_clicked(egui::PointerButton::Primary)
                                        && i.pointer
                                            .interact_pos()
                                            .is_some_and(|p| sync_resp.rect.contains(p))
                                });
                            if sync_double_clicked {
                                self.set_midi_port_sync_offset_ms(port_id, 0);
                                ui.memory_mut(|m| m.surrender_focus(sync_resp.id));
                            } else if sync_resp.changed() {
                                self.set_midi_port_sync_offset_ms(port_id, offset_ms);
                            }
                            let clicked_test = if is_testing {
                                let fill = theme.accent_edit.to_color32();
                                let stop_fg = theme.accent_edit.contrasting_text(
                                    theme.icon_active.to_color32(),
                                    Color32::from_rgb(18, 16, 26),
                                );
                                crate::gui::widgets::accent_button_scoped(
                                    ui,
                                    fill,
                                    fill,
                                    stop_fg,
                                    egui::Stroke::NONE,
                                    |ui| {
                                        ui.add(
                                            egui::Button::new(
                                                egui::RichText::new("■ Stop Test")
                                                    .color(stop_fg)
                                                    .strong(),
                                            )
                                            .fill(fill),
                                        )
                                        .on_hover_text(
                                            "Loop a 120 BPM pulse to both Internal Synth and this MIDI port.\n\
                                             Adjust the ms offset by ear until the two attacks lock into one hit.",
                                        )
                                        .clicked()
                                    },
                                )
                            } else {
                                ui.add(egui::Button::new("♪ Sync Test"))
                                    .on_hover_text(
                                        "Loop a 120 BPM pulse to both Internal Synth and this MIDI port.\n\
                                         Adjust the ms offset by ear until the two attacks lock into one hit.",
                                    )
                                    .clicked()
                            };
                            if clicked_test {
                                if is_testing {
                                    self.stop_sync_test();
                                } else {
                                    self.start_sync_test_for_part(dialog_p_idx);
                                }
                            }
                        });
                    }

                    let is_perc_part = self
                        .parsed_mnx
                        .as_ref()
                        .and_then(|d| d.parts.get(dialog_p_idx))
                        .map(|p| p.is_percussion())
                        .unwrap_or(false);

                    if is_perc_part {
                        let mut drum_ch = self
                            .parsed_mnx
                            .as_ref()
                            .and_then(|d| d.parts.get(dialog_p_idx))
                            .map(|p| p.percussion_midi_channel())
                            .unwrap_or(10) as i32;

                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("Drum MIDI Channel:").strong());
                            if ui
                                .add(egui::DragValue::new(&mut drum_ch).range(1..=16).speed(0.1))
                                .on_hover_text(
                                    "MIDI Channel for all percussion hits on this instrument (Standard GM Percussion is Channel 10)",
                                )
                                .changed()
                            {
                                let new_ch = drum_ch.clamp(1, 16) as u8;
                                self.mutate_doc(|doc| {
                                    let part = doc.parts.get_mut(dialog_p_idx)?;
                                    part.ext.midi_channel = Some(new_ch);
                                    Some(())
                                });
                            }
                            if drum_ch != 10 && ui.small_button("Reset to Ch 10").clicked() {
                                self.mutate_doc(|doc| {
                                    let part = doc.parts.get_mut(dialog_p_idx)?;
                                    part.ext.midi_channel = Some(10);
                                    Some(())
                                });
                            }
                        });

                        ui.separator();
                        ui.label(
                            egui::RichText::new("Percussion Line & Symbol MIDI Mapping (General MIDI)")
                                .strong(),
                        );

                        let ordered_lines = self
                            .parsed_mnx
                            .as_ref()
                            .and_then(|d| d.parts.get(dialog_p_idx))
                            .map(|p| {
                                p.ordered_kit_lines()
                                    .into_iter()
                                    .map(|(line_num, cid, comp)| (line_num, cid.to_string(), comp.clone()))
                                    .collect::<Vec<_>>()
                            })
                            .unwrap_or_default();

                        let sym_font_family = theme.font_fret.family.to_egui_family();
                        let sym_badge_fill = theme.bg_highlight.to_color32();
                        let sym_badge_stroke =
                            egui::Stroke::new(1.0, theme.border_subtle.to_color32());
                        let sym_badge_fg = theme.text_primary.to_color32();

                        let render_perc_mapping_row =
                            |ui: &mut egui::Ui, line_label: Option<String>, sym: &str, midi_note: u8| {
                                ui.horizontal(|ui| {
                                    if let Some(lbl) = line_label {
                                        ui.allocate_ui_with_layout(
                                            egui::vec2(54.0, 20.0),
                                            egui::Layout::left_to_right(egui::Align::Center),
                                            |ui| {
                                                ui.set_min_size(egui::vec2(54.0, 20.0));
                                                ui.label(egui::RichText::new(lbl).strong());
                                            },
                                        );
                                    } else {
                                        // Fixed indent spacer so additional symbols align cleanly under the 1st symbol
                                        ui.allocate_exact_size(
                                            egui::vec2(54.0, 20.0),
                                            egui::Sense::hover(),
                                        );
                                    }
                                    egui::Frame::new()
                                        .fill(sym_badge_fill)
                                        .stroke(sym_badge_stroke)
                                        .corner_radius(egui::CornerRadius::same(4))
                                        .inner_margin(egui::Margin::symmetric(6, 1))
                                        .show(ui, |ui| {
                                            ui.allocate_ui_with_layout(
                                                egui::vec2(16.0, 18.0),
                                                egui::Layout::centered_and_justified(
                                                    egui::Direction::LeftToRight,
                                                ),
                                                |ui| {
                                                    ui.label(
                                                        egui::RichText::new(sym)
                                                            .family(sym_font_family.clone())
                                                            .size(13.5)
                                                            .strong()
                                                            .color(sym_badge_fg),
                                                    );
                                                },
                                            );
                                        });
                                    ui.allocate_ui_with_layout(
                                        egui::vec2(62.0, 20.0),
                                        egui::Layout::left_to_right(egui::Align::Center),
                                        |ui| {
                                            ui.label(
                                                egui::RichText::new(format!("MIDI {}", midi_note))
                                                    .monospace()
                                                    .size(11.5)
                                                    .color(theme.text_secondary.to_color32()),
                                            );
                                        },
                                    );
                                    ui.label(
                                        egui::RichText::new(crate::presets::gm_percussion_name(
                                            midi_note,
                                        ))
                                        .size(11.5)
                                        .color(theme.text_muted.to_color32()),
                                    );
                                });
                            };

                        ui.add_space(2.0);
                        for (i, (line_num, _cid, comp)) in ordered_lines.iter().enumerate() {
                            if i > 0 {
                                ui.add_space(2.0);
                                ui.separator();
                            }

                            let def_sym = comp.effective_default_symbol();
                            let cur_sound = comp.sound.unwrap_or(38);
                            render_perc_mapping_row(
                                ui,
                                Some(format!("Line {}", line_num)),
                                def_sym,
                                cur_sound,
                            );
                            for (s, n) in &comp.ext.symbol_sounds {
                                render_perc_mapping_row(ui, None, s, *n);
                            }
                        }
                    } else {
                        // 2. Per-instrument PB Range
                        ui.horizontal(|ui| {
                            ui.label("PB Range: ±");
                            let mut pb_range_val = self.get_part_pitch_bend_range(dialog_p_idx) as i32;
                            if ui
                                .add(
                                    egui::DragValue::new(&mut pb_range_val)
                                        .range(1..=48)
                                        .speed(0.2),
                                )
                                .on_hover_text("Pitch bend range in semitones (1 - 48)")
                                .changed()
                            {
                                let new_pb = pb_range_val.clamp(1, 48) as u8;
                                self.set_part_pitch_bend_range(dialog_p_idx, new_pb);
                            }
                            ui.label("st");
                        });

                        // 3. Per-instrument Mode toggle (Multi-timbral vs MPE)
                        let is_mpe = self.is_part_mpe_mode(dialog_p_idx);
                        let mode_label = if is_mpe {
                            "MIDI mode: MPE"
                        } else {
                            "MIDI mode: Multi-Timbral"
                        };
                        if ui
                            .selectable_label(is_mpe, mode_label)
                            .on_hover_text(
                                "Toggle between Multi-Timbral (channel per string) and MPE mode (Ch 1 Master, Ch 2..n+1 Member channels, default ±48 semitones)",
                            )
                            .clicked()
                        {
                            self.set_part_mpe_mode(dialog_p_idx, !is_mpe);
                        }

                        // 4. Check if total strings sharing this port exceed 15 in MPE mode
                        if is_mpe {
                            let target_port = self.get_part_midi_port(dialog_p_idx).unwrap_or(0);
                            let total_strings_on_port: usize = self
                                .parsed_mnx
                                .as_ref()
                                .map(|d| {
                                    d.parts
                                        .iter()
                                        .enumerate()
                                        .filter(|(pi, p)| {
                                            !p.is_percussion()
                                                && self.get_part_midi_port(*pi).unwrap_or(0)
                                                    == target_port
                                        })
                                        .map(|(_, p)| p.num_strings())
                                        .sum()
                                })
                                .unwrap_or(0);
                            if total_strings_on_port > 15 {
                                ui.colored_label(
                                    theme.status_warn.to_color32(),
                                    format!(
                                        "⚠ {} strings share this port (MPE supports max 15 member channels per port). Assign a second MIDI port above to avoid channel sharing.",
                                        total_strings_on_port
                                    ),
                                );
                            }
                        }

                        ui.separator();

                        // 5. String-to-Channel Mapping Table
                        let target_port = self.get_part_midi_port(dialog_p_idx).unwrap_or(0);
                        let prior_strings_on_port =
                            self.compute_prior_strings_on_port(dialog_p_idx, target_port);
                        let num_strings = self
                            .parsed_mnx
                            .as_ref()
                            .and_then(|d| d.parts.get(dialog_p_idx))
                            .map(|p| p.num_strings())
                            .unwrap_or(6) as u8;

                        if dialog_p_idx == self.selected_part_idx
                            && self
                                .part_runtime(dialog_p_idx)
                                .map(|rt| rt.string_channel_map.is_empty())
                                .unwrap_or(true)
                            && !self.string_channel_map.is_empty()
                        {
                            self.part_runtime_mut(dialog_p_idx).string_channel_map =
                                self.string_channel_map.clone();
                        }

                        ui.label(
                            egui::RichText::new(if is_mpe {
                                "String to MPE Member Channel Mapping (Ch 2-16, Ch 1 is Master)"
                            } else {
                                "String to MIDI Channel Mapping (Ch 1-16)"
                            })
                            .strong(),
                        );
                        ui.separator();
                        let mut map_changed = false;
                        let part_map = &mut self.part_runtime_mut(dialog_p_idx).string_channel_map;
                        for s in 1..=num_strings {
                            ui.horizontal(|ui| {
                                ui.label(format!("String {}:", s));
                                let default_ch = if is_mpe {
                                    2 + ((prior_strings_on_port + s - 1) % 15)
                                } else {
                                    1 + ((prior_strings_on_port + s - 1) % 16)
                                };
                                let current_ch = part_map.entry(s).or_insert(default_ch);
                                let mut ch_val = *current_ch as i32;
                                let (min_ch, max_ch) = if is_mpe { (2, 16) } else { (1, 16) };
                                if ui
                                    .add(
                                        egui::DragValue::new(&mut ch_val)
                                            .range(min_ch..=max_ch)
                                            .speed(0.1),
                                    )
                                    .changed()
                                {
                                    *current_ch = ch_val.clamp(min_ch, max_ch) as u8;
                                    map_changed = true;
                                }
                                ui.label(format!("(Ch {})", ch_val));
                            });
                        }
                        if ui
                            .button(if is_mpe {
                                "Reset to MPE Default"
                            } else {
                                "Reset to Default"
                            })
                            .clicked()
                        {
                            let m = &mut self.part_runtime_mut(dialog_p_idx).string_channel_map;
                            for s in 1..=num_strings {
                                let def_ch = if is_mpe {
                                    2 + ((prior_strings_on_port + s - 1) % 15)
                                } else {
                                    1 + ((prior_strings_on_port + s - 1) % 16)
                                };
                                m.insert(s, def_ch);
                            }
                            map_changed = true;
                        }
                        if (map_changed || dialog_p_idx == self.selected_part_idx)
                            && dialog_p_idx == self.selected_part_idx
                        {
                            if let Some(rt) = self.part_runtime(dialog_p_idx) {
                                self.string_channel_map = rt.string_channel_map.clone();
                            }
                        }
                    }
                });

                egui::ComboBox::is_open(ui.ctx(), part_combo_id)
                    || egui::ComboBox::is_open(ui.ctx(), port_combo_id)
            })
            .inner;

        was_any_sc_combo_open || is_any_sc_combo_open
    }

    /// Renders Grid Controller MIDI inputs, 4-corner calibration buttons, fret offsets, and Just Play toggle.
    /// Returns `true` if any port ComboBox dropdown is open.
    pub(crate) fn render_grid_controllers_contents(&mut self, ui: &mut egui::Ui) -> bool {
        let theme = self.active_theme(ui);
        let was_any_grid_combo_open = (0..crate::grid_input::MAX_GRID_CONTROLLERS).any(|s| {
            let cid = ui.make_persistent_id(format!("toolbar_grid_port_{}", s));
            egui::ComboBox::is_open(ui.ctx(), cid)
        });

        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Grid Controller MIDI Inputs (up to 4)").strong());
            if ui.small_button("🔄 Refresh Ports").clicked() {
                self.midi_input_ports = crate::grid_input::get_midi_input_ports();
            }
        });
        ui.separator();

        let mut row_width: f32 = 0.0;
        let ports_snapshot = self.midi_input_ports.clone();
        let mut slot_port_change: Option<(usize, Option<usize>)> = None;
        for slot_idx in 0..crate::grid_input::MAX_GRID_CONTROLLERS {
            let sel_port_id = self.grid_input.selected_port_ids[slot_idx];
            let row_resp = ui.horizontal(|ui| {
                ui.label(egui::RichText::new(format!("Grid {}:", slot_idx + 1)).strong());
                let current_label = sel_port_id
                    .and_then(|id| ports_snapshot.iter().find(|p| p.id == id))
                    .map(|p| p.name.clone())
                    .unwrap_or_else(|| "Disconnected".to_string());

                egui::ComboBox::from_id_salt(format!("toolbar_grid_port_{}", slot_idx))
                    .selected_text(current_label)
                    .width(150.0)
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_label(sel_port_id.is_none(), "Disconnected")
                            .clicked()
                        {
                            slot_port_change = Some((slot_idx, None));
                        }
                        for port in &ports_snapshot {
                            if ui
                                .selectable_label(sel_port_id == Some(port.id), &port.name)
                                .clicked()
                            {
                                slot_port_change = Some((slot_idx, Some(port.id)));
                            }
                        }
                    });

                ui.label("Fret Offset:");
                let mut fret_offset = self.grid_input.slots[slot_idx].fret_offset;
                let prev_offset = fret_offset;
                if ui.small_button("-").clicked() {
                    fret_offset = (fret_offset - 1).max(0);
                }
                ui.add(
                    egui::DragValue::new(&mut fret_offset)
                        .range(0..=48)
                        .speed(0.2),
                );
                if ui.small_button("+").clicked() {
                    fret_offset = (fret_offset + 1).min(48);
                }
                if fret_offset != prev_offset {
                    self.grid_input.set_fret_offset(slot_idx, fret_offset);
                    self.live_play_dirty = true;
                }
            });
            row_width = row_width.max(row_resp.response.rect.width());
        }
        if let Some((s_idx, pid)) = slot_port_change {
            if let Err(err) = self
                .grid_input
                .connect_slot(s_idx, pid, Some(ui.ctx().clone()))
            {
                self.midi_status_msg = Some(err);
            }
        }

        ui.separator();

        // 4 equally divided calibration rectangles matching content width
        ui.horizontal(|ui| {
            let total_width = row_width.max(260.0);
            let num_slots = crate::grid_input::MAX_GRID_CONTROLLERS as f32;
            let spacing = ui.spacing().item_spacing.x;
            let btn_width = ((total_width - (num_slots - 1.0) * spacing) / num_slots)
                .floor()
                .max(40.0);
            let btn_size = egui::vec2(btn_width, 42.0);

            for slot_idx in 0..crate::grid_input::MAX_GRID_CONTROLLERS {
                let is_slot_calibrating = self
                    .grid_input
                    .active_calibration
                    .map(|(s, _, _)| s == slot_idx)
                    .unwrap_or(false);

                let mut btn = egui::Button::new(
                    egui::RichText::new(format!("Calibrate\nGrid {}", slot_idx + 1))
                        .size(11.0)
                        .strong(),
                )
                .min_size(btn_size);

                if is_slot_calibrating {
                    btn = btn
                        .stroke(egui::Stroke::new(2.0, theme.accent_edit.to_color32()))
                        .fill(theme.accent_edit.with_alpha(40).to_color32());
                }

                if ui.add(btn).clicked() {
                    if is_slot_calibrating {
                        self.grid_input.cancel_calibration();
                    } else {
                        self.grid_input.start_calibration(slot_idx);
                    }
                }
            }
        });

        ui.add_space(4.0);
        if let Some((cal_slot, step, _)) = self.grid_input.active_calibration {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(format!("Grid {}: {}", cal_slot + 1, step.prompt_text()))
                        .strong()
                        .color(theme.accent_edit.to_color32()),
                );
                if ui.button("Cancel Calibration").clicked() {
                    self.grid_input.cancel_calibration();
                }
            });
        } else {
            ui.label(
                egui::RichText::new(
                    "Click a rectangle above to calibrate the 4 corners for that controller.",
                )
                .weak()
                .size(11.5),
            );
        }

        // Just Play toggle inside panel for convenience in Setup & Inspector
        ui.separator();
        ui.horizontal(|ui| {
            let can_just_play = self.grid_input.has_connected_and_calibrated_controller();
            let just_play_fg = theme.accent_edit.contrasting_text(
                theme.icon_active.to_color32(),
                Color32::from_rgb(18, 16, 26),
            );
            let resp = if self.grid_input.just_play_mode {
                let fill = theme.accent_edit.to_color32();
                crate::gui::widgets::accent_button_scoped(
                    ui,
                    fill,
                    fill,
                    just_play_fg,
                    egui::Stroke::NONE,
                    |ui| {
                        ui.add_enabled(
                            can_just_play,
                            egui::Button::new(
                                egui::RichText::new("Just Play")
                                    .color(just_play_fg)
                                    .strong(),
                            )
                            .fill(fill),
                        )
                    },
                )
            } else {
                ui.add_enabled(can_just_play, egui::Button::new("Just Play"))
            };
            if can_just_play {
                if resp
                    .on_hover_text(
                        "Toggle Just Play mode: forward grid controller MIDI through internal string/fret pitches to MIDI output without tab interception",
                    )
                    .clicked()
                {
                    let new_state = !self.grid_input.just_play_mode;
                    let note_offs = self.grid_input.set_just_play_mode(new_state);
                    if !note_offs.is_empty() {
                        self.handle_grid_live_play_events(note_offs);
                    }
                }
            } else {
                resp.on_hover_text(
                    "Connect and calibrate at least one grid controller to use Just Play",
                );
            }
            if self.grid_input.just_play_mode {
                crate::gui::panels::paint_status_dot(ui, theme.accent_edit.to_color32());
                ui.label(
                    egui::RichText::new("Active (Bypassing tab)")
                        .size(11.0)
                        .color(theme.accent_edit.to_color32()),
                );
            }
        });

        let is_any_grid_combo_open = (0..crate::grid_input::MAX_GRID_CONTROLLERS).any(|s| {
            let cid = ui.make_persistent_id(format!("toolbar_grid_port_{}", s));
            egui::ComboBox::is_open(ui.ctx(), cid)
        });
        was_any_grid_combo_open || is_any_grid_combo_open
    }

    /// Renders the collapsible Left Vertical Notation Palette (using the original icon artwork inside
    /// grouped `toolbar_pill_group` containers).
    pub(crate) fn render_left_notation_palette(&mut self, ui: &mut egui::Ui) {
        if self.view_mode == ViewMode::Setup {
            return;
        }
        let is_perc_active = self
            .active_part()
            .map(|p| p.is_percussion())
            .unwrap_or(false);

        let theme = self.active_theme(ui);
        let panel_frame = egui::Frame::side_top_panel(ui.style())
            .fill(theme.bg_panel.to_color32())
            .stroke(egui::Stroke::new(1.0, theme.border_subtle.to_color32()))
            .inner_margin(egui::Margin::symmetric(6, 6));

        let palette_arrow_btn =
            |ui: &mut egui::Ui, pointing_right: bool, tooltip: &str| -> egui::Response {
                let (rect, resp) =
                    ui.allocate_exact_size(egui::vec2(22.0, 26.0), egui::Sense::click());
                if ui.is_rect_visible(rect) {
                    let r_sm = egui::CornerRadius::same(
                        theme.radius_sm.round().clamp(0.0, 20.0) as u8,
                    );
                    if resp.hovered() {
                        ui.painter().rect(
                            rect,
                            r_sm,
                            theme.bg_elevated.to_color32(),
                            egui::Stroke::new(1.0, theme.border_strong.to_color32()),
                            egui::StrokeKind::Inside,
                        );
                    }
                    let color = if resp.hovered() {
                        theme.accent_neon.to_color32()
                    } else {
                        theme.icon_default.to_color32()
                    };
                    let c = rect.center();
                    let dir = if pointing_right { 1.0 } else { -1.0 };
                    let stroke = egui::Stroke::new(2.4, color);
                    let dx = 3.5 * dir;
                    let dy = 7.0;
                    ui.painter().line_segment(
                        [egui::pos2(c.x - dx, c.y - dy), egui::pos2(c.x + dx, c.y)],
                        stroke,
                    );
                    ui.painter().line_segment(
                        [egui::pos2(c.x + dx, c.y), egui::pos2(c.x - dx, c.y + dy)],
                        stroke,
                    );
                }
                resp.on_hover_text(tooltip)
            };

        let empty_numpad_slot = |ui: &mut egui::Ui, size: egui::Vec2| {
            let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
            if ui.is_rect_visible(rect) {
                let r_sm =
                    egui::CornerRadius::same(theme.radius_sm.round().clamp(0.0, 20.0) as u8);
                ui.painter().rect(
                    rect.shrink(1.0),
                    r_sm,
                    theme.bg_input.with_alpha(0).to_color32(),
                    egui::Stroke::new(1.0, theme.border_subtle.with_alpha(0).to_color32()),
                    egui::StrokeKind::Inside,
                );
            }
        };

        if !self.show_notation_palette {
            egui::Panel::left("notation_palette")
                .frame(panel_frame)
                .resizable(false)
                .exact_size(34.0)
                .show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        if palette_arrow_btn(ui, true, "Expand Notation Palette").clicked() {
                            self.show_notation_palette = true;
                        }
                    });
                });
            return;
        }

        enum DurationAction {
            Base(&'static str),
            ToggleDot,
        }

        let mut clicked_action: Option<DurationAction> = None;
        let mut rest_clicked = false;
        let mut tuplet_clicked = false;
        let mut grace_clicked = false;
        let mut tie_clicked = false;
        let mut slur_clicked = false;
        let mut tap_clicked = false;
        let mut slide_clicked = false;
        let mut bend_clicked = false;
        let mut harmonic_clicked = false;
        let mut accent_clicked = false;
        let mut arpeggio_up_clicked = false;
        let mut arpeggio_down_clicked = false;
        let mut strum_up_clicked = false;
        let mut strum_down_clicked = false;

        egui::Panel::left("notation_palette")
            .frame(panel_frame)
            .resizable(false)
            .exact_size(124.0)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("Palette")
                            .size(11.5)
                            .strong()
                            .color(theme.text_secondary.to_color32()),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if palette_arrow_btn(ui, false, "Collapse Notation Palette").clicked() {
                            self.show_notation_palette = false;
                        }
                    });
                });
                ui.add_space(4.0);

                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let btn_size = egui::vec2(30.0, 30.0);
                        let icon_size = egui::vec2(24.0, 24.0);

                        let current_dur = self.get_selected_event_duration();
                        let current_base = if let ActiveDialog::CreateTuplet { base, .. } =
                            &self.active_dialog
                        {
                            base.to_lowercase()
                        } else {
                            current_dur
                                .as_ref()
                                .map(|d| d.base.to_lowercase())
                                .unwrap_or_default()
                        };
                        let is_dotted = current_dur
                            .as_ref()
                            .map(|d| {
                                d.dots.unwrap_or(0) > 0
                                    || d.base.contains("dotted")
                                    || d.base.contains('.')
                            })
                            .unwrap_or(false);

                        let is_whole = current_base.contains("whole") || current_base == "1";
                        let is_half = current_base.contains("half") || current_base == "1/2";
                        let is_quarter = current_base.contains("quarter")
                            || current_base == "4th"
                            || current_base == "1/4";
                        let is_eighth = current_base.contains("eighth")
                            || current_base == "8th"
                            || current_base == "1/8";
                        let is_16th = current_base.contains("16th")
                            || current_base.contains("sixteenth")
                            || current_base == "1/16";
                        let is_32nd = current_base.contains("32nd")
                            || current_base.contains("thirtysecond")
                            || current_base == "1/32";
                        let is_64th = current_base.contains("64th")
                            || current_base.contains("sixtyfourth")
                            || current_base == "1/64";

                        let tex_pair = |tex_opt: Option<&egui::TextureHandle>,
                                        ui: &mut egui::Ui,
                                        rect: egui::Rect,
                                        tint: Color32,
                                        fallback: &str| {
                            if let Some(tex) = tex_opt {
                                let img_rect =
                                    egui::Rect::from_center_size(rect.center(), icon_size);
                                egui::Image::new(tex)
                                    .fit_to_exact_size(icon_size)
                                    .tint(tint)
                                    .paint_at(ui, img_rect);
                            } else {
                                ui.painter().text(
                                    rect.center(),
                                    egui::Align2::CENTER_CENTER,
                                    fallback,
                                    egui::FontId::proportional(11.0),
                                    tint,
                                );
                            }
                        };

                        let whole_tex = self.duration_textures.as_ref().map(|t| t.whole.clone());
                        let half_tex = self.duration_textures.as_ref().map(|t| t.half.clone());
                        let quarter_tex = self.duration_textures.as_ref().map(|t| t.quarter.clone());
                        let eighth_tex = self.duration_textures.as_ref().map(|t| t.eighth.clone());
                        let sixteenth_tex =
                            self.duration_textures.as_ref().map(|t| t.sixteenth.clone());
                        let thirty_second_tex = self
                            .duration_textures
                            .as_ref()
                            .map(|t| t.thirty_second.clone());
                        let sixty_fourth_tex = self
                            .duration_textures
                            .as_ref()
                            .map(|t| t.sixty_fourth.clone());
                        let dot_tex = self.duration_textures.as_ref().map(|t| t.dot.clone());

                        // ── 1. Durations (3x3 Numpad Grid: 7/8/9, 4/5/6, 1/2/3) ───────
                        ui.label(
                            egui::RichText::new("Durations")
                                .size(11.0)
                                .strong()
                                .color(theme.text_muted.to_color32()),
                        );
                        toolbar_pill_group(ui, |ui| {
                            ui.vertical(|ui| {
                                // Top row: 7 (Half), 8 (Whole), 9 (reserved)
                                ui.horizontal(|ui| {
                                    if pill_icon_button(
                                        ui,
                                        btn_size,
                                        is_half,
                                        true,
                                        "Half Note",
                                        Some("7"),
                                        |ui, rect, tint| {
                                            tex_pair(half_tex.as_ref(), ui, rect, tint, "H")
                                        },
                                    )
                                    .clicked()
                                    {
                                        clicked_action = Some(DurationAction::Base("half"));
                                    }
                                    if pill_icon_button(
                                        ui,
                                        btn_size,
                                        is_whole,
                                        true,
                                        "Whole Note",
                                        Some("8"),
                                        |ui, rect, tint| {
                                            tex_pair(whole_tex.as_ref(), ui, rect, tint, "W")
                                        },
                                    )
                                    .clicked()
                                    {
                                        clicked_action = Some(DurationAction::Base("whole"));
                                    }
                                    empty_numpad_slot(ui, btn_size);
                                });
                                // Middle row: 4 (16th), 5 (Eighth), 6 (Quarter)
                                ui.horizontal(|ui| {
                                    if pill_icon_button(
                                        ui,
                                        btn_size,
                                        is_16th,
                                        true,
                                        "16th Note",
                                        Some("4"),
                                        |ui, rect, tint| {
                                            tex_pair(sixteenth_tex.as_ref(), ui, rect, tint, "16")
                                        },
                                    )
                                    .clicked()
                                    {
                                        clicked_action = Some(DurationAction::Base("16th"));
                                    }
                                    if pill_icon_button(
                                        ui,
                                        btn_size,
                                        is_eighth,
                                        true,
                                        "Eighth Note",
                                        Some("5"),
                                        |ui, rect, tint| {
                                            tex_pair(eighth_tex.as_ref(), ui, rect, tint, "8th")
                                        },
                                    )
                                    .clicked()
                                    {
                                        clicked_action = Some(DurationAction::Base("eighth"));
                                    }
                                    if pill_icon_button(
                                        ui,
                                        btn_size,
                                        is_quarter,
                                        true,
                                        "Quarter Note",
                                        Some("6"),
                                        |ui, rect, tint| {
                                            tex_pair(quarter_tex.as_ref(), ui, rect, tint, "Q")
                                        },
                                    )
                                    .clicked()
                                    {
                                        clicked_action = Some(DurationAction::Base("quarter"));
                                    }
                                });
                                // Bottom row: 1 (reserved), 2 (64th), 3 (32nd)
                                ui.horizontal(|ui| {
                                    empty_numpad_slot(ui, btn_size);
                                    if pill_icon_button(
                                        ui,
                                        btn_size,
                                        is_64th,
                                        true,
                                        "64th Note",
                                        Some("2"),
                                        |ui, rect, tint| {
                                            tex_pair(
                                                sixty_fourth_tex.as_ref(),
                                                ui,
                                                rect,
                                                tint,
                                                "64",
                                            )
                                        },
                                    )
                                    .clicked()
                                    {
                                        clicked_action = Some(DurationAction::Base("64th"));
                                    }
                                    if pill_icon_button(
                                        ui,
                                        btn_size,
                                        is_32nd,
                                        true,
                                        "32nd Note",
                                        Some("3"),
                                        |ui, rect, tint| {
                                            tex_pair(
                                                thirty_second_tex.as_ref(),
                                                ui,
                                                rect,
                                                tint,
                                                "32",
                                            )
                                        },
                                    )
                                    .clicked()
                                    {
                                        clicked_action = Some(DurationAction::Base("32nd"));
                                    }
                                });
                            });
                        });

                        ui.add_space(4.0);
                        // ── 2. Separated Modifier Pill Group (Dot, Rest, Tuplet, Grace, Tie) ─
                        let is_rest = self.is_selected_event_rest();
                        let is_tuplet = self.is_selected_event_in_tuplet();
                        let is_grace = if let (Some(e), Some(doc)) =
                            (self.selected_event_idx, &self.parsed_mnx)
                        {
                            doc.find_event_grace_info_for_part(self.selected_part_idx, e)
                                .is_some()
                        } else {
                            false
                        };
                        let is_tie = !is_perc_active && self.is_selected_event_tied();

                        toolbar_pill_group(ui, |ui| {
                            ui.vertical(|ui| {
                                ui.horizontal(|ui| {
                                    if pill_icon_button(
                                        ui,
                                        btn_size,
                                        is_dotted,
                                        true,
                                        "Augmentation Dot",
                                        Some("."),
                                        |ui, rect, tint| {
                                            tex_pair(dot_tex.as_ref(), ui, rect, tint, "•")
                                        },
                                    )
                                    .clicked()
                                    {
                                        clicked_action = Some(DurationAction::ToggleDot);
                                    }
                                    if pill_icon_button(
                                        ui,
                                        btn_size,
                                        is_rest,
                                        true,
                                        "Rest",
                                        Some("R"),
                                        |ui, rect, tint| {
                                            let font_id = egui::FontId::new(
                                                20.0,
                                                egui::FontFamily::Name("Bravura".into()),
                                            );
                                            ui.painter().text(
                                                rect.center(),
                                                egui::Align2::CENTER_CENTER,
                                                "\u{E4E5}",
                                                font_id,
                                                tint,
                                            );
                                        },
                                    )
                                    .clicked()
                                    {
                                        rest_clicked = true;
                                    }
                                    let tie_tip = if is_perc_active {
                                        "Tie (not available on drum tabs)"
                                    } else {
                                        "Tie"
                                    };
                                    if pill_icon_button(
                                        ui,
                                        btn_size,
                                        is_tie,
                                        !is_perc_active,
                                        tie_tip,
                                        if is_perc_active {
                                            None
                                        } else {
                                            Some("Shift+T")
                                        },
                                        |ui, rect, tint| {
                                            let img_rect = egui::Rect::from_center_size(
                                                rect.center(),
                                                icon_size,
                                            );
                                            egui::Image::new(egui::include_image!(
                                                "../../assets/tie.svg"
                                            ))
                                            .fit_to_exact_size(icon_size)
                                            .tint(tint)
                                            .paint_at(ui, img_rect);
                                        },
                                    )
                                    .clicked()
                                    {
                                        tie_clicked = true;
                                    }
                                });
                                ui.horizontal(|ui| {
                                    if pill_icon_button(
                                        ui,
                                        btn_size,
                                        is_tuplet,
                                        true,
                                        "Tuplet",
                                        Some(";"),
                                        |ui, rect, tint| {
                                            let center = rect.center();
                                            ui.painter().text(
                                                center,
                                                egui::Align2::CENTER_CENTER,
                                                "3",
                                                egui::FontId::monospace(12.0),
                                                tint,
                                            );
                                            let bracket_y = center.y + 7.0;
                                            let hook_len = 3.5;
                                            let left_x = center.x - 9.0;
                                            let left_inner_x = center.x - 2.0;
                                            let right_inner_x = center.x + 2.0;
                                            let right_x = center.x + 9.0;
                                            let stroke = egui::Stroke::new(1.3, tint);
                                            ui.painter().line_segment(
                                                [
                                                    egui::pos2(left_x, bracket_y + hook_len),
                                                    egui::pos2(left_x, bracket_y),
                                                ],
                                                stroke,
                                            );
                                            ui.painter().line_segment(
                                                [
                                                    egui::pos2(left_x, bracket_y),
                                                    egui::pos2(left_inner_x, bracket_y),
                                                ],
                                                stroke,
                                            );
                                            ui.painter().line_segment(
                                                [
                                                    egui::pos2(right_inner_x, bracket_y),
                                                    egui::pos2(right_x, bracket_y),
                                                ],
                                                stroke,
                                            );
                                            ui.painter().line_segment(
                                                [
                                                    egui::pos2(right_x, bracket_y),
                                                    egui::pos2(right_x, bracket_y + hook_len),
                                                ],
                                                stroke,
                                            );
                                        },
                                    )
                                    .clicked()
                                    {
                                        tuplet_clicked = true;
                                    }
                                    if pill_icon_button(
                                        ui,
                                        btn_size,
                                        is_grace,
                                        true,
                                        "Insert Grace Notes",
                                        Some("G"),
                                        |ui, rect, tint| {
                                            let font_id = egui::FontId::new(
                                                28.0,
                                                egui::FontFamily::Name("Bravura".into()),
                                            );
                                            ui.painter().text(
                                                rect.center(),
                                                egui::Align2::CENTER_CENTER,
                                                "\u{E561}",
                                                font_id,
                                                tint,
                                            );
                                        },
                                    )
                                    .clicked()
                                    {
                                        grace_clicked = true;
                                    }
                                });
                            });
                        });

                        ui.add_space(4.0);
                        // ── 3. Grid Step (4-col pill matching 3-col width: 4*22 + 3*2 = 94px) ─
                        ui.label(
                            egui::RichText::new("Grid")
                                .size(11.0)
                                .strong()
                                .color(theme.text_muted.to_color32()),
                        );
                        toolbar_pill_group(ui, |ui| {
                            ui.horizontal(|ui| {
                                let grid_btn_size = egui::vec2(22.0, btn_size.y);
                                let grid_items: [(&str, &str, &str, &str); 4] = [
                                    ("16th", "\u{ECA9}", "Grid Step: 16th Note", "Ctrl+3"),
                                    ("eighth", "\u{ECA7}", "Grid Step: Eighth Note", "Ctrl+4"),
                                    ("quarter", "\u{ECA5}", "Grid Step: Quarter Note", "Ctrl+5"),
                                    ("half", "\u{ECA3}", "Grid Step: Half Note", "Ctrl+6"),
                                ];
                                let active_grid = match self.current_grid.as_str() {
                                    "16th" | "sixteenth" => "16th",
                                    "eighth" => "eighth",
                                    "half" => "half",
                                    _ => "quarter",
                                };
                                for (val, glyph, tip, shortcut) in grid_items {
                                    if pill_icon_button(
                                        ui,
                                        grid_btn_size,
                                        active_grid == val,
                                        true,
                                        tip,
                                        Some(shortcut),
                                        |ui, rect, tint| {
                                            let font_id = egui::FontId::new(
                                                18.5,
                                                egui::FontFamily::Name("BravuraText".into()),
                                            );
                                            ui.painter().text(
                                                egui::pos2(rect.center().x, rect.center().y - 3.5),
                                                egui::Align2::CENTER_CENTER,
                                                glyph,
                                                font_id,
                                                tint,
                                            );
                                        },
                                    )
                                    .clicked()
                                    {
                                        self.current_grid = val.to_string();
                                    }
                                }
                            });
                        });

                        ui.add_space(4.0);
                        // ── 4. Techniques (original icons in 2-col pill group) ───────
                        ui.label(
                            egui::RichText::new("Technique")
                                .size(11.0)
                                .strong()
                                .color(theme.text_muted.to_color32()),
                        );
                        let is_slur = !is_perc_active && self.is_selected_note_slurred();
                        let is_tap = !is_perc_active && self.is_selected_note_tapped();
                        let is_slide = !is_perc_active && self.is_selected_note_sliding();
                        let is_bend = !is_perc_active && self.is_selected_note_bent();
                        let is_harmonic = !is_perc_active && self.is_selected_note_harmonic();
                        let is_accent = self.is_selected_event_accented();
                        let is_arpeggio_up =
                            !is_perc_active && self.is_selected_event_arpeggiated("up");
                        let is_arpeggio_down =
                            !is_perc_active && self.is_selected_event_arpeggiated("down");
                        let is_strum_up =
                            !is_perc_active && self.is_selected_event_strummed("up");
                        let is_strum_down =
                            !is_perc_active && self.is_selected_event_strummed("down");

                        let disabled_tip =
                            |active_tip: &'static str, disabled_msg: &'static str| -> &'static str {
                                if is_perc_active {
                                    disabled_msg
                                } else {
                                    active_tip
                                }
                            };

                        toolbar_pill_group(ui, |ui| {
                            ui.vertical(|ui| {
                                ui.horizontal(|ui| {
                                    if pill_icon_button(
                                        ui,
                                        btn_size,
                                        is_accent,
                                        true,
                                        "Accent",
                                        Some("> / Shift+."),
                                        |ui, rect, tint| {
                                            let font_id = egui::FontId::new(
                                                30.0,
                                                egui::FontFamily::Name("Bravura".into()),
                                            );
                                            ui.painter().text(
                                                rect.center(),
                                                egui::Align2::CENTER_CENTER,
                                                "\u{E4A0}",
                                                font_id,
                                                tint,
                                            );
                                        },
                                    )
                                    .clicked()
                                    {
                                        accent_clicked = true;
                                    }
                                    if pill_icon_button(
                                        ui,
                                        btn_size,
                                        is_slide,
                                        !is_perc_active,
                                        disabled_tip("Slide", "Slide (not available on drum tabs)"),
                                        if is_perc_active { None } else { Some("L") },
                                        |ui, rect, tint| {
                                            let half = 8.5_f32;
                                            let angle = 30.0_f32.to_radians();
                                            let dx = half * angle.cos();
                                            let dy = half * angle.sin();
                                            let c = rect.center();
                                            ui.painter().line_segment(
                                                [
                                                    egui::pos2(c.x - dx, c.y + dy),
                                                    egui::pos2(c.x + dx, c.y - dy),
                                                ],
                                                egui::Stroke::new(2.0, tint),
                                            );
                                        },
                                    )
                                    .clicked()
                                    {
                                        slide_clicked = true;
                                    }
                                    if pill_icon_button(
                                        ui,
                                        btn_size,
                                        is_harmonic,
                                        !is_perc_active,
                                        disabled_tip(
                                            "Natural Harmonic",
                                            "Natural Harmonic (not available on drum tabs)",
                                        ),
                                        if is_perc_active { None } else { Some("H") },
                                        |ui, rect, tint| {
                                            ui.painter().text(
                                                rect.center(),
                                                egui::Align2::CENTER_CENTER,
                                                "<N.H.>",
                                                egui::FontId::proportional(9.5),
                                                tint,
                                            );
                                        },
                                    )
                                    .clicked()
                                    {
                                        harmonic_clicked = true;
                                    }
                                });
                                ui.horizontal(|ui| {
                                    if pill_icon_button(
                                        ui,
                                        btn_size,
                                        is_slur,
                                        !is_perc_active,
                                        disabled_tip(
                                            "Hammer / Pull-off",
                                            "Hammer / Pull-off (not available on drum tabs)",
                                        ),
                                        if is_perc_active { None } else { Some("S") },
                                        |ui, rect, tint| {
                                            let hp_size = egui::vec2(24.0, 24.0 * (71.644_21 / 88.687_58));
                                            let img_rect = egui::Rect::from_center_size(
                                                rect.center(),
                                                hp_size,
                                            );
                                            egui::Image::new(egui::include_image!(
                                                "../../assets/hammer_pulloff.svg"
                                            ))
                                            .fit_to_exact_size(hp_size)
                                            .tint(tint)
                                            .paint_at(ui, img_rect);
                                        },
                                    )
                                    .clicked()
                                    {
                                        slur_clicked = true;
                                    }
                                    if pill_icon_button(
                                        ui,
                                        btn_size,
                                        is_bend,
                                        !is_perc_active,
                                        disabled_tip("Bend", "Bend (not available on drum tabs)"),
                                        if is_perc_active { None } else { Some("B") },
                                        |ui, rect, tint| {
                                            ui.painter().text(
                                                rect.center(),
                                                egui::Align2::CENTER_CENTER,
                                                "Bnd",
                                                egui::FontId::proportional(11.0),
                                                tint,
                                            );
                                        },
                                    )
                                    .clicked()
                                    {
                                        bend_clicked = true;
                                    }
                                    if pill_icon_button(
                                        ui,
                                        btn_size,
                                        is_tap,
                                        !is_perc_active,
                                        disabled_tip("Tap", "Tap (not available on drum tabs)"),
                                        if is_perc_active { None } else { Some("T") },
                                        |ui, rect, tint| {
                                            ui.painter().text(
                                                rect.center(),
                                                egui::Align2::CENTER_CENTER,
                                                "T",
                                                egui::FontId::proportional(16.0),
                                                tint,
                                            );
                                        },
                                    )
                                    .clicked()
                                    {
                                        tap_clicked = true;
                                    }
                                });
                                ui.horizontal(|ui| {
                                    if pill_icon_button(
                                        ui,
                                        btn_size,
                                        is_arpeggio_up,
                                        !is_perc_active,
                                        disabled_tip(
                                            "Roll chord (low to high)",
                                            "Roll chord (not available on drum tabs)",
                                        ),
                                        if is_perc_active { None } else { Some("C") },
                                        |ui, rect, tint| {
                                            let font_id = egui::FontId::new(
                                                18.0,
                                                egui::FontFamily::Name("Bravura".into()),
                                            );
                                            ui.painter().text(
                                                rect.center() + egui::vec2(0.0, 13.0),
                                                egui::Align2::CENTER_CENTER,
                                                "\u{E634}",
                                                font_id,
                                                tint,
                                            );
                                        },
                                    )
                                    .clicked()
                                    {
                                        arpeggio_up_clicked = true;
                                    }
                                    if pill_icon_button(
                                        ui,
                                        btn_size,
                                        is_arpeggio_down,
                                        !is_perc_active,
                                        disabled_tip(
                                            "Roll chord (high to low)",
                                            "Roll chord (not available on drum tabs)",
                                        ),
                                        if is_perc_active { None } else { Some("Shift+C") },
                                        |ui, rect, tint| {
                                            let font_id = egui::FontId::new(
                                                18.0,
                                                egui::FontFamily::Name("Bravura".into()),
                                            );
                                            ui.painter().text(
                                                rect.center() + egui::vec2(0.0, 13.0),
                                                egui::Align2::CENTER_CENTER,
                                                "\u{E635}",
                                                font_id,
                                                tint,
                                            );
                                        },
                                    )
                                    .clicked()
                                    {
                                        arpeggio_down_clicked = true;
                                    }
                                });
                                ui.horizontal(|ui| {
                                    if pill_icon_button(
                                        ui,
                                        btn_size,
                                        is_strum_up,
                                        !is_perc_active,
                                        disabled_tip(
                                            "Up Strum",
                                            "Up Strum (not available on drum tabs)",
                                        ),
                                        None,
                                        |ui, rect, tint| {
                                            let font_id = egui::FontId::new(
                                                24.0,
                                                egui::FontFamily::Name("Bravura".into()),
                                            );
                                            ui.painter().text(
                                                rect.center() + egui::vec2(0.0, 7.5),
                                                egui::Align2::CENTER_CENTER,
                                                "\u{EB70}",
                                                font_id,
                                                tint,
                                            );
                                        },
                                    )
                                    .clicked()
                                    {
                                        strum_up_clicked = true;
                                    }
                                    if pill_icon_button(
                                        ui,
                                        btn_size,
                                        is_strum_down,
                                        !is_perc_active,
                                        disabled_tip(
                                            "Down Strum",
                                            "Down Strum (not available on drum tabs)",
                                        ),
                                        None,
                                        |ui, rect, tint| {
                                            let font_id = egui::FontId::new(
                                                24.0,
                                                egui::FontFamily::Name("Bravura".into()),
                                            );
                                            ui.painter().text(
                                                rect.center() + egui::vec2(0.0, 7.5),
                                                egui::Align2::CENTER_CENTER,
                                                "\u{EB74}",
                                                font_id,
                                                tint,
                                            );
                                        },
                                    )
                                    .clicked()
                                    {
                                        strum_down_clicked = true;
                                    }
                                });
                            });
                        });

                        ui.add_space(4.0);
                        // ── 5. Barlines & Endings (original SVGs/BravuraText) ────────
                        ui.label(
                            egui::RichText::new("Barlines")
                                .size(11.0)
                                .strong()
                                .color(theme.text_muted.to_color32()),
                        );
                        let bravura_font =
                            egui::FontId::new(20.0, egui::FontFamily::Name("BravuraText".into()));
                        let m_idx = self.get_target_measure_for_layout_or_breaks();
                        let is_repeat_start = self
                            .parsed_mnx
                            .as_ref()
                            .and_then(|doc| doc.global.measures.get(m_idx))
                            .map(|gm| gm.repeat_start.is_some())
                            .unwrap_or(false);
                        let is_repeat_end = self
                            .parsed_mnx
                            .as_ref()
                            .and_then(|doc| doc.global.measures.get(m_idx))
                            .map(|gm| gm.repeat_end.is_some())
                            .unwrap_or(false);
                        let is_already_double = self
                            .parsed_mnx
                            .as_ref()
                            .and_then(|doc| doc.global.measures.get(m_idx))
                            .and_then(|gm| gm.barline.as_ref())
                            .map(|b| b.barline_type == "double")
                            .unwrap_or(false);
                        let is_already_final = self
                            .parsed_mnx
                            .as_ref()
                            .and_then(|doc| doc.global.measures.get(m_idx))
                            .and_then(|gm| gm.barline.as_ref())
                            .map(|b| b.barline_type == "final" || b.barline_type == "ending")
                            .unwrap_or(false);

                        let (start_m, end_m) = self.get_selected_measure_range();
                        let (has_closed_ending, has_open_ending) =
                            if let Some(doc) = &self.parsed_mnx {
                                if let Some(gm) = doc.global.measures.get(start_m) {
                                    if let Some(ending) = &gm.ending {
                                        if ending.open == Some(true) {
                                            (false, true)
                                        } else {
                                            (true, false)
                                        }
                                    } else {
                                        (false, false)
                                    }
                                } else {
                                    (false, false)
                                }
                            } else {
                                (false, false)
                            };

                        let ending_icon_size = egui::vec2(24.0, 11.56);

                        toolbar_pill_group(ui, |ui| {
                            ui.vertical(|ui| {
                                ui.horizontal(|ui| {
                                    if pill_icon_button(
                                        ui,
                                        btn_size,
                                        is_repeat_start,
                                        true,
                                        "Start Repeat",
                                        None,
                                        |ui, rect, tint| {
                                            ui.painter().text(
                                                rect.center(),
                                                egui::Align2::CENTER_CENTER,
                                                "\u{E040}",
                                                bravura_font.clone(),
                                                tint,
                                            );
                                        },
                                    )
                                    .clicked()
                                    {
                                        self.mutate_doc(|doc| {
                                            Self::ensure_global_measure_up_to(doc, m_idx);
                                            doc.global.measures[m_idx].repeat_start =
                                                if is_repeat_start {
                                                    None
                                                } else {
                                                    Some(crate::mnx::RepeatStart {})
                                                };
                                            Some(())
                                        });
                                    }
                                    if pill_icon_button(
                                        ui,
                                        btn_size,
                                        is_repeat_end,
                                        true,
                                        "End Repeat",
                                        None,
                                        |ui, rect, tint| {
                                            ui.painter().text(
                                                rect.center(),
                                                egui::Align2::CENTER_CENTER,
                                                "\u{E041}",
                                                bravura_font.clone(),
                                                tint,
                                            );
                                        },
                                    )
                                    .clicked()
                                    {
                                        self.mutate_doc(|doc| {
                                            Self::ensure_global_measure_up_to(doc, m_idx);
                                            doc.global.measures[m_idx].repeat_end = if is_repeat_end
                                            {
                                                None
                                            } else {
                                                Some(crate::mnx::RepeatEnd { times: 2 })
                                            };
                                            Some(())
                                        });
                                    }
                                    if pill_icon_button(
                                        ui,
                                        btn_size,
                                        is_already_final,
                                        true,
                                        "Ending Barline",
                                        None,
                                        |ui, rect, tint| {
                                            ui.painter().text(
                                                rect.center(),
                                                egui::Align2::CENTER_CENTER,
                                                "\u{E032}",
                                                bravura_font.clone(),
                                                tint,
                                            );
                                        },
                                    )
                                    .clicked()
                                    {
                                        self.mutate_doc(|doc| {
                                            Self::ensure_global_measure_up_to(doc, m_idx);
                                            doc.global.measures[m_idx].barline = if is_already_final
                                            {
                                                None
                                            } else {
                                                Some(crate::mnx::Barline {
                                                    barline_type: "final".to_string(),
                                                })
                                            };
                                            Some(())
                                        });
                                    }
                                });
                                ui.horizontal(|ui| {
                                    if pill_icon_button(
                                        ui,
                                        btn_size,
                                        has_closed_ending,
                                        true,
                                        "Insert 1st... Ending",
                                        None,
                                        |ui, rect, tint| {
                                            let img_rect = egui::Rect::from_center_size(
                                                rect.center(),
                                                ending_icon_size,
                                            );
                                            egui::Image::new(egui::include_image!(
                                                "../../assets/closed ending.svg"
                                            ))
                                            .fit_to_exact_size(ending_icon_size)
                                            .tint(tint)
                                            .paint_at(ui, img_rect);
                                        },
                                    )
                                    .clicked()
                                    {
                                        if has_closed_ending {
                                            self.mutate_doc(|doc| {
                                                Self::ensure_global_measure_up_to(doc, start_m);
                                                doc.global.measures[start_m].ending = None;
                                                Some(())
                                            });
                                        } else {
                                            self.active_dialog = ActiveDialog::InsertEnding {
                                                start_m,
                                                end_m,
                                                times_str: "1".to_string(),
                                            };
                                        }
                                    }
                                    if pill_icon_button(
                                        ui,
                                        btn_size,
                                        has_open_ending,
                                        true,
                                        "Insert Open Ending",
                                        None,
                                        |ui, rect, tint| {
                                            let img_rect = egui::Rect::from_center_size(
                                                rect.center(),
                                                ending_icon_size,
                                            );
                                            egui::Image::new(egui::include_image!(
                                                "../../assets/open ending.svg"
                                            ))
                                            .fit_to_exact_size(ending_icon_size)
                                            .tint(tint)
                                            .paint_at(ui, img_rect);
                                        },
                                    )
                                    .clicked()
                                    {
                                        if has_open_ending {
                                            self.mutate_doc(|doc| {
                                                Self::ensure_global_measure_up_to(doc, start_m);
                                                doc.global.measures[start_m].ending = None;
                                                Some(())
                                            });
                                        } else {
                                            let prev_max = if let Some(doc) = &self.parsed_mnx {
                                                doc.get_prior_ending_max(start_m)
                                            } else {
                                                None
                                            }
                                            .unwrap_or(0);
                                            let start_num = prev_max + 1;
                                            let numbers = vec![start_num];
                                            let duration = (end_m - start_m + 1) as u32;
                                            self.mutate_doc(|doc| {
                                                Self::ensure_global_measure_up_to(doc, start_m);
                                                doc.global.measures[start_m].ending =
                                                    Some(crate::mnx::Ending {
                                                        duration,
                                                        numbers,
                                                        open: Some(true),
                                                    });
                                                Some(())
                                            });
                                        }
                                    }
                                    if pill_icon_button(
                                        ui,
                                        btn_size,
                                        is_already_double,
                                        true,
                                        "Double Barline",
                                        None,
                                        |ui, rect, tint| {
                                            ui.painter().text(
                                                rect.center(),
                                                egui::Align2::CENTER_CENTER,
                                                "\u{E031}",
                                                bravura_font.clone(),
                                                tint,
                                            );
                                        },
                                    )
                                    .clicked()
                                    {
                                        self.mutate_doc(|doc| {
                                            Self::ensure_global_measure_up_to(doc, m_idx);
                                            doc.global.measures[m_idx].barline =
                                                if is_already_double {
                                                    None
                                                } else {
                                                    Some(crate::mnx::Barline {
                                                        barline_type: "double".to_string(),
                                                    })
                                                };
                                            Some(())
                                        });
                                    }
                                });

                                if self.view_mode == ViewMode::Layout {
                                    let target_m = self.get_target_measure_for_layout_or_breaks();
                                    let (is_system_break, is_page_break) =
                                        if let Some(doc) = &self.parsed_mnx {
                                            doc.global
                                                .measures
                                                .get(target_m)
                                                .map(|gm| {
                                                    (
                                                        gm.system_break.unwrap_or(false),
                                                        gm.page_break.unwrap_or(false),
                                                    )
                                                })
                                                .unwrap_or((false, false))
                                        } else {
                                            (false, false)
                                        };

                                    ui.horizontal(|ui| {
                                        if pill_icon_button(
                                            ui,
                                            btn_size,
                                            is_system_break,
                                            true,
                                            "Toggle System Break",
                                            None,
                                            |ui, rect, tint| {
                                                let img_rect = egui::Rect::from_center_size(
                                                    rect.center(),
                                                    icon_size,
                                                );
                                                egui::Image::new(egui::include_image!(
                                                    "../../assets/system_break.svg"
                                                ))
                                                .fit_to_exact_size(icon_size)
                                                .tint(tint)
                                                .paint_at(ui, img_rect);
                                            },
                                        )
                                        .clicked()
                                        {
                                            let target_m =
                                                self.get_target_measure_for_layout_or_breaks();
                                            self.action_toggle_system_break(target_m);
                                        }
                                        if pill_icon_button(
                                            ui,
                                            btn_size,
                                            is_page_break,
                                            true,
                                            "Toggle Page Break",
                                            None,
                                            |ui, rect, tint| {
                                                let img_rect = egui::Rect::from_center_size(
                                                    rect.center(),
                                                    icon_size,
                                                );
                                                egui::Image::new(egui::include_image!(
                                                    "../../assets/page_break.svg"
                                                ))
                                                .fit_to_exact_size(icon_size)
                                                .tint(tint)
                                                .paint_at(ui, img_rect);
                                            },
                                        )
                                        .clicked()
                                        {
                                            let target_m =
                                                self.get_target_measure_for_layout_or_breaks();
                                            self.action_toggle_page_break(target_m);
                                        }
                                    });
                                }
                            });
                        });

                        ui.add_space(4.0);
                        // ── 6. Markings (Time Sig, Tempo, rit./accel., Lyrics, Text) ─
                        ui.label(
                            egui::RichText::new("Markings")
                                .size(11.0)
                                .strong()
                                .color(theme.text_muted.to_color32()),
                        );
                        toolbar_pill_group(ui, |ui| {
                            ui.vertical(|ui| {
                                ui.horizontal(|ui| {
                                    if pill_icon_button(
                                        ui,
                                        btn_size,
                                        false,
                                        true,
                                        "Insert Time Signature",
                                        Some("Shift+M"),
                                        |ui, rect, tint| {
                                            let font_id = egui::FontId::new(
                                                22.0,
                                                egui::FontFamily::Name("Bravura".into()),
                                            );
                                            let center = rect.center();
                                            ui.painter().text(
                                                center - egui::vec2(0.0, 6.0),
                                                egui::Align2::CENTER_CENTER,
                                                "\u{E083}",
                                                font_id.clone(),
                                                tint,
                                            );
                                            ui.painter().text(
                                                center + egui::vec2(0.0, 5.0),
                                                egui::Align2::CENTER_CENTER,
                                                "\u{E084}",
                                                font_id,
                                                tint,
                                            );
                                        },
                                    )
                                    .clicked()
                                    {
                                        self.open_insert_time_signature_dialog();
                                    }

                                    if pill_icon_button(
                                        ui,
                                        btn_size,
                                        false,
                                        true,
                                        "Insert Tempo Marking",
                                        None,
                                        |ui, rect, tint| {
                                            let c = rect.center();
                                            ui.painter().text(
                                                c + egui::vec2(-5.5, -2.0),
                                                egui::Align2::CENTER_CENTER,
                                                "\u{ECA5}",
                                                egui::FontId::new(
                                                    20.5,
                                                    egui::FontFamily::Name("BravuraText".into()),
                                                ),
                                                tint,
                                            );
                                            ui.painter().text(
                                                c + egui::vec2(6.0, 0.5),
                                                egui::Align2::CENTER_CENTER,
                                                "=",
                                                egui::FontId::proportional(13.0),
                                                tint,
                                            );
                                        },
                                    )
                                    .clicked()
                                    {
                                        self.open_insert_tempo_dialog();
                                    }
                                });

                                let wide = egui::vec2(62.0, 24.0);
                                if ui
                                    .add_sized(wide, egui::Button::new("rit./acc."))
                                    .on_hover_text("Insert ritardando / accelerando tempo curve")
                                    .clicked()
                                {
                                    self.open_insert_tempo_change_dialog();
                                }
                                if ui
                                    .add_sized(wide, egui::Button::new("Lyrics"))
                                    .on_hover_text("Add Lyrics (Shift+L)")
                                    .clicked()
                                {
                                    let start_event_idx = self.selected_event_idx.unwrap_or(0);
                                    self.open_lyric_dialog(start_event_idx, 1);
                                }
                                let cmd_key = if cfg!(target_os = "macos") {
                                    "Cmd"
                                } else {
                                    "Ctrl"
                                };
                                if ui
                                    .add_sized(wide, egui::Button::new("Text"))
                                    .on_hover_text(format!(
                                        "Insert Text Marking on Duration ({}+T)",
                                        cmd_key
                                    ))
                                    .clicked()
                                {
                                    let target_event_idx = self.selected_event_idx.unwrap_or(0);
                                    self.open_text_marking_dialog(target_event_idx);
                                }
                            });
                        });

                        if self.view_mode == ViewMode::Layout {
                            ui.add_space(4.0);
                            ui.label(
                                egui::RichText::new("Scale Factor")
                                    .size(11.0)
                                    .strong()
                                    .color(theme.text_muted.to_color32()),
                            );
                            toolbar_pill_group(ui, |ui| {
                                ui.vertical(|ui| {
                                    let cur_scale = self
                                        .parsed_mnx
                                        .as_ref()
                                        .and_then(|d| d.layout.as_ref())
                                        .map(|l| l.scale_factor)
                                        .unwrap_or(1.0)
                                        .clamp(0.40, 1.50);
                                    let mut pct = (cur_scale * 100.0).round();
                                    let mut apply_pct: Option<f32> = None;

                                    let dv_resp = ui
                                        .add_sized(
                                            egui::vec2(62.0, 22.0),
                                            egui::DragValue::new(&mut pct)
                                                .range(40.0..=150.0)
                                                .speed(1.0)
                                                .fixed_decimals(0)
                                                .suffix("%"),
                                        )
                                        .on_hover_text(
                                            "Layout page scale factor (40%–150%). Double-click to reset to 100%.",
                                        );
                                    if dv_resp.double_clicked() {
                                        apply_pct = Some(100.0);
                                        ui.memory_mut(|m| m.surrender_focus(dv_resp.id));
                                    } else if dv_resp.changed() {
                                        apply_pct = Some(pct);
                                    }

                                    ui.horizontal(|ui| {
                                        let step_btn = egui::vec2(29.0, 20.0);
                                        if ui
                                            .add_sized(step_btn, egui::Button::new("-"))
                                            .on_hover_text("Decrease Scale Factor by 5%")
                                            .clicked()
                                        {
                                            apply_pct = Some((pct - 5.0).max(40.0));
                                        }
                                        if ui
                                            .add_sized(step_btn, egui::Button::new("+"))
                                            .on_hover_text("Increase Scale Factor by 5%")
                                            .clicked()
                                        {
                                            apply_pct = Some((pct + 5.0).min(150.0));
                                        }
                                    });

                                    if let Some(new_pct) = apply_pct {
                                        self.action_set_layout_scale_factor(new_pct / 100.0);
                                    }
                                });
                            });
                        }
                    });
            });

        if let Some(action) = clicked_action {
            match action {
                DurationAction::Base(b) => self.change_selected_duration_base(b),
                DurationAction::ToggleDot => self.toggle_selected_duration_dot(),
            }
        }
        if rest_clicked {
            self.convert_selected_to_rest();
        }
        if tuplet_clicked {
            self.handle_tuplet_button_click();
        }
        if grace_clicked {
            self.action_toggle_grace();
        }
        if tie_clicked {
            self.action_add_tie();
        }
        if slur_clicked {
            self.action_add_slur();
        }
        if tap_clicked {
            self.action_toggle_tap();
        }
        if slide_clicked {
            self.action_toggle_slide();
        }
        if bend_clicked {
            self.action_edit_bend();
        }
        if harmonic_clicked {
            self.action_toggle_harmonic();
        }
        if accent_clicked {
            self.action_toggle_accent();
        }
        if arpeggio_up_clicked {
            self.action_toggle_arpeggio("up");
        }
        if arpeggio_down_clicked {
            self.action_toggle_arpeggio("down");
        }
        if strum_up_clicked {
            self.action_toggle_strum("up");
        }
        if strum_down_clicked {
            self.action_toggle_strum("down");
        }
    }

    /// Renders the dedicated Dorico-style `Setup` workspace for score metadata, instruments,
    /// and full-height embedded `Instrument Setup`.
    pub(crate) fn render_setup_workspace(&mut self, ui: &mut egui::Ui) {
        self.sync_embedded_setup_if_needed(false);
        let theme = self.active_theme(ui);
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.heading(
                egui::RichText::new("Score & Instrument Setup")
                    .color(theme.text_primary.to_color32()),
            );
        });
        ui.add_space(6.0);

        let body_h = (ui.available_height() - 4.0).max(320.0);
        let avail_w = ui.available_width();
        let gap = 10.0;
        let left_w = ((avail_w - gap) * 0.36)
            .clamp(280.0, 420.0)
            .min((avail_w - gap - 360.0).max(240.0));
        let right_w = (avail_w - left_w - gap).max(300.0);
        let expand_setup_card = self.setup_embedded_is_percussion
            || self
                .setup_embedded_form
                .as_ref()
                .is_some_and(|f| f.show_custom_fretboard);

        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            // Left column: Score Instruments + Score Metadata (bounded width, scrollable if tall)
            ui.allocate_ui_with_layout(
                egui::vec2(left_w, body_h),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.set_max_width(left_w);
                    egui::ScrollArea::vertical()
                        .id_salt("setup_left_col_scroll")
                        .max_height(body_h)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            inspector_section_card(ui, "Instruments in Score", |ui| {
                                let part_rows: Vec<(usize, String, String)> = self
                                    .parsed_mnx
                                    .as_ref()
                                    .map(|d| {
                                        d.parts
                                            .iter()
                                            .enumerate()
                                            .map(|(i, p)| {
                                                let kind = if p.is_percussion() {
                                                    format!("Percussion ({} lines)", p.num_strings())
                                                } else if p
                                                    .ext
                                                    .custom_frets
                                                    .as_ref()
                                                    .is_some_and(|c| !c.is_empty())
                                                {
                                                    format!(
                                                        "{} strings · Custom Fretboard ({} EDO)",
                                                        p.num_strings(),
                                                        p.edo()
                                                    )
                                                } else {
                                                    format!(
                                                        "{} strings · {} EDO",
                                                        p.num_strings(),
                                                        p.edo()
                                                    )
                                                };
                                                (i, p.display_name(i), kind)
                                            })
                                            .collect()
                                    })
                                    .unwrap_or_default();

                                let num_parts = part_rows.len();
                                let mut clicked_part = None;
                                let mut open_synth_for = None;
                                let mut open_midi_for = None;
                                for (idx, name, subtitle) in &part_rows {
                                    let is_sel = *idx == self.selected_part_idx;
                                    let row_fill = if is_sel {
                                        theme.accent_royal.with_alpha(55).to_color32()
                                    } else {
                                        theme.bg_input.to_color32()
                                    };
                                    let row_stroke = if is_sel {
                                        egui::Stroke::new(1.25, theme.accent_neon.to_color32())
                                    } else {
                                        egui::Stroke::new(1.0, theme.border_subtle.to_color32())
                                    };
                                    let mut icon_hovered = false;
                                    let frame_resp = egui::Frame::new()
                                        .fill(row_fill)
                                        .stroke(row_stroke)
                                        .corner_radius(egui::CornerRadius::same(6))
                                        .inner_margin(egui::Margin::symmetric(8, 6))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.vertical(|ui| {
                                                    ui.label(
                                                        egui::RichText::new(name).strong().color(
                                                            if is_sel {
                                                                if theme.dark_mode {
                                                                    theme.accent_neon.to_color32()
                                                                } else {
                                                                    theme.accent_royal.to_color32()
                                                                }
                                                            } else {
                                                                theme.text_primary.to_color32()
                                                            },
                                                        ),
                                                    );
                                                    ui.label(
                                                        egui::RichText::new(subtitle)
                                                            .small()
                                                            .color(
                                                                theme.text_secondary.to_color32(),
                                                            ),
                                                    );
                                                });
                                                ui.with_layout(
                                                    egui::Layout::right_to_left(
                                                        egui::Align::Center,
                                                    ),
                                                    |ui| {
                                                        let kb_resp =
                                                            Self::paint_faint_keyboard_button(
                                                                ui,
                                                                *idx,
                                                                &theme,
                                                                "Open MIDI Routing in Inspector",
                                                            );
                                                        if kb_resp.hovered() {
                                                            icon_hovered = true;
                                                        }
                                                        if kb_resp.clicked() {
                                                            open_midi_for = Some(*idx);
                                                        }

                                                        let internal =
                                                            self.is_part_internal_synth_enabled(*idx);
                                                        let external =
                                                            self.is_part_external_midi_enabled(*idx);
                                                        let tag = match (internal, external) {
                                                            (true, true) => "Internal + MIDI",
                                                            (true, false) => "Internal",
                                                            (false, true) => "MIDI",
                                                            (false, false) => "Muted",
                                                        };
                                                        ui.label(
                                                            egui::RichText::new(tag)
                                                                .small()
                                                                .color(
                                                                    theme.text_muted.to_color32(),
                                                                ),
                                                        );

                                                        if internal {
                                                            let gear_resp =
                                                                Self::paint_faint_gear_button(
                                                                    ui,
                                                                    *idx,
                                                                    &theme,
                                                                    "Open Synth Lab for this instrument",
                                                                );
                                                            if gear_resp.hovered() {
                                                                icon_hovered = true;
                                                            }
                                                            if gear_resp.clicked() {
                                                                open_synth_for = Some(*idx);
                                                            }
                                                        }
                                                    },
                                                );
                                            });
                                        })
                                        .response;
                                    let row_rect = frame_resp.rect;
                                    let pointer_on_row =
                                        ui.is_enabled() && ui.rect_contains_pointer(row_rect);
                                    if pointer_on_row && !icon_hovered {
                                        if !is_sel {
                                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                        }
                                        if ui.input(|i| i.pointer.primary_clicked())
                                            && !is_sel
                                            && open_synth_for != Some(*idx)
                                            && open_midi_for != Some(*idx)
                                        {
                                            clicked_part = Some(*idx);
                                        }
                                    }
                                    ui.add_space(4.0);
                                }
                                if let Some(p) = open_synth_for {
                                    if p == self.selected_part_idx
                                        || self.guard_setup_tuning_change(
                                            SetupExitContinuation::OpenSynthLabForPart(p),
                                        )
                                    {
                                        self.stop_sync_test();
                                        self.select_part(p);
                                        self.synth_lab.open = true;
                                        self.synth_lab.target_part_idx = p;
                                        let preset = self.get_part_synth_preset(p);
                                        self.synth_lab.preset = preset.clone();
                                        self.synth_lab.profile = preset.body_params.profile_base;
                                        let _ = self.ensure_synth_engine();
                                    }
                                } else if let Some(p) = open_midi_for {
                                    if p == self.selected_part_idx
                                        || self.guard_setup_tuning_change(
                                            SetupExitContinuation::OpenMidiInspectorForPart(p),
                                        )
                                    {
                                        self.stop_sync_test();
                                        self.select_part(p);
                                        self.show_yaml_panel = true;
                                        self.inspector_tab = InspectorTab::Midi;
                                        self.string_channel_dialog_part_idx = p;
                                    }
                                } else if let Some(new_idx) = clicked_part {
                                    if self.guard_setup_tuning_change(
                                        SetupExitContinuation::SelectPart(new_idx),
                                    ) {
                                        self.stop_sync_test();
                                        self.select_part(new_idx);
                                    }
                                }

                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    if num_parts > 1 && ui.button("Remove Instrument").clicked() {
                                        self.active_dialog = ActiveDialog::ConfirmRemoveInstrument {
                                            part_idx: self.selected_part_idx,
                                        };
                                    }
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            let fill = theme.accent_royal.to_color32();
                                            let hover_fill = if theme.dark_mode {
                                                theme.accent_royal.to_color32()
                                            } else {
                                                theme.accent_play.to_color32()
                                            };
                                            let fg = theme.icon_active.to_color32();
                                            let border = egui::Stroke::new(
                                                1.0,
                                                theme.accent_neon.to_color32(),
                                            );
                                            let add_clicked = crate::gui::widgets::accent_button_scoped(
                                                ui,
                                                fill,
                                                hover_fill,
                                                fg,
                                                border,
                                                |ui| {
                                                    ui.add(
                                                        egui::Button::new(
                                                            egui::RichText::new("+ Add Instrument")
                                                                .color(fg)
                                                                .strong(),
                                                        )
                                                        .fill(fill)
                                                        .stroke(border),
                                                    )
                                                    .clicked()
                                                },
                                            );
                                            if add_clicked {
                                                self.open_add_instrument_dialog();
                                            }
                                        },
                                    );
                                });
                            });

                            ui.add_space(8.0);
                            inspector_section_card(ui, "Score Metadata", |ui| {
                                let title = self
                                    .parsed_mnx
                                    .as_ref()
                                    .and_then(|d| d.score_title())
                                    .filter(|s| !s.trim().is_empty())
                                    .unwrap_or("Untitled Score");
                                let subtitle = self
                                    .parsed_mnx
                                    .as_ref()
                                    .and_then(|d| d.score_subtitle())
                                    .unwrap_or("—");
                                let composer = self
                                    .parsed_mnx
                                    .as_ref()
                                    .and_then(|d| d.score_composer())
                                    .unwrap_or("—");
                                ui.label(format!("Title: {}", title));
                                ui.label(
                                    egui::RichText::new(format!("Subtitle: {}", subtitle))
                                        .color(theme.text_secondary.to_color32()),
                                );
                                ui.label(
                                    egui::RichText::new(format!("Composer: {}", composer))
                                        .color(theme.text_secondary.to_color32()),
                                );
                                ui.add_space(4.0);
                                if ui.button("Edit Score Info...").clicked() {
                                    self.open_score_info_dialog();
                                }
                            });
                        });
                },
            );

            // Right column: Embedded Instrument Setup
            ui.allocate_ui_with_layout(
                egui::vec2(right_w, body_h),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.set_max_width(right_w);
                    if expand_setup_card {
                        ui.set_min_height(body_h - 4.0);
                    }
                    inspector_section_card(ui, "Instrument Setup", |ui| {
                        if expand_setup_card {
                            ui.set_min_height((body_h - 44.0).max(260.0));
                        }
                        self.render_embedded_instrument_setup(ui, body_h - 32.0);
                    });
                },
            );
        });
    }

    /// Procedurally paints a crisp faint gear icon button that brightens on hover.
    fn paint_faint_gear_button(
        ui: &mut egui::Ui,
        part_idx: usize,
        theme: &UiThemeTokens,
        tooltip: &str,
    ) -> egui::Response {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(20.0, 18.0), egui::Sense::hover());
        let resp = ui.interact(
            rect,
            egui::Id::new(("setup_part_gear", part_idx)),
            egui::Sense::click(),
        );
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if ui.is_rect_visible(rect) {
            let color = if resp.hovered() {
                theme.text_primary.to_color32()
            } else {
                theme.icon_default.with_alpha(110).to_color32()
            };
            let c = rect.center();
            ui.painter()
                .circle_stroke(c, 3.8, egui::Stroke::new(1.5, color));
            ui.painter()
                .circle_stroke(c, 1.4, egui::Stroke::new(1.1, color));
            for step in 0..8 {
                let angle = (step as f32) * std::f32::consts::FRAC_PI_4;
                let cos = angle.cos();
                let sin = angle.sin();
                ui.painter().line_segment(
                    [
                        egui::pos2(c.x + cos * 4.2, c.y + sin * 4.2),
                        egui::pos2(c.x + cos * 6.2, c.y + sin * 6.2),
                    ],
                    egui::Stroke::new(1.6, color),
                );
            }
        }
        resp.on_hover_text(tooltip)
    }

    /// Procedurally paints a crisp faint piano keyboard icon button that brightens on hover.
    fn paint_faint_keyboard_button(
        ui: &mut egui::Ui,
        part_idx: usize,
        theme: &UiThemeTokens,
        tooltip: &str,
    ) -> egui::Response {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(20.0, 18.0), egui::Sense::hover());
        let resp = ui.interact(
            rect,
            egui::Id::new(("setup_part_midi", part_idx)),
            egui::Sense::click(),
        );
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if ui.is_rect_visible(rect) {
            let color = if resp.hovered() {
                theme.text_primary.to_color32()
            } else {
                theme.icon_default.with_alpha(110).to_color32()
            };
            let inner = egui::Rect::from_center_size(rect.center(), egui::vec2(16.0, 12.0));
            ui.painter().rect_stroke(
                inner,
                egui::CornerRadius::same(1),
                egui::Stroke::new(1.1, color),
                egui::StrokeKind::Inside,
            );
            let w = inner.width();
            let h = inner.height();
            // White key dividers
            for frac in [1.0 / 3.0, 2.0 / 3.0] {
                let x = inner.left() + w * frac;
                ui.painter().line_segment(
                    [egui::pos2(x, inner.top()), egui::pos2(x, inner.bottom())],
                    egui::Stroke::new(0.9, color),
                );
            }
            // Filled black keys in the top ~56% centered on key dividers
            let bk_w = (w * 0.22).max(2.2);
            let bk_h = h * 0.56;
            for frac in [1.0 / 3.0, 2.0 / 3.0] {
                let cx = inner.left() + w * frac;
                let bk_rect = egui::Rect::from_min_size(
                    egui::pos2(cx - bk_w * 0.5, inner.top()),
                    egui::vec2(bk_w, bk_h),
                );
                ui.painter().rect_filled(bk_rect, 0.5, color);
            }
        }
        resp.on_hover_text(tooltip)
    }

    /// Procedurally paints a crisp checkmark icon inside a 12x12 box (no unicode fallback boxes).
    fn paint_checkmark_icon(ui: &mut egui::Ui, color: Color32) {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
        if ui.is_rect_visible(rect) {
            let p0 = rect.left_center() + egui::vec2(1.5, 0.5);
            let p1 = rect.center() + egui::vec2(-1.0, 3.0);
            let p2 = rect.right_top() + egui::vec2(-1.5, 2.5);
            let stroke = egui::Stroke::new(1.8, color);
            ui.painter().line_segment([p0, p1], stroke);
            ui.painter().line_segment([p1, p2], stroke);
        }
    }

    /// Procedurally paints a crisp triangle warning icon inside a 12x12 box.
    fn paint_warning_icon(ui: &mut egui::Ui, color: Color32) {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
        if ui.is_rect_visible(rect) {
            let top = egui::pos2(rect.center().x, rect.top() + 1.5);
            let bl = egui::pos2(rect.left() + 1.0, rect.bottom() - 1.5);
            let br = egui::pos2(rect.right() - 1.0, rect.bottom() - 1.5);
            let stroke = egui::Stroke::new(1.4, color);
            ui.painter().line_segment([top, br], stroke);
            ui.painter().line_segment([br, bl], stroke);
            ui.painter().line_segment([bl, top], stroke);
            ui.painter().line_segment(
                [
                    egui::pos2(rect.center().x, rect.top() + 4.2),
                    egui::pos2(rect.center().x, rect.bottom() - 4.4),
                ],
                stroke,
            );
            ui.painter()
                .circle_filled(egui::pos2(rect.center().x, rect.bottom() - 2.6), 0.9, color);
        }
    }

    /// Renders the 24px Bottom Status Bar with mode badge, clickable context shortcut hints,
    /// status message, audio routing summary, and crisp vector validation indicator.
    pub(crate) fn render_status_bar(
        &mut self,
        ui: &mut egui::Ui,
        _event_ranges: &[EventRange],
        _total_events: usize,
    ) {
        let theme = self.active_theme(ui);
        let status_frame = egui::Frame::side_top_panel(ui.style())
            .fill(theme.bg_panel.to_color32())
            .stroke(egui::Stroke::new(1.0, theme.border_subtle.to_color32()))
            .inner_margin(egui::Margin::symmetric(8, 3));
        let cmd_label = if cfg!(target_os = "macos") {
            "Cmd"
        } else {
            "Ctrl"
        };

        egui::Panel::bottom("status_bar")
            .frame(status_frame)
            .resizable(false)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().button_padding = egui::vec2(4.0, 1.0);
                    ui.spacing_mut().interact_size.y = 16.0;
                    let (badge_label, badge_accent): (&str, ThemeColor) =
                        if self.midi_player.is_playing() {
                            ("PLAYING", theme.accent_play)
                        } else if self.view_mode == ViewMode::Setup {
                            ("SETUP", theme.accent_royal)
                        } else if self.view_mode == ViewMode::Layout {
                            ("LAYOUT", theme.accent_neon)
                        } else if self.is_editing_fret {
                            ("EDIT FRET", theme.accent_edit)
                        } else if self.grid_input.is_grid_input_mode {
                            ("GRID INPUT", theme.accent_grid)
                        } else {
                            ("SELECT", theme.accent_neon)
                        };
                    mode_badge(ui, badge_label, badge_accent);

                    let single_note_sel = self.selected_event_idx.is_some()
                        && self.selected_note_idx_in_event.is_some();
                    let hint = if self.view_mode == ViewMode::Setup {
                        "Configure instruments, tunings, MIDI routing & latency sync · Click for all hotkeys"
                            .to_string()
                    } else if self.view_mode == ViewMode::Layout {
                        "Click Select · Drag/Arrows Nudge · [Shift+Click] System · [Del] Reset"
                            .to_string()
                    } else if self.is_editing_fret {
                        "0-9 Fret · [X] Mute · [Enter] Commit · [<-/->] Step · [Esc] Cancel"
                            .to_string()
                    } else if self.grid_input.is_grid_input_mode {
                        "Hold pads to preview · Release 500ms to commit · [Esc] Exit"
                            .to_string()
                    } else if single_note_sel {
                        format!(
                            "[Enter] Edit · [2-8] Duration · [.] Dot · [B] Bend · [>] Accent · [Shift+P] Play Start · [{cmd_label}+P] Play Part"
                        )
                    } else {
                        format!(
                            "[Enter] Edit · [2-8] Duration · [R] Rest · [S] Slur · [>] Accent · [Shift+P] Play Start · [{cmd_label}+P] Play Part"
                        )
                    };

                    let hint_btn = egui::Button::new(
                        egui::RichText::new(format!("{}  [?]", hint))
                            .size(10.0)
                            .color(if self.show_hotkeys_popup {
                                theme.accent_neon.to_color32()
                            } else {
                                theme.text_muted.to_color32()
                            }),
                    )
                    .min_size(egui::Vec2::ZERO)
                    .fill(if self.show_hotkeys_popup {
                        theme.bg_elevated.to_color32()
                    } else {
                        Color32::TRANSPARENT
                    })
                    .stroke(if self.show_hotkeys_popup {
                        egui::Stroke::new(1.0, theme.border_strong.to_color32())
                    } else {
                        egui::Stroke::NONE
                    });
                    if ui
                        .add(hint_btn)
                        .on_hover_text("Click to open full Keyboard Shortcuts reference")
                        .clicked()
                    {
                        self.show_hotkeys_popup = !self.show_hotkeys_popup;
                    }

                    if self.grid_input.is_grid_input_mode {
                        if ui
                            .add(
                                egui::Button::new(egui::RichText::new("Exit Grid").size(10.0))
                                    .min_size(egui::Vec2::ZERO),
                            )
                            .clicked()
                        {
                            self.grid_input.exit_grid_input_mode();
                        }
                    }

                    if let Some(msg) = &self.midi_status_msg {
                        ui.separator();
                        ui.label(
                            egui::RichText::new(msg)
                                .size(10.5)
                                .italics()
                                .color(theme.accent_neon.to_color32()),
                        );
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let err_count = self.validation_errors.len();
                        if err_count == 0 {
                            ui.label(
                                egui::RichText::new("Valid MNX")
                                    .size(10.5)
                                    .color(theme.status_ok.to_color32()),
                            );
                            Self::paint_checkmark_icon(ui, theme.status_ok.to_color32());
                        } else {
                            let label = if err_count == 1 {
                                "1 Issue".to_string()
                            } else {
                                format!("{} Issues", err_count)
                            };
                            let issue_resp = ui
                                .horizontal(|ui| {
                                    Self::paint_warning_icon(ui, theme.status_error.to_color32());
                                    ui.selectable_label(
                                        self.show_error_drawer,
                                        egui::RichText::new(label)
                                            .size(10.5)
                                            .strong()
                                            .color(theme.status_error.to_color32()),
                                    )
                                })
                                .inner;
                            if issue_resp
                                .on_hover_text("Toggle Validation Errors drawer")
                                .clicked()
                            {
                                self.show_error_drawer = !self.show_error_drawer;
                            }
                        }

                        ui.separator();

                        let routing_summary = self.active_part_audio_routing_summary();
                        let is_muted = routing_summary == "Muted";
                        let summary_rich = egui::RichText::new(format!("Audio: {}", routing_summary))
                            .size(10.5)
                            .color(if is_muted {
                                theme.status_error.to_color32()
                            } else {
                                theme.text_secondary.to_color32()
                            });
                        let midi_drawer_active =
                            self.show_yaml_panel && self.inspector_tab == InspectorTab::Midi;
                        if ui
                            .selectable_label(midi_drawer_active, summary_rich)
                            .on_hover_text(
                                "Active instrument audio routing (click to open MIDI & Sync in Inspector)",
                            )
                            .clicked()
                        {
                            if midi_drawer_active {
                                self.show_yaml_panel = false;
                                self.stop_sync_test();
                            } else {
                                self.inspector_tab = InspectorTab::Midi;
                                self.string_channel_dialog_part_idx = self.selected_part_idx;
                                self.show_yaml_panel = true;
                            }
                        }
                    });
                });
            });
    }

    /// Renders the floating Keyboard Shortcuts reference popup opened from the status bar hints.
    pub(crate) fn render_hotkeys_popup(&mut self, ctx: &egui::Context) {
        if !self.show_hotkeys_popup {
            return;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.show_hotkeys_popup = false;
            return;
        }
        let cmd = if cfg!(target_os = "macos") {
            "Cmd"
        } else {
            "Ctrl"
        };
        let theme = self.theme.tokens.clone();
        let mut open = self.show_hotkeys_popup;
        egui::Window::new("Keyboard Shortcuts")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(720.0)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                let row = |ui: &mut egui::Ui, keys: &str, desc: &str| {
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            egui::vec2(172.0, 17.0),
                            egui::Label::new(
                                egui::RichText::new(keys)
                                    .monospace()
                                    .strong()
                                    .size(11.0)
                                    .color(theme.accent_neon.to_color32()),
                            ),
                        );
                        ui.label(
                            egui::RichText::new(desc)
                                .size(11.0)
                                .color(theme.text_primary.to_color32()),
                        );
                    });
                };

                let hotkey_section_card =
                    |ui: &mut egui::Ui,
                     title: &str,
                     add_contents: &dyn Fn(&mut egui::Ui)| {
                        let r_md_u8 = theme.radius_md.round().clamp(0.0, 24.0) as u8;
                        let r_md = egui::CornerRadius::same(r_md_u8);
                        let orig_spacing_y = ui.spacing().item_spacing.y;
                        egui::Frame::new()
                            .fill(theme.bg_panel.to_color32())
                            .stroke(egui::Stroke::new(1.0, theme.border_subtle.to_color32()))
                            .corner_radius(r_md)
                            .inner_margin(egui::Margin::ZERO)
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 0.0;
                                let hdr_resp = egui::Frame::new()
                                    .fill(theme.bg_highlight.to_color32())
                                    .corner_radius(egui::CornerRadius {
                                        nw: r_md_u8,
                                        ne: r_md_u8,
                                        sw: 0,
                                        se: 0,
                                    })
                                    .inner_margin(egui::Margin::symmetric(10, 5))
                                    .show(ui, |ui| {
                                        ui.set_min_width(ui.available_width());
                                        ui.label(
                                            egui::RichText::new(title)
                                                .size(12.0)
                                                .strong()
                                                .color(theme.text_primary.to_color32()),
                                        );
                                    });
                                let b_rect = hdr_resp.response.rect;
                                ui.painter().line_segment(
                                    [b_rect.left_bottom(), b_rect.right_bottom()],
                                    egui::Stroke::new(1.0, theme.border_subtle.to_color32()),
                                );
                                egui::Frame::new()
                                    .inner_margin(egui::Margin {
                                        left: 10,
                                        right: 10,
                                        top: 6,
                                        bottom: 8,
                                    })
                                    .show(ui, |ui| {
                                        ui.spacing_mut().item_spacing.y = orig_spacing_y;
                                        add_contents(ui);
                                    });
                            });
                    };

                egui::ScrollArea::vertical()
                    .max_height(480.0)
                    .show(ui, |ui| {
                        ui.columns(2, |cols| {
                            hotkey_section_card(&mut cols[0], "Playback", &|ui| {
                                row(ui, "P", "Play all parts from selection");
                                row(ui, "Shift+P", "Play all parts from start");
                                row(ui, &format!("{}+P", cmd), "Play active part from selection");
                                row(
                                    ui,
                                    &format!("{}+Shift+P", cmd),
                                    "Play active part from start",
                                );
                                row(ui, "Space / Esc", "Stop playback / silence notes");
                            });
                            cols[0].add_space(6.0);
                            hotkey_section_card(&mut cols[0], "Navigation & Multi-Select", &|ui| {
                                row(ui, "Left / Right", "Step events (adds bar/note at end)");
                                row(ui, "Up / Down", "Cycle chord notes / strings in Edit");
                                row(ui, "Shift+Left / Right", "Extend multi-event range selection");
                                row(ui, &format!("{}+Up / Down", cmd), "Switch instrument part");
                                row(
                                    ui,
                                    &format!("{}+Shift+Up/Down", cmd),
                                    "Extend selection across parts",
                                );
                            });
                            cols[0].add_space(6.0);
                            hotkey_section_card(&mut cols[0], "Pitch, Strings & Durations", &|ui| {
                                row(ui, "Shift+Up / Down", "Transpose selected fret(s) ±1 step");
                                row(ui, "Alt+Up / Down", "Move selected note(s) to adjacent string");
                                row(ui, "Alt+Left / Right", "Slide selected notes by grid step");
                                row(ui, "Shift+Alt+Up/Dn", "Increase / decrease duration (64th–Whole)");
                                row(ui, "8 / 7 / 6 / 5", "Whole / Half / Quarter / Eighth note");
                                row(ui, "4 / 3 / 2", "16th / 32nd / 64th note");
                                row(ui, ".", "Toggle augmentation dot");
                                row(ui, "R", "Toggle rest / pitched note");
                                row(ui, ";", "Create / remove tuplet");
                                row(ui, "G", "Insert / toggle grace note");
                                row(ui, "Ctrl+3/4/5/6", "Grid step: 16th / 8th / Quarter / Half");
                            });

                            hotkey_section_card(&mut cols[1], "Fret, Drum & Lyric Entry", &|ui| {
                                row(ui, "Enter", "Enter Edit Fret mode on note");
                                row(ui, "X", "Toggle muted / dead note (X)");
                                row(ui, "Backspace / Del", "Delete note, string hit, or blank bar");
                                row(ui, "Esc", "Exit Edit Mode");
                                row(ui, "Shift+L", "Edit lyrics (Space/Tab/-/ _ advances)");
                            });
                            cols[1].add_space(6.0);
                            hotkey_section_card(&mut cols[1], "Techniques & Markings", &|ui| {
                                row(ui, "S", "Hammer-on / Pull-off (Slur)");
                                row(ui, "Shift+T", "Tie note to next event");
                                row(ui, "T", "Toggle Tap (T)");
                                row(ui, "L", "Toggle Slide");
                                row(ui, "B", "Open Bend Curve Editor");
                                row(ui, "H", "Toggle Natural Harmonic");
                                row(ui, "C / Shift+C", "Roll chord (low-high / high-low)");
                                row(ui, "> (Shift+.)", "Toggle Accent (>)");
                                row(ui, "Shift+M", "Insert time signature");
                                row(ui, &format!("{cmd}+T"), "Insert / edit text marking");
                                row(ui, "Shift+B", "Append new measure to score");
                            });
                            cols[1].add_space(6.0);
                            hotkey_section_card(&mut cols[1], "File, Clipboard, Layout & Theme", &|ui| {
                                row(ui, &format!("{cmd}+N / {cmd}+O"), "New / Open file");
                                row(ui, &format!("{cmd}+S / {cmd}+Shift+S"), "Save / Save As");
                                row(ui, &format!("{cmd}+Z / {cmd}+Shift+Z"), "Undo / Redo (+ Y on Win)");
                                row(ui, &format!("{cmd}+X / {cmd}+Shift+X"), "Cut / Cut time");
                                row(ui, &format!("{cmd}+C"), "Copy selection");
                                row(ui, &format!("{cmd}+V / {cmd}+Shift+V"), "Paste / Paste insert");
                                row(ui, &format!("{cmd}+D / {cmd}+Shift+D"), "Duplicate / Duplicate insert");
                                row(ui, "Del", "Delete selected note(s)");
                                row(ui, &format!("{cmd}+L"), "Open / toggle Synth Lab");
                                row(ui, "?", "Open Keyboard Shortcuts");
                                row(ui, "F12", "Open Theme & Font Studio");
                            });
                        });
                    });
            });
        self.show_hotkeys_popup = open;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_phase2_dorico_modes_left_palette_inspector_and_viewports() {
        let ctx = egui::Context::default();
        crate::setup_custom_fonts(&ctx);

        let mut app = MnxEditorApp::default();
        app.duration_textures = Some(DurationTextures::load(&ctx));
        app.selected_event_idx = Some(0);

        let sizes = [
            egui::vec2(1024.0, 768.0),
            egui::vec2(1280.0, 800.0),
            egui::vec2(1440.0, 900.0),
        ];

        for preset in [
            crate::gui::theme::UiThemePreset::ObsidianViolet,
            crate::gui::theme::UiThemePreset::EditorialViolet,
        ] {
            app.theme.set_preset(preset);
            for screen_size in sizes {
                let raw_input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, screen_size)),
                    ..Default::default()
                };
                for (mode, palette_open, tab) in [
                    (ViewMode::Setup, false, InspectorTab::Midi),
                    (ViewMode::Continuous, true, InspectorTab::Yaml),
                    (ViewMode::Continuous, false, InspectorTab::Grid),
                    (ViewMode::Layout, true, InspectorTab::Yaml),
                ] {
                    app.view_mode = mode;
                    app.show_notation_palette = palette_open;
                    app.show_yaml_panel = true;
                    app.inspector_tab = tab;

                    let mut out = ctx.run_ui(raw_input.clone(), |ui| {
                        app.theme.apply_if_needed(ui.ctx());
                        let ranges = std::sync::Arc::clone(&app.cached_event_ranges);
                        let total = app.active_part_event_count();
                        app.render_top_panel(ui, &ranges, total);
                        app.render_status_bar(ui, &ranges, total);
                        app.render_error_panel(ui);
                        app.render_left_notation_palette(ui);
                        app.render_yaml_panel(
                            ui,
                            egui::Id::new("yaml_source_editor"),
                            &ranges,
                        );
                        app.render_central_panel(ui);
                        app.render_hotkeys_popup(ui.ctx());
                    });
                    out.textures_delta.clear();
                }
            }
        }
    }

    #[test]
    fn test_accent_hotkey_and_dot_hotkey_separation() {
        let ctx = egui::Context::default();
        crate::setup_custom_fonts(&ctx);
        let mut app = MnxEditorApp::default();
        app.selected_event_idx = Some(0);
        assert!(!app.is_selected_event_accented());

        // Press Shift+. (or '>' text) -> sets accent without adding augmentation dot
        let initial_dots = app
            .get_selected_event_duration()
            .and_then(|d| d.dots)
            .unwrap_or(0);
        let mut shift_period = egui::RawInput::default();
        shift_period.events = vec![
            egui::Event::ModifiersChanged(egui::Modifiers::SHIFT),
            egui::Event::Key {
                key: egui::Key::Period,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::SHIFT,
            },
            egui::Event::Text(">".to_string()),
        ];
        let mut out = ctx.run_ui(shift_period, |ui| {
            let ranges = std::sync::Arc::clone(&app.cached_event_ranges);
            let total = app.active_part_event_count();
            app.handle_keyboard_input(ui, false, &ranges, total);
        });
        out.textures_delta.clear();

        assert!(
            app.is_selected_event_accented(),
            "Shift+. / '>' should toggle accent on selected event"
        );
        assert_eq!(
            app.get_selected_event_duration()
                .and_then(|d| d.dots)
                .unwrap_or(0),
            initial_dots,
            "Shift+. / '>' must not toggle augmentation dot"
        );
    }

    #[test]
    fn test_yaml_syntax_highlighter_colors_and_selection_span() {
        let sample = "# header comment\nparts:\n  - name: \"Guitar 1\"\n    fret: 12\n    enabled: true\n";
        let font_id = egui::FontId::monospace(12.0);
        let sel = 27..35;
        let sel_bg = Color32::from_rgba_unmultiplied(124, 58, 237, 140);
        let sel_fg = Color32::WHITE;

        for theme in [
            UiThemeTokens::obsidian_violet(),
            UiThemeTokens::editorial_violet(),
        ] {
            let job = crate::gui::panels::layout_yaml_with_syntax_highlight(
                sample,
                &font_id,
                400.0,
                &theme,
                Some(&sel),
                sel_bg,
                sel_fg,
            );
            let unique_colors: std::collections::HashSet<Color32> =
                job.sections.iter().map(|s| s.format.color).collect();
            assert!(
                unique_colors.len() >= 4,
                "Expected multiple syntax colors, got {:?}",
                unique_colors
            );
            let has_selected_span = job
                .sections
                .iter()
                .any(|s| s.format.background == sel_bg && s.format.color == sel_fg);
            assert!(
                has_selected_span,
                "Expected selection span highlight to be preserved over syntax tokens"
            );
            assert_eq!(job.text, sample);
        }
    }

    #[test]
    fn test_zoom_and_scrolled_ghostly_part_label_and_hotkeys_popup() {
        let ctx = egui::Context::default();
        crate::setup_custom_fonts(&ctx);
        let mut app = MnxEditorApp::default();
        app.view_mode = ViewMode::Continuous;
        app.tab_zoom = 0.3; // below min -> should clamp up to fit viewport vertically
        app.show_hotkeys_popup = true;

        let raw_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1024.0, 720.0),
            )),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw_input, |ui| {
            let ranges = std::sync::Arc::clone(&app.cached_event_ranges);
            let total = app.active_part_event_count();
            app.render_top_panel(ui, &ranges, total);
            app.render_status_bar(ui, &ranges, total);
            app.render_central_panel(ui);
            app.render_hotkeys_popup(ui.ctx());
        });
        out.textures_delta.clear();

        assert!(app.tab_min_zoom >= 0.25 && app.tab_min_zoom <= 1.0);
        assert!(app.tab_zoom >= app.tab_min_zoom);

        // Also directly test scrolled clip_rect triggering 90-degree ghostly label TextShape
        if let Some(doc) = &app.parsed_mnx {
            let scrolled_input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(2000.0, 800.0),
                )),
                ..Default::default()
            };
            let mut out2 = ctx.run_ui(scrolled_input, |ui| {
                ui.set_clip_rect(egui::Rect::from_min_size(
                    egui::pos2(240.0, 0.0),
                    egui::vec2(700.0, 500.0),
                ));
                crate::render::draw_tablature(
                    ui,
                    crate::render::TablatureOptions {
                        part: &doc.parts[0],
                        part_idx: 0,
                        global: Some(&doc.global),
                        errors: &[],
                        selected_event: Some(0),
                        selection_anchor: None,
                        selected_note_in_event: None,
                        is_editing_fret: false,
                        editing_fret_text: "",
                        editing_string: None,
                        is_editing_lyric: false,
                        editing_lyric_text: "",
                        scroll_to_selected: false,
                        pitch_bend_range: 2,
                        is_grid_input_mode: false,
                        min_prefix_width: None,
                        target_measure_widths: None,
                        show_global_headers: true,
                        selected_tempo: None,
                        zoom: 1.0,
                        min_name_col_width: Some(100.0),
                        is_active_part: true,
                    },
                );
            });
            out2.textures_delta.clear();
            let has_rotated_label = out2.shapes.iter().any(|cs| match &cs.shape {
                egui::Shape::Text(ts) => (ts.angle + std::f32::consts::FRAC_PI_2).abs() < 0.01,
                _ => false,
            });
            assert!(
                has_rotated_label,
                "Expected 90-degree ghostly part label TextShape when scrolled right"
            );
        }
    }

    #[test]
    fn test_64th_note_hotkey_beaming_and_pdf_export() {
        let ctx = egui::Context::default();
        crate::setup_custom_fonts(&ctx);
        let mut app = MnxEditorApp::default();
        app.duration_textures = Some(DurationTextures::load(&ctx));
        app.selected_event_idx = Some(0);

        // Press '2' hotkey -> sets selected event duration to 64th
        let mut key2_input = egui::RawInput::default();
        key2_input.events = vec![egui::Event::Key {
            key: egui::Key::Num2,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }];
        let mut out = ctx.run_ui(key2_input, |ui| {
            let ranges = std::sync::Arc::clone(&app.cached_event_ranges);
            let total = app.active_part_event_count();
            app.handle_keyboard_input(ui, false, &ranges, total);
        });
        out.textures_delta.clear();

        let dur = app.get_selected_event_duration().expect("duration");
        assert_eq!(dur.base, "64th");
        assert!((crate::validate::duration_to_quarter_beats(&dur) - 0.0625).abs() < 1e-9);
        assert_eq!(crate::render::Rhythm::SixtyFourth.flag_count(), 4);

        // Render left palette + continuous tab + export PDF with 64th notes
        let mut out2 = ctx.run_ui(egui::RawInput::default(), |ui| {
            app.render_left_notation_palette(ui);
            app.render_central_panel(ui);
        });
        out2.textures_delta.clear();

        let doc = app.parsed_mnx.as_ref().expect("parsed doc");
        let pages = crate::layout::compute_score_layout_for_parts(doc, 0.0, &[0]);
        let pdf_bytes = crate::pdf_export::generate_score_pdf_bytes(doc, &pages)
            .expect("64th note score must export cleanly to PDF");
        assert!(pdf_bytes.starts_with(b"%PDF"));
    }
}
