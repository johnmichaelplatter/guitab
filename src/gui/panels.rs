use super::*;
use crate::yaml_editor::*;
use eframe::egui::{self, Color32};

/// Helper to procedurally paint a status indicator circle instead of relying on unicode glyphs.
pub(crate) fn paint_status_dot(ui: &mut egui::Ui, color: egui::Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 3.5, color);
}

impl MnxEditorApp {
    pub(crate) fn render_top_panel(
        &mut self,
        ui: &mut egui::Ui,
        _event_ranges: &[EventRange],
        _total_events: usize,
    ) {
        let theme = if !self.theme.dirty {
            self.theme.tokens.clone()
        } else {
            crate::gui::theme::UiThemeTokens::from_ui(ui)
        };
        let top_frame = egui::Frame::side_top_panel(ui.style())
            .fill(theme.bg_panel.to_color32())
            .stroke(egui::Stroke::new(1.0, theme.border_subtle.to_color32()))
            .inner_margin(egui::Margin::symmetric(8, 5));

        egui::Panel::top("top_panel").frame(top_frame).show(ui, |ui| {
            let cmd_label = if cfg!(target_os = "macos") {
                "Cmd"
            } else {
                "Ctrl"
            };

            egui::MenuBar::new().ui(ui, |ui| {
                // 1. File Menu
                ui.menu_button("File", |ui| {
                    if ui
                        .add(
                            egui::Button::new("New")
                                .shortcut_text(format!("{}+N", cmd_label)),
                        )
                        .clicked()
                    {
                        self.new_file();
                        ui.close();
                    }
                    if ui
                        .add(
                            egui::Button::new("Open")
                                .shortcut_text(format!("{}+O", cmd_label)),
                        )
                        .clicked()
                    {
                        self.open_file();
                        ui.close();
                    }
                    if ui
                        .add(
                            egui::Button::new("Save")
                                .shortcut_text(format!("{}+S", cmd_label)),
                        )
                        .clicked()
                    {
                        self.save_file();
                        ui.close();
                    }
                    if ui
                        .add(
                            egui::Button::new("Save As")
                                .shortcut_text(format!("{}+Shift+S", cmd_label)),
                        )
                        .clicked()
                    {
                        self.save_as_file();
                        ui.close();
                    }
                    ui.separator();
                    ui.menu_button("Export", |ui| {
                        if ui.button("PDF").clicked() {
                            self.export_pdf_file();
                            ui.close();
                        }
                        if ui.button("MNX").clicked() {
                            self.export_mnx_file();
                            ui.close();
                        }
                        if ui.button("WAV...").clicked() {
                            self.open_wav_export_dialog();
                            ui.close();
                        }
                    });
                });

                // 2. Edit Menu
                ui.menu_button("Edit", |ui| {
                    let can_undo = !self.undo_stack.is_empty();
                    let can_redo = !self.redo_stack.is_empty();
                    let has_selection = self.selected_event_idx.is_some();
                    let has_clipboard = self.clipboard.is_some();

                    if ui
                        .add_enabled(
                            can_undo,
                            egui::Button::new("Undo")
                                .shortcut_text(format!("{}+Z", cmd_label)),
                        )
                        .clicked()
                    {
                        self.undo();
                        ui.close();
                    }
                    if ui
                        .add_enabled(
                            can_redo,
                            egui::Button::new("Redo")
                                .shortcut_text(format!("{}+Shift+Z", cmd_label)),
                        )
                        .clicked()
                    {
                        self.redo();
                        ui.close();
                    }
                    ui.separator();
                    if ui
                        .add_enabled(
                            has_selection,
                            egui::Button::new("Cut")
                                .shortcut_text(format!("{}+X", cmd_label)),
                        )
                        .clicked()
                    {
                        self.action_cut_overwrite();
                        ui.ctx().copy_text("mnx_tab_cli_data".to_string());
                        ui.close();
                    }
                    if ui
                        .add_enabled(
                            has_selection,
                            egui::Button::new("Cut time")
                                .shortcut_text(format!("{}+Shift+X", cmd_label)),
                        )
                        .clicked()
                    {
                        self.action_cut_time();
                        ui.ctx().copy_text("mnx_tab_cli_data".to_string());
                        ui.close();
                    }
                    if ui
                        .add_enabled(
                            has_selection,
                            egui::Button::new("Copy")
                                .shortcut_text(format!("{}+C", cmd_label)),
                        )
                        .clicked()
                    {
                        self.action_copy();
                        ui.ctx().copy_text("mnx_tab_cli_data".to_string());
                        ui.close();
                    }
                    if ui
                        .add_enabled(
                            has_selection && has_clipboard,
                            egui::Button::new("Paste")
                                .shortcut_text(format!("{}+V", cmd_label)),
                        )
                        .clicked()
                    {
                        self.action_paste_overwrite();
                        ui.close();
                    }
                    if ui
                        .add_enabled(
                            has_selection && has_clipboard,
                            egui::Button::new("Paste insert")
                                .shortcut_text(format!("{}+Shift+V", cmd_label)),
                        )
                        .clicked()
                    {
                        self.action_paste_insert();
                        ui.close();
                    }
                    if ui
                        .add_enabled(
                            has_selection,
                            egui::Button::new("Duplicate")
                                .shortcut_text(format!("{}+D", cmd_label)),
                        )
                        .clicked()
                    {
                        self.action_duplicate_overwrite();
                        ui.close();
                    }
                    if ui
                        .add_enabled(
                            has_selection,
                            egui::Button::new("Duplicate insert")
                                .shortcut_text(format!("{}+Shift+D", cmd_label)),
                        )
                        .clicked()
                    {
                        self.action_duplicate_insert();
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Score Information...").clicked() {
                        self.open_score_info_dialog();
                        ui.close();
                    }
                });

                // 3. View Menu
                ui.menu_button("View", |ui| {
                    let is_fullscreen = ui
                        .ctx()
                        .input(|i| i.viewport().fullscreen.unwrap_or(false));
                    if ui.button("Toggle Full Screen").clicked() {
                        ui.ctx()
                            .send_viewport_cmd(egui::ViewportCommand::Fullscreen(!is_fullscreen));
                        ui.close();
                    }

                    let palette_toggle_label = if self.show_notation_palette {
                        "Hide Notation Palette"
                    } else {
                        "Show Notation Palette"
                    };
                    if ui.button(palette_toggle_label).clicked() {
                        self.show_notation_palette = !self.show_notation_palette;
                        ui.close();
                    }

                    let yaml_toggle_label = if self.show_yaml_panel {
                        "Hide Inspector"
                    } else {
                        "Show Inspector"
                    };
                    if ui.button(yaml_toggle_label).clicked() {
                        self.show_yaml_panel = !self.show_yaml_panel;
                        if self.show_yaml_panel {
                            self.ensure_yaml_synced();
                            self.refresh_cached_event_ranges();
                        } else {
                            self.stop_sync_test();
                        }
                        ui.close();
                    }

                    ui.menu_button("Mode", |ui| {
                        for (mode, label) in [
                            (ViewMode::Setup, "Setup"),
                            (ViewMode::Continuous, "Write"),
                            (ViewMode::Layout, "Engrave"),
                        ] {
                            if ui.selectable_label(self.view_mode == mode, label).clicked() {
                                if self.view_mode != mode {
                                    self.stop_sync_test();
                                    self.view_mode = mode;
                                }
                                ui.close();
                            }
                        }
                    });

                    ui.separator();

                    let active_preset = self.theme.preset;
                    ui.menu_button("Theme", |ui| {
                        if ui
                            .selectable_label(
                                active_preset == crate::gui::theme::UiThemePreset::ObsidianViolet,
                                "Obsidian Violet (Dark)",
                            )
                            .clicked()
                        {
                            self.theme
                                .set_preset(crate::gui::theme::UiThemePreset::ObsidianViolet);
                            self.theme.apply_if_needed(ui.ctx());
                            ui.close();
                        }
                        if ui
                            .selectable_label(
                                active_preset == crate::gui::theme::UiThemePreset::EditorialViolet,
                                "Editorial Violet (Light)",
                            )
                            .clicked()
                        {
                            self.theme
                                .set_preset(crate::gui::theme::UiThemePreset::EditorialViolet);
                            self.theme.apply_if_needed(ui.ctx());
                            ui.close();
                        }
                        ui.separator();
                        if ui
                            .selectable_label(self.theme.studio_open, "Theme Studio (F12)")
                            .clicked()
                        {
                            self.theme.studio_open = !self.theme.studio_open;
                            ui.close();
                        }
                    });

                    let current_page_size = self
                        .parsed_mnx
                        .as_ref()
                        .and_then(|d| d.layout.as_ref())
                        .map(|l| l.page_size.as_str())
                        .unwrap_or("letter");
                    let is_a4 = current_page_size.eq_ignore_ascii_case("a4");

                    ui.menu_button("Page Size", |ui| {
                        if ui.selectable_label(!is_a4, "Letter (8.5 x 11)").clicked() {
                            self.action_set_layout_page_size("letter");
                            ui.close();
                        }
                        if ui.selectable_label(is_a4, "A4").clicked() {
                            self.action_set_layout_page_size("a4");
                            ui.close();
                        }
                    });

                    let current_mn = self
                        .parsed_mnx
                        .as_ref()
                        .and_then(|d| d.layout.as_ref())
                        .map(|l| l.measure_numbers.as_str())
                        .unwrap_or("systemStart")
                        .to_string();

                    ui.menu_button("Bar Numbers", |ui| {
                        if ui
                            .selectable_label(
                                current_mn != "all" && current_mn != "none",
                                "System Start",
                            )
                            .clicked()
                        {
                            self.action_set_layout_measure_numbers("systemStart");
                            ui.close();
                        }
                        if ui.selectable_label(current_mn == "all", "All Bars").clicked() {
                            self.action_set_layout_measure_numbers("all");
                            ui.close();
                        }
                        if ui.selectable_label(current_mn == "none", "None").clicked() {
                            self.action_set_layout_measure_numbers("none");
                            ui.close();
                        }
                    });

                    if let Some(sel_id) = self.selected_layout_element_id.clone() {
                        ui.separator();
                        if ui
                            .button(format!("Reset Offset ({})", sel_id))
                            .clicked()
                        {
                            self.action_set_element_offset(&sel_id, 0.0, 0.0);
                            ui.close();
                        }
                    }
                });

                // 4. Help Menu
                ui.menu_button("Help", |ui| {
                    if ui.button("Manual").clicked() {
                        self.active_dialog = ActiveDialog::Manual;
                        ui.close();
                    }
                    if ui.button("About").clicked() {
                        self.active_dialog = ActiveDialog::About;
                        ui.close();
                    }
                });

                ui.separator();

                // Display the current filename or "Untitled"
                let file_name = self
                    .current_file_path
                    .as_ref()
                    .and_then(|p| p.file_name())
                    .and_then(|n| n.to_str())
                    .unwrap_or("Untitled");

                ui.label(
                    egui::RichText::new(file_name)
                        .italics()
                        .color(theme.text_secondary.to_color32()),
                );

                ui.separator();

                // Dorico-style Mode Tabs: Setup | Write | Engrave
                let prev_mode = self.view_mode;
                if crate::gui::widgets::segmented_switch(
                    ui,
                    &mut self.view_mode,
                    &[
                        (ViewMode::Setup, "Setup"),
                        (ViewMode::Continuous, "Write"),
                        (ViewMode::Layout, "Engrave"),
                    ],
                ) && prev_mode != self.view_mode
                {
                    self.stop_sync_test();
                }

                ui.separator();

                // Transport: Play / Stop
                let is_playing = self.midi_player.is_playing();
                if is_playing {
                    let stop_btn = egui::Button::new(
                        egui::RichText::new("⏹ Stop")
                            .color(theme.status_error.to_color32())
                            .strong(),
                    );
                    if ui.add(stop_btn).on_hover_text("Stop MIDI playback").clicked() {
                        self.midi_player.stop();
                        self.midi_status_msg = Some("Playback stopped.".to_string());
                    }
                } else {
                    let play_label = if let Some(sel) = self.selected_event_idx {
                        format!("▶ Play ({})", sel + 1)
                    } else {
                        "▶ Play".to_string()
                    };
                    let play_btn = egui::Button::new(
                        egui::RichText::new(play_label)
                            .color(theme.accent_play.to_color32())
                            .strong(),
                    );
                    if ui
                        .add(play_btn)
                        .on_hover_text("Play tablature (P from selection, Shift+P from start, Ctrl+P current part)")
                        .clicked()
                    {
                        self.start_midi_playback(self.selected_event_idx.is_some());
                    }
                }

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
                if self.view_mode != ViewMode::Setup && num_parts > 1 {
                    let current_part_name = part_names
                        .get(self.selected_part_idx)
                        .cloned()
                        .unwrap_or_else(|| format!("Instrument {}", self.selected_part_idx + 1));
                    let active_is_perc = self
                        .active_part()
                        .map(|p| p.is_percussion())
                        .unwrap_or(false);
                    let selected_part_text = if active_is_perc {
                        current_part_name
                    } else {
                        format!("🎸 {}", current_part_name)
                    };
                    let mut newly_selected_part = None;
                    egui::ComboBox::from_id_salt("active_instrument_selector")
                        .selected_text(selected_part_text)
                        .show_ui(ui, |ui| {
                            for (idx, name) in part_names.iter().enumerate() {
                                if ui
                                    .selectable_label(self.selected_part_idx == idx, name)
                                    .clicked()
                                {
                                    newly_selected_part = Some(idx);
                                }
                            }
                        });
                    if let Some(new_idx) = newly_selected_part {
                        self.select_part(new_idx);
                    }
                }

                // Right-aligned Studio toggles: Synth Lab | Inspector
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let inspector_btn = if self.show_yaml_panel {
                        egui::Button::new(
                            egui::RichText::new("Inspector")
                                .color(theme.icon_active.to_color32())
                                .strong(),
                        )
                        .fill(theme.accent_royal.to_color32())
                        .stroke(egui::Stroke::new(1.0, theme.accent_neon.to_color32()))
                    } else {
                        egui::Button::new("Inspector")
                    };
                    if ui
                        .add(inspector_btn)
                        .on_hover_text("Toggle right Inspector drawer (YAML Source, MIDI Routing & Sync, Grid Controllers)")
                        .clicked()
                    {
                        self.show_yaml_panel = !self.show_yaml_panel;
                        if self.show_yaml_panel {
                            self.ensure_yaml_synced();
                            self.refresh_cached_event_ranges();
                        } else {
                            self.stop_sync_test();
                        }
                    }

                    let synth_btn = if self.synth_lab.open {
                        egui::Button::new(
                            egui::RichText::new("Synth Lab")
                                .color(theme.icon_active.to_color32())
                                .strong(),
                        )
                        .fill(theme.accent_royal.to_color32())
                        .stroke(egui::Stroke::new(1.0, theme.accent_neon.to_color32()))
                    } else {
                        egui::Button::new("Synth Lab")
                    };
                    if ui
                        .add(synth_btn)
                        .on_hover_text("Open the Internal Synth Lab test bench")
                        .clicked()
                    {
                        self.synth_lab.open = !self.synth_lab.open;
                        if self.synth_lab.open {
                            self.synth_lab.target_part_idx = self.selected_part_idx;
                            let target_preset =
                                self.get_part_synth_preset(self.synth_lab.target_part_idx);
                            self.synth_lab.preset = target_preset.clone();
                            self.synth_lab.profile = target_preset.body_params.profile_base;
                            let _ = self.ensure_synth_engine();
                        }
                    }
                    if self.synth_engine.is_some() {
                        paint_status_dot(ui, theme.status_ok.to_color32());
                    }
                });
            });

            // Backwards-compatible floating popups when opened programmatically or in unit tests
            if self.show_string_channels_popup {
                let sc_area_id = ui.make_persistent_id("string_channels_dropdown_area");
                let popup_pos = ui.min_rect().left_bottom() + egui::vec2(120.0, 4.0);
                let mut close_sc = false;
                let part_idx_hint = self.string_channel_dialog_part_idx;
                let sc_area_resp = egui::Area::new(sc_area_id)
                    .order(egui::Order::Foreground)
                    .fixed_pos(popup_pos)
                    .show(ui.ctx(), |ui| {
                        egui::Frame::popup(ui.style())
                            .show(ui, |ui| {
                                ui.set_min_width(340.0);
                                self.render_midi_routing_contents(ui, part_idx_hint, true)
                            })
                            .inner
                    });
                if ui.input(|i| i.pointer.any_click()) {
                    if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
                        let in_dropdown = sc_area_resp.response.rect.contains(pos);
                        let any_combo_open = sc_area_resp.inner;
                        if !in_dropdown && !any_combo_open {
                            close_sc = true;
                        }
                    }
                }
                if close_sc {
                    self.show_string_channels_popup = false;
                    self.stop_sync_test();
                }
            }

            if self.show_grid_controllers_popup {
                let area_id = ui.make_persistent_id("grid_controllers_dropdown_area");
                let popup_pos = ui.min_rect().left_bottom() + egui::vec2(220.0, 4.0);
                let mut close_grid = false;
                let area_resp = egui::Area::new(area_id)
                    .order(egui::Order::Foreground)
                    .fixed_pos(popup_pos)
                    .show(ui.ctx(), |ui| {
                        egui::Frame::popup(ui.style())
                            .show(ui, |ui| self.render_grid_controllers_contents(ui))
                            .inner
                    });
                if ui.input(|i| i.pointer.any_click()) {
                    if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
                        let in_dropdown = area_resp.response.rect.contains(pos);
                        let any_combo_open = area_resp.inner;
                        if !in_dropdown
                            && !any_combo_open
                            && self.grid_input.active_calibration.is_none()
                        {
                            close_grid = true;
                        }
                    }
                }
                if close_grid {
                    self.show_grid_controllers_popup = false;
                }
            }
        });
    }

    pub(crate) fn render_error_panel(&mut self, ui: &mut egui::Ui) {
        if !self.validation_errors.is_empty() && self.show_error_drawer {
            let theme = self.active_theme(ui);
            egui::Panel::bottom("error_panel")
                .resizable(true)
                .min_size(100.0)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.heading(
                            egui::RichText::new("Validation Errors")
                                .color(theme.status_error.to_color32()),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("×").on_hover_text("Dismiss error drawer").clicked() {
                                self.show_error_drawer = false;
                            }
                        });
                    });
                    ui.separator();
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        for err in &self.validation_errors {
                            ui.label(
                                egui::RichText::new(err)
                                    .color(theme.status_error.with_alpha(220).to_color32()),
                            );
                        }
                    });
                });
        }
    }

    pub(crate) fn render_yaml_panel(
        &mut self,
        ui: &mut egui::Ui,
        text_edit_id: egui::Id,
        event_ranges: &[EventRange],
    ) {
        let theme = self.active_theme(ui);
        let panel_frame = egui::Frame::side_top_panel(ui.style())
            .fill(theme.bg_panel.to_color32())
            .stroke(egui::Stroke::new(1.0, theme.border_subtle.to_color32()))
            .inner_margin(egui::Margin::same(8));

        egui::Panel::right("yaml_panel")
            .frame(panel_frame)
            .resizable(true)
            .min_size(350.0)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let prev_tab = self.inspector_tab;
                    crate::gui::widgets::segmented_switch(
                        ui,
                        &mut self.inspector_tab,
                        &[
                            (InspectorTab::Yaml, "YAML"),
                            (InspectorTab::Midi, "MIDI"),
                            (InspectorTab::Grid, "Grid"),
                        ],
                    );
                    if prev_tab != self.inspector_tab {
                        if prev_tab == InspectorTab::Midi {
                            self.stop_sync_test();
                        }
                        if self.inspector_tab == InspectorTab::Midi {
                            self.string_channel_dialog_part_idx = self.selected_part_idx;
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("×").on_hover_text("Close Inspector").clicked() {
                            self.show_yaml_panel = false;
                            self.stop_sync_test();
                        }
                    });
                });
                ui.separator();

                match self.inspector_tab {
                    InspectorTab::Yaml => {
                        self.ensure_yaml_synced();
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            let selected_range = self.selected_event_idx.and_then(|e_idx| {
                                event_ranges.get(e_idx).and_then(|er| {
                                    if let Some(n_idx) = self.selected_note_idx_in_event {
                                        er.note_ranges
                                            .get(n_idx)
                                            .cloned()
                                            .or_else(|| Some(er.total_range.clone()))
                                    } else {
                                        Some(er.total_range.clone())
                                    }
                                })
                            });

                            let is_editing_now = self.is_editing_fret;
                            let is_grid_mode_now = self.grid_input.is_grid_input_mode;
                            let yaml_hl_color = if is_editing_now {
                                theme.accent_edit.with_alpha(140).to_color32()
                            } else if is_grid_mode_now {
                                theme.accent_grid.with_alpha(140).to_color32()
                            } else {
                                theme.accent_royal.with_alpha(140).to_color32()
                            };
                            let yaml_hl_fg = if is_editing_now {
                                theme.accent_edit.contrasting_text(
                                    theme.icon_active.to_color32(),
                                    Color32::from_rgb(18, 16, 26),
                                )
                            } else {
                                theme.icon_active.to_color32()
                            };

                            let mut layouter =
                                |ui: &egui::Ui, text_buf: &dyn egui::TextBuffer, wrap_width: f32| {
                                    let text = text_buf.as_str();
                                    let font_id = egui::TextStyle::Monospace.resolve(ui.style());
                                    let text_color = ui.visuals().text_color();
                                    let mut job = egui::text::LayoutJob::default();
                                    job.wrap.max_width = wrap_width;

                                    if let Some(sel) = &selected_range {
                                        let sel_start = sel.start.min(text.len());
                                        let sel_end = sel.end.min(text.len());

                                        if sel_start > 0 {
                                            job.append(
                                                &text[..sel_start],
                                                0.0,
                                                egui::TextFormat {
                                                    font_id: font_id.clone(),
                                                    color: text_color,
                                                    ..Default::default()
                                                },
                                            );
                                        }

                                        if sel_end > sel_start {
                                            job.append(
                                                &text[sel_start..sel_end],
                                                0.0,
                                                egui::TextFormat {
                                                    font_id: font_id.clone(),
                                                    color: yaml_hl_fg,
                                                    background: yaml_hl_color,
                                                    ..Default::default()
                                                },
                                            );
                                        }

                                        if sel_end < text.len() {
                                            job.append(
                                                &text[sel_end..],
                                                0.0,
                                                egui::TextFormat {
                                                    font_id: font_id.clone(),
                                                    color: text_color,
                                                    ..Default::default()
                                                },
                                            );
                                        }
                                    } else {
                                        job.append(
                                            text,
                                            0.0,
                                            egui::TextFormat {
                                                font_id: font_id.clone(),
                                                color: text_color,
                                                ..Default::default()
                                            },
                                        );
                                    }

                                    ui.fonts_mut(|f| f.layout_job(job))
                                };

                            let pre_edit_snapshot = if !self.yaml_edit_session_active {
                                Some(self.current_undo_snapshot())
                            } else {
                                None
                            };

                            let response = ui.add(
                                egui::TextEdit::multiline(&mut self.yaml_text)
                                    .id(text_edit_id)
                                    .font(egui::TextStyle::Monospace)
                                    .desired_width(f32::INFINITY)
                                    .code_editor()
                                    .layouter(&mut layouter),
                            );

                            // Trigger real-time re-render on any keystroke without overwriting cursor text,
                            // coalescing continuous typing into a single undo snapshot.
                            if response.changed() {
                                if let Some(snap) = pre_edit_snapshot {
                                    self.push_undo_snapshot(snap);
                                    self.yaml_edit_session_active = true;
                                }
                                self.yaml_dirty = false;
                                self.parse_yaml_from_editor();
                            }
                            if response.lost_focus() && self.yaml_edit_session_active {
                                self.yaml_edit_session_active = false;
                                self.process_and_render();
                            }
                        });
                    }
                    InspectorTab::Midi => {
                        let part_idx = self.string_channel_dialog_part_idx;
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            self.render_midi_routing_contents(ui, part_idx, true);
                        });
                    }
                    InspectorTab::Grid => {
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            self.render_grid_controllers_contents(ui);
                        });
                    }
                }
            });
    }

    pub(crate) fn render_central_panel(&mut self, ui: &mut egui::Ui) {
        let theme = self.active_theme(ui);
        let canvas_frame = egui::Frame::central_panel(ui.style())
            .fill(theme.bg_canvas.to_color32())
            .inner_margin(egui::Margin::same(8));
        egui::CentralPanel::default().frame(canvas_frame).show(ui, |ui| {
            match self.view_mode {
                ViewMode::Setup => {
                    self.render_setup_workspace(ui);
                }
                ViewMode::Continuous => {
                    egui::ScrollArea::both().show(ui, |ui| {
                        let num_parts = self
                            .parsed_mnx
                            .as_ref()
                            .map(|d| d.parts.len())
                            .unwrap_or(0);
                        if num_parts == 0 {
                            if self.parsed_mnx.is_some() {
                                ui.label("No parts found in document.");
                            } else {
                                ui.label("Could not parse document.");
                            }
                            return;
                        }

                        // Precompute synchronized prefix width and measure content widths across all stacked parts (#2b)
                        let (min_prefix_width, shared_measure_widths) = if let Some(doc) = &self.parsed_mnx {
                            let mut max_prefix = 0.0_f32;
                            let mut max_measures = 0usize;
                            let mut per_part_widths = Vec::with_capacity(doc.parts.len());

                            for (p_idx, part) in doc.parts.iter().enumerate() {
                                let pw = crate::render::compute_part_max_prefix_width(ui, part);
                                if pw > max_prefix {
                                    max_prefix = pw;
                                }
                                let is_active_part = p_idx == self.selected_part_idx;
                                let is_editing_this_part = is_active_part && self.is_editing_fret;
                                let active_ev = if is_editing_this_part {
                                    self.selected_event_idx
                                } else {
                                    None
                                };
                                let editing_text = if is_editing_this_part {
                                    self.editing_fret_buf.as_str()
                                } else {
                                    ""
                                };
                                let mw = crate::render::compute_part_measure_content_widths(
                                    part,
                                    is_editing_this_part,
                                    active_ev,
                                    editing_text,
                                );
                                if mw.len() > max_measures {
                                    max_measures = mw.len();
                                }
                                per_part_widths.push(mw);
                            }

                            let mut shared = vec![0.0_f32; max_measures];
                            for mw in &per_part_widths {
                                for (m_i, &w) in mw.iter().enumerate() {
                                    if w > shared[m_i] {
                                        shared[m_i] = w;
                                    }
                                }
                            }
                            (max_prefix, shared)
                        } else {
                            (0.0, Vec::new())
                        };

                        let is_playing = self.midi_player.is_playing();
                        let mut pending_lyric_click: Option<(usize, usize, usize)> = None;
                        let mut pending_add_bar = false;
                        let mut pending_event_click: Option<(usize, usize, Option<usize>)> = None;
                        let mut pending_tempo_click: Option<(usize, usize)> = None;
                        let mut pending_tempo_double_click: Option<(usize, usize)> = None;

                        if let Some(doc) = &self.parsed_mnx {
                            let selected_ranges = if is_playing {
                                Vec::new()
                            } else {
                                self.selected_part_event_ranges()
                            };
                            let is_multi_part_sel = selected_ranges.len() > 1;

                            for (p_idx, part) in doc.parts.iter().enumerate() {
                                let is_active_part = p_idx == self.selected_part_idx;
                                if num_parts > 1 {
                                    ui.horizontal(|ui| {
                                        let label_text = part.display_name(p_idx);
                                        let rich = if is_active_part {
                                            egui::RichText::new(format!("▶ {}", label_text))
                                                .strong()
                                                .color(theme.accent_neon.to_color32())
                                        } else {
                                            egui::RichText::new(format!("   {}", label_text))
                                                .color(theme.text_secondary.to_color32())
                                        };
                                        if ui.selectable_label(is_active_part, rich).clicked() && !is_active_part {
                                            pending_event_click = Some((p_idx, 0, None));
                                        }
                                    });
                                }

                                let part_sel_bounds = selected_ranges
                                    .iter()
                                    .find(|&&(pi, _, _)| pi == p_idx)
                                    .map(|&(_, lo, hi)| (lo, hi));

                                let (part_selected_event, part_selection_anchor) = if is_playing {
                                    (self.midi_player.current_event_idx_for_part(p_idx), None)
                                } else if is_multi_part_sel {
                                    if let Some((lo, hi)) = part_sel_bounds {
                                        if is_active_part && self.selected_event_idx == Some(lo) {
                                            (Some(lo), Some(hi))
                                        } else {
                                            (Some(hi), Some(lo))
                                        }
                                    } else {
                                        (None, None)
                                    }
                                } else if is_active_part {
                                    (self.selected_event_idx, self.selection_anchor)
                                } else {
                                    (None, None)
                                };
                                let part_pb = self.get_part_pitch_bend_range(p_idx);

                                let (_resp, clicked, add_bar_clicked, double_clicked_lyric, clicked_tempo, double_clicked_tempo) = render::draw_tablature(
                                    ui,
                                    crate::render::TablatureOptions {
                                        part,
                                        part_idx: p_idx,
                                        global: Some(&doc.global),
                                        errors: &self.parsed_errors,
                                        selected_event: part_selected_event,
                                        selection_anchor: part_selection_anchor,
                                        selected_note_in_event: if is_active_part && !is_playing && !is_multi_part_sel {
                                            self.selected_note_idx_in_event
                                        } else {
                                            None
                                        },
                                        is_editing_fret: is_active_part && self.is_editing_fret,
                                        is_grid_input_mode: is_active_part && self.grid_input.is_grid_input_mode,
                                        editing_fret_text: if is_active_part {
                                            &self.editing_fret_buf
                                        } else {
                                            ""
                                        },
                                        editing_string: if is_active_part {
                                            self.editing_string
                                        } else {
                                            None
                                        },
                                        is_editing_lyric: is_active_part && self.is_editing_lyric,
                                        editing_lyric_text: if is_active_part {
                                            &self.editing_lyric_buf
                                        } else {
                                            ""
                                        },
                                        scroll_to_selected: is_active_part && self.needs_scroll,
                                        pitch_bend_range: part_pb,
                                        min_prefix_width: Some(min_prefix_width),
                                        target_measure_widths: Some(&shared_measure_widths),
                                        show_global_headers: p_idx == 0,
                                        selected_tempo: if is_active_part { self.selected_tempo } else { None },
                                    },
                                );

                                if let Some((ev_idx, line_idx)) = double_clicked_lyric {
                                    pending_lyric_click = Some((p_idx, ev_idx, line_idx));
                                } else if double_clicked_tempo.is_some() {
                                    pending_tempo_double_click = double_clicked_tempo;
                                } else if clicked_tempo.is_some() {
                                    pending_tempo_click = clicked_tempo;
                                } else if add_bar_clicked {
                                    pending_add_bar = true;
                                } else if let Some((clicked_event, clicked_note)) = clicked {
                                    pending_event_click = Some((p_idx, clicked_event, clicked_note));
                                }
                            }
                        }

                        self.needs_scroll = false;

                        if let Some((m_idx, t_idx)) = pending_tempo_double_click {
                            let mut bpm_str = "120".to_string();
                            let mut duration_value = "quarter".to_string();
                            let mut dots = 0;
                            if let Some(doc) = &self.parsed_mnx {
                                if let Some(gm) = doc.global.measures.get(m_idx) {
                                    if let Some(t) = gm.tempos.get(t_idx) {
                                        bpm_str = t.bpm.to_string();
                                        duration_value = t.value.base.clone();
                                        dots = t.value.dots.unwrap_or(0);
                                    }
                                }
                            }
                            self.selected_tempo = Some((m_idx, t_idx));
                            self.active_dialog = ActiveDialog::InsertTempo {
                                bpm_str,
                                duration_value,
                                dots,
                                event_idx: self.selected_event_idx.unwrap_or(0),
                                existing_tempo: Some((m_idx, t_idx)),
                            };
                        } else if let Some((m_idx, t_idx)) = pending_tempo_click {
                            self.selected_tempo = Some((m_idx, t_idx));
                        } else if let Some((p_idx, ev_idx, line_idx)) = pending_lyric_click {
                            self.selected_tempo = None;
                            if p_idx != self.selected_part_idx {
                                self.select_part(p_idx);
                            }
                            self.selected_event_idx = Some(ev_idx);
                            self.selected_note_idx_in_event = None;
                            self.open_lyric_dialog(ev_idx, line_idx);
                        } else if pending_add_bar {
                            self.selected_tempo = None;
                            self.add_measure_to_end();
                        } else if let Some((p_idx, mut clicked_event, clicked_note)) = pending_event_click {
                            self.selected_tempo = None;
                            self.needs_scroll = false;
                            let old_part_idx = self.selected_part_idx;
                            let old_event_idx = self.selected_event_idx;
                            let switching_part = p_idx != old_part_idx;

                            if let Some(old_e_idx) = old_event_idx {
                                if switching_part || clicked_event != old_e_idx {
                                    if let Some(info) = self.find_event_measure_end_info(old_e_idx) {
                                        if info.is_last_in_measure && info.is_blank {
                                            let m_idx = info.measure_idx;
                                            let old_total = self.active_part_event_count();
                                            let removed = self.mutate_doc(|doc| {
                                                if remove_blank_event_at_end_of_measure_in_doc_part(
                                                    doc,
                                                    old_part_idx,
                                                    m_idx,
                                                ) {
                                                    Some(())
                                                } else {
                                                    None
                                                }
                                            });
                                            let new_total = self.active_part_event_count();
                                            if removed.is_some()
                                                && !switching_part
                                                && new_total < old_total
                                                && clicked_event > old_e_idx
                                            {
                                                clicked_event = clicked_event.saturating_sub(1);
                                            }
                                        }
                                    }
                                }
                            }

                            let shift_down = ui.input(|i| i.modifiers.shift);
                            let saved_anchor = if shift_down {
                                if let (Some(anch_ev), Some(anch_part)) =
                                    (self.selection_anchor, self.selection_anchor_part)
                                {
                                    Some((anch_part, anch_ev))
                                } else {
                                    old_event_idx.map(|ev| (old_part_idx, ev))
                                }
                            } else {
                                None
                            };

                            if switching_part {
                                self.select_part(p_idx);
                            }

                            if let Some((anch_part, anch_ev)) = saved_anchor {
                                self.selection_anchor = Some(anch_ev);
                                self.selection_anchor_part = Some(anch_part);
                            } else {
                                self.selection_anchor = None;
                                self.selection_anchor_part = None;
                            }
                            if self.grid_input.is_grid_input_mode {
                                self.grid_input.release_latch_start = None;
                                self.grid_input.buffered_chord.clear();
                            }
                            self.selected_event_idx = Some(clicked_event);
                            let is_multi_range = saved_anchor
                                .is_some_and(|(ap, ae)| ap != p_idx || ae != clicked_event);
                            self.selected_note_idx_in_event = if is_multi_range {
                                None
                            } else {
                                clicked_note
                            };
                            self.is_editing_fret = false;
                            self.editing_fret_buf.clear();
                            self.editing_string = None;

                            if !is_multi_range && clicked_note.is_some() {
                                self.preview_selected_sound();
                            }
                        }
                    });
                }
                ViewMode::Layout => {
                    self.render_layout_panel(ui);
                }
            }
        });
    }

    pub(crate) fn render_layout_panel(&mut self, ui: &mut egui::Ui) {
        let active_parts = self.active_layout_part_indices();
        let (pages, offsets, part_names) = if let Some(doc) = &self.parsed_mnx {
            let p = crate::layout::compute_score_layout_for_parts(doc, 0.0, &active_parts);
            let offs = doc.layout.as_ref().map(|l| l.offsets.clone()).unwrap_or_default();
            let names: Vec<String> = doc
                .parts
                .iter()
                .enumerate()
                .map(|(i, pt)| pt.display_name(i))
                .collect();
            (p, offs, names)
        } else {
            ui.label("No document loaded.");
            return;
        };

        if pages.is_empty() {
            ui.label("No pages in score layout.");
            return;
        }

        let mouse_pos = ui.input(|i| i.pointer.hover_pos());
        let mouse_clicked = ui.input(|i| i.pointer.primary_clicked());
        let drag_delta = ui.input(|i| i.pointer.delta());

        let mut arrow_nudge = egui::vec2(0.0, 0.0);
        if ui.input(|i| i.key_pressed(egui::Key::ArrowLeft)) { arrow_nudge.x -= 2.0; }
        if ui.input(|i| i.key_pressed(egui::Key::ArrowRight)) { arrow_nudge.x += 2.0; }
        if ui.input(|i| i.key_pressed(egui::Key::ArrowUp)) { arrow_nudge.y -= 2.0; }
        if ui.input(|i| i.key_pressed(egui::Key::ArrowDown)) { arrow_nudge.y += 2.0; }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.selected_layout_element_id = None;
            self.selected_layout_element_ids.clear();
            self.selected_layout_measures.clear();
        }

        let delete_pressed = ui.input(|i| i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace));
        if delete_pressed {
            if let Some(sel_id) = &self.selected_layout_element_id {
                if sel_id.starts_with("sys_lock_") {
                    let parts: Vec<&str> = sel_id.split('_').collect();
                    if parts.len() >= 4 {
                        if let (Ok(s), Ok(e)) = (parts[2].parse::<usize>(), parts[3].parse::<usize>()) {
                            self.action_unlock_system(s, e);
                        }
                    }
                } else if sel_id.starts_with("tempo_") {
                    let parts: Vec<&str> = sel_id.split('_').collect();
                    if parts.len() >= 3 {
                        if let (Ok(m_idx), Ok(t_idx)) = (parts[1].parse::<usize>(), parts[2].parse::<usize>()) {
                            self.action_remove_tempo(m_idx, t_idx);
                            self.selected_layout_element_id = None;
                            self.selected_layout_element_ids.clear();
                        }
                    }
                } else {
                    let ids: Vec<String> = self.selected_layout_element_ids.iter().cloned().collect();
                    for id in ids {
                        self.action_set_element_offset(&id, 0.0, 0.0);
                    }
                }
            }
        }

        // Layout Mode Toolbar & Ensemble / Part Tabs (#2c)
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new("Layout Mode").strong());
            ui.separator();

            // View Tabs: Ensemble Score vs Individual Part Tabs
            if ui
                .selectable_label(
                    self.layout_view_tab == LayoutViewTab::Ensemble,
                    "🎼 Ensemble Score",
                )
                .clicked()
            {
                self.layout_view_tab = LayoutViewTab::Ensemble;
            }
            for (idx, name) in part_names.iter().enumerate() {
                let is_perc_part = self
                    .parsed_mnx
                    .as_ref()
                    .and_then(|d| d.parts.get(idx))
                    .map(|p| p.is_percussion())
                    .unwrap_or(false);
                let tab_label = if is_perc_part {
                    name.clone()
                } else {
                    format!("🎸 {}", name)
                };
                if ui
                    .selectable_label(
                        self.layout_view_tab == LayoutViewTab::Part(idx),
                        tab_label,
                    )
                    .clicked()
                {
                    self.layout_view_tab = LayoutViewTab::Part(idx);
                    self.select_part(idx);
                }
            }

            if self.layout_view_tab == LayoutViewTab::Ensemble && part_names.len() > 1 {
                ui.separator();
                ui.label("Include:");
                while self.ensemble_visible_parts.len() < part_names.len() {
                    self.ensemble_visible_parts.push(true);
                }
                for (idx, name) in part_names.iter().enumerate() {
                    let mut vis = self.ensemble_visible_parts[idx];
                    if ui.checkbox(&mut vis, name).changed() {
                        self.ensemble_visible_parts[idx] = vis;
                        // Ensure at least one instrument remains visible
                        if !self.ensemble_visible_parts.iter().any(|&v| v) {
                            self.ensemble_visible_parts[idx] = true;
                        }
                    }
                }
            }

            ui.separator();
            if ui
                .button("Export PDF...")
                .on_hover_text("Export the currently displayed Layout Mode tab (Ensemble or Part) to PDF")
                .clicked()
            {
                self.export_pdf_file();
            }

            if self.selected_layout_measures.len() >= 2 {
                ui.separator();
                let start_m = *self.selected_layout_measures.iter().next().unwrap();
                let end_m = *self.selected_layout_measures.iter().last().unwrap();
                let btn_text = format!("Make into System (Bars {}..{})", start_m + 1, end_m + 1);
                if ui.button(btn_text).clicked() {
                    self.action_make_into_system(start_m, end_m);
                }
            } else if !self.selected_layout_measures.is_empty() {
                ui.separator();
                let m = *self.selected_layout_measures.iter().next().unwrap();
                ui.label(format!("Bar {} selected (Shift+click another bar to make a system)", m + 1));
            }

            if let Some(sel_id) = &self.selected_layout_element_id {
                if sel_id.starts_with("sys_lock_") {
                    let parts: Vec<&str> = sel_id.split('_').collect();
                    if parts.len() >= 4 {
                        if let (Ok(s), Ok(e)) = (parts[2].parse::<usize>(), parts[3].parse::<usize>()) {
                            if ui.button(format!("Unlock System (Bars {}..{})", s + 1, e + 1)).clicked() {
                                self.action_unlock_system(s, e);
                            }
                        }
                    }
                } else if !self.selected_layout_element_ids.is_empty() {
                    if ui.button("Reset Selected Offset(s)").clicked() {
                        let ids: Vec<String> = self.selected_layout_element_ids.iter().cloned().collect();
                        for id in ids {
                            self.action_set_element_offset(&id, 0.0, 0.0);
                        }
                    }
                }
            }
        });
        ui.separator();

        let mut offsets_to_apply: Vec<(String, f32, f32)> = Vec::new();
        let active_parts = self.active_layout_part_indices();

        egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(20.0);

                for (page_idx, page) in pages.iter().enumerate() {
                    let page_size = egui::vec2(page.width, page.height);
                    let (page_rect, page_resp) = ui.allocate_exact_size(page_size, egui::Sense::click_and_drag());

                    let painter = ui.painter();

                    // Drop shadow
                    painter.rect_filled(
                        page_rect.translate(egui::vec2(4.0, 4.0)),
                        4.0,
                        Color32::from_rgba_unmultiplied(0, 0, 0, 35),
                    );
                    // Paper
                    painter.rect_filled(page_rect, 2.0, Color32::WHITE);
                    // Border
                    painter.rect_stroke(
                        page_rect,
                        2.0,
                        egui::Stroke::new(1.0, Color32::from_rgb(210, 210, 210)),
                        egui::StrokeKind::Outside,
                    );

                    // Page number footer
                    let page_footer = format!("Page {} of {}", page_idx + 1, pages.len());
                    painter.text(
                        page_rect.center_bottom() - egui::vec2(0.0, page.margins.bottom * 0.4),
                        egui::Align2::CENTER_BOTTOM,
                        page_footer,
                        egui::FontId::proportional(10.0),
                        Color32::from_rgb(140, 140, 140),
                    );

                    // Build page display list
                    let mut dl = crate::layout::display_list::DisplayList::new();
                    if let Some(doc) = &self.parsed_mnx {
                        crate::pdf_export::populate_page_display_list_for_parts(doc, page, &mut dl, &active_parts);
                        if let Some(layout_cfg) = &doc.layout {
                            dl.apply_offsets(&layout_cfg.offsets);
                        }
                    }

                    // Handle hit testing
                    if mouse_clicked {
                        let shift_down = ui.input(|i| i.modifiers.shift);
                        if let Some(mpos) = mouse_pos {
                            if page_rect.contains(mpos) {
                                let local_pos = egui::pos2(mpos.x - page_rect.min.x, mpos.y - page_rect.min.y);
                                if let Some(hit_id) = dl.hit_test(local_pos) {
                                    if hit_id.starts_with("measure_") {
                                        if let Ok(m) = hit_id["measure_".len()..].parse::<usize>() {
                                            if shift_down {
                                                if self.selected_layout_measures.contains(&m) {
                                                    self.selected_layout_measures.remove(&m);
                                                } else {
                                                    self.selected_layout_measures.insert(m);
                                                }
                                            } else {
                                                self.selected_layout_measures.clear();
                                                self.selected_layout_measures.insert(m);
                                                self.selected_layout_element_ids.clear();
                                                self.selected_layout_element_id = None;
                                            }
                                        }
                                    } else {
                                        if shift_down {
                                            if self.selected_layout_element_ids.contains(&hit_id) {
                                                self.selected_layout_element_ids.remove(&hit_id);
                                                if self.selected_layout_element_id.as_ref() == Some(&hit_id) {
                                                    self.selected_layout_element_id = self.selected_layout_element_ids.iter().next().cloned();
                                                }
                                            } else {
                                                self.selected_layout_element_ids.insert(hit_id.clone());
                                                self.selected_layout_element_id = Some(hit_id);
                                            }
                                        } else {
                                            self.selected_layout_measures.clear();
                                            self.selected_layout_element_ids.clear();
                                            self.selected_layout_element_ids.insert(hit_id.clone());
                                            self.selected_layout_element_id = Some(hit_id);
                                        }
                                    }
                                } else if !shift_down {
                                    self.selected_layout_measures.clear();
                                    self.selected_layout_element_ids.clear();
                                    self.selected_layout_element_id = None;
                                }
                            }
                        }
                    }

                    if page_resp.double_clicked() {
                        if let Some(mpos) = mouse_pos {
                            if page_rect.contains(mpos) {
                                let local_pos = egui::pos2(mpos.x - page_rect.min.x, mpos.y - page_rect.min.y);
                                if let Some(hit_id) = dl.hit_test(local_pos) {
                                    if hit_id.starts_with("lyric_") {
                                        let parts: Vec<&str> = hit_id.split('_').collect();
                                        if parts.len() >= 3 {
                                            if let (Ok(m_idx), Ok(ev_in_m)) = (parts[1].parse::<usize>(), parts[2].parse::<usize>()) {
                                                let line_idx = if parts.len() >= 4 {
                                                    parts[3].parse::<usize>().unwrap_or(1)
                                                } else {
                                                    1
                                                };
                                                let mut flat_idx = 0;
                                                let mut found = false;
                                                if let Some(doc) = &self.parsed_mnx {
                                                    if let Some(part) = doc.parts.first() {
                                                        for (curr_m_idx, m) in part.measures.iter().enumerate() {
                                                            for seq in &m.sequences {
                                                                for (curr_ev_in_m, _) in seq.flattened_events().iter().enumerate() {
                                                                    if curr_m_idx == m_idx && curr_ev_in_m == ev_in_m {
                                                                        found = true;
                                                                        break;
                                                                    }
                                                                    flat_idx += 1;
                                                                }
                                                                if found { break; }
                                                            }
                                                            if found { break; }
                                                        }
                                                    }
                                                }
                                                if found {
                                                    self.open_lyric_dialog(flat_idx, line_idx);
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }

                    // Handle hover cursor
                    if let Some(mpos) = mouse_pos {
                        if page_rect.contains(mpos) {
                            let local_pos = egui::pos2(mpos.x - page_rect.min.x, mpos.y - page_rect.min.y);
                            if dl.hit_test(local_pos).is_some() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                        }
                    }

                    // Render display list items
                    let page_origin = page_rect.min.to_vec2();
                    for item in &dl.items {
                        match &item.kind {
                            crate::layout::display_list::DrawKind::Line { from, to, stroke } => {
                                painter.line_segment(
                                    [*from + page_origin, *to + page_origin],
                                    *stroke,
                                );
                            }
                            crate::layout::display_list::DrawKind::Rect { rect, fill, stroke, rounding } => {
                                let srect = rect.translate(page_origin);
                                if fill.a() > 0 {
                                    painter.rect_filled(srect, *rounding, *fill);
                                }
                                if stroke.width > 0.0 {
                                    painter.rect_stroke(srect, *rounding, *stroke, egui::StrokeKind::Middle);
                                }
                            }
                            crate::layout::display_list::DrawKind::Text {
                                pos,
                                align,
                                text,
                                font_id,
                                color,
                                bold,
                                italic,
                            } => {
                                let screen_pos = *pos + page_origin;
                                if *italic || *bold {
                                    let mut job = egui::text::LayoutJob::default();
                                    job.append(
                                        text,
                                        0.0,
                                        egui::TextFormat {
                                            font_id: font_id.clone(),
                                            color: *color,
                                            italics: *italic,
                                            ..Default::default()
                                        },
                                    );
                                    let galley = painter.layout_job(job);
                                    let size = galley.size();
                                    let min_x = match align.x() {
                                        eframe::emath::Align::Min => screen_pos.x,
                                        eframe::emath::Align::Center => screen_pos.x - size.x * 0.5,
                                        eframe::emath::Align::Max => screen_pos.x - size.x,
                                    };
                                    let min_y = match align.y() {
                                        eframe::emath::Align::Min => screen_pos.y,
                                        eframe::emath::Align::Center => screen_pos.y - size.y * 0.5,
                                        eframe::emath::Align::Max => screen_pos.y - size.y,
                                    };
                                    let draw_pos = egui::pos2(min_x, min_y);
                                    painter.galley(draw_pos, galley.clone(), *color);
                                    if *bold {
                                        painter.galley(draw_pos + egui::vec2(0.65, 0.0), galley, *color);
                                    }
                                } else {
                                    painter.text(
                                        screen_pos,
                                        *align,
                                        text,
                                        font_id.clone(),
                                        *color,
                                    );
                                }
                            }
                            crate::layout::display_list::DrawKind::Glyph { pos, align, codepoint, font_family, size, color } => {
                                let font_id = egui::FontId::new(*size, egui::FontFamily::Name(font_family.clone().into()));
                                painter.text(
                                    *pos + page_origin,
                                    *align,
                                    codepoint.to_string(),
                                    font_id,
                                    *color,
                                );
                            }
                            crate::layout::display_list::DrawKind::Circle { center, radius, fill } => {
                                painter.circle_filled(*center + page_origin, *radius, *fill);
                            }
                            crate::layout::display_list::DrawKind::Curve { points, stroke } => {
                                let pts = [
                                    points[0] + page_origin,
                                    points[1] + page_origin,
                                    points[2] + page_origin,
                                    points[3] + page_origin,
                                ];
                                let shape = egui::epaint::CubicBezierShape::from_points_stroke(
                                    pts,
                                    false,
                                    Color32::TRANSPARENT,
                                    *stroke,
                                );
                                painter.add(shape);
                            }
                        }
                    }

                    // Highlight selected measures
                    let layout_theme = crate::gui::theme::UiThemeTokens::from_ui(ui);
                    for &m_idx in &self.selected_layout_measures {
                        let m_id = format!("measure_{}", m_idx);
                        for item in &dl.items {
                            if item.id.as_deref() == Some(&m_id) {
                                let mrect = item.bounding_box().translate(page_origin);
                                painter.rect_filled(
                                    mrect,
                                    2.0,
                                    layout_theme.selection_column_fill.to_color32(),
                                );
                                painter.rect_stroke(
                                    mrect,
                                    2.0,
                                    egui::Stroke::new(
                                        1.5,
                                        layout_theme.selection_box_stroke.to_color32(),
                                    ),
                                    egui::StrokeKind::Inside,
                                );
                            }
                        }
                    }

                    // Render unified selection highlight box for selected elements
                    for sel_id in &self.selected_layout_element_ids {
                        let mut union_box: Option<egui::Rect> = None;
                        for item in &dl.items {
                            if item.id.as_ref() == Some(sel_id) {
                                let bbox = item.bounding_box().translate(page_origin);
                                if let Some(ub) = &mut union_box {
                                    *ub = ub.union(bbox);
                                } else {
                                    union_box = Some(bbox);
                                }
                            }
                        }
                        if let Some(ub) = union_box {
                            let sel_box = ub.expand(4.0);
                            painter.rect_stroke(
                                sel_box,
                                2.0,
                                egui::Stroke::new(
                                    1.5,
                                    layout_theme.selection_box_stroke.to_color32(),
                                ),
                                egui::StrokeKind::Outside,
                            );
                        }
                    }

                    // Drag handling for selected elements
                    if !self.selected_layout_element_ids.is_empty() {
                        if page_resp.dragged() {
                            self.is_dragging_layout_element = true;
                            if drag_delta.length_sq() > 0.0 {
                                let ids: Vec<String> = self.selected_layout_element_ids.iter().cloned().collect();
                                for id in ids {
                                    let cur_off = offsets.get(&id).copied().unwrap_or(crate::mnx::Offset2D { dx: 0.0, dy: 0.0 });
                                    offsets_to_apply.push((id, cur_off.dx + drag_delta.x, cur_off.dy + cur_off.dy * 0.0 + drag_delta.y));
                                }
                            }
                        } else {
                            self.is_dragging_layout_element = false;
                        }
                    } else {
                        self.is_dragging_layout_element = false;
                    }

                    ui.add_space(30.0);
                }
            });
        });

        for (id, ox, oy) in offsets_to_apply {
            self.action_set_element_offset_interactive(&id, ox, oy);
        }
        if !self.is_dragging_layout_element && self.interactive_gesture_active {
            self.end_interactive_gesture();
        }

        if arrow_nudge != egui::vec2(0.0, 0.0) {
            let ids: Vec<String> = self.selected_layout_element_ids.iter().cloned().collect();
            for id in ids {
                let cur_off = offsets.get(&id).copied().unwrap_or(crate::mnx::Offset2D { dx: 0.0, dy: 0.0 });
                self.action_set_element_offset(&id, cur_off.dx + arrow_nudge.x, cur_off.dy + arrow_nudge.y);
            }
        }
    }
}
